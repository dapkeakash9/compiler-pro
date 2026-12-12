#![windows_subsystem = "windows"]

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::borrow::Cow;
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy};
use tao::platform::windows::WindowBuilderExtWindows;
use tao::window::{Icon, WindowBuilder};
use wry::http::{header::CONTENT_TYPE, Request, Response, StatusCode};
use wry::{DragDropEvent, WebContext, WebViewBuilder, WebViewBuilderExtWindows};

const CREATE_NO_WINDOW: u32 = 0x08000000;
const DETACHED_PROCESS: u32 = 0x00000008;
const MAX_OUTPUT_BYTES: usize = 1_500_000;
const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
const GITHUB_REPO_URL: &str = "https://github.com/dapkeakash9/compiler-pro";
const UPDATE_MANIFEST_URL: &str =
    "https://github.com/dapkeakash9/compiler-pro/releases/latest/download/version.json";

static ASSET_INDEX_HTML: &[u8] = include_bytes!("../ui/index.html");
static ASSET_STYLES_CSS: &[u8] = include_bytes!("../ui/styles.css");
static ASSET_APP_JS: &[u8] = include_bytes!("../ui/app.js");
static ASSET_CM_CSS: &[u8] = include_bytes!("../ui/vendor/codemirror.min.css");
static ASSET_CM_JS: &[u8] = include_bytes!("../ui/vendor/codemirror.min.js");
static ASSET_CM_CLIKE: &[u8] = include_bytes!("../ui/vendor/clike.min.js");
static ASSET_CM_MATCH: &[u8] = include_bytes!("../ui/vendor/matchbrackets.min.js");
static ASSET_CM_CLOSE: &[u8] = include_bytes!("../ui/vendor/closebrackets.min.js");
static ASSET_CM_ACTIVE: &[u8] = include_bytes!("../ui/vendor/active-line.min.js");
static ASSET_CM_SEARCH: &[u8] = include_bytes!("../ui/vendor/searchcursor.min.js");
static ASSET_CM_COMMENT: &[u8] = include_bytes!("../ui/vendor/comment.min.js");
static ASSET_CM_HINT_CSS: &[u8] = include_bytes!("../ui/vendor/show-hint.min.css");
static ASSET_CM_HINT_JS: &[u8] = include_bytes!("../ui/vendor/show-hint.min.js");
static ICON_64_RGBA: &[u8] = include_bytes!("../assets/icon_64.rgba");

#[derive(Debug)]
enum UserEvent {
    ToWebView(String),
    WindowAction(String),
}

#[derive(Clone, Serialize)]
struct CompilerInfo {
    found: bool,
    gdb_found: bool,
    gcc_path: String,
    gpp_path: String,
    gdb_path: String,
    compiler_bin: String,
    gcc_version: String,
    gpp_version: String,
    gcc_short: String,
    projects_dir: String,
    data_dir: String,
}

#[derive(Deserialize)]
struct SourceFilePayload {
    name: String,
    content: String,
}

#[derive(Deserialize)]
struct BreakpointPayload {
    file: String,
    line: u32,
}

#[derive(Deserialize)]
struct UpdateManifest {
    version: String,
    #[serde(default)]
    tag: String,
    exe_url: String,
    exe_sha256: String,
    #[serde(default)]
    notes: String,
    #[serde(default)]
    release_url: String,
}

#[derive(Clone)]
struct AppPaths {
    compiler_bin: Option<PathBuf>,
    gcc_path: Option<PathBuf>,
    gpp_path: Option<PathBuf>,
    gdb_path: Option<PathBuf>,
    data_dir: PathBuf,
    projects_dir: PathBuf,
    build_dir: PathBuf,
    cache_dir: PathBuf,
    state_file: PathBuf,
    startup_files: Vec<PathBuf>,
}

struct RunningChild {
    run_id: String,
    pid: u32,
    stdin: Arc<Mutex<Option<ChildStdin>>>,
    killed: Arc<AtomicBool>,
    #[allow(dead_code)]
    timed_out: Arc<AtomicBool>,
}

struct DebugSession {
    run_id: String,
    pid: u32,
    stdin: Arc<Mutex<Option<ChildStdin>>>,
    killed: Arc<AtomicBool>,
    last_eval_expr: Arc<Mutex<Option<String>>>,
}

struct AppState {
    paths: AppPaths,
    compiler_info: CompilerInfo,
    active_run: Mutex<Option<RunningChild>>,
    active_debug: Mutex<Option<DebugSession>>,
}

fn is_supported_source_ext(path: &Path) -> bool {
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    matches!(ext.as_str(), "c" | "cpp" | "cc" | "cxx" | "h" | "hpp" | "hh")
}

fn discover_paths() -> AppPaths {
    let exe_path = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("."));
    let exe_dir = exe_path
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| PathBuf::from("."));

    let candidates = [
        exe_dir.join("compiler").join("w64devkit").join("bin"),
        exe_dir.join("compiler").join("bin"),
        exe_dir.join("w64devkit").join("bin"),
        exe_dir.join("bin"),
    ];

    let mut compiler_bin = None;
    let mut gcc_path = None;
    let mut gpp_path = None;
    let mut gdb_path = None;

    for dir in &candidates {
        let gcc = dir.join("gcc.exe");
        let gpp = dir.join("g++.exe");
        let gdb = dir.join("gdb.exe");
        if gcc.is_file() && gpp.is_file() {
            compiler_bin = Some(dir.clone());
            gcc_path = Some(gcc);
            gpp_path = Some(gpp);
            if gdb.is_file() {
                gdb_path = Some(gdb);
            }
            break;
        }
    }

    let candidate_data = exe_dir.join("portable_data");
    let data_dir = if fs::create_dir_all(&candidate_data).is_ok() {
        candidate_data
    } else {
        let fallback = std::env::temp_dir().join("CompilerProData");
        let _ = fs::create_dir_all(&fallback);
        fallback
    };

    let candidate_projects = exe_dir.join("projects");
    let projects_dir = if fs::create_dir_all(&candidate_projects).is_ok() {
        candidate_projects
    } else {
        let fallback = data_dir.join("projects");
        let _ = fs::create_dir_all(&fallback);
        fallback
    };

    let build_dir = data_dir.join("build");
    let _ = fs::create_dir_all(&build_dir);
    let cache_dir = data_dir.join("cache");
    let _ = fs::create_dir_all(&cache_dir);
    let state_file = data_dir.join("state.json");

    let startup_files: Vec<PathBuf> = std::env::args_os()
        .skip(1)
        .map(PathBuf::from)
        .filter(|p| p.is_file() && is_supported_source_ext(p))
        .collect();

    AppPaths {
        compiler_bin,
        gcc_path,
        gpp_path,
        gdb_path,
        data_dir,
        projects_dir,
        build_dir,
        cache_dir,
        state_file,
        startup_files,
    }
}

fn read_low_end_mode(state_file: &Path) -> bool {
    let Ok(txt) = fs::read_to_string(state_file) else {
        return true;
    };
    let Ok(val) = serde_json::from_str::<Value>(&txt) else {
        return true;
    };
    val["settings"]["lowEndMode"].as_bool().unwrap_or(true)
}

fn prepend_path(bin_dir: &Path) -> String {
    let cur = std::env::var("PATH").unwrap_or_default();
    format!("{};{}", bin_dir.display(), cur)
}

fn query_tool_version(exe: &Path, compiler_bin: &Path) -> String {
    let path_env = prepend_path(compiler_bin);
    let out = Command::new(exe)
        .arg("--version")
        .env("PATH", path_env)
        .creation_flags(CREATE_NO_WINDOW)
        .output();

    match out {
        Ok(o) => {
            let txt = String::from_utf8_lossy(&o.stdout);
            txt.lines().next().unwrap_or("Unknown").trim().to_string()
        }
        Err(_) => "Unavailable".to_string(),
    }
}

fn build_compiler_info(paths: &AppPaths) -> CompilerInfo {
    if let (Some(bin), Some(gcc), Some(gpp)) = (&paths.compiler_bin, &paths.gcc_path, &paths.gpp_path) {
        let gcc_version = query_tool_version(gcc, bin);
        let gpp_version = query_tool_version(gpp, bin);
        let gcc_short = gcc_version
            .split_whitespace()
            .last()
            .map(|v| format!("GCC {}", v))
            .unwrap_or_else(|| "GCC Portable".to_string());

        CompilerInfo {
            found: true,
            gdb_found: paths.gdb_path.is_some(),
            gcc_path: gcc.display().to_string(),
            gpp_path: gpp.display().to_string(),
            gdb_path: paths
                .gdb_path
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_default(),
            compiler_bin: bin.display().to_string(),
            gcc_version,
            gpp_version,
            gcc_short,
            projects_dir: paths.projects_dir.display().to_string(),
            data_dir: paths.data_dir.display().to_string(),
        }
    } else {
        CompilerInfo {
            found: false,
            gdb_found: false,
            gcc_path: String::new(),
            gpp_path: String::new(),
            gdb_path: String::new(),
            compiler_bin: String::new(),
            gcc_version: "Not found".to_string(),
            gpp_version: "Not found".to_string(),
            gcc_short: "No Compiler".to_string(),
            projects_dir: paths.projects_dir.display().to_string(),
            data_dir: paths.data_dir.display().to_string(),
        }
    }
}

fn send_to_ui(proxy: &EventLoopProxy<UserEvent>, val: Value) {
    let _ = proxy.send_event(UserEvent::ToWebView(val.to_string()));
}

fn sanitize_filename(name: &str) -> String {
    let base = Path::new(name)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("Main.c");
    let clean: String = base
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | ' ') {
                c
            } else {
                '_'
            }
        })
        .collect();
    if clean.is_empty() {
        "Main.c".to_string()
    } else {
        clean
    }
}

fn is_header(name: &str) -> bool {
    let l = name.to_ascii_lowercase();
    l.ends_with(".h") || l.ends_with(".hpp") || l.ends_with(".hh")
}

fn is_cpp_source(name: &str) -> bool {
    let l = name.to_ascii_lowercase();
    l.ends_with(".cpp") || l.ends_with(".cc") || l.ends_with(".cxx")
}

fn split_flags(flags: &str) -> Vec<String> {
    flags
        .split_whitespace()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

fn split_cli_args(raw: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    let mut quote_char = '"';
    let mut chars = raw.chars().peekable();

    while let Some(ch) = chars.next() {
        if in_quotes {
            if ch == '\\' {
                if let Some(&next) = chars.peek() {
                    if next == quote_char || next == '\\' {
                        cur.push(next);
                        chars.next();
                        continue;
                    }
                }
                cur.push(ch);
            } else if ch == quote_char {
                in_quotes = false;
            } else {
                cur.push(ch);
            }
        } else if ch == '"' || ch == '\'' {
            in_quotes = true;
            quote_char = ch;
        } else if ch.is_whitespace() {
            if !cur.is_empty() {
                args.push(std::mem::take(&mut cur));
            }
        } else {
            cur.push(ch);
        }
    }
    if !cur.is_empty() {
        args.push(cur);
    }
    args
}

fn prepare_build_workspace(
    build_dir: &Path,
    run_id: &str,
    active_file: &str,
    files: &[SourceFilePayload],
    multi_file: bool,
) -> Result<(PathBuf, Vec<String>, bool), String> {
    let run_dir = build_dir.join(sanitize_filename(run_id));
    if run_dir.exists() {
        let _ = fs::remove_dir_all(&run_dir);
    }
    fs::create_dir_all(&run_dir).map_err(|e| format!("Failed to create build directory: {}", e))?;

    let active_clean = sanitize_filename(active_file);
    let mut source_names: Vec<String> = Vec::new();
    let mut uses_cpp = is_cpp_source(&active_clean);

    for f in files {
        let cname = sanitize_filename(&f.name);
        let include_file = cname == active_clean || is_header(&cname) || multi_file;
        if include_file {
            let target = run_dir.join(&cname);
            fs::write(&target, f.content.as_bytes())
                .map_err(|e| format!("Failed to write {}: {}", cname, e))?;
            if !is_header(&cname) && (multi_file || cname == active_clean) {
                if is_cpp_source(&cname) {
                    uses_cpp = true;
                }
                if !source_names.contains(&cname) {
                    source_names.push(cname);
                }
            }
        }
    }

    if source_names.is_empty() {
        source_names.push(active_clean);
    }

    Ok((run_dir, source_names, uses_cpp))
}

fn get_or_build_unbuf_obj(
    compiler_exe: &Path,
    compiler_bin: &Path,
    cache_dir: &Path,
    language: &str,
) -> Option<PathBuf> {
    let is_cpp = language == "cpp";
    let obj_path = cache_dir.join(if is_cpp {
        "cp_unbuf_cpp_v2.o"
    } else {
        "cp_unbuf_c_v2.o"
    });
    if obj_path.is_file() {
        return Some(obj_path);
    }

    let src_path = cache_dir.join(if is_cpp {
        "cp_unbuf_cpp_v2.cpp"
    } else {
        "cp_unbuf_c_v2.c"
    });
    let helper_code = if is_cpp {
        "#include <cstdio>\n__extension__ __attribute__((constructor))\nstatic void __compilerpro_unbuf_stdio(void) {\n    std::setvbuf(stdout, (char *)0, _IONBF, 0);\n    std::setvbuf(stderr, (char *)0, _IONBF, 0);\n}\n"
    } else {
        "#include <stdio.h>\n__extension__ __attribute__((constructor))\nstatic void __compilerpro_unbuf_stdio(void) {\n    setvbuf(stdout, (char *)0, _IONBF, 0);\n    setvbuf(stderr, (char *)0, _IONBF, 0);\n}\n"
    };
    if fs::write(&src_path, helper_code.as_bytes()).is_err() {
        return None;
    }

    let status = Command::new(compiler_exe)
        .current_dir(cache_dir)
        .env("PATH", prepend_path(compiler_bin))
        .args([
            "-pipe",
            "-O2",
            "-c",
            src_path.file_name()?.to_str()?,
            "-o",
            obj_path.file_name()?.to_str()?,
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .ok()?;

    if status.success() && obj_path.is_file() {
        Some(obj_path)
    } else {
        None
    }
}

fn compile_sources(
    compiler_exe: &Path,
    compiler_bin: &Path,
    cache_dir: &Path,
    work_dir: &Path,
    source_names: &[String],
    output_exe: &Path,
    language: &str,
    c_std: &str,
    cpp_std: &str,
    flags: &str,
    static_link: bool,
    syntax_only: bool,
    unbuffer_stdio: bool,
    debug_symbols: bool,
) -> (bool, u128, String, String, String) {
    let mut cmd = Command::new(compiler_exe);
    cmd.current_dir(work_dir);
    cmd.env("PATH", prepend_path(compiler_bin));
    cmd.creation_flags(CREATE_NO_WINDOW);

    let mut args: Vec<String> = Vec::new();
    args.push("-pipe".to_string());
    let std_flag = if language == "cpp" {
        format!("-std={}", if cpp_std.is_empty() { "c++20" } else { cpp_std })
    } else {
        format!("-std={}", if c_std.is_empty() { "c17" } else { c_std })
    };
    args.push(std_flag);

    if debug_symbols {
        args.push("-g".to_string());
        args.push("-O0".to_string());
    }

    for f in split_flags(flags) {
        args.push(f);
    }

    for src in source_names {
        args.push(src.clone());
    }

    let display_cmd = format!(
        "{} {}{}",
        compiler_exe
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("gcc"),
        args.join(" "),
        if syntax_only {
            " -fsyntax-only".to_string()
        } else {
            format!(
                "{} -o {}",
                if static_link { " -static" } else { "" },
                output_exe.display()
            )
        }
    );

    if !syntax_only && unbuffer_stdio {
        if let Some(obj_path) = get_or_build_unbuf_obj(compiler_exe, compiler_bin, cache_dir, language) {
            args.push(obj_path.display().to_string());
        } else {
            let helper_name = if language == "cpp" {
                "__cp_unbuf_stdio.cpp"
            } else {
                "__cp_unbuf_stdio.c"
            };
            let helper_code = if language == "cpp" {
                "#include <cstdio>\n__extension__ __attribute__((constructor))\nstatic void __compilerpro_unbuf_stdio(void) {\n    std::setvbuf(stdout, (char *)0, _IONBF, 0);\n    std::setvbuf(stderr, (char *)0, _IONBF, 0);\n}\n"
            } else {
                "#include <stdio.h>\n__extension__ __attribute__((constructor))\nstatic void __compilerpro_unbuf_stdio(void) {\n    setvbuf(stdout, (char *)0, _IONBF, 0);\n    setvbuf(stderr, (char *)0, _IONBF, 0);\n}\n"
            };
            if fs::write(work_dir.join(helper_name), helper_code.as_bytes()).is_ok() {
                args.push(helper_name.to_string());
            }
        }
    }

    if syntax_only {
        args.push("-fsyntax-only".to_string());
    } else {
        if static_link {
            args.push("-static".to_string());
        }
        args.push("-o".to_string());
        args.push(output_exe.display().to_string());
    }

    cmd.args(&args);

    let start = Instant::now();
    match cmd.output() {
        Ok(out) => {
            let ms = start.elapsed().as_millis();
            let stdout = String::from_utf8_lossy(&out.stdout).to_string();
            let stderr = String::from_utf8_lossy(&out.stderr).to_string();
            (out.status.success(), ms, stdout, stderr, display_cmd)
        }
        Err(e) => {
            let ms = start.elapsed().as_millis();
            (
                false,
                ms,
                String::new(),
                format!("Failed to invoke compiler: {}", e),
                display_cmd,
            )
        }
    }
}

fn spawn_stream_reader<R: Read + Send + 'static>(
    mut reader: R,
    proxy: EventLoopProxy<UserEvent>,
    run_id: String,
    event_name: &'static str,
) -> thread::JoinHandle<()> {
    thread::spawn(move || {
        let mut buf = [0u8; 16384];
        let mut total_bytes = 0usize;
        let mut truncated = false;
        let mut last_send = Instant::now();

        loop {
            match reader.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    if truncated {
                        continue;
                    }
                    if total_bytes + n > MAX_OUTPUT_BYTES {
                        let remain = MAX_OUTPUT_BYTES.saturating_sub(total_bytes);
                        let mut chunk = String::from_utf8_lossy(&buf[..remain]).to_string();
                        chunk.push_str("\n[Output truncated: 1.5 MB flood limit reached — click Stop to terminate]\n");
                        send_to_ui(
                            &proxy,
                            json!({
                                "type": event_name,
                                "run_id": run_id,
                                "chunk": chunk
                            }),
                        );
                        truncated = true;
                        continue;
                    }
                    total_bytes += n;
                    let chunk = String::from_utf8_lossy(&buf[..n]).to_string();
                    send_to_ui(
                        &proxy,
                        json!({
                            "type": event_name,
                            "run_id": run_id,
                            "chunk": chunk
                        }),
                    );
                    if last_send.elapsed() < Duration::from_millis(8) && n >= 4096 {
                        thread::sleep(Duration::from_millis(8));
                    }
                    last_send = Instant::now();
                }
                Err(_) => break,
            }
        }
    })
}

fn kill_pid_tree(pid: u32) {
    let _ = Command::new("taskkill")
        .args(["/PID", &pid.to_string(), "/T", "/F"])
        .creation_flags(CREATE_NO_WINDOW)
        .output();
}

fn kill_active_process(state: &Arc<AppState>) {
    {
        let guard = state.active_run.lock().unwrap();
        if let Some(active) = guard.as_ref() {
            active.killed.store(true, Ordering::SeqCst);
            kill_pid_tree(active.pid);
        }
    }
    {
        let guard = state.active_debug.lock().unwrap();
        if let Some(dbg) = guard.as_ref() {
            dbg.killed.store(true, Ordering::SeqCst);
            kill_pid_tree(dbg.pid);
        }
    }
}

fn handle_run_request(state: Arc<AppState>, proxy: EventLoopProxy<UserEvent>, req: Value) {
    let run_id = req["run_id"].as_str().unwrap_or("run-1").to_string();
    let active_file = req["active_file"].as_str().unwrap_or("Main.c").to_string();
    let req_lang = req["language"].as_str().unwrap_or("c").to_string();
    let stdin_text = req["stdin_text"].as_str().unwrap_or("").to_string();
    let cli_args_raw = req["cli_args"].as_str().unwrap_or("").to_string();
    let flags = req["flags"].as_str().unwrap_or("-Wall -Wextra").to_string();
    let c_std = req["c_std"].as_str().unwrap_or("c17").to_string();
    let cpp_std = req["cpp_std"].as_str().unwrap_or("c++20").to_string();
    let static_link = req["static_link"].as_bool().unwrap_or(true);
    let syntax_only = req["syntax_only"].as_bool().unwrap_or(false);
    let multi_file = req["multi_file"].as_bool().unwrap_or(false);
    let timeout_secs = req["timeout_secs"].as_u64().unwrap_or(0);

    let files: Vec<SourceFilePayload> =
        serde_json::from_value(req["files"].clone()).unwrap_or_default();

    kill_active_process(&state);

    thread::spawn(move || {
        let (work_dir, source_names, uses_cpp) = match prepare_build_workspace(
            &state.paths.build_dir,
            &run_id,
            &active_file,
            &files,
            multi_file,
        ) {
            Ok(p) => p,
            Err(e) => {
                send_to_ui(
                    &proxy,
                    json!({
                        "type": "compile_done",
                        "run_id": run_id,
                        "success": false,
                        "compile_ms": 0,
                        "stdout": "",
                        "stderr": e,
                        "command": "",
                        "syntax_only": syntax_only
                    }),
                );
                return;
            }
        };

        let effective_lang = if multi_file && uses_cpp {
            "cpp"
        } else {
            req_lang.as_str()
        };

        let (compiler_bin, compiler_exe) = match (
            &state.paths.compiler_bin,
            if effective_lang == "cpp" {
                &state.paths.gpp_path
            } else {
                &state.paths.gcc_path
            },
        ) {
            (Some(b), Some(c)) => (b.clone(), c.clone()),
            _ => {
                send_to_ui(
                    &proxy,
                    json!({
                        "type": "compile_done",
                        "run_id": run_id,
                        "success": false,
                        "compile_ms": 0,
                        "stdout": "",
                        "stderr": "Portable GCC/G++ compiler not found in compiler/ directory.",
                        "command": "",
                        "syntax_only": syntax_only
                    }),
                );
                let _ = fs::remove_dir_all(&work_dir);
                return;
            }
        };

        let out_exe = work_dir.join("program.exe");

        send_to_ui(
            &proxy,
            json!({
                "type": "compile_start",
                "run_id": run_id,
                "command": format!("{} ...", compiler_exe.file_name().and_then(|s| s.to_str()).unwrap_or("gcc"))
            }),
        );

        let (ok, compile_ms, c_out, c_err, display_cmd) = compile_sources(
            &compiler_exe,
            &compiler_bin,
            &state.paths.cache_dir,
            &work_dir,
            &source_names,
            &out_exe,
            effective_lang,
            &c_std,
            &cpp_std,
            &flags,
            static_link,
            syntax_only,
            true,
            false,
        );

        send_to_ui(
            &proxy,
            json!({
                "type": "compile_done",
                "run_id": run_id,
                "success": ok,
                "compile_ms": compile_ms,
                "stdout": c_out,
                "stderr": c_err,
                "command": display_cmd,
                "syntax_only": syntax_only
            }),
        );

        if !ok || syntax_only {
            let _ = fs::remove_dir_all(&work_dir);
            return;
        }

        let cli_args = split_cli_args(&cli_args_raw);
        let run_start = Instant::now();
        let mut child: Child = match Command::new(&out_exe)
            .current_dir(&work_dir)
            .env("PATH", prepend_path(&compiler_bin))
            .args(&cli_args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
        {
            Ok(c) => c,
            Err(e) => {
                send_to_ui(
                    &proxy,
                    json!({
                        "type": "run_stderr",
                        "run_id": run_id,
                        "chunk": format!("Failed to start compiled program: {}\n", e)
                    }),
                );
                send_to_ui(
                    &proxy,
                    json!({
                        "type": "run_done",
                        "run_id": run_id,
                        "exit_code": -1,
                        "run_ms": 0,
                        "killed": false,
                        "timed_out": false
                    }),
                );
                let _ = fs::remove_dir_all(&work_dir);
                return;
            }
        };

        let pid = child.id();
        let mut child_stdin = child.stdin.take();
        if !stdin_text.is_empty() {
            if let Some(mut s) = child_stdin.take() {
                let mut normalized = stdin_text;
                if !normalized.ends_with('\n') {
                    normalized.push('\n');
                }
                let _ = s.write_all(normalized.as_bytes());
                let _ = s.flush();
                drop(s);
            }
        }

        let stdin_arc = Arc::new(Mutex::new(child_stdin));
        let killed_flag = Arc::new(AtomicBool::new(false));
        let timed_out_flag = Arc::new(AtomicBool::new(false));
        let finished_flag = Arc::new(AtomicBool::new(false));

        {
            let mut guard = state.active_run.lock().unwrap();
            *guard = Some(RunningChild {
                run_id: run_id.clone(),
                pid,
                stdin: stdin_arc.clone(),
                killed: killed_flag.clone(),
                timed_out: timed_out_flag.clone(),
            });
        }

        if timeout_secs > 0 {
            let fin = finished_flag.clone();
            let to = timed_out_flag.clone();
            let kil = killed_flag.clone();
            thread::spawn(move || {
                let deadline = Duration::from_secs(timeout_secs);
                let start = Instant::now();
                while !fin.load(Ordering::SeqCst) && !kil.load(Ordering::SeqCst) {
                    if start.elapsed() >= deadline {
                        to.store(true, Ordering::SeqCst);
                        kill_pid_tree(pid);
                        break;
                    }
                    thread::sleep(Duration::from_millis(100));
                }
            });
        }

        let stdout_handle = child.stdout.take().map(|r| {
            spawn_stream_reader(r, proxy.clone(), run_id.clone(), "run_stdout")
        });
        let stderr_handle = child.stderr.take().map(|r| {
            spawn_stream_reader(r, proxy.clone(), run_id.clone(), "run_stderr")
        });

        let exit_code = match child.wait() {
            Ok(status) => status.code().unwrap_or(-1),
            Err(_) => -1,
        };
        finished_flag.store(true, Ordering::SeqCst);

        if let Some(h) = stdout_handle {
            let _ = h.join();
        }
        if let Some(h) = stderr_handle {
            let _ = h.join();
        }

        let run_ms = run_start.elapsed().as_millis();
        let was_killed = killed_flag.load(Ordering::SeqCst);
        let was_timed_out = timed_out_flag.load(Ordering::SeqCst);

        {
            let mut guard = state.active_run.lock().unwrap();
            if guard.as_ref().map(|a| a.run_id.as_str()) == Some(run_id.as_str()) {
                *guard = None;
            }
        }

        send_to_ui(
            &proxy,
            json!({
                "type": "run_done",
                "run_id": run_id,
                "exit_code": exit_code,
                "run_ms": run_ms,
                "killed": was_killed,
                "timed_out": was_timed_out
            }),
        );

        let _ = fs::remove_dir_all(&work_dir);
    });
}

// --- GDB MI2 Lightweight Parser ---
struct MiParser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> MiParser<'a> {
    fn new(s: &'a str) -> Self {
        Self {
            bytes: s.as_bytes(),
            pos: 0,
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn next(&mut self) -> Option<u8> {
        let b = self.peek()?;
        self.pos += 1;
        Some(b)
    }

    fn parse_c_string(&mut self) -> String {
        if self.peek() == Some(b'"') {
            self.pos += 1;
        }
        let mut out = String::new();
        while let Some(b) = self.next() {
            if b == b'"' {
                break;
            } else if b == b'\\' {
                match self.next() {
                    Some(b'n') => out.push('\n'),
                    Some(b't') => out.push('\t'),
                    Some(b'r') => out.push('\r'),
                    Some(b'\\') => out.push('\\'),
                    Some(b'"') => out.push('"'),
                    Some(other) => out.push(other as char),
                    None => break,
                }
            } else {
                out.push(b as char);
            }
        }
        out
    }

    fn parse_key(&mut self) -> String {
        let start = self.pos;
        while let Some(b) = self.peek() {
            if b == b'=' || b == b',' || b == b'}' || b == b']' {
                break;
            }
            self.pos += 1;
        }
        String::from_utf8_lossy(&self.bytes[start..self.pos]).to_string()
    }

    fn parse_value(&mut self) -> Value {
        match self.peek() {
            Some(b'"') => Value::String(self.parse_c_string()),
            Some(b'{') => self.parse_tuple(),
            Some(b'[') => self.parse_list(),
            _ => Value::Null,
        }
    }

    fn parse_tuple(&mut self) -> Value {
        if self.peek() == Some(b'{') {
            self.pos += 1;
        }
        let mut map = Map::new();
        loop {
            if matches!(self.peek(), None | Some(b'}')) {
                if self.peek() == Some(b'}') {
                    self.pos += 1;
                }
                break;
            }
            let key = self.parse_key();
            if self.peek() == Some(b'=') {
                self.pos += 1;
                let val = self.parse_value();
                map.insert(key, val);
            }
            if self.peek() == Some(b',') {
                self.pos += 1;
            } else if self.peek() != Some(b'}') {
                break;
            }
        }
        Value::Object(map)
    }

    fn parse_list(&mut self) -> Value {
        if self.peek() == Some(b'[') {
            self.pos += 1;
        }
        let mut arr = Vec::new();
        loop {
            if matches!(self.peek(), None | Some(b']')) {
                if self.peek() == Some(b']') {
                    self.pos += 1;
                }
                break;
            }
            if matches!(self.peek(), Some(b'"') | Some(b'{') | Some(b'[')) {
                arr.push(self.parse_value());
            } else {
                // key=value item inside list (like stack=[frame={...}])
                let key = self.parse_key();
                if self.peek() == Some(b'=') {
                    self.pos += 1;
                    let val = self.parse_value();
                    let mut m = Map::new();
                    m.insert(key, val);
                    arr.push(Value::Object(m));
                } else {
                    break;
                }
            }
            if self.peek() == Some(b',') {
                self.pos += 1;
            } else if self.peek() != Some(b']') {
                break;
            }
        }
        Value::Array(arr)
    }

    fn parse_results(&mut self) -> Map<String, Value> {
        let mut map = Map::new();
        while self.peek() == Some(b',') {
            self.pos += 1;
            let key = self.parse_key();
            if self.peek() == Some(b'=') {
                self.pos += 1;
                let val = self.parse_value();
                map.insert(key, val);
            } else {
                break;
            }
        }
        map
    }
}

fn unescape_mi_stream(line: &str) -> String {
    if line.len() >= 2 {
        let mut parser = MiParser::new(&line[1..]);
        parser.parse_c_string()
    } else {
        String::new()
    }
}

fn send_gdb_cmd(stdin_arc: &Arc<Mutex<Option<ChildStdin>>>, cmd: &str) {
    let mut guard = stdin_arc.lock().unwrap();
    if let Some(s) = guard.as_mut() {
        let _ = writeln!(s, "{}", cmd);
        let _ = s.flush();
    }
}

fn handle_debug_start(state: Arc<AppState>, proxy: EventLoopProxy<UserEvent>, req: Value) {
    let run_id = req["run_id"].as_str().unwrap_or("dbg-1").to_string();
    let active_file = req["active_file"].as_str().unwrap_or("Main.c").to_string();
    let req_lang = req["language"].as_str().unwrap_or("c").to_string();
    let cli_args_raw = req["cli_args"].as_str().unwrap_or("").to_string();
    let flags = req["flags"].as_str().unwrap_or("-Wall -Wextra").to_string();
    let c_std = req["c_std"].as_str().unwrap_or("c17").to_string();
    let cpp_std = req["cpp_std"].as_str().unwrap_or("c++20").to_string();
    let multi_file = req["multi_file"].as_bool().unwrap_or(false);
    let files: Vec<SourceFilePayload> =
        serde_json::from_value(req["files"].clone()).unwrap_or_default();
    let breakpoints: Vec<BreakpointPayload> =
        serde_json::from_value(req["breakpoints"].clone()).unwrap_or_default();

    kill_active_process(&state);

    thread::spawn(move || {
        let Some(gdb_exe) = state.paths.gdb_path.clone() else {
            send_to_ui(
                &proxy,
                json!({
                    "type": "compile_done",
                    "run_id": run_id,
                    "success": false,
                    "compile_ms": 0,
                    "stdout": "",
                    "stderr": "Portable gdb.exe not found in compiler/ directory.",
                    "command": "",
                    "syntax_only": false,
                    "debug_mode": true
                }),
            );
            return;
        };

        let (work_dir, source_names, uses_cpp) = match prepare_build_workspace(
            &state.paths.build_dir,
            &run_id,
            &active_file,
            &files,
            multi_file,
        ) {
            Ok(p) => p,
            Err(e) => {
                send_to_ui(
                    &proxy,
                    json!({
                        "type": "compile_done",
                        "run_id": run_id,
                        "success": false,
                        "compile_ms": 0,
                        "stdout": "",
                        "stderr": e,
                        "command": "",
                        "syntax_only": false,
                        "debug_mode": true
                    }),
                );
                return;
            }
        };

        let effective_lang = if multi_file && uses_cpp {
            "cpp"
        } else {
            req_lang.as_str()
        };

        let (Some(compiler_bin), Some(compiler_exe)) = (
            state.paths.compiler_bin.clone(),
            if effective_lang == "cpp" {
                state.paths.gpp_path.clone()
            } else {
                state.paths.gcc_path.clone()
            },
        ) else {
            let _ = fs::remove_dir_all(&work_dir);
            return;
        };

        let out_exe = work_dir.join("program_debug.exe");
        let (ok, compile_ms, c_out, c_err, display_cmd) = compile_sources(
            &compiler_exe,
            &compiler_bin,
            &state.paths.cache_dir,
            &work_dir,
            &source_names,
            &out_exe,
            effective_lang,
            &c_std,
            &cpp_std,
            &flags,
            false,
            false,
            true,
            true,
        );

        send_to_ui(
            &proxy,
            json!({
                "type": "compile_done",
                "run_id": run_id,
                "success": ok,
                "compile_ms": compile_ms,
                "stdout": c_out,
                "stderr": c_err,
                "command": display_cmd,
                "syntax_only": false,
                "debug_mode": true
            }),
        );

        if !ok {
            let _ = fs::remove_dir_all(&work_dir);
            return;
        }

        let mut child = match Command::new(&gdb_exe)
            .current_dir(&work_dir)
            .env("PATH", prepend_path(&compiler_bin))
            .args(["--interpreter=mi2", "--quiet", &out_exe.display().to_string()])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
        {
            Ok(c) => c,
            Err(e) => {
                send_to_ui(
                    &proxy,
                    json!({
                        "type": "debug_done",
                        "run_id": run_id,
                        "reason": format!("Failed to start GDB: {}", e)
                    }),
                );
                let _ = fs::remove_dir_all(&work_dir);
                return;
            }
        };

        let pid = child.id();
        let stdin_arc = Arc::new(Mutex::new(child.stdin.take()));
        let killed_flag = Arc::new(AtomicBool::new(false));
        let last_eval_expr = Arc::new(Mutex::new(None));

        {
            let mut guard = state.active_debug.lock().unwrap();
            *guard = Some(DebugSession {
                run_id: run_id.clone(),
                pid,
                stdin: stdin_arc.clone(),
                killed: killed_flag.clone(),
                last_eval_expr: last_eval_expr.clone(),
            });
        }

        send_gdb_cmd(&stdin_arc, "-gdb-set new-console off");
        if !cli_args_raw.trim().is_empty() {
            send_gdb_cmd(&stdin_arc, &format!("-exec-arguments {}", cli_args_raw));
        }

        if breakpoints.is_empty() {
            send_gdb_cmd(&stdin_arc, "-break-insert -t main");
        } else {
            for bp in &breakpoints {
                let clean = sanitize_filename(&bp.file);
                send_gdb_cmd(&stdin_arc, &format!("-break-insert {}:{}", clean, bp.line));
            }
        }
        send_gdb_cmd(&stdin_arc, "-exec-run");

        let stdout = child.stdout.take();
        let stderr = child.stderr.take();

        let err_handle = stderr.map(|r| {
            spawn_stream_reader(r, proxy.clone(), run_id.clone(), "run_stderr")
        });

        let mut pending_stop_reason: Option<String> = None;
        let mut pending_stop_file: Option<String> = None;
        let mut pending_stop_line: Option<u64> = None;
        let mut pending_locals: Value = Value::Array(vec![]);
        let mut pending_frames: Value = Value::Array(vec![]);
        let mut waiting_vars = false;
        let mut waiting_frames = false;

        if let Some(out) = stdout {
            let reader = BufReader::new(out);
            for line_res in reader.lines() {
                let Ok(line) = line_res else { break };
                let trimmed = line.trim_end_matches('\r');

                if trimmed.starts_with("*stopped") {
                    let rest = &trimmed["*stopped".len()..];
                    let map = MiParser::new(rest).parse_results();
                    let reason = map
                        .get("reason")
                        .and_then(|v| v.as_str())
                        .unwrap_or("stopped")
                        .to_string();

                    if reason == "exited-normally" || reason == "exited" || reason == "exited-signalled" {
                        send_to_ui(
                            &proxy,
                            json!({
                                "type": "debug_stopped",
                                "run_id": run_id,
                                "exited": true,
                                "reason": reason,
                                "exit_code": map.get("exit-code").and_then(|v| v.as_str()).unwrap_or("0")
                            }),
                        );
                        send_gdb_cmd(&stdin_arc, "-gdb-exit");
                        continue;
                    }

                    let frame = map.get("frame");
                    let file = frame
                        .and_then(|f| f.get("file"))
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string();
                    let line_num = frame
                        .and_then(|f| f.get("line"))
                        .and_then(|v| v.as_str())
                        .and_then(|s| s.parse::<u64>().ok())
                        .unwrap_or(0);

                    pending_stop_reason = Some(reason);
                    pending_stop_file = Some(file);
                    pending_stop_line = Some(line_num);
                    pending_locals = Value::Array(vec![]);
                    pending_frames = Value::Array(vec![]);
                    waiting_vars = true;
                    waiting_frames = true;
                    send_gdb_cmd(&stdin_arc, "-stack-list-variables --simple-values");
                    send_gdb_cmd(&stdin_arc, "-stack-list-frames 0 15");
                } else if trimmed.starts_with("^done,variables=") {
                    let rest = &trimmed["^done".len()..];
                    let map = MiParser::new(rest).parse_results();
                    pending_locals = map.get("variables").cloned().unwrap_or(Value::Array(vec![]));
                    waiting_vars = false;
                } else if trimmed.starts_with("^done,stack=") {
                    let rest = &trimmed["^done".len()..];
                    let map = MiParser::new(rest).parse_results();
                    pending_frames = map.get("stack").cloned().unwrap_or(Value::Array(vec![]));
                    waiting_frames = false;
                } else if trimmed.starts_with("^done,value=") {
                    let rest = &trimmed["^done".len()..];
                    let map = MiParser::new(rest).parse_results();
                    let val = map
                        .get("value")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string();
                    let expr = last_eval_expr
                        .lock()
                        .unwrap()
                        .take()
                        .unwrap_or_else(|| "expr".to_string());
                    send_to_ui(
                        &proxy,
                        json!({
                            "type": "debug_eval_result",
                            "run_id": run_id,
                            "expr": expr,
                            "value": val
                        }),
                    );
                } else if trimmed.starts_with("^error,msg=") {
                    let rest = &trimmed["^error".len()..];
                    let map = MiParser::new(rest).parse_results();
                    let msg = map
                        .get("msg")
                        .and_then(|v| v.as_str())
                        .unwrap_or("GDB error")
                        .to_string();
                    if let Some(expr) = last_eval_expr.lock().unwrap().take() {
                        send_to_ui(
                            &proxy,
                            json!({
                                "type": "debug_eval_result",
                                "run_id": run_id,
                                "expr": expr,
                                "value": format!("Error: {}", msg)
                            }),
                        );
                    } else {
                        send_to_ui(
                            &proxy,
                            json!({
                                "type": "run_stderr",
                                "run_id": run_id,
                                "chunk": format!("[GDB] {}\n", msg)
                            }),
                        );
                    }
                } else if trimmed.starts_with('@') {
                    let text = unescape_mi_stream(trimmed);
                    send_to_ui(
                        &proxy,
                        json!({
                            "type": "run_stdout",
                            "run_id": run_id,
                            "chunk": text
                        }),
                    );
                } else if trimmed.starts_with('~') {
                    let text = unescape_mi_stream(trimmed);
                    if text.contains("Program received signal") {
                        send_to_ui(
                            &proxy,
                            json!({
                                "type": "run_stderr",
                                "run_id": run_id,
                                "chunk": text
                            }),
                        );
                    }
                } else if trimmed == "(gdb)"
                    || trimmed.starts_with('=')
                    || trimmed.starts_with('&')
                    || trimmed.starts_with('^')
                    || trimmed.starts_with('*')
                {
                    // MI protocol chatter ignored
                } else if !trimmed.is_empty() {
                    send_to_ui(
                        &proxy,
                        json!({
                            "type": "run_stdout",
                            "run_id": run_id,
                            "chunk": format!("{}\n", trimmed)
                        }),
                    );
                }

                if pending_stop_reason.is_some() && !waiting_vars && !waiting_frames {
                    send_to_ui(
                        &proxy,
                        json!({
                            "type": "debug_stopped",
                            "run_id": run_id,
                            "exited": false,
                            "reason": pending_stop_reason.take().unwrap_or_default(),
                            "file": pending_stop_file.take().unwrap_or_default(),
                            "line": pending_stop_line.take().unwrap_or(0),
                            "locals": pending_locals.clone(),
                            "frames": pending_frames.clone()
                        }),
                    );
                }
            }
        }

        let _ = child.wait();
        if let Some(h) = err_handle {
            let _ = h.join();
        }
        let was_killed = killed_flag.load(Ordering::SeqCst);

        {
            let mut guard = state.active_debug.lock().unwrap();
            if guard.as_ref().map(|d| d.run_id.as_str()) == Some(run_id.as_str()) {
                *guard = None;
            }
        }

        send_to_ui(
            &proxy,
            json!({
                "type": "debug_done",
                "run_id": run_id,
                "killed": was_killed
            }),
        );
        let _ = fs::remove_dir_all(&work_dir);
    });
}

fn list_project_files(projects_dir: &Path) -> Vec<Value> {
    let mut items = Vec::new();
    if let Ok(entries) = fs::read_dir(projects_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_file() && is_supported_source_ext(&path) {
                let name = path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("")
                    .to_string();
                items.push(json!({
                    "name": name,
                    "path": path.display().to_string()
                }));
            }
        }
    }
    items.sort_by(|a, b| {
        a["name"]
            .as_str()
            .unwrap_or("")
            .to_ascii_lowercase()
            .cmp(&b["name"].as_str().unwrap_or("").to_ascii_lowercase())
    });
    items
}

fn serve_asset(req: Request<Vec<u8>>) -> Response<Cow<'static, [u8]>> {
    let raw_path = req.uri().path();
    let path = raw_path.trim_start_matches('/');
    let (bytes, mime): (&'static [u8], &'static str) = match path {
        "" | "index.html" => (ASSET_INDEX_HTML, "text/html; charset=utf-8"),
        "styles.css" => (ASSET_STYLES_CSS, "text/css; charset=utf-8"),
        "app.js" => (ASSET_APP_JS, "application/javascript; charset=utf-8"),
        "vendor/codemirror.min.css" => (ASSET_CM_CSS, "text/css; charset=utf-8"),
        "vendor/codemirror.min.js" => (ASSET_CM_JS, "application/javascript; charset=utf-8"),
        "vendor/clike.min.js" => (ASSET_CM_CLIKE, "application/javascript; charset=utf-8"),
        "vendor/matchbrackets.min.js" => (ASSET_CM_MATCH, "application/javascript; charset=utf-8"),
        "vendor/closebrackets.min.js" => (ASSET_CM_CLOSE, "application/javascript; charset=utf-8"),
        "vendor/active-line.min.js" => (ASSET_CM_ACTIVE, "application/javascript; charset=utf-8"),
        "vendor/searchcursor.min.js" => (ASSET_CM_SEARCH, "application/javascript; charset=utf-8"),
        "vendor/comment.min.js" => (ASSET_CM_COMMENT, "application/javascript; charset=utf-8"),
        "vendor/show-hint.min.css" => (ASSET_CM_HINT_CSS, "text/css; charset=utf-8"),
        "vendor/show-hint.min.js" => (ASSET_CM_HINT_JS, "application/javascript; charset=utf-8"),
        _ => {
            return Response::builder()
                .status(StatusCode::NOT_FOUND)
                .header(CONTENT_TYPE, "text/plain")
                .body(Cow::Borrowed(&b"Not Found"[..]))
                .unwrap();
        }
    };

    Response::builder()
        .status(StatusCode::OK)
        .header(CONTENT_TYPE, mime)
        .body(Cow::Borrowed(bytes))
        .unwrap()
}

fn open_path_to_ui(proxy: &EventLoopProxy<UserEvent>, path: &Path) {
    if !path.is_file() || !is_supported_source_ext(path) {
        return;
    }
    if let Ok(content) = fs::read_to_string(path) {
        let filename = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("Main.c")
            .to_string();
        send_to_ui(
            proxy,
            json!({
                "type": "file_opened",
                "path": path.display().to_string(),
                "filename": filename,
                "content": content
            }),
        );
    }
}

fn handle_ipc_message(state: &Arc<AppState>, proxy: &EventLoopProxy<UserEvent>, body: &str) {
    let Ok(req) = serde_json::from_str::<Value>(body) else {
        return;
    };
    let msg_type = req["type"].as_str().unwrap_or("");

    match msg_type {
        "init" => {
            let saved_state = fs::read_to_string(&state.paths.state_file).ok();
            let mut startup_opened = Vec::new();
            for p in &state.paths.startup_files {
                if let Ok(content) = fs::read_to_string(p) {
                    let filename = p
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or("Main.c")
                        .to_string();
                    startup_opened.push(json!({
                        "path": p.display().to_string(),
                        "filename": filename,
                        "content": content
                    }));
                }
            }
            send_to_ui(
                proxy,
                json!({
                    "type": "init_done",
                    "compiler": state.compiler_info,
                    "saved_state": saved_state,
                    "startup_files": startup_opened
                }),
            );
        }

        "save_state" => {
            if let Some(s) = req["state_json"].as_str() {
                let _ = fs::write(&state.paths.state_file, s.as_bytes());
            }
        }

        "run" => {
            handle_run_request(state.clone(), proxy.clone(), req);
        }

        "stdin_write" => {
            let run_id = req["run_id"].as_str().unwrap_or("");
            let data = req["data"].as_str().unwrap_or("");
            let guard = state.active_run.lock().unwrap();
            if let Some(active) = guard.as_ref() {
                if active.run_id == run_id {
                    let mut stdin_guard = active.stdin.lock().unwrap();
                    if let Some(stdin) = stdin_guard.as_mut() {
                        let _ = stdin.write_all(data.as_bytes());
                        let _ = stdin.flush();
                    }
                }
            }
        }

        "stdin_eof" => {
            let run_id = req["run_id"].as_str().unwrap_or("");
            let guard = state.active_run.lock().unwrap();
            if let Some(active) = guard.as_ref() {
                if active.run_id == run_id {
                    let mut stdin_guard = active.stdin.lock().unwrap();
                    let _ = stdin_guard.take();
                }
            }
        }

        "stop_run" => {
            kill_active_process(state);
        }

        "debug_start" => {
            handle_debug_start(state.clone(), proxy.clone(), req);
        }

        "debug_cmd" => {
            let cmd_name = req["cmd"].as_str().unwrap_or("");
            let guard = state.active_debug.lock().unwrap();
            if let Some(dbg) = guard.as_ref() {
                match cmd_name {
                    "continue" => send_gdb_cmd(&dbg.stdin, "-exec-continue"),
                    "next" => send_gdb_cmd(&dbg.stdin, "-exec-next"),
                    "step" => send_gdb_cmd(&dbg.stdin, "-exec-step"),
                    "finish" => send_gdb_cmd(&dbg.stdin, "-exec-finish"),
                    "eval" => {
                        if let Some(expr) = req["expr"].as_str() {
                            let clean = expr.replace('\n', " ").replace('\r', "");
                            *dbg.last_eval_expr.lock().unwrap() = Some(clean.clone());
                            send_gdb_cmd(&dbg.stdin, &format!("-data-evaluate-expression \"{}\"", clean.replace('"', "\\\"")));
                        }
                    }
                    "toggle_bp" => {
                        let file = sanitize_filename(req["file"].as_str().unwrap_or("Main.c"));
                        let line = req["line"].as_u64().unwrap_or(1);
                        let enabled = req["enabled"].as_bool().unwrap_or(true);
                        if enabled {
                            send_gdb_cmd(&dbg.stdin, &format!("-break-insert {}:{}", file, line));
                        }
                    }
                    _ => {}
                }
            }
        }

        "debug_stop" => {
            kill_active_process(state);
        }

        "save_file" => {
            let path_str = req["path"].as_str().unwrap_or("");
            let content = req["content"].as_str().unwrap_or("");
            if !path_str.is_empty() && fs::write(path_str, content.as_bytes()).is_ok() {
                let filename = Path::new(path_str)
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("Main.c")
                    .to_string();
                send_to_ui(
                    proxy,
                    json!({
                        "type": "file_saved",
                        "path": path_str,
                        "filename": filename,
                        "tab_id": req["tab_id"]
                    }),
                );
            }
        }

        "save_file_as" => {
            let default_name = req["default_name"].as_str().unwrap_or("Main.c");
            let content = req["content"].as_str().unwrap_or("");
            if let Some(path) = rfd::FileDialog::new()
                .set_directory(&state.paths.projects_dir)
                .set_file_name(default_name)
                .add_filter("C/C++ Source", &["c", "cpp", "cc", "cxx", "h", "hpp"])
                .save_file()
            {
                if fs::write(&path, content.as_bytes()).is_ok() {
                    let filename = path
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or(default_name)
                        .to_string();
                    send_to_ui(
                        proxy,
                        json!({
                            "type": "file_saved",
                            "path": path.display().to_string(),
                            "filename": filename,
                            "tab_id": req["tab_id"]
                        }),
                    );
                }
            } else {
                send_to_ui(
                    proxy,
                    json!({
                        "type": "save_cancelled",
                        "tab_id": req["tab_id"]
                    }),
                );
            }
        }

        "open_file" => {
            if let Some(path) = rfd::FileDialog::new()
                .set_directory(&state.paths.projects_dir)
                .add_filter("C/C++ Source", &["c", "cpp", "cc", "cxx", "h", "hpp"])
                .pick_file()
            {
                open_path_to_ui(proxy, &path);
            }
        }

        "list_projects" => {
            let files = list_project_files(&state.paths.projects_dir);
            send_to_ui(proxy, json!({ "type": "projects_list", "files": files }));
        }

        "read_local_file" => {
            if let Some(path_str) = req["path"].as_str() {
                open_path_to_ui(proxy, Path::new(path_str));
            }
        }

        "create_project_file" => {
            let name = sanitize_filename(req["name"].as_str().unwrap_or("program.c"));
            let content = req["content"].as_str().unwrap_or("");
            let target = state.paths.projects_dir.join(&name);
            if fs::write(&target, content.as_bytes()).is_ok() {
                let files = list_project_files(&state.paths.projects_dir);
                send_to_ui(proxy, json!({ "type": "projects_list", "files": files }));
                open_path_to_ui(proxy, &target);
            }
        }

        "rename_project_file" => {
            if let (Some(old_str), Some(new_raw)) = (req["old_path"].as_str(), req["new_name"].as_str()) {
                let old_path = PathBuf::from(old_str);
                if old_path.parent() == Some(state.paths.projects_dir.as_path()) && old_path.is_file() {
                    let new_name = sanitize_filename(new_raw);
                    let new_path = state.paths.projects_dir.join(&new_name);
                    if !new_path.exists() && fs::rename(&old_path, &new_path).is_ok() {
                        let files = list_project_files(&state.paths.projects_dir);
                        send_to_ui(proxy, json!({ "type": "projects_list", "files": files }));
                        send_to_ui(
                            proxy,
                            json!({
                                "type": "project_file_renamed",
                                "old_path": old_str,
                                "new_path": new_path.display().to_string(),
                                "new_name": new_name
                            }),
                        );
                    }
                }
            }
        }

        "delete_project_file" => {
            if let Some(path_str) = req["path"].as_str() {
                let path = PathBuf::from(path_str);
                if path.parent() == Some(state.paths.projects_dir.as_path()) && path.is_file() {
                    let _ = fs::remove_file(&path);
                    let files = list_project_files(&state.paths.projects_dir);
                    send_to_ui(proxy, json!({ "type": "projects_list", "files": files }));
                }
            }
        }

        "open_terminal" => {
            let mut cmd = Command::new("cmd.exe");
            cmd.current_dir(&state.paths.projects_dir);
            if let Some(bin) = &state.paths.compiler_bin {
                cmd.env("PATH", prepend_path(bin));
            }
            let _ = cmd
                .args([
                    "/C",
                    "start",
                    "Compiler Pro Portable Terminal",
                    "cmd.exe",
                    "/K",
                    "echo Portable GCC/G++/GDB ready in PATH. Type: gcc --version",
                ])
                .creation_flags(CREATE_NO_WINDOW)
                .spawn();
        }

        "open_folder" => {
            let _ = Command::new("explorer.exe")
                .arg(&state.paths.projects_dir)
                .spawn();
        }

        "window_action" => {
            if let Some(action) = req["action"].as_str() {
                let _ = proxy.send_event(UserEvent::WindowAction(action.to_string()));
            }
        }

        "clipboard_set" => {
            if let Some(text) = req["text"].as_str() {
                let _ = clipboard_win::set_clipboard_string(text);
            }
        }

        "clipboard_get" => {
            let target = req["target"].as_str().unwrap_or("editor");
            let text = clipboard_win::get_clipboard_string().unwrap_or_default();
            send_to_ui(
                proxy,
                json!({
                    "type": "clipboard_paste",
                    "target": target,
                    "text": text
                }),
            );
        }

        "check_update" => {
            let silent = req["silent"].as_bool().unwrap_or(false);
            let proxy_clone = proxy.clone();
            thread::spawn(move || {
                handle_check_update(proxy_clone, silent);
            });
        }

        "install_update" => {
            let state_clone = state.clone();
            let proxy_clone = proxy.clone();
            let req_clone = req.clone();
            thread::spawn(move || {
                handle_install_update(state_clone, proxy_clone, req_clone);
            });
        }

        "open_url" => {
            if let Some(url) = req["url"].as_str() {
                if url.starts_with("https://github.com/dapkeakash9/compiler-pro") {
                    let _ = Command::new("cmd.exe")
                        .args(["/C", "start", "", url])
                        .creation_flags(CREATE_NO_WINDOW)
                        .spawn();
                }
            }
        }

        _ => {}
    }
}

fn parse_semver(raw: &str) -> (u32, u32, u32) {
    let clean = raw.trim().trim_start_matches(['v', 'V']);
    let core = clean.split(['-', '+']).next().unwrap_or("");
    let mut parts = core.split('.');
    let major = parts.next().and_then(|s| s.parse::<u32>().ok()).unwrap_or(0);
    let minor = parts.next().and_then(|s| s.parse::<u32>().ok()).unwrap_or(0);
    let patch = parts.next().and_then(|s| s.parse::<u32>().ok()).unwrap_or(0);
    (major, minor, patch)
}

fn handle_check_update(proxy: EventLoopProxy<UserEvent>, silent: bool) {
    let resp = match ureq::get(UPDATE_MANIFEST_URL)
        .set("User-Agent", &format!("CompilerPro/{}", APP_VERSION))
        .timeout(Duration::from_secs(12))
        .call()
    {
        Ok(r) => r,
        Err(e) => {
            if !silent {
                send_to_ui(
                    &proxy,
                    json!({
                        "type": "update_status",
                        "status": "error",
                        "error": format!("Could not check for updates: {}", e)
                    }),
                );
            }
            return;
        }
    };

    let body = match resp.into_string() {
        Ok(s) => s,
        Err(e) => {
            if !silent {
                send_to_ui(
                    &proxy,
                    json!({
                        "type": "update_status",
                        "status": "error",
                        "error": format!("Failed to read update manifest: {}", e)
                    }),
                );
            }
            return;
        }
    };

    let manifest: UpdateManifest = match serde_json::from_str(&body) {
        Ok(m) => m,
        Err(e) => {
            if !silent {
                send_to_ui(
                    &proxy,
                    json!({
                        "type": "update_status",
                        "status": "error",
                        "error": format!("Invalid update manifest: {}", e)
                    }),
                );
            }
            return;
        }
    };

    if parse_semver(&manifest.version) > parse_semver(APP_VERSION) {
        let release_url = if manifest.release_url.is_empty() {
            format!("{}/releases/latest", GITHUB_REPO_URL)
        } else {
            manifest.release_url
        };
        send_to_ui(
            &proxy,
            json!({
                "type": "update_status",
                "status": "available",
                "version": manifest.version,
                "current_version": APP_VERSION,
                "tag": manifest.tag,
                "exe_url": manifest.exe_url,
                "exe_sha256": manifest.exe_sha256,
                "notes": manifest.notes,
                "release_url": release_url,
                "silent": silent
            }),
        );
    } else if !silent {
        send_to_ui(
            &proxy,
            json!({
                "type": "update_status",
                "status": "up_to_date",
                "current_version": APP_VERSION
            }),
        );
    }
}

fn handle_install_update(state: Arc<AppState>, proxy: EventLoopProxy<UserEvent>, req: Value) {
    let exe_url = req["exe_url"].as_str().unwrap_or("").trim().to_string();
    let expected_sha = req["exe_sha256"]
        .as_str()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();

    let allowed_prefix = format!("{}/releases/download/", GITHUB_REPO_URL);
    if !exe_url.starts_with(&allowed_prefix)
        || expected_sha.len() != 64
        || !expected_sha.chars().all(|c| c.is_ascii_hexdigit())
    {
        send_to_ui(
            &proxy,
            json!({
                "type": "update_status",
                "status": "error",
                "error": "Invalid update download URL or SHA-256 checksum."
            }),
        );
        return;
    }

    let current_exe = match std::env::current_exe() {
        Ok(p) => p,
        Err(e) => {
            send_to_ui(
                &proxy,
                json!({
                    "type": "update_status",
                    "status": "error",
                    "error": format!("Cannot locate current executable: {}", e)
                }),
            );
            return;
        }
    };

    let part_path = state.paths.data_dir.join("CompilerPro_update.exe.part");
    let staged_path = state.paths.data_dir.join("CompilerPro_update.exe");
    let _ = fs::remove_file(&part_path);
    let _ = fs::remove_file(&staged_path);

    let resp = match ureq::get(&exe_url)
        .set("User-Agent", &format!("CompilerPro/{}", APP_VERSION))
        .timeout(Duration::from_secs(120))
        .call()
    {
        Ok(r) => r,
        Err(e) => {
            send_to_ui(
                &proxy,
                json!({
                    "type": "update_status",
                    "status": "error",
                    "error": format!("Download failed: {}", e)
                }),
            );
            return;
        }
    };

    let total_bytes: u64 = resp
        .header("Content-Length")
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0);

    let mut reader = resp.into_reader();
    let mut out_file = match fs::File::create(&part_path) {
        Ok(f) => f,
        Err(e) => {
            send_to_ui(
                &proxy,
                json!({
                    "type": "update_status",
                    "status": "error",
                    "error": format!("Cannot write update file: {}", e)
                }),
            );
            return;
        }
    };

    let mut hasher = Sha256::new();
    let mut buf = [0u8; 65536];
    let mut downloaded: u64 = 0;
    let mut last_emit = Instant::now();

    loop {
        match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                if let Err(e) = out_file.write_all(&buf[..n]) {
                    let _ = fs::remove_file(&part_path);
                    send_to_ui(
                        &proxy,
                        json!({
                            "type": "update_status",
                            "status": "error",
                            "error": format!("Disk write error during update: {}", e)
                        }),
                    );
                    return;
                }
                hasher.update(&buf[..n]);
                downloaded += n as u64;
                if last_emit.elapsed() >= Duration::from_millis(120) {
                    let percent = if total_bytes > 0 {
                        ((downloaded * 100) / total_bytes).min(100)
                    } else {
                        0
                    };
                    send_to_ui(
                        &proxy,
                        json!({
                            "type": "update_progress",
                            "downloaded": downloaded,
                            "total": total_bytes,
                            "percent": percent
                        }),
                    );
                    last_emit = Instant::now();
                }
            }
            Err(e) => {
                let _ = fs::remove_file(&part_path);
                send_to_ui(
                    &proxy,
                    json!({
                        "type": "update_status",
                        "status": "error",
                        "error": format!("Network read error during update: {}", e)
                    }),
                );
                return;
            }
        }
    }

    let _ = out_file.flush();
    drop(out_file);

    send_to_ui(
        &proxy,
        json!({
            "type": "update_progress",
            "downloaded": downloaded,
            "total": total_bytes.max(downloaded),
            "percent": 100
        }),
    );

    let actual_sha: String = hasher
        .finalize()
        .iter()
        .map(|b| format!("{:02x}", b))
        .collect();

    if actual_sha != expected_sha {
        let _ = fs::remove_file(&part_path);
        send_to_ui(
            &proxy,
            json!({
                "type": "update_status",
                "status": "error",
                "error": format!("SHA-256 verification failed! Expected {}, got {}", expected_sha, actual_sha)
            }),
        );
        return;
    }

    if let Err(e) = fs::rename(&part_path, &staged_path) {
        let _ = fs::remove_file(&part_path);
        send_to_ui(
            &proxy,
            json!({
                "type": "update_status",
                "status": "error",
                "error": format!("Failed to stage update binary: {}", e)
            }),
        );
        return;
    }

    let bat_path = state.paths.data_dir.join("apply_update.bat");
    let pid = std::process::id();
    let bat_content = format!(
        "@echo off\r\nsetlocal\r\nset \"PID={}\"\r\nset \"NEW={}\"\r\nset \"CUR={}\"\r\n:waitloop\r\ntasklist /FI \"PID eq %PID%\" 2>NUL | find /I \"%PID%\" >NUL\r\nif not errorlevel 1 (\r\n    timeout /t 1 /nobreak >nul\r\n    goto waitloop\r\n)\r\nmove /y \"%NEW%\" \"%CUR%\" >nul\r\nif errorlevel 1 (\r\n    copy /y \"%NEW%\" \"%CUR%\" >nul\r\n    del /q \"%NEW%\" >nul 2>&1\r\n)\r\nstart \"\" \"%CUR%\"\r\ndel /q \"%~f0\" >nul 2>&1\r\n",
        pid,
        staged_path.display(),
        current_exe.display()
    );

    if let Err(e) = fs::write(&bat_path, bat_content.as_bytes()) {
        send_to_ui(
            &proxy,
            json!({
                "type": "update_status",
                "status": "error",
                "error": format!("Failed to create updater script: {}", e)
            }),
        );
        return;
    }

    if let Err(e) = Command::new("cmd.exe")
        .args(["/C", &bat_path.display().to_string()])
        .creation_flags(CREATE_NO_WINDOW | DETACHED_PROCESS)
        .spawn()
    {
        send_to_ui(
            &proxy,
            json!({
                "type": "update_status",
                "status": "error",
                "error": format!("Failed to launch updater script: {}", e)
            }),
        );
        return;
    }

    send_to_ui(&proxy, json!({ "type": "update_status", "status": "restarting" }));
    thread::sleep(Duration::from_millis(150));
    let _ = proxy.send_event(UserEvent::WindowAction("force_close".to_string()));
}

fn main() {
    let paths = discover_paths();
    let low_end_mode = read_low_end_mode(&paths.state_file);
    let compiler_info = build_compiler_info(&paths);
    let webview_data_dir = paths.data_dir.join("webview2");
    let _ = fs::create_dir_all(&webview_data_dir);

    let state = Arc::new(AppState {
        paths,
        compiler_info,
        active_run: Mutex::new(None),
        active_debug: Mutex::new(None),
    });

    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();

    let window_icon = Icon::from_rgba(ICON_64_RGBA.to_vec(), 64, 64).ok();

    let window = WindowBuilder::new()
        .with_title("Compiler Pro v2.3.1 — Portable C & C++ IDE")
        .with_window_icon(window_icon)
        .with_decorations(false)
        .with_undecorated_shadow(true)
        .with_inner_size(tao::dpi::LogicalSize::new(1240.0, 780.0))
        .with_min_inner_size(tao::dpi::LogicalSize::new(820.0, 520.0))
        .build(&event_loop)
        .expect("Failed to create window");

    let mut web_context = WebContext::new(Some(webview_data_dir));
    let state_for_ipc = state.clone();
    let proxy_for_ipc = proxy.clone();
    let proxy_for_drop = proxy.clone();

    let mut builder = WebViewBuilder::new_with_web_context(&mut web_context)
        .with_default_context_menus(false)
        .with_browser_accelerator_keys(false)
        .with_devtools(false);

    if low_end_mode {
        builder = builder.with_additional_browser_args(
            "--disable-gpu --disable-gpu-compositing --disable-background-networking --disable-extensions --disable-sync --disable-default-apps --renderer-process-limit=1 --disable-features=msSmartScreenProtection,Translate,BackForwardCache,AutofillServerCommunication --js-flags=--max-old-space-size=64"
        );
    }

    let webview = builder
        .with_custom_protocol("compilerpro".into(), move |_id, request| serve_asset(request))
        .with_ipc_handler(move |req| {
            handle_ipc_message(&state_for_ipc, &proxy_for_ipc, req.body());
        })
        .with_drag_drop_handler(move |event| {
            if let DragDropEvent::Drop { paths, .. } = event {
                for p in paths {
                    open_path_to_ui(&proxy_for_drop, &p);
                }
                true
            } else {
                false
            }
        })
        .with_url("http://compilerpro.localhost/index.html")
        .build(&window)
        .expect("Failed to build WebView2 (ensure Microsoft Edge WebView2 Runtime is installed)");

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;

        match event {
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => {
                send_to_ui(&proxy, json!({ "type": "confirm_close" }));
            }
            Event::WindowEvent {
                event: WindowEvent::Resized(_),
                ..
            } => {
                let script = format!(
                    "window.__onBackendMessage && window.__onBackendMessage({{\"type\":\"window_state\",\"maximized\":{}}});",
                    window.is_maximized()
                );
                let _ = webview.evaluate_script(&script);
            }
            Event::UserEvent(UserEvent::ToWebView(json_str)) => {
                let script = format!("window.__onBackendMessage && window.__onBackendMessage({});", json_str);
                let _ = webview.evaluate_script(&script);
            }
            Event::UserEvent(UserEvent::WindowAction(action)) => {
                match action.as_str() {
                    "drag" => {
                        let _ = window.drag_window();
                    }
                    "minimize" => {
                        window.set_minimized(true);
                    }
                    "maximize" => {
                        window.set_maximized(!window.is_maximized());
                    }
                    "close" => {
                        send_to_ui(&proxy, json!({ "type": "confirm_close" }));
                    }
                    "force_close" => {
                        kill_active_process(&state);
                        *control_flow = ControlFlow::Exit;
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    });
}
