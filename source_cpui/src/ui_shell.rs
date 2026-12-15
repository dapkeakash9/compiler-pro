use crate::app::CompilerProApp;
use crate::backend::{APP_VERSION, DebugCommand, send_debug_command};
use crate::editor::{show_editor_widget};
use crate::state::{
    ConfirmAction, DrawerMode, OutputPanel, PALETTE_PRESETS, RenameKind, StatusKind,
    detect_lang_from_filename, is_header_file, parse_hex_color, parse_single_diagnostic,
    resolve_palette_colors,
};
use cpui::{
    Align, Color, CursorIcon, IconName, Key, Rect, Response, Shortcut, Side, Theme, Ui,
};

#[derive(Clone, Copy)]
struct ShellPalette {
    bg: Color,
    bg_chrome: Color,
    bg_tabbar: Color,
    bg_output: Color,
    bg_subtle: Color,
    bg_hover: Color,
    border: Color,
    border_strong: Color,
    text: Color,
    text_muted: Color,
    text_subtle: Color,
    brand: Color,
    accent: Color,
    run_bg: Color,
    ok: Color,
    danger: Color,
}

impl ShellPalette {
    fn from_app(app: &CompilerProApp) -> Self {
        let pal = resolve_palette_colors(&app.settings);
        if app.theme_dark {
            Self {
                bg: Color::hex(0x0f172a),
                bg_chrome: Color::hex(0x090e1a),
                bg_tabbar: Color::hex(0x131c2e),
                bg_output: Color::hex(0x0a101d),
                bg_subtle: Color::hex(0x162033),
                bg_hover: Color::hex(0x1e293b),
                border: Color::hex(0x1e293b),
                border_strong: Color::hex(0x334155),
                text: Color::hex(0xe2e8f0),
                text_muted: Color::hex(0x94a3b8),
                text_subtle: Color::hex(0x64748b),
                brand: pal.brand_dark,
                accent: pal.accent_dark,
                run_bg: Color::hex(0xec185a),
                ok: Color::hex(0x16a34a),
                danger: Color::hex(0xdc2626),
            }
        } else {
            Self {
                bg: Color::hex(0xffffff),
                bg_chrome: Color::hex(0xf1f5f9),
                bg_tabbar: Color::hex(0xe9eef5),
                bg_output: Color::hex(0xf6f8fb),
                bg_subtle: Color::hex(0xf1f5f9),
                bg_hover: Color::hex(0xe2e8f0),
                border: Color::hex(0xdde3ec),
                border_strong: Color::hex(0xcbd5e1),
                text: Color::hex(0x0f172a),
                text_muted: Color::hex(0x64748b),
                text_subtle: Color::hex(0x94a3b8),
                brand: pal.brand_light,
                accent: pal.accent_light,
                run_bg: Color::hex(0xec185a),
                ok: Color::hex(0x16a34a),
                danger: Color::hex(0xdc2626),
            }
        }
    }
}

pub fn build_ui(app: &mut CompilerProApp, ui: &mut Ui<'_>) {
    let sp = ShellPalette::from_app(app);

    ui.column()
        .fill()
        .bg(sp.bg)
        .border(1, sp.border)
        .children(|ui| {
            build_topbar(app, ui, sp);
            build_workspace(app, ui, sp);
            build_statusbar(app, ui, sp);
        });

    build_modals(app, ui, sp);
}

fn build_topbar(app: &mut CompilerProApp, ui: &mut Ui<'_>, sp: ShellPalette) {
    let t = ui.theme();
    let (_, bar_resp) = ui
        .row()
        .w_fill()
        .h(48)
        .pl(12)
        .bg(sp.bg_chrome)
        .items_center()
        .gap(8)
        .drag_window()
        .children_with_response(|ui| {
            // Brand logo + name + version pill
            ui.row().items_center().gap(8).children(|ui| {
                ui.canvas(24, 20).pointer_events_none().paint(|p| {
                    p.rounded(Rect::new(0.5, 0.5, 23.0, 19.0), 4.5, sp.brand.alpha(0.12));
                    p.line((1.5, 1.0), (22.5, 1.0), 1.5, sp.brand);
                    p.line((1.5, 19.0), (22.5, 19.0), 1.5, sp.brand);
                    p.line((1.0, 1.5), (1.0, 18.5), 1.5, sp.brand);
                    p.line((23.0, 1.5), (23.0, 18.5), 1.5, sp.brand);
                    // </> glyph
                    p.line((8.5, 6.5), (5.5, 10.0), 1.6, sp.brand);
                    p.line((5.5, 10.0), (8.5, 13.5), 1.6, sp.brand);
                    p.line((15.5, 6.5), (18.5, 10.0), 1.6, sp.brand);
                    p.line((18.5, 10.0), (15.5, 13.5), 1.6, sp.brand);
                    p.line((13.2, 5.5), (10.8, 14.5), 1.5, sp.brand);
                });
                ui.text("Compiler Pro")
                    .text_size(16.0)
                    .font_bold()
                    .text_color(sp.brand);
                ui.row()
                    .px(7)
                    .py(2)
                    .rounded(999)
                    .bg(sp.brand.alpha(0.12))
                    .border(1, sp.brand.alpha(0.28))
                    .children(|ui| {
                        ui.text(format!("v{APP_VERSION}"))
                            .text_size(11.0)
                            .font_semibold()
                            .text_color(sp.brand);
                    });
            });

            ui.spacer();

            // Language dropdown (C / C++)
            let cur_lang = app.active_tab().lang.clone();
            let lang_label = if cur_lang == "cpp" { "C++" } else { "C" };
            let lang_btn = ui
                .button(lang_label)
                .primary()
                .icon_end(IconName::ChevronDown)
                .tooltip("Select C or C++ compiler")
                .response();
            ui.dropdown_menu(&lang_btn).align(Align::Start).children(|ui| {
                if ui
                    .menu_item("C (GCC Portable)")
                    .checked(cur_lang == "c")
                    .clicked()
                {
                    app.switch_language("c");
                }
                if ui
                    .menu_item("C++ (G++ Portable)")
                    .checked(cur_lang == "cpp")
                    .clicked()
                {
                    app.switch_language("cpp");
                }
            });

            // Run / Stop pill button (crimson when idle, red when running)
            let run_theme = Theme {
                accent: if app.running { sp.danger } else { sp.run_bg },
                accent_hover: if app.running {
                    Color::hex(0xb91c1c)
                } else {
                    Color::hex(0xd1124e)
                },
                accent_active: Color::hex(0xbe123c),
                accent_foreground: Color::hex(0xffffff),
                ..t
            };
            ui.with_theme(run_theme, |ui| {
                if ui
                    .button(if app.running { "Stop" } else { "Run" })
                    .primary()
                    .icon_end(if app.running {
                        IconName::Stop
                    } else {
                        IconName::Play
                    })
                    .tooltip("Compile & Run (F5 or Ctrl+Enter)")
                    .clicked()
                {
                    app.run_code(false);
                    app.editor.focus_requested = true;
                }
            });

            // Font size slider (Aa [slider] 14px)
            ui.row()
                .h(32)
                .px(10)
                .gap(8)
                .items_center()
                .bg(sp.bg_subtle)
                .border(1, sp.border)
                .rounded(8)
                .children(|ui| {
                    ui.text("Aa")
                        .text_size(12.0)
                        .font_bold()
                        .text_color(sp.text_muted);
                    let mut fs = app.settings.font_size.round() as u32;
                    if ui
                        .slider(&mut fs, 11..=26)
                        .step(1)
                        .w(88)
                        .tooltip("Adjust Editor Font Size (or Ctrl + Mouse Wheel)")
                        .changed()
                    {
                        app.settings.font_size = fs as f32;
                        app.editor.bump();
                        app.schedule_save_state();
                    }
                    ui.text(format!("{fs}px"))
                        .text_size(12.0)
                        .font_semibold()
                        .text_color(sp.text_muted);
                });

            // Window controls (— □ ×)
            ui.row()
                .h_fill()
                .ml(4)
                .border(0, sp.border)
                .items_center()
                .children(|ui| {
                    ui.vertical_separator();
                    // Minimize
                    let min_resp = ui
                        .row()
                        .size(44, 48)
                        .center()
                        .hover(|h| h.bg(sp.bg_hover))
                        .children_with_response(|ui| {
                            ui.canvas(12, 12).pointer_events_none().paint(|p| {
                                let c = if p.response().hovered() {
                                    sp.text
                                } else {
                                    sp.text_muted
                                };
                                p.line((2.0, 6.0), (10.0, 6.0), 1.3, c);
                            });
                        })
                        .1;
                    if min_resp.clicked() {
                        ui.minimize_window();
                    }

                    // Maximize / Restore
                    let is_max = ui.window_maximized();
                    let max_resp = ui
                        .row()
                        .size(44, 48)
                        .center()
                        .hover(|h| h.bg(sp.bg_hover))
                        .children_with_response(|ui| {
                            ui.canvas(12, 12).pointer_events_none().paint(move |p| {
                                let c = sp.text_muted;
                                if is_max {
                                    p.line((2.0, 4.0), (8.0, 4.0), 1.2, c);
                                    p.line((2.0, 4.0), (2.0, 10.0), 1.2, c);
                                    p.line((2.0, 10.0), (8.0, 10.0), 1.2, c);
                                    p.line((8.0, 4.0), (8.0, 10.0), 1.2, c);
                                    p.line((4.0, 2.0), (10.0, 2.0), 1.2, c);
                                    p.line((10.0, 2.0), (10.0, 8.0), 1.2, c);
                                    p.line((4.0, 2.0), (4.0, 4.0), 1.2, c);
                                    p.line((8.0, 8.0), (10.0, 8.0), 1.2, c);
                                } else {
                                    p.line((2.0, 2.0), (10.0, 2.0), 1.3, c);
                                    p.line((10.0, 2.0), (10.0, 10.0), 1.3, c);
                                    p.line((10.0, 10.0), (2.0, 10.0), 1.3, c);
                                    p.line((2.0, 10.0), (2.0, 2.0), 1.3, c);
                                }
                            });
                        })
                        .1;
                    if max_resp.clicked() {
                        ui.set_window_maximized(!is_max);
                    }

                    // Close
                    let close_resp = ui
                        .row()
                        .size(44, 48)
                        .center()
                        .hover(|h| h.bg(Color::hex(0xe81123)))
                        .children_with_response(|ui| {
                            ui.canvas(12, 12).pointer_events_none().paint(|p| {
                                p.line((2.5, 2.5), (9.5, 9.5), 1.4, sp.text_muted);
                                p.line((9.5, 2.5), (2.5, 9.5), 1.4, sp.text_muted);
                            });
                        })
                        .1;
                    if close_resp.clicked() {
                        app.request_app_exit();
                    }
                });
        });

    if bar_resp.clicks() == 2 {
        ui.set_window_maximized(!ui.window_maximized());
    }
    ui.separator();
}

fn build_workspace(app: &mut CompilerProApp, ui: &mut Ui<'_>, sp: ShellPalette) {
    ui.row().w_fill().h_fill().children(|ui| {
        // Activity Bar
        ui.column()
            .w(44)
            .h_fill()
            .py(8)
            .bg(sp.bg_chrome)
            .items_center()
            .justify_between()
            .children(|ui| {
                ui.column().gap(6).items_center().children(|ui| {
                    let file_menu_btn = activity_button(
                        ui,
                        IconName::Menu,
                        "File Menu",
                        false,
                        sp,
                    );
                    ui.dropdown_menu(&file_menu_btn)
                        .side(Side::Right)
                        .align(Align::Start)
                        .children(|ui| {
                            if ui
                                .menu_item("Create New File")
                                .shortcut(Shortcut::command('n'))
                                .clicked()
                            {
                                app.create_next_untitled_tab();
                            }
                            if ui
                                .menu_item("Open Local File...")
                                .shortcut(Shortcut::command('o'))
                                .clicked()
                            {
                                app.open_file_dialog(ui);
                            }
                            if ui
                                .menu_item("Save")
                                .shortcut(Shortcut::command('s'))
                                .clicked()
                            {
                                let id = app.active_tab_id.clone();
                                app.save_tab_or_dialog(ui, &id, false);
                                app.editor.focus_requested = true;
                            }
                            if ui
                                .menu_item("Save As...")
                                .shortcut(Shortcut::command('s').shift())
                                .clicked()
                            {
                                let id = app.active_tab_id.clone();
                                app.save_tab_or_dialog(ui, &id, true);
                            }
                            ui.submenu("Recent Files").children(|ui| {
                                if app.recent_files.is_empty() {
                                    ui.menu_item("No recent files").disabled(true);
                                } else {
                                    let recents = app.recent_files.clone();
                                    for p in recents {
                                        let name = std::path::Path::new(&p)
                                            .file_name()
                                            .and_then(|s| s.to_str())
                                            .unwrap_or(&p)
                                            .to_string();
                                        if ui.menu_item(&name).clicked() {
                                            app.open_path(std::path::Path::new(&p));
                                        }
                                    }
                                    ui.menu_separator();
                                    if ui.menu_item("Clear Recent Files").clicked() {
                                        app.clear_recent_files();
                                    }
                                }
                            });
                            ui.menu_separator();
                            if ui
                                .menu_item("Close File")
                                .shortcut(Shortcut::command('w'))
                                .clicked()
                            {
                                let id = app.active_tab_id.clone();
                                app.request_close_tab(&id);
                            }
                            if ui.menu_item("Close All Files").clicked() {
                                app.request_close_all_tabs();
                            }
                            if ui
                                .menu_item("Reopen Closed Tab")
                                .shortcut(Shortcut::command('w').shift())
                                .disabled(app.closed_tabs.is_empty())
                                .clicked()
                            {
                                app.reopen_closed_tab();
                            }
                            if ui.menu_item("Open Projects Folder").clicked() {
                                app.open_proj_folder();
                            }
                            ui.menu_separator();
                            if ui
                                .menu_item("Keyboard Shortcuts")
                                .shortcut(Shortcut::new(Key::F1))
                                .clicked()
                            {
                                ui.open_dialog("shortcuts");
                            }
                            if ui.menu_item("Check for Updates...").clicked() {
                                app.open_update_modal(ui);
                            }
                        });
                    let files_active = app.drawer_mode == Some(DrawerMode::Files);
                    if activity_button(
                        ui,
                        IconName::FileText,
                        "Project Files Explorer",
                        files_active,
                        sp,
                    )
                    .clicked()
                    {
                        app.toggle_drawer(DrawerMode::Files);
                    }
                    if activity_button(
                        ui,
                        IconName::Search,
                        "Find & Replace (Ctrl+F)",
                        app.find_open,
                        sp,
                    )
                    .clicked()
                    {
                        app.find_open = !app.find_open;
                        if app.find_open {
                            app.find_focus_req = true;
                        }
                    }
                });

                ui.column().gap(6).items_center().children(|ui| {
                    if activity_button(
                        ui,
                        IconName::Bug,
                        "Check Syntax & Warnings (F7)",
                        false,
                        sp,
                    )
                    .clicked()
                    {
                        app.run_code(true);
                        app.editor.focus_requested = true;
                    }
                    let hist_active = app.drawer_mode == Some(DrawerMode::History);
                    if activity_button(
                        ui,
                        IconName::History,
                        "Run History",
                        hist_active,
                        sp,
                    )
                    .clicked()
                    {
                        app.toggle_drawer(DrawerMode::History);
                    }
                    let tools_btn = activity_button(
                        ui,
                        IconName::Wrench,
                        "Tools & View",
                        false,
                        sp,
                    );
                    ui.dropdown_menu(&tools_btn)
                        .side(Side::Right)
                        .align(Align::End)
                        .children(|ui| {
                            ui.submenu("View").children(|ui| {
                                if ui.menu_item("Console (Pinned)").checked(true).clicked() {
                                    app.switch_output_panel(OutputPanel::Console);
                                }
                                let io_open = app.open_output_tabs.contains(&OutputPanel::Io);
                                if ui.menu_item("I/O").checked(io_open).clicked() {
                                    app.toggle_output_panel(OutputPanel::Io);
                                }
                                let build_open =
                                    app.open_output_tabs.contains(&OutputPanel::Build);
                                if ui.menu_item("Build Log").checked(build_open).clicked() {
                                    app.toggle_output_panel(OutputPanel::Build);
                                }
                                let dbg_open =
                                    app.open_output_tabs.contains(&OutputPanel::Debug);
                                if ui.menu_item("Debug").checked(dbg_open).clicked() {
                                    app.toggle_output_panel(OutputPanel::Debug);
                                }
                            });
                            ui.menu_separator();
                            if ui
                                .menu_item("Word Wrap")
                                .checked(app.settings.word_wrap)
                                .shortcut(Shortcut::new('z').alt())
                                .clicked()
                            {
                                app.toggle_word_wrap();
                            }
                            if ui
                                .menu_item("Next Error / Warning")
                                .shortcut(Shortcut::new(Key::F4))
                                .clicked()
                            {
                                app.jump_diagnostic(1);
                            }
                            if ui
                                .menu_item("Format Code")
                                .shortcut(Shortcut::new('f').shift().alt())
                                .clicked()
                            {
                                app.editor.format_requested = true;
                            }
                            ui.menu_separator();
                            if ui
                                .menu_item("Debug with GDB")
                                .shortcut(Shortcut::new(Key::F6))
                                .clicked()
                            {
                                app.start_debug_session();
                            }
                            if ui
                                .menu_item("Check Syntax Only")
                                .shortcut(Shortcut::new(Key::F7))
                                .clicked()
                            {
                                app.run_code(true);
                            }
                            ui.menu_separator();
                            if ui.menu_item("Open Portable CMD Terminal").clicked() {
                                app.open_cmd_terminal();
                            }
                            ui.menu_separator();
                            if ui
                                .menu_item("Compiler & Editor Settings")
                                .shortcut(Shortcut::command(','))
                                .clicked()
                            {
                                app.settings_draft = app.settings.clone();
                                ui.open_dialog("settings");
                            }
                        });
                    let info_tip = if app.backend.compiler_info.found {
                        format!(
                            "Portable Compiler Info ({})",
                            app.backend.compiler_info.gcc_short
                        )
                    } else {
                        "Portable Compiler Info (No Compiler)".to_string()
                    };
                    if activity_button(ui, IconName::Cpu, &info_tip, false, sp).clicked() {
                        ui.open_dialog("info");
                    }
                    if activity_button(
                        ui,
                        if app.theme_dark {
                            IconName::Moon
                        } else {
                            IconName::Sun
                        },
                        "Toggle Light / Dark Theme (Ctrl+Shift+T)",
                        false,
                        sp,
                    )
                    .clicked()
                    {
                        app.theme_dark = !app.theme_dark;
                        app.pending_theme_sync = true;
                        app.editor.bump();
                        app.editor.focus_requested = true;
                        app.schedule_save_state();
                    }
                    if activity_button(ui, IconName::Settings, "Settings", false, sp).clicked() {
                        app.settings_draft = app.settings.clone();
                        ui.open_dialog("settings");
                    }
                });
            });

        ui.vertical_separator();

        // Collapsible Side Drawer
        if let Some(mode) = app.drawer_mode {
            build_side_drawer(app, ui, mode, sp);
            ui.vertical_separator();
        }

        // Split Editor & Output Panes
        let prev_w = app.split_right_width;
        let mut split_w = app.split_right_width;
        ui.resizable(&mut split_w)
            .size_second()
            .min(240)
            .min_rest(280)
            .first(|ui| {
                build_editor_pane(app, ui, sp);
            })
            .second(|ui| {
                build_output_pane(app, ui, sp);
            });
        app.split_right_width = split_w;
        if (app.split_right_width - prev_w).abs() > 1.0 {
            let total_w = ui.window_size().0.max(400.0);
            app.split_percent = ((1.0 - app.split_right_width / total_w) * 100.0).clamp(25.0, 80.0);
            app.editor.bump();
            app.schedule_save_state();
        }
    });
}

fn activity_button(
    ui: &mut Ui<'_>,
    icon: IconName,
    tooltip: &str,
    active: bool,
    sp: ShellPalette,
) -> Response {
    let resp = ui
        .row()
        .size(34, 34)
        .center()
        .rounded(8)
        .when(active, |r| r.bg(sp.accent.alpha(0.14)))
        .hover(|h| h.bg(sp.bg_hover))
        .children_with_response(|ui| {
            ui.icon(icon)
                .size(18)
                .text_color(if active { sp.accent } else { sp.text_muted });
        })
        .1;
    ui.tooltip(&resp, tooltip);
    resp
}

fn build_side_drawer(
    app: &mut CompilerProApp,
    ui: &mut Ui<'_>,
    mode: DrawerMode,
    sp: ShellPalette,
) {
    ui.column()
        .w(230)
        .h_fill()
        .bg(sp.bg_subtle)
        .children(|ui| match mode {
            DrawerMode::Files => {
                ui.row()
                    .w_fill()
                    .h(38)
                    .px(10)
                    .items_center()
                    .justify_between()
                    .children(|ui| {
                        ui.text("PROJECT FILES")
                            .text_size(11.0)
                            .font_bold()
                            .text_color(sp.text_muted);
                        ui.row().gap(2).items_center().children(|ui| {
                            if ui
                                .button("Open")
                                .icon(IconName::FolderOpen)
                                .icon_only()
                                .small()
                                .ghost()
                                .tooltip("Open file from PC...")
                                .clicked()
                            {
                                app.open_file_dialog(ui);
                            }
                            if ui
                                .button("New")
                                .icon(IconName::Plus)
                                .icon_only()
                                .small()
                                .ghost()
                                .tooltip("New file")
                                .clicked()
                            {
                                app.rename_mode = Some(RenameKind::NewProjectFile {
                                    parent_rel: String::new(),
                                });
                                app.rename_input = "program.c".to_string();
                                app.rename_focus_req = true;
                                ui.open_dialog("rename");
                            }
                            if ui
                                .button("New Folder")
                                .icon(IconName::Folder)
                                .icon_only()
                                .small()
                                .ghost()
                                .tooltip("New folder")
                                .clicked()
                            {
                                app.rename_mode = Some(RenameKind::NewProjectFolder {
                                    parent_rel: String::new(),
                                });
                                app.rename_input = "src".to_string();
                                app.rename_focus_req = true;
                                ui.open_dialog("rename");
                            }
                            if ui
                                .button("Refresh")
                                .icon(IconName::Refresh)
                                .icon_only()
                                .small()
                                .ghost()
                                .tooltip("Refresh")
                                .clicked()
                            {
                                app.project_files =
                                    crate::backend::list_project_files(&app.backend.paths.projects_dir);
                            }
                        });
                    });
                ui.separator();
                let mut open_path: Option<String> = None;
                let mut toggle_dir_rel: Option<String> = None;
                let mut new_in_dir_rel: Option<String> = None;
                let mut delete_path: Option<String> = None;
                let mut rename_req: Option<(String, String, bool)> = None;
                ui.scroll().fill().p(6).gap(2).children(|ui| {
                    if app.project_files.is_empty() {
                        ui.text("No saved files in projects/ yet.\nClick Save or + to create one.")
                            .text_sm()
                            .text_color(sp.text_subtle)
                            .m(12);
                    } else {
                        for f in &app.project_files {
                            let mut visible = true;
                            let mut cur = f.rel_path.as_str();
                            while let Some((parent, _)) = cur.rsplit_once('/') {
                                if !app.expanded_project_dirs.contains(parent) {
                                    visible = false;
                                    break;
                                }
                                cur = parent;
                            }
                            if !visible {
                                continue;
                            }

                            let indent = (f.depth as u32) * 12;
                            let is_expanded =
                                f.is_dir && app.expanded_project_dirs.contains(&f.rel_path);

                            ui.key(&f.path, |ui| {
                                let row_resp = ui
                                    .row()
                                    .w_fill()
                                    .pl(6 + indent)
                                    .pr(6)
                                    .py(5)
                                    .gap(6)
                                    .rounded(6)
                                    .items_center()
                                    .hover(|h| h.bg(sp.bg_hover))
                                    .children_with_response(|ui| {
                                        if f.is_dir {
                                            ui.icon(if is_expanded {
                                                IconName::ChevronDown
                                            } else {
                                                IconName::ChevronRight
                                            })
                                            .size(13)
                                            .text_color(sp.text_muted);
                                            ui.icon(IconName::Folder)
                                                .size(15)
                                                .text_color(sp.accent);
                                            ui.text(&f.name)
                                                .text_size(12.5)
                                                .font_semibold()
                                                .truncate();
                                        } else {
                                            let is_hdr = is_header_file(&f.name);
                                            let lang = detect_lang_from_filename(&f.name);
                                            let (badge_txt, badge_bg) = if is_hdr {
                                                ("H", Color::hex(0x8b5cf6))
                                            } else if lang == "cpp" {
                                                ("C++", Color::hex(0x6366f1))
                                            } else {
                                                ("C", Color::hex(0x2563eb))
                                            };
                                            ui.row()
                                                .min_w(24)
                                                .h(18)
                                                .px(4)
                                                .center()
                                                .rounded(4)
                                                .bg(badge_bg)
                                                .children(|ui| {
                                                    ui.text(badge_txt)
                                                        .text_size(10.0)
                                                        .font_bold()
                                                        .text_color(Color::hex(0xffffff));
                                                });
                                            ui.text(&f.name).text_size(12.5).truncate();
                                        }
                                        ui.spacer();
                                        if f.is_dir
                                            && ui
                                                .button("Add")
                                                .icon(IconName::Plus)
                                                .icon_only()
                                                .small()
                                                .ghost()
                                                .tooltip("New file inside folder")
                                                .clicked()
                                        {
                                            new_in_dir_rel = Some(f.rel_path.clone());
                                        }
                                        if ui
                                            .button("Ren")
                                            .icon(IconName::Edit)
                                            .icon_only()
                                            .small()
                                            .ghost()
                                            .tooltip(if f.is_dir {
                                                "Rename folder"
                                            } else {
                                                "Rename file"
                                            })
                                            .clicked()
                                        {
                                            rename_req =
                                                Some((f.name.clone(), f.path.clone(), f.is_dir));
                                        }
                                        if ui
                                            .button("Del")
                                            .icon(IconName::Trash)
                                            .icon_only()
                                            .small()
                                            .ghost()
                                            .tooltip(if f.is_dir {
                                                "Delete folder"
                                            } else {
                                                "Delete file"
                                            })
                                            .clicked()
                                        {
                                            delete_path = Some(f.path.clone());
                                        }
                                    })
                                    .1;
                                if row_resp.clicked() {
                                    if f.is_dir {
                                        toggle_dir_rel = Some(f.rel_path.clone());
                                    } else {
                                        open_path = Some(f.path.clone());
                                    }
                                }
                            });
                        }
                    }
                });
                if let Some(rel) = toggle_dir_rel {
                    if app.expanded_project_dirs.contains(&rel) {
                        app.expanded_project_dirs.remove(&rel);
                    } else {
                        app.expanded_project_dirs.insert(rel);
                    }
                }
                if let Some(parent_rel) = new_in_dir_rel {
                    app.rename_mode = Some(RenameKind::NewProjectFile { parent_rel });
                    app.rename_input = "program.c".to_string();
                    app.rename_focus_req = true;
                    ui.open_dialog("rename");
                }
                if let Some(p) = open_path {
                    app.open_path(std::path::Path::new(&p));
                }
                if let Some(p) = delete_path {
                    app.delete_proj_file(&p);
                }
                if let Some((name, path, is_dir)) = rename_req {
                    app.rename_mode = Some(RenameKind::RenameProjectFile {
                        old_path: path,
                        is_dir,
                    });
                    app.rename_input = name;
                    app.rename_focus_req = true;
                    ui.open_dialog("rename");
                }
            }
            DrawerMode::History => {
                ui.row()
                    .w_fill()
                    .h(38)
                    .px(10)
                    .items_center()
                    .justify_between()
                    .children(|ui| {
                        ui.text("RUN HISTORY")
                            .text_size(11.0)
                            .font_bold()
                            .text_color(sp.text_muted);
                        if ui
                            .button("Clear")
                            .icon(IconName::Trash)
                            .icon_only()
                            .small()
                            .ghost()
                            .tooltip("Clear history")
                            .clicked()
                        {
                            app.history.clear();
                            app.schedule_save_state();
                        }
                    });
                ui.separator();
                let mut picked_hist: Option<usize> = None;
                ui.scroll().fill().p(6).gap(2).children(|ui| {
                    if app.history.is_empty() {
                        ui.text("No runs yet.")
                            .text_sm()
                            .text_color(sp.text_subtle)
                            .m(12);
                    } else {
                        for (i, h) in app.history.iter().enumerate() {
                            ui.key(i, |ui| {
                                let resp = ui
                                    .row()
                                    .w_fill()
                                    .px(8)
                                    .py(6)
                                    .gap(6)
                                    .rounded(6)
                                    .items_center()
                                    .hover(|hv| hv.bg(sp.bg_hover))
                                    .children_with_response(|ui| {
                                        ui.text(if h.ok { "✓" } else { "✕" })
                                            .font_bold()
                                            .text_color(if h.ok { sp.ok } else { sp.danger });
                                        ui.text(&h.file).text_size(12.5).truncate();
                                        ui.spacer();
                                        ui.text(format!("{} ms", h.ms))
                                            .text_size(11.0)
                                            .text_color(sp.text_subtle);
                                    })
                                    .1;
                                ui.tooltip(
                                    &resp,
                                    format!(
                                        "{} · {} ({} ms)",
                                        h.time,
                                        if h.ok { "Success" } else { "Failed" },
                                        h.ms
                                    ),
                                );
                                if resp.clicked() {
                                    picked_hist = Some(i);
                                }
                            });
                        }
                    }
                });
                if let Some(i) = picked_hist
                    && let Some(h) = app.history.get(i).cloned()
                {
                    app.console_stdout = h.stdout;
                    app.console_stderr = h.stderr;
                    app.exec_time_text = format!("{} ms", h.ms);
                    app.exec_badge = Some(if h.ok {
                        StatusKind::Ready
                    } else {
                        StatusKind::Error
                    });
                    app.active_output_panel = OutputPanel::Console;
                }
            }
        });
}

fn build_editor_pane(app: &mut CompilerProApp, ui: &mut Ui<'_>, sp: ShellPalette) {
    ui.column().fill().bg(sp.bg).children(|ui| {
        // Editor Tabs Bar
        let mut switch_to: Option<String> = None;
        let mut close_req: Option<String> = None;
        let mut rename_req: Option<(String, String)> = None;
        let mut add_new_tab = false;

        ui.row()
            .w_fill()
            .h(38)
            .bg(sp.bg_tabbar)
            .items_center()
            .children(|ui| {
                ui.scroll()
                    .flex_row()
                    .w_fill()
                    .h_fill()
                    .items_stretch()
                    .children(|ui| {
                        let tab_count = app.tabs.len();
                        for tab in &app.tabs {
                            let active = tab.id == app.active_tab_id;
                            let is_hdr = is_header_file(&tab.name);
                            let tag_txt = if is_hdr {
                                "H"
                            } else if tab.lang == "cpp" {
                                "C++"
                            } else {
                                "C"
                            };
                            let tag_col = if is_hdr {
                                Color::hex(0x8b5cf6)
                            } else if tab.lang == "cpp" {
                                Color::hex(0x6366f1)
                            } else {
                                Color::hex(0x2563eb)
                            };
                            ui.key(&tab.id, |ui| {
                                let tab_resp = ui
                                    .row()
                                    .h_fill()
                                    .px(12)
                                    .gap(7)
                                    .items_center()
                                    .bg(if active { sp.bg } else { sp.bg_tabbar })
                                    .hover(|h| {
                                        if !active {
                                            h.bg(sp.bg_hover)
                                        } else {
                                            h
                                        }
                                    })
                                    .children_with_response(|ui| {
                                        ui.text(tag_txt)
                                            .text_size(11.0)
                                            .font_bold()
                                            .text_color(tag_col);
                                        ui.text(&tab.name)
                                            .text_size(13.0)
                                            .when(active, |t| t.font_semibold())
                                            .text_color(if active {
                                                sp.text
                                            } else {
                                                sp.text_muted
                                            });
                                        if tab.dirty {
                                            ui.canvas(7, 7)
                                                .pointer_events_none()
                                                .paint(|p| {
                                                    p.rounded(
                                                        Rect::new(0.0, 0.0, 7.0, 7.0),
                                                        3.5,
                                                        sp.accent,
                                                    );
                                                });
                                        }
                                        if tab_count > 1 {
                                            let x_resp = ui
                                                .row()
                                                .size(18, 18)
                                                .center()
                                                .rounded(4)
                                                .hover(|h| h.bg(sp.bg_hover))
                                                .children_with_response(|ui| {
                                                    ui.text("×")
                                                        .text_size(14.0)
                                                        .text_color(sp.text_subtle);
                                                })
                                                .1;
                                            if x_resp.clicked() {
                                                close_req = Some(tab.id.clone());
                                            }
                                        }
                                    })
                                    .1;
                                if tab_resp.clicked() && close_req.as_deref() != Some(&tab.id) {
                                    switch_to = Some(tab.id.clone());
                                }
                                if tab_resp.clicks() == 2 {
                                    rename_req = Some((tab.id.clone(), tab.name.clone()));
                                }
                                ui.vertical_separator();
                            });
                        }
                    });
                if ui
                    .button("New Tab")
                    .icon(IconName::Plus)
                    .icon_only()
                    .ghost()
                    .tooltip("New C/C++ Tab (Ctrl+N)")
                    .clicked()
                {
                    add_new_tab = true;
                }
            });
        ui.separator();

        if let Some(id) = switch_to {
            app.switch_tab(&id);
        }
        if let Some(id) = close_req {
            app.request_close_tab(&id);
        }
        if let Some((id, name)) = rename_req {
            app.rename_mode = Some(RenameKind::RenameTab { tab_id: id });
            app.rename_input = name;
            app.rename_focus_req = true;
            ui.open_dialog("rename");
        }
        if add_new_tab {
            app.create_next_untitled_tab();
        }

        // Find / Replace Bar
        if app.find_open {
            ui.row()
                .w_fill()
                .px(10)
                .py(6)
                .gap(6)
                .bg(sp.bg_subtle)
                .items_center()
                .children(|ui| {
                    let find_inp = ui
                        .text_input(&mut app.find_query)
                        .placeholder("Find...")
                        .small()
                        .w(150);
                    let find_resp = find_inp.response();
                    if std::mem::take(&mut app.find_focus_req) {
                        ui.focus(&find_resp);
                    }
                    if find_resp.changed() {
                        app.editor.bump();
                    }
                    if find_resp.submitted() {
                        app.find_next(ui.input().shift);
                    }

                    let rep_resp = ui
                        .text_input(&mut app.replace_query)
                        .placeholder("Replace...")
                        .small()
                        .w(150)
                        .response();
                    if std::mem::take(&mut app.replace_focus_req) {
                        ui.focus(&rep_resp);
                    }

                    if ui
                        .button("▲")
                        .outline()
                        .small()
                        .tooltip("Previous match (Shift+F3)")
                        .clicked()
                    {
                        app.find_next(true);
                    }
                    if ui
                        .button("▼")
                        .outline()
                        .small()
                        .tooltip("Next match (F3)")
                        .clicked()
                    {
                        app.find_next(false);
                    }
                    let (cur_m, total_m) = app.find_match_stats();
                    let match_txt = if app.find_query.trim().is_empty() {
                        String::new()
                    } else if total_m == 0 {
                        "No matches".to_string()
                    } else {
                        format!("{cur_m} / {total_m}")
                    };
                    if !match_txt.is_empty() {
                        ui.text(&match_txt)
                            .text_size(11.5)
                            .text_color(if total_m == 0 {
                                sp.danger
                            } else {
                                sp.text_muted
                            });
                    }
                    if ui.button("Replace").outline().small().clicked() {
                        app.replace_one();
                    }
                    if ui.button("All").outline().small().clicked() {
                        app.replace_all();
                    }
                    if ui.button("✕").ghost().small().clicked() {
                        app.find_open = false;
                        app.editor.bump();
                        app.editor.focus_requested = true;
                    }
                });
            ui.separator();
        }

        // Native CPU-Rendered C/C++ Editor
        let idx = app.active_tab_idx();
        let tab_id = app.tabs[idx].id.clone();
        let tab_name = app.tabs[idx].name.clone();
        let bps = app
            .breakpoints
            .get(&tab_name.to_ascii_lowercase())
            .cloned()
            .unwrap_or_default();
        let dbg_line = app
            .debug_line
            .as_ref()
            .map(|(f, ln)| (f.as_str(), *ln));
        let find_q = if app.find_open {
            app.find_query.as_str()
        } else {
            ""
        };

        let (editor_resp, outcome) = show_editor_widget(
            ui,
            &mut app.editor,
            &tab_id,
            &tab_name,
            &mut app.tabs[idx].content,
            &app.settings,
            &app.diagnostics,
            &bps,
            dbg_line,
            find_q,
        );

        if outcome.content_changed {
            app.tabs[idx].dirty = true;
            app.schedule_save_state();
        }
        if let Some(bp_line) = outcome.toggled_breakpoint_line {
            app.toggle_breakpoint(bp_line);
        }
        if outcome.font_size_delta.abs() > 0.01 {
            app.settings.font_size =
                (app.settings.font_size + outcome.font_size_delta).clamp(11.0, 26.0);
            app.editor.bump();
            app.schedule_save_state();
        }

        // Right-click Context Menu on Editor
        ui.context_menu(&editor_resp).children(|ui| {
            let has_sel = app.editor.has_selection();
            if ui
                .menu_item("Cut")
                .shortcut(Shortcut::command('x'))
                .disabled(!has_sel)
                .clicked()
            {
                app.editor.cut_requested = true;
            }
            if ui
                .menu_item("Copy")
                .shortcut(Shortcut::command('c'))
                .disabled(!has_sel)
                .clicked()
            {
                app.editor.copy_requested = true;
            }
            if ui
                .menu_item("Paste")
                .shortcut(Shortcut::command('v'))
                .clicked()
                && let Some(clip) = ui.clipboard_text()
            {
                let range = app.editor.selection_range();
                let history = app.editor.undo_map.entry(tab_id.clone()).or_default();
                let mut caret = app.editor.caret;
                let mut anchor = app.editor.anchor;
                history.replace(
                    &mut app.tabs[idx].content,
                    &mut caret,
                    &mut anchor,
                    range,
                    &clip.replace("\r\n", "\n"),
                    0,
                );
                app.editor.caret = caret;
                app.editor.anchor = anchor;
                app.tabs[idx].dirty = true;
                app.editor.bump();
                app.schedule_save_state();
            }
            ui.menu_separator();
            if ui
                .menu_item("Select All")
                .shortcut(Shortcut::command('a'))
                .clicked()
            {
                app.editor.select_all_requested = true;
            }
            if ui
                .menu_item("Toggle Comment")
                .shortcut(Shortcut::command('/'))
                .clicked()
            {
                app.editor.toggle_comment_requested = true;
            }
            if ui
                .menu_item("Format Code")
                .shortcut(Shortcut::new('f').shift().alt())
                .clicked()
            {
                app.editor.format_requested = true;
            }
            if ui
                .menu_item("Find / Replace")
                .shortcut(Shortcut::command('f'))
                .clicked()
            {
                app.find_open = true;
                app.find_focus_req = true;
            }
            ui.menu_separator();
            if ui
                .menu_item(if app.running { "Stop Program" } else { "Run Code" })
                .shortcut(Shortcut::new(Key::F5))
                .clicked()
            {
                app.run_code(false);
            }
        });
    });
}

fn build_output_pane(app: &mut CompilerProApp, ui: &mut Ui<'_>, sp: ShellPalette) {
    ui.column().fill().bg(sp.bg_output).children(|ui| {
        // Output Tabs Bar
        let mut switch_to: Option<OutputPanel> = None;
        let mut close_panel: Option<OutputPanel> = None;
        let mut clear_console = false;

        ui.row()
            .w_fill()
            .h(38)
            .px(8)
            .bg(sp.bg_tabbar)
            .items_center()
            .justify_between()
            .children(|ui| {
                ui.row().h_fill().gap(2).items_center().children(|ui| {
                    output_tab_button(
                        ui,
                        OutputPanel::Console,
                        "Console",
                        IconName::Terminal,
                        false,
                        app.active_output_panel == OutputPanel::Console,
                        sp,
                        &mut switch_to,
                        &mut close_panel,
                    );
                    if app.open_output_tabs.contains(&OutputPanel::Io) {
                        output_tab_button(
                            ui,
                            OutputPanel::Io,
                            "I/O",
                            IconName::FileText,
                            true,
                            app.active_output_panel == OutputPanel::Io,
                            sp,
                            &mut switch_to,
                            &mut close_panel,
                        );
                    }
                    if app.open_output_tabs.contains(&OutputPanel::Build) {
                        output_tab_button(
                            ui,
                            OutputPanel::Build,
                            "Build Log",
                            IconName::Wrench,
                            true,
                            app.active_output_panel == OutputPanel::Build,
                            sp,
                            &mut switch_to,
                            &mut close_panel,
                        );
                    }
                    if app.open_output_tabs.contains(&OutputPanel::Debug) {
                        output_tab_button(
                            ui,
                            OutputPanel::Debug,
                            "Debug",
                            IconName::Bug,
                            true,
                            app.active_output_panel == OutputPanel::Debug,
                            sp,
                            &mut switch_to,
                            &mut close_panel,
                        );
                    }
                });

                ui.row().gap(8).items_center().children(|ui| {
                    if !app.exec_time_text.is_empty() {
                        ui.text(&app.exec_time_text)
                            .text_size(12.0)
                            .text_color(sp.text_muted);
                    }
                    if let Some(kind) = app.exec_badge {
                        let (sym, col) = match kind {
                            StatusKind::Ready => ("✓", sp.ok),
                            StatusKind::Error => ("✕", sp.danger),
                            StatusKind::Compiling => ("⋯", sp.accent),
                        };
                        ui.row()
                            .size(18, 18)
                            .center()
                            .rounded(9)
                            .border(1.5, col)
                            .children(|ui| {
                                ui.text(sym).text_size(11.0).font_bold().text_color(col);
                            });
                    }
                    if (!app.console_stdout.is_empty() || !app.console_stderr.is_empty())
                        && ui
                            .button("Copy Output")
                            .icon(IconName::Copy)
                            .icon_only()
                            .small()
                            .ghost()
                            .tooltip("Copy console output")
                            .clicked()
                    {
                        let mut combined = app.console_stdout.clone();
                        if !app.console_stderr.is_empty() {
                            if !combined.is_empty() && !combined.ends_with('\n') {
                                combined.push('\n');
                            }
                            combined.push_str(&app.console_stderr);
                        }
                        ui.copy_text(&combined);
                        app.status_kind = StatusKind::Ready;
                        app.status_text = "Copied output".to_string();
                        app.editor.focus_requested = true;
                    }
                    if ui
                        .button("Clear Console")
                        .icon(IconName::Trash)
                        .icon_only()
                        .small()
                        .ghost()
                        .tooltip("Clear Console")
                        .clicked()
                    {
                        clear_console = true;
                    }
                });
            });
        ui.separator();

        if let Some(p) = switch_to {
            app.switch_output_panel(p);
        }
        if let Some(p) = close_panel {
            app.close_output_panel(p);
        }
        if clear_console {
            app.console_stdout.clear();
            app.console_stderr.clear();
            app.exec_time_text.clear();
            app.exec_badge = None;
            app.editor.focus_requested = true;
        }

        // Panel Body
        match app.active_output_panel {
            OutputPanel::Console => build_console_panel(app, ui, sp),
            OutputPanel::Io => build_io_panel(app, ui, sp),
            OutputPanel::Build => build_log_panel(app, ui, sp),
            OutputPanel::Debug => build_debug_panel(app, ui, sp),
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn output_tab_button(
    ui: &mut Ui<'_>,
    panel: OutputPanel,
    label: &str,
    icon: IconName,
    closable: bool,
    active: bool,
    sp: ShellPalette,
    switch_to: &mut Option<OutputPanel>,
    close_panel: &mut Option<OutputPanel>,
) {
    let mut closed_clicked = false;
    let resp = ui
        .row()
        .h_fill()
        .px(9)
        .gap(5)
        .items_center()
        .bg(if active { sp.bg_output } else { Color::hex(0).alpha(0.0) })
        .hover(|h| h.bg(sp.bg_hover))
        .children_with_response(|ui| {
            ui.icon(icon)
                .size(13)
                .text_color(if active { sp.text } else { sp.text_muted });
            ui.text(label)
                .text_size(12.5)
                .when(active, |t| t.font_semibold())
                .text_color(if active { sp.text } else { sp.text_muted });
            if closable {
                let c = ui
                    .row()
                    .size(16, 16)
                    .center()
                    .rounded(4)
                    .hover(|h| h.bg(sp.bg_hover))
                    .children_with_response(|ui| {
                        ui.text("×").text_size(13.0).text_color(sp.text_subtle);
                    })
                    .1;
                if c.clicked() {
                    closed_clicked = true;
                    *close_panel = Some(panel);
                }
            }
        })
        .1;
    if resp.clicked() && !closed_clicked {
        *switch_to = Some(panel);
    }
}

fn build_console_panel(app: &mut CompilerProApp, ui: &mut Ui<'_>, sp: ShellPalette) {
    let mut jump_target: Option<(String, usize, usize)> = None;

    ui.scroll()
        .fill()
        .stick_to_end()
        .p(12)
        .gap(6)
        .children(|ui| {
            if app.console_stdout.is_empty() && app.console_stderr.is_empty() {
                let msg = if app.running {
                    "Running..."
                } else {
                    "Click Run (or press F5 / Ctrl+Enter) to compile and execute your code."
                };
                ui.text(msg).text_size(13.0).text_color(sp.text_subtle);
            } else {
                if !app.console_stdout.is_empty() {
                    ui.text(&app.console_stdout)
                        .mono()
                        .text_size(13.5)
                        .text_color(sp.text)
                        .selectable();
                }
                if !app.console_stderr.is_empty() {
                    for (idx, line) in app.console_stderr.lines().enumerate() {
                        ui.key(idx, |ui| {
                            if let Some(d) = parse_single_diagnostic(line) {
                                let link_label = format!("{}:{}:{}:", d.file, d.line, d.col);
                                let rest = format!(
                                    " {}: {}",
                                    if d.is_warning { "warning" } else { "error" },
                                    d.message
                                );
                                let clicked = ui
                                    .rich_text(|r| {
                                        r.link(&link_label, 1usize);
                                        r.text(&rest).text_color(sp.danger);
                                    })
                                    .text_size(13.0)
                                    .selectable()
                                    .clicked_key();
                                if clicked.is_some() {
                                    jump_target = Some((d.file, d.line, d.col));
                                }
                            } else {
                                ui.text(line)
                                    .mono()
                                    .text_size(13.0)
                                    .text_color(sp.danger)
                                    .selectable();
                            }
                        });
                    }
                }
            }
        });

    if let Some((f, ln, col)) = jump_target {
        app.jump_to_location(&f, ln, col);
    }

    if app.running {
        ui.separator();
        ui.row()
            .w_fill()
            .px(10)
            .py(8)
            .gap(6)
            .bg(sp.bg_subtle)
            .items_center()
            .children(|ui| {
                ui.text(">").mono().font_bold().text_color(sp.accent);
                let inp = ui
                    .text_input(&mut app.interactive_stdin)
                    .placeholder("Program is running — type input and press Enter...")
                    .mono()
                    .w_fill();
                if inp.submitted() {
                    app.send_interactive_stdin();
                }
                if ui.button("Send").primary().small().clicked() {
                    app.send_interactive_stdin();
                }
                if ui
                    .button("EOF")
                    .outline()
                    .small()
                    .tooltip("Send EOF (close stdin)")
                    .clicked()
                {
                    app.send_interactive_eof();
                }
            });
    }
}

fn build_io_panel(app: &mut CompilerProApp, ui: &mut Ui<'_>, sp: ShellPalette) {
    ui.column().fill().p(14).gap(10).children(|ui| {
        ui.text("Command-Line Arguments (argc / argv)")
            .text_size(12.0)
            .font_semibold()
            .text_color(sp.text_muted);
        if ui
            .text_input(&mut app.cli_args)
            .placeholder(r#"e.g. --count 5 "hello world""#)
            .mono()
            .w_fill()
            .changed()
        {
            app.schedule_save_state();
        }

        ui.row().w_fill().items_center().justify_between().children(|ui| {
            ui.text("Standard Input (stdin)")
                .text_size(12.5)
                .font_semibold()
                .text_color(sp.text);
            if ui.button("Clear").link().small().clicked() {
                app.stdin_text.clear();
                app.schedule_save_state();
            }
        });

        ui.text("Enter input lines before clicking Run (used by scanf, cin, fgets, getline). Leave blank to type interactively in Console while running.")
            .text_size(12.0)
            .text_color(sp.text_muted);

        if ui
            .textarea(&mut app.stdin_text)
            .placeholder("Example:\n5\n10 20")
            .mono()
            .no_wrap()
            .h_fill()
            .w_fill()
            .changed()
        {
            app.schedule_save_state();
        }
    });
}

fn build_log_panel(app: &mut CompilerProApp, ui: &mut Ui<'_>, sp: ShellPalette) {
    let mut jump_target: Option<(String, usize, usize)> = None;
    ui.scroll().fill().p(14).gap(10).children(|ui| {
        if app.build_log_cmd.is_empty() && app.build_log_status.is_none() {
            ui.text("No build run yet.")
                .text_size(13.0)
                .text_color(sp.text_subtle);
        } else {
            ui.column()
                .w_fill()
                .p(10)
                .bg(sp.bg_subtle)
                .border(1, sp.border)
                .rounded(6)
                .children(|ui| {
                    ui.text(format!("$ {}", app.build_log_cmd))
                        .mono()
                        .text_size(12.0)
                        .text_color(sp.text_muted)
                        .selectable();
                });

            if let Some((ok, ms)) = app.build_log_status {
                ui.row().gap(6).items_center().children(|ui| {
                    ui.text("Status:").text_size(12.5).text_color(sp.text);
                    ui.text(if ok { "Succeeded" } else { "Failed" })
                        .text_size(12.5)
                        .font_bold()
                        .text_color(if ok { sp.ok } else { sp.danger });
                    ui.text(format!("({ms} ms)"))
                        .text_size(12.5)
                        .text_color(sp.text_muted);
                });
            }

            if app.build_log_diag.is_empty() {
                ui.text("No compiler warnings or errors.")
                    .text_size(12.5)
                    .text_color(sp.text_subtle);
            } else {
                for (idx, line) in app.build_log_diag.lines().enumerate() {
                    ui.key(idx, |ui| {
                        if let Some(d) = parse_single_diagnostic(line) {
                            let link_label = format!("{}:{}:{}:", d.file, d.line, d.col);
                            let rest = format!(
                                " {}: {}",
                                if d.is_warning { "warning" } else { "error" },
                                d.message
                            );
                            if ui
                                .rich_text(|r| {
                                    r.link(&link_label, 1usize);
                                    r.text(&rest);
                                })
                                .text_size(12.5)
                                .selectable()
                                .clicked_key()
                                .is_some()
                            {
                                jump_target = Some((d.file, d.line, d.col));
                            }
                        } else {
                            ui.text(line)
                                .mono()
                                .text_size(12.5)
                                .text_color(sp.text)
                                .selectable();
                        }
                    });
                }
            }
        }
    });
    if let Some((f, ln, col)) = jump_target {
        app.jump_to_location(&f, ln, col);
    }
}

fn build_debug_panel(app: &mut CompilerProApp, ui: &mut Ui<'_>, sp: ShellPalette) {
    ui.column().fill().children(|ui| {
        // Toolbar
        ui.flow()
            .w_fill()
            .px(12)
            .py(8)
            .gap(6)
            .bg(sp.bg_subtle)
            .children(|ui| {
                if ui
                    .button("▶ Debug")
                    .primary()
                    .small()
                    .disabled(app.debugging)
                    .tooltip("Start GDB Debugging (F6)")
                    .clicked()
                {
                    app.start_debug_session();
                }
                if ui
                    .button("Continue")
                    .outline()
                    .small()
                    .disabled(!app.debugging || !app.debug_paused)
                    .tooltip("Continue (F8)")
                    .clicked()
                {
                    app.debug_paused = false;
                    app.debug_banner = "Running under GDB...".to_string();
                    send_debug_command(&app.backend, DebugCommand::Continue);
                }
                if ui
                    .button("Step Over")
                    .outline()
                    .small()
                    .disabled(!app.debugging || !app.debug_paused)
                    .tooltip("Step Over (F10)")
                    .clicked()
                {
                    app.debug_paused = false;
                    send_debug_command(&app.backend, DebugCommand::Next);
                }
                if ui
                    .button("Step Into")
                    .outline()
                    .small()
                    .disabled(!app.debugging || !app.debug_paused)
                    .tooltip("Step Into (F11)")
                    .clicked()
                {
                    app.debug_paused = false;
                    send_debug_command(&app.backend, DebugCommand::Step);
                }
                if ui
                    .button("Step Out")
                    .outline()
                    .small()
                    .disabled(!app.debugging || !app.debug_paused)
                    .tooltip("Step Out (Shift+F11)")
                    .clicked()
                {
                    app.debug_paused = false;
                    send_debug_command(&app.backend, DebugCommand::Finish);
                }
                if ui
                    .button("■ Stop")
                    .danger()
                    .small()
                    .disabled(!app.debugging)
                    .tooltip("Stop Debugger")
                    .clicked()
                {
                    app.force_stop();
                }
            });
        ui.separator();

        // Status banner
        ui.row().w_fill().px(12).py(8).children(|ui| {
            ui.text(&app.debug_banner)
                .text_size(12.0)
                .text_color(sp.text_muted);
        });
        ui.separator();

        // Eval row
        ui.row()
            .w_fill()
            .px(12)
            .py(8)
            .gap(6)
            .items_center()
            .children(|ui| {
                let eval_inp = ui
                    .text_input(&mut app.debug_eval_input)
                    .placeholder("Watch / evaluate expression (e.g. a + b, *ptr) & press Enter...")
                    .mono()
                    .small()
                    .w_fill()
                    .disabled(!app.debugging || !app.debug_paused);
                let submit = eval_inp.submitted();
                let click = ui
                    .button("Eval")
                    .outline()
                    .small()
                    .disabled(!app.debugging || !app.debug_paused)
                    .clicked();
                if (submit || click) && !app.debug_eval_input.trim().is_empty() {
                    send_debug_command(
                        &app.backend,
                        DebugCommand::Eval(app.debug_eval_input.trim().to_string()),
                    );
                }
            });
        ui.separator();

        if !app.debug_eval_out.is_empty() {
            ui.row()
                .w_fill()
                .px(12)
                .py(6)
                .bg(sp.bg_subtle)
                .children(|ui| {
                    ui.text(&app.debug_eval_out)
                        .mono()
                        .text_size(12.0)
                        .text_color(sp.accent)
                        .selectable();
                });
            ui.separator();
        }

        // Locals & Call stack
        ui.scroll().fill().children(|ui| {
            ui.column().w_fill().p(12).gap(6).children(|ui| {
                ui.text("LOCAL VARIABLES")
                    .text_size(11.0)
                    .font_bold()
                    .text_color(sp.text_subtle);
                if app.debug_locals.is_empty() {
                    ui.text(if app.debugging {
                        "No local variables in current scope."
                    } else {
                        "No active debug session."
                    })
                    .text_size(12.5)
                    .text_color(sp.text_subtle);
                } else {
                    for v in &app.debug_locals {
                        ui.row()
                            .w_fill()
                            .px(8)
                            .py(5)
                            .gap(10)
                            .bg(sp.bg_subtle)
                            .rounded(5)
                            .justify_between()
                            .children(|ui| {
                                ui.row().gap(6).children(|ui| {
                                    ui.text(&v.name)
                                        .mono()
                                        .text_size(12.0)
                                        .font_semibold()
                                        .text_color(sp.accent);
                                    if !v.ty.is_empty() {
                                        ui.text(format!("({})", v.ty))
                                            .mono()
                                            .text_size(11.5)
                                            .text_color(sp.text_subtle);
                                    }
                                });
                                ui.text(if v.value.is_empty() { "?" } else { &v.value })
                                    .mono()
                                    .text_size(12.0)
                                    .text_color(sp.text)
                                    .selectable();
                            });
                    }
                }
            });
            ui.separator();
            let mut jump_frame: Option<(String, usize)> = None;
            ui.column().w_fill().p(12).gap(6).children(|ui| {
                ui.text("CALL STACK")
                    .text_size(11.0)
                    .font_bold()
                    .text_color(sp.text_subtle);
                if app.debug_frames.is_empty() {
                    ui.text("No active debug session.")
                        .text_size(12.5)
                        .text_color(sp.text_subtle);
                } else {
                    for f in &app.debug_frames {
                        let base = f.file.rsplit(['\\', '/']).next().unwrap_or(&f.file);
                        let r = ui
                            .row()
                            .w_fill()
                            .px(8)
                            .py(5)
                            .gap(10)
                            .bg(sp.bg_subtle)
                            .hover(|h| h.bg(sp.bg_hover))
                            .rounded(5)
                            .justify_between()
                            .children_with_response(|ui| {
                                ui.text(format!("#{} {}", f.level, f.func))
                                    .mono()
                                    .text_size(12.0)
                                    .font_semibold()
                                    .text_color(sp.accent);
                                if !base.is_empty() {
                                    ui.text(format!("{base}:{}", f.line))
                                        .mono()
                                        .text_size(12.0)
                                        .text_color(sp.text);
                                }
                            })
                            .1;
                        if r.clicked()
                            && !f.file.is_empty()
                            && let Ok(ln) = f.line.parse::<usize>()
                        {
                            jump_frame = Some((f.file.clone(), ln));
                        }
                    }
                }
            });
            if let Some((f, ln)) = jump_frame {
                app.jump_to_location(&f, ln, 1);
            }
        });
    });
}

fn build_statusbar(app: &mut CompilerProApp, ui: &mut Ui<'_>, sp: ShellPalette) {
    ui.separator();
    let idx = app.active_tab_idx();
    let text = app.tabs[idx].content.clone();
    let (ln, col) = app.editor.line_col_1based(&text);

    ui.row()
        .w_fill()
        .h(26)
        .px(12)
        .bg(sp.bg_chrome)
        .items_center()
        .justify_between()
        .children(|ui| {
            // Left: attribution only
            ui.row().gap(4).items_center().children(|ui| {
                ui.text("Made with").text_size(12.0).text_color(sp.text_muted);
                ui.text("♥")
                    .text_size(12.5)
                    .text_color(Color::hex(0xec185a));
                ui.text("by").text_size(12.0).text_color(sp.text_muted);
                ui.text("Akash Dapke")
                    .text_size(12.0)
                    .font_semibold()
                    .text_color(sp.text);
            });

            // Right: Ln/Col, Terminal, and Status
            ui.row().gap(14).items_center().children(|ui| {
                ui.text(format!("Ln {ln}, Col {col}"))
                    .text_size(12.0)
                    .text_color(sp.text_muted);

                let term_resp = ui
                    .row()
                    .px(5)
                    .py(2)
                    .rounded(4)
                    .hover(|h| h.bg(sp.bg_hover))
                    .children_with_response(|ui| {
                        ui.text(">_ Terminal")
                            .text_size(12.0)
                            .text_color(sp.text_muted);
                    })
                    .1;
                ui.tooltip(
                    &term_resp,
                    "Open Portable Windows Terminal (with gcc/g++ on PATH)",
                );
                if term_resp.clicked() {
                    app.open_cmd_terminal();
                }

                let st_col = match app.status_kind {
                    StatusKind::Ready => sp.ok,
                    StatusKind::Compiling => sp.accent,
                    StatusKind::Error => sp.danger,
                };
                ui.row().gap(5).items_center().children(|ui| {
                    ui.icon(IconName::Check).size(13).text_color(st_col);
                    ui.text(&app.status_text)
                        .text_size(12.0)
                        .font_medium()
                        .text_color(st_col);
                });
            });
        });
}

fn build_modals(app: &mut CompilerProApp, ui: &mut Ui<'_>, sp: ShellPalette) {
    // 1. Settings Modal
    ui.dialog("settings")
        .title("Compiler & Editor Settings")
        .children(|ui| {
            ui.column().w_fill().gap(12).children(|ui| {
                let c_stds = [
                    ("c11".to_string(), "C11 (-std=c11)"),
                    ("c17".to_string(), "C17 (-std=c17)"),
                    ("c23".to_string(), "C23 (-std=c23)"),
                    ("c99".to_string(), "C99 (-std=c99)"),
                ];
                ui.field("C Language Standard").children(|ui| {
                    ui.select(&mut app.settings_draft.c_std, &c_stds).w_fill();
                });

                let cpp_stds = [
                    ("c++17".to_string(), "C++17 (-std=c++17)"),
                    ("c++20".to_string(), "C++20 (-std=c++20)"),
                    ("c++23".to_string(), "C++23 (-std=c++23)"),
                    ("c++14".to_string(), "C++14 (-std=c++14)"),
                ];
                ui.field("C++ Language Standard").children(|ui| {
                    ui.select(&mut app.settings_draft.cpp_std, &cpp_stds).w_fill();
                });

                ui.field("Extra Compiler Flags").children(|ui| {
                    ui.text_input(&mut app.settings_draft.flags)
                        .placeholder("-Wall -Wextra -O2")
                        .mono()
                        .w_fill();
                });

                ui.row().w_fill().gap(10).children(|ui| {
                    ui.column().w_fill().gap(4).children(|ui| {
                        ui.text("Font Size (px)")
                            .text_size(12.0)
                            .font_semibold()
                            .text_color(sp.text_muted);
                        let mut fs = app.settings_draft.font_size.round() as u32;
                        if ui.number_input(&mut fs, 11..=26).w_fill().changed() {
                            app.settings_draft.font_size = fs as f32;
                        }
                    });
                    ui.column().w_fill().gap(4).children(|ui| {
                        ui.text("Tab Size")
                            .text_size(12.0)
                            .font_semibold()
                            .text_color(sp.text_muted);
                        let tabs = [(2usize, "2 spaces"), (4usize, "4 spaces")];
                        ui.select(&mut app.settings_draft.tab_size, &tabs).w_fill();
                    });
                });

                // Theme Color Palette
                ui.field("Theme Color Palette").children(|ui| {
                    ui.row()
                        .w_fill()
                        .px(10)
                        .py(6)
                        .bg(sp.bg_subtle)
                        .border(1, sp.border_strong)
                        .rounded(8)
                        .items_center()
                        .justify_between()
                        .children(|ui| {
                            ui.row().gap(8).items_center().children(|ui| {
                                for (key, title, hex) in PALETTE_PRESETS {
                                    let active = app.settings_draft.accent_palette == key;
                                    let color = Color::hex(hex);
                                    let sw = ui
                                        .canvas(24, 24)
                                        .paint(move |p| {
                                            p.rounded(Rect::new(2.0, 2.0, 20.0, 20.0), 10.0, color);
                                            if active {
                                                p.circle((12.0, 12.0), 11.0, 2.0, sp.text);
                                            }
                                        });
                                    ui.tooltip(&sw, title);
                                    if sw.hovered() {
                                        ui.set_cursor(CursorIcon::Pointer);
                                    }
                                    if sw.clicked() {
                                        app.settings_draft.accent_palette = key.to_string();
                                        app.settings.accent_palette = key.to_string();
                                        app.pending_theme_sync = true;
                                        app.schedule_save_state();
                                    }
                                }
                            });
                            ui.row().gap(6).items_center().children(|ui| {
                                ui.text("Hex")
                                    .text_size(11.5)
                                    .font_semibold()
                                    .text_color(sp.text_muted);
                                if ui
                                    .text_input(&mut app.settings_draft.accent_custom)
                                    .small()
                                    .mono()
                                    .w(82)
                                    .changed()
                                    && parse_hex_color(&app.settings_draft.accent_custom).is_some()
                                {
                                    app.settings_draft.accent_palette = "custom".to_string();
                                    app.settings.accent_palette = "custom".to_string();
                                    app.settings.accent_custom =
                                        app.settings_draft.accent_custom.clone();
                                    app.pending_theme_sync = true;
                                    app.schedule_save_state();
                                }
                            });
                        });
                });

                let timeouts = [
                    (0u64, "Off (Manual Stop)"),
                    (10u64, "10 seconds"),
                    (30u64, "30 seconds"),
                    (60u64, "60 seconds"),
                ];
                ui.field("Execution Timeout (Infinite-Loop Guard)")
                    .children(|ui| {
                        ui.select(&mut app.settings_draft.timeout_secs, &timeouts)
                            .w_fill();
                    });

                ui.checkbox(
                    &mut app.settings_draft.highlight_errors,
                    "Highlight compiler errors & warnings in editor",
                );
                ui.checkbox(
                    &mut app.settings_draft.autocomplete,
                    "Auto-trigger C/C++ autocomplete while typing",
                );
                ui.checkbox(
                    &mut app.settings_draft.word_wrap,
                    "Wrap long lines in editor (Alt+Z)",
                );
                ui.checkbox(
                    &mut app.settings_draft.multi_file,
                    "Compile & link all open source tabs together (Multi-file project)",
                );
                ui.checkbox(
                    &mut app.settings_draft.static_link,
                    "Static link executables (-static) — slower compile, larger temp binary",
                );

                ui.row().w_fill().justify_end().gap(8).children(|ui| {
                    if ui.button("Cancel").outline().clicked() {
                        ui.close_dialog("settings");
                    }
                    if ui.button("Apply Settings").primary().clicked() {
                        app.settings = app.settings_draft.clone();
                        app.settings.font_size = app.settings.font_size.clamp(11.0, 26.0);
                        app.pending_theme_sync = true;
                        app.editor.bump();
                        app.schedule_save_state();
                        ui.close_dialog("settings");
                    }
                });
            });
        });

    // 2. Info Modal
    ui.dialog("info")
        .title("Portable C & C++ Environment")
        .children(|ui| {
            let c = app.backend.compiler_info.clone();
            ui.column().w_fill().gap(10).children(|ui| {
                ui.column()
                    .w_fill()
                    .p(10)
                    .bg(sp.bg_subtle)
                    .border(1, sp.border)
                    .rounded(7)
                    .items_center()
                    .gap(2)
                    .children(|ui| {
                        ui.text(format!("Compiler Pro v{APP_VERSION} (CPUI Native)"))
                            .text_size(13.5)
                            .font_bold()
                            .text_color(sp.brand);
                        ui.text("Made with ♥ by Akash Dapke")
                            .text_size(12.5)
                            .font_semibold()
                            .text_color(sp.text);
                    });
                info_kv(ui, sp, "GCC (C COMPILER)", &c.gcc_version);
                info_kv(ui, sp, "G++ (C++ COMPILER)", &c.gpp_version);
                info_kv(
                    ui,
                    sp,
                    "GDB DEBUGGER",
                    if c.gdb_found { &c.gdb_path } else { "Not found" },
                );
                info_kv(ui, sp, "PORTABLE PROJECTS FOLDER", &c.projects_dir);
                info_kv(ui, sp, "PORTABLE DATA FOLDER", &c.data_dir);
                ui.text("Zero WebView2 dependency — pure CPU-rendered native Windows IDE. Copy CompilerPro-CPUI.exe and compiler\\ to any Windows 10/11 PC or USB drive.")
                    .text_size(12.0)
                    .text_color(sp.text_muted);
                ui.row().w_fill().justify_end().gap(8).children(|ui| {
                    if ui.button("Check for Updates").outline().clicked() {
                        ui.close_dialog("info");
                        app.open_update_modal(ui);
                    }
                    if ui.button("Close").primary().clicked() {
                        ui.close_dialog("info");
                    }
                });
            });
        });

    // 3. Software Update Modal
    ui.dialog("update").title("Software Update").children(|ui| {
        ui.column().w_fill().gap(10).children(|ui| {
            ui.text(&app.update_state.status_text)
                .text_size(13.0)
                .text_color(if app.update_state.is_error {
                    sp.danger
                } else {
                    sp.text
                });
            if !app.update_state.notes.is_empty() {
                ui.scroll()
                    .w_fill()
                    .max_h(140)
                    .p(8)
                    .bg(sp.bg_subtle)
                    .border(1, sp.border)
                    .rounded(6)
                    .children(|ui| {
                        ui.text(&app.update_state.notes)
                            .text_size(12.0)
                            .text_color(sp.text_muted);
                    });
            }
            if app.update_state.downloading {
                ui.progress(app.update_state.progress_pct as f64 / 100.0)
                    .w_fill();
                ui.text(&app.update_state.progress_label)
                    .text_size(11.5)
                    .text_color(sp.text_muted);
            }
            ui.row().w_fill().justify_end().gap(8).children(|ui| {
                if let Some(url) = app.update_state.release_url.clone()
                    && ui.button("View Release").outline().clicked()
                {
                    app.open_release_url(&url);
                }
                if ui.button("Close").outline().clicked() {
                    ui.close_dialog("update");
                }
                if app.update_state.available_version.is_some()
                    && ui
                        .button("Download & Restart")
                        .primary()
                        .disabled(app.update_state.downloading)
                        .clicked()
                {
                    app.trigger_install_update();
                }
            });
        });
    });

    // 4. Rename / New File Modal
    let rename_title = match &app.rename_mode {
        Some(RenameKind::RenameTab { .. }) => "Rename Tab",
        Some(RenameKind::RenameProjectFile { is_dir: true, .. }) => "Rename Project Folder",
        Some(RenameKind::RenameProjectFile { is_dir: false, .. }) => "Rename Project File",
        Some(RenameKind::NewProjectFolder { .. }) => "Create Folder in Projects",
        Some(RenameKind::NewProjectFile { .. }) => "Create File in Projects Folder",
        _ => "New File Tab",
    };
    let rename_field = match &app.rename_mode {
        Some(RenameKind::NewProjectFolder { .. })
        | Some(RenameKind::RenameProjectFile { is_dir: true, .. }) => "Folder Name",
        _ => "File Name (use .c, .cpp, .h, or .hpp)",
    };
    let rename_placeholder = match &app.rename_mode {
        Some(RenameKind::NewProjectFolder { .. })
        | Some(RenameKind::RenameProjectFile { is_dir: true, .. }) => "utils",
        _ => "Main.cpp",
    };
    ui.dialog("rename").title(rename_title).children(|ui| {
        ui.column().w_fill().gap(10).children(|ui| {
            let mut confirmed = false;
            ui.field(rename_field).children(|ui| {
                let inp = ui
                    .text_input(&mut app.rename_input)
                    .placeholder(rename_placeholder)
                    .w_fill();
                let resp = inp.response();
                if std::mem::take(&mut app.rename_focus_req) {
                    ui.focus(&resp);
                    ui.select_text(&resp, 0..app.rename_input.len());
                }
                if resp.submitted() {
                    confirmed = true;
                }
            });
            ui.row().w_fill().justify_end().gap(8).children(|ui| {
                if ui.button("Cancel").outline().clicked() {
                    ui.close_dialog("rename");
                }
                if ui.button("Confirm").primary().clicked() {
                    confirmed = true;
                }
            });
            if confirmed {
                let val = app.rename_input.trim().to_string();
                if !val.is_empty()
                    && let Some(mode) = app.rename_mode.take()
                {
                    ui.close_dialog("rename");
                    match mode {
                        RenameKind::RenameTab { tab_id } => {
                            if let Some(t) = app.tabs.iter_mut().find(|x| x.id == tab_id) {
                                t.name = val.clone();
                                t.lang = detect_lang_from_filename(&val).to_string();
                                t.saved_path = None;
                            }
                            app.editor.bump();
                            app.schedule_save_state();
                        }
                        RenameKind::NewProjectFile { parent_rel } => {
                            let target = if parent_rel.is_empty() {
                                val
                            } else {
                                format!("{parent_rel}/{val}")
                            };
                            app.create_proj_file(&target);
                        }
                        RenameKind::NewProjectFolder { parent_rel } => {
                            let target = if parent_rel.is_empty() {
                                val
                            } else {
                                format!("{parent_rel}/{val}")
                            };
                            app.create_proj_folder(&target);
                        }
                        RenameKind::RenameProjectFile { old_path, .. } => {
                            app.rename_proj_file(&old_path, &val);
                        }
                    }
                }
            }
        });
    });

    // 5. Unsaved Changes Confirm Modal
    ui.dialog("confirm_unsaved")
        .title("Unsaved Changes")
        .children(|ui| {
            ui.column().w_fill().gap(12).children(|ui| {
                ui.text(&app.confirm_message).text_size(13.0);
                ui.row().w_fill().justify_end().gap(8).children(|ui| {
                    if ui.button("Don't Save").outline().clicked() {
                        let act = app.confirm_action.take();
                        ui.close_dialog("confirm_unsaved");
                        match act {
                            Some(ConfirmAction::CloseTab { tab_id }) => {
                                app.perform_close_tab(&tab_id);
                            }
                            Some(ConfirmAction::ExitApp) => {
                                app.force_closing = true;
                                app.request_exit_now = true;
                            }
                            Some(ConfirmAction::CloseAllTabs) => {
                                app.perform_close_all_tabs();
                            }
                            None => {}
                        }
                    }
                    if ui.button("Cancel").outline().clicked() {
                        app.confirm_action = None;
                        ui.close_dialog("confirm_unsaved");
                    }
                    if ui.button("Save").primary().clicked() {
                        let act = app.confirm_action.take();
                        ui.close_dialog("confirm_unsaved");
                        match act {
                            Some(ConfirmAction::CloseTab { tab_id }) => {
                                app.pending_save_after = Some((
                                    tab_id.clone(),
                                    ConfirmAction::CloseTab {
                                        tab_id: tab_id.clone(),
                                    },
                                ));
                                app.save_tab_or_dialog(ui, &tab_id, false);
                            }
                            Some(ConfirmAction::CloseAllTabs) => {
                                app.save_next_dirty_then(ui, ConfirmAction::CloseAllTabs);
                            }
                            Some(ConfirmAction::ExitApp) => {
                                app.save_next_dirty_then(ui, ConfirmAction::ExitApp);
                            }
                            None => {}
                        }
                    }
                });
            });
        });

    // 6. Go to Line Modal
    ui.dialog("gotoline").title("Go to Line").children(|ui| {
        let max_line = app.editor.cached.line_count().max(1);
        let mut go = false;
        ui.column().w_fill().gap(10).children(|ui| {
            ui.field(format!("Line Number (1 - {max_line})"))
                .children(|ui| {
                    let inp = ui.text_input(&mut app.gotoline_input).w_fill();
                    let resp = inp.response();
                    if std::mem::take(&mut app.gotoline_focus_req) {
                        ui.focus(&resp);
                        ui.select_text(&resp, 0..app.gotoline_input.len());
                    }
                    if resp.submitted() {
                        go = true;
                    }
                });
            ui.row().w_fill().justify_end().gap(8).children(|ui| {
                if ui.button("Cancel").outline().clicked() {
                    ui.close_dialog("gotoline");
                }
                if ui.button("Go").primary().clicked() {
                    go = true;
                }
            });
            if go {
                let ln = app
                    .gotoline_input
                    .trim()
                    .parse::<usize>()
                    .unwrap_or(1)
                    .clamp(1, max_line);
                let name = app.active_tab().name.clone();
                app.jump_to_location(&name, ln, 1);
                ui.close_dialog("gotoline");
            }
        });
    });

    // 7. Keyboard Shortcuts Modal (F1)
    ui.dialog("shortcuts")
        .title("Keyboard Shortcuts")
        .children(|ui| {
            let groups: [(&str, &[(&str, &str)]); 4] = [
                (
                    "BUILD, RUN & DEBUG",
                    &[
                        ("Run / Stop Program", "F5 / Ctrl+Enter"),
                        ("Force Stop", "Shift+F5"),
                        ("Check Syntax", "F7"),
                        ("Start GDB Debug", "F6"),
                        ("Continue / Step Over", "F8 / F10"),
                        ("Step Into / Step Out", "F11 / Shift+F11"),
                        ("Toggle Breakpoint", "F9"),
                        ("Next / Prev Error", "F4 / Shift+F4"),
                    ],
                ),
                (
                    "FILES & TABS",
                    &[
                        ("New Untitled Tab", "Ctrl+N"),
                        ("Close Active Tab", "Ctrl+W"),
                        ("Reopen Closed Tab", "Ctrl+Shift+W"),
                        ("Next / Prev Tab", "Ctrl+Tab / Ctrl+Shift+Tab"),
                        ("Rename Active Tab", "F2"),
                        ("Open Local File", "Ctrl+O"),
                        ("Save / Save As", "Ctrl+S / Ctrl+Shift+S"),
                    ],
                ),
                (
                    "CODE EDITING",
                    &[
                        ("Indent / Unindent", "Tab / Shift+Tab"),
                        ("Select Word / Next Match", "Ctrl+D"),
                        ("Move Line Up / Down", "Alt+Up / Alt+Down"),
                        ("Duplicate Line", "Shift+Alt+Up / Down"),
                        ("Delete Line", "Ctrl+Shift+K"),
                        ("Toggle Comment", "Ctrl+/"),
                        ("Autocomplete", "Ctrl+Space"),
                        ("Format Code", "Shift+Alt+F"),
                        ("Find / Replace", "Ctrl+F / Ctrl+H"),
                        ("Find Next / Prev", "F3 / Shift+F3"),
                        ("Toggle Word Wrap", "Alt+Z"),
                        ("Go to Line", "Ctrl+G"),
                    ],
                ),
                (
                    "PANELS, THEME & TOOLS",
                    &[
                        ("Switch Right Panel", "Alt+1 / 2 / 3 / 4"),
                        ("Clear Console", "Ctrl+L"),
                        ("Toggle Explorer", "Ctrl+B"),
                        ("Toggle Theme", "Ctrl+Shift+T"),
                        ("Zoom In / Out", "Ctrl+= / - / Wheel"),
                        ("Open CMD Terminal", "Ctrl+`"),
                        ("Settings", "Ctrl+,"),
                        ("Shortcuts Help", "F1"),
                    ],
                ),
            ];

            ui.scroll().w_fill().max_h(440).gap(12).children(|ui| {
                for (title, items) in groups {
                    ui.column().w_fill().gap(6).children(|ui| {
                        ui.text(title)
                            .text_size(11.0)
                            .font_bold()
                            .text_color(sp.text_subtle);
                        for (label, key) in items {
                            ui.row()
                                .w_fill()
                                .px(8)
                                .py(5)
                                .bg(sp.bg_subtle)
                                .border(1, sp.border)
                                .rounded(6)
                                .justify_between()
                                .items_center()
                                .children(|ui| {
                                    ui.text(*label).text_size(12.0);
                                    ui.kbd(*key);
                                });
                        }
                    });
                }
            });
            ui.row().w_fill().justify_end().pt(8).children(|ui| {
                if ui.button("Close").primary().clicked() {
                    ui.close_dialog("shortcuts");
                }
            });
        });
}

fn info_kv(ui: &mut Ui<'_>, sp: ShellPalette, k: &str, v: &str) {
    ui.column()
        .w_fill()
        .px(10)
        .py(8)
        .gap(2)
        .bg(sp.bg_subtle)
        .border(1, sp.border)
        .rounded(7)
        .children(|ui| {
            ui.text(k)
                .text_size(11.0)
                .font_bold()
                .text_color(sp.text_muted);
            ui.text(v)
                .mono()
                .text_size(12.0)
                .text_color(sp.text)
                .selectable();
        });
}
