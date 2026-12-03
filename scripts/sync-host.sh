#!/usr/bin/env bash
# Sync repository runtime binaries, TUI, skills.md, lockdown helpers, and unit descriptions onto a live Nomarchy host.
set -euo pipefail

REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
DRY_RUN=0

usage() {
  cat <<'EOF'
Usage: sync-host.sh [--dry-run] [--help]

Synchronize Nomarchy CLI tools, Rust TUI binary (`nomarchy`), compiled C sandbox
launcher (`omarchy-sandbox-run`), `skills.md`, `AGENTS.md`, package manifests,
and systemd unit/sysusers descriptions onto the live host (/usr and /etc).

Preserves local /etc/nftables.conf and /etc/ssh/* overrides, and does not
restart sshd or drop active sessions.

Options:
  --dry-run   Print planned actions without requiring root or modifying the host
  -h, --help  Show this help and exit
EOF
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --dry-run) DRY_RUN=1; shift ;;
    -h|--help) usage; exit 0 ;;
    *) echo "Unknown option: $1 (try --help)" >&2; exit 2 ;;
  esac
done

run_step() {
  local desc="$1"
  shift
  if (( DRY_RUN == 1 )); then
    printf '[dry-run] %s\n' "$desc"
  else
    "$@"
  fi
}

if (( DRY_RUN == 0 && EUID != 0 )); then
  echo "sync-host.sh modifies /usr and /etc and must be run as root:" >&2
  echo "  sudo $0" >&2
  echo "(or pass --dry-run to preview changes without root)" >&2
  exit 1
fi

run_step "Ensure target directories under /usr/share/omarchy, /usr/share/doc/nomarchy, /usr/lib/omarchy/server" \
  install -d \
    /usr/bin \
    /usr/share/doc/nomarchy \
    /usr/share/omarchy/bin \
    /usr/share/omarchy/lib/server \
    /usr/share/omarchy/install \
    /usr/share/omarchy/scripts \
    /usr/lib/omarchy/server \
    /usr/lib/initcpio/install \
    /etc/systemd/system \
    /etc/sysusers.d \
    /etc/profile.d

for bf in omarchy-edition omarchy-edition-server omarchy-dev-check-server-packages omarchy-server-status omarchy-worktree; do
  run_step "Install /usr/share/omarchy/bin/$bf" \
    install -m 0755 "$REPO/bin/$bf" "/usr/share/omarchy/bin/$bf"
  if [[ $bf != "omarchy-dev-check-server-packages" ]]; then
    run_step "Symlink /usr/bin/$bf -> /usr/share/omarchy/bin/$bf" \
      ln -sf "/usr/share/omarchy/bin/$bf" "/usr/bin/$bf"
  fi
done

TUI_BIN="$REPO/tui/target/release/nomarchy"
BUILD_TMP_DIR=""
cleanup() {
  if [[ -n $BUILD_TMP_DIR && -d $BUILD_TMP_DIR ]]; then
    rm -rf "$BUILD_TMP_DIR"
  fi
}
trap cleanup EXIT

if [[ -x $TUI_BIN ]]; then
  run_step "Install prebuilt release nomarchy binary -> /usr/share/omarchy/bin/nomarchy" \
    install -m 0755 "$TUI_BIN" /usr/share/omarchy/bin/nomarchy
  run_step "Symlink /usr/bin/nomarchy -> /usr/share/omarchy/bin/nomarchy" \
    ln -sf /usr/share/omarchy/bin/nomarchy /usr/bin/nomarchy
elif (( DRY_RUN == 1 )); then
  echo "[dry-run] Build release nomarchy via cargo and install -> /usr/share/omarchy/bin/nomarchy"
  echo "[dry-run] Symlink /usr/bin/nomarchy -> /usr/share/omarchy/bin/nomarchy"
elif command -v cargo >/dev/null 2>&1; then
  BUILD_TMP_DIR=$(mktemp -d /tmp/nomarchy-sync-target.XXXXXX)
  cargo_args=(build --release --manifest-path "$REPO/tui/Cargo.toml" --target-dir "$BUILD_TMP_DIR/tui")
  [[ -f "$REPO/tui/Cargo.lock" ]] && cargo_args+=(--locked)
  cargo "${cargo_args[@]}"
  install -m 0755 "$BUILD_TMP_DIR/tui/release/nomarchy" /usr/share/omarchy/bin/nomarchy
  ln -sf /usr/share/omarchy/bin/nomarchy /usr/bin/nomarchy
else
  echo "WARN: no prebuilt release nomarchy binary and cargo missing; skipping /usr/bin/nomarchy" >&2
fi

run_step "Install /usr/share/omarchy/lib/split-lock-reap" \
  install -m 0755 "$REPO/lib/split-lock-reap" /usr/share/omarchy/lib/split-lock-reap
for lf in verify-pkg-sig alpm-plan omarchy-server-calc-limits egress-caddy-run ssh-login-wrapper update-boot-check omarchy-sandbox-run.sh; do
  run_step "Install /usr/share/omarchy/lib/server/$lf" \
    install -m 0755 "$REPO/lib/server/$lf" "/usr/share/omarchy/lib/server/$lf"
done

if (( DRY_RUN == 1 )); then
  echo "[dry-run] Compile omarchy-sandbox-run.c -> /usr/share/omarchy/lib/server/omarchy-sandbox-run"
else
  BUILD_TMP_DIR="${BUILD_TMP_DIR:-$(mktemp -d /tmp/nomarchy-sync-target.XXXXXX)}"
  gcc -O2 -Wall -Wextra -Werror -fPIE -pie -fstack-protector-strong -D_FORTIFY_SOURCE=2 \
    "$REPO/lib/server/omarchy-sandbox-run.c" -o "$BUILD_TMP_DIR/omarchy-sandbox-run"
  install -m 0755 "$BUILD_TMP_DIR/omarchy-sandbox-run" /usr/share/omarchy/lib/server/omarchy-sandbox-run
fi

run_step "Install sync-device-lockdown & initcpio hooks" \
  install -m 0755 "$REPO/boot/sync-device-lockdown" /usr/lib/omarchy/server/sync-device-lockdown
run_step "Install initcpio hook omarchy-device-lockdown" \
  install -m 0644 "$REPO/initcpio/install/omarchy-device-lockdown" /usr/lib/initcpio/install/omarchy-device-lockdown
run_step "Install initcpio hook omarchy-server-slim" \
  install -m 0644 "$REPO/initcpio/install/omarchy-server-slim" /usr/lib/initcpio/install/omarchy-server-slim

run_step "Sync package manifests -> /usr/share/omarchy/install/" \
  cp -a "$REPO/install/." /usr/share/omarchy/install/
run_step "Install UPSTREAM.json, sync-upstream-omarchy.py, skills.md, AGENTS.md" \
  install -m 0644 "$REPO/UPSTREAM.json" /usr/share/omarchy/UPSTREAM.json
run_step "Install /usr/share/omarchy/scripts/sync-upstream-omarchy.py" \
  install -m 0755 "$REPO/scripts/sync-upstream-omarchy.py" /usr/share/omarchy/scripts/sync-upstream-omarchy.py
run_step "Install /usr/share/omarchy/skills.md and /usr/share/doc/nomarchy/{skills.md,AGENTS.md}" \
  install -m 0644 "$REPO/skills.md" /usr/share/omarchy/skills.md
run_step "Install /usr/share/doc/nomarchy/skills.md" \
  install -m 0644 "$REPO/skills.md" /usr/share/doc/nomarchy/skills.md
run_step "Install /usr/share/doc/nomarchy/AGENTS.md" \
  install -m 0644 "$REPO/AGENTS.md" /usr/share/doc/nomarchy/AGENTS.md

run_step "Install sysusers.d/omarchy-server.conf & profile.d/omarchy-server-greet.sh" \
  install -m 0644 "$REPO/default/sysusers.d/omarchy-server.conf" /etc/sysusers.d/omarchy-server.conf
run_step "Install /etc/profile.d/omarchy-server-greet.sh" \
  install -m 0644 "$REPO/etc/profile.d/omarchy-server-greet.sh" /etc/profile.d/omarchy-server-greet.sh

for uf in "$REPO/default/systemd/system/"*; do
  run_step "Install unit /etc/systemd/system/$(basename "$uf")" \
    install -m 0644 "$uf" "/etc/systemd/system/$(basename "$uf")"
done

if (( DRY_RUN == 1 )); then
  echo "[dry-run] Run systemd-sysusers and systemctl daemon-reload (if systemd active)"
  echo "[dry-run] Run /usr/lib/omarchy/server/sync-device-lockdown --require-vendor --apply-live (if vendor rules exist)"
else
  if command -v systemd-sysusers >/dev/null 2>&1; then
    systemd-sysusers >/dev/null 2>&1 || true
  fi
  if [[ -d /run/systemd/system ]] && command -v systemctl >/dev/null 2>&1; then
    systemctl daemon-reload
  fi
  if [[ -f /usr/lib/udev/rules.d/50-udev-default.rules && -f /usr/lib/tmpfiles.d/static-nodes-permissions.conf ]]; then
    /usr/lib/omarchy/server/sync-device-lockdown --require-vendor --apply-live
  fi
  echo "Synced Nomarchy binaries, skills.md, and systemd descriptions onto $(uname -n)."
fi
