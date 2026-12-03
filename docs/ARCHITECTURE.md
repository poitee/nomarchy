# Nomarchy Architecture

> [!IMPORTANT]
> **Independent Project — Not Omarchy:** Nomarchy is an independent, unofficial headless Arch Linux server OS and is **not** affiliated with Omarchy (`omacom/omarchy`), Basecamp, or 37signals. Internal `/usr/share/omarchy`, `/etc/omarchy-*`, and `omarchy-*` identifiers are preserved strictly for technical interoperability with upstream packages and local AI tooling.

This document gives humans and operators a clear map of how Nomarchy boots, partitions storage, isolates AI agent workspaces, enforces device permissions, and upgrades safely.

---

## 1. Host Boot, Storage, Roles & Cgroup Topology

```mermaid
flowchart TD
    UEFI["UEFI Firmware (x86_64)"] --> UKI["Direct UKI: /boot/EFI/BOOT/BOOTX64.EFI\n(ALL_kver=/boot/vmlinuz-linux-omarchy · zstd initramfs + omarchy-device-lockdown + omarchy-server-slim)"]
    UKI --> BootAudit["Boot Services\nomarchy-split-lock-reap + omarchy-update-boot-check\nomarchy-server-calc-limits (--roles /etc/omarchy-server-roles)"]
    UKI --> RootFS["/ — Btrfs (@, @home, @omarchy-state)\npre-upgrade snapper snapshots + OS configs"]
    UKI --> DataFS["/data — ext4 -O fast_commit\nnoatime, commit=60, fstrim.timer"]

    DataFS --> WS["/data/workspaces/\nper-task git worktrees"]
    DataFS --> Models["/data/models & /data/local-ai\n0xSero / GGUF weights"]
    DataFS --> Containers["/data/docker & /data/containerd\n(installed & enabled only with inference role)"]
    DataFS --> Accts["/data/agent-accounts (0700)\nmasked inside sandboxes"]

    BootAudit --> TopSlice["omarchy.slice"]
    TopSlice --> InfSlice["omarchy-inference.slice\nMemoryLow/High reserved · CPUQuota (inference role)"]
    TopSlice --> AgentSlice["omarchy-agents.slice\nMemoryMax = RAM - system - reserve"]
    AgentSlice --> JobSlice["omarchy-agents-jobs.slice\nManagedOOMMemoryPressure=kill · per-job CPUQuota"]
```

### Design Choices at a Glance
- **Why dynamic Direct UKI (`BOOTX64.EFI`) + `omarchy-server-slim`?** Eliminates bootloader menu latency and `hwdb.bin` initramfs bloat (`~8.3 s` post-loader boot in `8c/24G` KVM parity tests). `linux-omarchy.preset` pins `ALL_kver="/boot/vmlinuz-linux-omarchy"` (with `limine*` bootloader hooks removed from `omarchy-server-extra.packages` — `20` extra packages) so kernel upgrades regenerate `BOOTX64.EFI` cleanly without hardcoded kernel versions.
- **Why split `Btrfs /` + `ext4 -O fast_commit /data`?** Root stays snapshot-capable for safe OS upgrades (`snapper` + `nomarchy` Safe Snapshot Upgrade), while `/data` avoids Btrfs copy-on-write tail latency on parallel Git worktrees, SQLite WAL writes, and container image layers.
- **Why composable roles (`/etc/omarchy-server-roles`) & portable admin identities?**
  - `server-base`: Minimal headless core (`392` installed packages, zero GUI, zero Docker).
  - `agent-worker`: `bubblewrap`, `podman`, `crun`, `libkrun`/`krun`, `herdr-core`, `caddy`, `socat`, `nftables` (still zero Docker — `docker` packages and `docker.socket` are omitted completely unless `inference` is enabled).
  - `inference`: `docker`, `docker-buildx`, `docker-compose`, `docker.socket`, `nvtop`, `amdgpu_top`, `linux-omarchy-headers` for dedicated GPU/unified-RAM LLM hosts.
  - `recovery-nbde`: `clevis`, `cryptsetup`, `tpm2-tools`, `tinyssh`, `sbctl` for encrypted unlock.
  - **Portable Admin Identity:** `build-server-image.sh` supports `OMARCHY_ADMIN_USER` (default `owner`), paired with `@wheel` process limits (`99-omarchy-server.conf`) and `omarchy-ai-ops` tmpfiles ownership (`/run/omarchy-openclaw`).

---

## 2. Agent Workspace Isolation & Zero-Trust Egress

```mermaid
flowchart LR
    Task["Agent / Task Runner"] --> WT["nomarchy worktree create\n/data/workspaces/<task>\n(fsmonitor + untrackedCache + commit-graph)"]
    WT --> SB["nomarchy sandbox (omarchy-sandbox-run C binary)\nrealpath() allowlist: /data/workspaces/, /home/, /tmp/\nmasks /data/agent-accounts (--perms 0000 --tmpfs)"]

    SB -->|--net none| BwrapNone["bwrap --unshare-all\nzero network (~9-13 ms overhead)"]
    SB -->|--net gateway-only| BwrapGW["omarchy-sandbox-run.sh\n127.0.0.1:18080 -> socat"]
    BwrapGW --> Sock["/run/omarchy-egress/gateway.sock"]
    Sock --> Caddy["omarchy-egress-caddy.service\n(Caddyfile.egress / Caddyfile.worker)"]
    Caddy --> LLM["Local or Remote Inference Endpoint\n(loopback HTTP default; HTTPS+token for remote)"]
```

### Security Invariants
- **Zero-`0666` Device Nodes & ALPM Hook:** `boot/sync-device-lockdown` generates shadowed `/etc/udev/rules.d/50-udev-default.rules` and `static-nodes-permissions.conf` enforcing `0660` permissions on `/dev/kvm`, `vhost-*`, `vsock`, `dri/renderD*`, `kfd`, `accel/*`, and `dma_heap/*`. The initramfs hook enforces it before userspace starts, `default/libalpm/hooks/75-nomarchy-device-lockdown.hook` re-syncs before `90-mkinitcpio-install.hook` whenever `systemd` updates udev/tmpfiles rules, and `nomarchy doctor` / `omarchy-update-boot-check` audit it continuously.
- **C-Only Fast Path (`omarchy-sandbox-run.c`) & Loopback-Scoped Egress:** Offline (`--net none`) sandboxed commands avoid bash fork overhead completely and execute `bwrap` via direct `execvp`. In `worker.env` / [egress-caddy-run](../lib/server/egress-caddy-run), `OMARCHY_EGRESS_ALLOW_INSECURE_HTTP=1` and the `omarchy-lan-bench` fallback token are restricted to loopback endpoints (`127.0.0.1`, `[::1]`, `localhost`); non-loopback endpoints require `https://` (unless `OMARCHY_EGRESS_ALLOW_NON_LOOPBACK_HTTP=1`) and an explicit `OMARCHY_EGRESS_REMOTE_WORKER_TOKEN` or systemd credential.
- **Default-Deny Conflict-Free Firewall (`nftables`):** [default/nftables/nftables.conf](../default/nftables/nftables.conf) installs to `/etc/omarchy-nftables.conf` and is loaded by `/etc/systemd/system/nftables.service.d/10-nomarchy.conf` (`default/systemd/system/nftables.service.d/10-nomarchy.conf`) with zero Pacman collision against Arch's `/etc/nftables.conf`, establishing `table inet filter` (`lo`, `tailscale0`, ICMP/ICMPv6, OpenSSH, WireGuard `41641/udp`) while leaving Docker/Tailscale `iptables-nft` rules untouched.
- **Hardened SSH + Byte-Clean Non-TTY Execution:** [05-omarchy-server-fast.conf](../default/ssh/05-omarchy-server-fast.conf) pins AEAD ciphers without DNS/GSSAPI delays, while [ssh-login-wrapper](../lib/server/ssh-login-wrapper) prints banners only on interactive PTYs so `scp`, `sftp`, `rsync`, and CI scripts stay clean.

---

## 3. Unified CLI (`nomarchy`), Diagnostics, & Safe Upgrades

One binary (`/usr/bin/nomarchy`) serves both humans (Ratatui TUI) and automation/AI agents (non-interactive CLI subcommands):

| Surface | Human (Interactive TTY) | Automation / Agent (Non-TTY) |
|---|---|---|
| **Health & Telemetry** | `nomarchy` / `nomarchy --perf` | `nomarchy doctor --json` (`nomarchy-doctor/1`)<br>`nomarchy status --json` (`nomarchy-host/1`)<br>`omarchy-server-status --json` (`server-status/1`) |
| **Capability Discovery** | `/` Command Palette (`79` actions) | `nomarchy actions --json` (`nomarchy-actions/1`)<br>`nomarchy skill` (prints embedded `skills.md`) |
| **Workspaces & Sandboxes** | Submenu `[5] AI Agents & Workspaces` | `nomarchy worktree ...` / `omarchy-worktree ...`<br>`nomarchy sandbox ...` / `omarchy-sandbox-run ...` |
| **Safe Upgrades** | `[2] Packages -> Safe Snapshot Upgrade` | Pre-change `snapper` snapshot + `pacman -U nomarchy-server-*.pkg.tar.zst` (`backup=()` protects `/etc/omarchy-nftables.conf` & `/etc/*` overrides; `75-nomarchy-device-lockdown.hook` keeps `0660` intact before UKI rebuild) |
