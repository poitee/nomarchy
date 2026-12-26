#!/bin/bash
# Build a bootable UEFI/Btrfs Nomarchy Server qcow2 image ($OMARCHY_BUILD_DIR/nomarchy-server.qcow2)
set -euo pipefail

REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BUILD_DIR="${OMARCHY_BUILD_DIR:-/var/tmp/nomarchy-build}"
RAW_IMG="$BUILD_DIR/nomarchy-server.raw"
QCOW_IMG="$BUILD_DIR/nomarchy-server.qcow2"
MNT="$BUILD_DIR/mnt"
HOSTNAME_VAL="${OMARCHY_VM_HOSTNAME:-nomarchy-server}"

CALLER_HOME="${HOME}"
if [[ -n ${SUDO_USER:-} ]]; then
  CALLER_HOME=$(getent passwd "$SUDO_USER" | cut -d: -f6)
fi
AUTH_KEYS_SRC="${OMARCHY_AUTH_KEYS_SRC:-${CALLER_HOME}/.ssh/authorized_keys}"
EXTRA_PUB_SRC="${OMARCHY_SSH_PUBKEY_FILE:-}"
OWNER_PW_FILE="${OMARCHY_OWNER_PW_FILE:-}"
REMOTE_AI_URL="${OMARCHY_EGRESS_REMOTE_AI_URL:-http://127.0.0.1:18400}"
GENERIC_IMAGE="${OMARCHY_GENERIC_IMAGE:-0}"
ADMIN_USER="${OMARCHY_ADMIN_USER:-owner}"
LIMIT_ROLES="${OMARCHY_LIMIT_ROLES:-}"

LOOP_DEV=""
cleanup() {
  set +e
  if mountpoint -q "$MNT" 2>/dev/null || grep -q " $MNT" /proc/mounts 2>/dev/null; then
    umount -R "$MNT" 2>/dev/null || true
  fi
  if [[ -n $LOOP_DEV ]]; then
    losetup -d "$LOOP_DEV" 2>/dev/null || true
  fi
  if [[ -x /usr/lib/omarchy/server/sync-device-lockdown && -f /etc/udev/rules.d/50-udev-default.rules ]]; then
    /usr/lib/omarchy/server/sync-device-lockdown --require-vendor --apply-live >/dev/null 2>&1 || true
  fi
}
trap cleanup EXIT

(( EUID == 0 )) || { echo "Run with sudo" >&2; exit 1; }
[[ $ADMIN_USER =~ ^[a-z_][a-z0-9_-]{0,31}$ && $ADMIN_USER != "root" && $ADMIN_USER != "nobody" ]] || {
  echo "Invalid OMARCHY_ADMIN_USER: $ADMIN_USER" >&2
  exit 1
}
if [[ $GENERIC_IMAGE != 1 && ! -r $AUTH_KEYS_SRC && ! ( -n $EXTRA_PUB_SRC && -r $EXTRA_PUB_SRC ) ]]; then
  echo "No readable SSH public key found (set OMARCHY_AUTH_KEYS_SRC or OMARCHY_SSH_PUBKEY_FILE, or use OMARCHY_GENERIC_IMAGE=1)" >&2
  exit 1
fi

mkdir -p "$BUILD_DIR" "$MNT"
rm -f "$RAW_IMG" "$QCOW_IMG"

echo "=== [1/7] Creating 24 GiB sparse GPT + Btrfs + ext4 /data image ==="
truncate -s 24G "$RAW_IMG"
sfdisk --quiet "$RAW_IMG" <<'EOF'
label: gpt
size=512M, type=C12A7328-F81F-11D2-BA4B-00A0C93EC93B, name="EFI"
size=12G, type=0FC63DAF-8483-4772-8E79-3D69D8477DE0, name="omarchy-root"
type=0FC63DAF-8483-4772-8E79-3D69D8477DE0, name="omarchy-data"
EOF

LOOP_DEV=$(losetup --find --show --partscan "$RAW_IMG")
for _ in $(seq 1 40); do
  [[ -b "${LOOP_DEV}p1" && -b "${LOOP_DEV}p2" && -b "${LOOP_DEV}p3" ]] && break
  partprobe "$LOOP_DEV" 2>/dev/null || true
  sleep 0.1
done
[[ -b "${LOOP_DEV}p1" && -b "${LOOP_DEV}p2" && -b "${LOOP_DEV}p3" ]] || { echo "Loop partitions missing on $LOOP_DEV" >&2; exit 1; }

mkfs.vfat -F32 -n EFI "${LOOP_DEV}p1" >/dev/null
mkfs.btrfs -q -f -L omarchy-root "${LOOP_DEV}p2"
mkfs.ext4 -q -F -L omarchy-data -O fast_commit "${LOOP_DEV}p3"

mount "${LOOP_DEV}p2" "$MNT"
btrfs subvolume create "$MNT/@" >/dev/null
btrfs subvolume create "$MNT/@home" >/dev/null
btrfs subvolume create "$MNT/@omarchy-state" >/dev/null
umount "$MNT"

mount -o compress=zstd:1,noatime,ssd,discard=async,space_cache=v2,commit=60,subvol=@ "${LOOP_DEV}p2" "$MNT"
mkdir -p "$MNT/boot" "$MNT/home" "$MNT/var/lib/omarchy/state" "$MNT/data"
mount -o noatime,ssd,discard=async,space_cache=v2,commit=60,subvol=@home "${LOOP_DEV}p2" "$MNT/home"
mount -o compress=zstd:1,noatime,ssd,discard=async,space_cache=v2,commit=60,subvol=@omarchy-state "${LOOP_DEV}p2" "$MNT/var/lib/omarchy/state"
mount -o noatime,commit=60,data=ordered "${LOOP_DEV}p3" "$MNT/data"
mount "${LOOP_DEV}p1" "$MNT/boot"

PART2_UUID=$(blkid -s PARTUUID -o value "${LOOP_DEV}p2")
[[ -n $PART2_UUID ]] || { echo "Failed to read PARTUUID of ${LOOP_DEV}p2" >&2; exit 1; }
echo "Root PARTUUID: $PART2_UUID"

mkdir -p "$MNT/etc" "$MNT/boot/EFI/BOOT"
if [[ $GENERIC_IMAGE == 1 ]]; then
  printf 'uninitialized\n' > "$MNT/etc/machine-id"
else
  printf '%s\n' "$(tr -d '-' < /proc/sys/kernel/random/uuid)" > "$MNT/etc/machine-id"
fi
chmod 0444 "$MNT/etc/machine-id"
printf 'server\n' > "$MNT/etc/omarchy-edition"
chmod 0644 "$MNT/etc/omarchy-edition"

LIMIT_ROLES="${LIMIT_ROLES//[[:space:]]/}"
if [[ -z $LIMIT_ROLES ]]; then
  BUILD_MEM_KIB=$(awk '/^MemTotal:/ {print $2; exit}' /proc/meminfo)
  BUILD_MEM_GIB=$(( (${BUILD_MEM_KIB:-0} + 524288) / 1048576 ))
  if [[ $GENERIC_IMAGE == 1 ]] || (( BUILD_MEM_GIB < 20 )); then
    LIMIT_ROLES="server-base,agent-worker"
  else
    LIMIT_ROLES="server-base,inference,agent-worker"
  fi
fi

echo "=== [2/7] Collecting Server package list (roles: $LIMIT_ROLES) ==="
readarray -t PKGS < <(OMARCHY_GENERIC_IMAGE="$GENERIC_IMAGE" OMARCHY_LIMIT_ROLES="$LIMIT_ROLES" python3 - "$REPO" <<'PY'
import os, pathlib, sys
repo = pathlib.Path(sys.argv[1])
def read_list(rel):
    return [ln.strip() for ln in (repo / rel).read_text().splitlines() if ln.strip() and not ln.strip().startswith("#")]
kept = ["neovim" if p == "nvim" else p for p in read_list("install/omarchy-server.packages")]
extra = read_list("install/omarchy-server-extra.packages")
roles = {r.strip() for r in os.environ.get("OMARCHY_LIMIT_ROLES", "").split(",") if r.strip()}
runtime = [
    "caddy", "crun", "bubblewrap", "tinyproxy", "socat",
    "nftables", "iptables-nft", "qemu-guest-agent", "herdr-core",
    "polkit", "python",
]
if "inference" in roles:
    runtime.extend([p for p in read_list("install/server/roles/inference.packages") if p != "omarchy-local-ai"])
if os.environ.get("OMARCHY_GENERIC_IMAGE") == "1":
    runtime.append("cloud-init")
for p in sorted(set(kept + extra + runtime)):
    print(p)
PY
)
echo "Installing ${#PKGS[@]} requested server packages via pacstrap -c -P..."

echo "=== [3/7] Running pacstrap ==="
pacstrap -c -P "$MNT" "${PKGS[@]}"

echo "=== [4/7] Installing Nomarchy Server files & configuration ==="
mkdir -p "$MNT/usr/share/omarchy/bin" \
  "$MNT/usr/share/doc/nomarchy" \
  "$MNT/usr/share/licenses/nomarchy-server" \
  "$MNT/usr/share/libalpm/hooks" \
  "$MNT/usr/share/omarchy/lib/server" \
  "$MNT/usr/share/omarchy/install/server/roles" \
  "$MNT/usr/share/omarchy/default/server" \
  "$MNT/usr/share/omarchy/scripts" \
  "$MNT/usr/lib/omarchy/server" \
  "$MNT/usr/lib/initcpio/install" \
  "$MNT/etc/sysusers.d" \
  "$MNT/etc/tmpfiles.d" \
  "$MNT/etc/udev/rules.d" \
  "$MNT/etc/modprobe.d" \
  "$MNT/etc/sysctl.d" \
  "$MNT/etc/security/limits.d" \
  "$MNT/etc/systemd/network" \
  "$MNT/etc/systemd/journald.conf.d" \
  "$MNT/etc/systemd/resolved.conf.d" \
  "$MNT/etc/systemd/system/nftables.service.d" \
  "$MNT/etc/systemd/system/systemd-networkd-wait-online.service.d" \
  "$MNT/etc/omarchy-egress" \
  "$MNT/etc/systemd/system/docker.service.d" \
  "$MNT/etc/ssh/sshd_config.d" \
  "$MNT/etc/pam.d" \
  "$MNT/etc/sudoers.d" \
  "$MNT/etc/docker" \
  "$MNT/etc/containerd" \
  "$MNT/etc/kernel" \
  "$MNT/etc/mkinitcpio.conf.d" \
  "$MNT/var/lib/systemd/linger" \
  "$MNT/var/log/omarchy" \
  "$MNT/var/log/omarchy-egress"

install -m 0755 "$REPO/bin/omarchy-edition" "$MNT/usr/share/omarchy/bin/omarchy-edition"
install -m 0755 "$REPO/bin/omarchy-edition-server" "$MNT/usr/share/omarchy/bin/omarchy-edition-server"
install -m 0755 "$REPO/bin/omarchy-dev-check-server-packages" "$MNT/usr/share/omarchy/bin/omarchy-dev-check-server-packages"
install -m 0755 "$REPO/bin/omarchy-server-status" "$MNT/usr/share/omarchy/bin/omarchy-server-status"
install -m 0755 "$REPO/bin/omarchy-worktree" "$MNT/usr/share/omarchy/bin/omarchy-worktree"
install -m 0755 "$REPO/bin/omarchy-agent-run" "$MNT/usr/share/omarchy/bin/omarchy-agent-run"
ln -sf /usr/share/omarchy/bin/omarchy-edition "$MNT/usr/bin/omarchy-edition"
ln -sf /usr/share/omarchy/bin/omarchy-edition-server "$MNT/usr/bin/omarchy-edition-server"
ln -sf /usr/share/omarchy/bin/omarchy-server-status "$MNT/usr/bin/omarchy-server-status"
ln -sf /usr/share/omarchy/bin/omarchy-worktree "$MNT/usr/bin/omarchy-worktree"
ln -sf /usr/share/omarchy/bin/omarchy-agent-run "$MNT/usr/bin/omarchy-agent-run"

# Build and install the stripped Rust/Ratatui `nomarchy` management TUI (zero guest Rust deps)
TUI_BIN="${OMARCHY_TUI_BIN:-}"
if [[ -z $TUI_BIN && -f "$REPO/tui/Cargo.toml" ]]; then
  if command -v cargo >/dev/null 2>&1; then
    echo "Building nomarchy Rust TUI..."
    TUI_TARGET_DIR="$BUILD_DIR/tui-target"
    cargo_args=(build --release --manifest-path "$REPO/tui/Cargo.toml" --target-dir "$TUI_TARGET_DIR")
    [[ -f "$REPO/tui/Cargo.lock" ]] && cargo_args+=(--locked)
    cargo "${cargo_args[@]}"
    TUI_BIN="$TUI_TARGET_DIR/release/nomarchy"
  elif [[ -x "$REPO/tui/target/release/nomarchy" ]]; then
    TUI_BIN="$REPO/tui/target/release/nomarchy"
  fi
fi
if [[ -n $TUI_BIN && -x $TUI_BIN ]]; then
  install -m 0755 "$TUI_BIN" "$MNT/usr/share/omarchy/bin/nomarchy"
  ln -sf /usr/share/omarchy/bin/nomarchy "$MNT/usr/bin/nomarchy"
else
  echo "WARN: cargo not available and no prebuilt nomarchy TUI binary found; skipping /usr/bin/nomarchy" >&2
fi

install -m 0755 "$REPO/lib/split-lock-reap" "$MNT/usr/share/omarchy/lib/split-lock-reap"
for lf in verify-pkg-sig alpm-plan omarchy-server-calc-limits egress-caddy-run ssh-login-wrapper update-boot-check; do
  install -m 0755 "$REPO/lib/server/$lf" "$MNT/usr/share/omarchy/lib/server/$lf"
done
install -m 0755 "$REPO/lib/server/omarchy-sandbox-run.sh" "$MNT/usr/share/omarchy/lib/server/omarchy-sandbox-run.sh"
if [[ -x "$MNT/usr/bin/gcc" ]]; then
  cp "$REPO/lib/server/omarchy-sandbox-run.c" "$MNT/var/tmp/omarchy-sandbox-run.c"
  arch-chroot "$MNT" gcc -O2 -Wall -Wextra -Werror -fPIE -pie -fstack-protector-strong -D_FORTIFY_SOURCE=2 \
    /var/tmp/omarchy-sandbox-run.c -o /usr/share/omarchy/lib/server/omarchy-sandbox-run
  rm -f "$MNT/var/tmp/omarchy-sandbox-run.c"
else
  gcc -O2 -Wall -Wextra -Werror -fPIE -pie -fstack-protector-strong -D_FORTIFY_SOURCE=2 \
    "$REPO/lib/server/omarchy-sandbox-run.c" -o "$MNT/usr/share/omarchy/lib/server/omarchy-sandbox-run"
fi
chmod 0755 "$MNT/usr/share/omarchy/lib/server/omarchy-sandbox-run"
ln -sf /usr/share/omarchy/lib/server/omarchy-sandbox-run "$MNT/usr/bin/omarchy-sandbox-run"

install -m 0755 "$REPO/boot/sync-device-lockdown" "$MNT/usr/lib/omarchy/server/sync-device-lockdown"
install -m 0644 "$REPO/initcpio/install/omarchy-device-lockdown" "$MNT/usr/lib/initcpio/install/omarchy-device-lockdown"
install -m 0644 "$REPO/initcpio/install/omarchy-server-slim" "$MNT/usr/lib/initcpio/install/omarchy-server-slim"

cp -a "$REPO/install/"* "$MNT/usr/share/omarchy/install/"
install -m 0644 "$REPO/UPSTREAM.json" "$MNT/usr/share/omarchy/UPSTREAM.json"
install -m 0644 "$REPO/skills.md" "$MNT/usr/share/omarchy/skills.md"
install -m 0644 "$REPO/skills.md" "$MNT/usr/share/doc/nomarchy/skills.md"
install -m 0644 "$REPO/AGENTS.md" "$MNT/usr/share/doc/nomarchy/AGENTS.md"
if [[ -f "$REPO/LICENSE" ]]; then
  install -m 0644 "$REPO/LICENSE" "$MNT/usr/share/licenses/nomarchy-server/LICENSE"
fi
if [[ -f "$REPO/default/libalpm/hooks/75-nomarchy-device-lockdown.hook" ]]; then
  install -m 0644 "$REPO/default/libalpm/hooks/75-nomarchy-device-lockdown.hook" \
    "$MNT/usr/share/libalpm/hooks/75-nomarchy-device-lockdown.hook"
fi
install -m 0755 "$REPO/scripts/sync-upstream-omarchy.py" "$MNT/usr/share/omarchy/scripts/sync-upstream-omarchy.py"
install -m 0644 "$REPO/default/sysusers.d/omarchy-server.conf" "$MNT/etc/sysusers.d/omarchy-server.conf"
install -m 0644 "$REPO/default/tmpfiles.d/omarchy-server.conf" "$MNT/etc/tmpfiles.d/omarchy-server.conf"
install -m 0644 "$REPO/default/udev/60-persistent-usb.rules" "$MNT/etc/udev/rules.d/60-persistent-usb.rules"
install -m 0644 "$REPO/default/udev/90-omarchy-server-devices.rules" "$MNT/etc/udev/rules.d/90-omarchy-server-devices.rules"
install -m 0644 "$REPO/default/udev/91-omarchy-server-io.rules" "$MNT/etc/udev/rules.d/91-omarchy-server-io.rules"
install -m 0644 "$REPO/default/udev/92-omarchy-server-perf.rules" "$MNT/etc/udev/rules.d/92-omarchy-server-perf.rules"
install -m 0644 "$REPO/default/modprobe.d/90-omarchy-server-headless.conf" "$MNT/etc/modprobe.d/90-omarchy-server-headless.conf"
install -m 0644 "$REPO/default/modprobe.d/91-omarchy-server-overlay.conf" "$MNT/etc/modprobe.d/91-omarchy-server-overlay.conf"
install -m 0644 "$REPO/default/journald.conf.d/10-omarchy-server.conf" "$MNT/etc/systemd/journald.conf.d/10-omarchy-server.conf"
install -m 0644 "$REPO/default/resolved.conf.d/10-omarchy-server.conf" "$MNT/etc/systemd/resolved.conf.d/10-omarchy-server.conf"
install -m 0644 "$REPO/default/nftables/nftables.conf" "$MNT/etc/omarchy-nftables.conf"
if [[ -f "$REPO/default/systemd/system/nftables.service.d/10-nomarchy.conf" ]]; then
  install -m 0644 "$REPO/default/systemd/system/nftables.service.d/10-nomarchy.conf" \
    "$MNT/etc/systemd/system/nftables.service.d/10-nomarchy.conf"
else
  cat > "$MNT/etc/systemd/system/nftables.service.d/10-nomarchy.conf" <<'EOF'
[Service]
RemainAfterExit=yes
ExecStart=
ExecStart=/usr/bin/nft -f /etc/omarchy-nftables.conf
EOF
  chmod 0644 "$MNT/etc/systemd/system/nftables.service.d/10-nomarchy.conf"
fi
install -m 0644 "$REPO/default/sysctl.d/99-omarchy-server.conf" "$MNT/etc/sysctl.d/99-omarchy-server.conf"
install -m 0644 "$REPO/default/security/limits.d/99-omarchy-server.conf" "$MNT/etc/security/limits.d/99-omarchy-server.conf"
if [[ $ADMIN_USER != "owner" ]]; then
  sed -i "s/^owner /${ADMIN_USER} /" "$MNT/etc/security/limits.d/99-omarchy-server.conf"
  sed -i -E "s/\bowner([[:space:]]+)owner\b/${ADMIN_USER}\1${ADMIN_USER}/g" "$MNT/etc/tmpfiles.d/omarchy-server.conf"
fi
install -m 0644 "$REPO/default/git/gitconfig" "$MNT/etc/gitconfig"
install -m 0644 "$REPO/default/network/20-wired.network" "$MNT/etc/systemd/network/20-wired.network"
install -m 0644 "$REPO/default/network/25-wireless.network" "$MNT/etc/systemd/network/25-wireless.network"
install -m 0644 "$REPO/default/systemd/system/systemd-networkd-wait-online.service.d/10-nomarchy.conf" \
  "$MNT/etc/systemd/system/systemd-networkd-wait-online.service.d/10-nomarchy.conf"
install -m 0644 "$REPO/etc/profile.d/omarchy-server-greet.sh" "$MNT/etc/profile.d/omarchy-server-greet.sh"
install -m 0644 "$REPO/etc/profile.d/omarchy-agent-env.sh" "$MNT/etc/profile.d/omarchy-agent-env.sh"
install -m 0644 "$REPO/default/server/Caddyfile.egress" "$MNT/etc/omarchy-egress/Caddyfile"
install -m 0644 "$REPO/default/server/Caddyfile.worker" "$MNT/etc/omarchy-egress/Caddyfile.worker"
if [[ -f "$REPO/default/server/Caddyfile.serve" ]]; then
  install -m 0644 "$REPO/default/server/Caddyfile.serve" "$MNT/usr/share/omarchy/default/server/Caddyfile.serve"
fi

for uf in "$REPO/default/systemd/system/"*; do
  [[ -f $uf ]] || continue
  install -m 0644 "$uf" "$MNT/etc/systemd/system/$(basename "$uf")"
done

allow_insecure_http=0
loopback_http_re='^http://(127\.0\.0\.1|\[::1\]|localhost)(:[0-9]+)?(/|$)'
if [[ $REMOTE_AI_URL =~ $loopback_http_re ]]; then
  allow_insecure_http=1
fi
cat > "$MNT/etc/omarchy-egress/worker.env" <<EOF
OMARCHY_EGRESS_ALLOW_INSECURE_HTTP=${allow_insecure_http}
OMARCHY_EGRESS_REMOTE_AI_URL=${REMOTE_AI_URL}
EOF
chmod 0644 "$MNT/etc/omarchy-egress/worker.env"

install -m 0644 "$REPO/default/systemd/zram-generator.conf" "$MNT/etc/systemd/zram-generator.conf"

cat > "$MNT/etc/docker/daemon.json" <<'EOF'
{
  "data-root": "/data/docker",
  "storage-driver": "overlay2",
  "default-runtime": "crun",
  "runtimes": {
    "crun": { "path": "/usr/bin/crun" }
  },
  "userland-proxy": false,
  "log-driver": "local",
  "log-opts": { "max-size": "10m", "max-file": "3" },
  "exec-opts": ["native.cgroupdriver=systemd"],
  "features": { "containerd-snapshotter": false }
}
EOF
chmod 0644 "$MNT/etc/docker/daemon.json"

if [[ -x "$MNT/usr/bin/containerd" ]]; then
  arch-chroot "$MNT" bash -c "containerd config default" | python3 -c '
import re, sys
txt = sys.stdin.read().replace("/var/lib/containerd", "/data/containerd", 1)
unused = [
    "io.containerd.grpc.v1.cri",
    "io.containerd.cri.v1.images",
    "io.containerd.cri.v1.runtime",
    "io.containerd.snapshotter.v1.btrfs",
    "io.containerd.snapshotter.v1.blockfile",
    "io.containerd.snapshotter.v1.erofs",
    "io.containerd.snapshotter.v1.native",
]
txt = re.sub(r"^disabled_plugins\s*=\s*\[.*?\]", "disabled_plugins = " + repr(unused), txt, count=1, flags=re.M)
sys.stdout.write(txt)
' > "$MNT/etc/containerd/config.toml"
  chmod 0644 "$MNT/etc/containerd/config.toml"
fi

cat > "$MNT/etc/systemd/system/docker.service.d/10-omarchy-data.conf" <<'EOF'
[Unit]
RequiresMountsFor=/data
EOF
chmod 0644 "$MNT/etc/systemd/system/docker.service.d/10-omarchy-data.conf"

install -m 0644 "$REPO/default/ssh/05-omarchy-server-fast.conf" "$MNT/etc/ssh/sshd_config.d/05-omarchy-server-fast.conf"
install -m 0644 "$REPO/default/ssh/90-omarchy-server.conf" "$MNT/etc/ssh/sshd_config.d/90-omarchy-server.conf"
install -m 0644 "$REPO/default/pam.d/sshd-server" "$MNT/etc/pam.d/sshd"

cat > "$MNT/etc/sudoers.d/10-wheel" <<'EOF'
%wheel ALL=(ALL:ALL) ALL
EOF
chmod 0440 "$MNT/etc/sudoers.d/10-wheel"

printf '%s\n' "$HOSTNAME_VAL" > "$MNT/etc/hostname"
cat > "$MNT/etc/hosts" <<EOF
127.0.0.1 localhost
::1       localhost
127.0.1.1 ${HOSTNAME_VAL}.localdomain ${HOSTNAME_VAL}
EOF
ln -sf ../run/systemd/resolve/stub-resolv.conf "$MNT/etc/resolv.conf"

# Write deterministic UUID-based /etc/fstab (avoids /dev/loop* or host swapfile leaks in container builds)
BOOT_UUID=$(blkid -s UUID -o value "${LOOP_DEV}p1")
ROOT_UUID=$(blkid -s UUID -o value "${LOOP_DEV}p2")
DATA_UUID=$(blkid -s UUID -o value "${LOOP_DEV}p3")
[[ -n $BOOT_UUID && -n $ROOT_UUID && -n $DATA_UUID ]] || {
  echo "Failed to read filesystem UUIDs on $LOOP_DEV" >&2
  exit 1
}
cat > "$MNT/etc/fstab" <<EOF
UUID=${ROOT_UUID}	/	btrfs	rw,noatime,compress=zstd:1,ssd,discard=async,space_cache=v2,commit=60,subvol=@	0 0
UUID=${ROOT_UUID}	/home	btrfs	rw,noatime,ssd,discard=async,space_cache=v2,commit=60,subvol=@home	0 0
UUID=${ROOT_UUID}	/var/lib/omarchy/state	btrfs	rw,noatime,compress=zstd:1,ssd,discard=async,space_cache=v2,commit=60,subvol=@omarchy-state	0 0
UUID=${DATA_UUID}	/data	ext4	rw,noatime,commit=60,data=ordered	0 0
UUID=${BOOT_UUID}	/boot	vfat	rw,nofail,noatime,fmask=0022,dmask=0022,codepage=437,iocharset=ascii,shortname=mixed,utf8,errors=remount-ro	0 0
EOF

echo "=== [5/7] Creating users, /data hierarchy, & slice limits ==="
systemd-sysusers --root="$MNT"

admin_groups="wheel,kvm,render,video,omarchy-ai-ops,omarchy-agent-acct,omarchy-egress"
if [[ ",${LIMIT_ROLES}," == *",inference,"* ]]; then
  admin_groups+=",docker"
fi
arch-chroot "$MNT" env ADMIN_USER="$ADMIN_USER" ADMIN_GROUPS="$admin_groups" bash -s <<'CHROOT_USERS'
set -euo pipefail
ln -sf /usr/share/zoneinfo/UTC /etc/localtime
echo "en_US.UTF-8 UTF-8" > /etc/locale.gen
locale-gen >/dev/null
echo "LANG=en_US.UTF-8" > /etc/locale.conf
echo "KEYMAP=us" > /etc/vconsole.conf

if ! id "$ADMIN_USER" >/dev/null 2>&1; then
  useradd -m -u 1000 -s /bin/bash -G "$ADMIN_GROUPS" "$ADMIN_USER"
fi
mkdir -p /data/{models,local-ai,docker,containerd,agent-accounts,workspaces} /data/cache/{cargo,uv,npm,go,pip}
chown "${ADMIN_USER}:omarchy-agent-acct" /data/agent-accounts
chmod 0700 /data/agent-accounts
chown "${ADMIN_USER}:${ADMIN_USER}" /data/workspaces
chmod 0755 /data/workspaces
chown "${ADMIN_USER}:omarchy-ai-ops" /data/models /data/local-ai
chmod 2775 /data/models /data/local-ai
chown -R "${ADMIN_USER}:omarchy-ai-ops" /data/cache
chmod 2775 /data/cache /data/cache/{cargo,uv,npm,go,pip}
mkdir -p "/home/${ADMIN_USER}/.local/state/omarchy/agents" "/home/${ADMIN_USER}/.ssh"
chattr +C "/home/${ADMIN_USER}"
ln -sfn /data/agent-accounts "/home/${ADMIN_USER}/.local/state/omarchy/agents/accounts"
chmod 0700 "/home/${ADMIN_USER}/.ssh"
chown -R "${ADMIN_USER}:${ADMIN_USER}" "/home/${ADMIN_USER}/.local" "/home/${ADMIN_USER}/.ssh"
touch "/var/lib/systemd/linger/${ADMIN_USER}"
CHROOT_USERS

# Configure admin user credentials & authorized_keys (generic cloud-init vs direct personal image)
if [[ $GENERIC_IMAGE == 1 ]]; then
  # '*' disables password login without locking the shadow account (which blocks OpenSSH pubkey auth)
  arch-chroot "$MNT" usermod -p '*' "$ADMIN_USER"
  : > "$MNT/home/${ADMIN_USER}/.ssh/authorized_keys"
  rm -f "$MNT/etc/ssh/ssh_host_"*
  cloud_groups="[wheel, kvm, render, video, omarchy-ai-ops, omarchy-agent-acct, omarchy-egress]"
  if [[ ",${LIMIT_ROLES}," == *",inference,"* ]]; then
    cloud_groups="[wheel, kvm, render, video, docker, omarchy-ai-ops, omarchy-agent-acct, omarchy-egress]"
  fi
  mkdir -p "$MNT/etc/cloud/cloud.cfg.d"
  cat > "$MNT/etc/cloud/cloud.cfg.d/90-nomarchy.cfg" <<EOF
users:
  - default
ssh_pwauth: false
system_info:
  default_user:
    name: ${ADMIN_USER}
    lock_passwd: false
    gecos: Nomarchy Server Owner
    groups: ${cloud_groups}
    sudo: ["ALL=(ALL) NOPASSWD:ALL"]
    shell: /bin/bash
EOF
else
  pw_is_set=0
  if [[ -n $OWNER_PW_FILE && -r $OWNER_PW_FILE ]]; then
    PW_HASH=$(openssl passwd -6 -stdin < "$OWNER_PW_FILE")
    printf '%s:%s\n' "$ADMIN_USER" "$PW_HASH" | chpasswd --root "$MNT" -e
    pw_is_set=1
  else
    arch-chroot "$MNT" usermod -p '*' "$ADMIN_USER"
  fi
  if [[ $pw_is_set -eq 0 ]]; then
    cat > "$MNT/etc/sudoers.d/10-wheel" <<'EOF'
%wheel ALL=(ALL:ALL) NOPASSWD: ALL
EOF
    chmod 0440 "$MNT/etc/sudoers.d/10-wheel"
  fi
  {
    [[ -r $AUTH_KEYS_SRC ]] && cat "$AUTH_KEYS_SRC"
    [[ -n $EXTRA_PUB_SRC && -r $EXTRA_PUB_SRC ]] && cat "$EXTRA_PUB_SRC"
  } | awk '!seen[$0]++' > "$MNT/home/${ADMIN_USER}/.ssh/authorized_keys"
fi
cat > "$MNT/etc/issue" <<EOF

Nomarchy (\n) - Independent Headless Linux Server | Kernel \r (\l)
IPv4: \4   IPv6: \6

Connect via SSH: ssh ${ADMIN_USER}@\4

EOF
chmod 0644 "$MNT/etc/issue"
arch-chroot "$MNT" chown 1000:1000 "/home/${ADMIN_USER}/.ssh/authorized_keys"
chmod 0600 "$MNT/home/${ADMIN_USER}/.ssh/authorized_keys"

# Apply cgroup v2 slice limits inside image (auto-recalculated on boot when host topology changes)
printf '%s\n' "$LIMIT_ROLES" > "$MNT/etc/omarchy-server-roles"
chmod 0644 "$MNT/etc/omarchy-server-roles"
arch-chroot "$MNT" /usr/share/omarchy/lib/server/omarchy-server-calc-limits \
  --roles "$LIMIT_ROLES" --apply --json

echo "=== [6/7] Running sync-device-lockdown & building direct unsigned UKI ==="
arch-chroot "$MNT" /usr/lib/omarchy/server/sync-device-lockdown --require-vendor
arch-chroot "$MNT" /usr/lib/omarchy/server/sync-device-lockdown --validate-only --require-tmpfiles

KVER=$(find "$MNT/usr/lib/modules" -mindepth 1 -maxdepth 1 -type d -printf '%f\n' | sort | head -n1)
[[ -n $KVER ]] || { echo "Missing kernel under /usr/lib/modules" >&2; exit 1; }
[[ -f "$MNT/usr/lib/modules/${KVER}/vmlinuz" ]] || { echo "Missing vmlinuz under /usr/lib/modules/${KVER}" >&2; exit 1; }
echo "Kernel version: $KVER"

init_mods="btrfs sd_mod virtio_blk virtio_scsi virtio_pci nvme"
if [[ $GENERIC_IMAGE == 1 ]]; then
  init_mods="${init_mods} sr_mod isofs"
fi
cat > "$MNT/etc/mkinitcpio.conf.d/99-omarchy-server.conf" <<EOF
MODULES=(${init_mods})
BINARIES=()
FILES=()
HOOKS=(base udev microcode autodetect modconf keyboard block filesystems omarchy-device-lockdown omarchy-server-slim)
COMPRESSION="zstd"
COMPRESSION_OPTIONS=(-3)
EOF

printf 'root=PARTUUID=%s zswap.enabled=0 rootflags=subvol=@ rw rootfstype=btrfs clocksource=kvm-clock overlay.redirect_dir=off overlay.metacopy=off quiet loglevel=3 systemd.show_status=false rd.udev.log_level=3 nowatchdog console=tty0 console=ttyS0,115200\n' "$PART2_UUID" > "$MNT/etc/kernel/cmdline"

# Remove any stray Limine/fallback initramfs images or limine.conf before staging clean direct UKI kernel
rm -rf "$MNT/boot/"initramfs-*.img "$MNT/boot/"vmlinuz-* "$MNT/boot/limine.conf"* "$MNT/boot/EFI/Linux" "$MNT/boot/EFI/limine" 2>/dev/null || true
mkdir -p "$MNT/boot/EFI/BOOT" "$MNT/etc/mkinitcpio.d"
cp "$MNT/usr/lib/modules/${KVER}/vmlinuz" "$MNT/boot/vmlinuz-linux-omarchy"

cat > "$MNT/etc/mkinitcpio.d/linux-omarchy.preset" <<'EOF'
ALL_kver="/boot/vmlinuz-linux-omarchy"
PRESETS=('default')
default_uki="/boot/EFI/BOOT/BOOTX64.EFI"
default_options="--cmdline /etc/kernel/cmdline"
EOF

arch-chroot "$MNT" /usr/bin/mkinitcpio -P

echo "Verifying initramfs lockdown artifacts inside BOOTX64.EFI..."
initrd_files=$(lsinitcpio -l --cpio "$MNT/boot/EFI/BOOT/BOOTX64.EFI")
for rule in 50-udev-default.rules 90-omarchy-server-devices.rules; do
  grep -Fx "etc/udev/rules.d/$rule" <<< "$initrd_files" || {
    echo "Missing $rule in the boot image" >&2
    exit 1
  }
done

arch-chroot "$MNT" systemctl set-default multi-user.target
enable_units=(
  systemd-networkd.service
  systemd-resolved.service
  systemd-timesyncd.service
  nftables.service
  sshd.service
  qemu-guest-agent.service
  systemd-oomd.service
  fstrim.timer
  btrfs-scrub@-.timer
  omarchy-egress-caddy.service
  omarchy-split-lock-reap.service
  omarchy-update-boot-check.service
  getty@tty1.service
)
if [[ ",${LIMIT_ROLES}," == *",inference,"* ]]; then
  enable_units+=(docker.socket)
fi
if [[ -x "$MNT/usr/bin/hc" ]]; then
  enable_units+=("omarchy-hc@${ADMIN_USER}.service")
fi
if [[ $GENERIC_IMAGE == 1 ]]; then
  enable_units+=(
    cloud-init-local.service
    cloud-init-network.service
    cloud-init-main.service
    cloud-config.service
    cloud-final.service
  )
fi
arch-chroot "$MNT" systemctl enable "${enable_units[@]}"
arch-chroot "$MNT" systemctl mask \
  systemd-boot-random-seed.service \
  systemd-vconsole-setup.service \
  systemd-binfmt.service 2>/dev/null || true

# Trim target pacman cache (pacstrap -c kept cache on host, ensure image var/cache empty)
rm -rf "$MNT/var/cache/pacman/pkg/"*

echo "=== [7/7] Unmounting and converting to compressed qcow2 ==="
sync
umount -R "$MNT"
losetup -d "$LOOP_DEV"
LOOP_DEV=""

qemu-img convert -f raw -O qcow2 -c "$RAW_IMG" "$QCOW_IMG"
rm -f "$RAW_IMG"
qemu-img check "$QCOW_IMG"
if [[ -n ${SUDO_USER:-} ]]; then
  chown "${SUDO_USER}:$(id -gn "$SUDO_USER")" "$QCOW_IMG"
fi
ls -lh "$QCOW_IMG"
echo "BUILD COMPLETE: $QCOW_IMG"
