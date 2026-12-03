# Nomarchy Repository Guide for Coding Agents

Read [skills.md](skills.md) first for the complete Nomarchy architecture, operating cookbook, safety invariants, and subsystem map.

## Critical Project Rules

1. **Independent Project — Not Omarchy:** Nomarchy (`nomarchy-server`) is an independent, unofficial community headless Arch Linux server OS. Keep non-affiliation unmistakable in user-facing docs, TUI/CLI help, installer banners, and release notes. Never describe Nomarchy as official Omarchy.
2. **Preserve Compatibility Identifiers:** Do **not** rename internal `/usr/share/omarchy`, `/etc/omarchy-*` (including `/etc/omarchy-nftables.conf`), `omarchy-*.slice`, `omarchy-*.service`, `omarchy-worktree`, `omarchy-sandbox-run`, `omarchy-edition`, or `omarchy-server-status` (`server-status/1`) / `edition/1` / `nomarchy-host/1` / `nomarchy-doctor/1` / `nomarchy-actions/1` names or schemas.
3. **Zero-`0666` Lockdown, Conditional Docker & Package Split:** Never relax `/dev/{kvm,vhost-*,vsock,kfd,dri/renderD*}` `0660` permissions (preserved across `systemd` updates by `default/libalpm/hooks/75-nomarchy-device-lockdown.hook`), expose `/data/agent-accounts` (`0700`) inside sandboxes, allow `limine*` boot hooks back into `omarchy-server-extra.packages` (Direct-UKI `ALL_kver="/boot/vmlinuz-linux-omarchy"`), or install/enable Docker packages or `docker.socket` outside the `inference` role (`server-base` + `agent-worker` stay Docker-free end-to-end).
4. **Portability, Loopback Egress & Lockfile Discipline:** Keep `OMARCHY_ADMIN_USER` portable (`@wheel` limits, `omarchy-ai-ops` tmpfiles), keep `OMARCHY_EGRESS_ALLOW_INSECURE_HTTP` loopback-only by default in `worker.env` / `egress-caddy-run`, keep `--locked` passing cleanly for Cargo (`tui/Cargo.lock`), and make `--dry-run` / `--json` / `--demo` paths work unprivileged.

## Standard Verification Before Finishing Changes

```bash
# Rust TUI & CLI (must pass with zero clippy warnings)
cargo test --locked --manifest-path tui/Cargo.toml
cargo clippy --locked --all-targets --manifest-path tui/Cargo.toml -- -D warnings
cargo build --release --locked --manifest-path tui/Cargo.toml

# C sandbox launcher & Python tools
gcc -O2 -Wall -Wextra -Werror -fPIE -pie -fstack-protector-strong -D_FORTIFY_SOURCE=2 \
  lib/server/omarchy-sandbox-run.c -o /tmp/nomarchy-sandbox-check && /tmp/nomarchy-sandbox-check --help && rm -f /tmp/nomarchy-sandbox-check
python3 -W error -m py_compile bin/omarchy-server-status bin/omarchy-dev-check-server-packages \
  boot/sync-device-lockdown lib/server/alpm-plan lib/server/omarchy-server-calc-limits scripts/sync-upstream-omarchy.py

# Shell scripts, PKGBUILD, package split & JSON contracts
bash -n bin/nomarchy bin/omarchy-edition bin/omarchy-worktree lib/server/egress-caddy-run lib/server/omarchy-sandbox-run.sh \
  lib/server/ssh-login-wrapper iso/nomarchy-install scripts/build-server-iso.sh scripts/build-server-image.sh \
  scripts/sync-host.sh packaging/nomarchy-server/PKGBUILD packaging/nomarchy-server/nomarchy-server.install
./bin/omarchy-dev-check-server-packages --base install/omarchy-base.packages --skip-pacman
./tui/target/release/nomarchy doctor --json --demo >/dev/null
(cd packaging/nomarchy-server && makepkg --printsrcinfo -p PKGBUILD >/dev/null)
```
