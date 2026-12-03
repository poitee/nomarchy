---
name: nomarchy
description: Work safely and effectively with Nomarchy — an independent, unofficial headless Arch Linux server OS for local AI and isolated multi-agent engineering workspaces (not affiliated with Omarchy).
---

# Nomarchy Architecture & Operations Skill

## 1. Identity & Non-Affiliation Boundary

- **Nomarchy is NOT Omarchy.** Nomarchy (`nomarchy-server`) is an independent, unofficial community headless Arch Linux server OS tuned for local inference hosts and isolated multi-agent workspaces. It is **not** affiliated with, endorsed by, sponsored by, or maintained by Omarchy (`omacom/omarchy`), Basecamp, or 37signals.
- **Compatibility Paths (DO NOT RENAME):** Internal filesystem paths, binary names, systemd unit filenames, system user names, and JSON schemas retain `omarchy-*` / `/usr/share/omarchy` naming strictly for interoperability with upstream Arch/`pkgs.omarchy.org` packages and local AI ecosystem tools:
  - `/usr/share/omarchy/`, `/usr/lib/omarchy/server/`
  - `/etc/omarchy-edition`, `/etc/omarchy-server-roles`, `/etc/omarchy-egress/`, `/etc/omarchy-nftables.conf`
  - `omarchy.slice`, `omarchy-inference.slice`, `omarchy-agents.slice`, `omarchy-agents-jobs.slice`
  - `omarchy-egress-caddy.service`, `omarchy-split-lock-reap.service`, `omarchy-update-boot-check.service`
  - `omarchy-edition`, `omarchy-edition-server`, `omarchy-server-status`, `omarchy-worktree`, `omarchy-sandbox-run`
  - Machine-readable JSON schemas: `edition/1`, `server-status/1`, `nomarchy-host/1`, `nomarchy-doctor/1`, `nomarchy-actions/1`.

---

## 2. System Architecture Overview

```text
Direct UEFI UKI (/boot/EFI/BOOT/BOOTX64.EFI; ALL_kver="/boot/vmlinuz-linux-omarchy", zstd initramfs + omarchy-device-lockdown + omarchy-server-slim)
  ├── /       (Btrfs @, @home, @omarchy-state, @snapshots — pre-upgrade snapper snapshots)
  └── /data   (ext4 -O fast_commit, noatime, commit=60 — low-tail Git/SQLite/container I/O)
        ├── /data/workspaces/       (per-task Git worktrees + bind-mounted agent sandboxes)
        ├── /data/agent-accounts/   (0700 admin/owner credentials — ALWAYS masked --perms 0000 --tmpfs in sandboxes)
        ├── /data/{models,local-ai}/(local GGUF/model storage & 0xSero/harness-bridge stack)
        └── /data/{docker,containerd,cache}/  (docker/containerd populated only with inference role)

Systemd Cgroup v2 Slice Hierarchy (/etc/omarchy-server-roles -> omarchy-server-calc-limits)
  └── omarchy.slice
        ├── omarchy-inference.slice      (MemoryLow/High reserved for LLM inference; inference role)
        └── omarchy-agents.slice         (MemoryMax bounded by RAM - reserve)
              └── omarchy-agents-jobs.slice  (per-job CPUQuota, ManagedOOMMemoryPressure=kill)
```

### Core Security & Isolation Layers
1. **Zero-`0666` Device Lockdown:** `sync-device-lockdown` writes `/etc/udev/rules.d/50-udev-default.rules` and `static-nodes-permissions.conf` forcing `0660` permissions on `/dev/kvm`, `vhost-net`, `vhost-vsock`, `vsock`, `dri/renderD*`, `kfd`, `accel/*`, and `dma_heap/*`. The `omarchy-device-lockdown` mkinitcpio hook bakes these into the UKI, `default/libalpm/hooks/75-nomarchy-device-lockdown.hook` re-syncs them before `90-mkinitcpio-install.hook` whenever `systemd` updates udev/tmpfiles rules, and `omarchy-update-boot-check.service` validates them at boot.
2. **Zero-Fork C Bubblewrap Sandbox (`omarchy-sandbox-run`):** `lib/server/omarchy-sandbox-run.c` validates `--workspace` / `--rw` paths via `realpath()` against **only** `/data/workspaces/...`, `/home/...`, or `/tmp/...` (up to 8 mounts), masks `/data/agent-accounts` with `--perms 0000 --tmpfs /data/agent-accounts`, unshares namespaces (`--unshare-all --die-with-parent --new-session`), and directly `execvp`s `bwrap` for `--net none`.
3. **Zero-Trust Egress Broker (`--net gateway-only`):** Delegates to `omarchy-sandbox-run.sh`, bridging sandbox loopback `127.0.0.1:18080` over `socat` -> `/run/omarchy-egress/gateway.sock` -> `omarchy-egress-caddy.service` (Caddy v2.11 UNIX-socket proxy from `/etc/omarchy-egress/Caddyfile` or `worker.env`). In `worker.env` / `egress-caddy-run`, `OMARCHY_EGRESS_ALLOW_INSECURE_HTTP=1` and the `omarchy-lan-bench` fallback token apply **only** to loopback endpoints (`127.0.0.1`, `[::1]`, `localhost`); remote endpoints require `https://` (unless `OMARCHY_EGRESS_ALLOW_NON_LOOPBACK_HTTP=1`) plus `OMARCHY_EGRESS_REMOTE_WORKER_TOKEN` or `LoadCredentialEncrypted=omarchy.egress.remote_worker_token`.
4. **Conflict-Free Firewall, Portable Admin Access & UKI:** `nftables.service` loads `/etc/omarchy-nftables.conf` via `/etc/systemd/system/nftables.service.d/10-nomarchy.conf` (zero Pacman conflict with Arch `nftables`, preserving Docker/Tailscale `iptables-nft`), paired with key-only AEAD OpenSSH (`05-omarchy-server-fast.conf`), `@wheel` `nproc` limits, `omarchy-ai-ops` tmpfiles ownership (`/run/omarchy-openclaw`), custom `OMARCHY_ADMIN_USER` image support, `zram` (`lz4`), and dynamic Direct-UKI presets (`ALL_kver="/boot/vmlinuz-linux-omarchy"`, `0` `limine*` hooks).
5. **Conditional Docker & Strict Package Split:** `server-base` and `agent-worker` roles are genuinely Docker-free end-to-end — Docker packages (`docker`, `containerd`, `docker-buildx`, `docker-compose`) and `docker.socket` are installed and enabled **only** when the `inference` role is enabled (`20` packages in `omarchy-server-extra.packages`).

---

## 3. Agent Operating Cookbook (Running ON a Nomarchy Host)

All inspection and operational primitives work **non-interactively with zero TTY required**:

### A. Probe Host State, Health, & Maintenance First
Before launching parallel agent jobs or heavy builds, inspect host readiness and headroom:

```bash
nomarchy doctor --json       # Exit 0 if healthy, 1 if failed units or lockdown violations (schema: nomarchy-doctor/1)
nomarchy status --json       # Full HostSnapshot JSON: CPU, RAM, zram, disks, GPUs, slices, roles (schema: nomarchy-host/1)
omarchy-server-status --json # Fast (<400ms) telemetry & maintenance state (schema: server-status/1)
omarchy-edition --json       # Confirms {"schema":"edition/1","edition":"server",...}
nomarchy actions --json      # Machine-readable catalog of all 79 TUI actions (schema: nomarchy-actions/1)
nomarchy skill               # Prints this skills.md from anywhere on the host
```

> **Note:** Running bare `nomarchy` without a TTY returns exit code `2` cleanly with non-TTY CLI instructions. Use `--demo` with `status` or `doctor` in CI/sandboxes without host `/proc` expectations.

### B. Isolate Agent Work with Per-Task Git Worktrees
Never run concurrent agents inside the same working directory. Allocate an `ext4 -O fast_commit` worktree under `/data/workspaces`:

```bash
nomarchy worktree create /data/workspaces/myrepo agent-task-1 HEAD
# Work inside /data/workspaces/agent-task-1 (per-worktree fsmonitor + untrackedCache pre-enabled)
nomarchy worktree list /data/workspaces/myrepo
nomarchy worktree remove /data/workspaces/myrepo agent-task-1   # Stops fsmonitor--daemon cleanly; zero orphans
```
*(Underlying binary: `omarchy-worktree` / `/usr/share/omarchy/bin/omarchy-worktree`.)*

### C. Run Untrusted or Bounded Commands Inside the Sandbox
Use `nomarchy sandbox` (which delegates directly to `omarchy-sandbox-run`):

```bash
# Offline execution (--net none, C fast-path, ~9-13ms overhead):
nomarchy sandbox --net none --workspace /data/workspaces/agent-task-1 -- cargo test

# Filtered inference/gateway access over UNIX-socket proxy (--net gateway-only):
nomarchy sandbox --net gateway-only --workspace /data/workspaces/agent-task-1 -- python3 run_eval.py
```

- Only `/data/workspaces/...`, `/home/...`, and `/tmp/...` subdirectories are allowed with `--workspace` / `--rw`. Attempting to bind `/etc` or `/` exits with `2` (`E_POLICY_DENIED`).
- Running multiple sub-steps inside an existing sandbox: `/data/agent-accounts` is unreadable by design (`Permission denied` or empty tmpfs). Do not work around this.

### D. Respect Maintenance & Slice Bounds
- Check `maintenance.state` (`normal` vs `maintenance`) and `reboot_required` in `nomarchy status --json` or `omarchy-server-status --json`. Defer mutating package upgrades when maintenance mode is active.
- Check `slices` in `nomarchy status --json` so agent worker concurrency fits within `omarchy-agents-jobs.slice` `MemoryMax` and `CPUQuota`.

---

## 4. Hard Safety Invariants (DO NOT VIOLATE)

1. **Never bypass `/data/agent-accounts` isolation:** Do not read, copy, `chmod`, or mount `/data/agent-accounts` into agent contexts.
2. **Never weaken device lockdown:** Do not set `/dev/kvm`, `vhost-*`, `vsock`, `kfd`, or `dri/renderD*` to `0666` or remove `/etc/udev/rules.d/50-udev-default.rules`. Validate with `sudo /usr/lib/omarchy/server/sync-device-lockdown --validate-only --require-tmpfiles --audit-live-nodes`.
3. **Never leak GUI or Docker into `server-base` / `agent-worker`:** `omarchy-dev-check-server-packages` enforces zero desktop packages globally and zero Docker in base/worker manifests.
4. **Never break JSON contracts or SSH wrappers:** Preserve schemas `edition/1`, `server-status/1`, `nomarchy-host/1`, `nomarchy-doctor/1`, `nomarchy-actions/1`, and byte-clean non-interactive `ssh`/`scp`/`rsync` execution in `lib/server/ssh-login-wrapper`.
5. **Never restart `sshd` or flush Docker/Tailscale tables blindly:** `/etc/omarchy-nftables.conf` (loaded via `nftables.service.d/10-nomarchy.conf`) scopes only to `table inet filter`, and `nomarchy-server` `backup=()` protects `/etc/*` overrides across upgrades.

---

## 5. Contributor Map (Working IN the Nomarchy Repository)

| Area | Key Files | Local Verification |
|---|---|---|
| **Management TUI & CLI (`nomarchy`)** | `tui/src/{main,app,actions,menu,system,theme,ui}.rs`, `tui/Cargo.toml`, `bin/nomarchy` | `cargo test --locked --manifest-path tui/Cargo.toml`<br>`cargo clippy --locked --all-targets --manifest-path tui/Cargo.toml -- -D warnings`<br>`cargo build --release --locked --manifest-path tui/Cargo.toml` |
| **Sandbox Launcher (C + Bash)** | `lib/server/omarchy-sandbox-run.c`, `lib/server/omarchy-sandbox-run.sh` | `gcc -O2 -Wall -Wextra -Werror -fPIE -pie -fstack-protector-strong -D_FORTIFY_SOURCE=2 lib/server/omarchy-sandbox-run.c -o /tmp/sb && /tmp/sb --help && rm /tmp/sb` |
| **Package Split & Roles** | `install/omarchy-{base,server,server-extra}.packages`, `install/omarchy-server.dropped`, `install/server/roles/*.packages`, `bin/omarchy-dev-check-server-packages` | `./bin/omarchy-dev-check-server-packages --base install/omarchy-base.packages --skip-pacman` |
| **Device Lockdown & Initramfs** | `boot/sync-device-lockdown`, `default/libalpm/hooks/75-nomarchy-device-lockdown.hook`, `initcpio/install/omarchy-{device-lockdown,server-slim}`, `default/udev/*` | `python3 -W error -m py_compile boot/sync-device-lockdown` |
| **Cgroup Slicer, Firewall & Units** | `lib/server/omarchy-server-calc-limits`, `lib/server/update-boot-check`, `default/nftables/nftables.conf`, `default/systemd/system/{*,nftables.service.d/10-nomarchy.conf}` | `./lib/server/omarchy-server-calc-limits --roles server-base,agent-worker --json` |
| **Zero-Trust Egress (Caddy)** | `lib/server/egress-caddy-run`, `default/server/Caddyfile.{egress,serve,worker}` | `caddy adapt --config default/server/Caddyfile.egress --adapter caddyfile >/dev/null` |
| **Installer, ISO & qcow2** | `iso/nomarchy-install`, `scripts/build-server-{iso,image}.sh` | `bash -n iso/nomarchy-install scripts/build-server-{iso,image}.sh` |
| **Arch Package & Host Sync** | `packaging/nomarchy-server/{PKGBUILD,nomarchy-server.install}`, `scripts/sync-host.sh` | `(cd packaging/nomarchy-server && makepkg --printsrcinfo -p PKGBUILD >/dev/null)`<br>`./scripts/sync-host.sh --dry-run` |
| **Upstream Drift Sync** | `UPSTREAM.json`, `scripts/sync-upstream-omarchy.py`, `.github/workflows/upstream-sync.yml` | `./scripts/sync-upstream-omarchy.py --markdown` |
