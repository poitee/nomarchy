use crate::menu::ActionId;
use crate::system::{
    CommandOutput, CommandSpec, HostSnapshot, read_role_packages, resolve_tool, which,
};
use crate::theme::ThemeId;
use std::net::IpAddr;
use std::time::Duration;

#[derive(Debug, Clone)]
pub struct FormField {
    pub label: String,
    pub value: String,
    pub placeholder: String,
    pub cursor: usize,
}

impl FormField {
    pub fn new(
        label: impl Into<String>,
        value: impl Into<String>,
        placeholder: impl Into<String>,
    ) -> Self {
        let value = value.into();
        let cursor = value.chars().count();
        Self {
            label: label.into(),
            value,
            placeholder: placeholder.into(),
            cursor,
        }
    }
}

#[derive(Debug, Clone)]
pub struct ChecklistOption {
    pub id: String,
    pub label: String,
    pub detail: String,
    pub checked: bool,
}

#[derive(Debug, Clone)]
pub enum FormKind {
    InstallPackage,
    AlpmPlan,
    ConfigureEgress,
    CreateWorktree,
    RemoveWorktree,
    LaunchLazygit,
    ImportGithubKeys,
    SnapperCreate,
    CustomDns,
    SetHostname,
    ResticRun,
}

#[derive(Debug, Clone)]
pub enum ChecklistKind {
    ServerRoles,
    RolePackages,
    InstallAgentCli,
    InstallDevRuntimes,
    InstallDevCliTools,
}

#[derive(Debug, Clone)]
pub enum PickerKind {
    CoreService,
    ServiceAction(String),
    MonitorMissing { bin: String, pkg: String },
    ContainerDb,
    DefaultAgent,
    TmuxSession,
    CpuGovernor,
    SudoPolicy,
    DnsPreset,
    HostnameOrShell,
    SwitchShell,
    TuiTheme,
    ResticMenu,
}

#[derive(Debug, Clone)]
pub enum ActionOutcome {
    OpenPerfGraphs,
    RunCommand(CommandSpec),
    Confirm {
        title: String,
        body: Vec<String>,
        spec: CommandSpec,
        confirm_label: String,
        destructive: bool,
    },
    ShowText(CommandOutput),
    OpenForm {
        kind: FormKind,
        title: String,
        help: String,
        fields: Vec<FormField>,
    },
    OpenChecklist {
        kind: ChecklistKind,
        title: String,
        help: String,
        single_select: bool,
        options: Vec<ChecklistOption>,
    },
    OpenPicker {
        kind: PickerKind,
        title: String,
        help: String,
        options: Vec<(String, String)>,
    },
    SetTheme(ThemeId),
}

impl ActionOutcome {
    pub fn confirm(title: impl Into<String>, body: Vec<String>, spec: CommandSpec) -> Self {
        Self::Confirm {
            title: title.into(),
            body,
            spec,
            confirm_label: "Confirm & Run (y)".to_string(),
            destructive: false,
        }
    }

    pub fn confirm_destructive(
        title: impl Into<String>,
        confirm_label: impl Into<String>,
        body: Vec<String>,
        spec: CommandSpec,
    ) -> Self {
        Self::Confirm {
            title: title.into(),
            body,
            spec,
            confirm_label: confirm_label.into(),
            destructive: true,
        }
    }
}

pub fn validate_dns_token(tok: &str) -> Result<(), String> {
    let (ip_part, sni_opt) = match tok.split_once('#') {
        Some((ip, sni)) => (ip, Some(sni)),
        None => (tok, None),
    };
    if ip_part.parse::<IpAddr>().is_err() {
        return Err(format!(
            "Invalid DNS IP '{}': expected IPv4/IPv6 (e.g. 1.1.1.1 or 1.1.1.1#cloudflare-dns.com).",
            tok
        ));
    }
    if let Some(sni) = sni_opt
        && (sni.is_empty()
            || sni.starts_with('.')
            || sni.ends_with('.')
            || !sni
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-'))
    {
        return Err(format!(
            "Invalid DoT server name in '{}': use hostname characters [a-zA-Z0-9.-].",
            tok
        ));
    }
    Ok(())
}

fn s(v: &str) -> String {
    v.to_string()
}

fn sh_quote(val: &str) -> String {
    format!("'{}'", val.replace('\'', "'\\''"))
}

fn local_text(title: &str, cmdline: &str, lines: Vec<String>) -> CommandOutput {
    CommandOutput {
        title: title.to_string(),
        cmdline: cmdline.to_string(),
        exit_code: 0,
        duration: Duration::from_millis(1),
        lines,
    }
}

pub fn prepare_action(action: ActionId, host: &HostSnapshot) -> ActionOutcome {
    match action {
        // 1. Status, Performance & Diagnostics
        ActionId::OpenPerfGraphs => ActionOutcome::OpenPerfGraphs,

        ActionId::StatusSummary => {
            let status_bin = resolve_tool(
                &["/usr/share/omarchy/bin/omarchy-server-status", "/usr/bin/omarchy-server-status"],
                "bin/omarchy-server-status",
                "omarchy-server-status",
            );
            let script = format!(
                "echo '=== Nomarchy Server Banner ==='; \
                 {} --banner 2>&1 || true; \
                 echo; \
                 if command -v fastfetch >/dev/null 2>&1; then \
                   fastfetch --logo none --pipe 2>&1 || true; \
                 else \
                   uname -a; \
                 fi; \
                 echo; echo '=== JSON Telemetry (server-status/1) ==='; \
                 {} --json 2>&1 | (command -v jq >/dev/null && jq . || cat)",
                sh_quote(&status_bin),
                sh_quote(&status_bin)
            );
            ActionOutcome::RunCommand(CommandSpec::captured(
                "Server Health & fastfetch",
                "bash",
                vec![s("-c"), script],
            ))
        }

        ActionId::DiagnosticsBundle => {
            let status_bin = resolve_tool(
                &["/usr/share/omarchy/bin/omarchy-server-status", "/usr/bin/omarchy-server-status"],
                "bin/omarchy-server-status",
                "omarchy-server-status",
            );
            let script = format!(
                "OUT=\"/tmp/nomarchy-debug-$(date +%Y%m%d-%H%M%S).txt\"; \
                 {{ \
                   echo \"=== Nomarchy Diagnostics ($(date -Is)) ===\"; \
                   echo \"Host: $(hostname) | Kernel: $(uname -r) | Edition: $(cat /etc/omarchy-edition 2>/dev/null || echo server)\"; \
                   echo \"Roles: $(cat /etc/omarchy-server-roles 2>/dev/null || echo unset)\"; \
                   echo; echo '--- omarchy-server-status --json ---'; \
                   {} --json 2>&1 || true; \
                   echo; echo '--- Hardware (inxi) ---'; \
                   (command -v inxi >/dev/null && inxi -Fazy --no-host 2>&1 || lscpu | head -n 20); \
                   echo; echo '--- Filesystems & Zram ---'; \
                   df -hT / /data /boot 2>&1 || df -hT; zramctl 2>&1 || true; \
                   echo; echo '--- Failed Units ---'; \
                   systemctl --failed --no-pager 2>&1 || true; \
                   echo; echo '--- Recent Kernel/System Errors (priority err) ---'; \
                   journalctl -b -p err -n 30 --no-pager 2>&1 || true; \
                 }} | tee \"$OUT\"; \
                 echo; echo \"Saved full diagnostic bundle to: $OUT\"",
                sh_quote(&status_bin)
            );
            ActionOutcome::RunCommand(CommandSpec::captured(
                "Diagnostics Bundle (omarchy-debug)",
                "bash",
                vec![s("-c"), script],
            ))
        }

        ActionId::LaunchBtop => launch_or_offer_install("btop", "btop", "btop System Monitor"),
        ActionId::LaunchNvtop => launch_or_offer_install("nvtop", "nvtop", "nvtop GPU Monitor"),
        ActionId::LaunchAmdgpuTop => {
            launch_or_offer_install("amdgpu_top", "amdgpu_top", "amdgpu_top AMD GPU Monitor")
        }

        ActionId::LaunchNetMonitor => {
            if which("nethogs").is_some() {
                ActionOutcome::RunCommand(
                    CommandSpec::interactive("nethogs Network Monitor", "nethogs", vec![])
                        .with_sudo(),
                )
            } else if which("iftop").is_some() {
                ActionOutcome::RunCommand(
                    CommandSpec::interactive("iftop Bandwidth Monitor", "iftop", vec![]).with_sudo(),
                )
            } else {
                ActionOutcome::RunCommand(CommandSpec::captured(
                    "Active Listening Sockets & Counters",
                    "bash",
                    vec![
                        s("-c"),
                        s("echo 'Tip: install nethogs or iftop via [2] Packages -> Browse Official (fzf) for live per-process bandwidth.'; \
                           echo; echo '=== Listening Sockets (ss -tulnp) ==='; ss -tulnp 2>&1 || true; \
                           echo; echo '=== Interface Counters (ip -s -br link) ==='; ip -s -br link 2>&1 || true"),
                    ],
                ))
            }
        }

        ActionId::NetworkSpeedtest => {
            let script = s(
                "if command -v speedtest-cli >/dev/null 2>&1; then \
                   speedtest-cli --simple 2>&1; \
                 else \
                   echo '=== Quick Latency & Download Test (Cloudflare 25 MB) ==='; \
                   curl -sS -o /dev/null --max-time 20 \
                     -w 'DNS lookup:   %{time_namelookup}s\\nTCP connect:  %{time_connect}s\\nTLS + TTFB:   %{time_starttransfer}s\\nTotal time:   %{time_total}s\\nDownload:     %{speed_download} B/s\\n' \
                     'https://speed.cloudflare.com/__down?bytes=25000000' 2>&1 | \
                     awk '/Download:/ {printf \"Download:     %.2f Mbps (%.2f MB/s)\\n\", ($2*8)/1000000, $2/1000000; next} {print}'; \
                 fi",
            );
            ActionOutcome::RunCommand(CommandSpec::captured(
                "Network Speedtest",
                "bash",
                vec![s("-c"), script],
            ))
        }

        ActionId::FailedUnitsAndBootCheck => {
            let script = s(
                "echo '=== Failed Systemd Units ==='; \
                 systemctl --failed --no-pager 2>&1 || true; \
                 echo; echo '=== Boot Check Reconciliation ==='; \
                 if [ -f /run/omarchy/boot-check-reconciled ]; then \
                   echo 'Reconciled boot_id: ' \"$(cat /run/omarchy/boot-check-reconciled)\"; \
                 else \
                   echo 'Not reconciled on this host (/run/omarchy/boot-check-reconciled absent)'; \
                 fi; \
                 echo; echo '=== Maintenance State ==='; \
                 cat /var/lib/omarchy/state/maintenance/state.json 2>/dev/null || echo '{\"state\":\"normal\"}'; \
                 echo; echo '=== omarchy-update-boot-check.service ==='; \
                 systemctl status omarchy-update-boot-check.service --no-pager 2>&1 || true",
            );
            ActionOutcome::RunCommand(CommandSpec::captured(
                "Failed Units & Boot Check",
                "bash",
                vec![s("-c"), script],
            ))
        }

        // 2. Packages & Safe Upgrades
        ActionId::SafeSnapshotUpgrade => {
            let upgrade_cmd = if which("yay").is_some() {
                "yay -Syu"
            } else {
                "sudo pacman -Syu"
            };
            let script = format!(
                "echo '=== Nomarchy Safe Upgrade ==='; \
                 if command -v snapper >/dev/null 2>&1 && sudo snapper list >/dev/null 2>&1; then \
                   read -rp 'Create pre-upgrade Btrfs snapshot first? [Y/n] ' snap; \
                   if [[ ! $snap =~ ^[Nn]$ ]]; then \
                     sudo snapper create --description \"pre-upgrade-$(date +%Y%m%d-%H%M)\"; \
                   fi; \
                 fi; \
                 echo; \
                 {}; \
                 echo; read -rp 'Press Enter to return to Nomarchy...' _",
                upgrade_cmd
            );
            let spec = CommandSpec::interactive(
                format!("Safe Upgrade ({})", upgrade_cmd),
                "bash",
                vec![s("-c"), script],
            )
            .with_mutating();
            ActionOutcome::confirm_destructive(
                "Safe Snapshot-Backed System Upgrade",
                "Confirm & Upgrade (y)",
                vec![
                    format!("Upgrade command: {}", upgrade_cmd),
                    String::new(),
                    "Optionally creates a Btrfs snapper snapshot first (when snapper is configured),".into(),
                    "then runs an interactive full upgrade across Arch, pkgs.omarchy.org, & AUR repos.".into(),
                ],
                spec,
            )
        }

        ActionId::CheckUpdates => {
            let script = s(
                "echo '=== Official Repository Updates ==='; \
                 if command -v checkupdates >/dev/null 2>&1; then \
                   checkupdates 2>&1 || echo '(up to date)'; \
                 else \
                   pacman -Qu 2>&1 || echo '(up to date or local sync DB not refreshed)'; \
                 fi; \
                 if command -v yay >/dev/null 2>&1; then \
                   echo; echo '=== AUR Updates (yay -Qua) ==='; \
                   yay -Qua 2>&1 || echo '(none)'; \
                 fi",
            );
            ActionOutcome::RunCommand(CommandSpec::captured(
                "Available Package Updates",
                "bash",
                vec![s("-c"), script],
            ))
        }

        ActionId::FzfInstallOfficial => {
            if which("fzf").is_none() {
                return prepare_action(ActionId::InstallPackageForm, host);
            }
            let script = s(
                "mapfile -t pkg_arr < <(pacman -Slq | sort -u | fzf --multi --height=100% --border \
                   --header='Arch & pkgs.omarchy.org Repos · Tab=multi-select · Enter=install · Esc=cancel' \
                   --preview='pacman -Sii {1} 2>/dev/null' --preview-window=right:55%:wrap || true); \
                 if (( ${#pkg_arr[@]} > 0 )); then \
                   printf 'Installing: %s\\n' \"${pkg_arr[*]}\"; \
                   sudo pacman -S --needed \"${pkg_arr[@]}\"; \
                   echo; read -rp 'Press Enter to return to Nomarchy...' _; \
                 fi",
            );
            ActionOutcome::RunCommand(
                CommandSpec::interactive("Browse & Install Official Packages (fzf)", "bash", vec![s("-c"), script])
                    .with_mutating(),
            )
        }

        ActionId::FzfInstallAur => {
            if which("fzf").is_none() || which("yay").is_none() {
                return ActionOutcome::ShowText(local_text(
                    "AUR Browser Unavailable",
                    "check yay + fzf",
                    vec![
                        "Both `yay` and `fzf` are required for the interactive AUR browser.".into(),
                        "Use [Quick Install by Name] or install yay/fzf first.".into(),
                    ],
                ));
            }
            let script = s(
                "mapfile -t pkg_arr < <(yay -Slqa 2>/dev/null | sort -u | fzf --multi --height=100% --border \
                   --header='AUR Packages · Tab=multi-select · Enter=install · Esc=cancel' \
                   --preview='yay -Sii {1} 2>/dev/null' --preview-window=right:55%:wrap || true); \
                 if (( ${#pkg_arr[@]} > 0 )); then \
                   printf 'Installing from AUR: %s\\n' \"${pkg_arr[*]}\"; \
                   yay -S --needed \"${pkg_arr[@]}\"; \
                   echo; read -rp 'Press Enter to return to Nomarchy...' _; \
                 fi",
            );
            ActionOutcome::RunCommand(
                CommandSpec::interactive("Browse & Install AUR Packages (fzf)", "bash", vec![s("-c"), script])
                    .with_mutating(),
            )
        }

        ActionId::FzfRemovePackage => {
            if which("fzf").is_none() {
                return ActionOutcome::ShowText(local_text(
                    "fzf Not Found",
                    "which fzf",
                    vec!["Install `fzf` to use the interactive package removal browser.".into()],
                ));
            }
            let script = s(
                "mapfile -t pkg_arr < <(pacman -Qqe | sort | fzf --multi --height=100% --border \
                   --header='Explicitly Installed Packages · Tab=multi-select · Enter=remove (-Rns) · Esc=cancel' \
                   --preview='pacman -Qi {1} 2>/dev/null' --preview-window=right:55%:wrap || true); \
                 if (( ${#pkg_arr[@]} > 0 )); then \
                   printf 'Removing: %s\\n' \"${pkg_arr[*]}\"; \
                   sudo pacman -Rns \"${pkg_arr[@]}\"; \
                   echo; read -rp 'Press Enter to return to Nomarchy...' _; \
                 fi",
            );
            ActionOutcome::RunCommand(
                CommandSpec::interactive("Browse & Remove Packages (fzf)", "bash", vec![s("-c"), script])
                    .with_mutating(),
            )
        }

        ActionId::InstallPackageForm => ActionOutcome::OpenForm {
            kind: FormKind::InstallPackage,
            title: "Quick Install Package(s)".into(),
            help: "Enter space-separated Arch or AUR package names (e.g. nvtop amdgpu_top nethogs).".into(),
            fields: vec![
                FormField::new("Packages", "", "nvtop amdgpu_top"),
                FormField::new(
                    "Source (pacman/yay)",
                    if which("yay").is_some() { "yay" } else { "pacman" },
                    "pacman or yay",
                ),
            ],
        },

        ActionId::RolePackageOverlays => {
            let worker_pkgs = read_role_packages("agent-worker");
            let inf_pkgs = read_role_packages("inference");
            let nbde_pkgs = read_role_packages("recovery-nbde");
            ActionOutcome::OpenChecklist {
                kind: ChecklistKind::RolePackages,
                title: "Install Role Package Overlays".into(),
                help: "Space to toggle role overlays, Enter to review & install via pacman/yay.".into(),
                single_select: false,
                options: vec![
                    ChecklistOption {
                        id: "agent-worker".into(),
                        label: format!("agent-worker ({} pkgs)", worker_pkgs.len()),
                        detail: "herdr-core, podman, crun, libkrun, bubblewrap, nftables, caddy, socat".into(),
                        checked: host.roles.iter().any(|r| r == "agent-worker"),
                    },
                    ChecklistOption {
                        id: "inference".into(),
                        label: format!("inference ({} pkgs)", inf_pkgs.len()),
                        detail: "docker, buildx, compose, caddy, linux-omarchy-headers, nvtop, amdgpu_top".into(),
                        checked: host.roles.iter().any(|r| r == "inference"),
                    },
                    ChecklistOption {
                        id: "recovery-nbde".into(),
                        label: format!("recovery-nbde ({} pkgs)", nbde_pkgs.len()),
                        detail: "clevis, jose, cryptsetup, luksmeta, tpm2-tools, tinyssh, sbctl".into(),
                        checked: host.roles.iter().any(|r| r == "recovery-nbde"),
                    },
                ],
            }
        }

        ActionId::AlpmPlanPreview => ActionOutcome::OpenForm {
            kind: FormKind::AlpmPlan,
            title: "Preview ALPM Transaction Plan".into(),
            help: "Uses lib/server/alpm-plan (libalpm) to dry-run exact add/remove JSON.".into(),
            fields: vec![
                FormField::new("Mode (sysupgrade/sync)", "sysupgrade", "sysupgrade or sync"),
                FormField::new(
                    "Targets (optional)",
                    "",
                    "nvtop amdgpu_top (required for sync)",
                ),
            ],
        },

        ActionId::VerifyPackageManifest => {
            let checker = resolve_tool(
                &["/usr/share/omarchy/bin/omarchy-dev-check-server-packages"],
                "bin/omarchy-dev-check-server-packages",
                "omarchy-dev-check-server-packages",
            );
            let script = format!(
                "if [ -f install/omarchy-base.packages ]; then \
                   {} --base install/omarchy-base.packages --skip-pacman 2>&1; \
                 elif [ -f /usr/share/omarchy/install/omarchy-base.packages ]; then \
                   {} --repo /usr/share/omarchy --base /usr/share/omarchy/install/omarchy-base.packages --skip-pacman 2>&1; \
                 else \
                   {} --skip-pacman 2>&1; \
                 fi",
                sh_quote(&checker),
                sh_quote(&checker),
                sh_quote(&checker)
            );
            ActionOutcome::RunCommand(CommandSpec::captured(
                "Verify Server Package Manifest",
                "bash",
                vec![s("-c"), script],
            ))
        }

        ActionId::CheckUpstreamDrift => {
            let sync_tool = resolve_tool(
                &["/usr/share/omarchy/scripts/sync-upstream-omarchy.py"],
                "scripts/sync-upstream-omarchy.py",
                "sync-upstream-omarchy.py",
            );
            let script = format!(
                "if [ -x {tool} ]; then \
                   {tool} --markdown 2>&1; \
                 elif [ -f /usr/share/omarchy/UPSTREAM.json ]; then \
                   echo '=== Pinned Upstream Provenance (/usr/share/omarchy/UPSTREAM.json) ==='; \
                   cat /usr/share/omarchy/UPSTREAM.json; \
                   echo; echo '=== Live omacom/omarchy HEAD ==='; \
                   git ls-remote https://github.com/omacom/omarchy.git refs/heads/quattro 2>&1 || true; \
                 else \
                   echo 'Run from a nomarchy checkout or install nomarchy-server package to inspect UPSTREAM.json.'; \
                 fi",
                tool = sh_quote(&sync_tool)
            );
            ActionOutcome::RunCommand(CommandSpec::captured(
                "Upstream Omarchy Drift Check",
                "bash",
                vec![s("-c"), script],
            ))
        }

        ActionId::RefreshKeyrings => {
            let script = s(
                "sudo pacman -Sy --needed archlinux-keyring omarchy-keyring && \
                 echo 'Keyrings updated successfully.'; \
                 echo; read -rp 'Press Enter to return to Nomarchy...' _",
            );
            ActionOutcome::confirm(
                "Refresh Arch & Omarchy Pacman Keyrings",
                vec![
                    "Runs `sudo pacman -Sy --needed archlinux-keyring omarchy-keyring`.".into(),
                    "Useful if package upgrades report expired or unknown PGP signatures.".into(),
                ],
                CommandSpec::interactive("Refresh Pacman Keyrings", "bash", vec![s("-c"), script])
                    .with_mutating(),
            )
        }

        ActionId::CleanCacheAndOrphans => {
            let spec = CommandSpec::interactive(
                "Clean Package Cache & Inspect Orphans",
                "bash",
                vec![
                    s("-c"),
                    s("echo '=== Pruning pacman cache (keeping latest 2 versions) ==='; \
                       if command -v paccache >/dev/null 2>&1; then sudo paccache -rk2; else echo 'paccache not installed'; fi; \
                       echo; echo '=== Orphaned Packages (pacman -Qtdq) ==='; \
                       mapfile -t orphan_arr < <(pacman -Qtdq 2>/dev/null || true); \
                       if (( ${#orphan_arr[@]} > 0 )); then \
                         printf '%s\\n' \"${orphan_arr[@]}\"; \
                         echo; read -rp 'Remove these orphans now? [y/N] ' ans; \
                         if [[ $ans =~ ^[Yy]$ ]]; then sudo pacman -Rns \"${orphan_arr[@]}\"; fi; \
                       else \
                         echo 'No orphaned packages found.'; \
                       fi; \
                       echo; read -rp 'Press Enter to return to Nomarchy...' _"),
                ],
            )
            .with_mutating();
            ActionOutcome::confirm(
                "Clean Package Cache & Check Orphans",
                vec![
                    "Runs `sudo paccache -rk2` and interactively offers to remove any `pacman -Qtdq` orphans.".into(),
                ],
                spec,
            )
        }

        // 3. Dev Environments & Databases
        ActionId::DevRuntimesOverview => {
            let script = s(
                "echo '=== mise Managed Runtimes ==='; \
                 if command -v mise >/dev/null 2>&1; then mise ls 2>&1 || true; else echo 'mise not installed'; fi; \
                 echo; echo '=== Core Server Dev Tooling ==='; \
                 for tool in git nvim hx tmux gh uv node bun deno python3 go rustc ruby docker podman; do \
                   if command -v \"$tool\" >/dev/null 2>&1; then \
                     ver=$(\"$tool\" --version 2>/dev/null | head -n1 || echo installed); \
                     printf '  %-10s %s\\n' \"$tool\" \"$ver\"; \
                   fi; \
                 done",
            );
            ActionOutcome::RunCommand(CommandSpec::captured(
                "Installed Runtimes & Toolchain",
                "bash",
                vec![s("-c"), script],
            ))
        }

        ActionId::InstallDevRuntimes => ActionOutcome::OpenChecklist {
            kind: ChecklistKind::InstallDevRuntimes,
            title: "Install Language Runtimes via mise".into(),
            help: "Space to toggle languages, Enter to install globally via `mise use --global <lang>@latest`.".into(),
            single_select: false,
            options: vec![
                ChecklistOption { id: "node".into(), label: "Node.js (LTS)".into(), detail: "mise use --global node@lts".into(), checked: false },
                ChecklistOption { id: "bun".into(), label: "Bun".into(), detail: "mise use --global bun@latest".into(), checked: false },
                ChecklistOption { id: "deno".into(), label: "Deno".into(), detail: "mise use --global deno@latest".into(), checked: false },
                ChecklistOption { id: "python".into(), label: "Python + uv".into(), detail: "mise use --global python@latest uv@latest".into(), checked: false },
                ChecklistOption { id: "go".into(), label: "Go".into(), detail: "mise use --global go@latest".into(), checked: false },
                ChecklistOption { id: "rust".into(), label: "Rust".into(), detail: "mise use --global rust@latest".into(), checked: false },
                ChecklistOption { id: "ruby".into(), label: "Ruby".into(), detail: "mise use --global ruby@latest".into(), checked: false },
                ChecklistOption { id: "zig".into(), label: "Zig".into(), detail: "mise use --global zig@latest".into(), checked: false },
                ChecklistOption { id: "elixir".into(), label: "Elixir + Erlang".into(), detail: "mise use --global erlang@latest elixir@latest".into(), checked: false },
                ChecklistOption { id: "java".into(), label: "Java (Temurin)".into(), detail: "mise use --global java@temurin-21".into(), checked: false },
            ],
        },

        ActionId::UpgradeMiseRuntimes => {
            let spec = CommandSpec::interactive(
                "Upgrade All mise Runtimes",
                "bash",
                vec![
                    s("-c"),
                    s("mise upgrade && mise ls; echo; read -rp 'Press Enter to return to Nomarchy...' _"),
                ],
            )
            .with_mutating();
            ActionOutcome::confirm(
                "Upgrade All mise Runtimes",
                vec![
                    "Runs `mise upgrade` to update installed global language toolchains.".into(),
                ],
                spec,
            )
        }

        ActionId::ContainerDatabases => ActionOutcome::OpenPicker {
            kind: PickerKind::ContainerDb,
            title: "Quick Container Databases (Docker / Podman)".into(),
            help: "Launch local dev databases bound to 127.0.0.1 with data under /data/databases.".into(),
            options: vec![
                ("status".into(), "Inspect running database containers".into()),
                ("postgres".into(), "PostgreSQL 17 (127.0.0.1:5432, secret in $DB_ROOT/.postgres.env)".into()),
                ("redis".into(), "Valkey / Redis 8 (127.0.0.1:6379)".into()),
                ("mariadb".into(), "MariaDB 11 (127.0.0.1:3306, secret in $DB_ROOT/.mariadb.env)".into()),
                ("qdrant".into(), "Qdrant Vector DB v1.13.4 (127.0.0.1:6333 — great for Local AI)".into()),
            ],
        },

        ActionId::InstallDevCliTools => ActionOutcome::OpenChecklist {
            kind: ChecklistKind::InstallDevCliTools,
            title: "Install Dev CLI & Editor Tools".into(),
            help: "Space to toggle tools, Enter to install via pacman/yay.".into(),
            single_select: false,
            options: vec![
                ChecklistOption { id: "github-cli".into(), label: "GitHub CLI (gh)".into(), detail: "PRs, issues, releases & git auth from SSH".into(), checked: which("gh").is_none() },
                ChecklistOption { id: "helix".into(), label: "Helix Editor (hx)".into(), detail: "Post-modern modal terminal editor".into(), checked: false },
                ChecklistOption { id: "uv".into(), label: "uv (Fast Python Manager)".into(), detail: "Rust-powered Python package & venv tool".into(), checked: false },
                ChecklistOption { id: "dust".into(), label: "dust (Disk Usage Tree)".into(), detail: "Visual tree alternative to du".into(), checked: false },
                ChecklistOption { id: "hyperfine".into(), label: "hyperfine (Benchmarking)".into(), detail: "Statistical CLI benchmarking tool".into(), checked: false },
                ChecklistOption { id: "nethogs".into(), label: "nethogs (Per-Process Net)".into(), detail: "Live per-process bandwidth monitor".into(), checked: false },
            ],
        },

        // 4. Local AI & GPU Inference
        ActionId::LocalAiStatus => {
            let mut lines = vec![
                "=== 0xSero Local AI Stack ===".into(),
                format!(
                    "Installed:        {}",
                    if host.local_ai_installed { "YES" } else { "NO (run Install / Update 0xSero Local AI)" }
                ),
                format!(
                    "Routes JSON:      {}",
                    if host.local_ai_routes_up {
                        "/run/omarchy-ai/routes.json (PRESENT)"
                    } else {
                        "/run/omarchy-ai/routes.json (not active)"
                    }
                ),
                format!("Egress Mode:      {}", host.egress_mode),
                format!(
                    "Egress Remote AI: {}",
                    host.egress_remote_url.as_deref().unwrap_or("(local router)")
                ),
                String::new(),
                "=== Detected GPUs ===".into(),
            ];
            if host.gpus.is_empty() {
                lines.push("  (no discrete or DRM GPU detected)".into());
            } else {
                for g in &host.gpus {
                    let busy = g.busy_pct.map(|b| format!("{}% busy", b)).unwrap_or_else(|| "busy n/a".into());
                    let vram = match (g.vram_used_mib, g.vram_total_mib) {
                        (Some(u), Some(t)) => format!("VRAM {}/{} MiB", u, t),
                        _ => "VRAM n/a".into(),
                    };
                    lines.push(format!("  {}  {}  |  {}  |  {}", g.card, g.vendor, busy, vram));
                }
            }
            lines.push(String::new());
            lines.push(format!("=== /data/models ({}) ===", host.local_ai_models.len()));
            if host.local_ai_models.is_empty() {
                lines.push("  (no models found in /data/models)".into());
            } else {
                for m in &host.local_ai_models {
                    lines.push(format!("  • {}", m));
                }
            }
            ActionOutcome::ShowText(local_text("Local AI Stack Overview", "probe:/data/local-ai", lines))
        }

        ActionId::InstallLocalAi => {
            let script = s(
                "set -e; \
                 if [ -n \"${OMARCHY_LOCAL_AI_DIR:-}\" ]; then \
                   TARGET=\"$OMARCHY_LOCAL_AI_DIR\"; \
                 elif { [ -d /data/local-ai ] && [ -w /data/local-ai ]; } || { [ ! -e /data/local-ai ] && [ -d /data ] && [ -w /data ]; }; then \
                   TARGET=\"/data/local-ai/omarchy-local-ai\"; \
                 else \
                   TARGET=\"$HOME/.local/share/omarchy-local-ai\"; \
                 fi; \
                 mkdir -p \"$(dirname \"$TARGET\")\" \"$HOME/.local/bin\" \"$HOME/.cache/omarchy/local-ai\"; \
                 echo \"=== 0xSero/omarchy-local-ai -> $TARGET ===\"; \
                 if [ -d \"$TARGET/.git\" ]; then \
                   git -C \"$TARGET\" pull --ff-only; \
                 else \
                   git clone https://github.com/0xSero/omarchy-local-ai.git \"$TARGET\"; \
                 fi; \
                 if [ -x \"$TARGET/bin/omarchy-local-ai\" ]; then \
                   ln -sfn \"$TARGET/bin/omarchy-local-ai\" \"$HOME/.local/bin/omarchy-local-ai\"; \
                 fi; \
                 if [ -d /data/models ] && [ -w /data/models ]; then \
                   M_LINK=\"$HOME/.cache/omarchy/local-ai/models\"; \
                   if [ -L \"$M_LINK\" ] || [ ! -e \"$M_LINK\" ]; then \
                     ln -sfn /data/models \"$M_LINK\"; \
                   elif [ -d \"$M_LINK\" ] && rmdir \"$M_LINK\" 2>/dev/null; then \
                     ln -sfn /data/models \"$M_LINK\"; \
                   fi; \
                 fi; \
                 echo; \
                 if [ -x \"$TARGET/bin/omarchy-local-ai\" ]; then \
                   echo '=== omarchy-local-ai readiness ==='; \
                   \"$TARGET/bin/omarchy-local-ai\" readiness 2>&1 || true; \
                   echo 'Note: upstream omarchy-local-ai targets desktop Omarchy (Sudoless Docker helper); headless Nomarchy servers can serve directly via gufo or llama-server / Docker in omarchy-inference.slice.'; \
                 elif [ -x \"$TARGET/install.sh\" ]; then \
                   read -rp \"Run $TARGET/install.sh now? [Y/n] \" ans; \
                   if [[ ! $ans =~ ^[Nn]$ ]]; then (cd \"$TARGET\" && ./install.sh); fi; \
                 else \
                   echo \"Repository ready at $TARGET.\"; \
                   ls -la \"$TARGET\"; \
                 fi; \
                 echo; read -rp 'Press Enter to return to Nomarchy...' _",
            );
            let spec = CommandSpec::interactive("Install / Update 0xSero Local AI", "bash", vec![s("-c"), script])
                .with_mutating();
            ActionOutcome::confirm(
                "Install / Update 0xSero omarchy-local-ai",
                vec![
                    "Source: https://github.com/0xSero/omarchy-local-ai".into(),
                    "Target: /data/local-ai/omarchy-local-ai (links models cache -> /data/models)".into(),
                    String::new(),
                    "Clones/updates the repository, symlinks ~/.local/bin/omarchy-local-ai, and checks readiness.".into(),
                ],
                spec,
            )
        }

        ActionId::LocalAiRecipes => {
            let script = s(
                "export PATH=\"/opt/rocm/bin:$HOME/.local/bin:$PATH\"; \
                 LAI=$(command -v omarchy-local-ai || echo /data/local-ai/omarchy-local-ai/bin/omarchy-local-ai); \
                 if [ -x \"$LAI\" ]; then \
                   echo '=== omarchy-local-ai readiness ==='; \
                   \"$LAI\" readiness 2>&1 || true; \
                   echo; echo '=== omarchy-local-ai snapshot ==='; \
                   if command -v jq >/dev/null 2>&1; then \"$LAI\" snapshot 2>/dev/null | jq . || \"$LAI\" snapshot 2>&1; else \"$LAI\" snapshot 2>&1; fi; \
                 elif [ -f /run/omarchy-ai/snapshot.json ]; then \
                   echo '=== /run/omarchy-ai/snapshot.json ==='; \
                   (command -v jq >/dev/null && jq . /run/omarchy-ai/snapshot.json || cat /run/omarchy-ai/snapshot.json); \
                 else \
                   echo 'omarchy-local-ai CLI not found on PATH or /data/local-ai/omarchy-local-ai.'; \
                 fi; \
                 GUFO=$(command -v gufo || echo /data/local-ai/gufo/build/release/gufo); \
                 if [ -x \"$GUFO\" ]; then \
                   echo; echo '=== Gufo Engine ==='; \
                   \"$GUFO\" --version 2>&1 || true; \
                   \"$GUFO\" diagnose 2>&1 || true; \
                 fi",
            );
            ActionOutcome::RunCommand(CommandSpec::captured(
                "Local AI Models & Recipes",
                "bash",
                vec![s("-c"), script],
            ))
        }

        ActionId::InstallHarnessBridge => {
            let script = s(
                "set -e; \
                 if [ -n \"${OMARCHY_HARNESS_BRIDGE_DIR:-}\" ]; then \
                   TARGET=\"$OMARCHY_HARNESS_BRIDGE_DIR\"; \
                 elif { [ -d /data/local-ai ] && [ -w /data/local-ai ]; } || { [ ! -e /data/local-ai ] && [ -d /data ] && [ -w /data ]; }; then \
                   TARGET=\"/data/local-ai/harness-bridge\"; \
                 else \
                   TARGET=\"$HOME/.local/share/harness-bridge\"; \
                 fi; \
                 mkdir -p \"$(dirname \"$TARGET\")\"; \
                 echo \"=== 0xSero/harness-bridge -> $TARGET ===\"; \
                 if [ -d \"$TARGET/.git\" ]; then \
                   git -C \"$TARGET\" pull --ff-only; \
                 else \
                   git clone https://github.com/0xSero/harness-bridge.git \"$TARGET\"; \
                 fi; \
                 ls -la \"$TARGET\"; \
                 echo; read -rp 'Press Enter to return to Nomarchy...' _",
            );
            let spec = CommandSpec::interactive("Install / Update 0xSero harness-bridge", "bash", vec![s("-c"), script])
                .with_mutating();
            ActionOutcome::confirm(
                "Install / Update 0xSero harness-bridge",
                vec![
                    "Source: https://github.com/0xSero/harness-bridge".into(),
                    "Bridges local AI inference endpoints into coding agent harnesses.".into(),
                ],
                spec,
            )
        }

        ActionId::GpuRuntimeDetect => {
            let script = s(
                "export PATH=\"/opt/rocm/bin:$HOME/.local/bin:$PATH\"; \
                 echo '=== PCI Display / Accelerator Devices ==='; \
                 lspci 2>/dev/null | grep -iE 'vga|3d|display|accel' || echo '(lspci unavailable or no GPU)'; \
                 echo; echo '=== DRM & Compute Nodes ==='; \
                 ls -l /dev/dri /dev/kfd /dev/accel 2>/dev/null || echo '(none)'; \
                 echo; echo '=== DRM VRAM & GTT Allocations ==='; \
                 for d in /sys/class/drm/card*/device; do \
                   [ -f \"$d/mem_info_vram_total\" ] || continue; \
                   card=$(basename \"$(dirname \"$d\")\"); \
                   vu=$(awk '{printf \"%.0f\", $1/1048576}' \"$d/mem_info_vram_used\" 2>/dev/null || echo 0); \
                   vt=$(awk '{printf \"%.0f\", $1/1048576}' \"$d/mem_info_vram_total\" 2>/dev/null || echo 0); \
                   gu=$(awk '{printf \"%.0f\", $1/1048576}' \"$d/mem_info_gtt_used\" 2>/dev/null || echo 0); \
                   gt=$(awk '{printf \"%.0f\", $1/1048576}' \"$d/mem_info_gtt_total\" 2>/dev/null || echo 0); \
                   dpm=$(cat \"$d/power_dpm_force_performance_level\" 2>/dev/null || echo n/a); \
                   printf '  %-8s VRAM %s/%s MiB | GTT %s/%s MiB | DPM %s\\n' \"$card\" \"$vu\" \"$vt\" \"$gu\" \"$gt\" \"$dpm\"; \
                 done; \
                 echo; echo '=== AMD TTM / Unified RAM & NVIDIA Modprobe ==='; \
                 cat /sys/module/ttm/parameters/pages_limit 2>/dev/null | awk '{printf \"ttm.pages_limit = %s (~%.1f GiB)\\n\", $1, ($1*4096)/(1024^3)}' || echo '(ttm module not loaded)'; \
                 cat /etc/modprobe.d/92-omarchy-server-apu.conf /etc/udev/rules.d/93-omarchy-server-amdgpu-dpm.rules /etc/modprobe.d/omarchy-nvidia-access.conf 2>/dev/null || true; \
                 echo; echo '=== Tooling Availability ==='; \
                 for bin in nvidia-smi amd-smi rocm-smi rocminfo vulkaninfo gufo llama-server llama-bench ollama nvtop amdgpu_top docker podman crun; do \
                   printf '  %-14s %s\\n' \"$bin\" \"$(command -v \"$bin\" || echo 'not installed')\"; \
                 done",
            );
            ActionOutcome::RunCommand(CommandSpec::captured(
                "GPU, ROCm / CUDA & Strix TTM Check",
                "bash",
                vec![s("-c"), script],
            ))
        }

        ActionId::InstallInferenceStack => {
            let pkgs = read_role_packages("inference");
            let pkg_str = if pkgs.is_empty() {
                s("docker docker-buildx docker-compose caddy linux-omarchy-headers nvtop amdgpu_top")
            } else {
                pkgs.join(" ")
            };
            let installer = if which("yay").is_some() { "yay" } else { "sudo pacman" };
            let cmd = format!(
                "{} -S --needed {}; echo; read -rp 'Press Enter to return to Nomarchy...' _",
                installer, pkg_str
            );
            let spec = CommandSpec::interactive("Install Inference Role Stack", "bash", vec![s("-c"), cmd])
                .with_mutating();
            ActionOutcome::confirm(
                "Install Inference Role Packages",
                vec![
                    format!("Packages: {}", pkg_str),
                    String::new(),
                    "Note: Base Nomarchy keeps Docker out of server-base/agent-worker;".into(),
                    "this installs the inference role overlay (Docker + GPU monitors + Caddy).".into(),
                ],
                spec,
            )
        }

        ActionId::EgressStatus => {
            let script = s(
                "echo '=== Egress Gateway Socket ==='; \
                 ls -la /run/omarchy-egress/ 2>&1 || echo '(directory absent)'; \
                 echo; echo '=== /etc/omarchy-egress/worker.env ==='; \
                 if [ -f /etc/omarchy-egress/worker.env ]; then cat /etc/omarchy-egress/worker.env; else echo '(not present — local router mode)'; fi; \
                 echo; echo '=== omarchy-egress-caddy.service ==='; \
                 systemctl status omarchy-egress-caddy.service --no-pager 2>&1 || true",
            );
            ActionOutcome::RunCommand(CommandSpec::captured(
                "Egress Gateway & Socket Status",
                "bash",
                vec![s("-c"), script],
            ))
        }

        ActionId::ConfigureEgressMode => ActionOutcome::OpenForm {
            kind: FormKind::ConfigureEgress,
            title: "Configure Egress Mode (/etc/omarchy-egress/worker.env)".into(),
            help: "Set Mode to 'local' (removes worker.env) or 'worker' (writes remote AI URL).".into(),
            fields: vec![
                FormField::new(
                    "Mode (local/worker)",
                    if host.egress_mode == "remote-worker" { "worker" } else { "local" },
                    "local or worker",
                ),
                FormField::new(
                    "Remote AI URL",
                    host.egress_remote_url
                        .clone()
                        .unwrap_or_else(|| s("http://127.0.0.1:18400")),
                    "https://ai.tailnet.ts.net",
                ),
                FormField::new(
                    "Allow HTTP (0/1)",
                    "1",
                    "0 for HTTPS-only, 1 for LAN/loopback HTTP",
                ),
            ],
        },

        ActionId::ValidateAndRestartEgress => {
            let script = s(
                "cfg=/etc/omarchy-egress/Caddyfile; \
                 if [ -f /etc/omarchy-egress/worker.env ]; then \
                   set -a; source /etc/omarchy-egress/worker.env; set +a; \
                   export OMARCHY_EGRESS_REMOTE_WORKER_TOKEN=\"${OMARCHY_EGRESS_REMOTE_WORKER_TOKEN:-validation-placeholder}\"; \
                   cfg=/etc/omarchy-egress/Caddyfile.worker; \
                 fi; \
                 echo \"Validating $cfg...\"; \
                 caddy validate --config \"$cfg\" && systemctl restart omarchy-egress-caddy.service && systemctl is-active omarchy-egress-caddy.service",
            );
            let spec = CommandSpec::captured("Validate & Restart Egress Broker", "bash", vec![s("-c"), script])
                .with_sudo()
                .with_mutating();
            ActionOutcome::confirm(
                "Validate Caddyfile & Restart Egress Broker",
                vec![
                    "Validates the active Caddyfile and restarts omarchy-egress-caddy.service.".into(),
                ],
                spec,
            )
        }

        ActionId::TailEgressLogs => ActionOutcome::RunCommand(CommandSpec::captured(
            "Egress Broker Logs (last 80 lines)",
            "journalctl",
            vec![s("-u"), s("omarchy-egress-caddy.service"), s("-n"), s("80"), s("--no-pager")],
        )),

        // 5. AI Agents & Workspaces
        ActionId::AgentInventory => {
            let mut lines = vec![
                "=== AI Agent Harness Inventory ===".into(),
                format!(
                    "Default Agent: {}",
                    host.default_agent.as_deref().unwrap_or("(unset)")
                ),
                String::new(),
                format!("{:<16} {:<10} {}", "HARNESS", "STATUS", "PATH"),
                "─".repeat(64),
            ];
            for a in &host.agents {
                lines.push(format!(
                    "{:<16} {:<10} {}",
                    a.name,
                    if a.installed { "INSTALLED" } else { "missing" },
                    a.path.as_deref().unwrap_or("—")
                ));
            }
            lines.push(String::new());
            lines.push(format!(
                "/data/agent-accounts: {}  (expected 0700)",
                host.agent_accounts_mode.as_deref().unwrap_or("absent")
            ));
            lines.push(format!(
                "/data/workspaces:     {} directories",
                host.workspaces.len()
            ));
            ActionOutcome::ShowText(local_text("Agent Harness Inventory", "probe:PATH + /data", lines))
        }

        ActionId::SetDefaultAgent => ActionOutcome::OpenPicker {
            kind: PickerKind::DefaultAgent,
            title: "Select Default AI Agent (~/.config/omarchy/default-agent)".into(),
            help: "Sets the default coding agent harness used by Nomarchy shortcuts.".into(),
            options: host
                .agents
                .iter()
                .map(|a| {
                    let badge = if a.installed { "installed" } else { "not installed" };
                    let cur = if host.default_agent.as_deref() == Some(a.name) {
                        " [current]"
                    } else {
                        ""
                    };
                    (a.name.to_string(), format!("{}{}", badge, cur))
                })
                .collect(),
        },

        ActionId::InstallAgentCli => ActionOutcome::OpenChecklist {
            kind: ChecklistKind::InstallAgentCli,
            title: "Install / Update AI Agent CLI".into(),
            help: "Pick an AI coding harness to install or update interactively.".into(),
            single_select: true,
            options: vec![
                ChecklistOption {
                    id: "claude".into(),
                    label: "Claude Code (claude)".into(),
                    detail: "npm install -g @anthropic-ai/claude-code".into(),
                    checked: true,
                },
                ChecklistOption {
                    id: "codex".into(),
                    label: "OpenAI Codex CLI (codex)".into(),
                    detail: "npm install -g @openai/codex".into(),
                    checked: false,
                },
                ChecklistOption {
                    id: "opencode".into(),
                    label: "OpenCode (opencode)".into(),
                    detail: "yay -S --needed opencode (prompts & previews fallback script if yay absent)".into(),
                    checked: false,
                },
                ChecklistOption {
                    id: "herdr-core".into(),
                    label: "herdr-core (Sandboxed Agent Orchestrator)".into(),
                    detail: "yay -S --needed herdr-core (from agent-worker.packages)".into(),
                    checked: false,
                },
                ChecklistOption {
                    id: "pi".into(),
                    label: "Pi Coding Agent (pi)".into(),
                    detail: "npm install -g @mariozechner/pi-coding-agent".into(),
                    checked: false,
                },
            ],
        },

        ActionId::ActiveAgentSessions => {
            let mut opts: Vec<(String, String)> = host
                .tmux_sessions
                .iter()
                .map(|sess| {
                    let name = sess.split_whitespace().next().unwrap_or(sess).to_string();
                    (format!("attach:{}", name), format!("Attach tmux session: {}", sess))
                })
                .collect();
            opts.push((
                "new-tmux".into(),
                "Start new tmux agent session ('nomarchy-agents')".into(),
            ));
            opts.push((
                "cgls".into(),
                "Inspect omarchy-agents.slice cgroup tree (systemd-cgls)".into(),
            ));
            ActionOutcome::OpenPicker {
                kind: PickerKind::TmuxSession,
                title: "Active Agent Sessions (tmux & cgroup)".into(),
                help: "Attach directly to a running tmux session, start a new one, or inspect agent cgroups.".into(),
                options: opts,
            }
        }

        ActionId::AgentAccountsStatus => {
            let script = s(
                "echo '=== /data/agent-accounts (shielded with --perms 0000 inside sandbox) ==='; \
                 ls -ld /data/agent-accounts 2>&1 || echo '(absent)'; \
                 echo; echo '=== ~/.local/state/omarchy/agents ==='; \
                 ls -la \"$HOME/.local/state/omarchy/agents\" 2>&1 || echo '(absent)'; \
                 echo; echo '=== Active Agent Cgroup Processes ==='; \
                 systemd-cgls /omarchy.slice/omarchy-agents.slice --no-pager 2>&1 || echo '(omarchy-agents.slice inactive)'",
            );
            ActionOutcome::RunCommand(CommandSpec::captured(
                "Agent Accounts & Isolation",
                "bash",
                vec![s("-c"), script],
            ))
        }

        ActionId::ListWorkspaces => {
            let script = s(
                "ROOT=\"${OMARCHY_WORKSPACES_DIR:-/data/workspaces}\"; \
                 echo \"=== Workspaces under $ROOT ===\"; \
                 if [ ! -d \"$ROOT\" ]; then echo '(directory does not exist)'; exit 0; fi; \
                 for d in \"$ROOT\"/*; do \
                   [ -d \"$d\" ] || continue; \
                   name=$(basename \"$d\"); \
                   if git -C \"$d\" rev-parse --is-inside-work-tree >/dev/null 2>&1; then \
                     br=$(git -C \"$d\" branch --show-current 2>/dev/null || echo detached); \
                     fsm=$(git -C \"$d\" fsmonitor--daemon status 2>&1 | head -n1 || true); \
                     printf '  %-24s [git:%-18s] %s\\n' \"$name\" \"$br\" \"$fsm\"; \
                   else \
                     printf '  %-24s [dir]\\n' \"$name\"; \
                   fi; \
                 done",
            );
            ActionOutcome::RunCommand(CommandSpec::captured(
                "Workspaces & Git Worktrees",
                "bash",
                vec![s("-c"), script],
            ))
        }

        ActionId::CreateWorktree => {
            let default_repo = host
                .workspaces
                .first()
                .map(|w| format!("/data/workspaces/{}", w))
                .unwrap_or_else(|| s("/data/workspaces/myrepo"));
            ActionOutcome::OpenForm {
                kind: FormKind::CreateWorktree,
                title: "Create Fast Git Worktree (omarchy-worktree)".into(),
                help: "Creates a worktree under /data/workspaces with fsmonitor & untrackedCache.".into(),
                fields: vec![
                    FormField::new("Source Repo Path", default_repo, "/data/workspaces/myrepo"),
                    FormField::new("Worktree Name", "", "agent-task-1"),
                    FormField::new("Git Ref", "HEAD", "HEAD or main"),
                ],
            }
        }

        ActionId::RemoveWorktree => {
            let default_repo = host
                .workspaces
                .first()
                .map(|w| format!("/data/workspaces/{}", w))
                .unwrap_or_else(|| s("/data/workspaces/myrepo"));
            ActionOutcome::OpenForm {
                kind: FormKind::RemoveWorktree,
                title: "Remove Git Worktree (omarchy-worktree)".into(),
                help: "Stops fsmonitor--daemon cleanly, removes worktree & deletes branch.".into(),
                fields: vec![
                    FormField::new("Source Repo Path", default_repo, "/data/workspaces/myrepo"),
                    FormField::new("Worktree Name", "", "agent-task-1"),
                ],
            }
        }

        ActionId::SandboxSmokeTest => {
            let sandbox = resolve_tool(
                &["/usr/share/omarchy/lib/server/omarchy-sandbox-run"],
                "lib/server/omarchy-sandbox-run.sh",
                "omarchy-sandbox-run",
            );
            let q_sb = sh_quote(&sandbox);
            let script = format!(
                "set -euo pipefail; \
                 SMOKE=$(mktemp -d /tmp/nomarchy-sandbox-smoke.XXXXXX); \
                 trap 'rm -rf \"$SMOKE\"' EXIT; \
                 echo \"Sandbox launcher: {raw}\"; \
                 echo; \
                 echo \"=== 1. Positive Isolation Check (--net none --workspace $SMOKE) ===\"; \
                 {q_sb} --net none --workspace \"$SMOKE\" -- sh -c \
                   'echo \"[PASS] uid=$(id -u) writable=$(touch \"$1/ok\" && echo yes)\"; \
                    if ls /data/agent-accounts >/dev/null 2>&1; then \
                      echo \"[WARN] /data/agent-accounts readable!\"; exit 1; \
                    else \
                      echo \"[PASS] /data/agent-accounts shielded (0000)\"; \
                    fi' _ \"$SMOKE\"; \
                 echo; \
                 echo \"=== 2. Negative Policy Check (--workspace /etc must be rejected) ===\"; \
                 if {q_sb} --net none --workspace /etc -- true 2>&1; then \
                   echo \"[FAIL] /etc workspace was NOT rejected!\"; \
                   exit 1; \
                 else \
                   echo \"[PASS] /etc workspace rejected as expected\"; \
                 fi",
                raw = sandbox,
                q_sb = q_sb
            );
            ActionOutcome::RunCommand(CommandSpec::captured(
                "Sandbox Smoke Test (--net none)",
                "bash",
                vec![s("-c"), script],
            ))
        }

        ActionId::LaunchLazygit => {
            let default_dir = host
                .workspaces
                .first()
                .map(|w| format!("/data/workspaces/{}", w))
                .unwrap_or_else(|| {
                    std::env::current_dir()
                        .map(|p| p.to_string_lossy().into_owned())
                        .unwrap_or_else(|_| s("/data/workspaces"))
                });
            ActionOutcome::OpenForm {
                kind: FormKind::LaunchLazygit,
                title: "Open lazygit in Workspace".into(),
                help: "Enter the git repository or worktree directory to open in lazygit.".into(),
                fields: vec![FormField::new("Repository Path", default_dir, "/data/workspaces/myrepo")],
            }
        }

        // 6. Roles, Slices & Hardware
        ActionId::ConfigureServerRoles => ActionOutcome::OpenChecklist {
            kind: ChecklistKind::ServerRoles,
            title: "Configure /etc/omarchy-server-roles".into(),
            help: "Space to toggle roles, Enter to write /etc/omarchy-server-roles & recalculate slices.".into(),
            single_select: false,
            options: vec![
                ChecklistOption {
                    id: "server-base".into(),
                    label: "server-base (always recommended)".into(),
                    detail: "Core headless Nomarchy Server profile".into(),
                    checked: true,
                },
                ChecklistOption {
                    id: "agent-worker".into(),
                    label: "agent-worker".into(),
                    detail: "Sandboxed AI coding workspaces, bwrap & omarchy-agents.slice".into(),
                    checked: host.roles.iter().any(|r| r == "agent-worker"),
                },
                ChecklistOption {
                    id: "inference".into(),
                    label: "inference".into(),
                    detail: "Dedicated RAM/CPU reservation in omarchy-inference.slice (needs >=20G with worker)".into(),
                    checked: host.roles.iter().any(|r| r == "inference"),
                },
                ChecklistOption {
                    id: "recovery-nbde".into(),
                    label: "recovery-nbde".into(),
                    detail: "Encrypted boot / Clevis / TPM2 / tinyssh NBDE recovery profile".into(),
                    checked: host.roles.iter().any(|r| r == "recovery-nbde"),
                },
            ],
        },

        ActionId::PreviewCgroupLimits => {
            let calc = resolve_tool(
                &["/usr/share/omarchy/lib/server/omarchy-server-calc-limits"],
                "lib/server/omarchy-server-calc-limits",
                "omarchy-server-calc-limits",
            );
            let roles_csv = host.roles.join(",");
            ActionOutcome::RunCommand(CommandSpec::captured(
                format!("Preview Cgroup Limits ({})", roles_csv),
                calc,
                vec![s("--roles"), roles_csv, s("--json")],
            ))
        }

        ActionId::ApplyCgroupLimits => {
            let calc = resolve_tool(
                &["/usr/share/omarchy/lib/server/omarchy-server-calc-limits"],
                "lib/server/omarchy-server-calc-limits",
                "omarchy-server-calc-limits",
            );
            let roles_csv = host.roles.join(",");
            let script = format!(
                "{} --roles {} --apply --json && systemctl daemon-reload && (udevadm control --reload 2>/dev/null || true) && echo 'Applied and reloaded systemd.'",
                sh_quote(&calc),
                sh_quote(&roles_csv)
            );
            let spec = CommandSpec::captured("Apply Cgroup Limits & Reload", "bash", vec![s("-c"), script])
                .with_sudo()
                .with_mutating();
            ActionOutcome::confirm(
                "Apply Topology-Scaled Cgroup v2 Limits",
                vec![
                    format!("Active roles: {}", roles_csv),
                    format!("Topology:     {} vCPU / {} MiB RAM", host.cpu_cores, host.mem_total_mib),
                    String::new(),
                    "Writes slice limits, APU GTT/DPM rules when applicable, and reloads systemd/udev.".into(),
                ],
                spec,
            )
        }

        ActionId::LiveSliceTelemetry => {
            let mut lines = vec![
                "=== Nomarchy Cgroup v2 Slices ===".into(),
                format!(
                    "{:<28} {:<10} {:<10} {:<10} {:<10} {}",
                    "SLICE", "STATE", "CURRENT", "HIGH", "MAX", "CPU QUOTA"
                ),
                "─".repeat(82),
            ];
            for sl in &host.slices {
                lines.push(format!(
                    "{:<28} {:<10} {:<10} {:<10} {:<10} {}",
                    sl.name, sl.active_state, sl.memory_current, sl.memory_high, sl.memory_max, sl.cpu_quota
                ));
            }
            ActionOutcome::ShowText(local_text("Live Slice Resource Telemetry", "systemctl show omarchy*.slice", lines))
        }

        ActionId::CpuGovernorProfile => ActionOutcome::OpenPicker {
            kind: PickerKind::CpuGovernor,
            title: "CPU Frequency Governor / Power Profile".into(),
            help: format!(
                "Current governor: {}. Pick a scaling profile for bare-metal hosts.",
                host.cpu_governor.as_deref().unwrap_or("n/a (VM / virtualized CPU)")
            ),
            options: vec![
                ("inspect".into(), "Inspect available governors & CPU frequencies".into()),
                ("performance".into(), "performance — maximum clock speed (inference / low-latency)".into()),
                ("schedutil".into(), "schedutil — kernel scheduler-driven dynamic scaling (balanced)".into()),
                ("powersave".into(), "powersave — lowest idle power draw (quiet homelab)".into()),
            ],
        },

        ActionId::RebuildDirectUki => {
            let script = s(
                "mkinitcpio -P && \
                 if [ -f /boot/EFI/BOOT/BOOTX64.EFI ]; then \
                   echo; echo '=== Verifying Lockdown Artifacts Inside BOOTX64.EFI ==='; \
                   lsinitcpio -l --cpio /boot/EFI/BOOT/BOOTX64.EFI | grep -E '50-udev-default|90-omarchy-server-devices' || true; \
                 fi",
            );
            ActionOutcome::confirm(
                "Rebuild Direct UKI & Verify Lockdown Hook",
                vec![
                    "Runs `sudo mkinitcpio -P` to rebuild the direct BOOTX64.EFI UKI".into(),
                    "and verifies omarchy-device-lockdown rules are embedded inside the initramfs.".into(),
                ],
                CommandSpec::captured("Rebuild Direct UKI", "bash", vec![s("-c"), script])
                    .with_sudo()
                    .with_mutating(),
            )
        }

        // 7. Security, Lockdown & NBDE
        ActionId::AuditDeviceLockdown => {
            let tool = resolve_tool(
                &["/usr/lib/omarchy/server/sync-device-lockdown"],
                "boot/sync-device-lockdown",
                "sync-device-lockdown",
            );
            ActionOutcome::RunCommand(
                CommandSpec::captured(
                    "Audit Live Device Lockdown",
                    tool,
                    vec![
                        s("--validate-only"),
                        s("--require-tmpfiles"),
                        s("--audit-live-nodes"),
                    ],
                )
                .with_sudo(),
            )
        }

        ActionId::ResyncDeviceLockdown => {
            let tool = resolve_tool(
                &["/usr/lib/omarchy/server/sync-device-lockdown"],
                "boot/sync-device-lockdown",
                "sync-device-lockdown",
            );
            let spec = CommandSpec::captured(
                "Re-sync Device Lockdown Rules",
                tool,
                vec![s("--require-vendor"), s("--apply-live")],
            )
            .with_sudo()
            .with_mutating();
            ActionOutcome::confirm(
                "Re-sync Zero-0666 Device Lockdown",
                vec![
                    "Regenerates shadowed /etc/udev/rules.d/50-udev-default.rules and".into(),
                    "/etc/tmpfiles.d/static-nodes-permissions.conf with 0660 permissions,".into(),
                    "then reloads udev/tmpfiles and audits live /dev/* nodes.".into(),
                ],
                spec,
            )
        }

        ActionId::InspectDeviceNodes => {
            let mut lines = vec![
                "=== Protected Device Nodes (Expected: 0660 root:<group>) ===".into(),
                format!("{:<26} {:<10} {}", "DEVICE", "MODE", "STATUS"),
                "─".repeat(54),
            ];
            for n in &host.lockdown_nodes {
                let status = if !n.exists {
                    "absent (n/a)"
                } else if n.ok {
                    "OK (0660)"
                } else {
                    "WARN (not 0660!)"
                };
                lines.push(format!("{:<26} {:<10} {}", n.path, n.mode_octal, status));
            }
            ActionOutcome::ShowText(local_text("Protected Device Nodes", "stat /dev/{kvm,vhost-*,dri/renderD*,kfd}", lines))
        }

        ActionId::ViewFirewallRules => ActionOutcome::RunCommand(
            CommandSpec::captured(
                "nftables Firewall Ruleset (inet filter)",
                "nft",
                vec![s("list"), s("table"), s("inet"), s("filter")],
            )
            .with_sudo(),
        ),

        ActionId::SshKeysAndHardening => {
            let script = s(
                "echo '=== ~/.ssh/authorized_keys Fingerprints ==='; \
                 if [ -f \"$HOME/.ssh/authorized_keys\" ]; then \
                   ssh-keygen -lf \"$HOME/.ssh/authorized_keys\" 2>&1 || cat \"$HOME/.ssh/authorized_keys\"; \
                 else \
                   echo '(no ~/.ssh/authorized_keys file)'; \
                 fi; \
                 echo; echo '=== sshd_config.d Drop-ins ==='; \
                 ls -la /etc/ssh/sshd_config.d/ 2>&1 || true; \
                 echo; echo '=== Effective SSH Auth Policy ==='; \
                 sshd -T 2>/dev/null | grep -E '^(passwordauthentication|kbdinteractiveauthentication|permitrootlogin|pubkeyauthentication|ciphers) ' || echo '(run with sudo to inspect sshd -T)'",
            );
            ActionOutcome::RunCommand(CommandSpec::captured(
                "SSH Keys & Hardening",
                "bash",
                vec![s("-c"), script],
            ))
        }

        ActionId::ImportGithubSshKeys => ActionOutcome::OpenForm {
            kind: FormKind::ImportGithubKeys,
            title: "Import SSH Public Keys from GitHub".into(),
            help: "Fetches https://github.com/<username>.keys and appends unique keys to ~/.ssh/authorized_keys.".into(),
            fields: vec![FormField::new("GitHub Username", "", "octocat")],
        },

        ActionId::SudoPolicyAndPassword => ActionOutcome::OpenPicker {
            kind: PickerKind::SudoPolicy,
            title: "Sudo Policy & Admin Password".into(),
            help: format!(
                "Current wheel policy: {}",
                match host.sudo_nopasswd {
                    Some(true) => "NOPASSWD enabled",
                    Some(false) => "Password required",
                    None => "Inspect with sudo",
                }
            ),
            options: vec![
                ("inspect".into(), "Inspect /etc/sudoers.d/10-wheel & password status".into()),
                ("require-pw".into(), "Require password for %wheel sudo (hardened)".into()),
                ("nopasswd".into(), "Allow passwordless %wheel sudo (key-only automation)".into()),
                ("passwd".into(), "Change current user's login/sudo password (passwd)".into()),
            ],
        },

        ActionId::NbdeTpmSecureBootStatus => {
            let script = s(
                "echo '=== Secure Boot (sbctl) ==='; \
                 if command -v sbctl >/dev/null 2>&1; then sbctl status 2>&1 || true; else echo 'sbctl not installed'; fi; \
                 echo; echo '=== TPM 2.0 Device ==='; \
                 ls -la /dev/tpm* 2>&1 || echo '(no TPM device present)'; \
                 echo; echo '=== Encrypted / LUKS Block Devices ==='; \
                 lsblk -o NAME,FSTYPE,SIZE,MOUNTPOINT,UUID 2>&1 || true; \
                 echo; echo '=== Clevis NBDE Bindings ==='; \
                 if command -v clevis >/dev/null 2>&1; then \
                   devs=$(lsblk -prno NAME,FSTYPE | awk '$2==\"crypto_LUKS\"{print $1}'); \
                   if [ -n \"$devs\" ]; then for d in $devs; do echo \"[$d]\"; clevis luks list -d \"$d\" 2>&1 || true; done; \
                   else echo '(no crypto_LUKS volumes found)'; fi; \
                 else echo 'clevis not installed (install recovery-nbde role overlay)'; fi",
            );
            ActionOutcome::RunCommand(CommandSpec::captured(
                "Secure Boot, TPM2 & NBDE Status",
                "bash",
                vec![s("-c"), script],
            ))
        }

        // 8. System Setup & Networking
        ActionId::SetupDnsResolver => ActionOutcome::OpenPicker {
            kind: PickerKind::DnsPreset,
            title: "Configure DNS Resolver (omarchy-setup-dns)".into(),
            help: format!("Current DNS: {}. Configures /etc/systemd/resolved.conf.d/20-nomarchy-dns.conf.", host.dns_summary),
            options: vec![
                ("dhcp".into(), "DHCP Default (remove custom DNS override)".into()),
                ("cloudflare".into(), "Cloudflare DNS-over-TLS (1.1.1.1 / 1.0.0.1)".into()),
                ("quad9".into(), "Quad9 DNS-over-TLS (9.9.9.9 / 149.112.112.112)".into()),
                ("custom".into(), "Custom DNS Servers (enter IPs)".into()),
            ],
        },

        ActionId::SelectTimezone => {
            let script = s(
                "if command -v fzf >/dev/null 2>&1; then \
                   tz=$(timedatectl list-timezones | fzf --height=100% --border \
                     --header=\"Current: $(timedatectl show -p Timezone --value 2>/dev/null) · Select Timezone · Esc=cancel\"); \
                   if [ -n \"$tz\" ]; then \
                     sudo timedatectl set-timezone \"$tz\" && timedatectl status; \
                     echo; read -rp 'Press Enter to return to Nomarchy...' _; \
                   fi; \
                 else \
                   timedatectl status; read -rp 'Enter timezone (e.g. America/Chicago, blank to cancel): ' tz; \
                   if [ -n \"$tz\" ]; then sudo timedatectl set-timezone \"$tz\"; fi; \
                 fi",
            );
            ActionOutcome::RunCommand(
                CommandSpec::interactive("Timezone & NTP Clock", "bash", vec![s("-c"), script])
                    .with_mutating(),
            )
        }

        ActionId::SetHostnameAndShell => ActionOutcome::OpenPicker {
            kind: PickerKind::HostnameOrShell,
            title: "Server Identity & Login Shell".into(),
            help: format!("Hostname: {}  |  Shell: {}", host.hostname, host.current_shell),
            options: vec![
                ("hostname".into(), format!("Change Hostname (current: {})", host.hostname)),
                ("shell".into(), format!("Switch Login Shell (current: {})", host.current_shell)),
            ],
        },

        ActionId::ManageCoreService => ActionOutcome::OpenPicker {
            kind: PickerKind::CoreService,
            title: "Select Core Nomarchy Service".into(),
            help: "Choose a systemd unit to inspect, restart, start, stop, or read logs.".into(),
            options: host
                .services
                .iter()
                .map(|svc| {
                    (
                        svc.unit.to_string(),
                        format!("{}  [{} / {}]", svc.label, svc.active, svc.sub),
                    )
                })
                .collect(),
        },

        ActionId::TailscaleStatus => ActionOutcome::RunCommand(CommandSpec::captured(
            "Tailscale Mesh Status",
            "tailscale",
            vec![s("status")],
        )),

        ActionId::TailscaleConnect => {
            let spec = CommandSpec::interactive(
                "Tailscale Connect",
                "bash",
                vec![
                    s("-c"),
                    s("sudo tailscale up; echo; read -rp 'Press Enter to return to Nomarchy...' _"),
                ],
            )
            .with_mutating();
            ActionOutcome::confirm(
                "Run tailscale up",
                vec![
                    "Launches interactive `sudo tailscale up` to authenticate or reconnect this node.".into(),
                ],
                spec,
            )
        }

        ActionId::NetworkOverview => {
            let script = s(
                "echo '=== Interfaces (ip -br addr) ==='; ip -br addr 2>&1 || true; \
                 echo; echo '=== Routing Table ==='; ip route 2>&1 || true; \
                 echo; echo '=== DNS (resolvectl status) ==='; resolvectl status --no-pager 2>&1 | head -n 35 || cat /etc/resolv.conf",
            );
            ActionOutcome::RunCommand(CommandSpec::captured(
                "Network Interfaces, Routes & DNS",
                "bash",
                vec![s("-c"), script],
            ))
        }

        ActionId::LaunchLazydocker => {
            launch_or_offer_install("lazydocker", "lazydocker", "lazydocker Container TUI")
        }

        ActionId::FollowJournal => ActionOutcome::RunCommand(CommandSpec::interactive(
            "Live System Journal (Ctrl+C to return)",
            "journalctl",
            vec![s("-f"), s("-n"), s("80")],
        )),

        ActionId::SwitchTuiTheme => ActionOutcome::OpenPicker {
            kind: PickerKind::TuiTheme,
            title: "Switch Nomarchy TUI Theme".into(),
            help: "Changes the TUI palette immediately & saves to ~/.config/nomarchy/theme (Tip: press 't' anytime to cycle).".into(),
            options: ThemeId::ALL
                .iter()
                .map(|t| (t.slug().to_string(), format!("{} — {}", t.name(), t.description())))
                .collect(),
        },

        // 9. Storage, Snapshots & Backups
        ActionId::DiskAndZramOverview => {
            let script = s(
                "echo '=== Filesystem Usage ==='; df -hT / /data /boot 2>&1 || df -hT; \
                 echo; echo '=== Block Devices ==='; lsblk -o NAME,SIZE,FSTYPE,LABEL,MOUNTPOINT 2>&1 || true; \
                 echo; echo '=== Zram Devices ==='; zramctl 2>&1 || cat /proc/swaps",
            );
            ActionOutcome::RunCommand(CommandSpec::captured(
                "Disks, Mounts & Zram Overview",
                "bash",
                vec![s("-c"), script],
            ))
        }

        ActionId::LaunchNcduData => {
            if which("ncdu").is_some() {
                let target = if std::path::Path::new("/data").is_dir() {
                    "/data"
                } else {
                    "/"
                };
                ActionOutcome::RunCommand(CommandSpec::interactive(
                    format!("ncdu ({})", target),
                    "ncdu",
                    vec![s(target)],
                ))
            } else {
                launch_or_offer_install("ncdu", "ncdu", "ncdu Disk Usage Analyzer")
            }
        }

        ActionId::SnapperList => ActionOutcome::RunCommand(
            CommandSpec::captured("Btrfs Snapshots (snapper)", "snapper", vec![s("list")])
                .with_sudo(),
        ),

        ActionId::SnapperCreate => ActionOutcome::OpenForm {
            kind: FormKind::SnapperCreate,
            title: "Create Btrfs Snapshot (snapper)".into(),
            help: "Creates a labeled single snapshot on the root snapper config.".into(),
            fields: vec![FormField::new("Description", "nomarchy-manual", "pre-upgrade")],
        },

        ActionId::ResticBackups => ActionOutcome::OpenPicker {
            kind: PickerKind::ResticMenu,
            title: "Restic Encrypted Backups (restic + age)".into(),
            help: format!(
                "restic: {} · Uses RESTIC_REPOSITORY env or prompts for repo path.",
                if host.restic_installed { "installed" } else { "not installed" }
            ),
            options: vec![
                ("status".into(), "Check restic / age versions & RESTIC_REPOSITORY env".into()),
                ("snapshots".into(), "List snapshots in a restic repository".into()),
                ("backup".into(), "Run encrypted backup to a restic repository".into()),
            ],
        },

        ActionId::MaintenanceTimers => ActionOutcome::RunCommand(CommandSpec::captured(
            "Storage Maintenance Timers",
            "systemctl",
            vec![
                s("list-timers"),
                s("fstrim.timer"),
                s("btrfs-scrub@-.timer"),
                s("--all"),
                s("--no-pager"),
            ],
        )),

        ActionId::ToggleMaintenanceMode => {
            let next_state = if host.maintenance_state == "maintenance" {
                "normal"
            } else {
                "maintenance"
            };
            let script = format!(
                "mkdir -p /var/lib/omarchy/state/maintenance; \
                 boot_id=$(tr -d '\\n' < /proc/sys/kernel/random/boot_id); \
                 tmp=$(mktemp /var/lib/omarchy/state/maintenance/state.XXXXXX); \
                 printf '{{\"schema\":\"maintenance/1\",\"state\":\"{}\",\"reboot_required\":false,\"reboot_policy\":\"defer\",\"boot_id\":\"%s\"}}\\n' \"$boot_id\" > \"$tmp\"; \
                 chmod 0644 \"$tmp\"; \
                 mv -f \"$tmp\" /var/lib/omarchy/state/maintenance/state.json; \
                 cat /var/lib/omarchy/state/maintenance/state.json",
                next_state
            );
            let spec = CommandSpec::captured(
                format!("Set Maintenance Mode -> {}", next_state),
                "bash",
                vec![s("-c"), script],
            )
            .with_sudo()
            .with_mutating();
            ActionOutcome::confirm(
                format!("Switch Maintenance Mode to '{}'", next_state),
                vec![
                    format!("Current state: {}", host.maintenance_state),
                    format!("New state:     {}", next_state),
                    String::new(),
                    "Updates /var/lib/omarchy/state/maintenance/state.json atomically.".into(),
                ],
                spec,
            )
        }

        ActionId::RebootServer => ActionOutcome::confirm_destructive(
            "Confirm Server Reboot",
            "Confirm & Reboot (y)",
            vec![
                format!("Host: {}", host.hostname),
                String::new(),
                "This will immediately run `sudo systemctl reboot` and drop SSH sessions.".into(),
            ],
            CommandSpec::captured("Reboot Server", "systemctl", vec![s("reboot")])
                .with_sudo()
                .with_mutating(),
        ),

        ActionId::PoweroffServer => ActionOutcome::confirm_destructive(
            "Confirm Server Poweroff",
            "Confirm & Poweroff (y)",
            vec![
                format!("Host: {}", host.hostname),
                String::new(),
                "This will immediately run `sudo systemctl poweroff`.".into(),
            ],
            CommandSpec::captured("Poweroff Server", "systemctl", vec![s("poweroff")])
                .with_sudo()
                .with_mutating(),
        ),
    }
}

fn launch_or_offer_install(bin: &str, pkg: &str, title: &str) -> ActionOutcome {
    if which(bin).is_some() {
        ActionOutcome::RunCommand(CommandSpec::interactive(title, bin, vec![]))
    } else {
        ActionOutcome::OpenPicker {
            kind: PickerKind::MonitorMissing {
                bin: bin.to_string(),
                pkg: pkg.to_string(),
            },
            title: format!("'{}' Is Not Installed", bin),
            help: format!(
                "'{}' was not found on PATH. Would you like to install '{}' now?",
                bin, pkg
            ),
            options: vec![
                ("install".into(), format!("Install '{}' now (pacman/yay)", pkg)),
                ("cancel".into(), "Cancel and return to menu".into()),
            ],
        }
    }
}

pub fn submit_form(kind: &FormKind, fields: &[FormField]) -> Result<ActionOutcome, String> {
    match kind {
        FormKind::InstallPackage => {
            let pkgs: Vec<&str> = fields[0].value.split_whitespace().collect();
            if pkgs.is_empty() {
                return Err("Enter at least one package name.".into());
            }
            let src = fields[1].value.trim();
            let use_yay = src == "yay" && which("yay").is_some();
            let joined = pkgs.iter().map(|p| sh_quote(p)).collect::<Vec<_>>().join(" ");
            let cmd = if use_yay {
                format!(
                    "yay -S --needed {}; echo; read -rp 'Press Enter to return to Nomarchy...' _",
                    joined
                )
            } else {
                format!(
                    "sudo pacman -S --needed {}; echo; read -rp 'Press Enter to return to Nomarchy...' _",
                    joined
                )
            };
            Ok(ActionOutcome::RunCommand(
                CommandSpec::interactive(
                    format!("Install {}", pkgs.join(" ")),
                    "bash",
                    vec![s("-c"), cmd],
                )
                .with_mutating(),
            ))
        }

        FormKind::AlpmPlan => {
            let mode = fields[0].value.trim().to_lowercase();
            let targets_raw = fields[1].value.trim();
            if mode != "sysupgrade" && mode != "sync" {
                return Err("Mode must be 'sysupgrade' or 'sync'.".into());
            }
            let targets: Vec<String> = targets_raw
                .split([',', ' ', '\t'])
                .map(str::trim)
                .filter(|x| !x.is_empty())
                .map(String::from)
                .collect();
            if mode == "sync" && targets.is_empty() {
                return Err("Provide at least one target package for sync mode.".into());
            }
            let planner = resolve_tool(
                &["/usr/share/omarchy/lib/server/alpm-plan"],
                "lib/server/alpm-plan",
                "alpm-plan",
            );
            let mut args = vec![s("--mode"), mode, s("--needed")];
            args.extend(targets);
            Ok(ActionOutcome::RunCommand(CommandSpec::captured(
                "ALPM Transaction Plan",
                planner,
                args,
            )))
        }

        FormKind::ConfigureEgress => {
            let mode = fields[0].value.trim().to_lowercase();
            let url = fields[1].value.trim();
            let allow_http = fields[2].value.trim();
            if mode == "local" {
                let script = s(
                    "rm -f /etc/omarchy-egress/worker.env && \
                     caddy validate --config /etc/omarchy-egress/Caddyfile && \
                     systemctl restart omarchy-egress-caddy.service && \
                     echo 'Switched to local-router mode and restarted omarchy-egress-caddy.'",
                );
                Ok(ActionOutcome::confirm(
                    "Switch Egress to Local Router Mode",
                    vec![
                        "Removes /etc/omarchy-egress/worker.env and restarts omarchy-egress-caddy.".into(),
                    ],
                    CommandSpec::captured("Configure Egress (local)", "bash", vec![s("-c"), script])
                        .with_sudo()
                        .with_mutating(),
                ))
            } else if mode == "worker" {
                if url.is_empty() || (!url.starts_with("http://") && !url.starts_with("https://")) {
                    return Err("Remote AI URL must start with http:// or https://".into());
                }
                if url.chars().any(|c| {
                    c.is_whitespace()
                        || matches!(c, '\'' | '"' | ';' | '&' | '|' | '$' | '`' | '\\' | '\n' | '\r')
                }) {
                    return Err(
                        "Remote AI URL contains invalid whitespace or shell metacharacters.".into(),
                    );
                }
                let insecure = if allow_http == "1" { "1" } else { "0" };
                if insecure != "1" && !url.starts_with("https://") {
                    return Err("HTTPS URL required unless Allow HTTP is set to 1.".into());
                }
                let script = format!(
                    "set -euo pipefail; \
                     mkdir -p /etc/omarchy-egress && \
                     tmp=$(mktemp /etc/omarchy-egress/.worker.env.XXXXXX) && \
                     trap 'rm -f \"$tmp\"' EXIT && \
                     printf 'OMARCHY_EGRESS_ALLOW_INSECURE_HTTP={}\\nOMARCHY_EGRESS_REMOTE_AI_URL=%s\\n' {} > \"$tmp\" && \
                     (set -a; source \"$tmp\"; set +a; \
                      export OMARCHY_EGRESS_REMOTE_WORKER_TOKEN=\"${{OMARCHY_EGRESS_REMOTE_WORKER_TOKEN:-validation-placeholder}}\"; \
                      caddy validate --config /etc/omarchy-egress/Caddyfile.worker) && \
                     chmod 0644 \"$tmp\" && \
                     mv -f \"$tmp\" /etc/omarchy-egress/worker.env && \
                     systemctl restart omarchy-egress-caddy.service && \
                     cat /etc/omarchy-egress/worker.env",
                    insecure,
                    sh_quote(url)
                );
                Ok(ActionOutcome::confirm(
                    "Switch Egress to Remote Worker Mode",
                    vec![
                        format!("Remote AI URL: {}", url),
                        format!("Allow HTTP:    {}", insecure),
                        String::new(),
                        "Validates Caddyfile.worker against staging env first, writes /etc/omarchy-egress/worker.env atomically, and restarts omarchy-egress-caddy.".into(),
                    ],
                    CommandSpec::captured("Configure Egress (worker)", "bash", vec![s("-c"), script])
                        .with_sudo()
                        .with_mutating(),
                ))
            } else {
                Err("Mode must be 'local' or 'worker'.".into())
            }
        }

        FormKind::CreateWorktree => {
            let repo = fields[0].value.trim();
            let name = fields[1].value.trim();
            let git_ref = fields[2].value.trim();
            if repo.is_empty() || name.is_empty() {
                return Err("Source repo path and worktree name are required.".into());
            }
            let wt = resolve_tool(
                &["/usr/share/omarchy/bin/omarchy-worktree", "/usr/bin/omarchy-worktree"],
                "bin/omarchy-worktree",
                "omarchy-worktree",
            );
            let mut args = vec![s("create"), repo.to_string(), name.to_string()];
            if !git_ref.is_empty() {
                args.push(git_ref.to_string());
            }
            Ok(ActionOutcome::RunCommand(
                CommandSpec::captured(format!("Create Worktree '{}'", name), wt, args).with_mutating(),
            ))
        }

        FormKind::RemoveWorktree => {
            let repo = fields[0].value.trim();
            let name = fields[1].value.trim();
            if repo.is_empty() || name.is_empty() {
                return Err("Source repo path and worktree name are required.".into());
            }
            let wt = resolve_tool(
                &["/usr/share/omarchy/bin/omarchy-worktree", "/usr/bin/omarchy-worktree"],
                "bin/omarchy-worktree",
                "omarchy-worktree",
            );
            Ok(ActionOutcome::confirm_destructive(
                format!("Confirm Worktree Removal: {}", name),
                "Confirm & Delete (y)",
                vec![
                    format!("Repo:     {}", repo),
                    format!("Worktree: {}", name),
                    String::new(),
                    "Force-removes the worktree, stops fsmonitor--daemon, and deletes its branch.".into(),
                ],
                CommandSpec::captured(
                    format!("Remove Worktree '{}'", name),
                    wt,
                    vec![s("remove"), repo.to_string(), name.to_string()],
                )
                .with_mutating(),
            ))
        }

        FormKind::LaunchLazygit => {
            let dir = fields[0].value.trim();
            if dir.is_empty() {
                return Err("Repository path is required.".into());
            }
            if which("lazygit").is_none() {
                return Ok(launch_or_offer_install("lazygit", "lazygit", "lazygit"));
            }
            Ok(ActionOutcome::RunCommand(CommandSpec::interactive(
                format!("lazygit ({})", dir),
                "lazygit",
                vec![s("-p"), dir.to_string()],
            )))
        }

        FormKind::ImportGithubKeys => {
            let user = fields[0].value.trim();
            if user.is_empty() || !user.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
                return Err("Enter a valid GitHub username (alphanumeric and hyphens).".into());
            }
            let url = format!("https://github.com/{}.keys", user);
            let script = format!(
                "set -euo pipefail; \
                 mkdir -p \"$HOME/.ssh\" && chmod 0700 \"$HOME/.ssh\"; \
                 tmp=$(mktemp); trap 'rm -f \"$tmp\"' EXIT; \
                 curl -fsSL --max-time 10 {} > \"$tmp\"; \
                 [ -s \"$tmp\" ] || {{ echo 'No public keys found for {}'; exit 1; }}; \
                 touch \"$HOME/.ssh/authorized_keys\"; \
                 cat \"$HOME/.ssh/authorized_keys\" \"$tmp\" | awk 'NF && !seen[$0]++' > \"$HOME/.ssh/authorized_keys.new\"; \
                 mv -f \"$HOME/.ssh/authorized_keys.new\" \"$HOME/.ssh/authorized_keys\"; \
                 chmod 0600 \"$HOME/.ssh/authorized_keys\"; \
                 echo 'Updated ~/.ssh/authorized_keys:'; \
                 ssh-keygen -lf \"$HOME/.ssh/authorized_keys\"",
                sh_quote(&url),
                user
            );
            Ok(ActionOutcome::confirm(
                format!("Import SSH Keys from github.com/{}", user),
                vec![
                    format!("URL: {}", url),
                    "Appends deduplicated public keys into ~/.ssh/authorized_keys (mode 0600).".into(),
                ],
                CommandSpec::captured("Import GitHub SSH Keys", "bash", vec![s("-c"), script])
                    .with_mutating(),
            ))
        }

        FormKind::SnapperCreate => {
            let desc = fields[0].value.trim();
            if desc.is_empty() {
                return Err("Snapshot description cannot be empty.".into());
            }
            Ok(ActionOutcome::RunCommand(
                CommandSpec::captured(
                    format!("Create Snapshot '{}'", desc),
                    "snapper",
                    vec![s("create"), s("--description"), desc.to_string()],
                )
                .with_sudo()
                .with_mutating(),
            ))
        }

        FormKind::CustomDns => {
            let raw = fields[0].value.trim();
            if raw.is_empty() {
                return Err("Enter at least one DNS server IP (space-separated).".into());
            }
            let tokens: Vec<&str> = raw.split_whitespace().collect();
            for tok in &tokens {
                validate_dns_token(tok)?;
            }
            let dns = tokens.join(" ");
            let script = format!(
                "mkdir -p /etc/systemd/resolved.conf.d && \
                 printf '[Resolve]\\nDNS=%s\\nDNSOverTLS=opportunistic\\n' {} > /etc/systemd/resolved.conf.d/20-nomarchy-dns.conf && \
                 systemctl restart systemd-resolved && resolvectl status --no-pager | head -n 20",
                sh_quote(&dns)
            );
            Ok(ActionOutcome::confirm(
                "Apply Custom DNS Resolver",
                vec![
                    format!("DNS={}", dns),
                    "Writes /etc/systemd/resolved.conf.d/20-nomarchy-dns.conf and restarts systemd-resolved.".into(),
                ],
                CommandSpec::captured("Configure Custom DNS", "bash", vec![s("-c"), script])
                    .with_sudo()
                    .with_mutating(),
            ))
        }

        FormKind::SetHostname => {
            let name = fields[0].value.trim();
            if name.is_empty()
                || !name
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.')
            {
                return Err("Hostname must contain only letters, digits, hyphens, or dots.".into());
            }
            Ok(ActionOutcome::confirm(
                format!("Set Hostname -> {}", name),
                vec![format!("Runs `sudo hostnamectl set-hostname {}`.", name)],
                CommandSpec::captured(
                    "Set Hostname",
                    "hostnamectl",
                    vec![s("set-hostname"), name.to_string()],
                )
                .with_sudo()
                .with_mutating(),
            ))
        }

        FormKind::ResticRun => {
            let repo = fields[0].value.trim();
            let target = fields[1].value.trim();
            if repo.is_empty() || target.is_empty() {
                return Err("Repository URI and backup path are required.".into());
            }
            let cmd = format!(
                "RESTIC_REPOSITORY={} restic backup {}; echo; read -rp 'Press Enter to return to Nomarchy...' _",
                sh_quote(repo),
                sh_quote(target)
            );
            Ok(ActionOutcome::RunCommand(
                CommandSpec::interactive("Run Restic Backup", "bash", vec![s("-c"), cmd])
                    .with_mutating(),
            ))
        }
    }
}

pub fn submit_checklist(
    kind: &ChecklistKind,
    options: &[ChecklistOption],
) -> Result<ActionOutcome, String> {
    let selected: Vec<&ChecklistOption> = options.iter().filter(|o| o.checked).collect();
    if selected.is_empty() {
        return Err("Select at least one item.".into());
    }
    match kind {
        ChecklistKind::ServerRoles => {
            let roles_csv = selected
                .iter()
                .map(|o| o.id.as_str())
                .collect::<Vec<_>>()
                .join(",");
            let calc = resolve_tool(
                &["/usr/share/omarchy/lib/server/omarchy-server-calc-limits"],
                "lib/server/omarchy-server-calc-limits",
                "omarchy-server-calc-limits",
            );
            let script = format!(
                "{calc} --roles {roles} --json >/dev/null && \
                 tmp=$(mktemp /etc/.omarchy-server-roles.XXXXXX) && \
                 trap 'rm -f \"$tmp\"' EXIT && \
                 printf '%s\\n' {roles} > \"$tmp\" && \
                 chmod 0644 \"$tmp\" && \
                 mv -f \"$tmp\" /etc/omarchy-server-roles && \
                 {calc} --roles {roles} --apply --json && \
                 systemctl daemon-reload && \
                 (udevadm control --reload 2>/dev/null || true)",
                calc = sh_quote(&calc),
                roles = sh_quote(&roles_csv)
            );
            Ok(ActionOutcome::confirm(
                "Apply Server Roles & Recalculate Slices",
                vec![
                    format!("New /etc/omarchy-server-roles: {}", roles_csv),
                    String::new(),
                    "Validates limits first, writes /etc/omarchy-server-roles atomically, applies slice drop-ins, and reloads systemd.".into(),
                ],
                CommandSpec::captured("Update Server Roles", "bash", vec![s("-c"), script])
                    .with_sudo()
                    .with_mutating(),
            ))
        }

        ChecklistKind::RolePackages => {
            let mut pkgs = Vec::new();
            for opt in &selected {
                pkgs.extend(read_role_packages(&opt.id));
            }
            pkgs.sort();
            pkgs.dedup();
            if pkgs.is_empty() {
                return Err("Could not read package manifests for selected role(s).".into());
            }
            let joined = pkgs.iter().map(|p| sh_quote(p)).collect::<Vec<_>>().join(" ");
            let installer = if which("yay").is_some() { "yay" } else { "sudo pacman" };
            let cmd = format!(
                "{} -S --needed {}; echo; read -rp 'Press Enter to return to Nomarchy...' _",
                installer, joined
            );
            Ok(ActionOutcome::confirm(
                format!("Install {} Role Package(s)", pkgs.len()),
                vec![
                    format!(
                        "Roles: {}",
                        selected.iter().map(|o| o.id.as_str()).collect::<Vec<_>>().join(", ")
                    ),
                    format!("Packages: {}", pkgs.join(" ")),
                ],
                CommandSpec::interactive("Install Role Packages", "bash", vec![s("-c"), cmd])
                    .with_mutating(),
            ))
        }

        ChecklistKind::InstallAgentCli => {
            let choice = selected[0].id.as_str();
            let (title, cmd) = match choice {
                "claude" => (
                    "Install Claude Code CLI",
                    "npm install -g @anthropic-ai/claude-code; echo; read -rp 'Press Enter to return...' _",
                ),
                "codex" => (
                    "Install OpenAI Codex CLI",
                    "npm install -g @openai/codex; echo; read -rp 'Press Enter to return...' _",
                ),
                "opencode" => (
                    "Install OpenCode CLI",
                    "if command -v yay >/dev/null 2>&1; then yay -S --needed opencode; else \
                     echo 'yay not found. Fallback downloads https://opencode.ai/install.'; \
                     read -rp 'Download and preview fallback script before executing? [y/N] ' ok; \
                     if [[ $ok =~ ^[Yy]$ ]]; then \
                       tmp=$(mktemp /tmp/opencode-install.XXXXXX.sh); \
                       trap 'rm -f \"$tmp\"' EXIT; \
                       curl -fsSL https://opencode.ai/install -o \"$tmp\"; \
                       echo \"--- Script preview ($tmp, first 20 lines) ---\"; \
                       head -n 20 \"$tmp\"; \
                       read -rp 'Execute this downloaded script now? [y/N] ' run_ok; \
                       if [[ $run_ok =~ ^[Yy]$ ]]; then bash \"$tmp\"; fi; \
                     fi; fi; echo; read -rp 'Press Enter to return...' _",
                ),
                "herdr-core" => (
                    "Install herdr-core",
                    "if command -v yay >/dev/null 2>&1; then yay -S --needed herdr-core; else sudo pacman -S --needed herdr-core; fi; echo; read -rp 'Press Enter to return...' _",
                ),
                "pi" => (
                    "Install Pi Coding Agent",
                    "npm install -g @mariozechner/pi-coding-agent; echo; read -rp 'Press Enter to return...' _",
                ),
                _ => return Err("Unknown agent CLI option.".into()),
            };
            Ok(ActionOutcome::confirm(
                title,
                vec![
                    format!("Selected harness: {}", selected[0].label),
                    format!("Installer: {}", selected[0].detail),
                ],
                CommandSpec::interactive(title, "bash", vec![s("-c"), s(cmd)]).with_mutating(),
            ))
        }

        ChecklistKind::InstallDevRuntimes => {
            let mut specs = Vec::new();
            for opt in &selected {
                match opt.id.as_str() {
                    "node" => specs.push("node@lts"),
                    "bun" => specs.push("bun@latest"),
                    "deno" => specs.push("deno@latest"),
                    "python" => {
                        specs.push("python@latest");
                        specs.push("uv@latest");
                    }
                    "go" => specs.push("go@latest"),
                    "rust" => specs.push("rust@latest"),
                    "ruby" => specs.push("ruby@latest"),
                    "zig" => specs.push("zig@latest"),
                    "elixir" => {
                        specs.push("erlang@latest");
                        specs.push("elixir@latest");
                    }
                    "java" => specs.push("java@temurin-21"),
                    _ => {}
                }
            }
            let joined = specs.join(" ");
            let cmd = format!(
                "mise use --global {} && mise ls; echo; read -rp 'Press Enter to return to Nomarchy...' _",
                joined
            );
            Ok(ActionOutcome::confirm(
                format!("Install {} Language Runtime(s) via mise", specs.len()),
                vec![
                    format!("Command: mise use --global {}", joined),
                    "Installs and activates global runtimes for the current user.".into(),
                ],
                CommandSpec::interactive("Install mise Runtimes", "bash", vec![s("-c"), cmd])
                    .with_mutating(),
            ))
        }

        ChecklistKind::InstallDevCliTools => {
            let pkgs: Vec<&str> = selected.iter().map(|o| o.id.as_str()).collect();
            let joined = pkgs.iter().map(|p| sh_quote(p)).collect::<Vec<_>>().join(" ");
            let installer = if which("yay").is_some() { "yay" } else { "sudo pacman" };
            let cmd = format!(
                "{} -S --needed {}; echo; read -rp 'Press Enter to return to Nomarchy...' _",
                installer, joined
            );
            Ok(ActionOutcome::confirm(
                format!("Install {} Dev CLI Tool(s)", pkgs.len()),
                vec![format!("Packages: {}", pkgs.join(" "))],
                CommandSpec::interactive("Install Dev CLI Tools", "bash", vec![s("-c"), cmd])
                    .with_mutating(),
            ))
        }
    }
}

pub fn submit_picker(kind: &PickerKind, selected_id: &str) -> Option<ActionOutcome> {
    match kind {
        PickerKind::CoreService => Some(ActionOutcome::OpenPicker {
            kind: PickerKind::ServiceAction(selected_id.to_string()),
            title: format!("Service Actions: {}", selected_id),
            help: "Choose an operation for this systemd unit.".into(),
            options: vec![
                ("status".into(), "Inspect status (systemctl status)".into()),
                ("logs".into(), "View recent logs (journalctl -n 80)".into()),
                ("restart".into(), "Restart service [sudo]".into()),
                ("start".into(), "Start service [sudo]".into()),
                ("stop".into(), "Stop service [sudo]".into()),
            ],
        }),

        PickerKind::ServiceAction(unit) => match selected_id {
            "status" => Some(ActionOutcome::RunCommand(CommandSpec::captured(
                format!("Status: {}", unit),
                "systemctl",
                vec![s("status"), unit.clone(), s("--no-pager")],
            ))),
            "logs" => Some(ActionOutcome::RunCommand(CommandSpec::captured(
                format!("Logs: {}", unit),
                "journalctl",
                vec![s("-u"), unit.clone(), s("-n"), s("80"), s("--no-pager")],
            ))),
            "restart" | "start" | "stop" => {
                let verb = selected_id.to_string();
                let title = format!("Confirm systemctl {} {}", verb, unit);
                let body = vec![format!("Runs: sudo systemctl {} {}", verb, unit)];
                let spec = CommandSpec::captured(
                    format!("{} {}", verb, unit),
                    "systemctl",
                    vec![verb.clone(), unit.clone()],
                )
                .with_sudo()
                .with_mutating();
                if verb == "stop" || (verb == "restart" && unit == "sshd") {
                    Some(ActionOutcome::confirm_destructive(
                        title,
                        format!("Confirm & {} (y)", verb),
                        body,
                        spec,
                    ))
                } else {
                    Some(ActionOutcome::confirm(title, body, spec))
                }
            }
            _ => None,
        },

        PickerKind::MonitorMissing { bin, pkg } => {
            if selected_id == "install" {
                let installer = if which("yay").is_some() { "yay" } else { "sudo pacman" };
                let cmd = format!(
                    "{} -S --needed {} && {}; echo; read -rp 'Press Enter to return to Nomarchy...' _",
                    installer,
                    sh_quote(pkg),
                    sh_quote(bin)
                );
                Some(ActionOutcome::RunCommand(
                    CommandSpec::interactive(format!("Install & Launch {}", bin), "bash", vec![s("-c"), cmd])
                        .with_mutating(),
                ))
            } else {
                None
            }
        }

        PickerKind::ContainerDb => {
            let rt = if which("docker").is_some() {
                "docker"
            } else if which("podman").is_some() {
                "podman"
            } else {
                return Some(ActionOutcome::ShowText(local_text(
                    "No Container Runtime Found",
                    "check docker / podman",
                    vec![
                        "Neither `docker` nor `podman` is installed on this host.".into(),
                        "Install a role overlay under [2] Packages -> Install Role Package Overlay first.".into(),
                    ],
                )));
            };
            if selected_id == "status" {
                return Some(ActionOutcome::RunCommand(CommandSpec::captured(
                    format!("Database Containers ({})", rt),
                    rt,
                    vec![
                        s("ps"),
                        s("-a"),
                        s("--filter"),
                        s("name=nomarchy-db-"),
                        s("--format"),
                        s("table {{.Names}}\t{{.Image}}\t{{.Status}}\t{{.Ports}}"),
                    ],
                )));
            }
            let (cname, secret_env, run_args) = match selected_id {
                "postgres" => (
                    "nomarchy-db-postgres",
                    Some(("POSTGRES_PASSWORD", "$DB_ROOT/.postgres.env")),
                    "run -d --name nomarchy-db-postgres --restart unless-stopped -p 127.0.0.1:5432:5432 --env-file \"$DB_ROOT/.postgres.env\" -v \"$DB_ROOT/postgres:/var/lib/postgresql/data\" postgres:17-alpine",
                ),
                "redis" => (
                    "nomarchy-db-valkey",
                    None,
                    "run -d --name nomarchy-db-valkey --restart unless-stopped -p 127.0.0.1:6379:6379 -v \"$DB_ROOT/valkey:/data\" valkey/valkey:8-alpine",
                ),
                "mariadb" => (
                    "nomarchy-db-mariadb",
                    Some(("MARIADB_ROOT_PASSWORD", "$DB_ROOT/.mariadb.env")),
                    "run -d --name nomarchy-db-mariadb --restart unless-stopped -p 127.0.0.1:3306:3306 --env-file \"$DB_ROOT/.mariadb.env\" -v \"$DB_ROOT/mariadb:/var/lib/mysql\" mariadb:11",
                ),
                "qdrant" => (
                    "nomarchy-db-qdrant",
                    None,
                    "run -d --name nomarchy-db-qdrant --restart unless-stopped -p 127.0.0.1:6333:6333 -v \"$DB_ROOT/qdrant:/qdrant/storage\" qdrant/qdrant:v1.13.4",
                ),
                _ => return None,
            };
            let env_setup = match secret_env {
                Some((var, env_path)) => format!(
                    "if [ ! -f \"{env_path}\" ]; then \
                       umask 077 && pw=$(head -c 24 /dev/urandom | od -An -tx1 | tr -d ' \\n') && \
                       printf '%s=%s\\n' '{var}' \"$pw\" > \"{env_path}\"; \
                       echo \"Generated 0600 secret env in {env_path}\"; \
                     fi; ",
                    var = var,
                    env_path = env_path
                ),
                None => String::new(),
            };
            let cmd = format!(
                "if {{ [ -d /data/databases ] && [ -w /data/databases ]; }} || {{ [ ! -e /data/databases ] && [ -d /data ] && [ -w /data ]; }}; then \
                   DB_ROOT=/data/databases; \
                 else \
                   DB_ROOT=\"$HOME/.local/share/nomarchy/databases\"; \
                 fi; \
                 mkdir -p \"$DB_ROOT/{sub}\"; \
                 {env_setup}\
                 if {rt} ps -a --format '{{{{.Names}}}}' | grep -qx {cname}; then \
                   {rt} start {cname}; \
                 else \
                   {rt} {args}; \
                 fi; \
                 {rt} ps --filter name={cname}; \
                 echo; read -rp 'Press Enter to return to Nomarchy...' _",
                sub = selected_id,
                env_setup = env_setup,
                rt = rt,
                cname = cname,
                args = run_args
            );
            let mut body = vec![
                format!("Container: {} (bound to 127.0.0.1 only)", cname),
                format!("Runtime:   {}", rt),
            ];
            if let Some((_, env_path)) = secret_env {
                body.push(format!("Secret env: {} (mode 0600, auto-generated)", env_path));
            }
            Some(ActionOutcome::confirm(
                format!("Start {} Container ({})", selected_id, rt),
                body,
                CommandSpec::interactive(format!("Start {}", cname), "bash", vec![s("-c"), cmd])
                    .with_mutating(),
            ))
        }

        PickerKind::DefaultAgent => {
            let script = format!(
                "mkdir -p \"$HOME/.config/omarchy\" && printf '%s\\n' {} > \"$HOME/.config/omarchy/default-agent\" && \
                 echo \"Default AI agent set to: $(cat \"$HOME/.config/omarchy/default-agent\")\"",
                sh_quote(selected_id)
            );
            Some(ActionOutcome::RunCommand(
                CommandSpec::captured("Set Default AI Agent", "bash", vec![s("-c"), script])
                    .with_mutating(),
            ))
        }

        PickerKind::TmuxSession => {
            if let Some(sess) = selected_id.strip_prefix("attach:") {
                Some(ActionOutcome::RunCommand(CommandSpec::interactive(
                    format!("tmux attach {}", sess),
                    "tmux",
                    vec![s("attach-session"), s("-t"), sess.to_string()],
                )))
            } else if selected_id == "new-tmux" {
                Some(ActionOutcome::RunCommand(CommandSpec::interactive(
                    "New tmux Agent Session",
                    "tmux",
                    vec![s("new-session"), s("-A"), s("-s"), s("nomarchy-agents")],
                )))
            } else if selected_id == "cgls" {
                Some(ActionOutcome::RunCommand(CommandSpec::captured(
                    "Agent Cgroup Tree",
                    "systemd-cgls",
                    vec![s("/omarchy.slice/omarchy-agents.slice"), s("--no-pager")],
                )))
            } else {
                None
            }
        }

        PickerKind::CpuGovernor => {
            if selected_id == "inspect" {
                let script = s(
                    "if [ -d /sys/devices/system/cpu/cpu0/cpufreq ]; then \
                       echo \"Current governor:   $(cat /sys/devices/system/cpu/cpu0/cpufreq/scaling_governor 2>/dev/null)\"; \
                       echo \"Available:          $(cat /sys/devices/system/cpu/cpu0/cpufreq/scaling_available_governors 2>/dev/null)\"; \
                       echo \"Driver:             $(cat /sys/devices/system/cpu/cpu0/cpufreq/scaling_driver 2>/dev/null)\"; \
                     else \
                       echo 'CPU frequency scaling is not exposed (typical inside KVM/QEMU virtual machines).'; \
                     fi",
                );
                return Some(ActionOutcome::RunCommand(CommandSpec::captured(
                    "CPU Frequency Governor Status",
                    "bash",
                    vec![s("-c"), script],
                )));
            }
            let gov = selected_id.to_string();
            let script = format!(
                "if [ ! -d /sys/devices/system/cpu/cpu0/cpufreq ]; then \
                   echo 'cpufreq not exposed on this host (VM/virtualized CPU).'; exit 1; \
                 fi; \
                 for f in /sys/devices/system/cpu/cpu*/cpufreq/scaling_governor; do echo {} > \"$f\"; done && \
                 echo \"Set all CPUs to governor: $(cat /sys/devices/system/cpu/cpu0/cpufreq/scaling_governor)\"",
                sh_quote(&gov)
            );
            Some(ActionOutcome::confirm(
                format!("Set CPU Governor -> {}", gov),
                vec![format!("Writes '{}' to all cpu*/cpufreq/scaling_governor nodes.", gov)],
                CommandSpec::captured(format!("Set CPU Governor ({})", gov), "bash", vec![s("-c"), script])
                    .with_sudo()
                    .with_mutating(),
            ))
        }

        PickerKind::SudoPolicy => match selected_id {
            "inspect" => Some(ActionOutcome::RunCommand(
                CommandSpec::captured(
                    "Inspect Sudo Policy",
                    "bash",
                    vec![
                        s("-c"),
                        s("echo '=== /etc/sudoers.d/10-wheel ==='; cat /etc/sudoers.d/10-wheel 2>&1 || true; \
                           echo; echo '=== Account Password Status ==='; passwd -S \"${SUDO_USER:-$USER}\" 2>&1 || true"),
                    ],
                )
                .with_sudo(),
            )),
            "require-pw" => Some(ActionOutcome::confirm(
                "Require Password for %wheel Sudo",
                vec![
                    "Writes `%wheel ALL=(ALL:ALL) ALL` atomically after `visudo -cf`.".into(),
                    "Refuses if the current user's login password is locked (L/NP).".into(),
                ],
                CommandSpec::captured(
                    "Require Sudo Password",
                    "bash",
                    vec![
                        s("-c"),
                        s("set -euo pipefail; \
                           pw_stat=$(passwd -S \"${SUDO_USER:-$USER}\" 2>/dev/null | awk '{print $2}'); \
                           if [[ $pw_stat == \"L\" || $pw_stat == \"NP\" || -z $pw_stat ]]; then \
                             echo \"E_SUDO_LOCKED_PW: Refusing to disable NOPASSWD while user password is locked (${pw_stat:-unknown}). Set a password first via 'Change current user's login/sudo password'.\" >&2; \
                             exit 1; \
                           fi; \
                           tmp=$(mktemp /etc/sudoers.d/.10-wheel.XXXXXX); \
                           trap 'rm -f \"$tmp\"' EXIT; \
                           printf '%%wheel ALL=(ALL:ALL) ALL\\n' > \"$tmp\"; \
                           chmod 0440 \"$tmp\"; \
                           visudo -cf \"$tmp\" && mv -f \"$tmp\" /etc/sudoers.d/10-wheel"),
                    ],
                )
                .with_sudo()
                .with_mutating(),
            )),
            "nopasswd" => Some(ActionOutcome::confirm_destructive(
                "Enable Passwordless %wheel Sudo",
                "Confirm & Enable NOPASSWD (y)",
                vec![
                    "Writes `%wheel ALL=(ALL:ALL) NOPASSWD: ALL` atomically after `visudo -cf`.".into(),
                ],
                CommandSpec::captured(
                    "Enable NOPASSWD Sudo",
                    "bash",
                    vec![
                        s("-c"),
                        s("set -euo pipefail; \
                           tmp=$(mktemp /etc/sudoers.d/.10-wheel.XXXXXX); \
                           trap 'rm -f \"$tmp\"' EXIT; \
                           printf '%%wheel ALL=(ALL:ALL) NOPASSWD: ALL\\n' > \"$tmp\"; \
                           chmod 0440 \"$tmp\"; \
                           visudo -cf \"$tmp\" && mv -f \"$tmp\" /etc/sudoers.d/10-wheel"),
                    ],
                )
                .with_sudo()
                .with_mutating(),
            )),
            "passwd" => Some(ActionOutcome::RunCommand(
                CommandSpec::interactive("Change User Password", "passwd", vec![]).with_mutating(),
            )),
            _ => None,
        },

        PickerKind::DnsPreset => match selected_id {
            "dhcp" => Some(ActionOutcome::confirm(
                "Reset DNS to DHCP Default",
                vec![
                    "Removes /etc/systemd/resolved.conf.d/20-nomarchy-dns.conf and restarts systemd-resolved.".into(),
                ],
                CommandSpec::captured(
                    "Reset DNS to DHCP",
                    "bash",
                    vec![
                        s("-c"),
                        s("rm -f /etc/systemd/resolved.conf.d/20-nomarchy-dns.conf && systemctl restart systemd-resolved && resolvectl status --no-pager | head -n 20"),
                    ],
                )
                .with_sudo()
                .with_mutating(),
            )),
            "cloudflare" => Some(ActionOutcome::confirm(
                "Set DNS -> Cloudflare DoT (1.1.1.1)",
                vec![
                    "Configures Cloudflare 1.1.1.1 / 1.0.0.1 with DNSOverTLS=opportunistic.".into(),
                ],
                CommandSpec::captured(
                    "Set Cloudflare DNS",
                    "bash",
                    vec![
                        s("-c"),
                        s("mkdir -p /etc/systemd/resolved.conf.d && printf '[Resolve]\\nDNS=1.1.1.1#cloudflare-dns.com 1.0.0.1#cloudflare-dns.com\\nDNSOverTLS=opportunistic\\n' > /etc/systemd/resolved.conf.d/20-nomarchy-dns.conf && systemctl restart systemd-resolved && resolvectl status --no-pager | head -n 20"),
                    ],
                )
                .with_sudo()
                .with_mutating(),
            )),
            "quad9" => Some(ActionOutcome::confirm(
                "Set DNS -> Quad9 DoT (9.9.9.9)",
                vec![
                    "Configures Quad9 9.9.9.9 / 149.112.112.112 with DNSOverTLS=opportunistic.".into(),
                ],
                CommandSpec::captured(
                    "Set Quad9 DNS",
                    "bash",
                    vec![
                        s("-c"),
                        s("mkdir -p /etc/systemd/resolved.conf.d && printf '[Resolve]\\nDNS=9.9.9.9#dns.quad9.net 149.112.112.112#dns.quad9.net\\nDNSOverTLS=opportunistic\\n' > /etc/systemd/resolved.conf.d/20-nomarchy-dns.conf && systemctl restart systemd-resolved && resolvectl status --no-pager | head -n 20"),
                    ],
                )
                .with_sudo()
                .with_mutating(),
            )),
            "custom" => Some(ActionOutcome::OpenForm {
                kind: FormKind::CustomDns,
                title: "Custom DNS Servers".into(),
                help: "Enter space-separated DNS IPs (e.g. 1.1.1.1#cloudflare-dns.com 9.9.9.9).".into(),
                fields: vec![FormField::new("DNS IPs", "", "1.1.1.1 9.9.9.9")],
            }),
            _ => None,
        },

        PickerKind::HostnameOrShell => match selected_id {
            "hostname" => Some(ActionOutcome::OpenForm {
                kind: FormKind::SetHostname,
                title: "Set Server Hostname".into(),
                help: "Updates the static hostname via hostnamectl.".into(),
                fields: vec![FormField::new("New Hostname", "", "nomarchy-node01")],
            }),
            "shell" => Some(ActionOutcome::OpenPicker {
                kind: PickerKind::SwitchShell,
                title: "Switch Default Login Shell".into(),
                help: "Choose your preferred interactive shell (installs zsh/fish if needed).".into(),
                options: vec![
                    ("/bin/bash".into(), "Bash — default Nomarchy shell".into()),
                    ("/bin/zsh".into(), "Zsh — extensible shell".into()),
                    ("/bin/fish".into(), "Fish — friendly interactive shell".into()),
                ],
            }),
            _ => None,
        },

        PickerKind::SwitchShell => {
            let pkg = match selected_id {
                "/bin/zsh" => Some("zsh"),
                "/bin/fish" => Some("fish"),
                _ => None,
            };
            let script = if let Some(p) = pkg {
                format!(
                    "if [ ! -x {sh} ]; then sudo pacman -S --needed {p}; fi && chsh -s {sh} && echo 'Login shell updated (re-login to apply).'; echo; read -rp 'Press Enter...' _",
                    sh = sh_quote(selected_id),
                    p = p
                )
            } else {
                format!(
                    "chsh -s {} && echo 'Login shell updated.'; echo; read -rp 'Press Enter...' _",
                    sh_quote(selected_id)
                )
            };
            Some(ActionOutcome::confirm(
                format!("Switch Login Shell -> {}", selected_id),
                vec![format!("Runs chsh -s {} (installing package first if missing).", selected_id)],
                CommandSpec::interactive("Switch Login Shell", "bash", vec![s("-c"), script])
                    .with_mutating(),
            ))
        }

        PickerKind::TuiTheme => {
            let theme = ThemeId::from_slug(selected_id)?;
            Some(ActionOutcome::SetTheme(theme))
        }

        PickerKind::ResticMenu => match selected_id {
            "status" => Some(ActionOutcome::RunCommand(CommandSpec::captured(
                "Restic & Age Backup Status",
                "bash",
                vec![
                    s("-c"),
                    s("echo '=== Tooling ==='; \
                       (command -v restic >/dev/null && restic version || echo 'restic: not installed'); \
                       (command -v age >/dev/null && age --version || echo 'age: not installed'); \
                       echo; echo '=== Environment ==='; \
                       echo \"RESTIC_REPOSITORY=${RESTIC_REPOSITORY:-(not set)}\"; \
                       echo \"RESTIC_PASSWORD_FILE=${RESTIC_PASSWORD_FILE:-(not set)}\""),
                ],
            ))),
            "snapshots" => {
                let script = s(
                    "REPO=\"${RESTIC_REPOSITORY:-}\"; \
                     if [ -z \"$REPO\" ]; then read -rp 'Restic repository URI/path: ' REPO; fi; \
                     if [ -n \"$REPO\" ]; then RESTIC_REPOSITORY=\"$REPO\" restic snapshots; fi; \
                     echo; read -rp 'Press Enter to return to Nomarchy...' _",
                );
                Some(ActionOutcome::RunCommand(CommandSpec::interactive(
                    "Restic Snapshots",
                    "bash",
                    vec![s("-c"), script],
                )))
            }
            "backup" => Some(ActionOutcome::OpenForm {
                kind: FormKind::ResticRun,
                title: "Run Encrypted Restic Backup".into(),
                help: "Runs `restic backup` interactively (prompts for repo password if needed).".into(),
                fields: vec![
                    FormField::new(
                        "Repository",
                        std::env::var("RESTIC_REPOSITORY").unwrap_or_default(),
                        "sftp:backup@nas:/srv/restic-nomarchy",
                    ),
                    FormField::new(
                        "Path to Back Up",
                        "/data/workspaces",
                        "/data/workspaces",
                    ),
                ],
            }),
            _ => None,
        },
    }
}
