# Upstream Omarchy Sync & Safe Fleet Upgrade Policy

Nomarchy is an independent, unofficial community project (not affiliated with or endorsed by Omarchy) that defensively tracks upstream **Omarchy** (`omacom/omarchy@quattro`) and its signed `[omarchy]` Arch Linux repository (`https://pkgs.omarchy.org/stable/$arch`) for compatibility without allowing desktop/GUI drift or breaking running headless servers.

---

## 1. Three-Layer Sync Architecture

| Layer | Mechanism | Safety Guarantee |
|---|---|---|
| **Kernel & `[omarchy]` binary packages** | Normal `pacman -Syu` / `nomarchy` Safe Snapshot Upgrade against `[omarchy]` + Arch repos | Optional pre-upgrade Btrfs `snapper` snapshot; `omarchy-keyring` signature verification |
| **Upstream Omarchy manifests & defaults** | [UPSTREAM.json](../UPSTREAM.json) + [sync-upstream-omarchy.py](../scripts/sync-upstream-omarchy.py) + [upstream-sync.yml](../.github/workflows/upstream-sync.yml) | Never auto-merges; newly added upstream packages default to `omarchy-server.dropped` (safe opt-in triage); forbidden GUI/Docker guard + live `pacman -Sp` check in CI |
| **Nomarchy server overlay on live hosts** | [packaging/nomarchy-server/PKGBUILD](../packaging/nomarchy-server/PKGBUILD) (`nomarchy-server-*.pkg.tar.zst` published on every GitHub Release) | ALPM `backup=()` protects `/etc/*` overrides with `.pacnew`; `post_upgrade` reconciles `sync-device-lockdown` + `daemon-reload` without restarting `sshd` or dropping active sessions |

---

## 2. How Weekly Upstream Sync Works

Every Monday at `09:00 UTC` (or anytime via **Actions → Upstream Omarchy Sync → Run workflow**):

1. `scripts/sync-upstream-omarchy.py --apply` fetches the latest `omacom/omarchy` `HEAD` and `install/omarchy-base.packages`.
2. **Removed upstream packages** are pruned from `omarchy-server.packages` and `omarchy-server.dropped`. If any removed package was previously kept for servers, the PR report emits an explicit `WARNING` so you can preserve it in `omarchy-server-extra.packages` if still needed.
3. **Deduplication:** Any newly added upstream package that already lives in `omarchy-server-extra.packages` (for example `terminus-font`) is automatically promoted into `omarchy-server.packages` and removed from `extra`.
4. **Fail-closed default-drop:** All other newly added upstream packages are placed into `install/omarchy-server.dropped` and listed in an opt-in checklist in the PR body. Nothing enters the headless server image unreviewed.
5. [omarchy-dev-check-server-packages](../bin/omarchy-dev-check-server-packages) runs both statically and against live `archlinux:latest` (`pacman -Sp`) verifying:
   - Exact partition (`kept ∩ drop == ∅`, `kept ∪ drop == base`)
   - Zero duplicates and zero `extra ∩ kept` overlap
   - Zero forbidden GUI/Wayland/X11/audio/browser/print packages in `kept + extra`
   - Zero Docker/containerd packages in `server-base` or `agent-worker`
   - All required server core packages present
6. A reviewable PR (`chore/upstream-omarchy-sync`) is opened or updated with the package delta and upstream `bin/`/`default/`/`migrations/` file diff.

### Running Locally

```bash
# Dry-run drift check (no edits)
./scripts/sync-upstream-omarchy.py --markdown

# Apply safe default-drop sync locally and validate invariants
./scripts/sync-upstream-omarchy.py --apply
```

---

## 3. Safely Upgrading Running Nomarchy Servers

1. **Snapshot first** (or use `nomarchy` → **2. Packages & Safe Upgrades → Safe Snapshot-Backed Upgrade**):
   ```bash
   sudo snapper create --description "pre-nomarchy-upgrade"
   ```
2. **Upgrade Arch & `[omarchy]` packages:**
   ```bash
   sudo pacman -Syu
   ```
3. **Upgrade the `nomarchy-server` overlay package** (TUI, sandbox launcher, lockdown scripts, systemd units, manifests):
   - Download `nomarchy-server-<version>-1-x86_64.pkg.tar.zst` + `SHA256SUMS` from the GitHub Release, verify checksum (`sha256sum -c`), and install via:
     ```bash
     sudo pacman -U nomarchy-server-*.pkg.tar.zst
     ```
   - Or build locally from a git checkout:
     ```bash
     cd packaging/nomarchy-server && makepkg -si
     ```
4. **Review any `.pacnew` files** (`pacdiff -o`) before restarting services, and verify live device lockdown:
   ```bash
   sudo /usr/lib/omarchy/server/sync-device-lockdown --validate-only --require-tmpfiles --audit-live-nodes
   ```
