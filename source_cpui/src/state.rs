use cpui::Color;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

pub const DEFAULT_C_CODE: &str = "#include <stdio.h>\n\nint main() {\n    printf(\"Hello, World!\\n\");\n    return 0;\n}\n";
pub const DEFAULT_CPP_CODE: &str = "#include <iostream>\n\nint main() {\n    std::cout << \"Hello, World!\\n\";\n    return 0;\n}\n";

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SourceFilePayload {
    pub name: String,
    pub content: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BreakpointPayload {
    pub file: String,
    pub line: u32,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct CompilerInfo {
    pub found: bool,
    pub gdb_found: bool,
    pub gcc_path: String,
    pub gpp_path: String,
    pub gdb_path: String,
    pub compiler_bin: String,
    pub gcc_version: String,
    pub gpp_version: String,
    pub gcc_short: String,
    pub projects_dir: String,
    pub data_dir: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Tab {
    pub id: String,
    pub name: String,
    pub lang: String, // "c" | "cpp"
    pub content: String,
    #[serde(rename = "savedPath")]
    pub saved_path: Option<String>,
    pub dirty: bool,
}

impl Tab {
    pub fn new_default() -> Self {
        Self {
            id: "tab-1".to_string(),
            name: "Main.c".to_string(),
            lang: "c".to_string(),
            content: DEFAULT_C_CODE.to_string(),
            saved_path: None,
            dirty: false,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    #[serde(rename = "cStd")]
    pub c_std: String,
    #[serde(rename = "cppStd")]
    pub cpp_std: String,
    pub flags: String,
    #[serde(rename = "fontSize")]
    pub font_size: f32,
    #[serde(rename = "tabSize")]
    pub tab_size: usize,
    #[serde(rename = "staticLink")]
    pub static_link: bool,
    #[serde(rename = "lowEndMode")]
    pub low_end_mode: bool,
    #[serde(rename = "highlightErrors")]
    pub highlight_errors: bool,
    pub autocomplete: bool,
    #[serde(rename = "wordWrap", default)]
    pub word_wrap: bool,
    #[serde(rename = "multiFile")]
    pub multi_file: bool,
    #[serde(rename = "timeoutSecs")]
    pub timeout_secs: u64,
    #[serde(rename = "accentPalette")]
    pub accent_palette: String,
    #[serde(rename = "accentCustom")]
    pub accent_custom: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            c_std: "c17".to_string(),
            cpp_std: "c++20".to_string(),
            flags: "-Wall -Wextra".to_string(),
            font_size: 14.0,
            tab_size: 4,
            static_link: false,
            low_end_mode: true,
            highlight_errors: true,
            autocomplete: true,
            word_wrap: false,
            multi_file: false,
            timeout_secs: 0,
            accent_palette: "blue".to_string(),
            accent_custom: "#2563eb".to_string(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RunHistoryEntry {
    pub file: String,
    pub ok: bool,
    pub ms: u128,
    pub time: String,
    pub stdout: String,
    pub stderr: String,
}

#[derive(Clone, Debug, Default)]
pub struct Diagnostic {
    pub file: String,
    pub line: usize, // 1-based
    pub col: usize,  // 1-based
    pub is_warning: bool,
    pub message: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct DebugLocalVar {
    pub name: String,
    #[serde(rename = "type", default)]
    pub ty: String,
    #[serde(default)]
    pub value: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct DebugFrame {
    #[serde(default)]
    pub level: String,
    #[serde(default)]
    pub func: String,
    #[serde(default)]
    pub file: String,
    #[serde(default)]
    pub line: String,
}

#[derive(Clone, Debug)]
pub struct ProjectFileEntry {
    pub name: String,
    pub path: String,
    pub rel_path: String,
    pub is_dir: bool,
    pub depth: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OutputPanel {
    Console,
    Io,
    Build,
    Debug,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DrawerMode {
    Files,
    History,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatusKind {
    Ready,
    Compiling,
    Error,
}

#[derive(Clone, Debug)]
pub enum RenameKind {
    RenameTab { tab_id: String },
    NewProjectFile { parent_rel: String },
    NewProjectFolder { parent_rel: String },
    RenameProjectFile { old_path: String, is_dir: bool },
}

#[derive(Clone, Debug)]
pub enum ConfirmAction {
    CloseTab { tab_id: String },
    CloseAllTabs,
    ExitApp,
}

#[derive(Clone, Debug, Default)]
pub struct UpdateUiState {
    pub status_text: String,
    pub is_error: bool,
    pub available_version: Option<String>,
    pub exe_url: Option<String>,
    pub exe_sha256: Option<String>,
    pub notes: String,
    pub release_url: Option<String>,
    pub downloading: bool,
    pub progress_pct: u8,
    pub progress_label: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PersistedState {
    pub tabs: Vec<Tab>,
    #[serde(rename = "activeTabId")]
    pub active_tab_id: String,
    pub theme: String,
    pub settings: Settings,
    #[serde(default)]
    pub history: Vec<RunHistoryEntry>,
    #[serde(default)]
    pub breakpoints: HashMap<String, Vec<u32>>,
    #[serde(rename = "openOutputTabs", default)]
    pub open_output_tabs: Vec<String>,
    #[serde(rename = "splitPercent", default = "default_split_percent")]
    pub split_percent: f32,
    #[serde(rename = "stdinText", default)]
    pub stdin_text: String,
    #[serde(rename = "cliArgs", default)]
    pub cli_args: String,
    #[serde(rename = "recentFiles", default)]
    pub recent_files: Vec<String>,
    #[serde(rename = "windowWidth", default = "default_win_w")]
    pub window_width: u32,
    #[serde(rename = "windowHeight", default = "default_win_h")]
    pub window_height: u32,
    #[serde(rename = "windowMaximized", default)]
    pub window_maximized: bool,
}

fn default_split_percent() -> f32 {
    58.0
}

fn default_win_w() -> u32 {
    1240
}

fn default_win_h() -> u32 {
    780
}

pub fn detect_lang_from_filename(name: &str) -> &'static str {
    let lower = name.to_ascii_lowercase();
    if lower.ends_with(".cpp")
        || lower.ends_with(".cc")
        || lower.ends_with(".cxx")
        || lower.ends_with(".hpp")
        || lower.ends_with(".hh")
    {
        "cpp"
    } else {
        "c"
    }
}

pub fn is_header_file(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.ends_with(".h") || lower.ends_with(".hpp") || lower.ends_with(".hh")
}

pub fn parse_hex_color(hex: &str) -> Option<Color> {
    let clean = hex.trim().trim_start_matches('#');
    if clean.len() != 6 {
        return None;
    }
    u32::from_str_radix(clean, 16).ok().map(Color::hex)
}

#[derive(Clone, Copy, Debug)]
pub struct PaletteColors {
    pub accent_light: Color,
    pub accent_dark: Color,
    pub brand_light: Color,
    pub brand_dark: Color,
}

pub const PALETTE_PRESETS: [(&str, &str, u32); 6] = [
    ("blue", "Default Blue", 0x2563eb),
    ("emerald", "Emerald Green", 0x059669),
    ("violet", "Violet Purple", 0x7c3aed),
    ("rose", "Rose Crimson", 0xe11d48),
    ("amber", "Amber Orange", 0xd97706),
    ("teal", "Teal Cyan", 0x0d9488),
];

pub fn resolve_palette_colors(settings: &Settings) -> PaletteColors {
    match settings.accent_palette.as_str() {
        "emerald" => PaletteColors {
            accent_light: Color::hex(0x059669),
            accent_dark: Color::hex(0x10b981),
            brand_light: Color::hex(0x059669),
            brand_dark: Color::hex(0x34d399),
        },
        "violet" => PaletteColors {
            accent_light: Color::hex(0x7c3aed),
            accent_dark: Color::hex(0x8b5cf6),
            brand_light: Color::hex(0x7c3aed),
            brand_dark: Color::hex(0xa78bfa),
        },
        "rose" => PaletteColors {
            accent_light: Color::hex(0xe11d48),
            accent_dark: Color::hex(0xf43f5e),
            brand_light: Color::hex(0xe11d48),
            brand_dark: Color::hex(0xfb7185),
        },
        "amber" => PaletteColors {
            accent_light: Color::hex(0xd97706),
            accent_dark: Color::hex(0xf59e0b),
            brand_light: Color::hex(0xd97706),
            brand_dark: Color::hex(0xfbbf24),
        },
        "teal" => PaletteColors {
            accent_light: Color::hex(0x0d9488),
            accent_dark: Color::hex(0x14b8a6),
            brand_light: Color::hex(0x0d9488),
            brand_dark: Color::hex(0x2dd4bf),
        },
        "custom" => {
            let c = parse_hex_color(&settings.accent_custom).unwrap_or(Color::hex(0x2563eb));
            PaletteColors {
                accent_light: c,
                accent_dark: c,
                brand_light: c,
                brand_dark: c,
            }
        }
        _ => PaletteColors {
            accent_light: Color::hex(0x2563eb),
            accent_dark: Color::hex(0x3b82f6),
            brand_light: Color::hex(0x3b5bdb),
            brand_dark: Color::hex(0x60a5fa),
        },
    }
}

pub fn parse_diagnostics(raw: &str) -> Vec<Diagnostic> {
    let mut out = Vec::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if let Some(diag) = parse_single_diagnostic(trimmed) {
            out.push(diag);
        }
    }
    out
}

pub fn parse_single_diagnostic(line: &str) -> Option<Diagnostic> {
    // Match GCC/G++ format: <file>:<line>:<col>: (fatal error|error|warning): <msg>
    // Handle Windows drive letter like C:\path\file.c:10:5: error: ...
    let bytes = line.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b':' {
            // Skip Windows drive colon like C:\ or C:/
            if i == 1 && bytes[0].is_ascii_alphabetic() && matches!(bytes.get(2), Some(b'\\' | b'/'))
            {
                i += 1;
                continue;
            }
            let file_part = &line[..i];
            let rest = &line[i + 1..];
            if let Some((line_str, after_line)) = rest.split_once(':')
                && let Ok(ln) = line_str.trim().parse::<usize>()
                && let Some((col_str, after_col)) = after_line.split_once(':')
                && let Ok(col) = col_str.trim().parse::<usize>()
            {
                let msg_rest = after_col.trim_start();
                let lower = msg_rest.to_ascii_lowercase();
                let (is_warning, prefix_len) = if lower.starts_with("fatal error:") {
                    (false, "fatal error:".len())
                } else if lower.starts_with("error:") {
                    (false, "error:".len())
                } else if lower.starts_with("warning:") {
                    (true, "warning:".len())
                } else {
                    i += 1;
                    continue;
                };
                let message = msg_rest[prefix_len..].trim().to_string();
                let file = file_part
                    .rsplit(['\\', '/'])
                    .next()
                    .unwrap_or(file_part)
                    .to_string();
                return Some(Diagnostic {
                    file,
                    line: ln.max(1),
                    col: col.max(1),
                    is_warning,
                    message,
                });
            }
        }
        i += 1;
    }
    None
}

pub fn format_local_time() -> String {
    // Simple local wall-clock HH:MM:SS without extra dependencies using Windows API or fallback.
    #[cfg(windows)]
    {
        #[repr(C)]
        struct SystemTime {
            year: u16,
            month: u16,
            day_of_week: u16,
            day: u16,
            hour: u16,
            minute: u16,
            second: u16,
            milliseconds: u16,
        }
        unsafe extern "system" {
            fn GetLocalTime(lpSystemTime: *mut SystemTime);
        }
        let mut st = SystemTime {
            year: 0,
            month: 0,
            day_of_week: 0,
            day: 0,
            hour: 0,
            minute: 0,
            second: 0,
            milliseconds: 0,
        };
        unsafe {
            GetLocalTime(&mut st);
        }
        format!("{:02}:{:02}:{:02}", st.hour, st.minute, st.second)
    }
    #[cfg(not(windows))]
    {
        "00:00:00".to_string()
    }
}
