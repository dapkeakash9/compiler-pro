use crate::backend::{
    BackendEvent, BackendState, DebugCommand, DebugStartRequest, RunRequest,
    check_update, create_project_file, create_project_folder, delete_project_file, install_update,
    is_supported_source_ext, kill_active_process, list_project_files, open_github_url,
    open_projects_folder, open_terminal, rename_project_file, send_active_stdin_eof,
    send_debug_command, start_debug, start_run, write_active_stdin,
};
use crate::editor::{EDITOR_AREA_TAG, EditorViewState, paint_editor};
use crate::state::{
    BreakpointPayload, ConfirmAction, DEFAULT_C_CODE, DEFAULT_CPP_CODE, DebugFrame,
    DebugLocalVar, Diagnostic, DrawerMode, OutputPanel, PersistedState, ProjectFileEntry,
    RenameKind, RunHistoryEntry, Settings, SourceFilePayload, StatusKind, Tab, UpdateUiState,
    detect_lang_from_filename, format_local_time, is_header_file, parse_diagnostics,
    resolve_palette_colors,
};
use crate::ui_shell;
use cpui::{
    App, Appearance, Color, FileDialog, Frame, Key, Rect, Shortcut, Theme, Ui, Window,
};
use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::path::Path;
use std::sync::mpsc::Receiver;
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

pub struct CompilerProApp {
    pub backend: Arc<BackendState>,
    pub rx: Receiver<BackendEvent>,
    pub tabs: Vec<Tab>,
    pub active_tab_id: String,
    pub theme_dark: bool,
    pub settings: Settings,
    pub settings_draft: Settings,
    pub history: Vec<RunHistoryEntry>,
    pub breakpoints: HashMap<String, BTreeSet<u32>>,
    pub diagnostics: Vec<Diagnostic>,
    pub open_output_tabs: Vec<OutputPanel>,
    pub active_output_panel: OutputPanel,
    pub drawer_mode: Option<DrawerMode>,
    pub project_files: Vec<ProjectFileEntry>,
    pub split_right_width: f32,
    pub split_percent: f32,
    pub editor: EditorViewState,

    // Run & Console
    pub active_run_id: Option<String>,
    pub run_counter: u64,
    pub running: bool,
    pub console_stdout: String,
    pub console_stderr: String,
    pub interactive_stdin: String,
    pub stdin_text: String,
    pub cli_args: String,
    pub exec_time_text: String,
    pub exec_badge: Option<StatusKind>,
    pub build_log_cmd: String,
    pub build_log_status: Option<(bool, u128)>,
    pub build_log_diag: String,
    pub status_kind: StatusKind,
    pub status_text: String,

    // Debugger
    pub debugging: bool,
    pub debug_paused: bool,
    pub debug_line: Option<(String, usize)>,
    pub debug_banner: String,
    pub debug_locals: Vec<DebugLocalVar>,
    pub debug_frames: Vec<DebugFrame>,
    pub debug_eval_input: String,
    pub debug_eval_out: String,

    // Find & Replace
    pub find_open: bool,
    pub find_query: String,
    pub replace_query: String,
    pub find_focus_req: bool,
    pub replace_focus_req: bool,

    // Modals
    pub rename_mode: Option<RenameKind>,
    pub rename_input: String,
    pub rename_focus_req: bool,
    pub gotoline_input: String,
    pub gotoline_focus_req: bool,
    pub confirm_action: Option<ConfirmAction>,
    pub confirm_message: String,
    pub update_state: UpdateUiState,

    // Internal flags
    pub pending_save_after: Option<(String, ConfirmAction)>,
    pub save_dirty_at: Option<Instant>,
    pub force_closing: bool,
    pub request_exit_now: bool,
    pub startup_update_checked: bool,
    pub pending_open_dialog: Option<&'static str>,
    pub pending_theme_sync: bool,
    pub pending_save_chain: Option<ConfirmAction>,
    pub expanded_project_dirs: BTreeSet<String>,
    pub recent_files: Vec<String>,
    pub closed_tabs: Vec<Tab>,
    pub diag_cursor: Option<usize>,
    pub last_window_size: (u32, u32),
    pub last_window_maximized: bool,
}

impl CompilerProApp {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        let backend = BackendState::new(tx);

        let mut app = Self {
            backend: backend.clone(),
            rx,
            tabs: vec![Tab::new_default()],
            active_tab_id: "tab-1".to_string(),
            theme_dark: false,
            settings: Settings::default(),
            settings_draft: Settings::default(),
            history: Vec::new(),
            breakpoints: HashMap::new(),
            diagnostics: Vec::new(),
            open_output_tabs: Vec::new(),
            active_output_panel: OutputPanel::Console,
            drawer_mode: None,
            project_files: Vec::new(),
            split_right_width: 480.0,
            split_percent: 58.0,
            editor: EditorViewState::default(),

            active_run_id: None,
            run_counter: 1,
            running: false,
            console_stdout: String::new(),
            console_stderr: String::new(),
            interactive_stdin: String::new(),
            stdin_text: String::new(),
            cli_args: String::new(),
            exec_time_text: String::new(),
            exec_badge: None,
            build_log_cmd: String::new(),
            build_log_status: None,
            build_log_diag: String::new(),
            status_kind: StatusKind::Ready,
            status_text: "Ready".to_string(),

            debugging: false,
            debug_paused: false,
            debug_line: None,
            debug_banner: "Click the line-number gutter to toggle breakpoints, then press Debug (F6).".to_string(),
            debug_locals: Vec::new(),
            debug_frames: Vec::new(),
            debug_eval_input: String::new(),
            debug_eval_out: String::new(),

            find_open: false,
            find_query: String::new(),
            replace_query: String::new(),
            find_focus_req: false,
            replace_focus_req: false,

            rename_mode: None,
            rename_input: String::new(),
            rename_focus_req: false,
            gotoline_input: "1".to_string(),
            gotoline_focus_req: false,
            confirm_action: None,
            confirm_message: String::new(),
            update_state: UpdateUiState::default(),

            pending_save_after: None,
            save_dirty_at: None,
            force_closing: false,
            request_exit_now: false,
            startup_update_checked: false,
            pending_open_dialog: None,
            pending_theme_sync: true,
            pending_save_chain: None,
            expanded_project_dirs: BTreeSet::new(),
            recent_files: Vec::new(),
            closed_tabs: Vec::new(),
            diag_cursor: None,
            last_window_size: (1240, 780),
            last_window_maximized: false,
        };

        app.load_persisted_state();

        // Open startup CLI files if passed
        let startup_files = backend.paths.startup_files.clone();
        for p in startup_files {
            app.open_path(&p);
        }

        if !backend.compiler_info.found {
            app.console_stderr =
                "Portable GCC/G++ compiler was not found in compiler/ folder.\n".to_string();
        }

        app.project_files = list_project_files(&backend.paths.projects_dir);
        let init_content = app.active_tab().content.clone();
        app.editor.cached.ensure(&init_content);
        app
    }

    pub fn build_themes(settings: &Settings) -> (Theme, Theme) {
        let pal = resolve_palette_colors(settings);
        let light = Theme {
            background: Color::hex(0xffffff),
            foreground: Color::hex(0x0f172a),
            surface: Color::hex(0xffffff),
            muted: Color::hex(0xf1f5f9),
            muted_foreground: Color::hex(0x64748b),
            border: Color::hex(0xdde3ec),
            border_strong: Color::hex(0xcbd5e1),
            ..Theme::light().with_accent(pal.accent_light)
        };
        let dark = Theme {
            background: Color::hex(0x0f172a),
            foreground: Color::hex(0xe2e8f0),
            surface: Color::hex(0x162033),
            muted: Color::hex(0x090e1a),
            muted_foreground: Color::hex(0x94a3b8),
            border: Color::hex(0x1e293b),
            border_strong: Color::hex(0x334155),
            ..Theme::dark().with_accent(pal.accent_dark)
        };
        (light, dark)
    }

    fn load_persisted_state(&mut self) {
        let Ok(raw) = fs::read_to_string(&self.backend.paths.state_file) else {
            return;
        };
        let Ok(mut s) = serde_json::from_str::<PersistedState>(&raw) else {
            return;
        };
        if !s.tabs.is_empty() {
            for t in &mut s.tabs {
                let lower = t.name.to_ascii_lowercase();
                if t.saved_path.is_none() && lower.starts_with("untitled ") {
                    t.dirty = true;
                }
            }
            self.tabs = s.tabs;
        }
        if self.tabs.iter().any(|t| t.id == s.active_tab_id) {
            self.active_tab_id = s.active_tab_id;
        } else if let Some(first) = self.tabs.first() {
            self.active_tab_id = first.id.clone();
        }
        self.theme_dark = s.theme == "dark";
        self.settings = s.settings;
        self.settings.font_size = self.settings.font_size.clamp(11.0, 26.0);
        if self.settings.tab_size == 0 {
            self.settings.tab_size = 4;
        }
        self.history = s.history;
        self.breakpoints = s
            .breakpoints
            .into_iter()
            .map(|(k, v)| (k.to_ascii_lowercase(), v.into_iter().collect()))
            .collect();
        let mut panels = Vec::new();
        for p in &s.open_output_tabs {
            match p.as_str() {
                "io" => panels.push(OutputPanel::Io),
                "build" => panels.push(OutputPanel::Build),
                "debug" => panels.push(OutputPanel::Debug),
                _ => {}
            }
        }
        self.open_output_tabs = panels;
        self.split_percent = s.split_percent.clamp(25.0, 80.0);
        self.split_right_width = (1240.0 * (100.0 - self.split_percent) / 100.0).clamp(240.0, 760.0);
        self.stdin_text = s.stdin_text;
        self.cli_args = s.cli_args;
        self.recent_files = s
            .recent_files
            .into_iter()
            .filter(|p| !p.trim().is_empty())
            .take(12)
            .collect();
        if s.window_width >= 820 && s.window_height >= 520 {
            self.last_window_size = (s.window_width, s.window_height);
        }
        self.last_window_maximized = s.window_maximized;
    }

    pub fn save_state_now(&self) {
        let open_tabs: Vec<String> = self
            .open_output_tabs
            .iter()
            .map(|p| match p {
                OutputPanel::Console => "console".to_string(),
                OutputPanel::Io => "io".to_string(),
                OutputPanel::Build => "build".to_string(),
                OutputPanel::Debug => "debug".to_string(),
            })
            .collect();

        let bp_map: HashMap<String, Vec<u32>> = self
            .breakpoints
            .iter()
            .map(|(k, v)| (k.clone(), v.iter().copied().collect()))
            .collect();

        let snapshot = PersistedState {
            tabs: self.tabs.clone(),
            active_tab_id: self.active_tab_id.clone(),
            theme: if self.theme_dark {
                "dark".to_string()
            } else {
                "light".to_string()
            },
            settings: self.settings.clone(),
            history: self
                .history
                .iter()
                .take(15)
                .map(|h| RunHistoryEntry {
                    file: h.file.clone(),
                    ok: h.ok,
                    ms: h.ms,
                    time: h.time.clone(),
                    stdout: h.stdout.chars().take(4000).collect(),
                    stderr: h.stderr.chars().take(4000).collect(),
                })
                .collect(),
            breakpoints: bp_map,
            open_output_tabs: open_tabs,
            split_percent: self.split_percent,
            stdin_text: self.stdin_text.clone(),
            cli_args: self.cli_args.clone(),
            recent_files: self.recent_files.clone(),
            window_width: self.last_window_size.0,
            window_height: self.last_window_size.1,
            window_maximized: self.last_window_maximized,
        };

        if let Ok(json) = serde_json::to_string(&snapshot) {
            let _ = fs::write(&self.backend.paths.state_file, json.as_bytes());
        }
    }

    pub fn schedule_save_state(&mut self) {
        self.save_dirty_at = Some(Instant::now() + Duration::from_millis(350));
    }

    pub fn active_tab_idx(&self) -> usize {
        self.tabs
            .iter()
            .position(|t| t.id == self.active_tab_id)
            .unwrap_or(0)
    }

    pub fn active_tab(&self) -> &Tab {
        &self.tabs[self.active_tab_idx()]
    }

    pub fn active_tab_mut(&mut self) -> &mut Tab {
        let idx = self.active_tab_idx();
        &mut self.tabs[idx]
    }

    pub fn switch_tab(&mut self, tab_id: &str) {
        if tab_id == self.active_tab_id {
            return;
        }
        let cur_id = self.active_tab_id.clone();
        self.editor.save_tab_cursor(&cur_id);
        if self.tabs.iter().any(|t| t.id == tab_id) {
            self.active_tab_id = tab_id.to_string();
            let text = self.active_tab().content.clone();
            self.editor.restore_tab_cursor(tab_id, &text);
            self.editor.focus_requested = true;
            self.schedule_save_state();
        }
    }

    pub fn cycle_tab(&mut self, dir: isize) {
        if self.tabs.len() <= 1 {
            return;
        }
        let idx = self.active_tab_idx() as isize;
        let len = self.tabs.len() as isize;
        let next = ((idx + dir + len) % len) as usize;
        let id = self.tabs[next].id.clone();
        self.switch_tab(&id);
    }

    pub fn create_new_tab(
        &mut self,
        name: &str,
        content: Option<String>,
        saved_path: Option<String>,
        mark_dirty: bool,
    ) {
        let clean_name = name.trim();
        if clean_name.is_empty() {
            return;
        }
        let existing_idx = self.tabs.iter().position(|t| {
            if let (Some(sp), Some(tsp)) = (&saved_path, &t.saved_path) {
                tsp.eq_ignore_ascii_case(sp)
            } else {
                t.name.eq_ignore_ascii_case(clean_name)
                    && t.saved_path.is_none()
                    && saved_path.is_none()
            }
        });
        if let Some(idx) = existing_idx {
            if let (Some(c), Some(_)) = (&content, &saved_path) {
                self.tabs[idx].content = c.clone();
                self.tabs[idx].dirty = false;
            }
            let id = self.tabs[idx].id.clone();
            self.switch_tab(&id);
            return;
        }

        let lang = detect_lang_from_filename(clean_name).to_string();
        let body = content.unwrap_or_else(|| {
            if is_header_file(clean_name) {
                "#pragma once\n".to_string()
            } else if lang == "cpp" {
                DEFAULT_CPP_CODE.to_string()
            } else {
                DEFAULT_C_CODE.to_string()
            }
        });
        let id = format!(
            "tab-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(1)
        );
        self.tabs.push(Tab {
            id: id.clone(),
            name: clean_name.to_string(),
            lang,
            content: body,
            saved_path: saved_path.clone(),
            dirty: if saved_path.is_some() {
                false
            } else {
                mark_dirty
            },
        });
        self.switch_tab(&id);
    }

    pub fn create_next_untitled_tab(&mut self) {
        let ext = if self.active_tab().lang == "cpp" {
            "cpp"
        } else {
            "c"
        };
        let mut used = BTreeSet::new();
        for t in &self.tabs {
            let lower = t.name.to_ascii_lowercase();
            if let Some(rest) = lower.strip_prefix("untitled ") {
                let num_str = rest.split('.').next().unwrap_or("");
                if let Ok(n) = num_str.trim().parse::<u32>() {
                    used.insert(n);
                }
            }
        }
        let mut n = 1;
        while used.contains(&n) {
            n += 1;
        }
        self.create_new_tab(&format!("untitled {n}.{ext}"), None, None, true);
    }

    pub fn request_close_tab(&mut self, tab_id: &str) {
        let Some(tab) = self.tabs.iter().find(|t| t.id == tab_id) else {
            return;
        };
        if !tab.dirty {
            self.perform_close_tab(tab_id);
        } else {
            self.confirm_message = format!("Save changes to \"{}\" before closing?", tab.name);
            self.confirm_action = Some(ConfirmAction::CloseTab {
                tab_id: tab_id.to_string(),
            });
            self.pending_open_dialog = Some("confirm_unsaved");
        }
    }

    pub fn perform_close_tab(&mut self, tab_id: &str) {
        let Some(idx) = self.tabs.iter().position(|t| t.id == tab_id) else {
            return;
        };
        let removed = self.tabs.remove(idx);
        self.closed_tabs.retain(|t| t.id != removed.id);
        self.closed_tabs.push(removed);
        if self.closed_tabs.len() > 15 {
            self.closed_tabs.remove(0);
        }
        if self.tabs.is_empty() {
            let fresh = Tab::new_default();
            let fid = fresh.id.clone();
            let ftext = fresh.content.clone();
            self.tabs.push(fresh);
            self.active_tab_id = fid.clone();
            self.editor.restore_tab_cursor(&fid, &ftext);
        } else if self.active_tab_id == tab_id {
            let fallback_idx = idx.saturating_sub(1).min(self.tabs.len() - 1);
            let fallback_id = self.tabs[fallback_idx].id.clone();
            let fallback_text = self.tabs[fallback_idx].content.clone();
            self.active_tab_id = fallback_id.clone();
            self.editor.restore_tab_cursor(&fallback_id, &fallback_text);
        }
        self.editor.focus_requested = true;
        self.editor.bump();
        self.schedule_save_state();
    }

    pub fn request_close_all_tabs(&mut self) {
        let dirty_names: Vec<String> = self
            .tabs
            .iter()
            .filter(|t| t.dirty)
            .map(|t| t.name.clone())
            .collect();
        if dirty_names.is_empty() {
            self.perform_close_all_tabs();
        } else {
            self.confirm_message = format!(
                "You have unsaved changes in: {}. Save before closing all files?",
                dirty_names.join(", ")
            );
            self.confirm_action = Some(ConfirmAction::CloseAllTabs);
            self.pending_open_dialog = Some("confirm_unsaved");
        }
    }

    pub fn perform_close_all_tabs(&mut self) {
        let removed_tabs = std::mem::take(&mut self.tabs);
        for t in removed_tabs {
            self.closed_tabs.retain(|c| c.id != t.id);
            self.closed_tabs.push(t);
        }
        if self.closed_tabs.len() > 15 {
            let excess = self.closed_tabs.len() - 15;
            self.closed_tabs.drain(0..excess);
        }
        let fresh = Tab::new_default();
        let fid = fresh.id.clone();
        let ftext = fresh.content.clone();
        self.tabs.push(fresh);
        self.active_tab_id = fid.clone();
        self.editor.restore_tab_cursor(&fid, &ftext);
        self.editor.focus_requested = true;
        self.editor.bump();
        self.schedule_save_state();
    }

    pub fn switch_language(&mut self, new_lang: &str) {
        let tab = self.active_tab_mut();
        if tab.lang == new_lang {
            return;
        }
        tab.lang = new_lang.to_string();
        let was_def_c = tab.content.trim() == DEFAULT_C_CODE.trim();
        let was_def_cpp = tab.content.trim() == DEFAULT_CPP_CODE.trim();
        if tab.saved_path.is_none() {
            let stem = tab
                .name
                .rsplit_once('.')
                .map(|(s, _)| s)
                .unwrap_or(&tab.name);
            tab.name = format!("{stem}.{}", if new_lang == "cpp" { "cpp" } else { "c" });
        }
        if was_def_c && new_lang == "cpp" {
            tab.content = DEFAULT_CPP_CODE.to_string();
        } else if was_def_cpp && new_lang == "c" {
            tab.content = DEFAULT_C_CODE.to_string();
        }
        let content = self.active_tab().content.clone();
        self.editor.cached.ensure(&content);
        self.editor.clamp_to(&content);
        self.editor.bump();
        self.schedule_save_state();
    }

    pub fn open_path(&mut self, path: &Path) {
        if !path.is_file() || !is_supported_source_ext(path) {
            return;
        }
        if let Ok(content) = fs::read_to_string(path) {
            let full_path = path.display().to_string();
            let filename = path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("Main.c")
                .to_string();
            self.create_new_tab(&filename, Some(content), Some(full_path.clone()), false);
            self.record_recent_file(&full_path);
            self.status_kind = StatusKind::Ready;
            self.status_text = format!("Opened {filename}");
        }
    }

    pub fn record_recent_file(&mut self, path: &str) {
        let trimmed = path.trim();
        if trimmed.is_empty() {
            return;
        }
        self.recent_files
            .retain(|p| !p.eq_ignore_ascii_case(trimmed));
        self.recent_files.insert(0, trimmed.to_string());
        self.recent_files.truncate(12);
        self.schedule_save_state();
    }

    pub fn clear_recent_files(&mut self) {
        self.recent_files.clear();
        self.schedule_save_state();
    }

    pub fn reopen_closed_tab(&mut self) {
        let Some(mut tab) = self.closed_tabs.pop() else {
            return;
        };
        let cur_id = self.active_tab_id.clone();
        self.editor.save_tab_cursor(&cur_id);
        if self.tabs.iter().any(|t| t.id == tab.id) {
            let mut n = self.tabs.len() + 1;
            while self.tabs.iter().any(|t| t.id == format!("tab-{n}")) {
                n += 1;
            }
            tab.id = format!("tab-{n}");
        }
        let id = tab.id.clone();
        let text = tab.content.clone();
        self.tabs.push(tab);
        self.active_tab_id = id.clone();
        self.editor.restore_tab_cursor(&id, &text);
        self.editor.focus_requested = true;
        self.editor.bump();
        self.schedule_save_state();
    }

    pub fn open_file_dialog(&self, ui: &mut Ui<'_>) {
        let dialog = FileDialog::open_file()
            .directory(&self.backend.paths.projects_dir)
            .filter("C/C++ Source", &["c", "cpp", "cc", "cxx", "h", "hpp"]);
        ui.show_file_dialog("open_file", dialog);
    }

    pub fn save_tab_or_dialog(&mut self, ui: &mut Ui<'_>, tab_id: &str, force_save_as: bool) {
        let Some(tab) = self.tabs.iter().find(|t| t.id == tab_id).cloned() else {
            return;
        };
        if !force_save_as && let Some(path) = &tab.saved_path {
            if fs::write(path, tab.content.as_bytes()).is_ok() {
                if let Some(t) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
                    t.dirty = false;
                }
                self.status_kind = StatusKind::Ready;
                self.status_text = format!("Saved {}", tab.name);
                self.record_recent_file(path);
                self.project_files = list_project_files(&self.backend.paths.projects_dir);
                self.schedule_save_state();
                self.finish_pending_save_after(tab_id);
            }
        } else {
            let existing_action = self
                .pending_save_after
                .take()
                .map(|(_, act)| act)
                .unwrap_or(ConfirmAction::CloseTab {
                    tab_id: String::new(),
                });
            let dialog = FileDialog::save_file()
                .directory(&self.backend.paths.projects_dir)
                .file_name(&tab.name)
                .filter("C/C++ Source", &["c", "cpp", "cc", "cxx", "h", "hpp"]);
            ui.show_file_dialog("save_file_as", dialog);
            self.pending_save_after = Some((tab_id.to_string(), existing_action));
        }
    }

    fn finish_pending_save_after(&mut self, saved_tab_id: &str) {
        if let Some((tid, act)) = self.pending_save_after.take()
            && tid == saved_tab_id
        {
            match act {
                ConfirmAction::CloseTab { tab_id } if !tab_id.is_empty() => {
                    self.perform_close_tab(&tab_id);
                }
                ConfirmAction::ExitApp => {
                    self.pending_save_chain = Some(ConfirmAction::ExitApp);
                }
                ConfirmAction::CloseAllTabs => {
                    self.pending_save_chain = Some(ConfirmAction::CloseAllTabs);
                }
                _ => {}
            }
        }
    }

    pub fn save_next_dirty_then(&mut self, ui: &mut Ui<'_>, after: ConfirmAction) {
        if let Some(dirty) = self.tabs.iter().find(|t| t.dirty).cloned() {
            if let Some(path) = &dirty.saved_path {
                if fs::write(path, dirty.content.as_bytes()).is_ok() {
                    if let Some(t) = self.tabs.iter_mut().find(|t| t.id == dirty.id) {
                        t.dirty = false;
                    }
                    self.save_next_dirty_then(ui, after);
                }
            } else {
                self.pending_save_after = Some((dirty.id.clone(), after));
                self.save_tab_or_dialog(ui, &dirty.id, true);
            }
        } else {
            match after {
                ConfirmAction::ExitApp => {
                    self.force_closing = true;
                    self.request_exit_now = true;
                }
                ConfirmAction::CloseAllTabs => {
                    self.perform_close_all_tabs();
                }
                _ => {}
            }
        }
    }

    pub fn run_code(&mut self, syntax_only: bool) {
        if self.running && !syntax_only {
            kill_active_process(&self.backend);
            return;
        }
        let tab = self.active_tab().clone();
        if is_header_file(&tab.name) && !self.settings.multi_file {
            self.console_stdout.clear();
            self.console_stderr =
                "Cannot run a header file directly. Switch to a .c or .cpp source tab.\n"
                    .to_string();
            self.active_output_panel = OutputPanel::Console;
            return;
        }

        self.diagnostics.clear();
        self.diag_cursor = None;
        self.editor.bump();
        self.run_counter += 1;
        let run_id = format!("run-{}", self.run_counter);
        self.active_run_id = Some(run_id.clone());
        self.console_stdout.clear();
        self.console_stderr.clear();
        self.exec_time_text.clear();
        self.exec_badge = Some(StatusKind::Compiling);
        self.status_kind = StatusKind::Compiling;
        self.status_text = if syntax_only {
            "Checking syntax...".to_string()
        } else {
            "Compiling...".to_string()
        };
        if !syntax_only {
            self.running = true;
            self.interactive_stdin.clear();
        }
        self.active_output_panel = OutputPanel::Console;

        let files: Vec<SourceFilePayload> = self
            .tabs
            .iter()
            .map(|t| SourceFilePayload {
                name: t.name.clone(),
                content: t.content.clone(),
            })
            .collect();

        start_run(
            self.backend.clone(),
            RunRequest {
                run_id,
                active_file: tab.name,
                language: tab.lang,
                files,
                stdin_text: self.stdin_text.clone(),
                cli_args: self.cli_args.clone(),
                flags: self.settings.flags.clone(),
                c_std: self.settings.c_std.clone(),
                cpp_std: self.settings.cpp_std.clone(),
                static_link: self.settings.static_link,
                syntax_only,
                multi_file: self.settings.multi_file,
                timeout_secs: self.settings.timeout_secs,
            },
        );
    }

    pub fn start_debug_session(&mut self) {
        if self.debugging || self.running {
            return;
        }
        let tab = self.active_tab().clone();
        if is_header_file(&tab.name) && !self.settings.multi_file {
            self.switch_output_panel(OutputPanel::Debug);
            self.debug_banner = "Switch to a .c or .cpp source tab to debug.".to_string();
            return;
        }

        self.diagnostics.clear();
        self.diag_cursor = None;
        self.editor.bump();
        self.run_counter += 1;
        let run_id = format!("dbg-{}", self.run_counter);
        self.active_run_id = Some(run_id.clone());
        self.console_stdout.clear();
        self.console_stderr.clear();
        self.debug_locals.clear();
        self.debug_frames.clear();
        self.debug_eval_out.clear();
        self.debug_banner = "Compiling with debug symbols (-g -O0)...".to_string();
        self.debugging = true;
        self.debug_paused = false;
        self.debug_line = None;
        self.status_kind = StatusKind::Compiling;
        self.status_text = "Debugging...".to_string();
        self.switch_output_panel(OutputPanel::Debug);

        let files: Vec<SourceFilePayload> = self
            .tabs
            .iter()
            .map(|t| SourceFilePayload {
                name: t.name.clone(),
                content: t.content.clone(),
            })
            .collect();

        let mut bps = Vec::new();
        for (file_lower, lines) in &self.breakpoints {
            let fname = self
                .tabs
                .iter()
                .find(|t| t.name.eq_ignore_ascii_case(file_lower))
                .map(|t| t.name.clone())
                .unwrap_or_else(|| file_lower.clone());
            for &ln in lines {
                bps.push(BreakpointPayload {
                    file: fname.clone(),
                    line: ln,
                });
            }
        }

        start_debug(
            self.backend.clone(),
            DebugStartRequest {
                run_id,
                active_file: tab.name,
                language: tab.lang,
                files,
                cli_args: self.cli_args.clone(),
                flags: self.settings.flags.clone(),
                c_std: self.settings.c_std.clone(),
                cpp_std: self.settings.cpp_std.clone(),
                multi_file: self.settings.multi_file,
                breakpoints: bps,
            },
        );
    }

    pub fn force_stop(&self) {
        if self.running || self.debugging {
            kill_active_process(&self.backend);
        }
    }

    pub fn toggle_breakpoint(&mut self, line_1based: u32) {
        let tab_name = self.active_tab().name.clone();
        let key = tab_name.to_ascii_lowercase();
        let set = self.breakpoints.entry(key).or_default();
        let enabled = if set.contains(&line_1based) {
            set.remove(&line_1based);
            false
        } else {
            set.insert(line_1based);
            true
        };
        if self.debugging && enabled {
            send_debug_command(
                &self.backend,
                DebugCommand::ToggleBp {
                    file: tab_name,
                    line: line_1based,
                    enabled: true,
                },
            );
        }
        self.editor.bump();
        self.schedule_save_state();
    }

    pub fn jump_to_location(&mut self, file_hint: &str, line_1: usize, col_1: usize) {
        let base = file_hint.rsplit(['\\', '/']).next().unwrap_or(file_hint);
        if let Some(target) = self
            .tabs
            .iter()
            .find(|t| t.name.eq_ignore_ascii_case(base))
            .map(|t| t.id.clone())
        {
            self.switch_tab(&target);
        }
        let text = self.active_tab().content.clone();
        self.editor.cached.ensure(&text);
        let ln = line_1.saturating_sub(1).min(self.editor.cached.line_count().saturating_sub(1));
        let start = self.editor.cached.starts[ln];
        let end = self.editor.cached.ends[ln];
        let mut pos = start;
        for _ in 0..col_1.saturating_sub(1) {
            if pos >= end {
                break;
            }
            if let Some(ch) = text[pos..end].chars().next() {
                pos += ch.len_utf8();
            } else {
                break;
            }
        }
        self.editor.caret = pos;
        self.editor.anchor = pos;
        self.editor.pending_scroll_to_line = Some(ln);
        self.editor.focus_requested = true;
        self.editor.bump();
    }

    pub fn switch_output_panel(&mut self, panel: OutputPanel) {
        if panel != OutputPanel::Console && !self.open_output_tabs.contains(&panel) {
            self.open_output_tabs.push(panel);
            self.schedule_save_state();
        }
        self.active_output_panel = panel;
    }

    pub fn toggle_output_panel(&mut self, panel: OutputPanel) {
        if panel == OutputPanel::Console {
            self.active_output_panel = OutputPanel::Console;
        } else if self.open_output_tabs.contains(&panel) {
            self.close_output_panel(panel);
        } else {
            self.switch_output_panel(panel);
        }
    }

    pub fn close_output_panel(&mut self, panel: OutputPanel) {
        if panel == OutputPanel::Console {
            return;
        }
        self.open_output_tabs.retain(|&p| p != panel);
        if self.active_output_panel == panel {
            self.active_output_panel = OutputPanel::Console;
        }
        self.schedule_save_state();
    }

    pub fn toggle_drawer(&mut self, mode: DrawerMode) {
        if self.drawer_mode == Some(mode) {
            self.drawer_mode = None;
        } else {
            self.drawer_mode = Some(mode);
            if mode == DrawerMode::Files {
                self.project_files = list_project_files(&self.backend.paths.projects_dir);
            }
        }
    }

    pub fn find_next(&mut self, reverse: bool) {
        if self.find_query.is_empty() {
            return;
        }
        let text = self.active_tab().content.clone();
        let low_text = text.to_ascii_lowercase();
        let low_q = self.find_query.to_ascii_lowercase();
        if low_q.is_empty() {
            return;
        }

        let found_pos = if !reverse {
            let from = self.editor.caret.min(low_text.len());
            low_text[from..]
                .find(&low_q)
                .map(|off| from + off)
                .or_else(|| low_text.find(&low_q))
        } else {
            let to = self.editor.selection_range().start.min(low_text.len());
            low_text[..to]
                .rfind(&low_q)
                .or_else(|| low_text.rfind(&low_q))
        };

        if let Some(pos) = found_pos {
            let end = (pos + low_q.len()).min(text.len());
            if text.is_char_boundary(pos) && text.is_char_boundary(end) {
                self.editor.anchor = pos;
                self.editor.caret = end;
                self.editor.cached.ensure(&text);
                let ln = self.editor.cached.line_of_offset(pos);
                self.editor.pending_scroll_to_line = Some(ln);
                self.editor.bump();
            }
        }
    }

    pub fn replace_one(&mut self) {
        if self.find_query.is_empty() {
            return;
        }
        let sel = self.editor.selection_range();
        let tab_id = self.active_tab().id.clone();
        let matches_sel = {
            let text = &self.active_tab().content;
            text[sel.clone()].eq_ignore_ascii_case(&self.find_query)
        };
        if matches_sel {
            let rep = self.replace_query.clone();
            let mut history = self.editor.undo_map.remove(&tab_id).unwrap_or_default();
            let mut caret = self.editor.caret;
            let mut anchor = self.editor.anchor;
            {
                let tab = self.active_tab_mut();
                history.replace(&mut tab.content, &mut caret, &mut anchor, sel, &rep, 0);
                tab.dirty = true;
            }
            self.editor.undo_map.insert(tab_id, history);
            self.editor.caret = caret;
            self.editor.anchor = anchor;
            self.editor.bump();
            self.schedule_save_state();
        }
        self.find_next(false);
    }

    pub fn find_match_stats(&self) -> (usize, usize) {
        let q = self.find_query.trim();
        if q.is_empty() {
            return (0, 0);
        }
        let low_q = q.to_ascii_lowercase();
        let text = &self.active_tab().content;
        let low_text = text.to_ascii_lowercase();
        let sel = self.editor.selection_range();
        let mut total = 0usize;
        let mut cur = 0usize;
        let mut from = 0usize;
        while let Some(pos) = low_text[from..].find(&low_q) {
            let abs = from + pos;
            total += 1;
            let end = abs + low_q.len();
            if sel.start == abs && sel.end == end {
                cur = total;
            } else if cur == 0 && self.editor.caret <= end {
                cur = total;
            }
            from = abs + 1;
        }
        (cur, total)
    }

    pub fn jump_diagnostic(&mut self, dir: isize) {
        if self.diagnostics.is_empty() {
            self.status_kind = StatusKind::Ready;
            self.status_text = "No errors or warnings".to_string();
            return;
        }
        let len = self.diagnostics.len();
        let idx = if dir >= 0 {
            self.diag_cursor.map_or(0, |i| (i + 1) % len)
        } else {
            self.diag_cursor.map_or(len - 1, |i| (i + len - 1) % len)
        };
        self.diag_cursor = Some(idx);
        let d = self.diagnostics[idx].clone();
        self.jump_to_location(&d.file, d.line, d.col);
        let kind = if d.is_warning { "Warning" } else { "Error" };
        self.status_kind = if d.is_warning {
            StatusKind::Compiling
        } else {
            StatusKind::Error
        };
        self.status_text = format!(
            "[{}/{}] {} Ln {}: {}",
            idx + 1,
            len,
            kind,
            d.line,
            d.message
        );
    }

    pub fn toggle_word_wrap(&mut self) {
        self.settings.word_wrap = !self.settings.word_wrap;
        self.settings_draft.word_wrap = self.settings.word_wrap;
        self.editor.scroll_x = 0.0;
        self.editor.bump();
        self.status_kind = StatusKind::Ready;
        self.status_text = if self.settings.word_wrap {
            "Word Wrap: On".to_string()
        } else {
            "Word Wrap: Off".to_string()
        };
        self.schedule_save_state();
    }

    pub fn replace_all(&mut self) {
        if self.find_query.is_empty() {
            return;
        }
        let q_low = self.find_query.to_ascii_lowercase();
        let rep = self.replace_query.clone();
        let tab_id = self.active_tab().id.clone();
        let old = self.active_tab().content.clone();
        let old_low = old.to_ascii_lowercase();
        let mut new_str = String::with_capacity(old.len());
        let mut last = 0;
        let mut count = 0usize;
        while let Some(pos) = old_low[last..].find(&q_low) {
            let abs = last + pos;
            if old.is_char_boundary(abs) && old.is_char_boundary(abs + q_low.len()) {
                new_str.push_str(&old[last..abs]);
                new_str.push_str(&rep);
                last = abs + q_low.len();
                count += 1;
            } else {
                break;
            }
        }
        if count == 0 {
            return;
        }
        new_str.push_str(&old[last..]);
        let mut history = self.editor.undo_map.remove(&tab_id).unwrap_or_default();
        let mut caret = self.editor.caret;
        let mut anchor = self.editor.anchor;
        let len = old.len();
        {
            let tab = self.active_tab_mut();
            history.replace(
                &mut tab.content,
                &mut caret,
                &mut anchor,
                0..len,
                &new_str,
                0,
            );
            tab.dirty = true;
        }
        self.editor.undo_map.insert(tab_id, history);
        self.editor.caret = caret.min(new_str.len());
        self.editor.anchor = self.editor.caret;
        self.editor.cached.ensure(&new_str);
        self.editor.bump();
        self.status_kind = StatusKind::Ready;
        self.status_text = format!("Replaced {count} occurrence(s)");
        self.schedule_save_state();
    }

    pub fn open_update_modal(&mut self, ui: &mut Ui<'_>) {
        self.update_state = UpdateUiState {
            status_text: "Checking GitHub Releases for updates...".to_string(),
            ..Default::default()
        };
        ui.open_dialog("update");
        check_update(self.backend.clone(), false);
    }

    fn drain_backend_events(&mut self, ui: &mut Ui<'_>) {
        while let Ok(ev) = self.rx.try_recv() {
            match ev {
                BackendEvent::CompileStart { run_id, command } => {
                    if self.active_run_id.as_deref() == Some(&run_id) {
                        self.build_log_cmd = command;
                        self.build_log_status = None;
                        self.build_log_diag.clear();
                    }
                }
                BackendEvent::CompileDone {
                    run_id,
                    success,
                    compile_ms,
                    stdout,
                    stderr,
                    command,
                    syntax_only,
                    debug_mode,
                } => {
                    if self.active_run_id.as_deref() != Some(&run_id) {
                        continue;
                    }
                    let diag = format!("{stderr}{stdout}");
                    self.diagnostics = parse_diagnostics(&diag);
                    self.editor.bump();
                    self.build_log_cmd = command;
                    self.build_log_status = Some((success, compile_ms));
                    self.build_log_diag = diag.clone();

                    if !success {
                        self.console_stdout.clear();
                        self.console_stderr = if diag.is_empty() {
                            "Compilation failed.\n".to_string()
                        } else {
                            diag
                        };
                        self.exec_time_text = format!("{compile_ms} ms");
                        self.exec_badge = Some(StatusKind::Error);
                        self.running = false;
                        if debug_mode {
                            self.debugging = false;
                            self.debug_paused = false;
                            self.debug_line = None;
                            self.debug_banner =
                                "Compilation failed. See Console / Build Log.".to_string();
                            self.active_output_panel = OutputPanel::Console;
                        }
                        self.status_kind = StatusKind::Error;
                        self.status_text = "Build Failed".to_string();
                        self.history.insert(
                            0,
                            RunHistoryEntry {
                                file: self.active_tab().name.clone(),
                                ok: false,
                                ms: compile_ms,
                                time: format_local_time(),
                                stdout: String::new(),
                                stderr: self.console_stderr.chars().take(4000).collect(),
                            },
                        );
                        self.history.truncate(15);
                        self.schedule_save_state();
                    } else if syntax_only {
                        self.console_stdout = if diag.is_empty() {
                            "Syntax check passed with zero errors or warnings.\n".to_string()
                        } else {
                            String::new()
                        };
                        self.console_stderr = diag;
                        self.exec_time_text = format!("{compile_ms} ms");
                        self.exec_badge = Some(StatusKind::Ready);
                        self.status_kind = StatusKind::Ready;
                        self.status_text = "Syntax OK".to_string();
                    } else if debug_mode {
                        self.debug_banner = "Running under GDB...".to_string();
                        self.status_kind = StatusKind::Compiling;
                        self.status_text = "Debugging...".to_string();
                    } else {
                        self.status_kind = StatusKind::Compiling;
                        self.status_text = "Running...".to_string();
                    }
                }
                BackendEvent::RunStdout { run_id, chunk } => {
                    if self.active_run_id.as_deref() == Some(&run_id) {
                        self.console_stdout.push_str(&chunk);
                    }
                }
                BackendEvent::RunStderr { run_id, chunk } => {
                    if self.active_run_id.as_deref() == Some(&run_id) {
                        self.console_stderr.push_str(&chunk);
                    }
                }
                BackendEvent::RunDone {
                    run_id,
                    exit_code,
                    run_ms,
                    killed,
                    timed_out,
                } => {
                    if self.active_run_id.as_deref() != Some(&run_id) {
                        continue;
                    }
                    self.running = false;
                    let ok = exit_code == 0 && !killed && !timed_out;
                    if killed {
                        self.console_stderr
                            .push_str("\n[Process stopped by user]\n");
                    } else if timed_out {
                        self.console_stderr.push_str(
                            "\n[Execution timed out — infinite-loop guard triggered]\n",
                        );
                    } else if exit_code != 0 {
                        self.console_stderr
                            .push_str(&format!("\n[Exited with code {exit_code}]\n"));
                    }
                    self.exec_time_text = format!("{run_ms} ms");
                    self.exec_badge = Some(if ok {
                        StatusKind::Ready
                    } else {
                        StatusKind::Error
                    });
                    self.status_kind = if ok {
                        StatusKind::Ready
                    } else {
                        StatusKind::Error
                    };
                    self.status_text = if ok {
                        "Ready".to_string()
                    } else if timed_out {
                        "Timed Out".to_string()
                    } else {
                        format!("Exit {exit_code}")
                    };
                    self.history.insert(
                        0,
                        RunHistoryEntry {
                            file: self.active_tab().name.clone(),
                            ok,
                            ms: run_ms,
                            time: format_local_time(),
                            stdout: self.console_stdout.chars().take(4000).collect(),
                            stderr: self.console_stderr.chars().take(4000).collect(),
                        },
                    );
                    self.history.truncate(15);
                    self.schedule_save_state();
                }
                BackendEvent::DebugStopped {
                    run_id,
                    exited,
                    reason,
                    exit_code,
                    file,
                    line,
                    locals,
                    frames,
                } => {
                    if self.active_run_id.as_deref() != Some(&run_id) {
                        continue;
                    }
                    if exited {
                        self.debugging = false;
                        self.debug_paused = false;
                        self.debug_line = None;
                        self.debug_banner =
                            format!("Program exited ({reason}, code {exit_code}).");
                        self.status_kind = StatusKind::Ready;
                        self.status_text = "Debug Finished".to_string();
                        self.editor.bump();
                    } else {
                        self.debugging = true;
                        self.debug_paused = true;
                        let ln = line as usize;
                        self.debug_line = Some((file.clone(), ln));
                        if ln > 0 {
                            let target_file = if file.is_empty() {
                                self.active_tab().name.clone()
                            } else {
                                file.clone()
                            };
                            self.jump_to_location(&target_file, ln, 1);
                        }
                        let base = file.rsplit(['\\', '/']).next().unwrap_or(&file);
                        let shown_file = if base.is_empty() {
                            self.active_tab().name.as_str()
                        } else {
                            base
                        };
                        self.debug_banner = format!("Paused ({reason}) at {shown_file}:{ln}");
                        self.status_kind = StatusKind::Compiling;
                        self.status_text = format!("Paused at Ln {ln}");
                        self.debug_locals = locals;
                        self.debug_frames = frames;
                        self.editor.bump();
                    }
                }
                BackendEvent::DebugEvalResult {
                    run_id,
                    expr,
                    value,
                } => {
                    if self.active_run_id.as_deref() != Some(&run_id) {
                        continue;
                    }
                    self.debug_eval_out = format!("{expr} = {value}");
                }
                BackendEvent::DebugDone { run_id, killed } => {
                    if self.active_run_id.as_deref() != Some(&run_id) {
                        continue;
                    }
                    self.debugging = false;
                    self.debug_paused = false;
                    self.debug_line = None;
                    if killed {
                        self.debug_banner = "Debug session stopped.".to_string();
                        self.status_kind = StatusKind::Ready;
                        self.status_text = "Ready".to_string();
                    }
                    self.editor.bump();
                }
                BackendEvent::ProjectsList(files) => {
                    self.project_files = files;
                }
                BackendEvent::FileOpened {
                    path,
                    filename,
                    content,
                } => {
                    self.create_new_tab(&filename, Some(content), Some(path), false);
                    self.status_kind = StatusKind::Ready;
                    self.status_text = format!("Opened {filename}");
                }
                BackendEvent::ProjectFileRenamed {
                    old_path,
                    new_path,
                    new_name,
                } => {
                    for t in &mut self.tabs {
                        if t.saved_path
                            .as_ref()
                            .is_some_and(|p| p.eq_ignore_ascii_case(&old_path))
                        {
                            t.saved_path = Some(new_path.clone());
                            t.name = new_name.clone();
                            t.lang = detect_lang_from_filename(&t.name).to_string();
                        }
                    }
                    self.schedule_save_state();
                }
                BackendEvent::UpdateAvailable {
                    version,
                    current_version,
                    exe_url,
                    exe_sha256,
                    notes,
                    release_url,
                    silent,
                } => {
                    let already_notified = silent
                        && self.update_state.available_version.as_deref() == Some(version.as_str());
                    self.update_state = UpdateUiState {
                        status_text: format!(
                            "A new version v{version} is available! (Current: v{current_version})\nSHA-256 verified GitHub Release"
                        ),
                        is_error: false,
                        available_version: Some(version),
                        exe_url: Some(exe_url),
                        exe_sha256: Some(exe_sha256),
                        notes,
                        release_url: Some(release_url),
                        downloading: false,
                        progress_pct: 0,
                        progress_label: String::new(),
                    };
                    if !already_notified {
                        ui.open_dialog("update");
                    }
                }
                BackendEvent::UpdateUpToDate {
                    current_version,
                    silent,
                } => {
                    if !silent {
                        self.update_state = UpdateUiState {
                            status_text: format!(
                                "You are running the latest version (v{current_version})."
                            ),
                            ..Default::default()
                        };
                    }
                }
                BackendEvent::UpdateProgress {
                    downloaded,
                    total,
                    percent,
                } => {
                    let mb_done = downloaded as f64 / (1024.0 * 1024.0);
                    let mb_total = if total > 0 {
                        format!("{:.2} MB", total as f64 / (1024.0 * 1024.0))
                    } else {
                        "?".to_string()
                    };
                    self.update_state.downloading = true;
                    self.update_state.progress_pct = percent.min(100) as u8;
                    self.update_state.progress_label =
                        format!("{percent}% ({mb_done:.2} MB / {mb_total})");
                }
                BackendEvent::UpdateRestarting => {
                    self.update_state.status_text =
                        "SHA-256 verified! Applying update and restarting Compiler Pro..."
                            .to_string();
                    self.update_state.downloading = false;
                }
                BackendEvent::UpdateError { error, silent } => {
                    if !silent {
                        self.update_state.status_text = error;
                        self.update_state.is_error = true;
                        self.update_state.downloading = false;
                    }
                }
                BackendEvent::ForceClose => {
                    self.force_closing = true;
                    self.request_exit_now = true;
                }
            }
        }
    }

    fn handle_file_dialogs_and_drops(&mut self, ui: &mut Ui<'_>) {
        // Drag and drop files from Windows Explorer
        let dropped: Vec<_> = ui.dropped_files().to_vec();
        for path in dropped {
            self.open_path(&path);
        }

        // Open file dialog result
        if let Some(paths) = ui.file_dialog_result("open_file")
            && let Some(path) = paths.first().cloned()
        {
            self.open_path(&path);
        }

        // Save As dialog result
        if let Some(paths) = ui.file_dialog_result("save_file_as")
            && let Some(path) = paths.first().cloned()
        {
            let target_id = self
                .pending_save_after
                .as_ref()
                .map(|(id, _)| id.clone())
                .unwrap_or_else(|| self.active_tab_id.clone());
            if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == target_id)
                && fs::write(&path, tab.content.as_bytes()).is_ok()
            {
                let filename = path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or(&tab.name)
                    .to_string();
                tab.saved_path = Some(path.display().to_string());
                tab.name = filename.clone();
                tab.lang = detect_lang_from_filename(&filename).to_string();
                tab.dirty = false;
                self.status_kind = StatusKind::Ready;
                self.status_text = format!("Saved {filename}");
                self.record_recent_file(&path.display().to_string());
                self.project_files = list_project_files(&self.backend.paths.projects_dir);
                self.schedule_save_state();
            }
            self.finish_pending_save_after(&target_id);
        } else if let Some(cpui::FileDialogOutcome::Cancelled) =
            ui.file_dialog_outcome("save_file_as")
        {
            self.pending_save_after = None;
        }
    }

    fn handle_global_shortcuts(&mut self, ui: &mut Ui<'_>) {
        // Do not fire IDE global shortcuts while a modal dialog is open.
        const MODAL_IDS: &[&str] = &[
            "settings",
            "info",
            "update",
            "rename",
            "confirm_unsaved",
            "gotoline",
            "shortcuts",
        ];
        if self.pending_open_dialog.is_some()
            || MODAL_IDS.iter().any(|id| ui.is_dialog_open(id))
        {
            return;
        }

        // Read raw frame shortcuts directly (`ui.input().shortcuts`) so focused
        // widgets (like the code editor's `KeySet::EDITING` or buttons' `KeySet::ACTIVATE`)
        // cannot shadow global modified shortcuts such as `Ctrl+Enter`, `Alt+1..4`, etc.
        let has_shortcut = |s: Shortcut| ui.input().shortcuts.contains(&s);

        if has_shortcut(Shortcut::new(Key::F1)) {
            self.pending_open_dialog = Some("shortcuts");
        } else if has_shortcut(Shortcut::new(Key::F2)) {
            let tab = self.active_tab().clone();
            self.rename_mode = Some(RenameKind::RenameTab { tab_id: tab.id });
            self.rename_input = tab.name;
            self.rename_focus_req = true;
            self.pending_open_dialog = Some("rename");
        } else if has_shortcut(Shortcut::new(Key::F3).shift()) {
            self.find_next(true);
        } else if has_shortcut(Shortcut::new(Key::F3)) {
            self.find_next(false);
        } else if has_shortcut(Shortcut::new(Key::F4).shift()) {
            self.jump_diagnostic(-1);
        } else if has_shortcut(Shortcut::new(Key::F4)) {
            self.jump_diagnostic(1);
        } else if has_shortcut(Shortcut::new(Key::F5).shift()) {
            self.force_stop();
        } else if has_shortcut(Shortcut::new(Key::F5))
            || has_shortcut(Shortcut::command(Key::Enter))
        {
            ui.take_key(Key::Enter);
            self.run_code(false);
        } else if has_shortcut(Shortcut::new(Key::F6)) {
            self.start_debug_session();
        } else if has_shortcut(Shortcut::new(Key::F7)) {
            self.run_code(true);
        } else if self.debugging && has_shortcut(Shortcut::new(Key::F8)) {
            self.debug_paused = false;
            self.debug_banner = "Running under GDB...".to_string();
            send_debug_command(&self.backend, DebugCommand::Continue);
        } else if has_shortcut(Shortcut::new(Key::F9)) {
            let text = self.active_tab().content.clone();
            let (ln, _) = self.editor.line_col_1based(&text);
            self.toggle_breakpoint(ln as u32);
        } else if self.debugging && has_shortcut(Shortcut::new(Key::F10)) {
            self.debug_paused = false;
            send_debug_command(&self.backend, DebugCommand::Next);
        } else if self.debugging && has_shortcut(Shortcut::new(Key::F11).shift()) {
            self.debug_paused = false;
            send_debug_command(&self.backend, DebugCommand::Finish);
        } else if self.debugging && has_shortcut(Shortcut::new(Key::F11)) {
            self.debug_paused = false;
            send_debug_command(&self.backend, DebugCommand::Step);
        } else if has_shortcut(Shortcut::new('1').alt()) {
            self.switch_output_panel(OutputPanel::Console);
        } else if has_shortcut(Shortcut::new('2').alt()) {
            self.switch_output_panel(OutputPanel::Io);
        } else if has_shortcut(Shortcut::new('3').alt()) {
            self.switch_output_panel(OutputPanel::Build);
        } else if has_shortcut(Shortcut::new('4').alt()) {
            self.switch_output_panel(OutputPanel::Debug);
        } else if has_shortcut(Shortcut::command(Key::Tab).shift()) {
            ui.take_key(Key::Tab);
            self.cycle_tab(-1);
        } else if has_shortcut(Shortcut::command(Key::Tab)) {
            ui.take_key(Key::Tab);
            self.cycle_tab(1);
        } else if has_shortcut(Shortcut::command('w').shift()) {
            self.reopen_closed_tab();
        } else if has_shortcut(Shortcut::command('w')) {
            let id = self.active_tab_id.clone();
            self.request_close_tab(&id);
        } else if has_shortcut(Shortcut::new('z').alt()) {
            self.toggle_word_wrap();
        } else if has_shortcut(Shortcut::command('g')) {
            let text = self.active_tab().content.clone();
            let (ln, _) = self.editor.line_col_1based(&text);
            self.gotoline_input = ln.to_string();
            self.gotoline_focus_req = true;
            self.pending_open_dialog = Some("gotoline");
        } else if has_shortcut(Shortcut::command('h')) {
            self.find_open = true;
            self.replace_focus_req = true;
        } else if has_shortcut(Shortcut::command('f')) {
            self.find_open = true;
            self.find_focus_req = true;
        } else if has_shortcut(Shortcut::command('l')) {
            self.console_stdout.clear();
            self.console_stderr.clear();
            self.exec_time_text.clear();
            self.exec_badge = None;
        } else if has_shortcut(Shortcut::command('b')) {
            self.toggle_drawer(DrawerMode::Files);
        } else if has_shortcut(Shortcut::command(',')) {
            self.settings_draft = self.settings.clone();
            self.pending_open_dialog = Some("settings");
        } else if has_shortcut(Shortcut::command('`')) {
            open_terminal(&self.backend);
        } else if has_shortcut(Shortcut::command('t').shift()) {
            self.theme_dark = !self.theme_dark;
            self.pending_theme_sync = true;
            self.editor.bump();
            self.schedule_save_state();
        } else if has_shortcut(Shortcut::command('='))
            || has_shortcut(Shortcut::command('=').shift())
            || has_shortcut(Shortcut::command('+'))
            || has_shortcut(Shortcut::command('+').shift())
        {
            self.settings.font_size = (self.settings.font_size + 1.0).clamp(11.0, 26.0);
            self.editor.bump();
            self.schedule_save_state();
        } else if has_shortcut(Shortcut::command('-'))
            || has_shortcut(Shortcut::command('-').shift())
            || has_shortcut(Shortcut::command('_').shift())
        {
            self.settings.font_size = (self.settings.font_size - 1.0).clamp(11.0, 26.0);
            self.editor.bump();
            self.schedule_save_state();
        } else if has_shortcut(Shortcut::command('s').shift()) {
            let id = self.active_tab_id.clone();
            self.save_tab_or_dialog(ui, &id, true);
        } else if has_shortcut(Shortcut::command('s')) {
            let id = self.active_tab_id.clone();
            self.save_tab_or_dialog(ui, &id, false);
        } else if has_shortcut(Shortcut::command('o')) {
            self.open_file_dialog(ui);
        } else if has_shortcut(Shortcut::command('n')) {
            self.create_next_untitled_tab();
        }
    }

    pub fn send_interactive_stdin(&mut self) {
        if !self.running {
            return;
        }
        let val = std::mem::take(&mut self.interactive_stdin);
        self.console_stdout.push_str(&val);
        self.console_stdout.push('\n');
        if let Some(run_id) = &self.active_run_id {
            write_active_stdin(&self.backend, run_id, &format!("{val}\n"));
        }
    }

    pub fn send_interactive_eof(&mut self) {
        if self.running
            && let Some(run_id) = &self.active_run_id
        {
            send_active_stdin_eof(&self.backend, run_id);
        }
    }

    pub fn create_proj_file(&mut self, name: &str) {
        let lang = detect_lang_from_filename(name);
        let body = if is_header_file(name) {
            "#pragma once\n"
        } else if lang == "cpp" {
            DEFAULT_CPP_CODE
        } else {
            DEFAULT_C_CODE
        };
        create_project_file(&self.backend, name, body);
    }

    pub fn create_proj_folder(&mut self, name: &str) {
        create_project_folder(&self.backend, name);
        let rel = crate::backend::sanitize_rel_project_path(name)
            .to_string_lossy()
            .replace('\\', "/");
        if !rel.is_empty() {
            self.expanded_project_dirs.insert(rel);
        }
    }

    pub fn rename_proj_file(&mut self, old_path: &str, new_name: &str) {
        rename_project_file(&self.backend, old_path, new_name);
    }

    pub fn delete_proj_file(&mut self, path: &str) {
        delete_project_file(&self.backend, path);
    }

    pub fn open_proj_folder(&self) {
        open_projects_folder(&self.backend);
    }

    pub fn open_cmd_terminal(&self) {
        open_terminal(&self.backend);
    }

    pub fn open_release_url(&self, url: &str) {
        open_github_url(url);
    }

    pub fn trigger_install_update(&mut self) {
        if let (Some(url), Some(sha)) = (
            self.update_state.exe_url.clone(),
            self.update_state.exe_sha256.clone(),
        ) {
            self.update_state.downloading = true;
            self.update_state.status_text =
                "Downloading update & verifying SHA-256...".to_string();
            self.update_state.progress_pct = 0;
            self.update_state.progress_label = "Starting download...".to_string();
            install_update(self.backend.clone(), url, sha);
        }
    }

    pub fn request_app_exit(&mut self) {
        let dirty_names: Vec<String> = self
            .tabs
            .iter()
            .filter(|t| t.dirty)
            .map(|t| t.name.clone())
            .collect();
        if dirty_names.is_empty() {
            self.save_state_now();
            kill_active_process(&self.backend);
            self.force_closing = true;
            self.request_exit_now = true;
        } else {
            self.confirm_message = format!(
                "You have unsaved changes in: {}. Save before exiting?",
                dirty_names.join(", ")
            );
            self.confirm_action = Some(ConfirmAction::ExitApp);
            self.pending_open_dialog = Some("confirm_unsaved");
        }
    }
}

impl App for CompilerProApp {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        self.backend.set_waker(ui.waker());

        // Track window size & maximized state cleanly for next launch
        let max_now = ui.window_maximized();
        if max_now != self.last_window_maximized {
            self.last_window_maximized = max_now;
            self.schedule_save_state();
        }
        if !max_now {
            let (wf, hf) = ui.window_size();
            let w = wf.round().max(0.0) as u32;
            let h = hf.round().max(0.0) as u32;
            if w >= 820 && h >= 520 && (w != self.last_window_size.0 || h != self.last_window_size.1)
            {
                self.last_window_size = (w, h);
                self.schedule_save_state();
            }
        }

        if std::mem::take(&mut self.pending_theme_sync) {
            let (light, dark) = Self::build_themes(&self.settings);
            ui.set_themes(light, dark);
            ui.set_appearance(if self.theme_dark {
                Appearance::Dark
            } else {
                Appearance::Light
            });
        }

        // Silent startup update check after 2.5 seconds
        if !self.startup_update_checked {
            if ui.elapsed() >= Duration::from_millis(2500) {
                self.startup_update_checked = true;
                check_update(self.backend.clone(), true);
            } else {
                ui.request_repaint_after(Duration::from_millis(500));
            }
        }

        // Debounced state.json save
        if let Some(at) = self.save_dirty_at {
            if Instant::now() >= at {
                self.save_dirty_at = None;
                self.save_state_now();
            } else {
                ui.request_repaint_after(Duration::from_millis(120));
            }
        }

        self.drain_backend_events(ui);
        self.handle_file_dialogs_and_drops(ui);
        if let Some(chain_act) = self.pending_save_chain.take() {
            self.save_next_dirty_then(ui, chain_act);
        }
        self.handle_global_shortcuts(ui);

        if let Some(dialog_id) = self.pending_open_dialog.take() {
            ui.open_dialog(dialog_id);
        }

        ui_shell::build_ui(self, ui);

        if self.request_exit_now {
            self.save_state_now();
            kill_active_process(&self.backend);
            ui.quit();
        }
    }

    fn paint(&mut self, tag: u32, frame: &mut Frame<'_>, rect: Rect) {
        if tag == EDITOR_AREA_TAG {
            let idx = self.active_tab_idx();
            let tab_name = self.tabs[idx].name.clone();
            let text = self.tabs[idx].content.clone();
            let bps = self
                .breakpoints
                .get(&tab_name.to_ascii_lowercase())
                .cloned()
                .unwrap_or_default();
            let dbg = self
                .debug_line
                .as_ref()
                .map(|(f, ln)| (f.as_str(), *ln));
            paint_editor(
                frame,
                rect,
                &mut self.editor,
                &tab_name,
                &text,
                &self.settings,
                self.theme_dark,
                &self.diagnostics,
                &bps,
                dbg,
                if self.find_open {
                    &self.find_query
                } else {
                    ""
                },
            );
        }
    }

    fn close_requested(&mut self, _window: Window) -> bool {
        if self.force_closing {
            self.save_state_now();
            kill_active_process(&self.backend);
            return true;
        }
        let dirty_names: Vec<String> = self
            .tabs
            .iter()
            .filter(|t| t.dirty)
            .map(|t| t.name.clone())
            .collect();
        if dirty_names.is_empty() {
            self.save_state_now();
            kill_active_process(&self.backend);
            true
        } else {
            self.confirm_message = format!(
                "You have unsaved changes in: {}. Save before exiting?",
                dirty_names.join(", ")
            );
            self.confirm_action = Some(ConfirmAction::ExitApp);
            self.pending_open_dialog = Some("confirm_unsaved");
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cpui::{Context, Offscreen, Theme};

    #[test]
    fn test_shortcuts_work_while_editor_is_focused() {
        let mut app = CompilerProApp::new();
        app.startup_update_checked = true; // skip network update timer
        app.tabs = vec![
            Tab {
                id: "t1".into(),
                name: "one.c".into(),
                lang: "c".into(),
                content: "alpha\nbeta\n".into(),
                saved_path: None,
                dirty: false,
            },
            Tab {
                id: "t2".into(),
                name: "two.c".into(),
                lang: "c".into(),
                content: "int main(void) { return 0; }\n".into(),
                saved_path: None,
                dirty: false,
            },
        ];
        app.active_tab_id = "t1".into();
        app.editor.caret = 0;
        app.editor.anchor = 0;
        app.editor.focus_requested = true;

        let mut target = Offscreen::new(1240.0, 780.0, 1.0).unwrap();
        let mut ctx = Context::new(Theme::light());

        // Settle initial frame so editor takes focus and claims KeySet::EDITING
        ctx.frame(&mut target, &mut app);
        ctx.frame(&mut target, &mut app);
        assert!(app.editor.focused, "editor should be focused after settle");

        // 1. Ctrl+Enter must trigger run AND not insert a newline
        let runs_before = app.run_counter;
        ctx.input.push_shortcut(Shortcut::command(Key::Enter));
        ctx.frame(&mut target, &mut app);
        assert_eq!(app.run_counter, runs_before + 1, "Ctrl+Enter should trigger run");
        assert_eq!(
            app.tabs[0].content, "alpha\nbeta\n",
            "Ctrl+Enter must not insert newline into editor"
        );
        app.force_stop();

        // 2. Alt+Down must move line 1 ("alpha") down below "beta"
        ctx.input.push_shortcut(Shortcut::new(Key::Down).alt());
        ctx.frame(&mut target, &mut app);
        assert_eq!(
            app.tabs[0].content, "beta\nalpha\n",
            "Alt+Down should move line down"
        );

        // 3. Alt+Up must move "alpha" back above "beta"
        ctx.input.push_shortcut(Shortcut::new(Key::Up).alt());
        ctx.frame(&mut target, &mut app);
        assert_eq!(
            app.tabs[0].content, "alpha\nbeta\n",
            "Alt+Up should move line up"
        );

        // 4. Tab must indent AND keep focus inside editor
        ctx.input.push_key(Key::Tab);
        ctx.frame(&mut target, &mut app);
        assert!(
            app.tabs[0].content.starts_with("    alpha"),
            "Tab should indent line, got {:?}",
            app.tabs[0].content
        );
        assert!(app.editor.focused, "Tab must keep editor focused");

        // 5. Ctrl+/ must toggle line comment
        ctx.input.push_shortcut(Shortcut::command('/'));
        ctx.frame(&mut target, &mut app);
        assert!(
            app.tabs[0].content.contains("//"),
            "Ctrl+/ should comment line, got {:?}",
            app.tabs[0].content
        );

        // 6. Ctrl+Tab must switch active tab without inserting spaces into code
        let content_before_tab_switch = app.tabs[0].content.clone();
        ctx.input.push_shortcut(Shortcut::command(Key::Tab));
        ctx.frame(&mut target, &mut app);
        assert_eq!(app.active_tab_id, "t2", "Ctrl+Tab should switch to next tab");
        assert_eq!(
            app.tabs[0].content, content_before_tab_switch,
            "Ctrl+Tab must not mutate editor content"
        );

        // 7. Ctrl+Shift+= (Zoom In) and Ctrl+- (Zoom Out)
        let font_before = app.settings.font_size;
        ctx.input.push_shortcut(Shortcut::command('=').shift());
        ctx.frame(&mut target, &mut app);
        assert_eq!(app.settings.font_size, (font_before + 1.0).clamp(11.0, 26.0));
        ctx.input.push_shortcut(Shortcut::command('-'));
        ctx.frame(&mut target, &mut app);
        assert_eq!(app.settings.font_size, font_before);

        // 8. Default right panel is Console only, and toggle_output_panel toggles others on/off
        assert!(app.open_output_tabs.is_empty());
        app.toggle_output_panel(OutputPanel::Io);
        assert_eq!(app.open_output_tabs, vec![OutputPanel::Io]);
        app.toggle_output_panel(OutputPanel::Io);
        assert!(app.open_output_tabs.is_empty());

        // 9. Global shortcuts must not fire while a modal dialog is open
        ctx.input.push_shortcut(Shortcut::command(','));
        ctx.frame(&mut target, &mut app);
        ctx.frame(&mut target, &mut app); // settings dialog now open
        let runs_with_modal = app.run_counter;
        ctx.input.push_shortcut(Shortcut::command(Key::Enter));
        ctx.frame(&mut target, &mut app);
        assert_eq!(
            app.run_counter, runs_with_modal,
            "Ctrl+Enter must be suppressed while Settings modal is open"
        );
    }

    #[test]
    fn test_editor_polish_and_workspace_features() {
        let mut app = CompilerProApp::new();
        app.startup_update_checked = true;
        let long_line = format!("int x = 0; {}\n", "word ".repeat(30));
        app.tabs = vec![
            Tab {
                id: "t1".into(),
                name: "main.c".into(),
                lang: "c".into(),
                content: format!("{long_line}int foo = 1;\nint bar = foo + 2;\n"),
                saved_path: None,
                dirty: false,
            },
            Tab {
                id: "t2".into(),
                name: "extra.c".into(),
                lang: "c".into(),
                content: "void helper(void) {}\n".into(),
                saved_path: None,
                dirty: false,
            },
        ];
        app.active_tab_id = "t1".into();
        app.editor.caret = 0;
        app.editor.anchor = 0;
        app.editor.focus_requested = true;

        let mut target = Offscreen::new(1000.0, 700.0, 1.0).unwrap();
        let mut ctx = Context::new(Theme::light());
        ctx.frame(&mut target, &mut app);
        ctx.frame(&mut target, &mut app);

        // 1. Word Wrap toggle (Alt+Z) creates wrapped visual rows
        let rows_unwrapped = app.editor.cached.visual_row_count();
        ctx.input.push_shortcut(Shortcut::new('z').alt());
        ctx.frame(&mut target, &mut app);
        ctx.frame(&mut target, &mut app);
        assert!(app.settings.word_wrap, "Alt+Z should enable word wrap");
        assert!(
            app.editor.cached.visual_row_count() > rows_unwrapped,
            "wrapped row count ({}) should exceed unwrapped ({})",
            app.editor.cached.visual_row_count(),
            rows_unwrapped
        );

        // 2. Find match stats + F3 / Shift+F3 navigation
        app.find_open = true;
        app.find_query = "foo".into();
        app.editor.caret = 0;
        app.editor.anchor = 0;
        assert_eq!(app.find_match_stats().1, 2);
        ctx.input.push_shortcut(Shortcut::new(Key::F3));
        ctx.frame(&mut target, &mut app);
        assert_eq!(app.find_match_stats(), (1, 2));
        ctx.input.push_shortcut(Shortcut::new(Key::F3));
        ctx.frame(&mut target, &mut app);
        assert_eq!(app.find_match_stats(), (2, 2));
        ctx.input.push_shortcut(Shortcut::new(Key::F3).shift());
        ctx.frame(&mut target, &mut app);
        assert_eq!(app.find_match_stats(), (1, 2));

        // 3. Ctrl+D selects next occurrence
        ctx.input.push_shortcut(Shortcut::command('d'));
        ctx.frame(&mut target, &mut app);
        assert_eq!(app.find_match_stats(), (2, 2));

        // 4. F4 / Shift+F4 jumps diagnostics
        app.diagnostics = vec![
            Diagnostic {
                file: "main.c".into(),
                line: 2,
                col: 5,
                is_warning: false,
                message: "err1".into(),
            },
            Diagnostic {
                file: "main.c".into(),
                line: 3,
                col: 5,
                is_warning: true,
                message: "warn1".into(),
            },
        ];
        ctx.input.push_shortcut(Shortcut::new(Key::F4));
        ctx.frame(&mut target, &mut app);
        assert_eq!(app.editor.line_col_1based(&app.tabs[0].content).0, 2);
        ctx.input.push_shortcut(Shortcut::new(Key::F4));
        ctx.frame(&mut target, &mut app);
        assert_eq!(app.editor.line_col_1based(&app.tabs[0].content).0, 3);
        ctx.input.push_shortcut(Shortcut::new(Key::F4).shift());
        ctx.frame(&mut target, &mut app);
        assert_eq!(app.editor.line_col_1based(&app.tabs[0].content).0, 2);

        // 5. Close tab, close all files, and reopen with Ctrl+Shift+W
        app.perform_close_tab("t2");
        assert_eq!(app.tabs.len(), 1);
        ctx.input.push_shortcut(Shortcut::command('w').shift());
        ctx.frame(&mut target, &mut app);
        assert_eq!(app.tabs.len(), 2);
        assert_eq!(app.active_tab().name, "extra.c");

        app.perform_close_all_tabs();
        assert_eq!(app.tabs.len(), 1);
        assert_eq!(app.tabs[0].name, "Main.c");
        assert!(app.closed_tabs.len() >= 2);

        // 6. Recent files tracking
        app.record_recent_file("C:\\tmp\\a.c");
        app.record_recent_file("C:\\tmp\\b.cpp");
        app.record_recent_file("C:\\tmp\\a.c");
        assert_eq!(app.recent_files, vec!["C:\\tmp\\a.c", "C:\\tmp\\b.cpp"]);
        app.clear_recent_files();
        assert!(app.recent_files.is_empty());
    }
}
