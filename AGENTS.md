# Nomarchy Repository Guide for Coding Agents

Read [skills.md](skills.md) first for the complete Nomarchy architecture, operating cookbook, safety invariants, and subsystem map.

## Critical Project Rules

1. **Independent Project — Not Omarchy:** Nomarchy (`nomarchy-server`) is an independent, unofficial community headless Arch Linux server OS. Keep non-affiliation unmistakable in user-facing docs, TUI/CLI help, installer banners, and release notes. Never describe Nomarchy as official Omarchy.
2. **Preserve Compatibility Identifiers:** Do **not** rename internal `/usr/share/omarchy`, `/etc/omarchy-*`, `omarchy-*.slice`, `omarchy-*.service`, `omarchy-worktree`, `omarchy-sandbox-run`, `omarchy-edition`, or `omarchy-server-status` (`server-status/1`) / `edition/1` / `nomarchy-host/1` / `nomarchy-doctor/1` / `nomarchy-actions/1` names or schemas.
3. **Zero-`0666` Lockdown & Package Split:** Never relax `/dev/{kvm,vhost-*,vsock,kfd,dri/renderD*}` `0660` permissions, expose `/data/agent-accounts` (`0700`) inside sandboxes, or allow GUI/Docker packages into `omarchy-server.packages` or `agent-worker.packages`.
4. **No Interactive Sudo / No Lockfile Drift:** Keep `--locked` passing cleanly for Cargo (`tui/Cargo.lock`), and make `--dry-run` / `--json` / `--demo` paths work unprivileged.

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
bash -n bin/nomarchy bin/omarchy-edition bin/omarchy-worktree iso/nomarchy-install \
  scripts/build-server-iso.sh scripts/build-server-image.sh scripts/sync-host.sh packaging/nomarchy-server/PKGBUILD
./bin/omarchy-dev-check-server-packages --base install/omarchy-base.packages --skip-pacman
./tui/target/release/nomarchy doctor --json --demo >/dev/null
(cd packaging/nomarchy-server && makepkg --printsrcinfo -p PKGBUILD >/dev/null)
```
