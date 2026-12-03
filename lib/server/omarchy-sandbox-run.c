/* omarchy-sandbox-run: zero-overhead C launcher for --net none and --net gateway-only */
#define _GNU_SOURCE
#include <arpa/inet.h>
#include <ctype.h>
#include <errno.h>
#include <fcntl.h>
#include <grp.h>
#include <limits.h>
#include <netinet/in.h>
#include <netinet/tcp.h>
#include <pwd.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/epoll.h>
#include <sys/prctl.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/types.h>
#include <sys/un.h>
#include <sys/wait.h>
#include <unistd.h>

#define MAX_WORKSPACES 8
#define MAX_CACHES 4
#define MAX_AUTO_BINDS 32
#define RELAY_BUF_SIZE 65536
#define MAX_EVENTS 128

static const char *DEFAULT_GATEWAY_SOCK = "/run/omarchy-egress/gateway.sock";
static const char *SANDBOX_GW_SOCK = "/run/omarchy-sandbox/gw.sock";
static const int SANDBOX_TCP_PORT = 18080;

static volatile sig_atomic_t g_child_exited = 0;
static int g_sig_pipe_wr = -1;

static void on_sigchld(int sig) {
    (void)sig;
    g_child_exited = 1;
    if (g_sig_pipe_wr >= 0) {
        char b = 1;
        ssize_t ignored = write(g_sig_pipe_wr, &b, 1);
        (void)ignored;
    }
}

static int resolve_uid_gid(const char *spec, uid_t *uid_out, gid_t *gid_out, char *home_out, size_t home_sz) {
    char *end = NULL;
    errno = 0;
    unsigned long val = strtoul(spec, &end, 10);
    struct passwd *pw = NULL;
    if (errno == 0 && end != spec && *end == '\0') {
        pw = getpwuid((uid_t)val);
        if (!pw) {
            fprintf(stderr, "E_SANDBOX_UNKNOWN_UID: %s\n", spec);
            return -1;
        }
    } else {
        pw = getpwnam(spec);
        if (!pw) {
            fprintf(stderr, "E_SANDBOX_UNKNOWN_USER: %s\n", spec);
            return -1;
        }
    }
    *uid_out = pw->pw_uid;
    *gid_out = pw->pw_gid;
    if (home_out && home_sz > 0) {
        if (pw->pw_dir && strlen(pw->pw_dir) < home_sz) {
            memcpy(home_out, pw->pw_dir, strlen(pw->pw_dir) + 1);
        } else {
            home_out[0] = '\0';
        }
    }
    return 0;
}

static void resolve_caller_home(char *home_out, size_t home_sz) {
    struct passwd *pw = getpwuid(getuid());
    if (pw && pw->pw_dir && pw->pw_dir[0] == '/' && strlen(pw->pw_dir) < home_sz) {
        memcpy(home_out, pw->pw_dir, strlen(pw->pw_dir) + 1);
        return;
    }
    const char *env_home = getenv("HOME");
    if (env_home && env_home[0] == '/' && strlen(env_home) < home_sz) {
        memcpy(home_out, env_home, strlen(env_home) + 1);
        return;
    }
    home_out[0] = '\0';
}

static int is_allowed_workspace_prefix(const char *resolved) {
    return (strncmp(resolved, "/data/workspaces/", 17) == 0 && resolved[17] != '\0') ||
           (strncmp(resolved, "/home/", 6) == 0 && resolved[6] != '\0') ||
           (strncmp(resolved, "/tmp/", 5) == 0 && resolved[5] != '\0');
}

static int is_allowed_cache_prefix(const char *resolved) {
    return strncmp(resolved, "/data/cache/", 12) == 0 && resolved[12] != '\0';
}

static int add_workspace(const char *raw_path, char workspaces[][PATH_MAX], size_t *n_ws) {
    if (*n_ws >= MAX_WORKSPACES) {
        fprintf(stderr, "E_POLICY_DENIED: too many --workspace mounts (max %d)\n", MAX_WORKSPACES);
        return -1;
    }
    if (!raw_path || raw_path[0] == '\0') {
        fprintf(stderr, "E_POLICY_DENIED: empty workspace path\n");
        return -1;
    }
    char resolved[PATH_MAX];
    if (!realpath(raw_path, resolved)) {
        fprintf(stderr, "E_POLICY_DENIED: invalid workspace path %s: %s\n", raw_path, strerror(errno));
        return -1;
    }
    if (!is_allowed_workspace_prefix(resolved)) {
        fprintf(stderr, "E_POLICY_DENIED: workspace path outside allowed prefixes: %s\n", resolved);
        return -1;
    }
    memcpy(workspaces[*n_ws], resolved, strlen(resolved) + 1);
    (*n_ws)++;
    return 0;
}

static int add_cache(const char *raw_path, char caches[][PATH_MAX], size_t *n_caches) {
    if (*n_caches >= MAX_CACHES) {
        fprintf(stderr, "E_POLICY_DENIED: too many --cache mounts (max %d)\n", MAX_CACHES);
        return -1;
    }
    if (!raw_path || raw_path[0] == '\0') {
        fprintf(stderr, "E_POLICY_DENIED: empty cache path\n");
        return -1;
    }
    char resolved[PATH_MAX];
    if (!realpath(raw_path, resolved)) {
        fprintf(stderr, "E_POLICY_DENIED: invalid cache path %s: %s\n", raw_path, strerror(errno));
        return -1;
    }
    if (!is_allowed_cache_prefix(resolved)) {
        fprintf(stderr, "E_POLICY_DENIED: cache path outside /data/cache/: %s\n", resolved);
        return -1;
    }
    memcpy(caches[*n_caches], resolved, strlen(resolved) + 1);
    (*n_caches)++;
    return 0;
}

static int set_chdir_target(const char *raw_path, char *chdir_out, size_t out_sz) {
    if (!raw_path || raw_path[0] == '\0') {
        fprintf(stderr, "E_POLICY_DENIED: empty --chdir path\n");
        return -1;
    }
    char resolved[PATH_MAX];
    if (!realpath(raw_path, resolved)) {
        fprintf(stderr, "E_POLICY_DENIED: invalid --chdir path %s: %s\n", raw_path, strerror(errno));
        return -1;
    }
    if (!is_allowed_workspace_prefix(resolved)) {
        fprintf(stderr, "E_POLICY_DENIED: --chdir path outside allowed prefixes: %s\n", resolved);
        return -1;
    }
    if (strlen(resolved) + 1 > out_sz) return -1;
    memcpy(chdir_out, resolved, strlen(resolved) + 1);
    return 0;
}

static void add_path_unique(
    const char *path,
    char workspaces[][PATH_MAX],
    size_t n_ws,
    char dst[][PATH_MAX],
    size_t *n_dst,
    size_t max_dst
) {
    for (size_t i = 0; i < n_ws; i++) {
        if (strcmp(workspaces[i], path) == 0) return;
    }
    for (size_t i = 0; i < *n_dst; i++) {
        if (strcmp(dst[i], path) == 0) return;
    }
    if (*n_dst >= max_dst || strlen(path) >= PATH_MAX) return;
    memcpy(dst[*n_dst], path, strlen(path) + 1);
    (*n_dst)++;
}

static int read_trimmed_line(const char *path, char *buf, size_t sz) {
    FILE *fp = fopen(path, "r");
    if (!fp) return -1;
    if (!fgets(buf, (int)sz, fp)) {
        fclose(fp);
        return -1;
    }
    fclose(fp);
    size_t len = strlen(buf);
    while (len > 0 && (buf[len - 1] == '\n' || buf[len - 1] == '\r' || isspace((unsigned char)buf[len - 1]))) {
        buf[--len] = '\0';
    }
    return 0;
}

static int resolve_rel_path(const char *base_dir, const char *target, char *resolved_out) {
    char joined[PATH_MAX * 2];
    if (target[0] == '/') {
        if (strlen(target) >= sizeof(joined)) return -1;
        memcpy(joined, target, strlen(target) + 1);
    } else {
        int n = snprintf(joined, sizeof(joined), "%s/%s", base_dir, target);
        if (n < 0 || (size_t)n >= sizeof(joined)) return -1;
    }
    return realpath(joined, resolved_out) ? 0 : -1;
}

static void collect_worktree_auto_binds(
    char workspaces[][PATH_MAX],
    size_t n_ws,
    char auto_binds[][PATH_MAX],
    size_t *n_auto,
    char auto_ro_binds[][PATH_MAX],
    size_t *n_auto_ro
) {
    static const char *const ro_protect_items[] = {"hooks", "config"};

    for (size_t i = 0; i < n_ws; i++) {
        char dotgit[PATH_MAX + 16];
        int n = snprintf(dotgit, sizeof(dotgit), "%s/.git", workspaces[i]);
        if (n < 0 || (size_t)n >= sizeof(dotgit)) continue;

        struct stat st;
        if (lstat(dotgit, &st) != 0 || !S_ISREG(st.st_mode)) continue;

        char line[PATH_MAX];
        if (read_trimmed_line(dotgit, line, sizeof(line)) != 0) continue;
        if (strncmp(line, "gitdir:", 7) != 0) continue;

        const char *raw_gitdir = line + 7;
        while (*raw_gitdir == ' ' || *raw_gitdir == '\t') raw_gitdir++;
        if (*raw_gitdir == '\0') continue;

        char resolved_gitdir[PATH_MAX];
        if (resolve_rel_path(workspaces[i], raw_gitdir, resolved_gitdir) != 0) continue;
        if (!is_allowed_workspace_prefix(resolved_gitdir)) continue;
        if (strstr(resolved_gitdir, "/.git/worktrees/") == NULL) continue;
        if (lstat(resolved_gitdir, &st) != 0 || !S_ISDIR(st.st_mode)) continue;

        char commondir_file[PATH_MAX + 32];
        n = snprintf(commondir_file, sizeof(commondir_file), "%s/commondir", resolved_gitdir);
        if (n < 0 || (size_t)n >= sizeof(commondir_file)) continue;

        char raw_common[PATH_MAX];
        if (read_trimmed_line(commondir_file, raw_common, sizeof(raw_common)) != 0 || raw_common[0] == '\0') {
            continue;
        }

        char resolved_common[PATH_MAX];
        if (resolve_rel_path(resolved_gitdir, raw_common, resolved_common) != 0) continue;
        if (!is_allowed_workspace_prefix(resolved_common)) continue;

        /* Bind common .git dir rw (supports packed-refs.lock/objects/refs/logs/worktree gitdir), then lock hooks/config RO */
        add_path_unique(resolved_common, workspaces, n_ws, auto_binds, n_auto, MAX_AUTO_BINDS);
        add_path_unique(resolved_gitdir, workspaces, n_ws, auto_binds, n_auto, MAX_AUTO_BINDS);

        for (size_t k = 0; k < sizeof(ro_protect_items) / sizeof(ro_protect_items[0]); k++) {
            char ro_sub[PATH_MAX + 32];
            n = snprintf(ro_sub, sizeof(ro_sub), "%s/%s", resolved_common, ro_protect_items[k]);
            if (n < 0 || (size_t)n >= sizeof(ro_sub)) continue;
            if (lstat(ro_sub, &st) == 0) {
                add_path_unique(ro_sub, workspaces, n_ws, auto_ro_binds, n_auto_ro, MAX_AUTO_BINDS);
            }
        }
    }
}

static int path_is_within(const char *val, const char *prefix) {
    size_t plen = strlen(prefix);
    if (strncmp(val, prefix, plen) != 0) return 0;
    return val[plen] == '\0' || val[plen] == '/';
}

static const char *pick_cache_env(
    const char *env_name,
    const char *keyword,
    const char *fallback,
    char caches[][PATH_MAX],
    size_t n_caches,
    char workspaces[][PATH_MAX],
    size_t n_ws
) {
    const char *cur = getenv(env_name);
    if (cur && cur[0] == '/') {
        for (size_t i = 0; i < n_caches; i++) {
            if (path_is_within(cur, caches[i])) return cur;
        }
        for (size_t i = 0; i < n_ws; i++) {
            if (path_is_within(cur, workspaces[i])) return cur;
        }
    }
    for (size_t i = 0; i < n_caches; i++) {
        const char *base = strrchr(caches[i], '/');
        base = base ? base + 1 : caches[i];
        if (strstr(base, keyword) != NULL) return caches[i];
    }
    return fallback;
}

static void resolve_self_exe(char *out, size_t out_sz) {
    ssize_t len = readlink("/proc/self/exe", out, out_sz - 1);
    if (len > 0 && (size_t)len < out_sz) {
        out[len] = '\0';
        return;
    }
    static const char fallback[] = "/usr/share/omarchy/lib/server/omarchy-sandbox-run";
    if (sizeof(fallback) <= out_sz) {
        memcpy(out, fallback, sizeof(fallback));
    } else if (out_sz > 0) {
        out[0] = '\0';
    }
}

static int set_nonblock(int fd) {
    int flags = fcntl(fd, F_GETFL, 0);
    if (flags < 0) return -1;
    return fcntl(fd, F_SETFL, flags | O_NONBLOCK);
}

static void set_cloexec(int fd) {
    int flags = fcntl(fd, F_GETFD, 0);
    if (flags >= 0) (void)fcntl(fd, F_SETFD, flags | FD_CLOEXEC);
}

static void enable_tcp_nodelay(int fd) {
    int one = 1;
    (void)setsockopt(fd, IPPROTO_TCP, TCP_NODELAY, &one, sizeof(one));
}

static int connect_unix_nonblock(const char *path) {
    int fd = socket(AF_UNIX, SOCK_STREAM | SOCK_NONBLOCK | SOCK_CLOEXEC, 0);
    if (fd < 0) return -1;
    struct sockaddr_un addr;
    memset(&addr, 0, sizeof(addr));
    addr.sun_family = AF_UNIX;
    if (strlen(path) >= sizeof(addr.sun_path)) {
        close(fd);
        errno = ENAMETOOLONG;
        return -1;
    }
    memcpy(addr.sun_path, path, strlen(path) + 1);
    if (connect(fd, (struct sockaddr *)&addr, sizeof(addr)) < 0) {
        if (errno != EINPROGRESS && errno != EAGAIN) {
            close(fd);
            return -1;
        }
    }
    return fd;
}

struct half_buf {
    char data[RELAY_BUF_SIZE];
    size_t off;
    size_t len;
};

struct conn_pair;

struct endp {
    int fd;
    struct conn_pair *pair;
    int is_client;
    int eof_in;
    int shut_out;
    uint32_t events;
};

struct conn_pair {
    struct endp client;
    struct endp upstream;
    struct half_buf c2u;
    struct half_buf u2c;
    int closed;
};

static int update_epoll(int epfd, struct endp *ep, uint32_t want) {
    if (ep->fd < 0 || ep->events == want) return 0;
    struct epoll_event ev;
    memset(&ev, 0, sizeof(ev));
    ev.events = want;
    ev.data.ptr = ep;
    if (epoll_ctl(epfd, EPOLL_CTL_MOD, ep->fd, &ev) == 0) {
        ep->events = want;
        return 0;
    }
    return -1;
}

static void close_pair(int epfd, struct conn_pair *p) {
    if (p->closed) return;
    p->closed = 1;
    if (p->client.fd >= 0) {
        (void)epoll_ctl(epfd, EPOLL_CTL_DEL, p->client.fd, NULL);
        close(p->client.fd);
        p->client.fd = -1;
    }
    if (p->upstream.fd >= 0) {
        (void)epoll_ctl(epfd, EPOLL_CTL_DEL, p->upstream.fd, NULL);
        close(p->upstream.fd);
        p->upstream.fd = -1;
    }
    free(p);
}

static void refresh_pair_events(int epfd, struct conn_pair *p) {
    if (p->closed) return;

    if (p->client.eof_in && p->c2u.len == 0 && !p->upstream.shut_out && p->upstream.fd >= 0) {
        (void)shutdown(p->upstream.fd, SHUT_WR);
        p->upstream.shut_out = 1;
    }
    if (p->upstream.eof_in && p->u2c.len == 0 && !p->client.shut_out && p->client.fd >= 0) {
        (void)shutdown(p->client.fd, SHUT_WR);
        p->client.shut_out = 1;
    }

    if ((p->client.eof_in || p->upstream.shut_out) && (p->upstream.eof_in || p->client.shut_out) &&
        p->c2u.len == 0 && p->u2c.len == 0) {
        close_pair(epfd, p);
        return;
    }

    uint32_t cev = EPOLLRDHUP;
    if (!p->client.eof_in && p->c2u.len < RELAY_BUF_SIZE) cev |= EPOLLIN;
    if (p->u2c.len > 0) cev |= EPOLLOUT;

    uint32_t uev = EPOLLRDHUP;
    if (!p->upstream.eof_in && p->u2c.len < RELAY_BUF_SIZE) uev |= EPOLLIN;
    if (p->c2u.len > 0) uev |= EPOLLOUT;

    (void)update_epoll(epfd, &p->client, cev);
    (void)update_epoll(epfd, &p->upstream, uev);
}

static int drain_buf(int out_fd, struct half_buf *b) {
    while (b->len > 0) {
        ssize_t n = send(out_fd, b->data + b->off, b->len, MSG_NOSIGNAL);
        if (n > 0) {
            b->off += (size_t)n;
            b->len -= (size_t)n;
            if (b->len == 0) b->off = 0;
        } else if (n < 0 && (errno == EAGAIN || errno == EWOULDBLOCK || errno == ENOTCONN)) {
            return 0;
        } else {
            return -1;
        }
    }
    return 0;
}

static void handle_endpoint_io(int epfd, struct endp *ep, uint32_t ev) {
    struct conn_pair *p = ep->pair;
    if (p->closed) return;

    struct endp *peer = ep->is_client ? &p->upstream : &p->client;
    struct half_buf *in_buf = ep->is_client ? &p->c2u : &p->u2c;
    struct half_buf *out_buf = ep->is_client ? &p->u2c : &p->c2u;

    if (ev & EPOLLERR) {
        close_pair(epfd, p);
        return;
    }

    if ((ev & (EPOLLIN | EPOLLHUP | EPOLLRDHUP)) && !ep->eof_in) {
        for (;;) {
            if (in_buf->len == RELAY_BUF_SIZE) break;
            if (in_buf->off > 0 && in_buf->len > 0) {
                memmove(in_buf->data, in_buf->data + in_buf->off, in_buf->len);
                in_buf->off = 0;
            } else if (in_buf->len == 0) {
                in_buf->off = 0;
            }
            size_t avail = RELAY_BUF_SIZE - in_buf->len;
            ssize_t n = read(ep->fd, in_buf->data + in_buf->len, avail);
            if (n > 0) {
                in_buf->len += (size_t)n;
                if (peer->fd >= 0 && !peer->shut_out) {
                    if (drain_buf(peer->fd, in_buf) < 0) {
                        close_pair(epfd, p);
                        return;
                    }
                }
            } else if (n == 0) {
                ep->eof_in = 1;
                break;
            } else if (errno == EAGAIN || errno == EWOULDBLOCK) {
                break;
            } else {
                close_pair(epfd, p);
                return;
            }
        }
    }

    if ((ev & EPOLLOUT) && out_buf->len > 0 && !ep->shut_out) {
        if (drain_buf(ep->fd, out_buf) < 0) {
            close_pair(epfd, p);
            return;
        }
    }

    if ((ev & EPOLLHUP) && ep->eof_in == 0 && (ep->is_client ? p->u2c.len : p->c2u.len) == 0) {
        ep->eof_in = 1;
    }

    refresh_pair_events(epfd, p);
}

static int run_epoll_relay(int listen_fd, const char *target_unix_sock, int client_is_tcp, pid_t watch_pid, int sig_rd_fd) {
    (void)set_nonblock(listen_fd);
    int epfd = epoll_create1(EPOLL_CLOEXEC);
    if (epfd < 0) return 1;

    struct endp listen_ep;
    memset(&listen_ep, 0, sizeof(listen_ep));
    listen_ep.fd = listen_fd;

    struct epoll_event ev;
    memset(&ev, 0, sizeof(ev));
    ev.events = EPOLLIN;
    ev.data.ptr = &listen_ep;
    if (epoll_ctl(epfd, EPOLL_CTL_ADD, listen_fd, &ev) < 0) {
        close(epfd);
        return 1;
    }

    struct endp sig_ep;
    memset(&sig_ep, 0, sizeof(sig_ep));
    sig_ep.fd = sig_rd_fd;
    if (sig_rd_fd >= 0) {
        struct epoll_event sev = {.events = EPOLLIN, .data.ptr = &sig_ep};
        if (epoll_ctl(epfd, EPOLL_CTL_ADD, sig_rd_fd, &sev) < 0) {
            close(epfd);
            return 1;
        }
    }

    struct epoll_event events[MAX_EVENTS];
    for (;;) {
        if (watch_pid > 0 && g_child_exited) {
            break;
        }
        int n = epoll_wait(epfd, events, MAX_EVENTS, -1);
        if (n < 0) {
            if (errno == EINTR) continue;
            break;
        }
        for (int i = 0; i < n; i++) {
            struct endp *ep = (struct endp *)events[i].data.ptr;
            if (ep == &sig_ep) {
                break;
            } else if (ep == &listen_ep) {
                for (;;) {
                    int cfd = accept4(listen_fd, NULL, NULL, SOCK_NONBLOCK | SOCK_CLOEXEC);
                    if (cfd < 0) {
                        if (errno == EAGAIN || errno == EWOULDBLOCK) break;
                        break;
                    }
                    if (client_is_tcp) enable_tcp_nodelay(cfd);

                    int ufd = connect_unix_nonblock(target_unix_sock);
                    if (ufd < 0) {
                        close(cfd);
                        continue;
                    }
                    struct conn_pair *p = calloc(1, sizeof(*p));
                    if (!p) {
                        close(cfd);
                        close(ufd);
                        continue;
                    }
                    p->client.fd = cfd;
                    p->client.pair = p;
                    p->client.is_client = 1;
                    p->client.events = EPOLLIN | EPOLLRDHUP;

                    p->upstream.fd = ufd;
                    p->upstream.pair = p;
                    p->upstream.is_client = 0;
                    p->upstream.events = EPOLLIN | EPOLLOUT | EPOLLRDHUP;

                    struct epoll_event cev = {.events = p->client.events, .data.ptr = &p->client};
                    struct epoll_event uev = {.events = p->upstream.events, .data.ptr = &p->upstream};
                    if (epoll_ctl(epfd, EPOLL_CTL_ADD, cfd, &cev) < 0 ||
                        epoll_ctl(epfd, EPOLL_CTL_ADD, ufd, &uev) < 0) {
                        close_pair(epfd, p);
                        continue;
                    }
                }
            } else {
                handle_endpoint_io(epfd, ep, events[i].events);
            }
        }
    }

    close(epfd);
    return 0;
}

static int run_internal_sandbox_relay(int argc, char **argv) {
    int cmd_idx = 2;
    if (cmd_idx < argc && strcmp(argv[cmd_idx], "--") == 0) cmd_idx++;
    if (cmd_idx >= argc) return 2;

    int lfd = socket(AF_INET, SOCK_STREAM, 0);
    if (lfd < 0) {
        perror("socket 127.0.0.1:18080");
        return 1;
    }
    int one = 1;
    (void)setsockopt(lfd, SOL_SOCKET, SO_REUSEADDR, &one, sizeof(one));
    enable_tcp_nodelay(lfd);

    struct sockaddr_in sin;
    memset(&sin, 0, sizeof(sin));
    sin.sin_family = AF_INET;
    sin.sin_port = htons((uint16_t)SANDBOX_TCP_PORT);
    sin.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    if (bind(lfd, (struct sockaddr *)&sin, sizeof(sin)) < 0) {
        perror("bind 127.0.0.1:18080");
        close(lfd);
        return 1;
    }
    if (listen(lfd, 256) < 0) {
        perror("listen 127.0.0.1:18080");
        close(lfd);
        return 1;
    }

    pid_t relay_pid = fork();
    if (relay_pid < 0) {
        perror("fork relay");
        close(lfd);
        return 1;
    }
    if (relay_pid == 0) {
        (void)prctl(PR_SET_PDEATHSIG, SIGTERM);
        if (getppid() == 1) _exit(0);
        int devnull = open("/dev/null", O_RDWR);
        if (devnull >= 0) {
            dup2(devnull, STDIN_FILENO);
            dup2(devnull, STDOUT_FILENO);
            dup2(devnull, STDERR_FILENO);
            if (devnull > STDERR_FILENO) close(devnull);
        }
        set_cloexec(lfd);
        (void)signal(SIGPIPE, SIG_IGN);
        int rc = run_epoll_relay(lfd, SANDBOX_GW_SOCK, 1, 0, -1);
        close(lfd);
        _exit(rc);
    }

    close(lfd);
    setenv("OPENAI_BASE_URL", "http://127.0.0.1:18080/v1", 1);
    setenv("OPENAI_API_KEY", "omarchy-sandbox-token", 1);
    setenv("ANTHROPIC_BASE_URL", "http://127.0.0.1:18080", 1);
    setenv("ANTHROPIC_AUTH_TOKEN", "omarchy-sandbox-token", 1);

    execvp(argv[cmd_idx], &argv[cmd_idx]);
    perror("execvp sandbox cmd");
    kill(relay_pid, SIGTERM);
    return 127;
}

static void print_usage(FILE *stream) {
    fprintf(
        stream,
        "Usage: omarchy-sandbox-run [--net none|gateway-only] [--uid user] [--workspace dir]... [--cache dir]... [--chdir dir] -- cmd...\n"
        "\n"
        "Nomarchy Bubblewrap workspace sandbox launcher (masks /data/agent-accounts & ~/.ssh).\n"
        "Options:\n"
        "  --net <mode>       none (default, zero-fork C exec) or gateway-only (native C epoll relay -> Caddy UNIX socket)\n"
        "  --uid <user|uid>   Drop privileges to target user/UID (requires root)\n"
        "  --workspace <dir>  Read-write bind mount (max %d; allowed: /data/workspaces/, /home/, /tmp/);\n"
        "                     auto-binds safe Git worktree metadata while keeping hooks/config read-only\n"
        "  --rw <dir>         Alias for --workspace <dir>\n"
        "  --cache <dir>      Read-write shared cache bind mount (max %d; allowed: /data/cache/)\n"
        "  --chdir <dir>      Working directory inside sandbox (allowed: /data/workspaces/, /home/, /tmp/)\n"
        "  -h, --help         Show this help and exit\n",
        MAX_WORKSPACES, MAX_CACHES
    );
}

static void push_setenv(char **bargv, size_t *pos, const char *key, const char *val) {
    bargv[(*pos)++] = "--setenv";
    bargv[(*pos)++] = (char *)key;
    bargv[(*pos)++] = (char *)val;
}

static char **build_bwrap_argv(
    char workspaces[][PATH_MAX],
    size_t n_ws,
    char caches[][PATH_MAX],
    size_t n_caches,
    char auto_binds[][PATH_MAX],
    size_t n_auto,
    char auto_ro_binds[][PATH_MAX],
    size_t n_auto_ro,
    const char *chdir_path,
    const char *orig_home,
    const char *host_gw_sock,
    const char *relay_exe,
    char **cmd_argv,
    int n_cmd
) {
    static const char *const head_args[] = {
        "bwrap", "--ro-bind", "/", "/", "--dev", "/dev", "--proc", "/proc",
        "--tmpfs", "/tmp", "--tmpfs", "/run",
        "--dir", "/tmp/sandbox-home",
        "--dir", "/tmp/sandbox-home/.cache",
        "--dir", "/tmp/sandbox-home/.config",
        "--dir", "/tmp/sandbox-home/.local",
        "--dir", "/tmp/sandbox-home/.local/state",
        "--dir", "/tmp/sandbox-home/.cargo"
    };
    static const char *const tail_args[] = {
        "--unshare-all", "--die-with-parent", "--new-session", "--"
    };

    struct stat st;
    int hide_accounts = (lstat("/data/agent-accounts", &st) == 0);

    static char dot_ssh[PATH_MAX + 16];
    static char dot_gitconfig[PATH_MAX + 32];
    int hide_ssh = 0;
    int mount_gitconfig = 0;
    if (orig_home && orig_home[0] == '/') {
        int ns = snprintf(dot_ssh, sizeof(dot_ssh), "%s/.ssh", orig_home);
        if (ns > 0 && (size_t)ns < sizeof(dot_ssh) && lstat(dot_ssh, &st) == 0) {
            hide_ssh = 1;
        }
        int ng = snprintf(dot_gitconfig, sizeof(dot_gitconfig), "%s/.gitconfig", orig_home);
        if (ng > 0 && (size_t)ng < sizeof(dot_gitconfig) && stat(dot_gitconfig, &st) == 0 && S_ISREG(st.st_mode)) {
            mount_gitconfig = 1;
        }
    }

    int gateway = (host_gw_sock != NULL);
    int has_chdir = (chdir_path != NULL && chdir_path[0] != '\0');
    size_t nhead = sizeof(head_args) / sizeof(head_args[0]);
    size_t ntail = sizeof(tail_args) / sizeof(tail_args[0]);
    size_t n_env_vars = 11; /* 6 core XDG/HOME + 5 language cache env vars */
    size_t total = nhead
        + (n_ws + n_caches + n_auto + n_auto_ro) * 3
        + (mount_gitconfig ? 3 : 0)
        + (hide_accounts ? 4 : 0)
        + (hide_ssh ? 4 : 0)
        + (gateway ? 5 : 0)
        + (has_chdir ? 2 : 0)
        + (n_env_vars * 3)
        + ntail
        + (gateway ? 3 : 0)
        + (size_t)n_cmd
        + 8;

    char **bargv = calloc(total, sizeof(char *));
    if (!bargv) return NULL;

    size_t pos = 0;
    for (size_t i = 0; i < nhead; i++)
        bargv[pos++] = (char *)head_args[i];
    if (mount_gitconfig) {
        bargv[pos++] = "--ro-bind";
        bargv[pos++] = dot_gitconfig;
        bargv[pos++] = "/tmp/sandbox-home/.gitconfig";
    }
    for (size_t i = 0; i < n_ws; i++) {
        bargv[pos++] = "--bind";
        bargv[pos++] = workspaces[i];
        bargv[pos++] = workspaces[i];
    }
    for (size_t i = 0; i < n_auto; i++) {
        bargv[pos++] = "--bind";
        bargv[pos++] = auto_binds[i];
        bargv[pos++] = auto_binds[i];
    }
    for (size_t i = 0; i < n_auto_ro; i++) {
        bargv[pos++] = "--ro-bind";
        bargv[pos++] = auto_ro_binds[i];
        bargv[pos++] = auto_ro_binds[i];
    }
    for (size_t i = 0; i < n_caches; i++) {
        bargv[pos++] = "--bind";
        bargv[pos++] = caches[i];
        bargv[pos++] = caches[i];
    }
    if (hide_accounts) {
        bargv[pos++] = "--perms";
        bargv[pos++] = "0000";
        bargv[pos++] = "--tmpfs";
        bargv[pos++] = "/data/agent-accounts";
    }
    if (hide_ssh) {
        bargv[pos++] = "--perms";
        bargv[pos++] = "0000";
        bargv[pos++] = "--tmpfs";
        bargv[pos++] = dot_ssh;
    }
    if (gateway) {
        bargv[pos++] = "--dir";
        bargv[pos++] = "/run/omarchy-sandbox";
        bargv[pos++] = "--bind";
        bargv[pos++] = (char *)host_gw_sock;
        bargv[pos++] = (char *)SANDBOX_GW_SOCK;
    }
    if (has_chdir) {
        bargv[pos++] = "--chdir";
        bargv[pos++] = (char *)chdir_path;
    }

    push_setenv(bargv, &pos, "HOME", "/tmp/sandbox-home");
    push_setenv(bargv, &pos, "TMPDIR", "/tmp");
    push_setenv(bargv, &pos, "XDG_CACHE_HOME", "/tmp/sandbox-home/.cache");
    push_setenv(bargv, &pos, "XDG_CONFIG_HOME", "/tmp/sandbox-home/.config");
    push_setenv(bargv, &pos, "XDG_STATE_HOME", "/tmp/sandbox-home/.local/state");
    push_setenv(bargv, &pos, "PYTHONPYCACHEPREFIX", "/tmp/sandbox-home/.cache/pycache");
    push_setenv(bargv, &pos, "CARGO_HOME", pick_cache_env("CARGO_HOME", "cargo", "/tmp/sandbox-home/.cargo", caches, n_caches, workspaces, n_ws));
    push_setenv(bargv, &pos, "UV_CACHE_DIR", pick_cache_env("UV_CACHE_DIR", "uv", "/tmp/sandbox-home/.cache/uv", caches, n_caches, workspaces, n_ws));
    push_setenv(bargv, &pos, "PIP_CACHE_DIR", pick_cache_env("PIP_CACHE_DIR", "pip", "/tmp/sandbox-home/.cache/pip", caches, n_caches, workspaces, n_ws));
    push_setenv(bargv, &pos, "NPM_CONFIG_CACHE", pick_cache_env("NPM_CONFIG_CACHE", "npm", "/tmp/sandbox-home/.cache/npm", caches, n_caches, workspaces, n_ws));
    push_setenv(bargv, &pos, "GOCACHE", pick_cache_env("GOCACHE", "go", "/tmp/sandbox-home/.cache/go", caches, n_caches, workspaces, n_ws));

    for (size_t i = 0; i < ntail; i++)
        bargv[pos++] = (char *)tail_args[i];
    if (gateway) {
        bargv[pos++] = (char *)relay_exe;
        bargv[pos++] = "--__sandbox-relay";
        bargv[pos++] = "--";
    }
    for (int i = 0; i < n_cmd; i++)
        bargv[pos++] = cmd_argv[i];
    bargv[pos] = NULL;
    return bargv;
}

int main(int argc, char **argv) {
    if (argc >= 2 && strcmp(argv[1], "--__sandbox-relay") == 0) {
        return run_internal_sandbox_relay(argc, argv);
    }

    const char *net_mode = "none";
    const char *target_uid = NULL;
    char workspaces[MAX_WORKSPACES][PATH_MAX];
    char caches[MAX_CACHES][PATH_MAX];
    char auto_binds[MAX_AUTO_BINDS][PATH_MAX];
    char auto_ro_binds[MAX_AUTO_BINDS][PATH_MAX];
    char chdir_path[PATH_MAX];
    chdir_path[0] = '\0';
    size_t n_ws = 0;
    size_t n_caches = 0;
    size_t n_auto = 0;
    size_t n_auto_ro = 0;
    int idx = 1;

    while (idx < argc) {
        if (strcmp(argv[idx], "-h") == 0 || strcmp(argv[idx], "--help") == 0) {
            print_usage(stdout);
            return 0;
        } else if (strcmp(argv[idx], "--net") == 0) {
            if (idx + 1 >= argc) {
                fprintf(stderr, "--net requires none|gateway-only\n");
                return 2;
            }
            net_mode = argv[idx + 1];
            idx += 2;
        } else if (strcmp(argv[idx], "--uid") == 0) {
            if (idx + 1 >= argc) {
                fprintf(stderr, "--uid requires user or uid\n");
                return 2;
            }
            target_uid = argv[idx + 1];
            idx += 2;
        } else if (strcmp(argv[idx], "--workspace") == 0 || strcmp(argv[idx], "--rw") == 0) {
            if (idx + 1 >= argc) {
                fprintf(stderr, "%s requires directory path\n", argv[idx]);
                return 2;
            }
            if (add_workspace(argv[idx + 1], workspaces, &n_ws) != 0)
                return 2;
            idx += 2;
        } else if (strncmp(argv[idx], "--workspace=", 12) == 0) {
            if (add_workspace(argv[idx] + 12, workspaces, &n_ws) != 0)
                return 2;
            idx += 1;
        } else if (strncmp(argv[idx], "--rw=", 5) == 0) {
            if (add_workspace(argv[idx] + 5, workspaces, &n_ws) != 0)
                return 2;
            idx += 1;
        } else if (strcmp(argv[idx], "--cache") == 0) {
            if (idx + 1 >= argc) {
                fprintf(stderr, "--cache requires directory path\n");
                return 2;
            }
            if (add_cache(argv[idx + 1], caches, &n_caches) != 0)
                return 2;
            idx += 2;
        } else if (strncmp(argv[idx], "--cache=", 8) == 0) {
            if (add_cache(argv[idx] + 8, caches, &n_caches) != 0)
                return 2;
            idx += 1;
        } else if (strcmp(argv[idx], "--chdir") == 0) {
            if (idx + 1 >= argc) {
                fprintf(stderr, "--chdir requires directory path\n");
                return 2;
            }
            if (set_chdir_target(argv[idx + 1], chdir_path, sizeof(chdir_path)) != 0)
                return 2;
            idx += 2;
        } else if (strncmp(argv[idx], "--chdir=", 8) == 0) {
            if (set_chdir_target(argv[idx] + 8, chdir_path, sizeof(chdir_path)) != 0)
                return 2;
            idx += 1;
        } else if (strcmp(argv[idx], "--") == 0) {
            idx++;
            break;
        } else {
            break;
        }
    }

    if (idx >= argc) {
        print_usage(stderr);
        return 2;
    }

    int is_gateway = (strcmp(net_mode, "gateway-only") == 0);
    if (!is_gateway && strcmp(net_mode, "none") != 0) {
        fprintf(stderr, "E_POLICY_DENIED: unsupported --net=%s\n", net_mode);
        return 2;
    }

    uid_t uid = 0;
    gid_t gid = 0;
    char orig_home[PATH_MAX];
    orig_home[0] = '\0';
    int has_uid = (target_uid != NULL && target_uid[0] != '\0');
    if (has_uid) {
        if (geteuid() != 0) {
            fprintf(stderr, "E_SANDBOX_ROOT_REQUIRED: --uid requires root\n");
            return 1;
        }
        if (resolve_uid_gid(target_uid, &uid, &gid, orig_home, sizeof(orig_home)) != 0)
            return 1;
    } else {
        resolve_caller_home(orig_home, sizeof(orig_home));
    }

    collect_worktree_auto_binds(workspaces, n_ws, auto_binds, &n_auto, auto_ro_binds, &n_auto_ro);

    char self_exe[PATH_MAX];
    resolve_self_exe(self_exe, sizeof(self_exe));

    if (!is_gateway) {
        if (has_uid) {
            if (setgroups(0, NULL) != 0 || setgid(gid) != 0 || setuid(uid) != 0) {
                perror("privilege drop");
                return 1;
            }
        }
        char **bargv = build_bwrap_argv(
            workspaces, n_ws, caches, n_caches, auto_binds, n_auto, auto_ro_binds, n_auto_ro,
            chdir_path, orig_home, NULL, self_exe, &argv[idx], argc - idx
        );
        if (!bargv) {
            perror("calloc");
            return 1;
        }
        execvp("bwrap", bargv);
        perror("execvp bwrap");
        free(bargv);
        return 127;
    }

    struct stat gw_st;
    if (stat(DEFAULT_GATEWAY_SOCK, &gw_st) != 0 || !S_ISSOCK(gw_st.st_mode)) {
        fprintf(stderr, "E_EGRESS_SOCK_MISSING: %s\n", DEFAULT_GATEWAY_SOCK);
        return 1;
    }

    if (!has_uid) {
        char **bargv = build_bwrap_argv(
            workspaces, n_ws, caches, n_caches, auto_binds, n_auto, auto_ro_binds, n_auto_ro,
            chdir_path, orig_home, DEFAULT_GATEWAY_SOCK, self_exe, &argv[idx], argc - idx
        );
        if (!bargv) {
            perror("calloc");
            return 1;
        }
        execvp("bwrap", bargv);
        perror("execvp bwrap");
        free(bargv);
        return 127;
    }

    /* Privileged --uid bridge: listen on owned unix socket and forward to Caddy socket cleanly */
    char bridge_dir[] = "/run/omarchy-sandbox-bridge.XXXXXX";
    if (!mkdtemp(bridge_dir)) {
        perror("mkdtemp bridge");
        return 1;
    }
    if (chmod(bridge_dir, 0755) != 0 || chown(bridge_dir, uid, gid) != 0) {
        perror("bridge dir perms");
        rmdir(bridge_dir);
        return 1;
    }
    char host_sock[PATH_MAX];
    snprintf(host_sock, sizeof(host_sock), "%s/gw.sock", bridge_dir);

    int lfd = socket(AF_UNIX, SOCK_STREAM | SOCK_CLOEXEC, 0);
    if (lfd < 0) {
        perror("bridge socket");
        rmdir(bridge_dir);
        return 1;
    }
    struct sockaddr_un addr;
    memset(&addr, 0, sizeof(addr));
    addr.sun_family = AF_UNIX;
    memcpy(addr.sun_path, host_sock, strlen(host_sock) + 1);
    if (bind(lfd, (struct sockaddr *)&addr, sizeof(addr)) != 0 ||
        chmod(host_sock, 0600) != 0 ||
        chown(host_sock, uid, gid) != 0 ||
        listen(lfd, 128) != 0) {
        perror("bridge bind/listen");
        close(lfd);
        unlink(host_sock);
        rmdir(bridge_dir);
        return 1;
    }

    int sig_pipe[2] = {-1, -1};
    if (pipe2(sig_pipe, O_NONBLOCK | O_CLOEXEC) != 0) {
        perror("pipe2");
        close(lfd);
        unlink(host_sock);
        rmdir(bridge_dir);
        return 1;
    }
    g_sig_pipe_wr = sig_pipe[1];

    struct sigaction sa;
    memset(&sa, 0, sizeof(sa));
    sa.sa_handler = on_sigchld;
    sigemptyset(&sa.sa_mask);
    sa.sa_flags = SA_NOCLDSTOP;
    sigaction(SIGCHLD, &sa, NULL);
    signal(SIGPIPE, SIG_IGN);

    pid_t child = fork();
    if (child < 0) {
        perror("fork bwrap child");
        close(sig_pipe[0]);
        close(sig_pipe[1]);
        close(lfd);
        unlink(host_sock);
        rmdir(bridge_dir);
        return 1;
    }
    if (child == 0) {
        close(sig_pipe[0]);
        close(sig_pipe[1]);
        close(lfd);
        if (setgroups(0, NULL) != 0 || setgid(gid) != 0 || setuid(uid) != 0) {
            perror("privilege drop");
            _exit(1);
        }
        char **bargv = build_bwrap_argv(
            workspaces, n_ws, caches, n_caches, auto_binds, n_auto, auto_ro_binds, n_auto_ro,
            chdir_path, orig_home, host_sock, self_exe, &argv[idx], argc - idx
        );
        if (!bargv) _exit(1);
        execvp("bwrap", bargv);
        perror("execvp bwrap");
        _exit(127);
    }

    (void)run_epoll_relay(lfd, DEFAULT_GATEWAY_SOCK, 0, child, sig_pipe[0]);
    close(sig_pipe[0]);
    close(sig_pipe[1]);
    g_sig_pipe_wr = -1;
    close(lfd);

    int status = 0;
    while (waitpid(child, &status, 0) < 0 && errno == EINTR) {}
    unlink(host_sock);
    rmdir(bridge_dir);

    if (WIFEXITED(status)) return WEXITSTATUS(status);
    if (WIFSIGNALED(status)) return 128 + WTERMSIG(status);
    return 1;
}
