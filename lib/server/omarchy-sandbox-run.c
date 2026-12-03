/* omarchy-sandbox-run: zero-overhead C launcher for --net none, fallback to bash for --net gateway-only */
#define _GNU_SOURCE
#include <errno.h>
#include <grp.h>
#include <limits.h>
#include <pwd.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/types.h>
#include <unistd.h>

#define MAX_WORKSPACES 8

static int resolve_uid_gid(const char *spec, uid_t *uid_out, gid_t *gid_out) {
    char *end = NULL;
    errno = 0;
    unsigned long val = strtoul(spec, &end, 10);
    if (errno == 0 && end != spec && *end == '\0') {
        struct passwd *pw = getpwuid((uid_t)val);
        if (!pw) {
            fprintf(stderr, "E_SANDBOX_UNKNOWN_UID: %s\n", spec);
            return -1;
        }
        *uid_out = pw->pw_uid;
        *gid_out = pw->pw_gid;
        return 0;
    }
    struct passwd *pw = getpwnam(spec);
    if (!pw) {
        fprintf(stderr, "E_SANDBOX_UNKNOWN_USER: %s\n", spec);
        return -1;
    }
    *uid_out = pw->pw_uid;
    *gid_out = pw->pw_gid;
    return 0;
}

static int is_allowed_workspace_prefix(const char *resolved) {
    return (strncmp(resolved, "/data/workspaces/", 17) == 0 && resolved[17] != '\0') ||
           (strncmp(resolved, "/home/", 6) == 0 && resolved[6] != '\0') ||
           (strncmp(resolved, "/tmp/", 5) == 0 && resolved[5] != '\0');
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

static int try_exe_rel(const char *dir, size_t dir_len, const char *rel, char *out, size_t out_sz) {
    size_t rel_len = strlen(rel);
    if (dir_len + rel_len + 1 > out_sz)
        return -1;
    memcpy(out, dir, dir_len);
    memcpy(out + dir_len, rel, rel_len + 1);
    return access(out, X_OK) == 0 ? 0 : -1;
}

static void resolve_gateway_script(char *out, size_t out_sz) {
    static const char installed_sh[] = "/usr/share/omarchy/lib/server/omarchy-sandbox-run.sh";
    if (access(installed_sh, X_OK) == 0 && sizeof(installed_sh) <= out_sz) {
        memcpy(out, installed_sh, sizeof(installed_sh));
        return;
    }

    char exe_buf[PATH_MAX];
    ssize_t len = readlink("/proc/self/exe", exe_buf, sizeof(exe_buf) - 1);
    if (len > 0 && (size_t)len < sizeof(exe_buf) - 1) {
        exe_buf[len] = '\0';
        const char *slash = strrchr(exe_buf, '/');
        if (slash) {
            size_t dir_len = (size_t)(slash - exe_buf);
            static const char *const rels[] = {
                "/omarchy-sandbox-run.sh",
                "/../lib/server/omarchy-sandbox-run.sh",
                "/lib/server/omarchy-sandbox-run.sh",
            };
            for (size_t i = 0; i < sizeof(rels) / sizeof(rels[0]); i++) {
                if (try_exe_rel(exe_buf, dir_len, rels[i], out, out_sz) == 0)
                    return;
            }
        }
    }

    if (sizeof(installed_sh) <= out_sz) {
        memcpy(out, installed_sh, sizeof(installed_sh));
    } else if (out_sz > 0) {
        out[0] = '\0';
    }
}

static void print_usage(FILE *stream) {
    fprintf(
        stream,
        "Usage: omarchy-sandbox-run [--net none|gateway-only] [--uid user] [--workspace dir]... -- cmd...\n"
        "\n"
        "Nomarchy Bubblewrap workspace sandbox launcher (masks /data/agent-accounts).\n"
        "Options:\n"
        "  --net <mode>       none (default, zero-fork C exec) or gateway-only (Caddy UNIX proxy)\n"
        "  --uid <user|uid>   Drop privileges to target user/UID (requires root)\n"
        "  --workspace <dir>  Read-write bind mount (max %d; allowed prefixes: /data/workspaces/, /home/, /tmp/)\n"
        "  --rw <dir>         Alias for --workspace <dir>\n"
        "  -h, --help         Show this help and exit\n",
        MAX_WORKSPACES
    );
}

int main(int argc, char **argv) {
    const char *net_mode = "none";
    const char *target_uid = NULL;
    char workspaces[MAX_WORKSPACES][PATH_MAX];
    size_t n_ws = 0;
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

    if (strcmp(net_mode, "gateway-only") == 0) {
        char sh_path[PATH_MAX];
        resolve_gateway_script(sh_path, sizeof(sh_path));
        argv[0] = sh_path;
        execv(sh_path, argv);
        perror("execv omarchy-sandbox-run.sh");
        return 127;
    }

    if (strcmp(net_mode, "none") != 0) {
        fprintf(stderr, "E_POLICY_DENIED: unsupported --net=%s\n", net_mode);
        return 2;
    }

    if (target_uid != NULL && target_uid[0] != '\0') {
        if (geteuid() != 0) {
            fprintf(stderr, "E_SANDBOX_ROOT_REQUIRED: --uid requires root\n");
            return 1;
        }
        uid_t uid = 0;
        gid_t gid = 0;
        if (resolve_uid_gid(target_uid, &uid, &gid) != 0)
            return 1;
        if (setgroups(0, NULL) != 0 || setgid(gid) != 0 || setuid(uid) != 0) {
            perror("privilege drop");
            return 1;
        }
    }

    static const char *const head_args[] = {
        "bwrap", "--ro-bind", "/", "/", "--dev", "/dev", "--proc", "/proc",
        "--tmpfs", "/tmp", "--tmpfs", "/run"
    };
    static const char *const tail_args[] = {
        "--unshare-all", "--die-with-parent", "--new-session", "--"
    };

    struct stat st;
    int hide_accounts = (lstat("/data/agent-accounts", &st) == 0);
    size_t nhead = sizeof(head_args) / sizeof(head_args[0]);
    size_t ntail = sizeof(tail_args) / sizeof(tail_args[0]);
    size_t ncmd = (size_t)(argc - idx);
    size_t total = nhead + (n_ws * 3) + (hide_accounts ? 4 : 0) + ntail + ncmd + 1;

    char **bargv = calloc(total, sizeof(char *));
    if (!bargv) {
        perror("calloc");
        return 1;
    }

    size_t pos = 0;
    for (size_t i = 0; i < nhead; i++)
        bargv[pos++] = (char *)head_args[i];
    for (size_t i = 0; i < n_ws; i++) {
        bargv[pos++] = "--bind";
        bargv[pos++] = workspaces[i];
        bargv[pos++] = workspaces[i];
    }
    if (hide_accounts) {
        bargv[pos++] = "--perms";
        bargv[pos++] = "0000";
        bargv[pos++] = "--tmpfs";
        bargv[pos++] = "/data/agent-accounts";
    }
    for (size_t i = 0; i < ntail; i++)
        bargv[pos++] = (char *)tail_args[i];
    for (size_t i = 0; i < ncmd; i++)
        bargv[pos++] = argv[idx + (int)i];
    bargv[pos] = NULL;

    execvp("bwrap", bargv);
    perror("execvp bwrap");
    free(bargv);
    return 127;
}
