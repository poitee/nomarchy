use crate::actions::{
    ActionOutcome, ChecklistKind, ChecklistOption, FormField, FormKind, PickerKind,
    prepare_action, submit_checklist, submit_form, submit_picker,
};
use crate::menu::{
    ActionId, FlattenedAction, MenuId, MenuItem, MenuTarget, all_actions, menu_items, menu_title,
};
use crate::system::{CommandOutput, CommandSpec, HostSnapshot, PerfHistory, probe_host};
use crate::theme::{ThemeId, load_saved_theme, save_theme};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewMode {
    Menu,
    PerfGraphs,
}

#[derive(Debug, Clone)]
pub enum Modal {
    Search {
        query: String,
        selected: usize,
        all: Vec<FlattenedAction>,
    },
    Confirm {
        title: String,
        body: Vec<String>,
        spec: CommandSpec,
        focus_confirm: bool,
    },
    Form {
        kind: FormKind,
        title: String,
        help: String,
        fields: Vec<FormField>,
        active_field: usize,
        error: Option<String>,
    },
    Checklist {
        kind: ChecklistKind,
        title: String,
        help: String,
        single_select: bool,
        options: Vec<ChecklistOption>,
        selected: usize,
        error: Option<String>,
    },
    Picker {
        kind: PickerKind,
        title: String,
        help: String,
        options: Vec<(String, String)>,
        selected: usize,
    },
    Pager {
        output: CommandOutput,
        scroll: usize,
    },
}

pub struct App {
    pub host: HostSnapshot,
    pub perf: PerfHistory,
    pub mode: ViewMode,
    pub nav_stack: Vec<(MenuId, usize)>,
    pub modal: Option<Modal>,
    pub toast: Option<(String, bool)>, // (message, is_error)
    pub busy_label: Option<String>,
    pub pending_exec: Option<CommandSpec>,
    pub read_only: bool,
    pub demo: bool,
    pub ascii: bool,
    pub theme: ThemeId,
    pub should_quit: bool,
}

impl App {
    pub fn new(demo: bool, read_only: bool, ascii: bool, start_perf: bool) -> Self {
        let host = if demo {
            HostSnapshot::demo()
        } else {
            probe_host()
        };
        let mut perf = PerfHistory::new(60);
        if demo {
            perf.seed_demo();
        } else {
            let gpu_busy = host.gpus.first().and_then(|g| g.busy_pct);
            perf.sample_live(host.mem_pct(), gpu_busy);
        }
        Self {
            host,
            perf,
            mode: if start_perf {
                ViewMode::PerfGraphs
            } else {
                ViewMode::Menu
            },
            nav_stack: vec![(MenuId::Root, 0)],
            modal: None,
            toast: None,
            busy_label: None,
            pending_exec: None,
            read_only,
            demo,
            ascii,
            theme: load_saved_theme(),
            should_quit: false,
        }
    }

    pub fn current_menu(&self) -> MenuId {
        self.nav_stack.last().map(|(m, _)| *m).unwrap_or(MenuId::Root)
    }

    pub fn current_index(&self) -> usize {
        self.nav_stack.last().map(|(_, i)| *i).unwrap_or(0)
    }

    pub fn set_current_index(&mut self, idx: usize) {
        if let Some((_, cur)) = self.nav_stack.last_mut() {
            *cur = idx;
        }
    }

    pub fn current_items(&self) -> &'static [MenuItem] {
        menu_items(self.current_menu())
    }

    pub fn highlighted_item(&self) -> Option<&'static MenuItem> {
        let items = self.current_items();
        items.get(self.current_index())
    }

    pub fn breadcrumbs(&self) -> Vec<&'static str> {
        self.nav_stack.iter().map(|(m, _)| menu_title(*m)).collect()
    }

    pub fn refresh_host(&mut self) {
        if !self.demo {
            self.host = probe_host();
        }
        self.toast = Some(("Telemetry refreshed".into(), false));
    }

    pub fn tick_perf(&mut self) {
        if self.demo {
            self.perf.sample_demo();
        } else {
            self.host.refresh_fast_metrics();
            let gpu_busy = self.host.gpus.first().and_then(|g| g.busy_pct);
            self.perf.sample_live(self.host.mem_pct(), gpu_busy);
        }
    }

    pub fn apply_command_output(&mut self, output: CommandOutput) {
        let ok = output.exit_code == 0;
        self.toast = Some((
            format!(
                "{} finished (exit {})",
                output.title, output.exit_code
            ),
            !ok,
        ));
        self.modal = Some(Modal::Pager { output, scroll: 0 });
    }

    pub fn handle_key(&mut self, key: KeyEvent) {
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            self.should_quit = true;
            return;
        }

        if self.modal.is_some() {
            self.handle_modal_key(key);
            return;
        }

        match self.mode {
            ViewMode::PerfGraphs => self.handle_perf_key(key),
            ViewMode::Menu => self.handle_menu_key(key),
        }
    }

    fn handle_perf_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Esc | KeyCode::Char('q') | KeyCode::Backspace | KeyCode::Char('h') => {
                self.mode = ViewMode::Menu;
            }
            KeyCode::Char('r') => {
                self.perf.clear();
                self.refresh_host();
            }
            KeyCode::Char('b') => self.trigger_action(ActionId::LaunchBtop),
            KeyCode::Char('n') => self.trigger_action(ActionId::LaunchNvtop),
            KeyCode::Char('a') => self.trigger_action(ActionId::LaunchAmdgpuTop),
            KeyCode::Char('s') => self.trigger_action(ActionId::LaunchNetMonitor),
            KeyCode::Char('/') => self.open_search(),
            _ => {}
        }
    }

    fn handle_menu_key(&mut self, key: KeyEvent) {
        let items = self.current_items();
        let len = items.len();
        let idx = self.current_index();

        match key.code {
            KeyCode::Char('q') => {
                self.should_quit = true;
            }
            KeyCode::Down | KeyCode::Char('j') => {
                if len > 0 {
                    self.set_current_index((idx + 1) % len);
                }
            }
            KeyCode::Up | KeyCode::Char('k') => {
                if len > 0 {
                    self.set_current_index((idx + len - 1) % len);
                }
            }
            KeyCode::Home => self.set_current_index(0),
            KeyCode::End => {
                if len > 0 {
                    self.set_current_index(len - 1);
                }
            }
            KeyCode::Enter | KeyCode::Right | KeyCode::Char('l') => {
                if let Some(item) = items.get(idx) {
                    self.activate_item(*item);
                }
            }
            KeyCode::Esc | KeyCode::Left | KeyCode::Backspace | KeyCode::Char('h') => {
                if self.nav_stack.len() > 1 {
                    self.nav_stack.pop();
                } else if key.code == KeyCode::Esc {
                    self.toast = Some(("Press 'q' to quit Nomarchy".into(), false));
                }
            }
            KeyCode::Char('/') => self.open_search(),
            KeyCode::Char('g') => {
                self.mode = ViewMode::PerfGraphs;
                self.toast = None;
            }
            KeyCode::Char('t') => {
                self.theme = self.theme.next();
                if !self.demo {
                    let _ = save_theme(self.theme);
                }
                self.toast = Some((format!("Theme: {}", self.theme.name()), false));
            }
            KeyCode::Char('r') => self.refresh_host(),
            KeyCode::Char(c) if ('1'..='9').contains(&c) => {
                let target_idx = (c as usize) - ('1' as usize);
                if let Some(item) = items.get(target_idx) {
                    self.set_current_index(target_idx);
                    self.activate_item(*item);
                }
            }
            _ => {}
        }
    }

    fn open_search(&mut self) {
        self.modal = Some(Modal::Search {
            query: String::new(),
            selected: 0,
            all: all_actions(),
        });
    }

    fn activate_item(&mut self, item: MenuItem) {
        self.toast = None;
        match item.target {
            MenuTarget::Submenu(sub) => {
                self.nav_stack.push((sub, 0));
            }
            MenuTarget::Action(action) => self.trigger_action(action),
        }
    }

    pub fn trigger_action(&mut self, action: ActionId) {
        let outcome = prepare_action(action, &self.host);
        self.apply_outcome(outcome);
    }

    fn apply_outcome(&mut self, outcome: ActionOutcome) {
        match outcome {
            ActionOutcome::OpenPerfGraphs => {
                self.mode = ViewMode::PerfGraphs;
            }
            ActionOutcome::RunCommand(spec) => {
                self.queue_exec(spec);
            }
            ActionOutcome::Confirm { title, body, spec } => {
                self.modal = Some(Modal::Confirm {
                    title,
                    body,
                    spec,
                    focus_confirm: true,
                });
            }
            ActionOutcome::ShowText(output) => {
                self.modal = Some(Modal::Pager { output, scroll: 0 });
            }
            ActionOutcome::OpenForm {
                kind,
                title,
                help,
                fields,
            } => {
                self.modal = Some(Modal::Form {
                    kind,
                    title,
                    help,
                    fields,
                    active_field: 0,
                    error: None,
                });
            }
            ActionOutcome::OpenChecklist {
                kind,
                title,
                help,
                single_select,
                options,
            } => {
                self.modal = Some(Modal::Checklist {
                    kind,
                    title,
                    help,
                    single_select,
                    options,
                    selected: 0,
                    error: None,
                });
            }
            ActionOutcome::OpenPicker {
                kind,
                title,
                help,
                options,
            } => {
                self.modal = Some(Modal::Picker {
                    kind,
                    title,
                    help,
                    options,
                    selected: 0,
                });
            }
            ActionOutcome::SetTheme(theme) => {
                self.theme = theme;
                self.toast = Some((format!("Theme set to {}", theme.name()), false));
            }
        }
    }

    fn queue_exec(&mut self, spec: CommandSpec) {
        if self.read_only && spec.mutating {
            self.toast = Some((
                format!("Blocked in --read-only mode: {}", spec.title),
                true,
            ));
            return;
        }
        if self.demo {
            let simulated = CommandOutput {
                title: format!("{} (demo mode)", spec.title),
                cmdline: spec.display_cmdline(),
                exit_code: 0,
                duration: std::time::Duration::from_millis(42),
                lines: vec![
                    "[demo mode] Live command execution is disabled when running with --demo."
                        .into(),
                    String::new(),
                    format!("Would execute: {}", spec.display_cmdline()),
                    format!(
                        "Mode: {} | Sudo: {} | Mutating: {}",
                        if spec.interactive { "interactive TTY" } else { "captured pager" },
                        spec.needs_sudo,
                        spec.mutating
                    ),
                ],
            };
            self.modal = Some(Modal::Pager {
                output: simulated,
                scroll: 0,
            });
            return;
        }
        self.pending_exec = Some(spec);
    }

    fn handle_modal_key(&mut self, key: KeyEvent) {
        let Some(mut modal) = self.modal.take() else {
            return;
        };

        match &mut modal {
            Modal::Search {
                query,
                selected,
                all,
            } => {
                let matches = filter_actions(all, query);
                match key.code {
                    KeyCode::Esc => {
                        return;
                    }
                    KeyCode::Down => {
                        if !matches.is_empty() {
                            *selected = (*selected + 1) % matches.len();
                        }
                    }
                    KeyCode::Up => {
                        if !matches.is_empty() {
                            *selected = (*selected + matches.len() - 1) % matches.len();
                        }
                    }
                    KeyCode::Backspace => {
                        query.pop();
                        *selected = 0;
                    }
                    KeyCode::Char(c) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
                        query.push(c);
                        *selected = 0;
                    }
                    KeyCode::Enter => {
                        if let Some(hit) = matches.get(*selected) {
                            let action = hit.action;
                            self.trigger_action(action);
                            return;
                        }
                    }
                    _ => {}
                }
                self.modal = Some(modal);
            }

            Modal::Confirm {
                spec,
                focus_confirm,
                ..
            } => match key.code {
                KeyCode::Esc | KeyCode::Char('n') | KeyCode::Char('q') => {}
                KeyCode::Tab | KeyCode::Left | KeyCode::Right | KeyCode::Char('h') | KeyCode::Char('l') => {
                    *focus_confirm = !*focus_confirm;
                    self.modal = Some(modal);
                }
                KeyCode::Char('y') => {
                    let chosen = spec.clone();
                    self.queue_exec(chosen);
                }
                KeyCode::Enter => {
                    if *focus_confirm {
                        let chosen = spec.clone();
                        self.queue_exec(chosen);
                    }
                }
                _ => {
                    self.modal = Some(modal);
                }
            },

            Modal::Form {
                kind,
                fields,
                active_field,
                error,
                ..
            } => match key.code {
                KeyCode::Esc => {}
                KeyCode::Tab | KeyCode::Down => {
                    if !fields.is_empty() {
                        *active_field = (*active_field + 1) % fields.len();
                    }
                    self.modal = Some(modal);
                }
                KeyCode::BackTab | KeyCode::Up => {
                    if !fields.is_empty() {
                        *active_field = (*active_field + fields.len() - 1) % fields.len();
                    }
                    self.modal = Some(modal);
                }
                KeyCode::Backspace => {
                    if let Some(f) = fields.get_mut(*active_field) {
                        f.value.pop();
                    }
                    *error = None;
                    self.modal = Some(modal);
                }
                KeyCode::Char('u') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                    if let Some(f) = fields.get_mut(*active_field) {
                        f.value.clear();
                    }
                    *error = None;
                    self.modal = Some(modal);
                }
                KeyCode::Char('w') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                    if let Some(f) = fields.get_mut(*active_field) {
                        let trimmed = f.value.trim_end();
                        if let Some(pos) = trimmed.rfind(char::is_whitespace) {
                            f.value.truncate(pos + 1);
                        } else {
                            f.value.clear();
                        }
                    }
                    *error = None;
                    self.modal = Some(modal);
                }
                KeyCode::Char(c) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
                    if let Some(f) = fields.get_mut(*active_field) {
                        f.value.push(c);
                    }
                    *error = None;
                    self.modal = Some(modal);
                }
                KeyCode::Enter => {
                    if *active_field + 1 < fields.len() {
                        *active_field += 1;
                        self.modal = Some(modal);
                    } else {
                        match submit_form(kind, fields) {
                            Ok(outcome) => self.apply_outcome(outcome),
                            Err(msg) => {
                                *error = Some(msg);
                                self.modal = Some(modal);
                            }
                        }
                    }
                }
                _ => {
                    self.modal = Some(modal);
                }
            },

            Modal::Checklist {
                kind,
                single_select,
                options,
                selected,
                error,
                ..
            } => {
                let len = options.len();
                match key.code {
                    KeyCode::Esc | KeyCode::Char('q') => {}
                    KeyCode::Down | KeyCode::Char('j') => {
                        if len > 0 {
                            *selected = (*selected + 1) % len;
                        }
                        self.modal = Some(modal);
                    }
                    KeyCode::Up | KeyCode::Char('k') => {
                        if len > 0 {
                            *selected = (*selected + len - 1) % len;
                        }
                        self.modal = Some(modal);
                    }
                    KeyCode::Char(' ') => {
                        if *single_select {
                            for (i, o) in options.iter_mut().enumerate() {
                                o.checked = i == *selected;
                            }
                        } else if let Some(opt) = options.get_mut(*selected) {
                            opt.checked = !opt.checked;
                        }
                        *error = None;
                        self.modal = Some(modal);
                    }
                    KeyCode::Enter => {
                        if *single_select {
                            for (i, o) in options.iter_mut().enumerate() {
                                o.checked = i == *selected;
                            }
                        }
                        match submit_checklist(kind, options) {
                            Ok(outcome) => self.apply_outcome(outcome),
                            Err(msg) => {
                                *error = Some(msg);
                                self.modal = Some(modal);
                            }
                        }
                    }
                    _ => {
                        self.modal = Some(modal);
                    }
                }
            }

            Modal::Picker {
                kind,
                options,
                selected,
                ..
            } => {
                let len = options.len();
                match key.code {
                    KeyCode::Esc | KeyCode::Char('q') => {}
                    KeyCode::Down | KeyCode::Char('j') => {
                        if len > 0 {
                            *selected = (*selected + 1) % len;
                        }
                        self.modal = Some(modal);
                    }
                    KeyCode::Up | KeyCode::Char('k') => {
                        if len > 0 {
                            *selected = (*selected + len - 1) % len;
                        }
                        self.modal = Some(modal);
                    }
                    KeyCode::Enter => {
                        if let Some((id, _)) = options.get(*selected) {
                            let id = id.clone();
                            let kind_clone = kind.clone();
                            if let Some(outcome) = submit_picker(&kind_clone, &id) {
                                self.apply_outcome(outcome);
                            }
                        }
                    }
                    _ => {
                        self.modal = Some(modal);
                    }
                }
            }

            Modal::Pager { output, scroll } => {
                let max_scroll = output.lines.len().saturating_sub(1);
                match key.code {
                    KeyCode::Esc | KeyCode::Char('q') | KeyCode::Enter => {}
                    KeyCode::Down | KeyCode::Char('j') => {
                        *scroll = (*scroll + 1).min(max_scroll);
                        self.modal = Some(modal);
                    }
                    KeyCode::Up | KeyCode::Char('k') => {
                        *scroll = scroll.saturating_sub(1);
                        self.modal = Some(modal);
                    }
                    KeyCode::PageDown | KeyCode::Char(' ') => {
                        *scroll = (*scroll + 15).min(max_scroll);
                        self.modal = Some(modal);
                    }
                    KeyCode::PageUp => {
                        *scroll = scroll.saturating_sub(15);
                        self.modal = Some(modal);
                    }
                    KeyCode::Char('g') | KeyCode::Home => {
                        *scroll = 0;
                        self.modal = Some(modal);
                    }
                    KeyCode::Char('G') | KeyCode::End => {
                        *scroll = max_scroll;
                        self.modal = Some(modal);
                    }
                    _ => {
                        self.modal = Some(modal);
                    }
                }
            }
        }
    }
}

pub fn filter_actions<'a>(all: &'a [FlattenedAction], query: &str) -> Vec<&'a FlattenedAction> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return all.iter().collect();
    }
    let tokens: Vec<&str> = q.split_whitespace().collect();
    let mut scored: Vec<(u8, &'a FlattenedAction)> = all
        .iter()
        .filter_map(|item| {
            let title_l = item.title.to_lowercase();
            let sec_l = item.section.to_lowercase();
            let sub_l = item.subtitle.to_lowercase();
            let hay = format!("{} {} {}", sec_l, title_l, sub_l);
            if !tokens.iter().all(|t| hay.contains(t)) {
                return None;
            }
            let rank = if tokens.iter().all(|t| title_l.contains(t)) {
                0
            } else if tokens.iter().all(|t| sec_l.contains(t)) {
                1
            } else {
                2
            };
            Some((rank, item))
        })
        .collect();
    scored.sort_by_key(|(rank, _)| *rank);
    scored.into_iter().map(|(_, item)| item).collect()
}
