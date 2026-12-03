use crate::app::{App, Modal, ViewMode, filter_actions};
use crate::menu::{ItemBadge, MenuId, MenuTarget, menu_title};
use crate::theme::Palette;
use ratatui::Frame;
use ratatui::layout::{Alignment, Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::symbols;
use ratatui::text::{Line, Span};
use ratatui::widgets::{
    Bar, BarChart, BarGroup, Block, BorderType, Borders, Clear, Gauge, List, ListItem, ListState,
    Paragraph, Sparkline, Wrap,
};

pub fn render(frame: &mut Frame, app: &App) {
    let pal = app.theme.palette(app.ascii);
    let area = frame.area();
    if pal.bg != Color::Reset {
        frame.render_widget(Block::default().style(Style::default().bg(pal.bg)), area);
    }

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3),
            Constraint::Min(10),
            Constraint::Length(1),
        ])
        .split(area);

    render_header(frame, app, pal, chunks[0]);

    match app.mode {
        ViewMode::Menu => render_menu_workspace(frame, app, pal, chunks[1]),
        ViewMode::PerfGraphs => render_perf_graphs(frame, app, pal, chunks[1]),
    }

    render_footer(frame, app, pal, chunks[2]);

    if let Some(modal) = &app.modal {
        render_modal(frame, app, pal, modal, area);
    }

    if let Some(label) = &app.busy_label {
        render_busy(frame, app, pal, label, area);
    }
}

fn render_busy(frame: &mut Frame, app: &App, pal: Palette, label: &str, area: Rect) {
    let popup = centered_rect(58, 22, area);
    frame.render_widget(Clear, popup);
    let lines = vec![
        Line::raw(""),
        Line::from(Span::styled(
            format!("  Running: {}", label),
            Style::default().fg(pal.accent).add_modifier(Modifier::BOLD),
        )),
        Line::raw(""),
        Line::from(Span::styled(
            "  Press Esc to cancel · 60s timeout",
            Style::default().fg(pal.subtext),
        )),
    ];
    let para = Paragraph::new(lines)
        .block(block_style(app, pal, "Executing Command", true))
        .wrap(Wrap { trim: false });
    frame.render_widget(para, popup);
}

fn block_style(app: &App, pal: Palette, title: impl Into<String>, focused: bool) -> Block<'static> {
    let btype = if app.ascii {
        BorderType::Plain
    } else {
        BorderType::Rounded
    };
    let border_color = if focused { pal.accent } else { pal.muted };
    Block::default()
        .borders(Borders::ALL)
        .border_type(btype)
        .border_style(Style::default().fg(border_color))
        .style(Style::default().bg(pal.bg))
        .title(Span::styled(
            format!(" {} ", title.into()),
            Style::default()
                .fg(if focused { pal.accent } else { pal.subtext })
                .add_modifier(Modifier::BOLD),
        ))
}

fn render_header(frame: &mut Frame, app: &App, pal: Palette, area: Rect) {
    let h = &app.host;
    let brand = if app.ascii { "* NOMARCHY" } else { "◆ NOMARCHY" };
    let sep = if app.ascii { " | " } else { " · " };

    let lockdown_ok = h.lockdown_all_ok();
    let lockdown_pill = if lockdown_ok {
        Span::styled(
            " LOCKDOWN OK ",
            Style::default()
                .fg(pal.badge_fg)
                .bg(pal.ok)
                .add_modifier(Modifier::BOLD),
        )
    } else {
        Span::styled(
            " LOCKDOWN CHECK ",
            Style::default()
                .fg(pal.badge_fg)
                .bg(pal.warn)
                .add_modifier(Modifier::BOLD),
        )
    };

    let egress_pill = if h.egress_socket_up {
        Span::styled(
            " EGRESS UP ",
            Style::default()
                .fg(pal.badge_fg)
                .bg(pal.ok)
                .add_modifier(Modifier::BOLD),
        )
    } else {
        Span::styled(
            " EGRESS DOWN ",
            Style::default()
                .fg(pal.badge_fg)
                .bg(pal.muted)
                .add_modifier(Modifier::BOLD),
        )
    };

    let failed_pill = if h.failed_units == 0 {
        Span::styled(
            " FAILED 0 ",
            Style::default().fg(pal.ok).add_modifier(Modifier::BOLD),
        )
    } else {
        Span::styled(
            format!(" FAILED {} ", h.failed_units),
            Style::default()
                .fg(pal.badge_fg)
                .bg(pal.err)
                .add_modifier(Modifier::BOLD),
        )
    };

    let maint_pill = if h.maintenance_state == "normal" {
        Span::styled(" MAINT normal ", Style::default().fg(pal.subtext))
    } else {
        Span::styled(
            format!(" MAINT {} ", h.maintenance_state),
            Style::default()
                .fg(pal.badge_fg)
                .bg(pal.warn)
                .add_modifier(Modifier::BOLD),
        )
    };

    let mut line1 = vec![
        Span::styled(
            format!(" {} ", brand),
            Style::default()
                .fg(pal.badge_fg)
                .bg(pal.accent)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw(" "),
        Span::styled(
            &h.hostname,
            Style::default().fg(pal.text).add_modifier(Modifier::BOLD),
        ),
        Span::styled(sep, Style::default().fg(pal.muted)),
        Span::styled(format!("kernel {}", h.kernel), Style::default().fg(pal.subtext)),
        Span::styled(sep, Style::default().fg(pal.muted)),
        Span::styled(format!("up {}", h.uptime_human()), Style::default().fg(pal.subtext)),
    ];

    if h.is_root {
        line1.push(Span::raw("  "));
        line1.push(Span::styled(
            " ROOT ",
            Style::default()
                .fg(pal.badge_fg)
                .bg(pal.err)
                .add_modifier(Modifier::BOLD),
        ));
    }
    if h.reboot_required {
        line1.push(Span::raw("  "));
        line1.push(Span::styled(
            " REBOOT REQ ",
            Style::default()
                .fg(pal.badge_fg)
                .bg(pal.warn)
                .add_modifier(Modifier::BOLD),
        ));
    }
    if app.demo {
        line1.push(Span::raw("  "));
        line1.push(Span::styled(
            " DEMO ",
            Style::default()
                .fg(pal.badge_fg)
                .bg(pal.gpu)
                .add_modifier(Modifier::BOLD),
        ));
    }
    if app.read_only {
        line1.push(Span::raw("  "));
        line1.push(Span::styled(
            " READ-ONLY ",
            Style::default()
                .fg(pal.badge_fg)
                .bg(pal.warn)
                .add_modifier(Modifier::BOLD),
        ));
    }

    let roles_short: Vec<&str> = h
        .roles
        .iter()
        .map(|r| match r.as_str() {
            "server-base" => "base",
            "agent-worker" => "worker",
            "recovery-nbde" => "nbde",
            other => other,
        })
        .collect();

    let mut line2 = vec![
        Span::raw(" "),
        lockdown_pill,
        Span::raw(" "),
        egress_pill,
        Span::raw(" "),
        failed_pill,
        Span::raw(" "),
        maint_pill,
    ];
    let used_pills: usize = line2.iter().map(|s| s.content.chars().count()).sum();
    let sep_w = sep.chars().count();
    let max_w = area.width as usize;

    let ram_text = if area.width < 92 {
        format!(
            "RAM {:.0}/{:.0}G {}%",
            h.mem_used_mib as f64 / 1024.0,
            h.mem_total_mib as f64 / 1024.0,
            h.mem_pct()
        )
    } else {
        format!(
            "RAM {:.1}/{:.1}G ({}%)",
            h.mem_used_mib as f64 / 1024.0,
            h.mem_total_mib as f64 / 1024.0,
            h.mem_pct()
        )
    };
    let mut used = used_pills;
    if used + sep_w + ram_text.chars().count() <= max_w {
        used += sep_w + ram_text.chars().count();
        line2.push(Span::styled(sep, Style::default().fg(pal.muted)));
        line2.push(Span::styled(ram_text, Style::default().fg(pal.text)));
    }

    let load_text = if area.width < 92 {
        format!("ld {}", h.load_1)
    } else {
        format!("load {}", h.load_1)
    };
    if used + sep_w + load_text.chars().count() <= max_w {
        used += sep_w + load_text.chars().count();
        line2.push(Span::styled(sep, Style::default().fg(pal.muted)));
        line2.push(Span::styled(load_text, Style::default().fg(pal.accent_alt)));
    }

    let roles_csv = roles_short.join(",");
    let roles_prefix = "roles: ";
    if area.width >= 96
        && used + sep_w + roles_prefix.len() + 4 <= max_w
        && !roles_csv.is_empty()
    {
        let avail = max_w.saturating_sub(used + sep_w + roles_prefix.len());
        let roles_fit = truncate_str(&roles_csv, avail, app.ascii);
        if !roles_fit.is_empty() {
            line2.push(Span::styled(sep, Style::default().fg(pal.muted)));
            line2.push(Span::styled(
                format!("{}{}", roles_prefix, roles_fit),
                Style::default().fg(pal.subtext),
            ));
        }
    }

    let header = Paragraph::new(vec![Line::from(line1), Line::from(line2)])
        .style(Style::default().bg(pal.header_bg))
        .block(
            Block::default()
                .borders(Borders::BOTTOM)
                .border_style(Style::default().fg(pal.muted)),
        );
    frame.render_widget(header, area);
}

fn render_menu_workspace(frame: &mut Frame, app: &App, pal: Palette, area: Rect) {
    let show_preview = area.width >= 92;
    if show_preview {
        let cols = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Percentage(56), Constraint::Percentage(44)])
            .split(area);
        render_menu_list(frame, app, pal, cols[0]);
        render_preview_pane(frame, app, pal, cols[1]);
    } else {
        render_menu_list(frame, app, pal, area);
    }
}

fn render_menu_list(frame: &mut Frame, app: &App, pal: Palette, area: Rect) {
    let sep = if app.ascii { " > " } else { " › " };
    let breadcrumb = app.breadcrumbs().join(sep);
    let items = app.current_items();
    let idx = app.current_index();

    let pointer = if app.ascii { ">" } else { "»" };
    let sub_max = area.width.saturating_sub(9) as usize;
    let list_items: Vec<ListItem> = items
        .iter()
        .enumerate()
        .map(|(i, item)| {
            let selected = i == idx;
            let num = if i < 9 {
                format!("{}.", i + 1)
            } else {
                "  ".to_string()
            };
            let b_color = badge_color(pal, item.badge);
            let title_style = if selected {
                Style::default().fg(pal.text).add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(pal.text)
            };
            let sub_style = Style::default().fg(pal.subtext);

            let line1 = Line::from(vec![
                Span::styled(
                    if selected {
                        format!(" {} ", pointer)
                    } else {
                        "   ".into()
                    },
                    Style::default().fg(pal.accent).add_modifier(Modifier::BOLD),
                ),
                Span::styled(format!("{} ", num), Style::default().fg(pal.muted)),
                Span::styled(item.title, title_style),
                Span::raw("  "),
                Span::styled(
                    format!("[{}]", item.badge.label()),
                    Style::default().fg(b_color),
                ),
            ]);
            let sub_text = truncate_str(item.subtitle, sub_max, app.ascii);
            let line2 = Line::from(vec![Span::raw("      "), Span::styled(sub_text, sub_style)]);
            ListItem::new(vec![line1, line2])
        })
        .collect();

    let mut state = ListState::default();
    state.select(Some(idx));

    let list = List::new(list_items)
        .block(block_style(app, pal, breadcrumb, app.modal.is_none()))
        .highlight_style(Style::default().bg(pal.sel_bg));
    frame.render_stateful_widget(list, area, &mut state);
}

fn render_preview_pane(frame: &mut Frame, app: &App, pal: Palette, area: Rect) {
    let preview_menu = match app.current_menu() {
        MenuId::Root => match app.highlighted_item().map(|i| i.target) {
            Some(MenuTarget::Submenu(sub)) => sub,
            _ => MenuId::StatusPerf,
        },
        other => other,
    };

    let h = &app.host;
    let title = format!("Inspector · {}", menu_title(preview_menu));
    let mut lines: Vec<Line> = Vec::new();

    match preview_menu {
        MenuId::Root | MenuId::StatusPerf => {
            let cpu_now = app.perf.cpu_pct.back().copied().unwrap_or(0);
            lines.push(kv(pal, "Edition", &h.edition, pal.accent));
            lines.push(kv(
                pal,
                "CPU",
                &format!("{} cores · {}% live", h.cpu_cores, cpu_now),
                pal.text,
            ));
            lines.push(kv(
                pal,
                "Load Avg",
                &format!("{} / {} / {}", h.load_1, h.load_5, h.load_15),
                pal.accent_alt,
            ));
            lines.push(kv(
                pal,
                "Memory",
                &format!(
                    "{:.1} / {:.1} GiB ({}%)",
                    h.mem_used_mib as f64 / 1024.0,
                    h.mem_total_mib as f64 / 1024.0,
                    h.mem_pct()
                ),
                pal.text,
            ));
            lines.push(kv(
                pal,
                "Zram",
                &format!(
                    "{:.1} / {:.1} GiB ({}%)",
                    h.zram_used_mib as f64 / 1024.0,
                    h.zram_total_mib as f64 / 1024.0,
                    h.zram_pct()
                ),
                pal.subtext,
            ));
            lines.push(kv(
                pal,
                "IPv4",
                &if h.ipv4_addrs.is_empty() {
                    "(none)".into()
                } else {
                    h.ipv4_addrs.iter().take(2).cloned().collect::<Vec<_>>().join(", ")
                },
                pal.accent_alt,
            ));
            lines.push(kv(pal, "Tailscale", &h.tailscale_state, pal.ok));
            lines.push(Line::raw(""));
            lines.push(section_hdr(pal, "Filesystems"));
            for d in &h.disks {
                lines.push(Line::from(vec![
                    Span::styled(format!("  {:<6} ", d.mount), Style::default().fg(pal.text)),
                    Span::styled(format!("{:<5} ", d.fstype), Style::default().fg(pal.muted)),
                    Span::styled(
                        format!("{:.1}/{:.1} GiB ({}%)", d.used_gib, d.total_gib, d.pct),
                        Style::default().fg(if d.pct > 85 { pal.warn } else { pal.subtext }),
                    ),
                ]));
            }
            lines.push(Line::raw(""));
            lines.push(Line::from(Span::styled(
                format!("Theme: {}  ·  Press 'g' graphs, 't' theme", app.theme.name()),
                Style::default().fg(pal.accent),
            )));
        }

        MenuId::Packages => {
            lines.push(kv(
                pal,
                "Installed Pkgs",
                &h.pkg_count
                    .map(|c| format!("{} packages", c))
                    .unwrap_or_else(|| "n/a".into()),
                pal.accent,
            ));
            lines.push(kv(pal, "Active Roles", &h.roles.join(", "), pal.text));
            lines.push(Line::raw(""));
            lines.push(section_hdr(pal, "Nomarchy Workflows"));
            lines.push(bullet(pal, "Safe Upgrade", "Optional snapper snapshot + -Syu"));
            lines.push(bullet(pal, "fzf Browser", "Live pacman -Sii / yay -Sii preview"));
            lines.push(bullet(pal, "Keyrings", "Refresh archlinux + omarchy keyrings"));
            lines.push(Line::raw(""));
            lines.push(section_hdr(pal, "Role Overlays"));
            lines.push(bullet(pal, "agent-worker", "herdr-core, podman, crun, bwrap, caddy"));
            lines.push(bullet(pal, "inference", "docker, nvtop, amdgpu_top, headers"));
            lines.push(bullet(pal, "recovery-nbde", "clevis, cryptsetup, tpm2, sbctl"));
        }

        MenuId::DevEnv => {
            lines.push(kv(
                pal,
                "mise Runtimes",
                &if h.mise_tools.is_empty() {
                    "none installed yet".into()
                } else {
                    format!("{} installed", h.mise_tools.len())
                },
                pal.accent,
            ));
            if !h.mise_tools.is_empty() {
                lines.push(Line::raw(""));
                lines.push(section_hdr(pal, "Active mise Toolchains"));
                for tool in h.mise_tools.iter().take(8) {
                    lines.push(Line::from(vec![
                        Span::styled("  ✓ ", Style::default().fg(pal.ok)),
                        Span::styled(tool.clone(), Style::default().fg(pal.text)),
                    ]));
                }
            }
            lines.push(Line::raw(""));
            lines.push(section_hdr(pal, "Quick Dev Databases (127.0.0.1)"));
            lines.push(bullet(pal, "PostgreSQL 17", "Port 5432 · /data/databases/postgres"));
            lines.push(bullet(pal, "Valkey/Redis", "Port 6379 · /data/databases/valkey"));
            lines.push(bullet(pal, "MariaDB 11", "Port 3306 · /data/databases/mariadb"));
            lines.push(bullet(pal, "Qdrant Vector", "Port 6333 · /data/databases/qdrant"));
        }

        MenuId::LocalAi => {
            lines.push(kv(
                pal,
                "0xSero Local AI",
                if h.local_ai_installed { "Installed" } else { "Not installed" },
                if h.local_ai_installed { pal.ok } else { pal.warn },
            ));
            lines.push(kv(
                pal,
                "AI Routes",
                if h.local_ai_routes_up {
                    "routes.json ACTIVE"
                } else {
                    "inactive"
                },
                if h.local_ai_routes_up { pal.ok } else { pal.muted },
            ));
            lines.push(kv(pal, "Egress Mode", &h.egress_mode, pal.accent));
            lines.push(kv(
                pal,
                "Remote AI URL",
                h.egress_remote_url.as_deref().unwrap_or("(local router)"),
                pal.subtext,
            ));
            lines.push(kv(
                pal,
                "Gateway Sock",
                if h.egress_socket_up {
                    "gateway.sock UP"
                } else {
                    "down / absent"
                },
                if h.egress_socket_up { pal.ok } else { pal.warn },
            ));
            lines.push(Line::raw(""));
            lines.push(section_hdr(pal, "Detected GPUs"));
            if h.gpus.is_empty() {
                lines.push(Line::from(Span::styled(
                    "  (no GPU / DRM render device detected)",
                    Style::default().fg(pal.muted),
                )));
            } else {
                for g in &h.gpus {
                    let busy = g.busy_pct.map(|b| format!("{}% busy", b)).unwrap_or_else(|| "—".into());
                    let vram = match (g.vram_used_mib, g.vram_total_mib) {
                        (Some(u), Some(t)) => format!("{:.0}/{:.0}G VRAM", u as f64 / 1024.0, t as f64 / 1024.0),
                        _ => "VRAM n/a".into(),
                    };
                    lines.push(Line::from(vec![
                        Span::styled(format!("  {} ", g.card), Style::default().fg(pal.accent)),
                        Span::styled(g.vendor.clone(), Style::default().fg(pal.text)),
                    ]));
                    lines.push(Line::from(Span::styled(
                        format!("    {} · {}", busy, vram),
                        Style::default().fg(pal.subtext),
                    )));
                }
            }
            lines.push(Line::raw(""));
            lines.push(section_hdr(pal, &format!("/data/models ({})", h.local_ai_models.len())));
            if h.local_ai_models.is_empty() {
                lines.push(Line::from(Span::styled("  (empty)", Style::default().fg(pal.muted))));
            } else {
                for m in h.local_ai_models.iter().take(5) {
                    lines.push(Line::from(Span::styled(format!("  • {}", m), Style::default().fg(pal.subtext))));
                }
            }
        }

        MenuId::AgentsWorkspaces => {
            let installed_cnt = h.agents.iter().filter(|a| a.installed).count();
            lines.push(kv(
                pal,
                "Default Agent",
                h.default_agent.as_deref().unwrap_or("(unset)"),
                pal.accent,
            ));
            lines.push(kv(
                pal,
                "Agent CLIs",
                &format!("{} / {} detected on PATH", installed_cnt, h.agents.len()),
                pal.text,
            ));
            lines.push(kv(
                pal,
                "Accounts Dir",
                h.agent_accounts_mode.as_deref().unwrap_or("absent"),
                if h.agent_accounts_mode.as_deref() == Some("0700") { pal.ok } else { pal.warn },
            ));
            lines.push(Line::raw(""));
            lines.push(section_hdr(pal, "Installed Harnesses"));
            for a in &h.agents {
                if a.installed {
                    lines.push(Line::from(vec![
                        Span::styled("  ✓ ", Style::default().fg(pal.ok)),
                        Span::styled(format!("{:<12} ", a.name), Style::default().fg(pal.text)),
                        Span::styled(a.path.as_deref().unwrap_or(""), Style::default().fg(pal.muted)),
                    ]));
                }
            }
            lines.push(Line::raw(""));
            lines.push(section_hdr(pal, &format!("tmux Sessions ({})", h.tmux_sessions.len())));
            if h.tmux_sessions.is_empty() {
                lines.push(Line::from(Span::styled("  (no active tmux sessions)", Style::default().fg(pal.muted))));
            } else {
                for s in h.tmux_sessions.iter().take(4) {
                    lines.push(Line::from(Span::styled(format!("  ● {}", s), Style::default().fg(pal.ok))));
                }
            }
        }

        MenuId::RolesHardware => {
            lines.push(kv(pal, "Roles", &h.roles.join(", "), pal.accent));
            lines.push(kv(
                pal,
                "Topology",
                &format!("{} vCPU · {:.1} GiB RAM", h.cpu_cores, h.mem_total_mib as f64 / 1024.0),
                pal.text,
            ));
            lines.push(kv(
                pal,
                "CPU Governor",
                h.cpu_governor.as_deref().unwrap_or("n/a (VM)"),
                pal.accent_alt,
            ));
            lines.push(Line::raw(""));
            lines.push(section_hdr(pal, "Cgroup v2 Slices"));
            for sl in &h.slices {
                let st_col = if sl.active_state == "active" { pal.ok } else { pal.muted };
                lines.push(Line::from(vec![
                    Span::styled(format!("  {:<26}", sl.name), Style::default().fg(pal.text)),
                    Span::styled(format!(" {}", sl.active_state), Style::default().fg(st_col)),
                ]));
                lines.push(Line::from(Span::styled(
                    format!(
                        "     cur {} · high {} · max {} · cpu {}",
                        sl.memory_current, sl.memory_high, sl.memory_max, sl.cpu_quota
                    ),
                    Style::default().fg(pal.muted),
                )));
            }
        }

        MenuId::SecurityNbde => {
            lines.push(kv(
                pal,
                "Device Lockdown",
                if h.lockdown_all_ok() { "ALL NODES 0660" } else { "CHECK REQUIRED" },
                if h.lockdown_all_ok() { pal.ok } else { pal.warn },
            ));
            lines.push(kv(pal, "Secure Boot", &h.secure_boot, pal.accent));
            lines.push(kv(
                pal,
                "TPM 2.0",
                if h.tpm_present { "/dev/tpmrm0 present" } else { "not detected" },
                if h.tpm_present { pal.ok } else { pal.muted },
            ));
            lines.push(kv(
                pal,
                "Sudo Policy",
                match h.sudo_nopasswd {
                    Some(true) => "NOPASSWD (%wheel)",
                    Some(false) => "Password required",
                    None => "root-only / check",
                },
                pal.subtext,
            ));
            lines.push(Line::raw(""));
            lines.push(section_hdr(pal, "Protected /dev Nodes"));
            for n in h.lockdown_nodes.iter().take(7) {
                let (sym, col) = if !n.exists {
                    ("·", pal.muted)
                } else if n.ok {
                    ("✓", pal.ok)
                } else {
                    ("!", pal.err)
                };
                lines.push(Line::from(vec![
                    Span::styled(format!("  {} ", sym), Style::default().fg(col)),
                    Span::styled(format!("{:<22} ", n.path), Style::default().fg(pal.text)),
                    Span::styled(&n.mode_octal, Style::default().fg(col)),
                ]));
            }
        }

        MenuId::SetupServices => {
            lines.push(kv(
                pal,
                "Systemd",
                &format!("{} running · {} failed", h.running_services, h.failed_units),
                if h.failed_units == 0 { pal.ok } else { pal.err },
            ));
            lines.push(kv(pal, "Timezone", &h.timezone, pal.accent));
            lines.push(kv(pal, "DNS", &h.dns_summary, pal.accent_alt));
            lines.push(kv(pal, "Shell", &h.current_shell, pal.subtext));
            lines.push(kv(pal, "TUI Theme", app.theme.name(), pal.gpu));
            lines.push(kv(pal, "Tailscale", &h.tailscale_state, pal.ok));
            lines.push(Line::raw(""));
            lines.push(section_hdr(pal, "Core Nomarchy Units"));
            for svc in &h.services {
                let (glyph, col) = match svc.active.as_str() {
                    "active" => (if app.ascii { "  + " } else { "  ✓ " }, pal.ok),
                    "failed" => (if app.ascii { "  ! " } else { "  ✗ " }, pal.err),
                    _ => (if app.ascii { "  - " } else { "  · " }, pal.muted),
                };
                lines.push(Line::from(vec![
                    Span::styled(glyph, Style::default().fg(col)),
                    Span::styled(format!("{:<20} ", svc.label), Style::default().fg(pal.text)),
                    Span::styled(format!("{} ({})", svc.active, svc.sub), Style::default().fg(col)),
                ]));
            }
        }

        MenuId::StorageBackups => {
            lines.push(kv(pal, "Maintenance", &h.maintenance_state, pal.accent));
            lines.push(kv(
                pal,
                "Boot Check",
                if h.boot_check_ok { "Reconciled" } else { "Not recorded" },
                if h.boot_check_ok { pal.ok } else { pal.muted },
            ));
            lines.push(kv(
                pal,
                "Restic Backup",
                if h.restic_installed { "installed" } else { "not installed" },
                if h.restic_installed { pal.ok } else { pal.muted },
            ));
            lines.push(Line::raw(""));
            lines.push(section_hdr(pal, "Mounts & Storage"));
            for d in &h.disks {
                lines.push(Line::from(vec![
                    Span::styled(format!("  {:<6} ", d.mount), Style::default().fg(pal.accent)),
                    Span::styled(format!("{:<5} ", d.fstype), Style::default().fg(pal.muted)),
                    Span::styled(
                        format!("{:.1} / {:.1} GiB ({}%)", d.used_gib, d.total_gib, d.pct),
                        Style::default().fg(pal.text),
                    ),
                ]));
            }
            lines.push(Line::raw(""));
            lines.push(kv(
                pal,
                "Zram Swap",
                &format!(
                    "{:.1} / {:.1} GiB ({}%)",
                    h.zram_used_mib as f64 / 1024.0,
                    h.zram_total_mib as f64 / 1024.0,
                    h.zram_pct()
                ),
                pal.subtext,
            ));
        }
    }

    let para = Paragraph::new(lines)
        .block(block_style(app, pal, title, false))
        .wrap(Wrap { trim: false });
    frame.render_widget(para, area);
}

const ASCII_BARS: symbols::bar::Set = symbols::bar::Set {
    full: "#",
    seven_eighths: "#",
    three_quarters: "=",
    five_eighths: "=",
    half: "-",
    three_eighths: "-",
    one_quarter: ".",
    one_eighth: ".",
    empty: " ",
};

fn render_perf_graphs(frame: &mut Frame, app: &App, pal: Palette, area: Rect) {
    let slices = app.perf.as_slices();
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Percentage(34),
            Constraint::Percentage(34),
            Constraint::Percentage(32),
        ])
        .split(area);

    let top = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(50), Constraint::Percentage(50)])
        .split(rows[0]);
    let mid = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(55), Constraint::Percentage(45)])
        .split(rows[1]);
    let bot = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(50), Constraint::Percentage(50)])
        .split(rows[2]);

    let bar_set = if app.ascii {
        ASCII_BARS
    } else {
        symbols::bar::NINE_LEVELS
    };

    // 1. CPU Aggregate Sparkline
    let cpu_cur = slices.cpu.last().copied().unwrap_or(0);
    let cpu_max = slices.cpu.iter().copied().max().unwrap_or(0);
    let cpu_spark = Sparkline::default()
        .block(block_style(
            app,
            pal,
            format!(
                "CPU Utilization · now {}% · peak {}% · {} cores",
                cpu_cur, cpu_max, app.host.cpu_cores
            ),
            true,
        ))
        .data(&slices.cpu)
        .max(100)
        .bar_set(bar_set.clone())
        .style(Style::default().fg(if cpu_cur > 85 {
            pal.err
        } else if cpu_cur > 60 {
            pal.warn
        } else {
            pal.accent
        }));
    frame.render_widget(cpu_spark, top[0]);

    // 2. Memory + Zram Sparkline & Gauges
    let mem_chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(4), Constraint::Length(3)])
        .split(top[1]);
    let mem_cur = app.host.mem_pct();
    let mem_spark = Sparkline::default()
        .block(block_style(
            app,
            pal,
            format!(
                "Memory · {:.1}/{:.1} GiB ({}%) · Zram {}/{} MiB",
                app.host.mem_used_mib as f64 / 1024.0,
                app.host.mem_total_mib as f64 / 1024.0,
                mem_cur,
                app.host.zram_used_mib,
                app.host.zram_total_mib
            ),
            false,
        ))
        .data(&slices.mem)
        .max(100)
        .bar_set(bar_set.clone())
        .style(Style::default().fg(pal.ok));
    frame.render_widget(mem_spark, mem_chunks[0]);

    let mem_gauge = Gauge::default()
        .block(block_style(app, pal, "RAM Pressure", false))
        .gauge_style(
            Style::default()
                .fg(if mem_cur > 85 {
                    pal.err
                } else if mem_cur > 70 {
                    pal.warn
                } else {
                    pal.ok
                })
                .bg(pal.sel_bg),
        )
        .percent(mem_cur.min(100))
        .label(format!(
            "{} MiB used / {} MiB avail",
            app.host.mem_used_mib, app.host.mem_avail_mib
        ));
    frame.render_widget(mem_gauge, mem_chunks[1]);

    // 3. Per-Core BarChart
    let max_bars = ((mid[0].width.saturating_sub(4)) / 4).max(1) as usize;
    let bars: Vec<Bar> = app
        .perf
        .per_core_pct
        .iter()
        .take(max_bars)
        .enumerate()
        .map(|(i, &v)| {
            let color = if v > 85 {
                pal.err
            } else if v > 60 {
                pal.warn
            } else {
                pal.accent
            };
            Bar::default()
                .label(Line::from(format!("c{}", i)))
                .value(v)
                .style(Style::default().fg(color))
                .value_style(Style::default().fg(pal.text))
        })
        .collect();
    let core_chart = BarChart::default()
        .block(block_style(
            app,
            pal,
            format!(
                "Per-Core Load (showing {}/{})",
                bars.len(),
                app.perf.per_core_pct.len().max(app.host.cpu_cores)
            ),
            false,
        ))
        .data(BarGroup::default().bars(&bars))
        .bar_width(3)
        .bar_gap(1)
        .max(100);
    frame.render_widget(core_chart, mid[0]);

    // 4. GPU Sparkline + Info (or Storage gauges if headless no-GPU)
    if let Some(gpu) = app.host.gpus.first() {
        let gpu_now = slices.gpu.last().copied().or(gpu.busy_pct).unwrap_or(0);
        let vram_lbl = match (gpu.vram_used_mib, gpu.vram_total_mib) {
            (Some(u), Some(t)) => format!("{:.0}/{:.0}G VRAM", u as f64 / 1024.0, t as f64 / 1024.0),
            _ => "VRAM n/a".into(),
        };
        let card_short = gpu.card.split_whitespace().next().unwrap_or(&gpu.card);
        let gpu_spark = Sparkline::default()
            .block(block_style(
                app,
                pal,
                format!("GPU {} · {}% · {}", card_short, gpu_now, vram_lbl),
                false,
            ))
            .data(&slices.gpu)
            .max(100)
            .bar_set(bar_set.clone())
            .style(Style::default().fg(pal.gpu));
        frame.render_widget(gpu_spark, mid[1]);
    } else {
        let mut lines = vec![
            Line::from(Span::styled(
                "No DRM/GPU telemetry active on this node.",
                Style::default().fg(pal.subtext),
            )),
            Line::raw(""),
            Line::from(Span::styled("Quick External Monitors:", Style::default().fg(pal.accent))),
            Line::from("  [b] btop        — full system monitor"),
            Line::from("  [n] nvtop       — NVIDIA / AMD / Intel GPU"),
            Line::from("  [a] amdgpu_top  — AMD APU / Strix Halo"),
            Line::from("  [s] net         — nethogs / iftop / ss"),
        ];
        if !app.host.disks.is_empty() {
            lines.push(Line::raw(""));
            for d in &app.host.disks {
                lines.push(Line::from(format!(
                    "  {:<6} {:<5} {:.1}/{:.1} GiB ({}%)",
                    d.mount, d.fstype, d.used_gib, d.total_gib, d.pct
                )));
            }
        }
        let para = Paragraph::new(lines)
            .block(block_style(app, pal, "GPU & External Monitors", false))
            .wrap(Wrap { trim: false });
        frame.render_widget(para, mid[1]);
    }

    // 5. Disk I/O Sparkline
    let disk_now = slices.disk.last().copied().unwrap_or(0);
    let disk_peak = slices.disk.iter().copied().max().unwrap_or(1).max(1);
    let disk_spark = Sparkline::default()
        .block(block_style(
            app,
            pal,
            format!("Disk I/O · now {} KB/s · peak {} KB/s", disk_now, disk_peak),
            false,
        ))
        .data(&slices.disk)
        .max(disk_peak)
        .bar_set(bar_set.clone())
        .style(Style::default().fg(pal.warn));
    frame.render_widget(disk_spark, bot[0]);

    // 6. Network RX/TX Sparkline (stacked split)
    let net_chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Percentage(50), Constraint::Percentage(50)])
        .split(bot[1]);
    let rx_now = slices.net_rx.last().copied().unwrap_or(0);
    let rx_peak = slices.net_rx.iter().copied().max().unwrap_or(1).max(1);
    let tx_now = slices.net_tx.last().copied().unwrap_or(0);
    let tx_peak = slices.net_tx.iter().copied().max().unwrap_or(1).max(1);

    let rx_spark = Sparkline::default()
        .block(block_style(
            app,
            pal,
            format!("Net RX · {} KB/s (peak {})", rx_now, rx_peak),
            false,
        ))
        .data(&slices.net_rx)
        .max(rx_peak)
        .bar_set(bar_set.clone())
        .style(Style::default().fg(pal.accent_alt));
    let tx_spark = Sparkline::default()
        .block(block_style(
            app,
            pal,
            format!("Net TX · {} KB/s (peak {})", tx_now, tx_peak),
            false,
        ))
        .data(&slices.net_tx)
        .max(tx_peak)
        .bar_set(bar_set)
        .style(Style::default().fg(pal.ok));
    frame.render_widget(rx_spark, net_chunks[0]);
    frame.render_widget(tx_spark, net_chunks[1]);
}

fn render_footer(frame: &mut Frame, app: &App, pal: Palette, area: Rect) {
    let left = match app.mode {
        ViewMode::Menu => {
            if area.width >= 96 {
                " ↑↓/jk Nav  Enter Run  1-9 Jump  Esc Back  / Search  g Graphs  t Theme  ? Help  q Quit"
            } else {
                " ↑↓ Nav  Enter Run  1-9  Esc  / Find  g Perf  t Theme  ? Help  q Quit"
            }
        }
        ViewMode::PerfGraphs => {
            if area.width >= 96 {
                " [b] btop  [n] nvtop  [a] amdgpu_top  [s] net  [/] Search  [r] Reset  [?] Help  [Esc/q] Back"
            } else {
                " [b]btop [n]nvtop [a]amdgpu [s]net [/]Find [r]Reset [?]Help [q]Back"
            }
        }
    };

    if let Some((msg, is_err)) = &app.toast {
        let cols = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([
                Constraint::Min(30),
                Constraint::Length((msg.chars().count() as u16 + 4).min(area.width / 2)),
            ])
            .split(area);
        frame.render_widget(
            Paragraph::new(left).style(Style::default().fg(pal.subtext).bg(pal.header_bg)),
            cols[0],
        );
        frame.render_widget(
            Paragraph::new(format!(" {} ", msg))
                .alignment(Alignment::Right)
                .style(
                    Style::default()
                        .fg(pal.badge_fg)
                        .bg(if *is_err { pal.err } else { pal.ok })
                        .add_modifier(Modifier::BOLD),
                ),
            cols[1],
        );
    } else {
        frame.render_widget(
            Paragraph::new(left).style(Style::default().fg(pal.subtext).bg(pal.header_bg)),
            area,
        );
    }
}

fn render_modal(frame: &mut Frame, app: &App, pal: Palette, modal: &Modal, area: Rect) {
    match modal {
        Modal::Search {
            query,
            selected,
            all,
        } => {
            let popup = centered_rect(78, 76, area);
            frame.render_widget(Clear, popup);
            let inner = Layout::default()
                .direction(Direction::Vertical)
                .constraints([Constraint::Length(3), Constraint::Min(5), Constraint::Length(1)])
                .split(popup);

            let input = Paragraph::new(format!(" / {}_", query))
                .style(Style::default().fg(pal.text))
                .block(block_style(
                    app,
                    pal,
                    "Command Palette — Search All Nomarchy Actions",
                    true,
                ));
            frame.render_widget(input, inner[0]);

            let hits = filter_actions(all, query);
            let items: Vec<ListItem> = hits
                .iter()
                .enumerate()
                .map(|(i, act)| {
                    let is_sel = i == *selected;
                    let ptr = if is_sel {
                        if app.ascii { "> " } else { "» " }
                    } else {
                        "  "
                    };
                    ListItem::new(Line::from(vec![
                        Span::styled(ptr, Style::default().fg(pal.accent)),
                        Span::styled(format!("{:<28} ", act.section), Style::default().fg(pal.subtext)),
                        Span::styled(
                            act.title,
                            Style::default().fg(pal.text).add_modifier(if is_sel {
                                Modifier::BOLD
                            } else {
                                Modifier::empty()
                            }),
                        ),
                        Span::raw("  "),
                        Span::styled(
                            format!("[{}]", act.badge.label()),
                            Style::default().fg(badge_color(pal, act.badge)),
                        ),
                    ]))
                })
                .collect();

            let mut st = ListState::default();
            if !hits.is_empty() {
                st.select(Some((*selected).min(hits.len() - 1)));
            }
            let list = List::new(items)
                .block(block_style(app, pal, format!("Matches ({})", hits.len()), false))
                .highlight_style(Style::default().bg(pal.sel_bg));
            frame.render_stateful_widget(list, inner[1], &mut st);

            frame.render_widget(
                Paragraph::new(" Type to filter  ↑↓ Select  Enter Run  Esc Close")
                    .style(Style::default().fg(pal.subtext).bg(pal.header_bg)),
                inner[2],
            );
        }

        Modal::Confirm {
            title,
            body,
            spec,
            confirm_label,
            destructive,
            focus_confirm,
        } => {
            let popup_w = ((area.width as usize * 72 / 100) as u16)
                .max(58)
                .min(area.width.saturating_sub(2));
            let inner_w = popup_w.saturating_sub(4).max(20) as usize;
            let exec_str = format!("Exec: {}", spec.display_cmdline());
            let mut wrapped_rows = 1usize; // blank spacer before Exec
            for l in body {
                wrapped_rows += l.chars().count().max(1).div_ceil(inner_w);
            }
            wrapped_rows += exec_str.chars().count().max(1).div_ceil(inner_w);
            let popup_h = (wrapped_rows as u16 + 6).clamp(9, area.height.saturating_sub(2));
            let popup = centered_fixed_rect(popup_w, popup_h, area);
            frame.render_widget(Clear, popup);

            let modal_title = if *destructive {
                format!("[!] {}", title)
            } else {
                title.clone()
            };
            let mut blk = block_style(app, pal, modal_title, true);
            if *destructive {
                blk = blk.border_style(Style::default().fg(pal.err));
            }
            frame.render_widget(blk, popup);

            let inner = Layout::default()
                .direction(Direction::Vertical)
                .constraints([Constraint::Min(3), Constraint::Length(1)])
                .margin(1)
                .split(popup);

            let mut lines: Vec<Line> = body
                .iter()
                .map(|l| Line::from(Span::styled(l.clone(), Style::default().fg(pal.text))))
                .collect();
            lines.push(Line::raw(""));
            lines.push(Line::from(vec![
                Span::styled("Exec: ", Style::default().fg(pal.subtext)),
                Span::styled(spec.display_cmdline(), Style::default().fg(pal.accent)),
            ]));

            frame.render_widget(
                Paragraph::new(lines).wrap(Wrap { trim: false }),
                inner[0],
            );

            let yes_style = if *destructive {
                if *focus_confirm {
                    Style::default()
                        .fg(pal.badge_fg)
                        .bg(pal.err)
                        .add_modifier(Modifier::BOLD)
                } else {
                    Style::default().fg(pal.err).add_modifier(Modifier::BOLD)
                }
            } else if *focus_confirm {
                Style::default()
                    .fg(pal.badge_fg)
                    .bg(pal.ok)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(pal.ok)
            };
            let no_style = if !*focus_confirm {
                Style::default()
                    .fg(pal.badge_fg)
                    .bg(pal.accent)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(pal.subtext)
            };
            let buttons = Line::from(vec![
                Span::raw("  "),
                Span::styled(format!(" [ {} ] ", confirm_label), yes_style),
                Span::raw("   "),
                Span::styled(" [ Cancel (n/Esc) ] ", no_style),
            ]);
            frame.render_widget(Paragraph::new(buttons), inner[1]);
        }

        Modal::Form {
            title,
            help,
            fields,
            active_field,
            error,
            ..
        } => {
            let popup_w = ((area.width as usize * 76 / 100) as u16)
                .max(62)
                .min(area.width.saturating_sub(2));
            let inner_w = popup_w.saturating_sub(4).max(20) as usize;
            let help_rows = help.chars().count().max(1).div_ceil(inner_w) as u16;
            let err_rows = if let Some(err) = error {
                (err.chars().count() + 8).div_ceil(inner_w) as u16 + 1
            } else {
                0
            };
            let popup_h = ((fields.len() as u16 * 3) + help_rows + 6 + err_rows)
                .clamp(12, area.height.saturating_sub(2));
            let popup = centered_fixed_rect(popup_w, popup_h, area);
            frame.render_widget(Clear, popup);
            frame.render_widget(block_style(app, pal, title.clone(), true), popup);

            let inner = Layout::default()
                .direction(Direction::Vertical)
                .constraints([Constraint::Min(4), Constraint::Length(1)])
                .margin(1)
                .split(popup);

            let mut lines: Vec<Line> = vec![
                Line::from(Span::styled(help.clone(), Style::default().fg(pal.subtext))),
                Line::raw(""),
            ];
            for (i, f) in fields.iter().enumerate() {
                let active = i == *active_field;
                let lbl_style = if active {
                    Style::default().fg(pal.accent).add_modifier(Modifier::BOLD)
                } else {
                    Style::default().fg(pal.subtext)
                };
                lines.push(Line::from(Span::styled(format!(" {}", f.label), lbl_style)));
                if f.value.is_empty() && !active {
                    lines.push(Line::from(Span::styled(
                        format!("  {}", f.placeholder),
                        Style::default().fg(pal.muted),
                    )));
                } else if active {
                    let chars: Vec<char> = f.value.chars().collect();
                    let cur = f.cursor.min(chars.len());
                    let before: String = chars[..cur].iter().collect();
                    let (cur_ch, after): (String, String) = if cur < chars.len() {
                        (chars[cur].to_string(), chars[cur + 1..].iter().collect())
                    } else {
                        (" ".to_string(), String::new())
                    };
                    let mut spans = vec![Span::styled("  ", Style::default().bg(pal.sel_bg))];
                    if !before.is_empty() {
                        spans.push(Span::styled(
                            before,
                            Style::default().fg(pal.text).bg(pal.sel_bg),
                        ));
                    }
                    spans.push(Span::styled(
                        cur_ch,
                        Style::default()
                            .fg(pal.badge_fg)
                            .bg(pal.accent)
                            .add_modifier(Modifier::BOLD),
                    ));
                    if !after.is_empty() {
                        spans.push(Span::styled(
                            after,
                            Style::default().fg(pal.text).bg(pal.sel_bg),
                        ));
                    }
                    if f.value.is_empty() && !f.placeholder.is_empty() {
                        spans.push(Span::styled(
                            format!("  ({})", f.placeholder),
                            Style::default().fg(pal.muted),
                        ));
                    }
                    lines.push(Line::from(spans));
                } else {
                    lines.push(Line::from(Span::styled(
                        format!("  {}", f.value),
                        Style::default().fg(pal.text),
                    )));
                }
                lines.push(Line::raw(""));
            }
            if let Some(err) = error {
                lines.push(Line::from(Span::styled(
                    format!(" Error: {}", err),
                    Style::default().fg(pal.err).add_modifier(Modifier::BOLD),
                )));
            }

            frame.render_widget(
                Paragraph::new(lines).wrap(Wrap { trim: false }),
                inner[0],
            );
            let hint = if inner[1].width >= 76 {
                " Tab/↑↓ Field  ←→/Home/End Cursor  Enter Next/Run  Ctrl+U Clear  Esc Cancel"
            } else {
                " Tab/↑↓ Field  ←→ Cursor  Enter Next/Run  Ctrl+U Clear  Esc Cancel"
            };
            frame.render_widget(
                Paragraph::new(hint).style(Style::default().fg(pal.subtext)),
                inner[1],
            );
        }

        Modal::Checklist {
            title,
            help,
            single_select,
            options,
            selected,
            error,
            ..
        } => {
            let popup = centered_rect(78, 76, area);
            frame.render_widget(Clear, popup);
            frame.render_widget(block_style(app, pal, title.clone(), true), popup);

            let constraints = if error.is_some() {
                vec![
                    Constraint::Length(2),
                    Constraint::Min(4),
                    Constraint::Length(1),
                    Constraint::Length(1),
                ]
            } else {
                vec![
                    Constraint::Length(2),
                    Constraint::Min(4),
                    Constraint::Length(1),
                ]
            };
            let inner = Layout::default()
                .direction(Direction::Vertical)
                .constraints(constraints)
                .margin(1)
                .split(popup);

            frame.render_widget(
                Paragraph::new(help.clone())
                    .style(Style::default().fg(pal.subtext))
                    .wrap(Wrap { trim: false }),
                inner[0],
            );

            let items: Vec<ListItem> = options
                .iter()
                .enumerate()
                .map(|(i, opt)| {
                    let is_sel = i == *selected;
                    let box_str = if *single_select {
                        if opt.checked { "(●)" } else { "( )" }
                    } else if opt.checked {
                        "[✓]"
                    } else {
                        "[ ]"
                    };
                    let row_style = if is_sel {
                        Style::default().fg(pal.text).add_modifier(Modifier::BOLD)
                    } else {
                        Style::default().fg(pal.text)
                    };
                    let line1 = Line::from(vec![
                        Span::styled(
                            if is_sel {
                                if app.ascii { " > " } else { " » " }
                            } else {
                                "   "
                            },
                            Style::default().fg(pal.accent),
                        ),
                        Span::styled(
                            format!("{} ", box_str),
                            Style::default().fg(if opt.checked { pal.ok } else { pal.muted }),
                        ),
                        Span::styled(opt.label.clone(), row_style),
                    ]);
                    let line2 = Line::from(Span::styled(
                        format!("       {}", opt.detail),
                        Style::default().fg(pal.subtext),
                    ));
                    ListItem::new(vec![line1, line2])
                })
                .collect();

            let mut st = ListState::default();
            if !options.is_empty() {
                st.select(Some((*selected).min(options.len() - 1)));
            }
            frame.render_stateful_widget(
                List::new(items).highlight_style(Style::default().bg(pal.sel_bg)),
                inner[1],
                &mut st,
            );

            if let Some(err) = error {
                frame.render_widget(
                    Paragraph::new(format!(" Error: {}", err))
                        .style(Style::default().fg(pal.err).add_modifier(Modifier::BOLD)),
                    inner[2],
                );
                frame.render_widget(
                    Paragraph::new(" ↑↓/jk Move   Space Toggle   Enter Continue   Esc Cancel")
                        .style(Style::default().fg(pal.subtext)),
                    inner[3],
                );
            } else {
                frame.render_widget(
                    Paragraph::new(" ↑↓/jk Move   Space Toggle   Enter Continue   Esc Cancel")
                        .style(Style::default().fg(pal.subtext)),
                    inner[2],
                );
            }
        }

        Modal::Picker {
            title,
            help,
            options,
            selected,
            ..
        } => {
            let popup_w = ((area.width as usize * 84 / 100) as u16)
                .max(68)
                .min(area.width.saturating_sub(2));
            let inner_w = popup_w.saturating_sub(4).max(20) as usize;
            let help_h = (help.chars().count().max(1).div_ceil(inner_w) as u16).clamp(1, 3);
            let popup_h = (options.len() as u16 + help_h + 6).clamp(12, area.height.saturating_sub(2));
            let popup = centered_fixed_rect(popup_w, popup_h, area);
            frame.render_widget(Clear, popup);
            let inner = Layout::default()
                .direction(Direction::Vertical)
                .constraints([
                    Constraint::Length(help_h),
                    Constraint::Min(4),
                    Constraint::Length(1),
                ])
                .margin(1)
                .split(popup);

            frame.render_widget(block_style(app, pal, title.clone(), true), popup);
            frame.render_widget(
                Paragraph::new(help.clone())
                    .style(Style::default().fg(pal.subtext))
                    .wrap(Wrap { trim: false }),
                inner[0],
            );

            let id_w = options
                .iter()
                .map(|(id, _)| id.chars().count())
                .max()
                .unwrap_or(10)
                .clamp(8, 18);
            let label_max = inner_w.saturating_sub(id_w + 5);
            let items: Vec<ListItem> = options
                .iter()
                .enumerate()
                .map(|(i, (id, label))| {
                    let is_sel = i == *selected;
                    let fit_label = truncate_str(label, label_max, app.ascii);
                    ListItem::new(Line::from(vec![
                        Span::styled(
                            if is_sel {
                                if app.ascii { "> " } else { "» " }
                            } else {
                                "  "
                            },
                            Style::default().fg(pal.accent),
                        ),
                        Span::styled(
                            format!("{:<width$} ", id, width = id_w),
                            Style::default().fg(pal.accent_alt).add_modifier(if is_sel {
                                Modifier::BOLD
                            } else {
                                Modifier::empty()
                            }),
                        ),
                        Span::styled(fit_label, Style::default().fg(pal.text)),
                    ]))
                })
                .collect();
            let mut st = ListState::default();
            st.select(Some(*selected));
            frame.render_stateful_widget(
                List::new(items).highlight_style(Style::default().bg(pal.sel_bg)),
                inner[1],
                &mut st,
            );
            frame.render_widget(
                Paragraph::new(" ↑↓/jk Select   Enter Run   Esc Cancel")
                    .style(Style::default().fg(pal.subtext)),
                inner[2],
            );
        }

        Modal::Pager {
            output,
            scroll,
            filter,
            filtering,
        } => {
            let popup = centered_rect(88, 84, area);
            frame.render_widget(Clear, popup);
            let inner = Layout::default()
                .direction(Direction::Vertical)
                .constraints([Constraint::Length(2), Constraint::Min(5), Constraint::Length(1)])
                .margin(1)
                .split(popup);

            let status_color = if output.exit_code == 0 { pal.ok } else { pal.err };
            let title = format!(
                "{} · exit {} ({:.0}ms)",
                output.title,
                output.exit_code,
                output.duration.as_secs_f64() * 1000.0
            );
            frame.render_widget(block_style(app, pal, title, true), popup);

            let needle = filter.trim().to_lowercase();
            let filtered: Vec<&String> = if needle.is_empty() {
                output.lines.iter().collect()
            } else {
                output
                    .lines
                    .iter()
                    .filter(|l| l.to_lowercase().contains(&needle))
                    .collect()
            };

            let mut meta_lines = vec![Line::from(vec![
                Span::styled("cmd: ", Style::default().fg(pal.subtext)),
                Span::styled(&output.cmdline, Style::default().fg(status_color)),
            ])];
            if *filtering || !filter.is_empty() {
                meta_lines.push(Line::from(vec![
                    Span::styled("filter: /", Style::default().fg(pal.accent)),
                    Span::styled(
                        format!("{}{}", filter, if *filtering { "_" } else { "" }),
                        Style::default().fg(pal.text).add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(
                        format!("  ({} / {} lines)", filtered.len(), output.lines.len()),
                        Style::default().fg(pal.subtext),
                    ),
                ]));
            }
            frame.render_widget(Paragraph::new(meta_lines), inner[0]);

            let view_h = (inner[1].height as usize).max(1);
            let clamped_scroll = (*scroll).min(filtered.len().saturating_sub(view_h));
            let content_lines: Vec<Line> = filtered
                .iter()
                .skip(clamped_scroll)
                .map(|l| Line::from(Span::styled((*l).clone(), Style::default().fg(pal.text))))
                .collect();
            let body = Paragraph::new(content_lines).wrap(Wrap { trim: false });
            frame.render_widget(body, inner[1]);

            let footer = if *filtering {
                " Type filter text  Backspace Del  Enter Keep Filter  Esc Clear & Exit Filter".to_string()
            } else {
                format!(
                    " Line {}/{}  ↑↓/jk Scroll  PgUp/PgDn  / Filter  g/G Top/End  Esc/Enter/q Close",
                    (clamped_scroll + 1).min(filtered.len().max(1)),
                    filtered.len()
                )
            };
            frame.render_widget(
                Paragraph::new(footer).style(Style::default().fg(pal.subtext).bg(pal.header_bg)),
                inner[2],
            );
        }
    }
}

fn truncate_str(s: &str, max_chars: usize, ascii: bool) -> String {
    if max_chars <= 3 {
        return String::new();
    }
    let count = s.chars().count();
    if count <= max_chars {
        return s.to_string();
    }
    let ell = if ascii { "..." } else { "…" };
    let take = max_chars.saturating_sub(ell.chars().count());
    let mut out: String = s.chars().take(take).collect();
    out.push_str(ell);
    out
}

fn badge_color(pal: Palette, badge: ItemBadge) -> Color {
    match badge {
        ItemBadge::Submenu => pal.accent,
        ItemBadge::Live => pal.ok,
        ItemBadge::Tty => pal.accent_alt,
        ItemBadge::Sudo => pal.warn,
        ItemBadge::SudoTty => pal.gpu,
        ItemBadge::Write => pal.warn,
        ItemBadge::ReadOnly => pal.subtext,
    }
}

fn kv(pal: Palette, label: &str, value: &str, val_color: Color) -> Line<'static> {
    Line::from(vec![
        Span::styled(format!("  {:<15} ", label), Style::default().fg(pal.subtext)),
        Span::styled(value.to_string(), Style::default().fg(val_color)),
    ])
}

fn centered_fixed_rect(w: u16, h: u16, r: Rect) -> Rect {
    let cw = w.min(r.width.max(1));
    let ch = h.min(r.height.max(1));
    let x = r.x + r.width.saturating_sub(cw) / 2;
    let y = r.y + r.height.saturating_sub(ch) / 2;
    Rect::new(x, y, cw, ch)
}

fn section_hdr(pal: Palette, title: &str) -> Line<'static> {
    Line::from(Span::styled(
        format!(" {} ", title),
        Style::default().fg(pal.accent).add_modifier(Modifier::BOLD),
    ))
}

fn bullet(pal: Palette, label: &str, desc: &str) -> Line<'static> {
    Line::from(vec![
        Span::styled(format!("  • {:<14} ", label), Style::default().fg(pal.text)),
        Span::styled(desc.to_string(), Style::default().fg(pal.subtext)),
    ])
}

fn centered_rect(percent_x: u16, percent_y: u16, r: Rect) -> Rect {
    let vert = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Percentage((100 - percent_y) / 2),
            Constraint::Percentage(percent_y),
            Constraint::Percentage((100 - percent_y) / 2),
        ])
        .split(r);
    Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage((100 - percent_x) / 2),
            Constraint::Percentage(percent_x),
            Constraint::Percentage((100 - percent_x) / 2),
        ])
        .split(vert[1])[1]
}
