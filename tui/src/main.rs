mod actions;
mod app;
mod menu;
mod system;
mod theme;
mod ui;

use app::{App, ViewMode};
use crossterm::event::{self, Event, KeyEventKind};
use crossterm::execute;
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use serde::Serialize;
use std::io::{self, IsTerminal, Stdout};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use system::{
    CommandSpec, DoctorStatus, HostSnapshot, is_root_user, probe_host, run_doctor, spawn_captured,
    sudo_needs_password,
};

const VERSION: &str = env!("CARGO_PKG_VERSION");
const SKILLS_MD: &str = include_str!("../../skills.md");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HelperKind {
    Worktree,
    Sandbox,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct CliArgs {
    demo: bool,
    read_only: bool,
    ascii: bool,
    start_perf: bool,
    theme: Option<theme::ThemeId>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum CommandMode {
    Tui(CliArgs),
    Status { json: bool, demo: bool },
    Doctor { json: bool, demo: bool },
    Actions { json: bool },
    Skill,
    ExecHelper { helper: HelperKind, args: Vec<String> },
}

fn help_text() -> String {
    format!(
        "nomarchy {} — Headless Server Management TUI & CLI for Nomarchy\n  \
         Independent headless Arch Linux server OS (unofficial; not affiliated with Omarchy)\n\n\
         Usage:\n  \
         nomarchy [tui options]\n  \
         nomarchy <subcommand> [options]\n\n\
         Interactive TUI Options:\n  \
         --perf            Open directly in Live Performance Graphs view\n  \
         --theme <slug>    Start with theme (tokyo-night, catppuccin-mocha, gruvbox-dark,\n  \
                           nord, kanagawa, everforest, rose-pine, matte-black)\n  \
         --ascii           Use ASCII-only borders/bars (for serial consoles)\n  \
         --read-only       Block all mutating commands (safe inspection mode)\n  \
         --demo            Use simulated host telemetry (for preview/testing)\n\n\
         CLI & Agent Subcommands (Non-Interactive / Zero TTY):\n  \
         status [--json] [--demo]   Print host summary or nomarchy-host/1 JSON\n  \
         --json [--demo]            Alias for: nomarchy status --json\n  \
         doctor [--json] [--demo]   Run security/lockdown/storage audit (exit 0/1)\n  \
         actions [--json]           List all 79 actions (nomarchy-actions/1 JSON)\n  \
         skill | --skill            Print embedded skills.md for AI agents\n  \
         worktree <args...>         Manage /data/workspaces worktrees (omarchy-worktree)\n  \
         sandbox <args...>          Run sandboxed command (omarchy-sandbox-run)\n\n\
         Global Options:\n  \
         -V, --version     Show version\n  \
         -h, --help        Show this help",
        VERSION
    )
}

fn parse_status_or_doctor(
    subcmd: &str,
    default_json: bool,
    rest: Vec<String>,
) -> Result<Option<CommandMode>, String> {
    let mut json = default_json;
    let mut demo = false;
    for arg in rest {
        match arg.as_str() {
            "-h" | "--help" => {
                println!("{}", help_text());
                return Ok(None);
            }
            "--json" => json = true,
            "--demo" => demo = true,
            other => {
                return Err(format!(
                    "Unknown option '{}' for '{}' (try --help)",
                    other, subcmd
                ));
            }
        }
    }
    if subcmd == "doctor" {
        Ok(Some(CommandMode::Doctor { json, demo }))
    } else {
        Ok(Some(CommandMode::Status { json, demo }))
    }
}

fn parse_args_from<I, S>(iter: I) -> Result<Option<CommandMode>, String>
where
    I: IntoIterator<Item = S>,
    S: Into<String>,
{
    let raw: Vec<String> = iter.into_iter().map(Into::into).collect();
    if let Some(first) = raw.first().map(String::as_str) {
        match first {
            "status" => return parse_status_or_doctor("status", false, raw.into_iter().skip(1).collect()),
            "--json" => return parse_status_or_doctor("status", true, raw.into_iter().skip(1).collect()),
            "doctor" => return parse_status_or_doctor("doctor", false, raw.into_iter().skip(1).collect()),
            "actions" => {
                let mut json = false;
                for arg in raw.into_iter().skip(1) {
                    match arg.as_str() {
                        "-h" | "--help" => {
                            println!("{}", help_text());
                            return Ok(None);
                        }
                        "--json" => json = true,
                        other => {
                            return Err(format!("Unknown option '{}' for 'actions' (try --help)", other));
                        }
                    }
                }
                return Ok(Some(CommandMode::Actions { json }));
            }
            "skill" | "--skill" => {
                if let Some(arg) = raw.get(1) {
                    match arg.as_str() {
                        "-h" | "--help" => {
                            println!("{}", help_text());
                            return Ok(None);
                        }
                        other => {
                            return Err(format!("Unknown option '{}' for 'skill' (try --help)", other));
                        }
                    }
                }
                return Ok(Some(CommandMode::Skill));
            }
            "worktree" => {
                return Ok(Some(CommandMode::ExecHelper {
                    helper: HelperKind::Worktree,
                    args: raw.into_iter().skip(1).collect(),
                }));
            }
            "sandbox" => {
                return Ok(Some(CommandMode::ExecHelper {
                    helper: HelperKind::Sandbox,
                    args: raw.into_iter().skip(1).collect(),
                }));
            }
            _ => {}
        }
    }

    let mut args = CliArgs {
        demo: false,
        read_only: false,
        ascii: term_prefers_ascii(),
        start_perf: false,
        theme: None,
    };

    let mut iter = raw.into_iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "-h" | "--help" => {
                println!("{}", help_text());
                return Ok(None);
            }
            "-V" | "--version" => {
                println!("nomarchy {}", VERSION);
                return Ok(None);
            }
            "--demo" => args.demo = true,
            "--read-only" => args.read_only = true,
            "--ascii" => args.ascii = true,
            "--perf" => args.start_perf = true,
            "--theme" => {
                let val = iter
                    .next()
                    .ok_or_else(|| "Missing value for --theme".to_string())?;
                let parsed = theme::ThemeId::from_slug(&val)
                    .ok_or_else(|| format!("Unknown theme '{}' (try --help)", val))?;
                args.theme = Some(parsed);
            }
            other => return Err(format!("Unknown argument: {} (try --help)", other)),
        }
    }
    Ok(Some(CommandMode::Tui(args)))
}

#[derive(Debug, Serialize)]
struct StatusJsonEnvelope {
    schema: &'static str,
    version: &'static str,
    lockdown_all_ok: bool,
    mem_pct: u16,
    host: HostSnapshot,
}

fn build_status_json(host: HostSnapshot) -> StatusJsonEnvelope {
    let lockdown_all_ok = host.lockdown_all_ok();
    let mem_pct = host.mem_pct();
    StatusJsonEnvelope {
        schema: "nomarchy-host/1",
        version: VERSION,
        lockdown_all_ok,
        mem_pct,
        host,
    }
}

#[derive(Debug, Serialize)]
struct ActionEntry {
    id: String,
    section: &'static str,
    title: &'static str,
    subtitle: &'static str,
    badge: &'static str,
    requires_sudo: bool,
    interactive_tty: bool,
    read_only_safe: bool,
}

#[derive(Debug, Serialize)]
struct ActionsJsonEnvelope {
    schema: &'static str,
    count: usize,
    actions: Vec<ActionEntry>,
}

fn build_actions_json() -> ActionsJsonEnvelope {
    let actions: Vec<ActionEntry> = menu::all_actions()
        .into_iter()
        .map(|a| ActionEntry {
            id: a.action.id_slug(),
            section: a.section,
            title: a.title,
            subtitle: a.subtitle,
            badge: a.badge.label(),
            requires_sudo: a.badge.requires_sudo(),
            interactive_tty: a.badge.interactive_tty(),
            read_only_safe: a.badge.read_only_safe(),
        })
        .collect();
    let count = actions.len();
    ActionsJsonEnvelope {
        schema: "nomarchy-actions/1",
        count,
        actions,
    }
}

fn snapshot_for(demo: bool) -> HostSnapshot {
    if demo {
        HostSnapshot::demo()
    } else {
        probe_host()
    }
}

fn print_status_human(host: &HostSnapshot) {
    let roles = if host.roles.is_empty() {
        "none".to_string()
    } else {
        host.roles.join(", ")
    };
    let ips = if host.ipv4_addrs.is_empty() {
        "none".to_string()
    } else {
        host.ipv4_addrs.join(", ")
    };
    let lockdown = if host.lockdown_all_ok() {
        "0660 OK"
    } else {
        "CHECK"
    };
    println!(
        "Nomarchy Host Status — {} (edition: {}, kernel: {}, up: {})",
        host.hostname,
        host.edition,
        host.kernel,
        host.uptime_human()
    );
    println!(
        "  Compute   : {} cores · load {} / {} / {} · RAM {}/{} MiB ({}%) · zram {}/{} MiB",
        host.cpu_cores,
        host.load_1,
        host.load_5,
        host.load_15,
        host.mem_used_mib,
        host.mem_total_mib,
        host.mem_pct(),
        host.zram_used_mib,
        host.zram_total_mib
    );
    println!("  Roles     : {}", roles);
    println!("  Network   : IPv4 [{}] · tailscale: {}", ips, host.tailscale_state);
    println!(
        "  Security  : lockdown {} · /data/agent-accounts {} · egress {} ({})",
        lockdown,
        host.agent_accounts_mode.as_deref().unwrap_or("absent"),
        if host.egress_socket_up { "UP" } else { "DOWN" },
        host.egress_mode
    );
    println!(
        "  Systemd   : {} running · {} failed · maint={} · reboot_req={}",
        host.running_services, host.failed_units, host.maintenance_state, host.reboot_required
    );
    for d in &host.disks {
        println!(
            "  Disk      : {:<8} {:<6} {:.1}/{:.1} GiB ({}%)",
            d.mount, d.fstype, d.used_gib, d.total_gib, d.pct
        );
    }
    if !host.workspaces.is_empty() {
        println!("  Workspaces: {}", host.workspaces.join(", "));
    }
}

fn print_doctor_human(host: &HostSnapshot) -> i32 {
    let report = run_doctor(host);
    println!(
        "Nomarchy Doctor — {} (overall: {})",
        report.hostname,
        if report.ok { "OK" } else { "FAILED" }
    );
    for chk in &report.checks {
        let tag = match chk.status {
            DoctorStatus::Pass => "PASS",
            DoctorStatus::Warn => "WARN",
            DoctorStatus::Fail => "FAIL",
        };
        println!("  [{:<4}] {:<22} {} ({})", tag, chk.id, chk.summary, chk.detail);
    }
    println!(
        "Summary: {} pass, {} warn, {} fail",
        report.summary.pass, report.summary.warn, report.summary.fail
    );
    if report.ok { 0 } else { 1 }
}

fn print_actions_human() {
    let catalog = build_actions_json();
    let mut current_sec = "";
    for entry in &catalog.actions {
        if entry.section != current_sec {
            current_sec = entry.section;
            println!("\n[{}]", current_sec);
        }
        println!(
            "  {:<28} [{:<8}] {} — {}",
            entry.id, entry.badge, entry.title, entry.subtitle
        );
    }
    println!("\nTotal actions: {}", catalog.count);
}

fn resolve_helper_bin(helper: HelperKind) -> String {
    let mut candidates: Vec<PathBuf> = match helper {
        HelperKind::Worktree => vec![PathBuf::from("/usr/share/omarchy/bin/omarchy-worktree")],
        HelperKind::Sandbox => {
            vec![PathBuf::from("/usr/share/omarchy/lib/server/omarchy-sandbox-run")]
        }
    };
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        match helper {
            HelperKind::Worktree => {
                candidates.push(dir.join("omarchy-worktree"));
                candidates.push(dir.join("../../bin/omarchy-worktree"));
                candidates.push(dir.join("../../../bin/omarchy-worktree"));
            }
            HelperKind::Sandbox => {
                candidates.push(dir.join("../lib/server/omarchy-sandbox-run"));
                candidates.push(dir.join("../../../lib/server/omarchy-sandbox-run"));
            }
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        match helper {
            HelperKind::Worktree => candidates.push(cwd.join("bin/omarchy-worktree")),
            HelperKind::Sandbox => candidates.push(cwd.join("lib/server/omarchy-sandbox-run")),
        }
    }
    for cand in candidates {
        if cand.is_file() {
            return cand.to_string_lossy().into_owned();
        }
    }
    match helper {
        HelperKind::Worktree => "omarchy-worktree".to_string(),
        HelperKind::Sandbox => "omarchy-sandbox-run".to_string(),
    }
}

fn run_helper_subcommand(helper: HelperKind, args: &[String]) -> i32 {
    let prog = resolve_helper_bin(helper);
    match Command::new(&prog)
        .args(args)
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .status()
    {
        Ok(status) => status.code().unwrap_or(1),
        Err(err) => {
            eprintln!("Failed to execute '{}': {}", prog, err);
            if matches!(helper, HelperKind::Sandbox) {
                eprintln!(
                    "Hint: build via `gcc -O2 -Wall -Wextra -Werror lib/server/omarchy-sandbox-run.c` or install via `sudo ./scripts/sync-host.sh`."
                );
            }
            127
        }
    }
}

fn setup_terminal() -> io::Result<Terminal<CrosstermBackend<Stdout>>> {
    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen)?;
    let backend = CrosstermBackend::new(stdout);
    Terminal::new(backend)
}

fn restore_terminal(terminal: &mut Terminal<CrosstermBackend<Stdout>>) -> io::Result<()> {
    disable_raw_mode()?;
    execute!(terminal.backend_mut(), LeaveAlternateScreen)?;
    terminal.show_cursor()
}

fn exec_interactive(
    terminal: &mut Terminal<CrosstermBackend<Stdout>>,
    spec: &CommandSpec,
) -> io::Result<i32> {
    restore_terminal(terminal)?;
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
    let status = cmd
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .status();

    enable_raw_mode()?;
    execute!(terminal.backend_mut(), EnterAlternateScreen)?;
    terminal.clear()?;

    Ok(status.map(|s| s.code().unwrap_or(0)).unwrap_or(127))
}

fn ensure_sudo_ticket(terminal: &mut Terminal<CrosstermBackend<Stdout>>) -> io::Result<bool> {
    if !sudo_needs_password() {
        return Ok(true);
    }
    restore_terminal(terminal)?;
    println!("Nomarchy requires sudo privileges for this action:");
    let ok = Command::new("sudo")
        .arg("-v")
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    enable_raw_mode()?;
    execute!(terminal.backend_mut(), EnterAlternateScreen)?;
    terminal.clear()?;
    Ok(ok)
}

fn term_prefers_ascii() -> bool {
    matches!(
        std::env::var("TERM").as_deref(),
        Ok("dumb") | Ok("vt100") | Ok("vt220")
    ) || std::env::var_os("NO_COLOR").is_some_and(|v| !v.is_empty())
}

fn run_loop(terminal: &mut Terminal<CrosstermBackend<Stdout>>, app: &mut App) -> io::Result<()> {
    let mut last_tick = Instant::now();
    let mut running: Option<system::RunningCommand> = None;
    loop {
        if let Some(output) = running.as_ref().and_then(|r| r.try_recv()) {
            let mutating = running.as_ref().is_some_and(|r| r.spec.mutating);
            running = None;
            app.busy_label = None;
            if mutating {
                app.refresh_host();
            }
            app.apply_command_output(output);
        } else if let Some(r) = running.as_ref() {
            app.busy_label = Some(format!(
                "{} ({:.1}s)",
                r.spec.title,
                r.started.elapsed().as_secs_f64()
            ));
        }

        terminal.draw(|f| ui::render(f, app))?;

        if running.is_none()
            && let Some(spec) = app.pending_exec.take()
        {
            if spec.interactive {
                let code = exec_interactive(terminal, &spec)?;
                app.refresh_host();
                app.toast = Some((
                    format!("{} exited (code {})", spec.title, code),
                    code != 0,
                ));
            } else {
                let can_run = if spec.needs_sudo {
                    ensure_sudo_ticket(terminal)?
                } else {
                    true
                };
                if can_run {
                    app.busy_label = Some(format!("{} (0.0s)", spec.title));
                    running = Some(spawn_captured(&spec));
                } else {
                    app.toast = Some(("sudo authentication cancelled".into(), true));
                }
            }
            continue;
        }

        if app.should_quit {
            break;
        }

        let tick_rate = if running.is_some() {
            Duration::from_millis(80)
        } else if app.mode == ViewMode::PerfGraphs {
            Duration::from_millis(500)
        } else if app.modal.is_some() {
            Duration::from_millis(5000)
        } else {
            Duration::from_millis(1000)
        };
        let timeout = tick_rate.saturating_sub(last_tick.elapsed());
        if event::poll(timeout)?
            && let Event::Key(key) = event::read()?
            && key.kind == KeyEventKind::Press
        {
            if let Some(ref r) = running {
                if key.code == event::KeyCode::Esc
                    || (key.modifiers.contains(event::KeyModifiers::CONTROL)
                        && key.code == event::KeyCode::Char('c'))
                {
                    r.cancel();
                    app.busy_label = Some(format!("Cancelling {}...", r.spec.title));
                }
            } else {
                app.handle_key(key);
            }
        }
        if last_tick.elapsed() >= tick_rate {
            if running.is_none() && (app.mode == ViewMode::PerfGraphs || app.modal.is_none()) {
                app.tick_perf();
            }
            last_tick = Instant::now();
        }
    }
    Ok(())
}

fn main() -> io::Result<()> {
    let mode = match parse_args_from(std::env::args().skip(1)) {
        Ok(Some(m)) => m,
        Ok(None) => return Ok(()),
        Err(msg) => {
            eprintln!("{}", msg);
            std::process::exit(2);
        }
    };

    let args = match mode {
        CommandMode::Tui(a) => a,
        CommandMode::Status { json, demo } => {
            let host = snapshot_for(demo);
            if json {
                let env = build_status_json(host);
                let out = serde_json::to_string_pretty(&env).map_err(io::Error::other)?;
                println!("{}", out);
            } else {
                print_status_human(&host);
            }
            return Ok(());
        }
        CommandMode::Doctor { json, demo } => {
            let host = snapshot_for(demo);
            let code = if json {
                let report = run_doctor(&host);
                let out = serde_json::to_string_pretty(&report).map_err(io::Error::other)?;
                println!("{}", out);
                if report.ok { 0 } else { 1 }
            } else {
                print_doctor_human(&host)
            };
            if code != 0 {
                std::process::exit(code);
            }
            return Ok(());
        }
        CommandMode::Actions { json } => {
            if json {
                let catalog = build_actions_json();
                let out = serde_json::to_string_pretty(&catalog).map_err(io::Error::other)?;
                println!("{}", out);
            } else {
                print_actions_human();
            }
            return Ok(());
        }
        CommandMode::Skill => {
            print!("{}", SKILLS_MD);
            return Ok(());
        }
        CommandMode::ExecHelper { helper, args } => {
            let code = run_helper_subcommand(helper, &args);
            if code != 0 {
                std::process::exit(code);
            }
            return Ok(());
        }
    };

    if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        eprintln!(
            "nomarchy: interactive TUI requires a TTY.\n\
             For scripts and AI agents, use non-interactive subcommands:\n  \
             nomarchy status --json\n  \
             nomarchy doctor --json\n  \
             nomarchy actions --json\n  \
             nomarchy skill\n  \
             nomarchy --help"
        );
        std::process::exit(2);
    }

    let prev_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let _ = disable_raw_mode();
        let _ = execute!(io::stdout(), LeaveAlternateScreen);
        prev_hook(info);
    }));

    let mut terminal = setup_terminal()?;
    let mut app = App::new(args.demo, args.read_only, args.ascii, args.start_perf);
    if let Some(t) = args.theme {
        app.theme = t;
    }
    let res = run_loop(&mut terminal, &mut app);
    let _ = restore_terminal(&mut terminal);
    res
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    use ratatui::backend::TestBackend;

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    fn buffer_text(terminal: &Terminal<TestBackend>) -> String {
        let buf = terminal.backend().buffer();
        let mut out = String::new();
        for y in 0..buf.area.height {
            for x in 0..buf.area.width {
                out.push_str(buf[(x, y)].symbol());
            }
            out.push('\n');
        }
        out
    }

    #[test]
    fn renders_main_menu_and_preview() {
        let backend = TestBackend::new(120, 34);
        let mut term = Terminal::new(backend).unwrap();
        let app = App::new(true, false, false, false);
        term.draw(|f| ui::render(f, &app)).unwrap();
        let txt = buffer_text(&term);
        assert!(txt.contains("NOMARCHY"));
        assert!(txt.contains("Status, Perf & Diagnostics"));
        assert!(txt.contains("Packages & Safe Upgrades"));
        assert!(txt.contains("Dev Environments & Databases"));
        assert!(txt.contains("Local AI & GPU Inference"));
        assert!(txt.contains("AI Agents & Workspaces"));
        assert!(txt.contains("Security, Lockdown & NBDE"));
    }

    #[test]
    fn navigates_submenus_and_command_palette() {
        let mut app = App::new(true, false, false, false);
        // Jump directly to submenu 4 (Local AI & GPU Inference)
        app.handle_key(key(KeyCode::Char('4')));
        assert_eq!(app.current_menu(), menu::MenuId::LocalAi);

        // Cycle theme with 't'
        let prev_theme = app.theme;
        app.handle_key(key(KeyCode::Char('t')));
        assert_ne!(app.theme, prev_theme);

        // Open fuzzy search and filter for "0xSero"
        app.handle_key(key(KeyCode::Char('/')));
        for c in "0xsero".chars() {
            app.handle_key(key(KeyCode::Char(c)));
        }
        let backend = TestBackend::new(120, 34);
        let mut term = Terminal::new(backend).unwrap();
        term.draw(|f| ui::render(f, &app)).unwrap();
        let txt = buffer_text(&term);
        assert!(txt.contains("Install / Update 0xSero Local AI"));
    }

    #[test]
    fn renders_live_performance_graphs_and_narrow_serial_mode() {
        let mut app = App::new(true, false, true, true);
        app.tick_perf();
        let backend = TestBackend::new(120, 34);
        let mut term = Terminal::new(backend).unwrap();
        term.draw(|f| ui::render(f, &app)).unwrap();
        let txt = buffer_text(&term);
        assert!(txt.contains("CPU Utilization"));
        assert!(txt.contains("Per-Core Load"));
        assert!(txt.contains("Disk I/O"));
        assert!(txt.contains("Net RX"));

        // Narrow serial console (80x24) in menu mode should render cleanly without panic
        app.handle_key(key(KeyCode::Esc));
        let narrow = TestBackend::new(80, 24);
        let mut narrow_term = Terminal::new(narrow).unwrap();
        narrow_term.draw(|f| ui::render(f, &app)).unwrap();
        let ntxt = buffer_text(&narrow_term);
        assert!(ntxt.contains("Main Menu"));
    }

    #[test]
    fn read_only_blocks_mutating_actions() {
        let mut app = App::new(false, true, false, false);
        app.trigger_action(menu::ActionId::RebootServer);
        assert!(matches!(app.modal, Some(app::Modal::Confirm { .. })));
        app.handle_key(key(KeyCode::Char('y')));
        assert!(app.pending_exec.is_none());
        let (msg, is_err) = app.toast.as_ref().unwrap();
        assert!(*is_err);
        assert!(msg.contains("read-only"));
    }

    #[test]
    fn alpm_plan_form_builds_valid_mode_and_targets() {
        use actions::{ActionOutcome, FormField, FormKind, submit_form};

        let make_fields = |mode: &str, targets: &str| {
            vec![
                FormField::new("Mode", mode, ""),
                FormField::new("Targets", targets, ""),
            ]
        };

        let res_up = submit_form(&FormKind::AlpmPlan, &make_fields("sysupgrade", "")).unwrap();
        match res_up {
            ActionOutcome::RunCommand(spec) => {
                assert_eq!(spec.args, vec!["--mode", "sysupgrade", "--needed"]);
            }
            other => panic!("unexpected outcome: {:?}", other),
        }

        let res_sync =
            submit_form(&FormKind::AlpmPlan, &make_fields("sync", "nvtop, amdgpu_top")).unwrap();
        match res_sync {
            ActionOutcome::RunCommand(spec) => {
                assert_eq!(
                    spec.args,
                    vec!["--mode", "sync", "--needed", "nvtop", "amdgpu_top"]
                );
            }
            other => panic!("unexpected outcome: {:?}", other),
        }

        assert!(submit_form(&FormKind::AlpmPlan, &make_fields("sync", "")).is_err());
        assert!(submit_form(&FormKind::AlpmPlan, &make_fields("bogus", "nvtop")).is_err());
    }

    #[test]
    fn sandbox_smoke_test_uses_mktemp_subdir_and_negative_etc_check() {
        use actions::{ActionOutcome, prepare_action};

        let outcome = prepare_action(menu::ActionId::SandboxSmokeTest, &system::HostSnapshot::demo());
        match outcome {
            ActionOutcome::RunCommand(spec) => {
                let script = spec.args.join(" ");
                assert!(script.contains("mktemp -d /tmp/nomarchy-sandbox-smoke.XXXXXX"));
                assert!(script.contains("--net none --workspace \"$SMOKE\""));
                assert!(script.contains("--net none --workspace /etc"));
                assert!(!script.contains("--workspace \"$WS\""));
            }
            other => panic!("unexpected outcome: {:?}", other),
        }
    }

    #[test]
    fn formats_systemd_cpu_quota_cleanly() {
        assert_eq!(system::format_cpu_quota("15.300000s"), "1530%");
        assert_eq!(system::format_cpu_quota("500ms"), "50%");
        assert_eq!(system::format_cpu_quota("1min 30s"), "9000%");
        assert_eq!(system::format_cpu_quota("infinity"), "—");
        assert_eq!(system::format_cpu_quota(""), "—");
    }

    #[test]
    fn checklist_scrolls_cleanly_on_narrow_80x24_terminal() {
        let mut app = App::new(true, false, true, false);
        app.trigger_action(menu::ActionId::InstallDevRuntimes);
        assert!(matches!(app.modal, Some(app::Modal::Checklist { .. })));
        for _ in 0..9 {
            app.handle_key(key(KeyCode::Down));
        }
        let mut term = Terminal::new(TestBackend::new(80, 24)).unwrap();
        term.draw(|f| ui::render(f, &app)).unwrap();
        let txt = buffer_text(&term);
        assert!(txt.contains("Java (Temurin)"));
        assert!(txt.contains("Esc Cancel"));
    }

    #[test]
    fn egress_form_rejects_http_when_insecure_disabled() {
        use actions::{ActionOutcome, FormField, FormKind, submit_form};

        let fields = |url: &str, allow: &str| {
            vec![
                FormField::new("Mode", "worker", ""),
                FormField::new("URL", url, ""),
                FormField::new("Allow HTTP", allow, ""),
            ]
        };

        assert!(submit_form(&FormKind::ConfigureEgress, &fields("http://127.0.0.1:18400", "0")).is_err());
        assert!(submit_form(&FormKind::ConfigureEgress, &fields("https://ai.example.com;id", "0")).is_err());
        assert!(submit_form(&FormKind::ConfigureEgress, &fields("https://ai.example.com bad", "0")).is_err());
        let ok = submit_form(&FormKind::ConfigureEgress, &fields("http://127.0.0.1:18400", "1")).unwrap();
        assert!(matches!(ok, ActionOutcome::Confirm { .. }));
        match submit_form(&FormKind::ConfigureEgress, &fields("https://ai.example.com:8443", "0")).unwrap() {
            ActionOutcome::Confirm { spec, .. } => {
                let script = spec.args.join(" ");
                let val_pos = script.find("caddy validate").expect("missing caddy validate");
                let mv_pos = script.find("mv -f").expect("missing mv -f");
                assert!(val_pos < mv_pos, "expected caddy validate before mv -f in: {}", script);
            }
            other => panic!("unexpected outcome: {:?}", other),
        }
    }

    #[test]
    fn exec_timeout_returns_promptly_even_with_grandchild() {
        use std::time::Duration;
        let t0 = Instant::now();
        let out = system::run_cmd_timeout(
            "sh",
            &["-c", "(sleep 3) & sleep 3"],
            Duration::from_millis(120),
        );
        let elapsed = t0.elapsed();
        assert!(out.is_none());
        assert!(
            elapsed < Duration::from_secs(1),
            "expected prompt timeout even with grandchild holding FDs, took {:?}",
            elapsed
        );
    }

    #[test]
    #[ignore]
    fn bench_live_probe_host() {
        let mut times_ms = Vec::new();
        let mut snap = None;
        for _ in 0..5 {
            let t0 = Instant::now();
            let s = system::probe_host();
            times_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
            snap = Some(s);
        }
        let mut s = snap.unwrap();
        let t_fast = Instant::now();
        s.refresh_fast_metrics();
        let fast_ms = t_fast.elapsed().as_secs_f64() * 1000.0;
        times_ms.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let median = times_ms[times_ms.len() / 2];
        println!(
            "PROBE_HOST_BENCH median={:.2}ms min={:.2}ms max={:.2}ms fast_refresh={:.3}ms svcs={} running={} slices={}",
            median,
            times_ms[0],
            times_ms[times_ms.len() - 1],
            fast_ms,
            s.services.len(),
            s.running_services,
            s.slices.len()
        );
        assert!(median < 150.0, "expected probe_host median < 150ms, got {:.2}ms", median);
    }

    fn color_to_css(c: ratatui::style::Color, is_bg: bool) -> String {
        use ratatui::style::Color;
        match c {
            Color::Rgb(r, g, b) => format!("rgb({},{},{})", r, g, b),
            Color::Reset => {
                if is_bg {
                    "transparent".into()
                } else {
                    "#e2e8f0".into()
                }
            }
            Color::Black => "#0f172a".into(),
            Color::Red | Color::LightRed => "#f87171".into(),
            Color::Green | Color::LightGreen => "#4ade80".into(),
            Color::Yellow | Color::LightYellow => "#facc15".into(),
            Color::Blue | Color::LightBlue => "#60a5fa".into(),
            Color::Magenta | Color::LightMagenta => "#c084fc".into(),
            Color::Cyan | Color::LightCyan => "#22d3ee".into(),
            Color::Gray => "#94a3b8".into(),
            Color::DarkGray => "#64748b".into(),
            Color::White => "#f8fafc".into(),
            Color::Indexed(234) => "#111827".into(),
            Color::Indexed(235) => "#1e293b".into(),
            Color::Indexed(236) => "#1f2937".into(),
            _ => "#e2e8f0".into(),
        }
    }

    fn buffer_to_html(terminal: &Terminal<TestBackend>) -> String {
        use ratatui::style::Modifier;
        let buf = terminal.backend().buffer();
        let mut out = String::new();
        for y in 0..buf.area.height {
            let mut x = 0;
            while x < buf.area.width {
                let cell = &buf[(x, y)];
                let fg = color_to_css(cell.fg, false);
                let bg = color_to_css(cell.bg, true);
                let bold = cell.modifier.contains(Modifier::BOLD);
                let mut text = String::new();
                while x < buf.area.width {
                    let c = &buf[(x, y)];
                    if c.fg != cell.fg
                        || c.bg != cell.bg
                        || c.modifier.contains(Modifier::BOLD) != bold
                    {
                        break;
                    }
                    let sym = c.symbol();
                    for ch in sym.chars() {
                        match ch {
                            '&' => text.push_str("&amp;"),
                            '<' => text.push_str("&lt;"),
                            '>' => text.push_str("&gt;"),
                            _ => text.push(ch),
                        }
                    }
                    x += 1;
                }
                let weight = if bold { "font-weight:700;" } else { "" };
                let bg_css = if bg != "transparent" {
                    format!("background:{};", bg)
                } else {
                    String::new()
                };
                out.push_str(&format!(
                    "<span style=\"color:{};{}{}\">{}</span>",
                    fg, bg_css, weight, text
                ));
            }
            out.push('\n');
        }
        out
    }

    fn buffer_to_svg(terminal: &Terminal<TestBackend>, title: &str) -> String {
        use ratatui::style::Modifier;
        let buf = terminal.backend().buffer();
        let cw = 8.4f64;
        let ch = 16.0f64;
        let pad_x = 16.0f64;
        let pad_top = 38.0f64;
        let pad_bot = 14.0f64;
        let svg_w = pad_x * 2.0 + buf.area.width as f64 * cw;
        let svg_h = pad_top + pad_bot + buf.area.height as f64 * ch;

        let mut svg = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w:.0}\" height=\"{h:.0}\" viewBox=\"0 0 {w:.0} {h:.0}\">\n\
             <rect width=\"100%\" height=\"100%\" rx=\"10\" fill=\"#0b1120\" stroke=\"#1e293b\" stroke-width=\"1.5\"/>\n\
             <circle cx=\"20\" cy=\"19\" r=\"5.5\" fill=\"#f87171\"/>\n\
             <circle cx=\"38\" cy=\"19\" r=\"5.5\" fill=\"#facc15\"/>\n\
             <circle cx=\"56\" cy=\"19\" r=\"5.5\" fill=\"#4ade80\"/>\n\
             <text x=\"{tx:.0}\" y=\"23\" text-anchor=\"middle\" fill=\"#94a3b8\" font-family=\"Terminus, monospace\" font-size=\"13\" font-weight=\"700\">{title}</text>\n\
             <line x1=\"0\" y1=\"32\" x2=\"{w:.0}\" y2=\"32\" stroke=\"#1e293b\" stroke-width=\"1\"/>\n",
            w = svg_w,
            h = svg_h,
            tx = svg_w / 2.0,
            title = title
                .replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;")
        );

        for y in 0..buf.area.height {
            let py = pad_top + y as f64 * ch;
            for x in 0..buf.area.width {
                let cell = &buf[(x, y)];
                let bg = color_to_css(cell.bg, true);
                if bg != "transparent" {
                    let px = pad_x + x as f64 * cw;
                    svg.push_str(&format!(
                        "<rect x=\"{:.1}\" y=\"{:.1}\" width=\"{:.1}\" height=\"{:.1}\" fill=\"{}\"/>\n",
                        px,
                        py,
                        cw + 0.3,
                        ch + 0.3,
                        bg
                    ));
                }
            }
            for x in 0..buf.area.width {
                let cell = &buf[(x, y)];
                let sym = cell.symbol();
                if sym == " " || sym.is_empty() {
                    continue;
                }
                let fg = color_to_css(cell.fg, false);
                let bold = cell.modifier.contains(Modifier::BOLD);
                let px = pad_x + x as f64 * cw;
                let esc = sym
                    .replace('&', "&amp;")
                    .replace('<', "&lt;")
                    .replace('>', "&gt;");
                svg.push_str(&format!(
                    "<text x=\"{:.1}\" y=\"{:.1}\" fill=\"{}\" font-family=\"Terminus, monospace\" font-size=\"14\"{}>{}</text>\n",
                    px,
                    py + 12.5,
                    fg,
                    if bold { " font-weight=\"700\"" } else { "" },
                    esc
                ));
            }
        }
        svg.push_str("</svg>\n");
        svg
    }

    #[test]
    #[ignore]
    fn export_screenshot_gallery() {
        let out_path = std::env::var("NOMARCHY_SNAPSHOT_HTML")
            .unwrap_or_else(|_| "/tmp/nomarchy-tui-gallery.html".to_string());
        let svg_dir = std::env::var("NOMARCHY_SNAPSHOT_SVG_DIR").ok();
        let w = 114u16;
        let h = 29u16;

        let capture = |app: &App, name: &str, title: &str| -> String {
            let mut term = Terminal::new(TestBackend::new(w, h)).unwrap();
            term.draw(|f| ui::render(f, app)).unwrap();
            if let Some(dir) = &svg_dir {
                let svg = buffer_to_svg(&term, title);
                std::fs::write(format!("{}/{}.svg", dir, name), svg).unwrap();
            }
            buffer_to_html(&term)
        };

        // 1. Live host Main Menu (Tokyo Night)
        let mut live_app = App::new(false, true, false, false);
        live_app.theme = theme::ThemeId::TokyoNight;
        live_app.tick_perf();
        let s_live = capture(&live_app, "01-main-live", "nomarchy --read-only (Live Host · Tokyo Night)");

        // 2. Packages & Safe Upgrades (fzf Arch/AUR + Snapshot Upgrade)
        let mut pkg_app = App::new(false, true, false, false);
        pkg_app.theme = theme::ThemeId::CatppuccinMocha;
        pkg_app.handle_key(key(KeyCode::Char('2')));
        let s_pkg = capture(&pkg_app, "02-packages-omarchy", "nomarchy — Packages & Safe Upgrades (Catppuccin Mocha)");

        // 3. Dev Environments & Databases (mise + Container DBs)
        let mut dev_app = App::new(true, false, false, false);
        dev_app.theme = theme::ThemeId::Kanagawa;
        dev_app.handle_key(key(KeyCode::Char('3')));
        let s_dev = capture(&dev_app, "03-dev-env", "nomarchy — Dev Environments & Databases (Kanagawa)");

        // 4. Live Performance Graphs (Gruvbox Dark)
        let mut perf_app = App::new(true, false, false, true);
        perf_app.theme = theme::ThemeId::TokyoNight;
        perf_app.tick_perf();
        let s_perf = capture(&perf_app, "04-perf-graphs", "nomarchy --perf (Live Performance Graphs)");

        // 5. System Setup & Theme Picker (Gruvbox Dark)
        let mut setup_app = App::new(false, true, false, false);
        setup_app.theme = theme::ThemeId::GruvboxDark;
        setup_app.handle_key(key(KeyCode::Char('8')));
        setup_app.trigger_action(menu::ActionId::SwitchTuiTheme);
        let s_theme = capture(&setup_app, "05-setup-themes", "nomarchy — System Setup & Themes (Gruvbox Dark)");

        let screens = [
            ("live", "1. Main Menu (Live)", s_live),
            ("pkg", "2. Packages (fzf)", s_pkg),
            ("dev", "3. Dev Env (mise)", s_dev),
            ("perf", "4. Live Graphs", s_perf),
            ("theme", "5. Setup & Themes", s_theme),
        ];

        let mut tabs_html = String::new();
        let mut panes_html = String::new();
        for (idx, (id, label, content)) in screens.iter().enumerate() {
            let active = if idx == 0 { " active" } else { "" };
            tabs_html.push_str(&format!(
                "<button class=\"tab{}\" data-tab=\"{}\" onclick=\"showTab('{}')\">{}</button>\n",
                active, id, id, label
            ));
            panes_html.push_str(&format!(
                "<div class=\"pane{}\" id=\"pane-{}\"><pre class=\"term\">{}</pre></div>\n",
                active, id, content
            ));
        }

        let html = format!(
            r#"<!doctype html>
<html>
<head>
<meta charset="utf-8">
<style>
  * {{ box-sizing: border-box; }}
  body {{ margin: 0; font-family: var(--font-sans, system-ui, sans-serif); color: var(--foreground, #e2e8f0); }}
  .tabs {{ display: flex; flex-wrap: wrap; gap: 6px; margin-bottom: 10px; }}
  .tab {{
    background: var(--secondary, #1e293b);
    color: var(--foreground, #cbd5e1);
    border: 1px solid var(--border, #334155);
    border-radius: 6px;
    padding: 5px 10px;
    font-size: 12px;
    font-weight: 600;
    cursor: pointer;
  }}
  .tab.active {{
    background: #22d3ee;
    color: #0f172a;
    border-color: #22d3ee;
  }}
  .pane {{ display: none; }}
  .pane.active {{ display: block; }}
  .term-wrap {{
    background: #0b1120;
    border-radius: var(--radius, 10px);
    padding: 12px 14px;
    overflow-x: auto;
    border: 1px solid #1e293b;
  }}
  .term {{
    margin: 0;
    font-family: var(--font-mono, "JetBrains Mono", "Fira Code", ui-monospace, SFMono-Regular, Menlo, monospace);
    font-size: 10.2px;
    line-height: 1.28;
    letter-spacing: 0;
    white-space: pre;
    color: #e2e8f0;
  }}
</style>
</head>
<body>
  <div class="tabs">{tabs}</div>
  <div class="term-wrap">{panes}</div>
  <script>
    function showTab(id) {{
      document.querySelectorAll('.tab').forEach(b => b.classList.toggle('active', b.dataset.tab === id));
      document.querySelectorAll('.pane').forEach(p => p.classList.toggle('active', p.id === 'pane-' + id));
    }}
  </script>
</body>
</html>"#,
            tabs = tabs_html,
            panes = panes_html
        );
        std::fs::write(&out_path, html).unwrap();
    }

    #[test]
    fn cli_subcommands_parse_cleanly() {
        assert_eq!(
            parse_args_from(["status", "--json", "--demo"]).unwrap(),
            Some(CommandMode::Status { json: true, demo: true })
        );
        assert_eq!(
            parse_args_from(["--json"]).unwrap(),
            Some(CommandMode::Status { json: true, demo: false })
        );
        assert_eq!(
            parse_args_from(["doctor", "--json", "--demo"]).unwrap(),
            Some(CommandMode::Doctor { json: true, demo: true })
        );
        assert_eq!(
            parse_args_from(["actions", "--json"]).unwrap(),
            Some(CommandMode::Actions { json: true })
        );
        assert_eq!(parse_args_from(["skill"]).unwrap(), Some(CommandMode::Skill));
        assert_eq!(parse_args_from(["--skill"]).unwrap(), Some(CommandMode::Skill));
        assert_eq!(
            parse_args_from(["worktree", "list", "/data/workspaces/myrepo"]).unwrap(),
            Some(CommandMode::ExecHelper {
                helper: HelperKind::Worktree,
                args: vec!["list".into(), "/data/workspaces/myrepo".into()],
            })
        );
        assert_eq!(
            parse_args_from(["sandbox", "--net", "none", "--", "true"]).unwrap(),
            Some(CommandMode::ExecHelper {
                helper: HelperKind::Sandbox,
                args: vec!["--net".into(), "none".into(), "--".into(), "true".into()],
            })
        );
        assert!(parse_args_from(["--bogus-flag"]).is_err());
        assert!(parse_args_from(["doctor", "--bogus"]).is_err());
    }

    #[test]
    fn doctor_passes_on_demo_and_fails_on_0666_lockdown() {
        let ok_host = HostSnapshot::demo();
        let ok_rep = run_doctor(&ok_host);
        assert_eq!(ok_rep.schema, "nomarchy-doctor/1");
        assert!(ok_rep.ok);
        assert_eq!(ok_rep.summary.fail, 0);

        let mut bad_host = HostSnapshot::demo();
        bad_host.lockdown_nodes[0].mode_octal = "0666".into();
        bad_host.lockdown_nodes[0].ok = false;
        let bad_rep = run_doctor(&bad_host);
        assert!(!bad_rep.ok);
        assert!(bad_rep.summary.fail >= 1);
        let ld = bad_rep
            .checks
            .iter()
            .find(|c| c.id == "device_lockdown")
            .unwrap();
        assert_eq!(ld.status, DoctorStatus::Fail);
    }

    #[test]
    fn json_envelopes_expose_expected_schemas_and_all_actions() {
        let status = build_status_json(HostSnapshot::demo());
        let status_val: serde_json::Value =
            serde_json::from_str(&serde_json::to_string(&status).unwrap()).unwrap();
        assert_eq!(status_val["schema"], "nomarchy-host/1");
        assert_eq!(status_val["host"]["edition"], "server");

        let catalog = build_actions_json();
        let cat_val: serde_json::Value =
            serde_json::from_str(&serde_json::to_string(&catalog).unwrap()).unwrap();
        assert_eq!(cat_val["schema"], "nomarchy-actions/1");
        assert_eq!(cat_val["count"], 79);
        assert_eq!(cat_val["actions"].as_array().unwrap().len(), 79);
    }

    #[test]
    fn embedded_skill_states_non_affiliation_and_agent_commands() {
        assert!(SKILLS_MD.contains("Nomarchy is NOT Omarchy"));
        assert!(SKILLS_MD.contains("nomarchy doctor --json"));
        assert!(SKILLS_MD.contains("nomarchy sandbox"));
    }

    #[test]
    fn version_is_0_1_2_across_cli_and_json() {
        assert_eq!(VERSION, "0.1.2");
        assert!(help_text().contains("nomarchy 0.1.2"));
        let status = build_status_json(HostSnapshot::demo());
        assert_eq!(status.version, "0.1.2");
    }

    #[test]
    #[ignore]
    fn export_theme_picker_svg_asset() {
        let out_svg = std::env::var("NOMARCHY_THEME_SVG_OUT")
            .unwrap_or_else(|_| "/tmp/nomarchy-tui-05-themes.svg".to_string());
        let w = 128u16;
        let h = 36u16;
        let mut app = App::new(true, false, false, false);
        app.theme = theme::ThemeId::CatppuccinMocha;
        app.handle_key(key(KeyCode::Char('8')));
        app.trigger_action(menu::ActionId::SwitchTuiTheme);
        app.handle_key(key(KeyCode::Down));

        let mut term = Terminal::new(TestBackend::new(w, h)).unwrap();
        term.draw(|f| ui::render(f, &app)).unwrap();
        let svg = buffer_to_svg(
            &term,
            "nomarchy --demo --theme catppuccin-mocha -> Theme Picker",
        );
        std::fs::write(out_svg, svg).unwrap();
        if let Ok(out_html) = std::env::var("NOMARCHY_THEME_HTML_OUT") {
            std::fs::write(out_html, buffer_to_html(&term)).unwrap();
        }
    }

    #[test]
    #[ignore]
    fn export_before_after_screenshots() {
        let dir = std::env::var("NOMARCHY_SCREENSHOT_DIR")
            .unwrap_or_else(|_| "/tmp/nomarchy-screenshots".to_string());
        let prefix =
            std::env::var("NOMARCHY_SCREENSHOT_PREFIX").unwrap_or_else(|_| "before".to_string());
        std::fs::create_dir_all(&dir).unwrap();

        let capture = |app: &App, w: u16, h: u16, slug: &str, title: &str| {
            let mut term = Terminal::new(TestBackend::new(w, h)).unwrap();
            term.draw(|f| ui::render(f, app)).unwrap();
            let svg = buffer_to_svg(&term, title);
            let svg_path = format!("{}/{}-{}.svg", dir, prefix, slug);
            std::fs::write(svg_path, svg).unwrap();
        };

        // 1. 80x24 serial-console viewport on Main Menu (Tokyo Night)
        let mut s1 = App::new(true, false, false, false);
        s1.theme = theme::ThemeId::TokyoNight;
        s1.tick_perf();
        capture(
            &s1,
            80,
            24,
            "01-serial-80x24",
            &format!("{} · nomarchy 80x24 Main Menu (Tokyo Night)", prefix),
        );

        // 2. Destructive Confirm over Agents & Worktrees (Nord, 104x32)
        let mut s2 = App::new(true, false, false, false);
        s2.theme = theme::ThemeId::Nord;
        s2.handle_key(key(KeyCode::Char('5')));
        s2.trigger_action(menu::ActionId::RebootServer);
        capture(
            &s2,
            104,
            32,
            "02-destructive-and-badges",
            &format!("{} · Reboot Confirm & Write Badges (Nord 104x32)", prefix),
        );

        // 3. Setup Services & Theme Picker + Core Unit status icons (Everforest, 114x28)
        let mut s3 = App::new(true, false, false, false);
        s3.theme = theme::ThemeId::Everforest;
        s3.handle_key(key(KeyCode::Char('8')));
        s3.trigger_action(menu::ActionId::SwitchTuiTheme);
        capture(
            &s3,
            114,
            28,
            "03-setup-and-picker",
            &format!("{} · Setup & Theme Picker (Everforest 114x28)", prefix),
        );

        // 4. Custom DNS Form: mid-string cursor edit + IP validation (Rose Pine, 96x26)
        let mut s4 = App::new(true, false, false, false);
        s4.theme = theme::ThemeId::RosePine;
        s4.handle_key(key(KeyCode::Char('8')));
        s4.trigger_action(menu::ActionId::SetupDnsResolver);
        for _ in 0..3 {
            s4.handle_key(key(KeyCode::Down));
        }
        s4.handle_key(key(KeyCode::Enter));
        for ch in "1.1.1.1".chars() {
            s4.handle_key(key(KeyCode::Char(ch)));
        }
        s4.handle_key(key(KeyCode::Left));
        s4.handle_key(key(KeyCode::Left));
        s4.handle_key(key(KeyCode::Char('x')));
        s4.handle_key(key(KeyCode::Enter));
        capture(
            &s4,
            96,
            26,
            "04-form-dns",
            &format!("{} · Custom DNS Form Validation (Rose Pine 96x26)", prefix),
        );
    }

    fn rel_lum(c: ratatui::style::Color) -> f64 {
        let ratatui::style::Color::Rgb(r, g, b) = c else {
            return 0.0;
        };
        let ch = |v: u8| -> f64 {
            let s = v as f64 / 255.0;
            if s <= 0.03928 {
                s / 12.92
            } else {
                ((s + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * ch(r) + 0.7152 * ch(g) + 0.0722 * ch(b)
    }

    fn contrast(a: ratatui::style::Color, b: ratatui::style::Color) -> f64 {
        let (la, lb) = (rel_lum(a), rel_lum(b));
        let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
        (hi + 0.05) / (lo + 0.05)
    }

    #[test]
    fn all_themes_meet_wcag_aa_contrast() {
        for &id in theme::ThemeId::ALL {
            let p = id.palette(false);
            assert!(
                contrast(p.text, p.bg) >= 7.0,
                "{}: text/bg below AAA",
                id.slug()
            );
            assert!(
                contrast(p.subtext, p.bg) >= 4.5,
                "{}: subtext/bg {:.2} < 4.5",
                id.slug(),
                contrast(p.subtext, p.bg)
            );
            assert!(
                contrast(p.muted, p.bg) >= 4.5,
                "{}: muted/bg {:.2} < 4.5",
                id.slug(),
                contrast(p.muted, p.bg)
            );
            assert!(
                contrast(p.err, p.bg) >= 4.5,
                "{}: err/bg {:.2} < 4.5",
                id.slug(),
                contrast(p.err, p.bg)
            );
            assert!(
                contrast(p.badge_fg, p.ok) >= 4.5,
                "{}: badge_fg/ok {:.2} < 4.5",
                id.slug(),
                contrast(p.badge_fg, p.ok)
            );
        }
    }

    #[test]
    fn write_badges_mark_local_mutating_actions() {
        let catalog = build_actions_json();
        for id in [
            "set-default-agent",
            "create-worktree",
            "remove-worktree",
            "import-github-ssh-keys",
        ] {
            let entry = catalog
                .actions
                .iter()
                .find(|a| a.id == id)
                .unwrap_or_else(|| panic!("missing action {}", id));
            assert_eq!(entry.badge, "write", "{} badge should be write", id);
            assert!(
                !entry.read_only_safe,
                "{} must not be marked read_only_safe",
                id
            );
            assert!(!entry.requires_sudo);
        }
    }

    #[test]
    fn destructive_confirm_defaults_cancel_and_keeps_buttons_visible_at_80x24() {
        let mut app = App::new(false, false, false, false);
        app.trigger_action(menu::ActionId::RebootServer);
        match &app.modal {
            Some(app::Modal::Confirm {
                destructive,
                focus_confirm,
                confirm_label,
                ..
            }) => {
                assert!(*destructive);
                assert!(!*focus_confirm);
                assert_eq!(confirm_label, "Confirm & Reboot (y)");
            }
            other => panic!("expected Confirm modal, got {:?}", other),
        }

        // Pressing Enter on default Cancel focus must close without queueing execution
        app.handle_key(key(KeyCode::Enter));
        assert!(app.modal.is_none());
        assert!(app.pending_exec.is_none());

        // Re-open CustomDns Confirm with long command and verify 80x24 does not clip buttons
        app.trigger_action(menu::ActionId::SetupDnsResolver);
        for _ in 0..3 {
            app.handle_key(key(KeyCode::Down));
        }
        app.handle_key(key(KeyCode::Enter));
        for ch in "1.1.1.1#cloudflare-dns.com".chars() {
            app.handle_key(key(KeyCode::Char(ch)));
        }
        app.handle_key(key(KeyCode::Enter));
        let mut term = Terminal::new(TestBackend::new(80, 24)).unwrap();
        term.draw(|f| ui::render(f, &app)).unwrap();
        let txt = buffer_text(&term);
        assert!(txt.contains("Confirm & Run (y)"));
        assert!(txt.contains("Cancel (n/Esc)"));
    }

    #[test]
    fn custom_dns_validation_and_midstring_form_cursor() {
        let mut app = App::new(true, false, false, false);
        app.trigger_action(menu::ActionId::SetupDnsResolver);
        for _ in 0..3 {
            app.handle_key(key(KeyCode::Down));
        }
        app.handle_key(key(KeyCode::Enter));

        for ch in "1.1.1.1".chars() {
            app.handle_key(key(KeyCode::Char(ch)));
        }
        app.handle_key(key(KeyCode::Left));
        app.handle_key(key(KeyCode::Left));
        app.handle_key(key(KeyCode::Char('x')));
        // Mid-string insertion produced "1.1.1x.1"
        app.handle_key(key(KeyCode::Enter));
        match &app.modal {
            Some(app::Modal::Form { fields, error, .. }) => {
                assert_eq!(fields[0].value, "1.1.1x.1");
                assert!(error.as_deref().unwrap_or("").contains("Invalid DNS IP"));
            }
            other => panic!("expected Form error, got {:?}", other),
        }

        // Clear via Ctrl+U and test valid IPv4 + DoT SNI
        app.handle_key(KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL));
        for ch in "9.9.9.9#dns.quad9.net".chars() {
            app.handle_key(key(KeyCode::Char(ch)));
        }
        app.handle_key(key(KeyCode::Enter));
        assert!(matches!(app.modal, Some(app::Modal::Confirm { .. })));
    }

    #[test]
    fn help_pager_filter_and_async_command_cancel() {
        let mut app = App::new(true, false, false, false);
        app.handle_key(key(KeyCode::Char('?')));
        assert!(matches!(app.modal, Some(app::Modal::Pager { .. })));
        app.handle_key(key(KeyCode::Char('/')));
        for ch in "write".chars() {
            app.handle_key(key(KeyCode::Char(ch)));
        }
        let mut term = Terminal::new(TestBackend::new(96, 26)).unwrap();
        term.draw(|f| ui::render(f, &app)).unwrap();
        let txt = buffer_text(&term);
        assert!(txt.contains("[write]"));
        assert!(txt.contains("filter: /write_"));

        let out = system::run_captured(&CommandSpec::captured("True", "true", vec![]));
        assert_eq!(out.exit_code, 0);

        let running = system::spawn_captured(&CommandSpec::captured(
            "Sleep",
            "sh",
            vec!["-c".into(), "sleep 5".into()],
        ));
        running.cancel();
        let deadline = Instant::now() + Duration::from_secs(2);
        let mut cancelled = None;
        while Instant::now() < deadline {
            if let Some(res) = running.try_recv() {
                cancelled = Some(res);
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let cancelled = cancelled.expect("expected prompt cancel output");
        assert_eq!(cancelled.exit_code, 130);
    }
}
