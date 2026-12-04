# Nomarchy Management TUI (`nomarchy`)

`nomarchy` is a single-binary Rust and Ratatui terminal management interface for **Nomarchy** (an independent, unofficial headless Arch Linux server OS; not affiliated with Omarchy). It compiles to an ~1.0 MiB (`< 1 MiB`) stripped binary (`opt-level = "z"`, LTO, zero extra server runtime packages beyond base glibc) and bundles live host telemetry, rolling sparkline graphs, fuzzy action search, package/runtime management, Local AI setup, agent workspace tools, cgroup slice controls, security lockdown audits, and 8 built-in dark color themes into one SSH- and serial-friendly workflow.

---

## Launching & Installing

### Preinstalled Systems (ISO & `qcow2` Releases)

Every ISO installation (`nomarchy-install`), `qcow2` release image, and [nomarchy-server Arch package](../packaging/nomarchy-server/PKGBUILD) ships the binary at `/usr/bin/nomarchy`:

```bash
nomarchy              # Open interactive Main Menu
nomarchy --perf       # Jump straight to Live Performance Graphs
nomarchy --read-only  # Safe inspection mode (blocks all mutating commands)
nomarchy --demo       # Preview UI with simulated node telemetry
```

### Running or Installing from a Repo Checkout

Use the [bin/nomarchy](../bin/nomarchy) wrapper, which automatically builds the release binary if missing:

```bash
# Run directly from the repository
./bin/nomarchy

# Install to ~/.local/bin/nomarchy (or a custom destination)
./bin/nomarchy --install
sudo ./bin/nomarchy --install /usr/local/bin/nomarchy
```

### Building & Testing from Source

On an Arch Linux host with `rust` installed:

```bash
cargo build --release --locked --manifest-path tui/Cargo.toml
cargo test --locked --manifest-path tui/Cargo.toml
```

---

## CLI Options

| Flag | Default | Description |
|---|---|---|
| `--perf` | Off *(Main Menu)* | Open directly in the **Live Performance Graphs** view (`500 ms` sampling). |
| `--theme <slug>` | `tokyo-night` *(or `~/.config/nomarchy/theme`)* | Start with one of the 8 built-in palettes: `tokyo-night`, `catppuccin-mocha`, `gruvbox-dark`, `nord`, `kanagawa`, `everforest`, `rose-pine`, `matte-black`. |
| `--ascii` | Auto when `TERM` is `dumb`, `vt100`, or `vt220`, or non-empty `NO_COLOR` | Use ASCII-only box borders/sparkline bars (`# = - .`) and ANSI-16 colors for serial consoles and minimal terminals. |
| `--read-only` | Off | Block all mutating actions with an error toast while leaving inspection screens active. |
| `--demo` | Off | Populate simulated host telemetry (`nomarchy-node01`, `18` cores / `64.0 GiB` RAM, simulated GPUs/slices) and show command previews in the pager without executing commands or persisting theme changes. |
| `-V`, `--version` | — | Print `nomarchy <version>` and exit. |
| `-h`, `--help` | — | Print CLI help and exit. |

### Non-Interactive CLI & Agent Subcommands

When invoked without a TTY, bare `nomarchy` exits cleanly with status `2` and prints non-interactive automation commands instead of corrupting scripts or CI pipes:

| Subcommand | Output / Behavior | Use Case |
|---|---|---|
| `nomarchy status [--json] [--demo]` | Human summary or `nomarchy-host/1` JSON (`--json` alone is an alias) | Fast telemetry snapshot of CPU, RAM, zram, GPUs, disks, slices, roles & lockdown |
| `nomarchy doctor [--json] [--demo]` | 10-point health & security audit (`nomarchy-doctor/1`, exits `0` ok / `1` fail) | Pre-flight readiness check for operators and AI agents |
| `nomarchy actions [--json]` | Human catalog or `nomarchy-actions/1` JSON listing all `79` actions | Capability discovery and automation |
| `nomarchy skill` / `nomarchy --skill` | Prints the embedded [skills.md](../skills.md) handbook | Instant architecture & safety context for AI agents |
| `nomarchy worktree <args...>` | Delegates to `omarchy-worktree` (`create`, `list`, `remove`) | Per-task isolated Git worktrees on `/data/workspaces` |
| `nomarchy sandbox <args...>` | Delegates to `omarchy-sandbox-run` (`--net none \| gateway-only`) | Bubblewrap workspace sandboxing masking `/data/agent-accounts` |

---

## Visual Walkthrough

Every screenshot below was captured from the compiled `nomarchy` binary running inside a `128x36` 24-bit TrueColor PTY.

### 1. Main Menu & Live Host Header

![Nomarchy TUI Main Menu and Inspector](../assets/tui-01-main-menu.png)

- **Live status header:** Displays hostname, kernel, uptime, active mode pills (`DEMO`, `READ-ONLY`, `ROOT`, `REBOOT REQ`), live health badges (`LOCKDOWN OK` / `CHECK`, `EGRESS UP` / `DOWN`, `FAILED 0`, `MAINT`), memory usage, 1-minute load average, and active server roles.
- **Numbered navigation (`1`–`9`):** Highlights all nine subsystems on the left; pressing `1`–`9` jumps directly into that submenu.
- **Context-sensitive Inspector:** On terminals `>= 92` columns wide, the right pane previews live telemetry for the currently selected category (and collapses cleanly on narrow `80x24` terminals).

### 2. Live Performance Graphs (`g` or `--perf`)

![Nomarchy TUI Live Performance Graphs](../assets/tui-02-perf-graphs.png)

- **Six live panels sampled every `500 ms`:** Aggregate CPU utilization sparkline, Memory + Zram sparkline and RAM pressure gauge, Per-Core load bar chart (`c0`–`cN`), GPU utilization & VRAM sparkline (or external monitor shortcuts + filesystem usage on no-GPU nodes), Disk I/O throughput (`KB/s`), and stacked Network RX/TX sparklines (`KB/s`).
- **One-key drill-downs:** Press `b` (`btop`), `n` (`nvtop`), `a` (`amdgpu_top`), or `s` (`nethogs`/`iftop`/`ss`) to launch dedicated interactive monitors, then exit back into the live graphs.

### 3. Submenus & Action Badges

![Nomarchy TUI Security, Lockdown & NBDE Submenu](../assets/tui-03-submenu-security.png)

Entering any submenu (such as `[7] Security, Lockdown & NBDE` above) updates the right-hand Inspector with live state for that domain (here showing `/dev/kvm`, `vhost-*`, `vsock`, `kfd`, and `renderD*` octal modes, Secure Boot state, TPM 2.0 detection, and sudo policy) while tagging every action with its execution mode badge.

### 4. Fuzzy Command Palette (`/`)

![Nomarchy TUI Fuzzy Command Palette](../assets/tui-04-command-palette.png)

Pressing `/` from the menu or performance graphs opens the global Command Palette across all `79` actions in all `9` categories. Multi-token queries match against section names, titles, and subtitles simultaneously.

### 5. Built-In Dark Themes (`t` or Switch TUI Theme)

![Nomarchy TUI Theme Picker Modal](../assets/tui-05-themes.png)

Eight dark terminal palettes are built in. Press `t` in Menu mode to cycle inline or open **System Setup & Networking -> Switch TUI Theme** (`~/.config/nomarchy/theme` stores your selected slug):

| Slug (`--theme`) | Display Name | Style |
|---|---|---|
| `tokyo-night` | Tokyo Night | Deep slate indigo with crisp cyan & emerald accents *(default)* |
| `catppuccin-mocha` | Catppuccin Mocha | Warm dark mocha with sapphire, mauve & pastel mint |
| `gruvbox-dark` | Gruvbox Dark | Retro warm charcoal with golden amber & aqua highlights |
| `nord` | Nord | Arctic polar night with frost cyan & aurora tones |
| `kanagawa` | Kanagawa | Sumi ink dark blue with wave aqua & autumn gold |
| `everforest` | Everforest | Muted forest dark with sage green & soft coral |
| `rose-pine` | Rose Pine | Soho midnight with foam cyan, gold & muted rose |
| `matte-black` | Matte Black | Pure black high-contrast minimal dark theme |

---

## Keyboard Shortcuts

### Menu Mode

| Key | Action |
|---|---|
| `↑` / `↓` or `j` / `k` | Move selection up or down |
| `Home` / `End` | Jump to first or last item |
| `1`–`9` | Jump to item `1`–`9` and open/run immediately |
| `Enter` / `→` / `l` | Open submenu or trigger selected action |
| `Esc` / `←` / `Backspace` / `h` | Return to parent menu |
| `/` | Open global fuzzy Command Palette |
| `g` | Switch to Live Performance Graphs |
| `t` | Cycle TUI theme *(saves to `~/.config/nomarchy/theme` outside `--demo` and `--read-only`)* |
| `r` | Refresh host telemetry snapshot |
| `?` / `F1` | Open interactive keyboard & action Help pager |
| `q` or `Ctrl+C` | Quit `nomarchy` |

### Live Performance Graphs Mode

| Key | Action |
|---|---|
| `b` | Launch `btop` |
| `n` | Launch `nvtop` |
| `a` | Launch `amdgpu_top` |
| `s` | Launch network bandwidth/connection monitor (`nethogs` / `iftop` / `ss`) |
| `/` | Open global fuzzy Command Palette |
| `?` / `F1` | Open interactive Help pager |
| `r` | Clear rolling graph history and refresh host snapshot |
| `Esc` / `q` / `Backspace` / `h` | Return to Menu mode |

### Modals

- **Command Palette (`/`):** Type to filter tokens, `↑`/`↓` move, `Backspace` delete, `Enter` run action, `Esc` close.
- **Confirm:** `y` confirm & run, `n`/`Esc`/`q` cancel, `Tab`/`←`/`→`/`h`/`l` toggle focus, `Enter` activate focused button *(destructive actions default focus to Cancel)*.
- **Form:** `Tab`/`↓` next field, `Shift+Tab`/`↑` previous field, `←`/`→`/`Home`/`End` / `Ctrl+A`/`Ctrl+E` move cursor, `Delete`/`Backspace` delete, `Ctrl+U` clear field, `Ctrl+W` delete word, `Enter` advance or submit on last field, `Esc` cancel.
- **Checklist / Picker:** `↑`/`↓` or `j`/`k` move, `Space` toggle (checklist), `Enter` submit, `Esc`/`q` cancel.
- **Output Pager:** `/` filter output lines (`Esc` clears active filter first), `↑`/`↓` or `j`/`k` scroll line, `PageDown`/`Space` and `PageUp` scroll 15 lines, `g`/`Home` top, `G`/`End` bottom, `Esc`/`q`/`Enter` close.
- **Running Captured Command:** `Esc` or `Ctrl+C` terminates an in-flight backgrounded command cleanly (`exit 130`).

---

## Complete Menu Reference

### Action Badges

| Badge | Execution Behavior |
|---|---|
| `[menu]` | Opens a nested category submenu |
| `[live]` | Switches to live telemetry graphs or cycles/selects live TUI theme |
| `[view]` | Runs a non-privileged read-only command/probe and displays output in the scrollable pager |
| `[write]` | Runs a non-privileged local mutation (writes user config, worktrees, or keys; blocked in `--read-only`) |
| `[TTY]` | Suspends raw alt-screen cleanly and hands control to an interactive terminal tool (`btop`, `lazygit`, `mise`, etc.) |
| `[sudo]` | Validates `sudo -v` outside alt-screen if required, then captures elevated command output into the pager |
| `[sudo·TTY]` | Suspends alt-screen cleanly to run an interactive `sudo` workflow (`pacman`/`yay`/`fzf`, timezone picker, `passwd`, etc.) |

### 1. Status, Perf & Diagnostics

| Item | Badge | Purpose |
|---|---|---|
| Live Performance Graphs | `[live]` | Real-time CPU, per-core, RAM/Zram, Disk I/O, Net & GPU sparklines |
| Server Health & fastfetch | `[view]` | Run `omarchy-server-status --json` + `fastfetch` hardware & OS summary |
| Diagnostics Bundle (omarchy-debug) | `[view]` | Capture full health, slices, lockdown, `inxi` & error logs to `/tmp` |
| Launch btop (System Monitor) | `[TTY]` | Full interactive CPU, memory, disk & process monitor |
| Launch nvtop (GPU Monitor) | `[TTY]` | Interactive NVIDIA / AMD / Intel GPU monitor (offers install if missing) |
| Launch amdgpu_top (AMD GPU) | `[TTY]` | Detailed AMD GPU / APU / Strix Halo telemetry (offers install if missing) |
| Network Connections & Bandwidth | `[TTY]` | Launch `nethogs` / `iftop` if installed, or inspect active sockets (`ss`) |
| Network Speedtest | `[view]` | Run quick latency & download throughput check (Cloudflare / speedtest) |
| Failed Units & Boot Check | `[view]` | Inspect `systemctl --failed` and `omarchy-update-boot-check` state |

### 2. Packages & Safe Upgrades

| Item | Badge | Purpose |
|---|---|---|
| Safe Snapshot-Backed Upgrade | `[sudo·TTY]` | Optional Btrfs snapshot + `yay`/`pacman -Syu` |
| Check Available Updates | `[view]` | List pending Arch, `pkgs.omarchy.org` & AUR updates safely |
| Browse & Install Official (fzf) | `[sudo·TTY]` | Fuzzy official repo browser with live `pacman -Sii` preview |
| Browse & Install AUR (fzf) | `[sudo·TTY]` | Fuzzy-browse AUR packages via `yay` with live metadata preview |
| Browse & Remove Packages (fzf) | `[sudo·TTY]` | Fuzzy-select installed packages with `pacman -Qi` preview -> `-Rns` |
| Quick Install by Name | `[sudo·TTY]` | Direct form input to install specific `pacman` or `yay` package(s) |
| Install Role Package Overlay | `[sudo·TTY]` | Apply `agent-worker`, `inference`, or `recovery-nbde` package manifests |
| Preview ALPM Transaction Plan | `[view]` | Dry-run exact `libalpm` add/remove JSON via `alpm-plan` |
| Verify Server Package Split | `[view]` | Run `omarchy-dev-check-server-packages` (zero GUI / Docker drift guard) |
| Check Upstream Omarchy Drift | `[view]` | Compare local manifests against latest `omacom/omarchy@quattro` *(see [Upstream Sync](UPSTREAM-SYNC.md))* |
| Refresh Pacman Keyrings | `[sudo·TTY]` | Update `archlinux-keyring` & `omarchy-keyring` to prevent PGP errors |
| Clean Package Cache & Orphans | `[sudo·TTY]` | Run `paccache -rk2` and review orphaned packages (`pacman -Qtdq`) |

### 3. Dev Environments & Databases

| Item | Badge | Purpose |
|---|---|---|
| Installed Runtimes & Toolchain | `[view]` | Inspect active `mise` runtimes, `git`, `nvim`, `tmux`, `docker` & `podman` |
| Install Language Runtimes (mise) | `[TTY]` | `mise` runtime picker: Node, Bun, Deno, Python/`uv`, Go, Rust, Ruby, Zig |
| Upgrade All mise Runtimes | `[TTY]` | Run `mise upgrade` across installed global language runtimes |
| Quick Container Databases | `[TTY]` | Spin up or inspect PostgreSQL, Redis/Valkey, MariaDB, or Qdrant in `/data` |
| Install Dev CLI & Editor Tools | `[sudo·TTY]` | Install GitHub CLI (`gh`), `helix`, `uv`, `dust`, `hyperfine`, or `bat`/`eza` extras |

### 4. Local AI & GPU Inference

| Item | Badge | Purpose |
|---|---|---|
| Local AI Stack Overview | `[view]` | Inspect `0xSero/omarchy-local-ai`, `/data/models`, `/data/local-ai` & routes |
| Install / Update 0xSero Local AI | `[TTY]` | Clone or update `0xSero/omarchy-local-ai` & run setup into `/data/local-ai` |
| Local AI Models & Recipes | `[view]` | Run `omarchy-local-ai status` / inspect deployed models and routes |
| Install / Check harness-bridge | `[TTY]` | Manage `0xSero/harness-bridge` connecting agent CLIs to local inference |
| GPU, ROCm / CUDA & Strix TTM Check | `[view]` | Detect PCI GPUs, DRM/KFD nodes, AMD TTM VRAM & container runtimes |
| Install Inference Role Stack | `[sudo·TTY]` | Install `inference.packages` (`docker`, `caddy`, `nvtop`, `amdgpu_top`, headers) |
| Egress Gateway & Socket Status | `[view]` | Inspect `omarchy-egress-caddy.service` & `/run/omarchy-egress/gateway.sock` |
| Configure Egress Mode / AI URL | `[sudo]` | Switch local router vs remote worker (`/etc/omarchy-egress/worker.env`) |
| Validate Caddyfile & Restart Broker | `[sudo]` | Validate Caddy config and restart `omarchy-egress-caddy.service` |
| Tail Egress Broker Logs | `[view]` | Show recent `journalctl` logs for `omarchy-egress-caddy.service` |

### 5. AI Agents & Workspaces

| Item | Badge | Purpose |
|---|---|---|
| Agent Harness Inventory | `[view]` | Check `claude`, `codex`, `opencode`, `herdr-core`, `pi`, `crush`, `copilot`, `hermes` |
| Set Default AI Agent | `[write]` | Pick default coding harness saved to `~/.config/omarchy/default-agent` |
| Install / Update AI Agent CLI | `[TTY]` | Install Claude Code, Codex, OpenCode, `herdr-core`, or Pi agent |
| Active Agent Sessions (tmux / cgroup) | `[TTY]` | Attach to a running `tmux` agent session or inspect `agents-jobs` slice |
| Agent Accounts & Isolation Check | `[view]` | Verify `/data/agent-accounts` (`0700`) & `~/.local/state/omarchy/agents` |
| List Workspaces & Git Worktrees | `[view]` | Browse `/data/workspaces` and list active git worktrees + `fsmonitor` |
| Create Git Worktree | `[write]` | Run `omarchy-worktree create <repo> <name> [ref]` with `fsmonitor` primed |
| Remove Git Worktree | `[write]` | Cleanly stop `fsmonitor--daemon` and remove worktree via `omarchy-worktree` |
| Sandbox Smoke Test (bwrap) | `[view]` | Run `omarchy-sandbox-run --net none` verification against a workspace |
| Open lazygit in Workspace | `[TTY]` | Launch interactive `lazygit` inside a selected `/data/workspaces` repo |

### 6. Roles, Slices & Hardware

| Item | Badge | Purpose |
|---|---|---|
| Configure Server Roles | `[sudo]` | Toggle `server-base`, `agent-worker`, `inference`, `recovery-nbde` |
| Preview Cgroup v2 Limits | `[view]` | Dry-run `omarchy-server-calc-limits --json` for current topology & roles |
| Apply Cgroup Limits & Reload | `[sudo]` | Write `/etc/systemd/system/omarchy*.slice.d` drop-ins & `daemon-reload` |
| Live Slice Resource Telemetry | `[view]` | Inspect `omarchy.slice`, `inference`, `agents` & `agents-jobs` cgroup stats |
| CPU Power Profile / Governor | `[sudo]` | Switch CPU scaling governor (`performance`, `schedutil`, `powersave`) |
| Rebuild Direct UKI & Verify Lockdown | `[sudo]` | Run `mkinitcpio -P` and verify `0660` lockdown rules inside `BOOTX64.EFI` |

### 7. Security, Lockdown & NBDE

| Item | Badge | Purpose |
|---|---|---|
| Audit Live Device Lockdown | `[sudo]` | Run `sync-device-lockdown --validate-only --require-tmpfiles --audit-live-nodes` |
| Re-sync Device Lockdown Rules | `[sudo]` | Regenerate `0660` udev & tmpfiles shadows via `sync-device-lockdown` |
| Inspect Protected /dev Nodes | `[view]` | Show owner, group & octal mode for `kvm`, `vhost-*`, `vsock`, `dri/renderD*`, `kfd` |
| Firewall Ruleset (nftables) | `[sudo]` | Inspect default-deny `table inet filter` counters & rules |
| SSH Config & Authorized Keys | `[view]` | Inspect `sshd` drop-ins and `~/.ssh/authorized_keys` fingerprints |
| Import SSH Keys from GitHub | `[write]` | Fetch `https://github.com/<user>.keys` and append to `authorized_keys` |
| Sudo Policy & Admin Password | `[sudo·TTY]` | Toggle `NOPASSWD` vs password-required `wheel` sudo or change `passwd` |
| Secure Boot, TPM2 & NBDE Status | `[view]` | Check `sbctl`, `/dev/tpmrm0`, LUKS volumes & `clevis` unlock bindings |

### 8. System Setup & Networking

| Item | Badge | Purpose |
|---|---|---|
| Configure DNS Resolver | `[sudo]` | Switch `systemd-resolved`: DHCP, Cloudflare DoT, Quad9, or custom DNS |
| Timezone & NTP Clock | `[sudo·TTY]` | Interactive `fzf` timezone picker (`timedatectl`) & NTP sync status |
| Hostname & Default Shell | `[sudo]` | Set server hostname (`hostnamectl`) or switch `bash` / `zsh` / `fish` |
| Manage Core Nomarchy Service | `[sudo]` | Status / logs / start / stop / restart `sshd`, `nftables`, `tailscaled`, `caddy`, `docker` |
| Tailscale Mesh Status | `[view]` | Show `tailscale status`, MagicDNS & direct/DERP peers |
| Tailscale Connect / Auth | `[sudo·TTY]` | Run interactive `tailscale up` (prints auth URL / QR if needed) |
| Network Interfaces, Routes & DNS | `[view]` | Inspect `ip -br addr`, routing table & `systemd-resolved` status |
| Launch lazydocker (Containers) | `[TTY]` | Interactive container, image & log manager (requires Docker) |
| Follow System Journal | `[TTY]` | Stream live systemd logs via `journalctl -f -n 80` |
| Switch TUI Theme | `[live]` | Choose from all 8 built-in dark palettes |

### 9. Storage, Snapshots & Backups

| Item | Badge | Purpose |
|---|---|---|
| Disks, Mounts & Zram Overview | `[view]` | Inspect `lsblk`, `df -hT` (`/` btrfs, `/data` ext4 `fast_commit`) & `zramctl` |
| Explore /data Usage (ncdu) | `[TTY]` | Interactive disk usage analyzer on `/data` |
| List Btrfs Snapshots (snapper) | `[sudo]` | Show `snapper` snapshot history for root Btrfs subvolume |
| Create Btrfs Snapshot | `[sudo]` | Take a labeled pre-change `snapper` snapshot |
| Restic Encrypted Backups | `[TTY]` | Check `restic` / `age` status, list snapshots, or run a `/data` backup |
| Storage Maintenance Timers | `[view]` | Check `fstrim.timer` & `btrfs-scrub@-.timer` schedules and last runs |
| Toggle Maintenance Mode | `[sudo]` | Switch `/var/lib/omarchy/state/maintenance/state.json` (`normal <-> maintenance`) |
| Reboot Server | `[sudo]` | Gracefully reboot the host (`systemctl reboot`) |
| Poweroff Server | `[sudo]` | Gracefully shut down the host (`systemctl poweroff`) |

---

## Safety, Privilege Handling & Serial Consoles

- **Read-only audit mode (`--read-only`):** Blocks every mutating command before queueing execution (`Blocked in --read-only mode: <title>`), letting operators safely inspect telemetry, lockdown nodes, slices, logs, and packages on production servers.
- **Explicit Confirm prompts & clean TTY handoff:** Potentially disruptive operations display the exact `Exec:` command in a confirmation modal first, with destructive operations highlighting a danger CTA (`pal.err`) and defaulting keyboard focus to `Cancel`. Captured commands run non-blockingly and can be aborted anytime with `Esc` or `Ctrl+C`. When sudo credentials are not cached (`sudo -n true` fails), `nomarchy` cleanly leaves the alternate screen to run `sudo -v`, then restores the TUI immediately after authentication.
- **Serial & constrained terminals (`--ascii`):** Automatically detects `TERM=dumb`, `vt100`, `vt220`, or non-empty `NO_COLOR` (common over Proxmox `qm terminal`, IPMI Serial-over-LAN, and QEMU `-nographic`) and switches to ASCII borders, ANSI-16 colors, and `# = - .` sparkline bars, while keeping `80x24` layouts intact with adaptive header/footer summaries and hiding the right-hand Inspector under `92` columns.

*Next step if you have not installed yet: see the [ISO Installation Walkthrough](INSTALL-ISO.md).*
