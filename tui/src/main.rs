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
use std::io::{self, Stdout};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use system::{CommandSpec, is_root_user, run_captured, sudo_needs_password};

const VERSION: &str = env!("CARGO_PKG_VERSION");

struct CliArgs {
    demo: bool,
    read_only: bool,
    ascii: bool,
    start_perf: bool,
    theme: Option<theme::ThemeId>,
}

fn parse_args() -> Result<Option<CliArgs>, String> {
    let mut args = CliArgs {
        demo: false,
        read_only: false,
        ascii: matches!(
            std::env::var("TERM").as_deref(),
            Ok("dumb") | Ok("vt100") | Ok("vt220")
        ),
        start_perf: false,
        theme: None,
    };

    let mut iter = std::env::args().skip(1);
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "-h" | "--help" => {
                println!(
                    "nomarchy {} — Headless Server Management TUI for Nomarchy\n  \
                     Independent headless Arch Linux server OS (unofficial; not affiliated with Omarchy)\n\n\
                     Usage:\n  nomarchy [options]\n\n\
                     Options:\n  \
                     --perf            Open directly in Live Performance Graphs view\n  \
                     --theme <slug>    Start with theme (tokyo-night, catppuccin-mocha, gruvbox-dark,\n  \
                                       nord, kanagawa, everforest, rose-pine, matte-black)\n  \
                     --ascii           Use ASCII-only borders/bars (for serial consoles)\n  \
                     --read-only       Block all mutating commands (safe inspection mode)\n  \
                     --demo            Use simulated host telemetry (for preview/testing)\n  \
                     -V, --version     Show version\n  \
                     -h, --help        Show this help",
                    VERSION
                );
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
    Ok(Some(args))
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

fn run_loop(terminal: &mut Terminal<CrosstermBackend<Stdout>>, app: &mut App) -> io::Result<()> {
    let mut last_tick = Instant::now();
    loop {
        terminal.draw(|f| ui::render(f, app))?;

        if let Some(spec) = app.pending_exec.take() {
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
                    app.busy_label = Some(spec.title.clone());
                    terminal.draw(|f| ui::render(f, app))?;
                    let output = run_captured(&spec);
                    app.busy_label = None;
                    if spec.mutating {
                        app.refresh_host();
                    }
                    app.apply_command_output(output);
                } else {
                    app.toast = Some(("sudo authentication cancelled".into(), true));
                }
            }
            continue;
        }

        if app.should_quit {
            break;
        }

        let tick_rate = if app.mode == ViewMode::PerfGraphs {
            Duration::from_millis(500)
        } else {
            Duration::from_millis(1000)
        };
        let timeout = tick_rate.saturating_sub(last_tick.elapsed());
        if event::poll(timeout)?
            && let Event::Key(key) = event::read()?
            && key.kind == KeyEventKind::Press
        {
            app.handle_key(key);
        }
        if last_tick.elapsed() >= tick_rate {
            app.tick_perf();
            last_tick = Instant::now();
        }
    }
    Ok(())
}

fn main() -> io::Result<()> {
    let args = match parse_args() {
        Ok(Some(a)) => a,
        Ok(None) => return Ok(()),
        Err(msg) => {
            eprintln!("{}", msg);
            std::process::exit(2);
        }
    };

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
                FormField {
                    label: "Mode".into(),
                    value: mode.into(),
                    placeholder: String::new(),
                },
                FormField {
                    label: "Targets".into(),
                    value: targets.into(),
                    placeholder: String::new(),
                },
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
                FormField {
                    label: "Mode".into(),
                    value: "worker".into(),
                    placeholder: String::new(),
                },
                FormField {
                    label: "URL".into(),
                    value: url.into(),
                    placeholder: String::new(),
                },
                FormField {
                    label: "Allow HTTP".into(),
                    value: allow.into(),
                    placeholder: String::new(),
                },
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
}
