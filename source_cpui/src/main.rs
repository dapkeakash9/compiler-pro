#![windows_subsystem = "windows"]

mod app;
mod backend;
mod editor;
mod state;
mod syntax;
mod ui_shell;

use app::CompilerProApp;
use cpui::{Appearance, Bitmap, FontSet, FontSpec, Options};

static ICON_64_RGBA: &[u8] = include_bytes!("../assets/icon_64.rgba");

fn main() -> Result<(), cpui::Error> {
    let app = CompilerProApp::new();
    let (light, dark) = CompilerProApp::build_themes(&app.settings);
    let appearance = if app.theme_dark {
        Appearance::Dark
    } else {
        Appearance::Light
    };

    let mut fonts = FontSet::default();
    fonts.mono = vec![
        FontSpec::Name("Cascadia Code".into()),
        FontSpec::Name("Consolas".into()),
    ];

    let (win_w, win_h) = app.last_window_size;
    let win_max = app.last_window_maximized;

    let title = format!("Compiler Pro v{} — Portable C & C++ IDE", backend::APP_VERSION);
    let mut options = Options::new(title)
        .size(win_w.max(820), win_h.max(520))
        .min_size(820, 520)
        .centered()
        .maximized(win_max)
        .decorations(false)
        .appearance(appearance)
        .themes(light, dark);
    options.fonts = fonts;

    if let Some(icon) = Bitmap::from_rgba(64, 64, ICON_64_RGBA.to_vec()) {
        options = options.icon(icon);
    }

    cpui::run(options, app)
}
