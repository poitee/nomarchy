#!/usr/bin/env bash
# Build a bootable UEFI/BIOS headless Arch+Nomarchy Server installer ISO via archiso.
set -euo pipefail

REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
VERSION="dev"
OUT_DIR="/var/tmp/nomarchy-iso-out"
WORK_DIR="/var/tmp/nomarchy-iso-work"

usage() {
  cat <<'EOF'
Usage: build-server-iso.sh [options]

Options:
  --version <ver>   Release version tag embedded in ISO filename (default: dev)
  --out <dir>       Output directory for ISO and .sha256 (default: /var/tmp/nomarchy-iso-out)
  --work <dir>      Scratch archiso work directory (default: /var/tmp/nomarchy-iso-work)
EOF
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --version) VERSION="${2:?missing --version value}"; shift 2 ;;
    --out) OUT_DIR="${2:?missing --out value}"; shift 2 ;;
    --work) WORK_DIR="${2:?missing --work value}"; shift 2 ;;
    -h|--help) usage; exit 0 ;;
    *) echo "Unknown argument: $1" >&2; usage >&2; exit 2 ;;
  esac
done

(( EUID == 0 )) || { echo "Run as root" >&2; exit 1; }
cleanup_lockdown() {
  if [[ -x /usr/lib/omarchy/server/sync-device-lockdown && -f /etc/udev/rules.d/50-udev-default.rules ]]; then
    /usr/lib/omarchy/server/sync-device-lockdown --require-vendor --apply-live >/dev/null 2>&1 || true
  fi
}
trap cleanup_lockdown EXIT
[[ -d /usr/share/archiso/configs/releng ]] || {
  echo "Missing /usr/share/archiso/configs/releng (install archiso)" >&2
  exit 1
}
command -v mkarchiso >/dev/null 2>&1 || { echo "Missing mkarchiso command" >&2; exit 1; }
[[ $VERSION =~ ^[A-Za-z0-9._-]+$ ]] || { echo "Invalid --version: $VERSION" >&2; exit 1; }

RELENG_DIR="/usr/share/archiso/configs/releng"
PROFILE_DIR="${WORK_DIR}/profile"
MKWORK_DIR="${WORK_DIR}/mkarchiso"

rm -rf "$PROFILE_DIR" "$MKWORK_DIR"
mkdir -p "$PROFILE_DIR" "$OUT_DIR"
cp -a "$RELENG_DIR/." "$PROFILE_DIR/"

cat > "$PROFILE_DIR/profiledef.sh" <<EOF
#!/usr/bin/env bash
# shellcheck disable=SC2034

iso_name="nomarchy-server"
iso_label="NOMARCHYSRV"
iso_publisher="Nomarchy <https://github.com/poitee/nomarchy>"
iso_application="Nomarchy Headless Server Live Installer"
iso_version="${VERSION}"
install_dir="arch"
bootmodes=('bios.syslinux' 'uefi.systemd-boot')
pacman_conf="pacman.conf"
airootfs_image_type="squashfs"
airootfs_image_tool_options=('-comp' 'zstd' '-Xcompression-level' '15')
bootstrap_tarball_compression=('zstd' '-c' '-T0' '--auto-threads=logical' '--long' '-15')
file_permissions=(
  ["/etc/shadow"]="0:0:400"
  ["/root"]="0:0:750"
  ["/root/.automated_script.sh"]="0:0:755"
  ["/root/.gnupg"]="0:0:700"
  ["/usr/local/bin/choose-mirror"]="0:0:755"
  ["/usr/local/bin/nomarchy"]="0:0:755"
  ["/usr/local/bin/nomarchy-install"]="0:0:755"
  ["/usr/share/nomarchy/bin/"]="0:0:755"
  ["/usr/share/nomarchy/scripts/sync-upstream-omarchy.py"]="0:0:755"
)
EOF

if ! grep -q '^\[omarchy\]' "$PROFILE_DIR/pacman.conf"; then
  tmp_pac=$(mktemp)
  awk '
    /^\[core\]/ && !done {
      print "[omarchy]"
      print "SigLevel = Required DatabaseOptional"
      print "Server = https://pkgs.omarchy.org/stable/$arch"
      print ""
      done = 1
    }
    { print }
  ' "$PROFILE_DIR/pacman.conf" > "$tmp_pac"
  mv "$tmp_pac" "$PROFILE_DIR/pacman.conf"
fi
mkdir -p "$PROFILE_DIR/airootfs/etc"
install -m 0644 "$PROFILE_DIR/pacman.conf" "$PROFILE_DIR/airootfs/etc/pacman.conf"

python3 - "$PROFILE_DIR/packages.x86_64" <<'PY'
import pathlib, sys
p = pathlib.Path(sys.argv[1])
drop = {"alsa-utils", "brltty", "espeakup", "foot-terminfo", "ghostty-terminfo", "irssi", "kitty-terminfo", "livecd-sounds", "lynx", "mc", "modemmanager", "rxvt-unicode-terminfo"}
add = ["omarchy-keyring", "arch-install-scripts", "btrfs-progs", "e2fsprogs", "dosfstools", "gptfdisk", "parted", "openssh", "curl", "python", "jq", "git", "zstd", "openssl", "gcc"]
pkgs = [ln.strip() for ln in p.read_text().splitlines() if ln.strip() and not ln.strip().startswith("#") and ln.strip() not in drop]
for x in add:
    if x not in pkgs:
        pkgs.append(x)
p.write_text("\n".join(sorted(set(pkgs))) + "\n")
PY

# Ensure VGA + headless serial console output on systemd-boot and syslinux, plus Nomarchy boot branding
sed -i 's/%KERNEL_PARAMS%/console=tty0 console=ttyS0,115200 %KERNEL_PARAMS%/' \
  "$PROFILE_DIR/efiboot/loader/entries/01-archiso-linux.conf" \
  "$PROFILE_DIR/syslinux/archiso_sys-linux.cfg"
sed -i 's/Arch Linux install medium/Nomarchy Server Installer/g' \
  "$PROFILE_DIR/efiboot/loader/entries/01-archiso-linux.conf" \
  "$PROFILE_DIR/syslinux/archiso_sys-linux.cfg"
if [[ -f "$PROFILE_DIR/efiboot/loader/loader.conf" ]]; then
  cat > "$PROFILE_DIR/efiboot/loader/loader.conf" <<'EOF'
timeout 5
default 01-archiso-linux.conf
beep off
EOF
fi

# Clean desktop/accessibility service links pulled from releng airootfs
rm -f \
  "$PROFILE_DIR/airootfs/etc/systemd/system/sound.target.wants/livecd-alsa-unmuter.service" \
  "$PROFILE_DIR/airootfs/etc/systemd/system/multi-user.target.wants/livecd-talk.service" \
  "$PROFILE_DIR/airootfs/etc/systemd/system/dbus-org.freedesktop.ModemManager1.service" \
  "$PROFILE_DIR/airootfs/usr/local/bin/livecd-sound"

# Live console issue, serial autologin (ttyS0), and interactive welcome helper
cat > "$PROFILE_DIR/airootfs/etc/issue" <<'EOF'

Nomarchy Live Installer (\n) | IPv4: \4 | TTY: \l

EOF

mkdir -p "$PROFILE_DIR/airootfs/etc/systemd/system/serial-getty@ttyS0.service.d"
cat > "$PROFILE_DIR/airootfs/etc/systemd/system/serial-getty@ttyS0.service.d/autologin.conf" <<'EOF'
[Service]
ExecStart=
ExecStart=-/usr/bin/agetty --autologin root --noreset --noclear --keep-baud 115200,57600,38400,9600 - ${TERM}
EOF

mkdir -p "$PROFILE_DIR/airootfs/etc/profile.d"
cat > "$PROFILE_DIR/airootfs/etc/profile.d/nomarchy-live-welcome.sh" <<'EOF'
# shellcheck shell=bash
if [[ $- == *i* && -t 0 && -t 1 && -z ${NOMARCHY_WELCOME_SHOWN:-} ]]; then
  export NOMARCHY_WELCOME_SHOWN=1
  echo ""
  echo "=== Live Network & Storage Summary ==="
  ip -br -4 addr show scope global 2>/dev/null || echo "  (no IPv4 assigned yet; check Ethernet or run 'iwctl' for Wi-Fi)"
  lsblk -d -p -o NAME,SIZE,MODEL,TRAN 2>/dev/null | grep -vE '^/dev/(loop|zram|ram|sr)' || true
  echo ""
  echo "Run 'nomarchy-install' to start the guided installer (or 'nomarchy-install --help')."
fi
EOF
chmod 0644 "$PROFILE_DIR/airootfs/etc/profile.d/nomarchy-live-welcome.sh"
cat >> "$PROFILE_DIR/airootfs/root/.zlogin" <<'EOF'

if [[ -r /etc/profile.d/nomarchy-live-welcome.sh ]]; then
  source /etc/profile.d/nomarchy-live-welcome.sh
fi
EOF

# Bundle Nomarchy Server payload and installer CLI into live environment
SHARE_DST="$PROFILE_DIR/airootfs/usr/share/nomarchy"
mkdir -p "$SHARE_DST" "$SHARE_DST/scripts" "$PROFILE_DIR/airootfs/usr/local/bin"
for dir in bin boot default etc initcpio install lib; do
  cp -a "$REPO/$dir" "$SHARE_DST/$dir"
done
install -m 0644 "$REPO/UPSTREAM.json" "$SHARE_DST/UPSTREAM.json"
install -m 0644 "$REPO/LICENSE" "$SHARE_DST/LICENSE"
install -m 0644 "$REPO/skills.md" "$SHARE_DST/skills.md"
install -m 0644 "$REPO/AGENTS.md" "$SHARE_DST/AGENTS.md"
install -m 0755 "$REPO/scripts/sync-upstream-omarchy.py" "$SHARE_DST/scripts/sync-upstream-omarchy.py"
find "$SHARE_DST" -type d -name '__pycache__' -prune -exec rm -rf {} +

# Pre-build and bundle the stripped Rust/Ratatui `nomarchy` management TUI (installed to target disk by nomarchy-install)
TUI_BIN="${OMARCHY_TUI_BIN:-}"
if [[ -z $TUI_BIN && -f "$REPO/tui/Cargo.toml" ]]; then
  if command -v cargo >/dev/null 2>&1; then
    echo "Building nomarchy Rust TUI for ISO payload..."
    TUI_TARGET_DIR="${WORK_DIR}/tui-target"
    cargo_args=(build --release --manifest-path "$REPO/tui/Cargo.toml" --target-dir "$TUI_TARGET_DIR")
    [[ -f "$REPO/tui/Cargo.lock" ]] && cargo_args+=(--locked)
    cargo "${cargo_args[@]}"
    TUI_BIN="$TUI_TARGET_DIR/release/nomarchy"
  elif [[ -x "$REPO/tui/target/release/nomarchy" ]]; then
    TUI_BIN="$REPO/tui/target/release/nomarchy"
  fi
fi
if [[ -n $TUI_BIN && -x $TUI_BIN ]]; then
  install -m 0755 "$TUI_BIN" "$SHARE_DST/bin/nomarchy"
  install -m 0755 "$TUI_BIN" "$PROFILE_DIR/airootfs/usr/local/bin/nomarchy"
else
  rm -f "$SHARE_DST/bin/nomarchy"
fi

install -m 0755 "$REPO/iso/nomarchy-install" "$PROFILE_DIR/airootfs/usr/local/bin/nomarchy-install"

cat > "$PROFILE_DIR/airootfs/etc/motd" <<'EOF'
=== Nomarchy Headless Server Live Installer ===
(Independent Arch Linux server OS — not affiliated with Omarchy)
Guided setup:   nomarchy-install
Unattended:     nomarchy-install --disk /dev/sdX --hostname nomarchy-server --github-user <gh-user>
Cloud-init:     nomarchy-install --disk /dev/sdX --generic
Wi-Fi (iwd):    iwctl   |   Network interfaces: ip -br -4 addr   |   Help: nomarchy-install --help
EOF

echo "Building ISO via mkarchiso (version=$VERSION)..."
mkarchiso -v -w "$MKWORK_DIR" -o "$OUT_DIR" "$PROFILE_DIR"

built_iso=$(find "$OUT_DIR" -maxdepth 1 -type f -name "nomarchy-server-${VERSION}-*.iso" | head -n1)
if [[ -z $built_iso ]]; then
  built_iso=$(find "$OUT_DIR" -maxdepth 1 -type f -name '*.iso' | head -n1)
fi
[[ -f $built_iso ]] || { echo "mkarchiso did not produce an .iso in $OUT_DIR" >&2; exit 1; }

final_iso="$OUT_DIR/nomarchy-server-${VERSION}-x86_64.iso"
if [[ $built_iso != "$final_iso" ]]; then
  mv "$built_iso" "$final_iso"
fi

if command -v xorriso >/dev/null 2>&1; then
  xorriso -indev "$final_iso" -report_el_torito plain
fi

iso_bytes=$(stat -c '%s' "$final_iso")
max_bytes=$(( 2 * 1024 * 1024 * 1024 ))
(( iso_bytes < max_bytes )) || {
  echo "ISO size $iso_bytes exceeds 2 GiB GitHub Release asset limit" >&2
  exit 1
}

(cd "$OUT_DIR" && sha256sum "$(basename "$final_iso")" > "$(basename "$final_iso").sha256")
ls -lh "$final_iso" "$final_iso.sha256"
