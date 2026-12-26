# Security Policy

> [!IMPORTANT]
> **Independent Project — Not Omarchy:** **Nomarchy** (`nomarchy-server`) is an independent, unofficial community headless Arch Linux server OS. It is **not** affiliated with, endorsed by, sponsored by, or maintained by Omarchy (`omacom/omarchy`), Basecamp, or 37signals. Internal `/usr/share/omarchy`, `/etc/omarchy-*`, and `omarchy-*` identifiers are preserved strictly for technical interoperability with upstream Arch/`pkgs.omarchy.org` packages and ecosystem tools. Report Nomarchy vulnerabilities here (`poitee/nomarchy`), not to upstream Omarchy.

## Reporting a Vulnerability

- **Sensitive security vulnerabilities (private report):** Use GitHub Security Advisories at [`https://github.com/poitee/nomarchy/security/advisories/new`](https://github.com/poitee/nomarchy/security/advisories/new). Please include reproduction steps, affected component/file paths, version/commit SHA, and security impact. **Do not** disclose unpatched exploits, credential leaks, or private keys in public issues.
- **Non-sensitive hardening suggestions or documentation gaps:** Open an issue at [`https://github.com/poitee/nomarchy/issues`](https://github.com/poitee/nomarchy/issues).

---

## Threat Model & Security Boundaries

Nomarchy is designed to run headless local AI inference hosts and untrusted or semi-trusted parallel AI agent tasks while isolating credentials, host device nodes, and LAN interfaces from sandboxed workloads.

### 1. Credential & Filesystem Isolation (`/data/agent-accounts` + Bubblewrap Sandbox)

- **Host credential boundary:** Operator/service credentials under `/data/agent-accounts` are provisioned `0700` and are never mounted into agent workspaces.
- **Sandbox masking (`--perms 0000 --tmpfs`):** [omarchy-sandbox-run.c](lib/server/omarchy-sandbox-run.c) and [omarchy-sandbox-run.sh](lib/server/omarchy-sandbox-run.sh) always mask `/data/agent-accounts` (when present) using `--perms 0000 --tmpfs /data/agent-accounts` inside an unshared Bubblewrap (`bwrap`) root (`--ro-bind / / --dev /dev --proc /proc --tmpfs /tmp --tmpfs /run --unshare-all --die-with-parent --new-session`).
- **Workspace allowlist:** Up to 8 `--workspace` / `--rw` bind mounts are canonicalized with `realpath()` and accepted **only** under `/data/workspaces/...`, `/home/...`, or `/tmp/...`. Attempts to bind `/`, `/etc`, `/data/agent-accounts`, or symlink-escaped paths exit with `2` (`E_POLICY_DENIED`).
- **Privilege drop:** `--uid <user|uid>` requires root (`E_SANDBOX_ROOT_REQUIRED`) and clears supplementary groups (`setgroups(0, NULL)` / `--clear-groups`) before entering `bwrap`.

### 2. Zero-`0666` (`0660`) Device Node Lockdown

- **Deterministic override generation:** [boot/sync-device-lockdown](boot/sync-device-lockdown) replaces upstream `0666` rules in `/usr/lib/udev/rules.d/50-udev-default.rules` and `/usr/lib/tmpfiles.d/static-nodes-permissions.conf` with shadowed `/etc/udev/rules.d/50-udev-default.rules` and `/etc/tmpfiles.d/static-nodes-permissions.conf` enforcing `0660` permissions (`kvm` / `render` group ownership) on `/dev/kvm`, `/dev/vhost-net`, `/dev/vhost-vsock`, `/dev/vsock`, `/dev/kfd`, `/dev/dri/renderD*`, and `/dev/accel/*`, backed by [90-omarchy-server-devices.rules](default/udev/90-omarchy-server-devices.rules).
- [60-persistent-usb.rules](default/udev/60-persistent-usb.rules) keeps USB3 Vision links under `/dev/u3v`. It replaces the vendor rule that takes the directory from the hardware database. Review new vendor link directories before adding support. Package upgrades preserve local edits. Host sync installs the rule only if the file is absent.
- The validator rejects local hardware database assignments to `ID_PRINTER`, `ID_PTP_MTP` and `ID_SMARTCARD_READER`, including `0`. These flags control device access or service activation. Check for local assignments before upgrading.
- **Third-party drift rejection:** `sync-device-lockdown` validates third-party udev rules, `tmpfiles.d` drop-ins, `hwdb`, `/etc/initcpio` overrides, `/etc/credstore`, subordinate IDs, and live `/dev` character device aliases/ACLs.
- **Full-lifecycle enforcement:**
  1. **Initramfs / Direct UKI:** [initcpio/install/omarchy-device-lockdown](initcpio/install/omarchy-device-lockdown) validates and embeds the `0660` rules before userspace starts.
  2. **Package upgrade persistence:** [75-nomarchy-device-lockdown.hook](default/libalpm/hooks/75-nomarchy-device-lockdown.hook) runs `PostTransaction` whenever `systemd` updates vendor udev/tmpfiles rules (ordered before `90-mkinitcpio-install.hook` so rebuilt UKIs inherit the re-synced `0660` rules).
  3. **Boot & runtime audit:** [update-boot-check](lib/server/update-boot-check) and `nomarchy doctor` continuously verify lockdown invariants.

### 3. Network Isolation (`--net none` vs `--net gateway-only` Egress Proxy)

- **`--net none` (default):** Executes `bwrap` directly from C (`omarchy-sandbox-run.c`) via `execvp` with `--unshare-all`, denying all network namespace interfaces (`~9–13 ms` overhead, zero bash/proxy attack surface).
- **`--net gateway-only`:** Keeps the sandboxed job inside its own unshared network namespace while delegating to [omarchy-sandbox-run.sh](lib/server/omarchy-sandbox-run.sh). An in-sandbox `socat` relay exposes only `127.0.0.1:18080`, bridged to the host UNIX socket `/run/omarchy-egress/gateway.sock` (`omarchy-broker:omarchy-egress`) served by `omarchy-egress-caddy.service` ([egress-caddy-run](lib/server/egress-caddy-run)).
- **Header stripping & route allowlist:** [Caddyfile.egress](default/server/Caddyfile.egress) and [Caddyfile.worker](default/server/Caddyfile.worker) allow only `/v1/*` and `/d/<deployment>/v1/*` (returning `403` for other paths), strip client `Authorization` and `x-api-key` headers, redact auth headers in Caddy JSON logs, and inject worker bearer tokens host-side.
- **Loopback vs remote worker transport:** `egress-caddy-run` requires `https://` and an explicit worker token (`OMARCHY_EGRESS_REMOTE_WORKER_TOKEN` or `LoadCredentialEncrypted=omarchy.egress.remote_worker_token`) for non-loopback `OMARCHY_EGRESS_REMOTE_AI_URL` targets; `http://` and loopback fallback behavior are restricted to loopback targets (`127.0.0.1`, `[::1]`, `localhost`) unless explicitly overridden.

### 4. Host Perimeter, Package Split, and Supply Chain

- **Inbound firewall:** [nftables.conf](default/nftables/nftables.conf) installs to `/etc/omarchy-nftables.conf` via [10-nomarchy.conf](default/systemd/system/nftables.service.d/10-nomarchy.conf) (avoiding `/etc/nftables.conf` Pacman collisions), enforcing default-deny inbound `table inet filter` without flushing Docker or Tailscale `iptables-nft` rules.
- **SSH & non-TTY safety:** [05-omarchy-server-fast.conf](default/ssh/05-omarchy-server-fast.conf) disables password, keyboard-interactive, and root SSH logins by default and pins AEAD ciphers; [ssh-login-wrapper](lib/server/ssh-login-wrapper) restricts banner output to interactive PTYs.
- **Package verification & role split:** [verify-pkg-sig](lib/server/verify-pkg-sig) performs non-piped `gpg --status-fd 1 --verify` checks (rejecting ASCII-armored signatures and requiring `VALIDSIG` + `TRUST_FULLY|TRUST_ULTIMATE`), and [omarchy-dev-check-server-packages](bin/omarchy-dev-check-server-packages) enforces zero GUI packages globally and zero Docker packages in `server-base` / `agent-worker` profiles.

### Scope & Assumptions

- Nomarchy's sandbox and egress layers assume a trusted host kernel, UEFI/firmware chain, and non-compromised `root` operator.
- Sandboxes mitigate unprivileged/untrusted workspace code execution and accidental credential exfiltration, not kernel exploits or hardware side channels.
- Always back up sensitive credentials with encrypted storage and keep SSH restricted to keys (or Tailscale ACLs) on public hosts.
