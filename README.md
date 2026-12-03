<img src="assets/icon.svg" width="64" height="64" alt="">

# Nomarchy

[![CI](https://github.com/poitee/nomarchy/actions/workflows/ci.yml/badge.svg)](https://github.com/poitee/nomarchy/actions/workflows/ci.yml)

> [!IMPORTANT]
> **Independent Project — Not Omarchy:** **Nomarchy** is an independent, unofficial community headless Arch Linux server OS. It is **not** Omarchy, and is **not** affiliated with, endorsed by, sponsored by, or maintained by Omarchy (`omacom/omarchy`), Basecamp, or 37signals. Nomarchy tracks the Arch Linux and `pkgs.omarchy.org` package ecosystems for compatibility and retains internal `/usr/share/omarchy` and `omarchy-*` paths strictly for technical interoperability with upstream packages and ecosystem tools.

Independent, unofficial headless Arch Linux server OS (`edition: server`) tuned for private local inference and isolated multi-agent development workspaces.

[Architecture](docs/ARCHITECTURE.md) · [Agent Skill (`skills.md`)](skills.md) · [ISO Install Walkthrough](docs/INSTALL-ISO.md) · [Management TUI](docs/TUI.md) · [Features](docs/FEATURES.md) · [Benchmarks](docs/BENCHMARKS.md) · [Upstream Sync](docs/UPSTREAM-SYNC.md) · [Attributions](docs/ATTRIBUTIONS.md) · [RFC](docs/RFC-omarchy-server-ai.md)

![Live Nomarchy Server session showing status banner, storage, zram, device lockdown, sandbox isolation, and doctor audit](assets/terminal-live.png)

## Quick Start — Choose Your Path

| Goal | Fastest Path | Reference |
|---|---|---|
| **Install on bare metal or a VM (ISO)** | Boot `nomarchy-server-*-x86_64.iso` and run `nomarchy-install` | [ISO Install Walkthrough](docs/INSTALL-ISO.md) |
| **Boot a Proxmox / Cloud-Init VM** | Import `nomarchy-server-*-x86_64.qcow2` with Cloud-Init SSH keys | [Proxmox & QEMU Guide](#4-boot-in-qemukvm-or-proxmox-ve) |
| **Operate or monitor a running host** | Run `nomarchy` (TUI), `nomarchy --perf` (graphs), or `nomarchy doctor` | [Management TUI](docs/TUI.md) |
| **Use from AI agents or CI scripts** | Run `nomarchy skill`, `nomarchy doctor --json`, `nomarchy worktree`, `nomarchy sandbox` | [skills.md](skills.md) · [AGENTS.md](AGENTS.md) |
| **Understand storage, slices & security** | Review the host topology and sandbox egress diagrams | [Architecture Overview](docs/ARCHITECTURE.md) |

## Benchmarks at a Glance

All numbers below come from interleaved real-VM A/B runs on the same KVM/OVMF host (`CPU mitigations ON`, `write barriers ON`, `errors = 0`). See [docs/BENCHMARKS.md](docs/BENCHMARKS.md) for full min–max ranges, sample counts, optimization rounds, and honest regressions.

### 1. Same-Spec Parity (`8 vCPU / 24 GiB` vs Desktop Omarchy `8 vCPU / 24 GiB`)

![Nomarchy Server vs Desktop Omarchy Parity Chart](assets/benchmarks-parity.png)

| Workload | Desktop Omarchy (`8c/24G`) | Nomarchy Server (`8c/24G`) | Speedup |
|---|---:|---:|---:|
| `5,000`-file `git worktree add` | `748.61 ms` | **`321.48 ms`** | **`2.33x` faster** |
| Docker cold start (`alpine true`) | `978.09 ms` | **`451.20 ms`** | **`2.17x` faster** |
| `500x` SQLite WAL tx (`FULL`) | `1860.61 ms` | **`1008.30 ms`** | **`1.85x` faster** |
| `5,000`-file clean `git status` | `19.49 ms` *(157 ms tail)* | **`11.34 ms`** *(17 ms tail)* | **`1.72x` faster** |
| `500x` create + write + `fsync` | `1687.80 ms` | **`1025.50 ms`** | **`1.65x` faster** |
| Post-loader boot / OS idle RAM | `15.60 s` / `2,560 MiB` | **`8.32 s`** / **`1,291 MiB`** | **`1.87x` / `1.98x`** |
| Packages / `/usr` tree size | `951 pkgs` / `9.91 GiB` | **`392 pkgs`** / **`3.17 GiB`** | **`2.43x` / `3.12x`** |

### 2. Headless Scale-Up (`18 vCPU / 64 GiB` + `1 TB ext4 fast_commit` vs `8 vCPU / 24 GiB` Desktop VM)

![Nomarchy Scale-Up Benchmark Chart](assets/benchmarks-scaleup.png)

---

## Key Features

- **Zero-GUI Server Profile:** Drops `109` desktop packages (`392` total installed, `0` display servers), with conditional Docker installation so both Docker packages and `docker.socket` are only installed/enabled when the `inference` role is enabled (keeping `server-base` and `agent-worker` genuinely Docker-free end-to-end), verified by [omarchy-dev-check-server-packages](bin/omarchy-dev-check-server-packages).
- **Single-Binary Rust Management TUI (`nomarchy`):** [tui/](tui/) compiles to a `<1 MiB` stripped Ratatui binary (zero extra server runtime packages) with keyboard-driven menus (`1–9` jump, `/` fuzzy command palette, `g` live CPU/RAM/Disk/Net/GPU sparklines, `t` live dark themes), `fzf` Arch/AUR package browsers, `mise` dev-env & container DB provisioning, `0xSero` Local AI & agent workspace management, device lockdown audits, DNS/timezone/sudo/restic setup, and `--ascii` serial console support.
- **Zero-`0666` Device Lockdown:** [sync-device-lockdown](boot/sync-device-lockdown) + [omarchy-device-lockdown](initcpio/install/omarchy-device-lockdown) + automatic ALPM hook `default/libalpm/hooks/75-nomarchy-device-lockdown.hook` (ordered before `90-mkinitcpio-install.hook`) enforce `0660` permissions on `/dev/kvm`, `vhost-*`, `vsock`, DRM render nodes, and Docker sockets across initramfs, udev, `tmpfiles.d`, and `systemd` upgrades.
- **Fast Workspace Sandbox (`bwrap` C Launcher):** [omarchy-sandbox-run.c](lib/server/omarchy-sandbox-run.c) runs `--net none` jobs with `~9–13 ms` overhead while validating `--workspace` bind mounts and shielding `/data/agent-accounts` behind `--perms 0000 --tmpfs`.
- **Zero-Trust Egress Broker & Conflict-Free Firewall:** [egress-caddy-run](lib/server/egress-caddy-run) + Caddy UNIX-socket configs route `--net gateway-only` workers without exposing host LAN interfaces (allowing insecure `http://` only for loopback endpoints by default, requiring `https://` + token for remote endpoints), while [nftables.conf](default/nftables/nftables.conf) installs to `/etc/omarchy-nftables.conf` via `/etc/systemd/system/nftables.service.d/10-nomarchy.conf` to avoid Pacman conflicts with Arch `nftables`.
- **Agentic Storage & Git Engine:** Dedicated `ext4 -O fast_commit` `/data` filesystem (`nodiscard` + `fstrim.timer`), ablation-tuned [gitconfig](default/git/gitconfig) (`workers=0`, `fsmonitor=true`, `untrackedCache=true`, `fsyncMethod=batch`, `index.skipHash=true`), and [omarchy-worktree](bin/omarchy-worktree) for orphan-free per-task worktrees.
- **Topology-Scaled Cgroups & Dynamic Direct-UKI Boot:** [omarchy-server-calc-limits](lib/server/omarchy-server-calc-limits) sizes systemd slices from guest RAM/cores; [omarchy-server-slim](initcpio/install/omarchy-server-slim) and `ALL_kver="/boot/vmlinuz-linux-omarchy"` (`0` `limine*` hooks in `omarchy-server-extra.packages`) build a `hwdb`-free `zstd` direct `BOOTX64.EFI` UKI across kernel upgrades.

See [docs/FEATURES.md](docs/FEATURES.md) for the complete component breakdown.

---

## Management TUI (`nomarchy`)

Run `nomarchy` over SSH or a serial console (`nomarchy --ascii`) for a `< 1 MiB` Ratatui server dashboard with `500 ms` rolling CPU/RAM/Disk/Net/GPU sparklines, fuzzy `/` command search across all `79` actions, `fzf` Arch/AUR package browsers, `mise` dev-env & database provisioning, `0xSero` Local AI setup, device lockdown audits, and 8 built-in dark themes.

[![Nomarchy Management TUI Main Menu](assets/tui-01-main-menu.png)](docs/TUI.md)
[![Nomarchy Management TUI Live Performance Graphs](assets/tui-02-perf-graphs.png)](docs/TUI.md)

```bash
# Interactive terminal dashboard (requires a TTY)
nomarchy              # Open interactive menu
nomarchy --perf       # Jump straight to Live Performance Graphs
nomarchy --read-only  # Safe inspection mode (blocks mutating actions)
nomarchy --ascii      # ASCII + ANSI-16 mode for serial consoles (qm terminal / ttyS0)

# Non-interactive CLI & AI agent commands (zero TTY required)
nomarchy doctor --json # Health/lockdown audit (schema: nomarchy-doctor/1, exit 0/1)
nomarchy status --json # Full host telemetry snapshot (schema: nomarchy-host/1)
nomarchy actions --json# Machine-readable catalog of all 79 actions
nomarchy skill         # Print embedded skills.md architecture & safety handbook
```

See [docs/TUI.md](docs/TUI.md) for all 5 screenshots, CLI flags, keyboard shortcuts, themes, and the full 9-category menu reference.

---

## Step-by-Step Instructions

### 1. Prerequisites (Build Host)

On an Arch Linux build host:

```bash
sudo pacman -S --needed \
  arch-install-scripts btrfs-progs e2fsprogs qemu-img mkinitcpio openssl python rust
git clone https://github.com/poitee/nomarchy.git
cd nomarchy
```

### 2. Validate the Server Package Manifest

Confirm the server package split resolves cleanly without forbidden desktop/Docker drift:

```bash
./bin/omarchy-dev-check-server-packages
```

Expected output:

```text
OK: 53 + 109 = 162, 20 extra, 100 resolved packages (0 GUI / 0 Docker in base/agent-worker)
```

### 3. Build a Bootable `qcow2` Image

The builder creates a 3-partition GPT disk image (`512M` EFI `/boot`, `12G` Btrfs `/`, `11.5G` `ext4 -O fast_commit` `/data`) and compresses it to `nomarchy-server.qcow2`:

```bash
sudo \
  OMARCHY_BUILD_DIR=/var/tmp/nomarchy-build \
  OMARCHY_VM_HOSTNAME=nomarchy-server \
  OMARCHY_AUTH_KEYS_SRC="$HOME/.ssh/authorized_keys" \
  OMARCHY_EGRESS_REMOTE_AI_URL=http://127.0.0.1:18400 \
  ./scripts/build-server-image.sh
```

| Environment Variable | Default | Purpose |
|---|---|---|
| `OMARCHY_BUILD_DIR` | `/var/tmp/nomarchy-build` | Staging directory and final `nomarchy-server.qcow2` output |
| `OMARCHY_VM_HOSTNAME` | `nomarchy-server` | Guest hostname written to `/etc/hostname` and `/etc/hosts` |
| `OMARCHY_ADMIN_USER` | `owner` | Primary admin username (`wheel`, `omarchy-ai-ops`, `omarchy-agent-acct`; portable `@wheel` limits + `omarchy-ai-ops` tmpfiles) |
| `OMARCHY_AUTH_KEYS_SRC` | Caller `~/.ssh/authorized_keys` | SSH public keys installed for `$OMARCHY_ADMIN_USER` |
| `OMARCHY_SSH_PUBKEY_FILE` | *(unset)* | Optional extra SSH public key file appended to `authorized_keys` |
| `OMARCHY_OWNER_PW_FILE` | *(unset)* | Optional password file hashed for `$OMARCHY_ADMIN_USER` `sudo` (locks password if omitted — SSH-key only) |
| `OMARCHY_LIMIT_ROLES` | Auto (`server-base,agent-worker` if `<20 GiB` or generic; else `+inference`) | Comma-separated role list; Docker packages and `docker.socket` are only installed/enabled when `inference` is present |
| `OMARCHY_EGRESS_REMOTE_AI_URL` | `http://127.0.0.1:18400` | Remote inference endpoint written to `/etc/omarchy-egress/worker.env` (`OMARCHY_EGRESS_ALLOW_INSECURE_HTTP=1` enabled by default only for loopback URLs) |
| `OMARCHY_GENERIC_IMAGE` | `0` | Set `1` to build a key-free `cloud-init` image (uninitialized `machine-id`, empty `authorized_keys`) |

### 4. Boot in QEMU/KVM or Proxmox VE

**Local QEMU/KVM test run (OVMF UEFI + VirtIO SCSI + serial console):**

```bash
cp /usr/share/edk2/x64/OVMF_VARS.4m.fd /var/tmp/nomarchy-build/OVMF_VARS.fd
qemu-system-x86_64 \
  -enable-kvm -machine q35 -cpu host -smp 8 -m 8192 \
  -drive if=pflash,format=raw,readonly=on,file=/usr/share/edk2/x64/OVMF_CODE.4m.fd \
  -drive if=pflash,format=raw,file=/var/tmp/nomarchy-build/OVMF_VARS.fd \
  -device virtio-scsi-pci,id=scsi0 \
  -drive file=/var/tmp/nomarchy-build/nomarchy-server.qcow2,if=none,id=hd0,discard=unmap \
  -device scsi-hd,drive=hd0,bus=scsi0.0 \
  -netdev user,id=net0,hostfwd=tcp::2222-:22 \
  -device virtio-net-pci,netdev=net0 \
  -nographic
```

Then connect via SSH (`ssh -p 2222 owner@127.0.0.1`).

**Proxmox VE recommended VM settings:**

- Machine `q35`, BIOS `ovmf` (`efidisk0` pre-enrolled-keys=0), CPU `host`, `balloon=0`, `numa=1` (split sockets/cores to match dual-socket host topology, e.g. 2 sockets × 9 cores on dual-socket E5-2650 v3)
- SCSI controller `virtio-scsi-single`, `scsi0` `discard=on,iothread=1,ssd=1,aio=io_uring` (resized as needed, then expanded online inside the guest with `btrfs filesystem resize max /`)
- Optional dedicated `/data` disk (`scsi1` e.g. `1000G`, `discard=on,iothread=1,ssd=1,aio=io_uring`) formatted `mkfs.ext4 -F -O fast_commit -L omarchy-data` and mounted `rw,noatime,commit=60,data=ordered`
- Optional virtual TPM 2.0 (`tpmstate0`, v2.0) so `tailscaled` can seal its node key in `/dev/tpmrm0`
- Network `virtio,queues=8`, QEMU guest agent enabled, `serial0=socket`, `vga=serial0`

### 5. Post-Boot Verification & Everyday Usage

Inside the running guest:

```bash
# 0. Interactive TUI (for humans) or non-interactive health/JSON probes (for scripts & agents)
nomarchy
nomarchy doctor
nomarchy doctor --json
nomarchy status --json
nomarchy skill | head -n 40

# 1. Verify compatibility edition marker, status banner, and JSON health schema
omarchy-edition --json
omarchy-server-status --banner
omarchy-server-status --json

# 2. Audit live device lockdown & failed systemd units (expect 0660 nodes and 0 failed units)
sudo /usr/lib/omarchy/server/sync-device-lockdown --validate-only --require-tmpfiles --audit-live-nodes
systemctl --failed

# 3. Cgroup v2 slice limits auto-recalculate on boot when VM RAM/vCPU or /etc/omarchy-server-roles changes; recompute live without rebooting via:
sudo /usr/share/omarchy/lib/server/omarchy-server-calc-limits --roles server-base,agent-worker --apply
sudo systemctl daemon-reload

# 4. Manage fast per-agent Git worktrees under /data/workspaces (unified alias for omarchy-worktree)
nomarchy worktree create /data/workspaces/myrepo agent-task-1 HEAD
nomarchy worktree list /data/workspaces/myrepo
nomarchy worktree remove /data/workspaces/myrepo agent-task-1

# 5. Run isolated sandboxed agent commands (--net none or --net gateway-only; alias for omarchy-sandbox-run)
nomarchy sandbox --net none --workspace /data/workspaces/agent-task-1 -- cargo test
```

---

## Releases & CI Pipeline

- **Continuous Integration ([ci.yml](.github/workflows/ci.yml)):** Every push/PR checks shell syntax + `shellcheck`, Python bytecode compilation, `-Werror` compilation of `omarchy-sandbox-run.c`, JSON schemas, live Arch package resolution (`pacman -Sp`), and `caddy adapt` validation across all Caddy configs inside `archlinux:latest`.
- **Automated Releases ([release-images.yml](.github/workflows/release-images.yml)):** Pushing a version tag (`git tag v0.1.2 && git push origin v0.1.2`) or triggering `workflow_dispatch` builds and attests the release assets (see the **[step-by-step ISO Installation Walkthrough](docs/INSTALL-ISO.md)** for full screenshots, Wi-Fi `iwctl`, Proxmox VE setup, and unattended/cloud-init examples):
  - `nomarchy-server-<version>-x86_64.iso` — UEFI/BIOS headless live installer built via [build-server-iso.sh](scripts/build-server-iso.sh) (`archiso`), auto-logging in on both VGA (`tty1`) and serial (`ttyS0`) consoles with live IPv4/disk discovery (`iwctl` ready for Wi-Fi) and [nomarchy-install](iso/nomarchy-install):
    - **Guided wizard (`nomarchy-install`):** Checks network/Wi-Fi, lists target disks & root/data split, prompts for hostname, timezone, admin username, hidden password (`sudo` + console), and SSH access (GitHub `.keys`, pasted/file public key, or opt-in password SSH).
    - **Unattended CLI (`--disk /dev/sdX --username ... --github-user ... --owner-pw-file ... --yes`):** Scriptable bare-metal or VM install (`--allow-ssh-password`, `--generic` for `cloud-init`).
    - **Post-reboot console display:** Both VGA (`tty1`) and serial (`ttyS0`) login prompts print the server hostname, live IPv4 address (`\4`), and `ssh <username>@<ip>` command via `/etc/issue`.
  - `nomarchy-server-<version>-x86_64.qcow2` — generic `cloud-init` VM image (`OMARCHY_GENERIC_IMAGE=1`) ready for Proxmox Cloud-Init or QEMU without baked SSH keys or passwords.
  - `nomarchy-server-<version>-1-x86_64.pkg.tar.zst` — Arch package (`packaging/nomarchy-server/PKGBUILD`) for safe in-place `pacman -U` upgrades on running servers (`backup=()` preserves `/etc` customizations via `.pacnew`).
  - `SHA256SUMS` — checksum manifest + SLSA build provenance attestations.
- **Automated Upstream Sync ([upstream-sync.yml](.github/workflows/upstream-sync.yml)):** Weekly drift check against `omacom/omarchy@quattro` ([UPSTREAM.json](UPSTREAM.json), [sync-upstream-omarchy.py](scripts/sync-upstream-omarchy.py)) that safely defaults new upstream packages to `omarchy-server.dropped`, verifies `pacman -Sp` resolution, and opens a reviewable Sync PR (see [docs/UPSTREAM-SYNC.md](docs/UPSTREAM-SYNC.md)).

[![Nomarchy Guided ISO Installer Wizard](assets/iso-02-guided-wizard.png)](docs/INSTALL-ISO.md)

**Local ISO build on Arch Linux:**

```bash
sudo pacman -S --needed archiso libisoburn python rust
sudo ./scripts/build-server-iso.sh --version v0.1.2 --out /var/tmp/nomarchy-iso-out
```

---

## Repository Layout

| Path | Contents |
|---|---|
| [LICENSE](LICENSE) · [SECURITY.md](SECURITY.md) | MIT license, vulnerability reporting instructions, and sandbox/lockdown threat model |
| [skills.md](skills.md) · [AGENTS.md](AGENTS.md) | Embedded agent architecture/operations handbook and repository contributor guide |
| [bin/](bin/) | CLI tools (`nomarchy` launcher, `omarchy-edition*`, `omarchy-server-status`, `omarchy-worktree`, `omarchy-dev-check-server-packages`) |
| [tui/](tui/) | Rust + Ratatui on-server management TUI & CLI (`nomarchy` — live perf graphs, `status`/`doctor`/`actions`/`skill`/`worktree`/`sandbox`, `fzf` packages, `mise`, Local AI, lockdown, themes) |
| [boot/sync-device-lockdown](boot/sync-device-lockdown) | Device node lockdown generator & live/initramfs validator |
| [initcpio/](initcpio/) | `mkinitcpio` hooks (`omarchy-device-lockdown`, `omarchy-server-slim`) |
| [install/](install/) | Base/dropped manifests (`20` Direct-UKI extra packages) and role overlays (`agent-worker`, `inference`, `recovery-nbde`) |
| [lib/](lib/) | Sandbox C/bash launchers, cgroup calculator, ALPM planner, Caddy egress runner, GPG verifier, stale-lock reaper |
| [default/](default/) | Systemd units/drop-ins (`nftables.service.d/10-nomarchy.conf`), ALPM hook (`75-nomarchy-device-lockdown.hook`), `zram-generator.conf`, headless kernel/udev/SSH/PAM/Git configs, Caddyfiles |
| [etc/profile.d/](etc/profile.d/) | Interactive SSH/serial TTY greeting hook |
| [iso/nomarchy-install](iso/nomarchy-install) | Live-ISO automated disk partitioner & headless Nomarchy installer |
| [scripts/](scripts/) | Image builder ([build-server-image.sh](scripts/build-server-image.sh)), ISO builder ([build-server-iso.sh](scripts/build-server-iso.sh)), host sync ([sync-host.sh](scripts/sync-host.sh)), and Arch repo CI bootstrap ([ci-bootstrap-omarchy-repo.sh](scripts/ci-bootstrap-omarchy-repo.sh)) |
| [packaging/](packaging/) | Arch Linux `nomarchy-server` `PKGBUILD` & `.install` hook (`backup=()` safe in-place server upgrades) |
| [.github/workflows/](.github/workflows/) | [ci.yml](.github/workflows/ci.yml), [release-images.yml](.github/workflows/release-images.yml), and [upstream-sync.yml](.github/workflows/upstream-sync.yml) |
| [docs/](docs/) | [ARCHITECTURE.md](docs/ARCHITECTURE.md), [INSTALL-ISO.md](docs/INSTALL-ISO.md), [TUI.md](docs/TUI.md), [FEATURES.md](docs/FEATURES.md), [BENCHMARKS.md](docs/BENCHMARKS.md), [UPSTREAM-SYNC.md](docs/UPSTREAM-SYNC.md), [ATTRIBUTIONS.md](docs/ATTRIBUTIONS.md), [RFC-omarchy-server-ai.md](docs/RFC-omarchy-server-ai.md) |

## Attributions Summary

Nomarchy is an independent, unofficial community project (not affiliated with Omarchy, Basecamp, or 37signals) built on **Arch Linux** that tracks upstream manifests and packages from **Omarchy** (`omacom/omarchy`, `omacom/omarchy-pkgs`) for compatibility. It aligns its inference/gateway protocol with **0xSero** (`omarchy-local-ai`, `harness-bridge`), **Sybil Solutions** (`gateway`, `local-ai-registry`), and **herdr** (`herdr-core`), and builds on Bubblewrap, Caddy, crun/Podman/libkrun, Git, OpenSSH, Tailscale, and systemd. Full component-by-component attributions are listed in [docs/ATTRIBUTIONS.md](docs/ATTRIBUTIONS.md).
