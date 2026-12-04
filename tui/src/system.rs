use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::fs;
use std::io::Read;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc,
};
use std::thread;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Serialize)]
pub struct DiskStat {
    pub mount: String,
    pub fstype: String,
    pub total_gib: f64,
    pub used_gib: f64,
    pub pct: u16,
}

#[derive(Debug, Clone, Serialize)]
pub struct DeviceNodeInfo {
    pub path: String,
    pub exists: bool,
    pub mode_octal: String,
    pub ok: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct GpuInfo {
    pub card: String,
    pub vendor: String,
    pub busy_pct: Option<u64>,
    pub vram_used_mib: Option<u64>,
    pub vram_total_mib: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AgentToolInfo {
    pub name: &'static str,
    pub installed: bool,
    pub path: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SliceStat {
    pub name: String,
    pub memory_current: String,
    pub memory_high: String,
    pub memory_max: String,
    pub cpu_quota: String,
    pub active_state: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ServiceInfo {
    pub unit: &'static str,
    pub label: &'static str,
    pub active: String,
    pub sub: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct HostSnapshot {
    pub hostname: String,
    pub kernel: String,
    pub edition: String,
    pub uptime_sec: u64,
    pub load_1: String,
    pub load_5: String,
    pub load_15: String,
    pub cpu_cores: usize,
    pub mem_total_mib: u64,
    pub mem_used_mib: u64,
    pub mem_avail_mib: u64,
    pub zram_total_mib: u64,
    pub zram_used_mib: u64,
    pub roles: Vec<String>,
    pub maintenance_state: String,
    pub reboot_required: bool,
    pub boot_check_ok: bool,
    pub egress_socket_up: bool,
    pub egress_mode: String,
    pub egress_remote_url: Option<String>,
    pub failed_units: usize,
    pub running_services: usize,
    pub ipv4_addrs: Vec<String>,
    pub tailscale_state: String,
    pub disks: Vec<DiskStat>,
    pub gpus: Vec<GpuInfo>,
    pub lockdown_nodes: Vec<DeviceNodeInfo>,
    pub agents: Vec<AgentToolInfo>,
    pub agent_accounts_mode: Option<String>,
    pub workspaces: Vec<String>,
    pub local_ai_installed: bool,
    pub local_ai_models: Vec<String>,
    pub local_ai_routes_up: bool,
    pub slices: Vec<SliceStat>,
    pub services: Vec<ServiceInfo>,
    pub pkg_count: Option<usize>,
    pub tpm_present: bool,
    pub secure_boot: String,
    pub is_root: bool,
    pub mise_tools: Vec<String>,
    pub default_agent: Option<String>,
    pub tmux_sessions: Vec<String>,
    pub cpu_governor: Option<String>,
    pub timezone: String,
    pub dns_summary: String,
    pub sudo_nopasswd: Option<bool>,
    pub current_shell: String,
    pub restic_installed: bool,
}

impl HostSnapshot {
    pub fn lockdown_all_ok(&self) -> bool {
        let present: Vec<&DeviceNodeInfo> = self.lockdown_nodes.iter().filter(|n| n.exists).collect();
        !present.is_empty() && present.iter().all(|n| n.ok)
    }

    pub fn mem_pct(&self) -> u16 {
        if self.mem_total_mib == 0 {
            0
        } else {
            ((self.mem_used_mib as f64 / self.mem_total_mib as f64) * 100.0)
                .round()
                .clamp(0.0, 100.0) as u16
        }
    }

    pub fn zram_pct(&self) -> u16 {
        if self.zram_total_mib == 0 {
            0
        } else {
            ((self.zram_used_mib as f64 / self.zram_total_mib as f64) * 100.0)
                .round()
                .clamp(0.0, 100.0) as u16
        }
    }

    pub fn uptime_human(&self) -> String {
        let days = self.uptime_sec / 86400;
        let hours = (self.uptime_sec % 86400) / 3600;
        let mins = (self.uptime_sec % 3600) / 60;
        if days > 0 {
            format!("{}d {}h {}m", days, hours, mins)
        } else if hours > 0 {
            format!("{}h {}m", hours, mins)
        } else {
            format!("{}m", mins)
        }
    }

    pub fn refresh_fast_metrics(&mut self) {
        if let Some(u) = read_uptime_sec() {
            self.uptime_sec = u;
        }
        let (l1, l5, l15) = read_loadavg();
        self.load_1 = l1;
        self.load_5 = l5;
        self.load_15 = l15;

        let (mem_tot, mem_avail) = read_meminfo();
        if mem_tot > 0 {
            self.mem_total_mib = mem_tot;
            self.mem_avail_mib = mem_avail;
            self.mem_used_mib = mem_tot.saturating_sub(mem_avail);
        }
        let (z_tot, z_used) = read_zram_mib();
        self.zram_total_mib = z_tot;
        self.zram_used_mib = z_used;

        for gpu in &mut self.gpus {
            if gpu.card.starts_with("card") && !gpu.card.contains(' ') {
                let dev = PathBuf::from("/sys/class/drm").join(&gpu.card).join("device");
                if let Some(busy) = fs::read_to_string(dev.join("gpu_busy_percent"))
                    .ok()
                    .and_then(|s| s.trim().parse::<u64>().ok())
                {
                    gpu.busy_pct = Some(busy);
                }
                let is_amd = gpu.vendor.starts_with("AMD");
                let (used_mib, total_mib) = read_drm_gpu_mem_mib(&dev, is_amd);
                if used_mib.is_some() {
                    gpu.vram_used_mib = used_mib;
                }
                if total_mib.is_some() {
                    gpu.vram_total_mib = total_mib;
                }
            }
        }
    }

    pub fn demo() -> Self {
        Self {
            hostname: "nomarchy-node01".to_string(),
            kernel: "6.14.8-omarchy".to_string(),
            edition: "server".to_string(),
            uptime_sec: 428_910,
            load_1: "1.42".to_string(),
            load_5: "1.18".to_string(),
            load_15: "0.94".to_string(),
            cpu_cores: 18,
            mem_total_mib: 65536,
            mem_used_mib: 14820,
            mem_avail_mib: 50716,
            zram_total_mib: 8192,
            zram_used_mib: 512,
            roles: vec![
                "server-base".to_string(),
                "agent-worker".to_string(),
                "inference".to_string(),
            ],
            maintenance_state: "normal".to_string(),
            reboot_required: false,
            boot_check_ok: true,
            egress_socket_up: true,
            egress_mode: "local-router".to_string(),
            egress_remote_url: Some("http://127.0.0.1:18400".to_string()),
            failed_units: 0,
            running_services: 24,
            ipv4_addrs: vec!["10.42.0.14".to_string(), "100.91.18.4".to_string()],
            tailscale_state: "connected (100.91.18.4)".to_string(),
            disks: vec![
                DiskStat {
                    mount: "/".to_string(),
                    fstype: "btrfs".to_string(),
                    total_gib: 24.0,
                    used_gib: 3.4,
                    pct: 14,
                },
                DiskStat {
                    mount: "/data".to_string(),
                    fstype: "ext4".to_string(),
                    total_gib: 953.8,
                    used_gib: 184.2,
                    pct: 19,
                },
                DiskStat {
                    mount: "/boot".to_string(),
                    fstype: "vfat".to_string(),
                    total_gib: 0.5,
                    used_gib: 0.08,
                    pct: 16,
                },
            ],
            gpus: vec![GpuInfo {
                card: "card0 (renderD128)".to_string(),
                vendor: "AMD (ROCm / Strix Halo)".to_string(),
                busy_pct: Some(38),
                vram_used_mib: Some(12288),
                vram_total_mib: Some(49152),
            }],
            lockdown_nodes: vec![
                DeviceNodeInfo {
                    path: "/dev/kvm".to_string(),
                    exists: true,
                    mode_octal: "0660".to_string(),
                    ok: true,
                },
                DeviceNodeInfo {
                    path: "/dev/vhost-net".to_string(),
                    exists: true,
                    mode_octal: "0660".to_string(),
                    ok: true,
                },
                DeviceNodeInfo {
                    path: "/dev/vhost-vsock".to_string(),
                    exists: true,
                    mode_octal: "0660".to_string(),
                    ok: true,
                },
                DeviceNodeInfo {
                    path: "/dev/vsock".to_string(),
                    exists: true,
                    mode_octal: "0660".to_string(),
                    ok: true,
                },
                DeviceNodeInfo {
                    path: "/dev/kfd".to_string(),
                    exists: true,
                    mode_octal: "0660".to_string(),
                    ok: true,
                },
                DeviceNodeInfo {
                    path: "/dev/dri/renderD128".to_string(),
                    exists: true,
                    mode_octal: "0660".to_string(),
                    ok: true,
                },
            ],
            agents: vec![
                AgentToolInfo { name: "claude", installed: true, path: Some("/usr/local/bin/claude".into()) },
                AgentToolInfo { name: "codex", installed: true, path: Some("/usr/local/bin/codex".into()) },
                AgentToolInfo { name: "opencode", installed: true, path: Some("/usr/bin/opencode".into()) },
                AgentToolInfo { name: "herdr-core", installed: true, path: Some("/usr/bin/herdr-core".into()) },
                AgentToolInfo { name: "pi", installed: false, path: None },
                AgentToolInfo { name: "crush", installed: false, path: None },
                AgentToolInfo { name: "copilot", installed: false, path: None },
                AgentToolInfo { name: "hermes", installed: false, path: None },
            ],
            agent_accounts_mode: Some("0700".to_string()),
            workspaces: vec![
                "nomarchy".to_string(),
                "agent-task-01".to_string(),
                "agent-task-02".to_string(),
                "inference-bench".to_string(),
            ],
            local_ai_installed: true,
            local_ai_models: vec![
                "qwen3-coder-32b-q4_k_m.gguf".to_string(),
                "llama-3.3-70b-iq4_xs.gguf".to_string(),
                "nomic-embed-text-v1.5.gguf".to_string(),
            ],
            local_ai_routes_up: true,
            slices: vec![
                SliceStat {
                    name: "omarchy.slice".into(),
                    memory_current: "14.1 GiB".into(),
                    memory_high: "infinity".into(),
                    memory_max: "infinity".into(),
                    cpu_quota: "—".into(),
                    active_state: "active".into(),
                },
                SliceStat {
                    name: "omarchy-inference.slice".into(),
                    memory_current: "11.8 GiB".into(),
                    memory_high: "18.0 GiB".into(),
                    memory_max: "infinity".into(),
                    cpu_quota: "1080%".into(),
                    active_state: "active".into(),
                },
                SliceStat {
                    name: "omarchy-agents.slice".into(),
                    memory_current: "2.3 GiB".into(),
                    memory_high: "infinity".into(),
                    memory_max: "43.0 GiB".into(),
                    cpu_quota: "—".into(),
                    active_state: "active".into(),
                },
                SliceStat {
                    name: "omarchy-agents-jobs.slice".into(),
                    memory_current: "1.9 GiB".into(),
                    memory_high: "35.7 GiB".into(),
                    memory_max: "42.0 GiB".into(),
                    cpu_quota: "540%".into(),
                    active_state: "active".into(),
                },
            ],
            services: vec![
                ServiceInfo { unit: "sshd.service", label: "OpenSSH Daemon", active: "active".into(), sub: "running".into() },
                ServiceInfo { unit: "nftables.service", label: "nftables Firewall", active: "active".into(), sub: "exited".into() },
                ServiceInfo { unit: "tailscaled.service", label: "Tailscale Mesh", active: "active".into(), sub: "running".into() },
                ServiceInfo { unit: "omarchy-egress-caddy.service", label: "Egress Caddy Broker", active: "active".into(), sub: "running".into() },
                ServiceInfo { unit: "systemd-oomd.service", label: "OOM Daemon", active: "active".into(), sub: "running".into() },
                ServiceInfo { unit: "docker.socket", label: "Docker Socket", active: "active".into(), sub: "listening".into() },
                ServiceInfo { unit: "qemu-guest-agent.service", label: "QEMU Guest Agent", active: "active".into(), sub: "running".into() },
            ],
            pkg_count: Some(392),
            tpm_present: true,
            secure_boot: "Enabled (User Mode)".to_string(),
            is_root: false,
            mise_tools: vec![
                "node".into(),
                "bun".into(),
                "python".into(),
                "go".into(),
                "rust".into(),
                "ruby".into(),
            ],
            default_agent: Some("claude".into()),
            tmux_sessions: vec!["agent-01 (3w)".into(), "inference-logs (1w)".into()],
            cpu_governor: Some("performance".into()),
            timezone: "America/Chicago".into(),
            dns_summary: "Cloudflare DoT (1.1.1.1)".into(),
            sudo_nopasswd: Some(false),
            current_shell: "/bin/bash".into(),
            restic_installed: true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum DoctorStatus {
    Pass,
    Warn,
    Fail,
}

#[derive(Debug, Clone, Serialize)]
pub struct DoctorCheck {
    pub id: &'static str,
    pub status: DoctorStatus,
    pub summary: String,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct DoctorSummary {
    pub pass: usize,
    pub warn: usize,
    pub fail: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct DoctorReport {
    pub schema: &'static str,
    pub ok: bool,
    pub hostname: String,
    pub summary: DoctorSummary,
    pub checks: Vec<DoctorCheck>,
}

/// Evaluate host readiness, device lockdown, isolation, storage, and memory headroom.
pub fn run_doctor(host: &HostSnapshot) -> DoctorReport {
    let mut checks = Vec::new();

    // 1. Edition identity
    checks.push(if host.edition == "server" {
        DoctorCheck {
            id: "edition",
            status: DoctorStatus::Pass,
            summary: "Headless server edition active".into(),
            detail: "edition=server".into(),
        }
    } else {
        DoctorCheck {
            id: "edition",
            status: DoctorStatus::Warn,
            summary: format!("Unexpected edition '{}'", host.edition),
            detail: "Expected /etc/omarchy-edition = server".into(),
        }
    });

    // 2. Failed systemd units
    checks.push(if host.failed_units == 0 {
        DoctorCheck {
            id: "systemd_failed_units",
            status: DoctorStatus::Pass,
            summary: "Zero failed systemd units".into(),
            detail: format!("{} running services", host.running_services),
        }
    } else {
        DoctorCheck {
            id: "systemd_failed_units",
            status: DoctorStatus::Fail,
            summary: format!("{} failed systemd unit(s)", host.failed_units),
            detail: "Inspect via: systemctl --failed --no-pager".into(),
        }
    });

    // 3. Zero-0666 device lockdown
    let present_nodes: Vec<&DeviceNodeInfo> =
        host.lockdown_nodes.iter().filter(|n| n.exists).collect();
    let bad_nodes: Vec<String> = present_nodes
        .iter()
        .filter(|n| !n.ok)
        .map(|n| format!("{} ({})", n.path, n.mode_octal))
        .collect();
    checks.push(if present_nodes.is_empty() {
        DoctorCheck {
            id: "device_lockdown",
            status: DoctorStatus::Warn,
            summary: "No tracked virtualization/GPU /dev nodes present".into(),
            detail: "Checked kvm, vhost-*, vsock, kfd, dri/renderD*".into(),
        }
    } else if bad_nodes.is_empty() {
        DoctorCheck {
            id: "device_lockdown",
            status: DoctorStatus::Pass,
            summary: format!("All {} present /dev nodes locked to 0660", present_nodes.len()),
            detail: present_nodes
                .iter()
                .map(|n| n.path.as_str())
                .collect::<Vec<_>>()
                .join(", "),
        }
    } else {
        DoctorCheck {
            id: "device_lockdown",
            status: DoctorStatus::Fail,
            summary: format!("{} /dev node(s) failed 0660 lockdown", bad_nodes.len()),
            detail: bad_nodes.join(", "),
        }
    });

    // 4. Agent credentials isolation (/data/agent-accounts)
    checks.push(match host.agent_accounts_mode.as_deref() {
        Some("0700") | Some("700") => DoctorCheck {
            id: "agent_accounts",
            status: DoctorStatus::Pass,
            summary: "/data/agent-accounts locked at 0700".into(),
            detail: "Masked via --perms 0000 --tmpfs inside sandboxes".into(),
        },
        Some(mode) => DoctorCheck {
            id: "agent_accounts",
            status: DoctorStatus::Fail,
            summary: format!("/data/agent-accounts mode is {} (expected 0700)", mode),
            detail: "Restrict permissions: chmod 0700 /data/agent-accounts".into(),
        },
        None => DoctorCheck {
            id: "agent_accounts",
            status: DoctorStatus::Warn,
            summary: "/data/agent-accounts directory not present".into(),
            detail: "Created automatically during Nomarchy server install".into(),
        },
    });

    // 5. Dedicated /data ext4 fast_commit workspace volume
    let data_disk = host.disks.iter().find(|d| d.mount == "/data");
    checks.push(match data_disk {
        Some(d) if d.fstype == "ext4" => DoctorCheck {
            id: "data_volume",
            status: DoctorStatus::Pass,
            summary: format!("/data mounted as ext4 ({:.1}/{:.1} GiB used)", d.used_gib, d.total_gib),
            detail: format!("{}% full · {} workspace(s)", d.pct, host.workspaces.len()),
        },
        Some(d) => DoctorCheck {
            id: "data_volume",
            status: DoctorStatus::Warn,
            summary: format!("/data uses '{}' (ext4 recommended)", d.fstype),
            detail: format!("{:.1}/{:.1} GiB used ({}%)", d.used_gib, d.total_gib, d.pct),
        },
        None => DoctorCheck {
            id: "data_volume",
            status: DoctorStatus::Warn,
            summary: "Dedicated /data mount not detected".into(),
            detail: "Optional dedicated ext4 fast_commit workspace partition".into(),
        },
    });

    // 6. Maintenance mode & pending reboot
    checks.push(if host.maintenance_state == "normal" && !host.reboot_required {
        DoctorCheck {
            id: "maintenance_mode",
            status: DoctorStatus::Pass,
            summary: "Maintenance state is normal; no reboot required".into(),
            detail: format!("roles: {}", if host.roles.is_empty() { "none".into() } else { host.roles.join(",") }),
        }
    } else {
        DoctorCheck {
            id: "maintenance_mode",
            status: DoctorStatus::Warn,
            summary: format!(
                "maintenance={}, reboot_required={}",
                host.maintenance_state, host.reboot_required
            ),
            detail: "Finish maintenance window or reboot before scheduling long workloads".into(),
        }
    });

    // 7. Zero-trust egress gateway socket
    checks.push(if host.egress_socket_up {
        DoctorCheck {
            id: "egress_gateway",
            status: DoctorStatus::Pass,
            summary: "Egress gateway UNIX socket active".into(),
            detail: format!("/run/omarchy-egress/gateway.sock (mode={})", host.egress_mode),
        }
    } else {
        DoctorCheck {
            id: "egress_gateway",
            status: DoctorStatus::Warn,
            summary: "Egress gateway socket inactive".into(),
            detail: format!(
                "omarchy-egress-caddy.service socket absent (--net gateway-only unavailable; mode={})",
                host.egress_mode
            ),
        }
    });

    // 8. Compressed zram swap
    checks.push(if host.zram_total_mib > 0 {
        DoctorCheck {
            id: "zram_swap",
            status: DoctorStatus::Pass,
            summary: format!(
                "zram active ({}/{} MiB used)",
                host.zram_used_mib, host.zram_total_mib
            ),
            detail: format!("{}% zram utilized", host.zram_pct()),
        }
    } else {
        DoctorCheck {
            id: "zram_swap",
            status: DoctorStatus::Warn,
            summary: "zram swap not active".into(),
            detail: "Expected zram-generator lz4 swap device".into(),
        }
    });

    // 9. Memory headroom
    let mem_pct = host.mem_pct();
    checks.push(if mem_pct < 90 {
        DoctorCheck {
            id: "memory_headroom",
            status: DoctorStatus::Pass,
            summary: format!(
                "Memory headroom OK ({}% used · {} MiB available)",
                mem_pct, host.mem_avail_mib
            ),
            detail: format!("{} vCPUs · load {}", host.cpu_cores, host.load_1),
        }
    } else {
        DoctorCheck {
            id: "memory_headroom",
            status: DoctorStatus::Warn,
            summary: format!(
                "High memory pressure ({}% used · {} MiB available)",
                mem_pct, host.mem_avail_mib
            ),
            detail: "Reduce parallel worker jobs or reserve size before heavy runs".into(),
        }
    });

    // 10. Post-boot lockdown reconciliation unit
    checks.push(if host.boot_check_ok {
        DoctorCheck {
            id: "boot_check",
            status: DoctorStatus::Pass,
            summary: "omarchy-update-boot-check clean".into(),
            detail: "Post-boot state & lockdown check passed".into(),
        }
    } else {
        DoctorCheck {
            id: "boot_check",
            status: DoctorStatus::Warn,
            summary: "omarchy-update-boot-check reported non-ok state".into(),
            detail: "Inspect journalctl -u omarchy-update-boot-check.service".into(),
        }
    });

    let mut pass = 0;
    let mut warn = 0;
    let mut fail = 0;
    for c in &checks {
        match c.status {
            DoctorStatus::Pass => pass += 1,
            DoctorStatus::Warn => warn += 1,
            DoctorStatus::Fail => fail += 1,
        }
    }

    DoctorReport {
        schema: "nomarchy-doctor/1",
        ok: fail == 0,
        hostname: host.hostname.clone(),
        summary: DoctorSummary { pass, warn, fail },
        checks,
    }
}

#[derive(Debug, Clone)]
pub struct PerfHistory {
    pub capacity: usize,
    pub cpu_pct: VecDeque<u64>,
    pub mem_pct: VecDeque<u64>,
    pub disk_io_kbs: VecDeque<u64>,
    pub net_rx_kbs: VecDeque<u64>,
    pub net_tx_kbs: VecDeque<u64>,
    pub gpu_pct: VecDeque<u64>,
    pub per_core_pct: Vec<u64>,
    prev_cpu_total: Option<(u64, u64)>,
    prev_cores: Vec<(u64, u64)>,
    prev_disk_sectors: Option<u64>,
    prev_net_bytes: Option<(u64, u64)>,
    prev_ts: Option<Instant>,
    demo_tick: u64,
}

impl PerfHistory {
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity,
            cpu_pct: VecDeque::with_capacity(capacity),
            mem_pct: VecDeque::with_capacity(capacity),
            disk_io_kbs: VecDeque::with_capacity(capacity),
            net_rx_kbs: VecDeque::with_capacity(capacity),
            net_tx_kbs: VecDeque::with_capacity(capacity),
            gpu_pct: VecDeque::with_capacity(capacity),
            per_core_pct: Vec::new(),
            prev_cpu_total: None,
            prev_cores: Vec::new(),
            prev_disk_sectors: None,
            prev_net_bytes: None,
            prev_ts: None,
            demo_tick: 0,
        }
    }

    pub fn clear(&mut self) {
        self.cpu_pct.clear();
        self.mem_pct.clear();
        self.disk_io_kbs.clear();
        self.net_rx_kbs.clear();
        self.net_tx_kbs.clear();
        self.gpu_pct.clear();
    }

    fn push(buf: &mut VecDeque<u64>, cap: usize, val: u64) {
        if buf.len() >= cap {
            buf.pop_front();
        }
        buf.push_back(val);
    }

    pub fn seed_demo(&mut self) {
        let cpu_seed = [
            14, 18, 22, 19, 25, 31, 44, 52, 48, 39, 36, 42, 58, 63, 55, 47, 41, 38, 45, 51,
            49, 43, 35, 29, 33, 40, 46, 54, 48, 42, 37, 34, 39, 44, 47, 41,
        ];
        let mem_seed = [
            21, 21, 22, 22, 22, 23, 23, 24, 24, 24, 23, 23, 24, 25, 25, 25, 24, 24, 24, 23,
            23, 23, 22, 22, 23, 23, 23, 23, 23, 23, 22, 22, 23, 23, 23, 23,
        ];
        let disk_seed = [
            120, 480, 920, 340, 210, 1450, 2800, 1900, 620, 410, 290, 530, 1820, 3100, 2400,
            880, 450, 310, 600, 1120, 940, 420, 260, 190, 380, 740, 1290, 860, 520, 310, 240,
            490, 810, 670, 430, 360,
        ];
        let net_rx_seed = [
            45, 80, 120, 95, 210, 640, 1280, 940, 520, 310, 180, 140, 290, 860, 1420, 1100,
            680, 410, 260, 190, 150, 220, 390, 510, 460, 320, 240, 180, 260, 490, 620, 540,
            380, 290, 210, 340,
        ];
        let net_tx_seed = [
            22, 35, 60, 48, 90, 210, 410, 320, 190, 120, 85, 70, 140, 310, 520, 420, 260, 180,
            110, 90, 75, 110, 160, 210, 185, 130, 95, 80, 120, 200, 245, 190, 140, 110, 95, 145,
        ];
        let gpu_seed = [
            12, 14, 15, 28, 42, 65, 78, 82, 74, 58, 49, 44, 62, 75, 84, 79, 66, 52, 46, 38,
            41, 55, 68, 72, 61, 48, 39, 34, 42, 51, 46, 39, 36, 40, 43, 38,
        ];
        self.clear();
        for i in 0..cpu_seed.len() {
            Self::push(&mut self.cpu_pct, self.capacity, cpu_seed[i]);
            Self::push(&mut self.mem_pct, self.capacity, mem_seed[i]);
            Self::push(&mut self.disk_io_kbs, self.capacity, disk_seed[i]);
            Self::push(&mut self.net_rx_kbs, self.capacity, net_rx_seed[i]);
            Self::push(&mut self.net_tx_kbs, self.capacity, net_tx_seed[i]);
            Self::push(&mut self.gpu_pct, self.capacity, gpu_seed[i]);
        }
        self.per_core_pct = vec![52, 48, 61, 35, 44, 29, 73, 41, 38, 22, 47, 56, 31, 28, 45, 39, 25, 33];
    }

    pub fn sample_demo(&mut self) {
        self.demo_tick = self.demo_tick.wrapping_add(1);
        let t = self.demo_tick as f64;
        let cpu = (38.0 + (t * 0.45).sin() * 18.0 + (t * 1.1).cos() * 7.0).clamp(5.0, 98.0) as u64;
        let mem = (23.0 + (t * 0.15).sin() * 2.5).clamp(10.0, 95.0) as u64;
        let disk = (550.0 + (t * 0.7).sin().abs() * 1600.0) as u64;
        let rx = (280.0 + (t * 0.55).cos().abs() * 900.0) as u64;
        let tx = (110.0 + (t * 0.6).sin().abs() * 340.0) as u64;
        let gpu = (44.0 + (t * 0.35).sin() * 28.0).clamp(4.0, 99.0) as u64;
        Self::push(&mut self.cpu_pct, self.capacity, cpu);
        Self::push(&mut self.mem_pct, self.capacity, mem);
        Self::push(&mut self.disk_io_kbs, self.capacity, disk);
        Self::push(&mut self.net_rx_kbs, self.capacity, rx);
        Self::push(&mut self.net_tx_kbs, self.capacity, tx);
        Self::push(&mut self.gpu_pct, self.capacity, gpu);
        if self.per_core_pct.is_empty() {
            self.per_core_pct = vec![30; 18];
        }
        for (idx, val) in self.per_core_pct.iter_mut().enumerate() {
            let phase = t * 0.5 + idx as f64 * 0.7;
            *val = (35.0 + phase.sin() * 28.0 + (phase * 0.3).cos() * 14.0).clamp(4.0, 99.0) as u64;
        }
    }

    pub fn sample_live(&mut self, mem_pct: u16, gpu_busy: Option<u64>) {
        let now = Instant::now();
        let dt = self
            .prev_ts
            .map(|p| now.duration_since(p).as_secs_f64().max(0.1))
            .unwrap_or(1.0);
        self.prev_ts = Some(now);

        if let Some((agg, cores)) = read_proc_stat() {
            if let Some((prev_idle, prev_tot)) = self.prev_cpu_total {
                let d_idle = agg.0.saturating_sub(prev_idle);
                let d_tot = agg.1.saturating_sub(prev_tot);
                let pct = ((d_tot.saturating_sub(d_idle)) * 100)
                    .checked_div(d_tot)
                    .unwrap_or(0)
                    .min(100);
                Self::push(&mut self.cpu_pct, self.capacity, pct);
            } else {
                Self::push(&mut self.cpu_pct, self.capacity, 0);
            }
            self.prev_cpu_total = Some(agg);

            if self.prev_cores.len() == cores.len() {
                let mut pcts = Vec::with_capacity(cores.len());
                for (i, &(idle, tot)) in cores.iter().enumerate() {
                    let (p_idle, p_tot) = self.prev_cores[i];
                    let d_idle = idle.saturating_sub(p_idle);
                    let d_tot = tot.saturating_sub(p_tot);
                    let p = ((d_tot.saturating_sub(d_idle)) * 100)
                        .checked_div(d_tot)
                        .unwrap_or(0)
                        .min(100);
                    pcts.push(p);
                }
                self.per_core_pct = pcts;
            } else {
                self.per_core_pct = vec![0; cores.len()];
            }
            self.prev_cores = cores;
        }

        Self::push(&mut self.mem_pct, self.capacity, mem_pct as u64);

        if let Some(sectors) = read_disk_sectors() {
            if let Some(prev) = self.prev_disk_sectors {
                let delta_kib = sectors.saturating_sub(prev) / 2; // 512-byte sectors
                let kbs = (delta_kib as f64 / dt).round() as u64;
                Self::push(&mut self.disk_io_kbs, self.capacity, kbs);
            } else {
                Self::push(&mut self.disk_io_kbs, self.capacity, 0);
            }
            self.prev_disk_sectors = Some(sectors);
        }

        if let Some((rx, tx)) = read_net_bytes() {
            if let Some((prx, ptx)) = self.prev_net_bytes {
                let rx_kbs = ((rx.saturating_sub(prx) as f64 / 1024.0) / dt).round() as u64;
                let tx_kbs = ((tx.saturating_sub(ptx) as f64 / 1024.0) / dt).round() as u64;
                Self::push(&mut self.net_rx_kbs, self.capacity, rx_kbs);
                Self::push(&mut self.net_tx_kbs, self.capacity, tx_kbs);
            } else {
                Self::push(&mut self.net_rx_kbs, self.capacity, 0);
                Self::push(&mut self.net_tx_kbs, self.capacity, 0);
            }
            self.prev_net_bytes = Some((rx, tx));
        }

        if let Some(g) = gpu_busy {
            Self::push(&mut self.gpu_pct, self.capacity, g.min(100));
        }
    }

    pub fn as_slices(&self) -> PerfSlices {
        PerfSlices {
            cpu: self.cpu_pct.iter().copied().collect(),
            mem: self.mem_pct.iter().copied().collect(),
            disk: self.disk_io_kbs.iter().copied().collect(),
            net_rx: self.net_rx_kbs.iter().copied().collect(),
            net_tx: self.net_tx_kbs.iter().copied().collect(),
            gpu: self.gpu_pct.iter().copied().collect(),
        }
    }
}

pub struct PerfSlices {
    pub cpu: Vec<u64>,
    pub mem: Vec<u64>,
    pub disk: Vec<u64>,
    pub net_rx: Vec<u64>,
    pub net_tx: Vec<u64>,
    pub gpu: Vec<u64>,
}

#[derive(Debug, Clone)]
pub struct CommandSpec {
    pub title: String,
    pub program: String,
    pub args: Vec<String>,
    pub needs_sudo: bool,
    pub interactive: bool,
    pub mutating: bool,
}

impl CommandSpec {
    pub fn captured(title: impl Into<String>, program: impl Into<String>, args: Vec<String>) -> Self {
        Self {
            title: title.into(),
            program: program.into(),
            args,
            needs_sudo: false,
            interactive: false,
            mutating: false,
        }
    }

    pub fn interactive(title: impl Into<String>, program: impl Into<String>, args: Vec<String>) -> Self {
        Self {
            title: title.into(),
            program: program.into(),
            args,
            needs_sudo: false,
            interactive: true,
            mutating: false,
        }
    }

    pub fn with_sudo(mut self) -> Self {
        self.needs_sudo = true;
        self
    }

    pub fn with_mutating(mut self) -> Self {
        self.mutating = true;
        self
    }

    pub fn display_cmdline(&self) -> String {
        let mut parts = Vec::new();
        if self.needs_sudo && !is_root_user() {
            parts.push("sudo".to_string());
        }
        parts.push(self.program.clone());
        for a in &self.args {
            if a.contains(' ') || a.is_empty() {
                parts.push(format!("'{}'", a.replace('\'', "'\\''")));
            } else {
                parts.push(a.clone());
            }
        }
        parts.join(" ")
    }
}

#[derive(Debug, Clone)]
pub struct CommandOutput {
    pub title: String,
    pub cmdline: String,
    pub exit_code: i32,
    pub duration: Duration,
    pub lines: Vec<String>,
}

pub fn is_root_user() -> bool {
    if let Ok(status) = fs::read_to_string("/proc/self/status") {
        for line in status.lines() {
            if let Some(rest) = line.strip_prefix("Uid:") {
                let parts: Vec<&str> = rest.split_whitespace().collect();
                if let Some(euid) = parts.get(1) {
                    return *euid == "0";
                }
            }
        }
    }
    false
}

enum ExecError {
    TimedOut,
    Cancelled,
    Spawn(std::io::Error),
}

fn read_pipe<R: Read + Send + 'static>(pipe: Option<R>) -> thread::JoinHandle<Vec<u8>> {
    thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(mut r) = pipe {
            let _ = r.read_to_end(&mut buf);
        }
        buf
    })
}

fn exec_with_timeout(mut cmd: Command, timeout: Duration) -> Result<Output, ExecError> {
    exec_with_timeout_cancel(&mut cmd, timeout, None)
}

fn exec_with_timeout_cancel(
    cmd: &mut Command,
    timeout: Duration,
    cancel: Option<&AtomicBool>,
) -> Result<Output, ExecError> {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = cmd.spawn().map_err(ExecError::Spawn)?;
    let out_handle = read_pipe(child.stdout.take());
    let err_handle = read_pipe(child.stderr.take());
    let deadline = Instant::now() + timeout;

    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let stdout = out_handle.join().unwrap_or_default();
                let stderr = err_handle.join().unwrap_or_default();
                return Ok(Output {
                    status,
                    stdout,
                    stderr,
                });
            }
            Ok(None) => {
                if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
                    let _ = child.kill();
                    let _ = child.wait();
                    drop(out_handle);
                    drop(err_handle);
                    return Err(ExecError::Cancelled);
                }
                let now = Instant::now();
                if now >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    // Detach reader threads so a backgrounded grandchild holding pipe FDs
                    // cannot block past the deadline.
                    drop(out_handle);
                    drop(err_handle);
                    return Err(ExecError::TimedOut);
                }
                let rem = deadline.saturating_duration_since(now);
                thread::sleep(rem.min(Duration::from_millis(5)));
            }
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                drop(out_handle);
                drop(err_handle);
                return Err(ExecError::Spawn(e));
            }
        }
    }
}

pub fn run_cmd_timeout(program: &str, args: &[&str], timeout: Duration) -> Option<Output> {
    let mut cmd = Command::new(program);
    cmd.args(args);
    exec_with_timeout(cmd, timeout).ok()
}

pub fn sudo_needs_password() -> bool {
    if is_root_user() {
        return false;
    }
    run_cmd_timeout("sudo", &["-n", "true"], Duration::from_secs(2))
        .map(|o| !o.status.success())
        .unwrap_or(true)
}

fn run_captured_internal(spec: &CommandSpec, cancel: Option<&AtomicBool>) -> CommandOutput {
    let start = Instant::now();
    let cmdline = spec.display_cmdline();
    let mut cmd = if spec.needs_sudo && !is_root_user() {
        let mut c = Command::new("sudo");
        c.arg(&spec.program);
        c.args(&spec.args);
        c
    } else {
        let mut c = Command::new(&spec.program);
        c.args(&spec.args);
        c
    };

    match exec_with_timeout_cancel(&mut cmd, Duration::from_secs(60), cancel) {
        Ok(out) => {
            let mut lines = Vec::new();
            let stdout = String::from_utf8_lossy(&out.stdout);
            let stderr = String::from_utf8_lossy(&out.stderr);
            for l in stdout.lines() {
                lines.push(l.to_string());
            }
            if !stderr.trim().is_empty() {
                if !lines.is_empty() {
                    lines.push(String::new());
                    lines.push("── stderr ──".to_string());
                }
                for l in stderr.lines() {
                    lines.push(l.to_string());
                }
            }
            if lines.is_empty() {
                lines.push("(no output)".to_string());
            }
            CommandOutput {
                title: spec.title.clone(),
                cmdline,
                exit_code: out.status.code().unwrap_or(-1),
                duration: start.elapsed(),
                lines,
            }
        }
        Err(ExecError::TimedOut) => CommandOutput {
            title: spec.title.clone(),
            cmdline,
            exit_code: 124,
            duration: start.elapsed(),
            lines: vec!["Command timed out after 60s and was terminated.".to_string()],
        },
        Err(ExecError::Cancelled) => CommandOutput {
            title: spec.title.clone(),
            cmdline,
            exit_code: 130,
            duration: start.elapsed(),
            lines: vec!["Command cancelled by user (Esc / Ctrl+C).".to_string()],
        },
        Err(ExecError::Spawn(err)) => CommandOutput {
            title: spec.title.clone(),
            cmdline,
            exit_code: 127,
            duration: start.elapsed(),
            lines: vec![format!("Failed to execute '{}': {}", spec.program, err)],
        },
    }
}

#[cfg(test)]
pub fn run_captured(spec: &CommandSpec) -> CommandOutput {
    run_captured_internal(spec, None)
}

pub struct RunningCommand {
    pub spec: CommandSpec,
    pub started: Instant,
    cancel: Arc<AtomicBool>,
    rx: mpsc::Receiver<CommandOutput>,
}

impl RunningCommand {
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    pub fn try_recv(&self) -> Option<CommandOutput> {
        self.rx.try_recv().ok()
    }
}

pub fn spawn_captured(spec: &CommandSpec) -> RunningCommand {
    let spec_clone = spec.clone();
    let cancel = Arc::new(AtomicBool::new(false));
    let cancel_thread = Arc::clone(&cancel);
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let out = run_captured_internal(&spec_clone, Some(&cancel_thread));
        let _ = tx.send(out);
    });
    RunningCommand {
        spec: spec.clone(),
        started: Instant::now(),
        cancel,
        rx,
    }
}

pub fn which(bin: &str) -> Option<String> {
    if bin.contains('/') {
        let p = Path::new(bin);
        if p.is_file() {
            return Some(bin.to_string());
        }
        return None;
    }
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join(bin);
        if candidate.is_file()
            && let Ok(meta) = fs::metadata(&candidate)
            && meta.mode() & 0o111 != 0
        {
            return Some(candidate.to_string_lossy().into_owned());
        }
    }
    None
}

pub fn resolve_tool(installed_paths: &[&str], repo_rel: &str, fallback_bin: &str) -> String {
    for p in installed_paths {
        if Path::new(p).is_file() {
            return (*p).to_string();
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        for base in [cwd.as_path(), cwd.parent().unwrap_or(cwd.as_path())] {
            let cand = base.join(repo_rel);
            if cand.is_file() {
                return cand.to_string_lossy().into_owned();
            }
        }
    }
    which(fallback_bin).unwrap_or_else(|| installed_paths.first().copied().unwrap_or(fallback_bin).to_string())
}

pub fn resolve_role_packages_file(role: &str) -> Option<PathBuf> {
    let sys = PathBuf::from(format!("/usr/share/omarchy/install/server/roles/{}.packages", role));
    if sys.is_file() {
        return Some(sys);
    }
    if let Ok(cwd) = std::env::current_dir() {
        for base in [cwd.as_path(), cwd.parent().unwrap_or(cwd.as_path())] {
            let cand = base.join(format!("install/server/roles/{}.packages", role));
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    None
}

pub fn read_role_packages(role: &str) -> Vec<String> {
    let Some(path) = resolve_role_packages_file(role) else {
        return Vec::new();
    };
    fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .map(|l| l.split('#').next().unwrap_or("").trim().to_string())
        .filter(|l| !l.is_empty())
        .collect()
}

pub fn probe_host() -> HostSnapshot {
    thread::scope(|s| {
        let h_failed = s.spawn(probe_failed_units);
        let h_units = s.spawn(probe_units_and_services);
        let h_slices = s.spawn(probe_slices);
        let h_ipv4 = s.spawn(probe_ipv4_addrs);
        let h_tailscale = s.spawn(probe_tailscale_state);
        let h_disks = s.spawn(probe_disks);
        let h_tmux = s.spawn(probe_tmux_sessions);

        let hostname = fs::read_to_string("/proc/sys/kernel/hostname")
            .map(|s| s.trim().to_string())
            .unwrap_or_else(|_| "unknown".to_string());
        let kernel = fs::read_to_string("/proc/sys/kernel/osrelease")
            .map(|s| s.trim().to_string())
            .unwrap_or_else(|_| "unknown".to_string());
        let edition = fs::read_to_string("/etc/omarchy-edition")
            .map(|s| s.trim().to_string())
            .unwrap_or_else(|_| "server (local)".to_string());
        let uptime_sec = read_uptime_sec().unwrap_or(0);
        let (load_1, load_5, load_15) = read_loadavg();

        let cpu_cores = thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(1);
        let (mem_total_mib, mem_avail_mib) = read_meminfo();
        let mem_used_mib = mem_total_mib.saturating_sub(mem_avail_mib);
        let (zram_total_mib, zram_used_mib) = read_zram_mib();

        let roles = read_server_roles();
        let (maintenance_state, reboot_required) = read_maintenance_state();
        let boot_check_ok = Path::new("/run/omarchy/boot-check-reconciled").is_file();

        let egress_socket_up = Path::new("/run/omarchy-egress/gateway.sock").exists();
        let (egress_mode, egress_remote_url) = read_egress_config();

        let gpus = probe_gpus();
        let lockdown_nodes = probe_lockdown_nodes();
        let agents = probe_agents();
        let agent_accounts_mode = fs::metadata("/data/agent-accounts")
            .ok()
            .map(|m| format!("{:04o}", m.mode() & 0o7777));
        let workspaces = list_dir_names("/data/workspaces");
        let home_local_bin = std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/bin"));
        let local_ai_installed = which("omarchy-local-ai").is_some()
            || which("gufo").is_some()
            || Path::new("/data/local-ai/omarchy-local-ai/bin/omarchy-local-ai").is_file()
            || Path::new("/data/local-ai/gufo/build/release/gufo").is_file()
            || Path::new("/usr/local/bin/omarchy-local-ai").is_file()
            || Path::new("/usr/local/bin/gufo").is_file()
            || home_local_bin
                .as_ref()
                .is_some_and(|d| d.join("omarchy-local-ai").is_file() || d.join("gufo").is_file());
        let local_ai_models = list_dir_names("/data/models");
        let local_ai_routes_up = Path::new("/run/omarchy-ai/routes.json").is_file();
        let pkg_count = probe_pkg_count();
        let tpm_present = Path::new("/dev/tpmrm0").exists() || Path::new("/dev/tpm0").exists();
        let secure_boot = probe_secure_boot();
        let mise_tools = probe_mise_tools();
        let default_agent = probe_default_agent();
        let cpu_governor = fs::read_to_string("/sys/devices/system/cpu/cpu0/cpufreq/scaling_governor")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let timezone = probe_timezone();
        let dns_summary = probe_dns_summary();
        let sudo_nopasswd = probe_sudo_nopasswd();
        let current_shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/bash".into());
        let restic_installed = which("restic").is_some();

        let failed_units = h_failed.join().unwrap_or(0);
        let (running_services, services) = h_units.join().unwrap_or_else(|_| (0, default_services()));
        let slices = h_slices.join().unwrap_or_default();
        let ipv4_addrs = h_ipv4.join().unwrap_or_default();
        let tailscale_state = h_tailscale.join().unwrap_or_else(|_| "unknown".to_string());
        let disks = h_disks.join().unwrap_or_default();
        let tmux_sessions = h_tmux.join().unwrap_or_default();

        HostSnapshot {
            hostname,
            kernel,
            edition,
            uptime_sec,
            load_1,
            load_5,
            load_15,
            cpu_cores,
            mem_total_mib,
            mem_used_mib,
            mem_avail_mib,
            zram_total_mib,
            zram_used_mib,
            roles,
            maintenance_state,
            reboot_required,
            boot_check_ok,
            egress_socket_up,
            egress_mode,
            egress_remote_url,
            failed_units,
            running_services,
            ipv4_addrs,
            tailscale_state,
            disks,
            gpus,
            lockdown_nodes,
            agents,
            agent_accounts_mode,
            workspaces,
            local_ai_installed,
            local_ai_models,
            local_ai_routes_up,
            slices,
            services,
            pkg_count,
            tpm_present,
            secure_boot,
            is_root: is_root_user(),
            mise_tools,
            default_agent,
            tmux_sessions,
            cpu_governor,
            timezone,
            dns_summary,
            sudo_nopasswd,
            current_shell,
            restic_installed,
        }
    })
}

fn read_uptime_sec() -> Option<u64> {
    fs::read_to_string("/proc/uptime")
        .ok()
        .and_then(|s| s.split_whitespace().next().and_then(|v| v.parse::<f64>().ok()))
        .map(|v| v as u64)
}

fn read_loadavg() -> (String, String, String) {
    fs::read_to_string("/proc/loadavg")
        .ok()
        .map(|s| {
            let p: Vec<&str> = s.split_whitespace().collect();
            (
                p.first().copied().unwrap_or("0.00").to_string(),
                p.get(1).copied().unwrap_or("0.00").to_string(),
                p.get(2).copied().unwrap_or("0.00").to_string(),
            )
        })
        .unwrap_or_else(|| ("?".into(), "?".into(), "?".into()))
}

pub fn read_server_roles() -> Vec<String> {
    if let Ok(raw) = fs::read_to_string("/etc/omarchy-server-roles") {
        let roles: Vec<String> = raw
            .split([',', '\n', ' '])
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from)
            .collect();
        if !roles.is_empty() {
            return roles;
        }
    }
    vec!["server-base".to_string(), "agent-worker".to_string()]
}

fn read_meminfo() -> (u64, u64) {
    let mut total = 0u64;
    let mut avail = 0u64;
    if let Ok(txt) = fs::read_to_string("/proc/meminfo") {
        for line in txt.lines() {
            if let Some(rest) = line.strip_prefix("MemTotal:") {
                if let Some(v) = rest.split_whitespace().next().and_then(|n| n.parse::<u64>().ok()) {
                    total = v / 1024;
                }
            } else if let Some(rest) = line.strip_prefix("MemAvailable:")
                && let Some(v) = rest.split_whitespace().next().and_then(|n| n.parse::<u64>().ok())
            {
                avail = v / 1024;
            }
        }
    }
    (total, avail)
}

fn read_zram_mib() -> (u64, u64) {
    let mut total_kib = 0u64;
    let mut used_kib = 0u64;
    if let Ok(txt) = fs::read_to_string("/proc/swaps") {
        for line in txt.lines().skip(1) {
            let cols: Vec<&str> = line.split_whitespace().collect();
            if cols.len() >= 4 && cols[0].contains("zram") {
                total_kib += cols[2].parse::<u64>().unwrap_or(0);
                used_kib += cols[3].parse::<u64>().unwrap_or(0);
            }
        }
    }
    (total_kib / 1024, used_kib / 1024)
}

#[derive(Deserialize)]
struct MaintJson {
    #[serde(default = "default_normal")]
    state: String,
    #[serde(default)]
    reboot_required: bool,
}

fn default_normal() -> String {
    "normal".to_string()
}

fn read_maintenance_state() -> (String, bool) {
    let p = Path::new("/var/lib/omarchy/state/maintenance/state.json");
    if let Ok(txt) = fs::read_to_string(p) {
        if let Ok(parsed) = serde_json::from_str::<MaintJson>(&txt) {
            return (parsed.state, parsed.reboot_required);
        }
        return ("unknown".to_string(), false);
    }
    ("normal".to_string(), false)
}

fn read_egress_config() -> (String, Option<String>) {
    let env_path = Path::new("/etc/omarchy-egress/worker.env");
    if let Ok(txt) = fs::read_to_string(env_path) {
        let mut url = None;
        for line in txt.lines() {
            let trimmed = line.trim();
            if let Some(val) = trimmed.strip_prefix("OMARCHY_EGRESS_REMOTE_AI_URL=") {
                url = Some(val.trim_matches('"').to_string());
            }
        }
        return ("remote-worker".to_string(), url);
    }
    ("local-router".to_string(), None)
}

const TRACKED_SERVICES: [(&str, &str); 7] = [
    ("sshd.service", "OpenSSH Daemon"),
    ("nftables.service", "nftables Firewall"),
    ("tailscaled.service", "Tailscale Mesh"),
    ("omarchy-egress-caddy.service", "Egress Caddy Broker"),
    ("systemd-oomd.service", "OOM Daemon"),
    ("docker.socket", "Docker Socket"),
    ("qemu-guest-agent.service", "QEMU Guest Agent"),
];

fn default_services() -> Vec<ServiceInfo> {
    TRACKED_SERVICES
        .iter()
        .map(|&(unit, label)| ServiceInfo {
            unit,
            label,
            active: "inactive".to_string(),
            sub: "dead".to_string(),
        })
        .collect()
}

fn probe_failed_units() -> usize {
    run_cmd_timeout(
        "systemctl",
        &["--failed", "--no-legend", "--no-pager", "--plain"],
        Duration::from_millis(1500),
    )
    .filter(|o| o.status.success())
    .map(|o| {
        String::from_utf8_lossy(&o.stdout)
            .lines()
            .filter(|l| !l.trim().is_empty())
            .count()
    })
    .unwrap_or(0)
}

fn probe_units_and_services() -> (usize, Vec<ServiceInfo>) {
    let Some(out) = run_cmd_timeout(
        "systemctl",
        &[
            "list-units",
            "--type=service,socket",
            "--all",
            "--no-legend",
            "--no-pager",
            "--plain",
        ],
        Duration::from_millis(1500),
    ) else {
        return (0, default_services());
    };
    if !out.status.success() {
        return (0, default_services());
    }

    let text = String::from_utf8_lossy(&out.stdout);
    let mut running = 0usize;
    let mut states: HashMap<String, (String, String)> = HashMap::new();
    for line in text.lines() {
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() >= 4 {
            let unit = cols[0];
            let active = cols[2];
            let sub = cols[3];
            if unit.ends_with(".service") && sub == "running" {
                running += 1;
            }
            states.insert(unit.to_string(), (active.to_string(), sub.to_string()));
        }
    }

    let services = TRACKED_SERVICES
        .iter()
        .map(|&(unit, label)| {
            let (active, sub) = states
                .get(unit)
                .cloned()
                .unwrap_or_else(|| ("inactive".to_string(), "dead".to_string()));
            ServiceInfo {
                unit,
                label,
                active,
                sub,
            }
        })
        .collect();

    (running, services)
}

fn probe_ipv4_addrs() -> Vec<String> {
    let Some(out) = run_cmd_timeout(
        "ip",
        &["-br", "-4", "addr", "show", "scope", "global"],
        Duration::from_millis(1500),
    ) else {
        return Vec::new();
    };
    if !out.status.success() {
        return Vec::new();
    }
    let mut addrs = Vec::new();
    for line in String::from_utf8_lossy(&out.stdout).lines() {
        let cols: Vec<&str> = line.split_whitespace().collect();
        for col in cols.iter().skip(2) {
            if let Some((ip_str, _prefix)) = col.split_once('/')
                && ip_str.parse::<std::net::Ipv4Addr>().is_ok()
            {
                addrs.push(ip_str.to_string());
            }
        }
    }
    addrs
}

fn probe_tailscale_state() -> String {
    if which("tailscale").is_none() {
        return "not installed".to_string();
    }
    match run_cmd_timeout("tailscale", &["ip", "-4"], Duration::from_millis(1200)) {
        Some(o) if o.status.success() => {
            let ip = String::from_utf8_lossy(&o.stdout)
                .lines()
                .next()
                .unwrap_or("")
                .trim()
                .to_string();
            if ip.is_empty() {
                "disconnected".to_string()
            } else {
                format!("connected ({})", ip)
            }
        }
        None => "timeout".to_string(),
        _ => "inactive / logged out".to_string(),
    }
}

fn probe_disks() -> Vec<DiskStat> {
    let targets: Vec<&str> = ["/", "/data", "/boot"]
        .into_iter()
        .filter(|m| Path::new(m).exists())
        .collect();
    if targets.is_empty() {
        return Vec::new();
    }
    let mut args = vec!["-B1", "--output=target,fstype,size,used,pcent"];
    args.extend_from_slice(&targets);
    let Some(o) = run_cmd_timeout("df", &args, Duration::from_millis(1500)) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let txt = String::from_utf8_lossy(&o.stdout);
    let gib = 1024.0 * 1024.0 * 1024.0;
    for line in txt.lines().skip(1) {
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() >= 5 {
            let mount = cols[0].to_string();
            let fstype = cols[1].to_string();
            let total_b = cols[2].parse::<u64>().unwrap_or(0);
            let used_b = cols[3].parse::<u64>().unwrap_or(0);
            let pct = cols[4].trim_end_matches('%').parse::<u16>().unwrap_or(0);
            out.push(DiskStat {
                mount,
                fstype,
                total_gib: total_b as f64 / gib,
                used_gib: used_b as f64 / gib,
                pct,
            });
        }
    }
    out
}

fn read_sysfs_u64(path: &Path) -> Option<u64> {
    fs::read_to_string(path).ok().and_then(|s| s.trim().parse::<u64>().ok())
}

/// Compute effective `(used_mib, total_mib)` for DRM GPUs, combining dedicated VRAM carveout and
/// unlocked GTT on unified-memory AMD APUs (`gtt_total > 2 * vram_total`).
pub fn effective_amd_gpu_mem_mib(
    vram_used_bytes: Option<u64>,
    vram_total_bytes: Option<u64>,
    gtt_used_bytes: Option<u64>,
    gtt_total_bytes: Option<u64>,
) -> (Option<u64>, Option<u64>) {
    const MIB: u64 = 1024 * 1024;
    if let (Some(vt), Some(gt)) = (vram_total_bytes, gtt_total_bytes)
        && gt > vt.saturating_mul(2)
    {
        let total_mib = (vt.saturating_add(gt)) / MIB;
        let used_mib = match (vram_used_bytes, gtt_used_bytes) {
            (Some(vu), Some(gu)) => Some((vu.saturating_add(gu)) / MIB),
            (Some(vu), None) => Some(vu / MIB),
            (None, Some(gu)) => Some(gu / MIB),
            (None, None) => None,
        };
        return (used_mib, Some(total_mib));
    }
    (vram_used_bytes.map(|b| b / MIB), vram_total_bytes.map(|b| b / MIB))
}

fn read_drm_gpu_mem_mib(dev: &Path, is_amd: bool) -> (Option<u64>, Option<u64>) {
    let vram_used = read_sysfs_u64(&dev.join("mem_info_vram_used"));
    let vram_total = read_sysfs_u64(&dev.join("mem_info_vram_total"));
    if is_amd {
        let gtt_used = read_sysfs_u64(&dev.join("mem_info_gtt_used"));
        let gtt_total = read_sysfs_u64(&dev.join("mem_info_gtt_total"));
        return effective_amd_gpu_mem_mib(vram_used, vram_total, gtt_used, gtt_total);
    }
    (
        vram_used.map(|b| b / (1024 * 1024)),
        vram_total.map(|b| b / (1024 * 1024)),
    )
}

fn probe_gpus() -> Vec<GpuInfo> {
    let mut gpus = Vec::new();
    if let Ok(entries) = fs::read_dir("/sys/class/drm") {
        let mut cards: Vec<String> = entries
            .flatten()
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|name| name.starts_with("card") && !name.contains('-'))
            .collect();
        cards.sort();
        for card in cards {
            let dev = PathBuf::from("/sys/class/drm").join(&card).join("device");
            let vendor_hex = fs::read_to_string(dev.join("vendor"))
                .unwrap_or_default()
                .trim()
                .to_lowercase();
            let is_amd = vendor_hex == "0x1002";
            let vendor = match vendor_hex.as_str() {
                "0x1002" => "AMD".to_string(),
                "0x10de" => "NVIDIA".to_string(),
                "0x8086" => "Intel".to_string(),
                "0x1af4" => "VirtIO GPU".to_string(),
                "" => continue,
                other => format!("PCI {}", other),
            };
            let busy_pct = read_sysfs_u64(&dev.join("gpu_busy_percent"));
            let (vram_used_mib, vram_total_mib) = read_drm_gpu_mem_mib(&dev, is_amd);
            gpus.push(GpuInfo {
                card,
                vendor,
                busy_pct,
                vram_used_mib,
                vram_total_mib,
            });
        }
    }
    if gpus.is_empty()
        && which("nvidia-smi").is_some()
        && let Some(o) = run_cmd_timeout(
            "nvidia-smi",
            &[
                "--query-gpu=name,utilization.gpu,memory.used,memory.total",
                "--format=csv,noheader,nounits",
            ],
            Duration::from_millis(1200),
        )
        && o.status.success()
    {
        for (idx, line) in String::from_utf8_lossy(&o.stdout).lines().enumerate() {
            let cols: Vec<&str> = line.split(',').map(str::trim).collect();
            if cols.len() >= 4 {
                gpus.push(GpuInfo {
                    card: format!("gpu{}", idx),
                    vendor: cols[0].to_string(),
                    busy_pct: cols[1].parse().ok(),
                    vram_used_mib: cols[2].parse().ok(),
                    vram_total_mib: cols[3].parse().ok(),
                });
            }
        }
    }
    gpus
}

fn probe_lockdown_nodes() -> Vec<DeviceNodeInfo> {
    let mut paths = vec![
        "/dev/kvm".to_string(),
        "/dev/vhost-net".to_string(),
        "/dev/vhost-vsock".to_string(),
        "/dev/vsock".to_string(),
        "/dev/kfd".to_string(),
    ];
    if let Ok(rd) = fs::read_dir("/dev/dri") {
        let mut renders: Vec<String> = rd
            .flatten()
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|n| n.starts_with("renderD"))
            .map(|n| format!("/dev/dri/{}", n))
            .collect();
        renders.sort();
        paths.extend(renders);
    }
    if let Ok(rd) = fs::read_dir("/dev/accel") {
        let mut accels: Vec<String> = rd
            .flatten()
            .filter_map(|e| e.file_name().into_string().ok())
            .map(|n| format!("/dev/accel/{}", n))
            .collect();
        accels.sort();
        paths.extend(accels);
    }

    paths
        .into_iter()
        .map(|path| match fs::metadata(&path) {
            Ok(meta) => {
                let perm = meta.mode() & 0o7777;
                let ok = (perm & 0o7007) == 0 && perm == 0o0660 && meta.uid() == 0;
                DeviceNodeInfo {
                    path,
                    exists: true,
                    mode_octal: format!("{:04o}", perm),
                    ok,
                }
            }
            Err(_) => DeviceNodeInfo {
                path,
                exists: false,
                mode_octal: "absent".to_string(),
                ok: true,
            },
        })
        .collect()
}

fn probe_agents() -> Vec<AgentToolInfo> {
    let names = [
        "claude",
        "codex",
        "opencode",
        "herdr-core",
        "pi",
        "omp",
        "crush",
        "grok",
        "copilot",
        "hermes",
        "openclaw",
    ];
    names
        .iter()
        .map(|&name| {
            let path = which(name);
            AgentToolInfo {
                name,
                installed: path.is_some(),
                path,
            }
        })
        .collect()
}

fn list_dir_names(dir: &str) -> Vec<String> {
    let Ok(rd) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut names: Vec<String> = rd
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| !n.starts_with('.'))
        .collect();
    names.sort();
    names
}

fn format_bytes_opt(raw: &str) -> String {
    if raw.is_empty() || raw == "[not set]" || raw == "infinity" || raw == "18446744073709551615" {
        return "—".to_string();
    }
    if let Ok(b) = raw.parse::<u64>() {
        let gib = b as f64 / (1024.0 * 1024.0 * 1024.0);
        if gib >= 1.0 {
            return format!("{:.1} GiB", gib);
        }
        let mib = b as f64 / (1024.0 * 1024.0);
        return format!("{:.0} MiB", mib);
    }
    raw.to_string()
}

pub fn format_cpu_quota(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed == "infinity" || trimmed == "[not set]" {
        return "—".to_string();
    }
    let mut total_secs = 0.0f64;
    let mut parsed_any = false;
    for tok in trimmed.split_whitespace() {
        if let Some(v) = tok.strip_suffix("min")
            && let Ok(n) = v.parse::<f64>()
        {
            total_secs += n * 60.0;
            parsed_any = true;
        } else if let Some(v) = tok.strip_suffix("ms")
            && let Ok(n) = v.parse::<f64>()
        {
            total_secs += n / 1000.0;
            parsed_any = true;
        } else if let Some(v) = tok.strip_suffix("us")
            && let Ok(n) = v.parse::<f64>()
        {
            total_secs += n / 1_000_000.0;
            parsed_any = true;
        } else if let Some(v) = tok.strip_suffix('s')
            && let Ok(n) = v.parse::<f64>()
        {
            total_secs += n;
            parsed_any = true;
        } else {
            return trimmed.to_string();
        }
    }
    if parsed_any {
        format!("{}%", (total_secs * 100.0).round() as u64)
    } else {
        trimmed.to_string()
    }
}

fn probe_slices() -> Vec<SliceStat> {
    let names = [
        "omarchy.slice",
        "omarchy-inference.slice",
        "omarchy-agents.slice",
        "omarchy-agents-jobs.slice",
    ];
    let mut by_id: HashMap<String, SliceStat> = HashMap::new();
    if let Some(o) = run_cmd_timeout(
        "systemctl",
        &[
            "show",
            "omarchy.slice",
            "omarchy-inference.slice",
            "omarchy-agents.slice",
            "omarchy-agents-jobs.slice",
            "-p",
            "Id",
            "-p",
            "ActiveState",
            "-p",
            "MemoryCurrent",
            "-p",
            "MemoryHigh",
            "-p",
            "MemoryMax",
            "-p",
            "CPUQuotaPerSecUSec",
        ],
        Duration::from_millis(1500),
    ) && o.status.success()
    {
        let txt = String::from_utf8_lossy(&o.stdout);
        for block in txt.split("\n\n") {
            if block.trim().is_empty() {
                continue;
            }
            let mut id = String::new();
            let mut active_state = "inactive".to_string();
            let mut mem_cur = "—".to_string();
            let mut mem_high = "—".to_string();
            let mut mem_max = "—".to_string();
            let mut cpu_quota = "—".to_string();
            for line in block.lines() {
                if let Some((k, v)) = line.split_once('=') {
                    match k {
                        "Id" => id = v.trim().to_string(),
                        "ActiveState" => active_state = v.trim().to_string(),
                        "MemoryCurrent" => mem_cur = format_bytes_opt(v.trim()),
                        "MemoryHigh" => mem_high = format_bytes_opt(v.trim()),
                        "MemoryMax" => mem_max = format_bytes_opt(v.trim()),
                        "CPUQuotaPerSecUSec" => cpu_quota = format_cpu_quota(v),
                        _ => {}
                    }
                }
            }
            if !id.is_empty() {
                by_id.insert(
                    id.clone(),
                    SliceStat {
                        name: id,
                        memory_current: mem_cur,
                        memory_high: mem_high,
                        memory_max: mem_max,
                        cpu_quota,
                        active_state,
                    },
                );
            }
        }
    }

    names
        .iter()
        .map(|&name| {
            by_id.remove(name).unwrap_or_else(|| SliceStat {
                name: name.to_string(),
                memory_current: "—".to_string(),
                memory_high: "—".to_string(),
                memory_max: "—".to_string(),
                cpu_quota: "—".to_string(),
                active_state: "inactive".to_string(),
            })
        })
        .collect()
}

fn probe_pkg_count() -> Option<usize> {
    let rd = fs::read_dir("/var/lib/pacman/local").ok()?;
    Some(
        rd.flatten()
            .filter(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false))
            .count(),
    )
}

fn probe_secure_boot() -> String {
    let p = Path::new("/sys/firmware/efi/efivars/SecureBoot-8be4df61-93ca-11d2-aa0d-00e098032b8c");
    if let Ok(bytes) = fs::read(p)
        && let Some(&last) = bytes.last()
    {
        return if last == 1 {
            "Enabled".to_string()
        } else {
            "Disabled".to_string()
        };
    }
    if Path::new("/sys/firmware/efi").is_dir() {
        "UEFI (status unavailable)".to_string()
    } else {
        "BIOS / Legacy".to_string()
    }
}

fn probe_mise_tools() -> Vec<String> {
    let Some(home) = std::env::var_os("HOME") else {
        return Vec::new();
    };
    let dir = PathBuf::from(home).join(".local/share/mise/installs");
    let Ok(rd) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut names: Vec<String> = rd
        .flatten()
        .filter(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false))
        .filter_map(|e| e.file_name().into_string().ok())
        .collect();
    names.sort();
    names
}

pub fn probe_default_agent() -> Option<String> {
    let home = std::env::var_os("HOME")?;
    let p = PathBuf::from(home).join(".config/omarchy/default-agent");
    fs::read_to_string(p)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn probe_tmux_sessions() -> Vec<String> {
    if which("tmux").is_none() {
        return Vec::new();
    }
    let Some(o) = run_cmd_timeout(
        "tmux",
        &["list-sessions", "-F", "#{session_name} (#{session_windows}w)"],
        Duration::from_millis(1000),
    ) else {
        return Vec::new();
    };
    if !o.status.success() {
        return Vec::new();
    }
    String::from_utf8_lossy(&o.stdout)
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(String::from)
        .collect()
}

fn probe_timezone() -> String {
    if let Ok(target) = fs::read_link("/etc/localtime") {
        let s = target.to_string_lossy();
        if let Some((_, tz)) = s.split_once("zoneinfo/") {
            return tz.to_string();
        }
    }
    fs::read_to_string("/etc/timezone")
        .map(|s| s.trim().to_string())
        .unwrap_or_else(|_| "UTC".to_string())
}

fn probe_dns_summary() -> String {
    let dropin = Path::new("/etc/systemd/resolved.conf.d/20-nomarchy-dns.conf");
    if let Ok(txt) = fs::read_to_string(dropin) {
        for line in txt.lines() {
            if let Some(val) = line.trim().strip_prefix("DNS=")
                && !val.trim().is_empty()
            {
                return val.trim().to_string();
            }
        }
    }
    if Path::new("/run/systemd/resolve/stub-resolv.conf").exists() {
        "systemd-resolved (DHCP)".to_string()
    } else {
        "/etc/resolv.conf".to_string()
    }
}

fn probe_sudo_nopasswd_impl(sudoers_path: &Path, sudo_bin: &str) -> Option<bool> {
    if let Ok(txt) = fs::read_to_string(sudoers_path) {
        return Some(txt.contains("NOPASSWD"));
    }
    let out = run_cmd_timeout(sudo_bin, &["-n", "true"], Duration::from_millis(500))?;
    Some(out.status.success())
}

fn probe_sudo_nopasswd() -> Option<bool> {
    probe_sudo_nopasswd_impl(Path::new("/etc/sudoers.d/10-wheel"), "sudo")
}

type ProcStatSample = ((u64, u64), Vec<(u64, u64)>);

fn read_proc_stat() -> Option<ProcStatSample> {
    let txt = fs::read_to_string("/proc/stat").ok()?;
    let mut agg = None;
    let mut cores = Vec::new();
    for line in txt.lines() {
        if let Some(rest) = line.strip_prefix("cpu ") {
            let nums: Vec<u64> = rest
                .split_whitespace()
                .filter_map(|s| s.parse().ok())
                .collect();
            if nums.len() >= 4 {
                let idle = nums[3] + nums.get(4).copied().unwrap_or(0);
                let total: u64 = nums.iter().sum();
                agg = Some((idle, total));
            }
        } else if line.starts_with("cpu") {
            let mut parts = line.split_whitespace();
            let _name = parts.next();
            let nums: Vec<u64> = parts.filter_map(|s| s.parse().ok()).collect();
            if nums.len() >= 4 {
                let idle = nums[3] + nums.get(4).copied().unwrap_or(0);
                let total: u64 = nums.iter().sum();
                cores.push((idle, total));
            }
        }
    }
    Some((agg?, cores))
}

fn read_disk_sectors() -> Option<u64> {
    let txt = fs::read_to_string("/proc/diskstats").ok()?;
    let mut sectors = 0u64;
    for line in txt.lines() {
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() >= 10 {
            let dev = cols[2];
            // Only count whole block devices (sda, vda, nvme0n1), avoid double-counting partitions or loops
            let is_whole = ((dev.starts_with("sd") || dev.starts_with("vd"))
                && !dev.chars().last().unwrap_or('0').is_ascii_digit())
                || (dev.starts_with("nvme") && !dev.contains('p'));
            if is_whole {
                let r = cols[5].parse::<u64>().unwrap_or(0);
                let w = cols[9].parse::<u64>().unwrap_or(0);
                sectors = sectors.saturating_add(r).saturating_add(w);
            }
        }
    }
    Some(sectors)
}

fn read_net_bytes() -> Option<(u64, u64)> {
    let txt = fs::read_to_string("/proc/net/dev").ok()?;
    let mut rx = 0u64;
    let mut tx = 0u64;
    for line in txt.lines().skip(2) {
        if let Some((iface, rest)) = line.split_once(':') {
            let iface = iface.trim();
            if iface == "lo" {
                continue;
            }
            let cols: Vec<&str> = rest.split_whitespace().collect();
            if cols.len() >= 9 {
                rx = rx.saturating_add(cols[0].parse::<u64>().unwrap_or(0));
                tx = tx.saturating_add(cols[8].parse::<u64>().unwrap_or(0));
            }
        }
    }
    Some((rx, tx))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn unique_tmp_file(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        std::env::temp_dir().join(format!(
            "nomarchy-{}-{}-{}.tmp",
            tag,
            std::process::id(),
            nanos
        ))
    }

    #[test]
    fn probe_sudo_nopasswd_reads_file_and_falls_back_cleanly() {
        let p_nopw = unique_tmp_file("sudo-nopw");
        fs::write(&p_nopw, "%wheel ALL=(ALL:ALL) NOPASSWD: ALL\n").unwrap();
        assert_eq!(probe_sudo_nopasswd_impl(&p_nopw, "false"), Some(true));
        let _ = fs::remove_file(&p_nopw);

        let p_pw = unique_tmp_file("sudo-pw");
        fs::write(&p_pw, "%wheel ALL=(ALL:ALL) ALL\n").unwrap();
        assert_eq!(probe_sudo_nopasswd_impl(&p_pw, "true"), Some(false));
        let _ = fs::remove_file(&p_pw);

        let missing = unique_tmp_file("sudo-missing");
        assert_eq!(probe_sudo_nopasswd_impl(&missing, "true"), Some(true));
        assert_eq!(probe_sudo_nopasswd_impl(&missing, "false"), Some(false));
        assert_eq!(
            probe_sudo_nopasswd_impl(&missing, "/nonexistent-nomarchy-sudo-bin"),
            None
        );
    }

    #[test]
    fn effective_amd_gpu_mem_handles_unified_apu_and_discrete() {
        const MIB: u64 = 1024 * 1024;
        // Strix Halo unified APU: 1 GiB carveout + 109 GiB GTT -> 112640 MiB combined pool
        assert_eq!(
            effective_amd_gpu_mem_mib(
                Some(168 * MIB),
                Some(1024 * MIB),
                Some(49564 * MIB),
                Some(111616 * MIB),
            ),
            (Some(49732), Some(112640))
        );
        // Discrete GPU (e.g. 24 GiB VRAM, 32 GiB GTT <= 2 * VRAM): reports dedicated VRAM only
        assert_eq!(
            effective_amd_gpu_mem_mib(
                Some(4096 * MIB),
                Some(24576 * MIB),
                Some(128 * MIB),
                Some(32768 * MIB),
            ),
            (Some(4096), Some(24576))
        );
        // Missing sysfs values
        assert_eq!(effective_amd_gpu_mem_mib(None, None, None, None), (None, None));
    }
}
