#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuId {
    Root,
    StatusPerf,
    Packages,
    DevEnv,
    LocalAi,
    AgentsWorkspaces,
    RolesHardware,
    SecurityNbde,
    SetupServices,
    StorageBackups,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActionId {
    // 1. Status, Performance & Diagnostics
    OpenPerfGraphs,
    StatusSummary,
    DiagnosticsBundle,
    LaunchBtop,
    LaunchNvtop,
    LaunchAmdgpuTop,
    LaunchNetMonitor,
    NetworkSpeedtest,
    FailedUnitsAndBootCheck,

    // 2. Packages & Safe Upgrades
    SafeSnapshotUpgrade,
    CheckUpdates,
    FzfInstallOfficial,
    FzfInstallAur,
    FzfRemovePackage,
    InstallPackageForm,
    RolePackageOverlays,
    AlpmPlanPreview,
    VerifyPackageManifest,
    CheckUpstreamDrift,
    RefreshKeyrings,
    CleanCacheAndOrphans,

    // 3. Dev Environments & Databases
    DevRuntimesOverview,
    InstallDevRuntimes,
    UpgradeMiseRuntimes,
    ContainerDatabases,
    InstallDevCliTools,

    // 4. Local AI & GPU Inference
    LocalAiStatus,
    InstallLocalAi,
    LocalAiRecipes,
    InstallHarnessBridge,
    GpuRuntimeDetect,
    InstallInferenceStack,
    EgressStatus,
    ConfigureEgressMode,
    ValidateAndRestartEgress,
    TailEgressLogs,

    // 5. AI Agents & Workspaces
    AgentInventory,
    SetDefaultAgent,
    InstallAgentCli,
    ActiveAgentSessions,
    AgentAccountsStatus,
    ListWorkspaces,
    CreateWorktree,
    RemoveWorktree,
    SandboxSmokeTest,
    LaunchLazygit,

    // 6. Roles, Slices & Hardware
    ConfigureServerRoles,
    PreviewCgroupLimits,
    ApplyCgroupLimits,
    LiveSliceTelemetry,
    CpuGovernorProfile,
    RebuildDirectUki,

    // 7. Security, Lockdown & NBDE
    AuditDeviceLockdown,
    ResyncDeviceLockdown,
    InspectDeviceNodes,
    ViewFirewallRules,
    SshKeysAndHardening,
    ImportGithubSshKeys,
    SudoPolicyAndPassword,
    NbdeTpmSecureBootStatus,

    // 8. System Setup & Networking
    SetupDnsResolver,
    SelectTimezone,
    SetHostnameAndShell,
    ManageCoreService,
    TailscaleStatus,
    TailscaleConnect,
    NetworkOverview,
    LaunchLazydocker,
    FollowJournal,
    SwitchTuiTheme,

    // 9. Storage, Snapshots & Backups
    DiskAndZramOverview,
    LaunchNcduData,
    SnapperList,
    SnapperCreate,
    ResticBackups,
    MaintenanceTimers,
    ToggleMaintenanceMode,
    RebootServer,
    PoweroffServer,
}

impl ActionId {
    /// Stable kebab-case identifier string for JSON catalogs and automation.
    pub fn id_slug(self) -> String {
        let raw = format!("{:?}", self);
        let mut out = String::with_capacity(raw.len() + 6);
        for (idx, ch) in raw.chars().enumerate() {
            if ch.is_uppercase() && idx > 0 {
                out.push('-');
            }
            out.extend(ch.to_lowercase());
        }
        out
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItemBadge {
    Submenu,
    Live,
    Tty,
    Sudo,
    SudoTty,
    Write,
    ReadOnly,
}

impl ItemBadge {
    pub fn label(self) -> &'static str {
        match self {
            Self::Submenu => "menu",
            Self::Live => "live",
            Self::Tty => "TTY",
            Self::Sudo => "sudo",
            Self::SudoTty => "sudo·TTY",
            Self::Write => "write",
            Self::ReadOnly => "view",
        }
    }

    pub fn requires_sudo(self) -> bool {
        matches!(self, Self::Sudo | Self::SudoTty)
    }

    pub fn interactive_tty(self) -> bool {
        matches!(self, Self::Tty | Self::SudoTty)
    }

    pub fn read_only_safe(self) -> bool {
        matches!(self, Self::ReadOnly | Self::Live)
    }
}

#[derive(Debug, Clone, Copy)]
pub enum MenuTarget {
    Submenu(MenuId),
    Action(ActionId),
}

#[derive(Debug, Clone, Copy)]
pub struct MenuItem {
    pub title: &'static str,
    pub subtitle: &'static str,
    pub badge: ItemBadge,
    pub target: MenuTarget,
}

#[derive(Debug, Clone, Copy)]
pub struct FlattenedAction {
    pub section: &'static str,
    pub title: &'static str,
    pub subtitle: &'static str,
    pub badge: ItemBadge,
    pub action: ActionId,
}

pub fn menu_title(id: MenuId) -> &'static str {
    match id {
        MenuId::Root => "Main Menu",
        MenuId::StatusPerf => "Status, Perf & Diagnostics",
        MenuId::Packages => "Packages & Safe Upgrades",
        MenuId::DevEnv => "Dev Environments & Databases",
        MenuId::LocalAi => "Local AI & GPU Inference",
        MenuId::AgentsWorkspaces => "AI Agents & Workspaces",
        MenuId::RolesHardware => "Roles, Slices & Hardware",
        MenuId::SecurityNbde => "Security, Lockdown & NBDE",
        MenuId::SetupServices => "System Setup & Networking",
        MenuId::StorageBackups => "Storage, Snapshots & Backups",
    }
}

pub fn menu_items(id: MenuId) -> &'static [MenuItem] {
    match id {
        MenuId::Root => ROOT_ITEMS,
        MenuId::StatusPerf => STATUS_PERF_ITEMS,
        MenuId::Packages => PACKAGES_ITEMS,
        MenuId::DevEnv => DEV_ENV_ITEMS,
        MenuId::LocalAi => LOCAL_AI_ITEMS,
        MenuId::AgentsWorkspaces => AGENTS_WORKSPACES_ITEMS,
        MenuId::RolesHardware => ROLES_HARDWARE_ITEMS,
        MenuId::SecurityNbde => SECURITY_NBDE_ITEMS,
        MenuId::SetupServices => SETUP_SERVICES_ITEMS,
        MenuId::StorageBackups => STORAGE_BACKUPS_ITEMS,
    }
}

pub fn all_actions() -> Vec<FlattenedAction> {
    let sections = [
        MenuId::StatusPerf,
        MenuId::Packages,
        MenuId::DevEnv,
        MenuId::LocalAi,
        MenuId::AgentsWorkspaces,
        MenuId::RolesHardware,
        MenuId::SecurityNbde,
        MenuId::SetupServices,
        MenuId::StorageBackups,
    ];
    let mut out = Vec::new();
    for sec in sections {
        let sec_title = menu_title(sec);
        for item in menu_items(sec) {
            if let MenuTarget::Action(action) = item.target {
                out.push(FlattenedAction {
                    section: sec_title,
                    title: item.title,
                    subtitle: item.subtitle,
                    badge: item.badge,
                    action,
                });
            }
        }
    }
    out
}

const ROOT_ITEMS: &[MenuItem] = &[
    MenuItem {
        title: "Status, Perf & Diagnostics",
        subtitle: "Live sparklines, btop, nvtop, amdgpu_top, omarchy-debug, speedtest",
        badge: ItemBadge::Submenu,
        target: MenuTarget::Submenu(MenuId::StatusPerf),
    },
    MenuItem {
        title: "Packages & Safe Upgrades",
        subtitle: "Snapshot-backed upgrade, fzf Arch/AUR browser, keyrings, role overlays",
        badge: ItemBadge::Submenu,
        target: MenuTarget::Submenu(MenuId::Packages),
    },
    MenuItem {
        title: "Dev Environments & Databases",
        subtitle: "mise language runtimes (Node/Bun/Python/Go/Rust/Ruby) & container DBs",
        badge: ItemBadge::Submenu,
        target: MenuTarget::Submenu(MenuId::DevEnv),
    },
    MenuItem {
        title: "Local AI & GPU Inference",
        subtitle: "0xSero omarchy-local-ai, harness-bridge, ROCm/CUDA/TTM, egress broker",
        badge: ItemBadge::Submenu,
        target: MenuTarget::Submenu(MenuId::LocalAi),
    },
    MenuItem {
        title: "AI Agents & Workspaces",
        subtitle: "Default agent, CLI harnesses, tmux sessions, worktrees & bwrap sandbox",
        badge: ItemBadge::Submenu,
        target: MenuTarget::Submenu(MenuId::AgentsWorkspaces),
    },
    MenuItem {
        title: "Roles, Slices & Hardware",
        subtitle: "Server roles, cgroup v2 limits, CPU power governor & direct UKI boot",
        badge: ItemBadge::Submenu,
        target: MenuTarget::Submenu(MenuId::RolesHardware),
    },
    MenuItem {
        title: "Security, Lockdown & NBDE",
        subtitle: "0660 device lockdown, nftables, SSH/GitHub keys, sudo policy, TPM2/LUKS",
        badge: ItemBadge::Submenu,
        target: MenuTarget::Submenu(MenuId::SecurityNbde),
    },
    MenuItem {
        title: "System Setup & Networking",
        subtitle: "DNS, timezone, hostname, shell, core services, Tailscale, TUI themes",
        badge: ItemBadge::Submenu,
        target: MenuTarget::Submenu(MenuId::SetupServices),
    },
    MenuItem {
        title: "Storage, Snapshots & Backups",
        subtitle: "/data ext4, zram, snapper Btrfs snapshots, restic backups, power",
        badge: ItemBadge::Submenu,
        target: MenuTarget::Submenu(MenuId::StorageBackups),
    },
];

const STATUS_PERF_ITEMS: &[MenuItem] = &[
    MenuItem {
        title: "Live Performance Graphs",
        subtitle: "Real-time CPU, per-core, RAM/Zram, Disk I/O, Net & GPU sparklines",
        badge: ItemBadge::Live,
        target: MenuTarget::Action(ActionId::OpenPerfGraphs),
    },
    MenuItem {
        title: "Server Health & fastfetch",
        subtitle: "Run omarchy-server-status --json + fastfetch hardware & OS summary",
        badge: ItemBadge::ReadOnly,
        target: MenuTarget::Action(ActionId::StatusSummary),
    },
    MenuItem {
        title: "Diagnostics Bundle (omarchy-debug)",
        subtitle: "Capture full health, slices, lockdown, inxi & error logs to /tmp",
        badge: ItemBadge::ReadOnly,
        target: MenuTarget::Action(ActionId::DiagnosticsBundle),
    },
    MenuItem {
        title: "Launch btop (System Monitor)",
        subtitle: "Full interactive CPU, memory, disk & process monitor",
        badge: ItemBadge::Tty,
        target: MenuTarget::Action(ActionId::LaunchBtop),
    },
    MenuItem {
        title: "Launch nvtop (GPU Monitor)",
        subtitle: "Interactive NVIDIA / AMD / Intel GPU monitor (offers install if missing)",
        badge: ItemBadge::Tty,
        target: MenuTarget::Action(ActionId::LaunchNvtop),
    },
    MenuItem {
        title: "Launch amdgpu_top (AMD GPU)",
        subtitle: "Detailed AMD GPU / APU / Strix Halo telemetry (offers install if missing)",
        badge: ItemBadge::Tty,
        target: MenuTarget::Action(ActionId::LaunchAmdgpuTop),
    },
    MenuItem {
        title: "Network Connections & Bandwidth",
        subtitle: "Launch nethogs / iftop if installed, or inspect active sockets (ss)",
        badge: ItemBadge::Tty,
        target: MenuTarget::Action(ActionId::LaunchNetMonitor),
    },
    MenuItem {
        title: "Network Speedtest",
        subtitle: "Run quick latency & download throughput check (Cloudflare / speedtest)",
        badge: ItemBadge::ReadOnly,
        target: MenuTarget::Action(ActionId::NetworkSpeedtest),
    },
    MenuItem {
        title: "Failed Units & Boot Check",
        subtitle: "Inspect systemctl --failed and omarchy-update-boot-check state",
        badge: ItemBadge::ReadOnly,
        target: MenuTarget::Action(ActionId::FailedUnitsAndBootCheck),
    },
];

const PACKAGES_ITEMS: &[MenuItem] = &[
    MenuItem {
        title: "Safe Snapshot-Backed Upgrade",
        subtitle: "Snapshot-backed upgrade: optional Btrfs snapshot + yay/pacman -Syu",
        badge: ItemBadge::SudoTty,
        target: MenuTarget::Action(ActionId::SafeSnapshotUpgrade),
    },
    MenuItem {
        title: "Check Available Updates",
        subtitle: "List pending Arch, pkgs.omarchy.org & AUR updates safely",
        badge: ItemBadge::ReadOnly,
        target: MenuTarget::Action(ActionId::CheckUpdates),
    },
    MenuItem {
        title: "Browse & Install Official (fzf)",
        subtitle: "Interactive fzf fuzzy browser with live pacman -Sii preview",
        badge: ItemBadge::SudoTty,
        target: MenuTarget::Action(ActionId::FzfInstallOfficial),
    },
    MenuItem {
        title: "Browse & Install AUR (fzf)",
        subtitle: "Fuzzy-browse AUR packages via yay with live metadata preview",
        badge: ItemBadge::SudoTty,
        target: MenuTarget::Action(ActionId::FzfInstallAur),
    },
    MenuItem {
        title: "Browse & Remove Packages (fzf)",
        subtitle: "Fuzzy-select installed packages with pacman -Qi preview -> -Rns",
        badge: ItemBadge::SudoTty,
        target: MenuTarget::Action(ActionId::FzfRemovePackage),
    },
    MenuItem {
        title: "Quick Install by Name",
        subtitle: "Direct form input to install specific pacman or yay package(s)",
        badge: ItemBadge::SudoTty,
        target: MenuTarget::Action(ActionId::InstallPackageForm),
    },
    MenuItem {
        title: "Install Role Package Overlay",
        subtitle: "Apply agent-worker, inference, or recovery-nbde package manifests",
        badge: ItemBadge::SudoTty,
        target: MenuTarget::Action(ActionId::RolePackageOverlays),
    },
    MenuItem {
        title: "Preview ALPM Transaction Plan",
        subtitle: "Dry-run exact libalpm add/remove JSON via alpm-plan",
        badge: ItemBadge::ReadOnly,
        target: MenuTarget::Action(ActionId::AlpmPlanPreview),
    },
    MenuItem {
        title: "Verify Server Package Split",
        subtitle: "Run omarchy-dev-check-server-packages (zero GUI / Docker drift guard)",
        badge: ItemBadge::ReadOnly,
        target: MenuTarget::Action(ActionId::VerifyPackageManifest),
    },
    MenuItem {
        title: "Check Upstream Omarchy Drift",
        subtitle: "Compare local manifests against latest omacom/omarchy@quattro",
        badge: ItemBadge::ReadOnly,
        target: MenuTarget::Action(ActionId::CheckUpstreamDrift),
    },
    MenuItem {
        title: "Refresh Pacman Keyrings",
        subtitle: "Update archlinux-keyring & omarchy-keyring to prevent PGP errors",
        badge: ItemBadge::SudoTty,
        target: MenuTarget::Action(ActionId::RefreshKeyrings),
    },
    MenuItem {
        title: "Clean Package Cache & Orphans",
        subtitle: "Run paccache -rk2 and review orphaned packages (pacman -Qtdq)",
        badge: ItemBadge::SudoTty,
        target: MenuTarget::Action(ActionId::CleanCacheAndOrphans),
    },
];

const DEV_ENV_ITEMS: &[MenuItem] = &[
    MenuItem {
        title: "Installed Runtimes & Toolchain",
        subtitle: "Inspect active mise runtimes, git, nvim, tmux, docker & podman",
        badge: ItemBadge::ReadOnly,
        target: MenuTarget::Action(ActionId::DevRuntimesOverview),
    },
    MenuItem {
        title: "Install Language Runtimes (mise)",
        subtitle: "Interactive dev-env picker: Node, Bun, Deno, Python/uv, Go, Rust, Ruby, Zig",
        badge: ItemBadge::Tty,
        target: MenuTarget::Action(ActionId::InstallDevRuntimes),
    },
    MenuItem {
        title: "Upgrade All mise Runtimes",
        subtitle: "Run mise upgrade across installed global language runtimes",
        badge: ItemBadge::Tty,
        target: MenuTarget::Action(ActionId::UpgradeMiseRuntimes),
    },
    MenuItem {
        title: "Quick Container Databases",
        subtitle: "Spin up or inspect Postgres, Redis/Valkey, MariaDB or Qdrant in /data",
        badge: ItemBadge::Tty,
        target: MenuTarget::Action(ActionId::ContainerDatabases),
    },
    MenuItem {
        title: "Install Dev CLI & Editor Tools",
        subtitle: "Install GitHub CLI (gh), helix, uv, dust, hyperfine, or bat/eza extras",
        badge: ItemBadge::SudoTty,
        target: MenuTarget::Action(ActionId::InstallDevCliTools),
    },
];

const LOCAL_AI_ITEMS: &[MenuItem] = &[
    MenuItem {
        title: "Local AI Stack Overview",
        subtitle: "Inspect 0xSero omarchy-local-ai, /data/models, /data/local-ai & routes",
        badge: ItemBadge::ReadOnly,
        target: MenuTarget::Action(ActionId::LocalAiStatus),
    },
    MenuItem {
        title: "Install / Update 0xSero Local AI",
        subtitle: "Clone or update 0xSero/omarchy-local-ai & run setup into /data/local-ai",
        badge: ItemBadge::Tty,
        target: MenuTarget::Action(ActionId::InstallLocalAi),
    },
    MenuItem {
        title: "Local AI Models & Recipes",
        subtitle: "Run omarchy-local-ai status / inspect deployed models and routes",
        badge: ItemBadge::ReadOnly,
        target: MenuTarget::Action(ActionId::LocalAiRecipes),
    },
    MenuItem {
        title: "Install / Check harness-bridge",
        subtitle: "Manage 0xSero/harness-bridge connecting agent CLIs to local inference",
        badge: ItemBadge::Tty,
        target: MenuTarget::Action(ActionId::InstallHarnessBridge),
    },
    MenuItem {
        title: "GPU, ROCm / CUDA & Strix TTM Check",
        subtitle: "Detect PCI GPUs, DRM/KFD nodes, AMD TTM VRAM & container runtimes",
        badge: ItemBadge::ReadOnly,
        target: MenuTarget::Action(ActionId::GpuRuntimeDetect),
    },
    MenuItem {
        title: "Install Inference Role Stack",
        subtitle: "Install inference.packages (docker, caddy, nvtop, amdgpu_top, headers)",
        badge: ItemBadge::SudoTty,
        target: MenuTarget::Action(ActionId::InstallInferenceStack),
    },
    MenuItem {
        title: "Egress Gateway & Socket Status",
        subtitle: "Inspect omarchy-egress-caddy.service & /run/omarchy-egress/gateway.sock",
        badge: ItemBadge::ReadOnly,
        target: MenuTarget::Action(ActionId::EgressStatus),
    },
    MenuItem {
        title: "Configure Egress Mode / AI URL",
        subtitle: "Switch local router vs remote worker (/etc/omarchy-egress/worker.env)",
        badge: ItemBadge::Sudo,
        target: MenuTarget::Action(ActionId::ConfigureEgressMode),
    },
    MenuItem {
        title: "Validate Caddyfile & Restart Broker",
        subtitle: "Validate Caddy config and restart omarchy-egress-caddy.service",
        badge: ItemBadge::Sudo,
        target: MenuTarget::Action(ActionId::ValidateAndRestartEgress),
    },
    MenuItem {
        title: "Tail Egress Broker Logs",
        subtitle: "Show recent journalctl logs for omarchy-egress-caddy.service",
        badge: ItemBadge::ReadOnly,
        target: MenuTarget::Action(ActionId::TailEgressLogs),
    },
];

const AGENTS_WORKSPACES_ITEMS: &[MenuItem] = &[
    MenuItem {
        title: "Agent Harness Inventory",
        subtitle: "Check claude, codex, opencode, herdr-core, pi, crush, copilot, hermes",
        badge: ItemBadge::ReadOnly,
        target: MenuTarget::Action(ActionId::AgentInventory),
    },
    MenuItem {
        title: "Set Default AI Agent",
        subtitle: "Pick default coding harness saved to ~/.config/omarchy/default-agent",
        badge: ItemBadge::Write,
        target: MenuTarget::Action(ActionId::SetDefaultAgent),
    },
    MenuItem {
        title: "Install / Update AI Agent CLI",
        subtitle: "Install Claude Code, Codex, OpenCode, herdr-core, or Pi agent",
        badge: ItemBadge::Tty,
        target: MenuTarget::Action(ActionId::InstallAgentCli),
    },
    MenuItem {
        title: "Active Agent Sessions (tmux / cgroup)",
        subtitle: "Attach to a running tmux agent session or inspect agents-jobs slice",
        badge: ItemBadge::Tty,
        target: MenuTarget::Action(ActionId::ActiveAgentSessions),
    },
    MenuItem {
        title: "Agent Accounts & Isolation Check",
        subtitle: "Verify /data/agent-accounts (0700) & ~/.local/state/omarchy/agents",
        badge: ItemBadge::ReadOnly,
        target: MenuTarget::Action(ActionId::AgentAccountsStatus),
    },
    MenuItem {
        title: "List Workspaces & Git Worktrees",
        subtitle: "Browse /data/workspaces and list active git worktrees + fsmonitor",
        badge: ItemBadge::ReadOnly,
        target: MenuTarget::Action(ActionId::ListWorkspaces),
    },
    MenuItem {
        title: "Create Git Worktree",
        subtitle: "Run omarchy-worktree create <repo> <name> [ref] with fsmonitor primed",
        badge: ItemBadge::Write,
        target: MenuTarget::Action(ActionId::CreateWorktree),
    },
    MenuItem {
        title: "Remove Git Worktree",
        subtitle: "Cleanly stop fsmonitor--daemon and remove worktree via omarchy-worktree",
        badge: ItemBadge::Write,
        target: MenuTarget::Action(ActionId::RemoveWorktree),
    },
    MenuItem {
        title: "Sandbox Smoke Test (bwrap)",
        subtitle: "Run omarchy-sandbox-run --net none verification against a workspace",
        badge: ItemBadge::ReadOnly,
        target: MenuTarget::Action(ActionId::SandboxSmokeTest),
    },
    MenuItem {
        title: "Open lazygit in Workspace",
        subtitle: "Launch interactive lazygit inside a selected /data/workspaces repo",
        badge: ItemBadge::Tty,
        target: MenuTarget::Action(ActionId::LaunchLazygit),
    },
];

const ROLES_HARDWARE_ITEMS: &[MenuItem] = &[
    MenuItem {
        title: "Configure Server Roles",
        subtitle: "Toggle server-base, agent-worker, inference, recovery-nbde",
        badge: ItemBadge::Sudo,
        target: MenuTarget::Action(ActionId::ConfigureServerRoles),
    },
    MenuItem {
        title: "Preview Cgroup v2 Limits",
        subtitle: "Dry-run omarchy-server-calc-limits --json for current topology & roles",
        badge: ItemBadge::ReadOnly,
        target: MenuTarget::Action(ActionId::PreviewCgroupLimits),
    },
    MenuItem {
        title: "Apply Cgroup Limits & Reload",
        subtitle: "Write /etc/systemd/system/omarchy*.slice.d drop-ins & daemon-reload",
        badge: ItemBadge::Sudo,
        target: MenuTarget::Action(ActionId::ApplyCgroupLimits),
    },
    MenuItem {
        title: "Live Slice Resource Telemetry",
        subtitle: "Inspect omarchy.slice, inference, agents & agents-jobs cgroup stats",
        badge: ItemBadge::ReadOnly,
        target: MenuTarget::Action(ActionId::LiveSliceTelemetry),
    },
    MenuItem {
        title: "CPU Power Profile / Governor",
        subtitle: "Switch CPU scaling governor (performance, schedutil, powersave)",
        badge: ItemBadge::Sudo,
        target: MenuTarget::Action(ActionId::CpuGovernorProfile),
    },
    MenuItem {
        title: "Rebuild Direct UKI & Verify Lockdown",
        subtitle: "Run mkinitcpio -P and verify 0660 lockdown rules inside BOOTX64.EFI",
        badge: ItemBadge::Sudo,
        target: MenuTarget::Action(ActionId::RebuildDirectUki),
    },
];

const SECURITY_NBDE_ITEMS: &[MenuItem] = &[
    MenuItem {
        title: "Audit Live Device Lockdown",
        subtitle: "Run sync-device-lockdown --validate-only --require-tmpfiles --audit-live-nodes",
        badge: ItemBadge::Sudo,
        target: MenuTarget::Action(ActionId::AuditDeviceLockdown),
    },
    MenuItem {
        title: "Re-sync Device Lockdown Rules",
        subtitle: "Regenerate 0660 udev & tmpfiles shadows via sync-device-lockdown",
        badge: ItemBadge::Sudo,
        target: MenuTarget::Action(ActionId::ResyncDeviceLockdown),
    },
    MenuItem {
        title: "Inspect Protected /dev Nodes",
        subtitle: "Show owner, group & octal mode for kvm, vhost-*, vsock, dri/renderD*, kfd",
        badge: ItemBadge::ReadOnly,
        target: MenuTarget::Action(ActionId::InspectDeviceNodes),
    },
    MenuItem {
        title: "Firewall Ruleset (nftables)",
        subtitle: "Inspect default-deny table inet filter counters & rules",
        badge: ItemBadge::Sudo,
        target: MenuTarget::Action(ActionId::ViewFirewallRules),
    },
    MenuItem {
        title: "SSH Config & Authorized Keys",
        subtitle: "Inspect sshd drop-ins and ~/.ssh/authorized_keys fingerprints",
        badge: ItemBadge::ReadOnly,
        target: MenuTarget::Action(ActionId::SshKeysAndHardening),
    },
    MenuItem {
        title: "Import SSH Keys from GitHub",
        subtitle: "Fetch https://github.com/<user>.keys and append to authorized_keys",
        badge: ItemBadge::Write,
        target: MenuTarget::Action(ActionId::ImportGithubSshKeys),
    },
    MenuItem {
        title: "Sudo Policy & Admin Password",
        subtitle: "Toggle NOPASSWD vs password-required wheel sudo or change passwd",
        badge: ItemBadge::SudoTty,
        target: MenuTarget::Action(ActionId::SudoPolicyAndPassword),
    },
    MenuItem {
        title: "Secure Boot, TPM2 & NBDE Status",
        subtitle: "Check sbctl, /dev/tpmrm0, LUKS volumes & clevis unlock bindings",
        badge: ItemBadge::ReadOnly,
        target: MenuTarget::Action(ActionId::NbdeTpmSecureBootStatus),
    },
];

const SETUP_SERVICES_ITEMS: &[MenuItem] = &[
    MenuItem {
        title: "Configure DNS Resolver",
        subtitle: "Switch systemd-resolved: DHCP, Cloudflare DoT, Quad9, or custom DNS",
        badge: ItemBadge::Sudo,
        target: MenuTarget::Action(ActionId::SetupDnsResolver),
    },
    MenuItem {
        title: "Timezone & NTP Clock",
        subtitle: "Interactive fzf timezone picker (timedatectl) & NTP sync status",
        badge: ItemBadge::SudoTty,
        target: MenuTarget::Action(ActionId::SelectTimezone),
    },
    MenuItem {
        title: "Hostname & Default Shell",
        subtitle: "Set server hostname (hostnamectl) or switch bash / zsh / fish",
        badge: ItemBadge::Sudo,
        target: MenuTarget::Action(ActionId::SetHostnameAndShell),
    },
    MenuItem {
        title: "Manage Core Nomarchy Service",
        subtitle: "Status / logs / start / stop / restart sshd, nftables, tailscaled, caddy, docker",
        badge: ItemBadge::Sudo,
        target: MenuTarget::Action(ActionId::ManageCoreService),
    },
    MenuItem {
        title: "Tailscale Mesh Status",
        subtitle: "Show tailscale status, MagicDNS & direct/DERP peers",
        badge: ItemBadge::ReadOnly,
        target: MenuTarget::Action(ActionId::TailscaleStatus),
    },
    MenuItem {
        title: "Tailscale Connect / Auth",
        subtitle: "Run interactive tailscale up (prints auth URL / QR if needed)",
        badge: ItemBadge::SudoTty,
        target: MenuTarget::Action(ActionId::TailscaleConnect),
    },
    MenuItem {
        title: "Network Interfaces, Routes & DNS",
        subtitle: "Inspect ip -br addr, routing table & systemd-resolved status",
        badge: ItemBadge::ReadOnly,
        target: MenuTarget::Action(ActionId::NetworkOverview),
    },
    MenuItem {
        title: "Launch lazydocker (Containers)",
        subtitle: "Interactive container, image & log manager (requires Docker)",
        badge: ItemBadge::Tty,
        target: MenuTarget::Action(ActionId::LaunchLazydocker),
    },
    MenuItem {
        title: "Follow System Journal",
        subtitle: "Stream live systemd logs via journalctl -f -n 80",
        badge: ItemBadge::Tty,
        target: MenuTarget::Action(ActionId::FollowJournal),
    },
    MenuItem {
        title: "Switch TUI Theme",
        subtitle: "Tokyo Night, Catppuccin, Gruvbox, Nord, Kanagawa, Everforest, Rose Pine, Matte Black",
        badge: ItemBadge::Live,
        target: MenuTarget::Action(ActionId::SwitchTuiTheme),
    },
];

const STORAGE_BACKUPS_ITEMS: &[MenuItem] = &[
    MenuItem {
        title: "Disks, Mounts & Zram Overview",
        subtitle: "Inspect lsblk, df -hT (/ btrfs, /data ext4 fast_commit) & zramctl",
        badge: ItemBadge::ReadOnly,
        target: MenuTarget::Action(ActionId::DiskAndZramOverview),
    },
    MenuItem {
        title: "Explore /data Usage (ncdu)",
        subtitle: "Interactive disk usage analyzer on /data",
        badge: ItemBadge::Tty,
        target: MenuTarget::Action(ActionId::LaunchNcduData),
    },
    MenuItem {
        title: "List Btrfs Snapshots (snapper)",
        subtitle: "Show snapper snapshot history for root Btrfs subvolume",
        badge: ItemBadge::Sudo,
        target: MenuTarget::Action(ActionId::SnapperList),
    },
    MenuItem {
        title: "Create Btrfs Snapshot",
        subtitle: "Take a labeled pre-change snapper snapshot",
        badge: ItemBadge::Sudo,
        target: MenuTarget::Action(ActionId::SnapperCreate),
    },
    MenuItem {
        title: "Restic Encrypted Backups",
        subtitle: "Check restic / age status, list snapshots, or run a /data backup",
        badge: ItemBadge::Tty,
        target: MenuTarget::Action(ActionId::ResticBackups),
    },
    MenuItem {
        title: "Storage Maintenance Timers",
        subtitle: "Check fstrim.timer & btrfs-scrub@-.timer schedules and last runs",
        badge: ItemBadge::ReadOnly,
        target: MenuTarget::Action(ActionId::MaintenanceTimers),
    },
    MenuItem {
        title: "Toggle Maintenance Mode",
        subtitle: "Switch /var/lib/omarchy/state/maintenance/state.json (normal <-> maintenance)",
        badge: ItemBadge::Sudo,
        target: MenuTarget::Action(ActionId::ToggleMaintenanceMode),
    },
    MenuItem {
        title: "Reboot Server",
        subtitle: "Gracefully reboot the host (systemctl reboot)",
        badge: ItemBadge::Sudo,
        target: MenuTarget::Action(ActionId::RebootServer),
    },
    MenuItem {
        title: "Poweroff Server",
        subtitle: "Gracefully shut down the host (systemctl poweroff)",
        badge: ItemBadge::Sudo,
        target: MenuTarget::Action(ActionId::PoweroffServer),
    },
];
