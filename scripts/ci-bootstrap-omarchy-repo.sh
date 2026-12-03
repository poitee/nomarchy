#!/usr/bin/env bash
# Configure an Arch Linux environment (container or build VM) with the signed [omarchy] repository.
set -euo pipefail

OMARCHY_KEY_FPR="40DFB630FF42BCFFB047046CF0134EE680CAC571"
OMARCHY_REPO_URL="${OMARCHY_REPO_URL:-https://pkgs.omarchy.org/stable/\$arch}"

(( EUID == 0 )) || { echo "Run as root" >&2; exit 1; }

if ! grep -q '^\[omarchy\]' /etc/pacman.conf; then
  tmp_conf=$(mktemp)
  awk -v url="$OMARCHY_REPO_URL" '
    /^\[core\]/ && !done {
      print "[omarchy]"
      print "SigLevel = Required DatabaseOptional"
      print "Server = " url
      print ""
      done = 1
    }
    { print }
    END {
      if (!done) {
        print ""
        print "[omarchy]"
        print "SigLevel = Required DatabaseOptional"
        print "Server = " url
      }
    }
  ' /etc/pacman.conf > "$tmp_conf"
  chmod 0644 "$tmp_conf"
  mv "$tmp_conf" /etc/pacman.conf
fi

if ! grep -qE '^[[:space:]]*Server[[:space:]]*=' /etc/pacman.d/mirrorlist 2>/dev/null; then
  mkdir -p /etc/pacman.d
  cat > /etc/pacman.d/mirrorlist <<'EOF'
Server = https://geo.mirror.pkgbuild.com/$repo/os/$arch
Server = https://mirror.rackspace.com/archlinux/$repo/os/$arch
EOF
fi

if [[ ! -d /etc/pacman.d/gnupg ]] || ! grep -q '^sec:' <(gpg --homedir /etc/pacman.d/gnupg --with-colons --list-secret-keys 2>/dev/null || true); then
  pacman-key --init
fi
if ! pacman-key --list-keys 2>/dev/null | grep -qi 'Arch Linux'; then
  pacman-key --populate archlinux
fi

if ! pacman-key --list-keys "$OMARCHY_KEY_FPR" >/dev/null 2>&1; then
  tmp_key=$(mktemp)
  trap 'rm -f "$tmp_key"' EXIT
  fetched=0
  for ks in \
    "https://keyserver.ubuntu.com/pks/lookup?op=get&search=0x${OMARCHY_KEY_FPR}" \
    "https://keys.openpgp.org/vks/v1/by-fingerprint/${OMARCHY_KEY_FPR}"; do
    if curl -fsSL "$ks" -o "$tmp_key" && grep -q 'BEGIN PGP PUBLIC KEY BLOCK' "$tmp_key"; then
      fetched=1
      break
    fi
  done
  [[ $fetched -eq 1 ]] || { echo "Failed to fetch Omarchy GPG key $OMARCHY_KEY_FPR" >&2; exit 1; }
  pacman-key --add "$tmp_key"
  rm -f "$tmp_key"
fi

pacman-key --list-keys "$OMARCHY_KEY_FPR" >/dev/null 2>&1 || {
  echo "Omarchy key $OMARCHY_KEY_FPR missing after import" >&2
  exit 1
}
pacman-key --lsign-key "$OMARCHY_KEY_FPR"

pacman -Sy --noconfirm --needed archlinux-keyring omarchy-keyring
