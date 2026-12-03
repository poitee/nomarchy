<img src="assets/icon.svg" width="64" height="64" alt="">

# Nomarchy

Headless Omarchy Server OS components, package manifests, sandbox/egress tooling, and direct-UKI `qcow2` image builder designed for AI and agentic development workloads.

## What's Inside

| Path | Purpose |
|---|---|
| [docs/RFC-omarchy-server-ai.md](docs/RFC-omarchy-server-ai.md) | Architectural specification (Draft v93) for Omarchy Server Edition: package manifest, device lockdown, sandbox & egress isolation, and verification gates |
| [bin/](bin/) | CLI utilities: `omarchy-edition`, `omarchy-edition-server`, `omarchy-server-status`, `omarchy-worktree`, and `omarchy-dev-check-server-packages` |
| [boot/sync-device-lockdown](boot/sync-device-lockdown) | Syncs and validates kernel/udev/tmpfiles device permissions (`/dev/kvm`, `vhost-*`, `vsock`, Docker socket) |
| [initcpio/](initcpio/) | `mkinitcpio` install hooks (`omarchy-device-lockdown`, `omarchy-server-slim`) |
| [install/](install/) | Headless package manifests (`omarchy-server.packages`, `omarchy-server-extra.packages`, dropped desktop packages, and server role overlays) |
| [lib/server/](lib/server/) | Sandbox launcher (`omarchy-sandbox-run.c` / `.sh`), cgroup slice allocator (`omarchy-server-calc-limits`), ALPM planning (`alpm-plan`), Caddy egress runner, GPG signature helper, and SSH login wrapper |
| [default/](default/) | Systemd units/slices, `zram-generator.conf`, headless `sysctl`/`modprobe`/`udev`/`ssh`/`pam`/`git` configs, and Caddy egress configs |
| [scripts/build-server-image.sh](scripts/build-server-image.sh) | Builds a bootable 3-partition UEFI/Btrfs + `ext4 -O fast_commit` `/data` direct-UKI `qcow2` VM image |

## Key Capabilities

- **Zero-GUI Package Guard:** [omarchy-dev-check-server-packages](bin/omarchy-dev-check-server-packages) verifies the server package list against desktop exclusions and resolves runtime dependencies without Docker in base/agent-worker profiles.
- **Fast Workspace & Sandbox Isolation:** [omarchy-sandbox-run.c](lib/server/omarchy-sandbox-run.c) invokes `bwrap` directly for `--net none` runs while isolating sensitive directories (such as `/data/agent-accounts` mounted `--perms 0000`) and handing off `--net gateway-only` to [omarchy-sandbox-run.sh](lib/server/omarchy-sandbox-run.sh) + Caddy UNIX sockets.
- **Worktree Lifecycle Helper:** [bin/omarchy-worktree](bin/omarchy-worktree) manages per-task Git worktrees cleanly alongside `ext4 -O fast_commit` storage.
- **Resource & Device Discipline:** [omarchy-server-calc-limits](lib/server/omarchy-server-calc-limits) scales `omarchy.slice`, `omarchy-agents.slice`, and `omarchy-agents-jobs.slice` to host RAM/CPU counts, paired with `lz4` zram and `0660` KVM/Docker device permissions enforced by [sync-device-lockdown](boot/sync-device-lockdown).
- **Direct-UKI Image Build:** [scripts/build-server-image.sh](scripts/build-server-image.sh) builds a headless `nomarchy-server.qcow2` booting directly via `BOOTX64.EFI`.

## Building an Image

Run on an Arch Linux host with `arch-install-scripts` (`pacstrap`, `arch-chroot`, `genfstab`), `btrfs-progs`, `e2fsprogs`, `qemu-img`, and `mkinitcpio` available:

```bash
sudo \
  OMARCHY_BUILD_DIR=/var/tmp/nomarchy-build \
  OMARCHY_VM_HOSTNAME=nomarchy-server \
  OMARCHY_AUTH_KEYS_SRC="$HOME/.ssh/authorized_keys" \
  OMARCHY_EGRESS_REMOTE_AI_URL=http://127.0.0.1:18400 \
  ./scripts/build-server-image.sh
```

Environment variables:

- `OMARCHY_BUILD_DIR` — working and output directory (default: `/var/tmp/nomarchy-build`)
- `OMARCHY_VM_HOSTNAME` — guest hostname written to `/etc/hostname` (default: `nomarchy-server`)
- `OMARCHY_AUTH_KEYS_SRC` — authorized SSH public keys file (default: caller's `~/.ssh/authorized_keys`)
- `OMARCHY_SSH_PUBKEY_FILE` — optional additional SSH public key file appended to `owner`'s `authorized_keys`
- `OMARCHY_OWNER_PW_FILE` — optional plain password file hashed for `owner` `sudo`; when unset/unreadable, `owner` password login is locked (SSH key only)
- `OMARCHY_EGRESS_REMOTE_AI_URL` — remote AI endpoint configured in `/etc/omarchy-egress/worker.env` (default: `http://127.0.0.1:18400`)
