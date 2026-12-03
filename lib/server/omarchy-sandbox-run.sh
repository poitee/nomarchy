#!/bin/bash
# omarchy:summary=Tier-1 bwrap sandbox runner with strict --net none / gateway-only egress isolation and validated --workspace bind mounts
# omarchy:edition=server

set -euo pipefail

net_mode="none"
target_uid=""
gateway_sock="/run/omarchy-egress/gateway.sock"
declare -a workspaces=()

validate_and_add_workspace() {
  local raw="$1" resolved
  (( ${#workspaces[@]} < 8 )) || { echo "E_POLICY_DENIED: too many --workspace mounts" >&2; exit 2; }
  [[ -n $raw ]] || { echo "E_POLICY_DENIED: empty workspace path" >&2; exit 2; }
  resolved=$(realpath -e -- "$raw" 2>/dev/null) || { echo "E_POLICY_DENIED: invalid workspace path: $raw" >&2; exit 2; }
  case "$resolved" in
    /data/workspaces/?*|/home/?*|/tmp/?*)
      workspaces+=("$resolved")
      ;;
    *)
      echo "E_POLICY_DENIED: workspace path outside allowed prefixes: $resolved" >&2
      exit 2
      ;;
  esac
}

print_usage() {
  cat <<'EOF'
Usage: omarchy-sandbox-run [--net none|gateway-only] [--uid user] [--workspace dir]... -- cmd...

Nomarchy Bubblewrap workspace sandbox launcher (masks /data/agent-accounts).
Options:
  --net <mode>       none (default, zero-fork C exec) or gateway-only (Caddy UNIX proxy)
  --uid <user|uid>   Drop privileges to target user/UID (requires root)
  --workspace <dir>  Read-write bind mount (max 8; allowed prefixes: /data/workspaces/, /home/, /tmp/)
  --rw <dir>         Alias for --workspace <dir>
  -h, --help         Show this help and exit
EOF
}

while (( $# > 0 )); do
  case "$1" in
    -h|--help)
      print_usage
      exit 0
      ;;
    --net)
      net_mode="${2:?--net requires none|gateway-only}"
      shift 2
      ;;
    --uid)
      target_uid="${2:?--uid requires user or uid}"
      shift 2
      ;;
    --workspace|--rw)
      validate_and_add_workspace "${2:?$1 requires directory path}"
      shift 2
      ;;
    --workspace=*)
      validate_and_add_workspace "${1#--workspace=}"
      shift
      ;;
    --rw=*)
      validate_and_add_workspace "${1#--rw=}"
      shift
      ;;
    --)
      shift
      break
      ;;
    *)
      break
      ;;
  esac
done

(( $# > 0 )) || { print_usage >&2; exit 2; }
[[ $net_mode == "none" || $net_mode == "gateway-only" ]] || { echo "E_POLICY_DENIED: unsupported --net=$net_mode" >&2; exit 2; }

bridge_dir=""
socat_pid=""
cleanup() {
  if [[ -n $socat_pid ]]; then
    kill "$socat_pid" 2>/dev/null || true
    wait "$socat_pid" 2>/dev/null || true
  fi
  if [[ -n $bridge_dir && -d $bridge_dir ]]; then
    rm -rf "$bridge_dir"
  fi
}
trap cleanup EXIT

resolve_passwd_ids() {
  local target="$1" name _pw uid gid _rest
  while IFS=: read -r name _pw uid gid _rest; do
    if [[ $name == "$target" || $uid == "$target" ]]; then
      uid_num="$uid"
      gid_num="$gid"
      return 0
    fi
  done < /etc/passwd
  uid_num=$(id -u "$target")
  gid_num=$(id -g "$target")
}

declare -a priv_prefix=()
if [[ -n $target_uid ]]; then
  (( EUID == 0 )) || { echo "E_SANDBOX_ROOT_REQUIRED: --uid requires root" >&2; exit 1; }
  resolve_passwd_ids "$target_uid"
  priv_prefix=(setpriv "--reuid=$uid_num" "--regid=$gid_num" --clear-groups)
fi

declare -a bwrap_args=(
  --ro-bind / /
  --dev /dev
  --proc /proc
  --tmpfs /tmp
  --tmpfs /run
)

for ws in "${workspaces[@]}"; do
  bwrap_args+=(--bind "$ws" "$ws")
done

if [[ -e /data/agent-accounts ]]; then
  bwrap_args+=(--perms 0000 --tmpfs /data/agent-accounts)
fi

bwrap_args+=(
  --unshare-all
  --die-with-parent
  --new-session
)

if [[ $net_mode == "none" ]]; then
  exec "${priv_prefix[@]}" bwrap "${bwrap_args[@]}" -- "$@"
fi

[[ -S $gateway_sock ]] || { echo "E_EGRESS_SOCK_MISSING: $gateway_sock" >&2; exit 1; }

if [[ -n $target_uid ]]; then
  bridge_dir=$(mktemp -d /run/omarchy-sandbox-bridge.XXXXXX)
  chmod 0755 "$bridge_dir"
  chown "$uid_num:$gid_num" "$bridge_dir"
  host_sock="$bridge_dir/gw.sock"
  socat "UNIX-LISTEN:${host_sock},fork,reuseaddr,user=${uid_num},group=${gid_num},mode=0600" "UNIX-CONNECT:${gateway_sock}" &
  socat_pid=$!
  for ((i=0; i<200; i++)); do
    [[ -S $host_sock ]] && break
    sleep 0.005
  done
  [[ -S $host_sock ]] || { echo "E_EGRESS_BRIDGE_TIMEOUT" >&2; exit 1; }
else
  host_sock="$gateway_sock"
fi

bwrap_args+=(--dir /run/omarchy-sandbox --bind "$host_sock" /run/omarchy-sandbox/gw.sock)

inner='
set -euo pipefail
socat TCP-LISTEN:18080,bind=127.0.0.1,fork,reuseaddr UNIX-CONNECT:/run/omarchy-sandbox/gw.sock >/dev/null 2>&1 &
sp=$!
trap "kill $sp 2>/dev/null || true" EXIT
ready=0
for ((i=0; i<200; i++)); do
  if (exec 3<>/dev/tcp/127.0.0.1/18080) 2>/dev/null; then
    exec 3>&- 3<&-
    ready=1
    break
  fi
  sleep 0.005
done
(( ready == 1 )) || { echo "E_SANDBOX_RELAY_FAILED" >&2; exit 1; }
export OPENAI_BASE_URL="http://127.0.0.1:18080/v1"
export OPENAI_API_KEY="omarchy-sandbox-token"
export ANTHROPIC_BASE_URL="http://127.0.0.1:18080"
export ANTHROPIC_AUTH_TOKEN="omarchy-sandbox-token"
"$@"
'

rc=0
"${priv_prefix[@]}" bwrap "${bwrap_args[@]}" -- /usr/bin/bash -c "$inner" _ "$@" || rc=$?
exit "$rc"
