use crate::state::{
    BreakpointPayload, CompilerInfo, DebugFrame, DebugLocalVar, ProjectFileEntry,
    SourceFilePayload,
};
use cpui::Waker;
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc::Sender};
use std::thread;
use std::time::{Duration, Instant};

const CREATE_NO_WINDOW: u32 = 0x08000000;
const DETACHED_PROCESS: u32 = 0x00000008;
const MAX_OUTPUT_BYTES: usize = 1_500_000;

pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const GITHUB_REPO_URL: &str = "https://github.com/dapkeakash9/compiler-pro";
pub const UPDATE_MANIFEST_URL: &str =
    "https://github.com/dapkeakash9/compiler-pro/releases/latest/download/version.json";

#[derive(Debug, Clone)]
pub enum BackendEvent {
    CompileStart {
        run_id: String,
        command: String,
    },
    CompileDone {
        run_id: String,
        success: bool,
        compile_ms: u128,
        stdout: String,
        stderr: String,
        command: String,
        syntax_only: bool,
        debug_mode: bool,
    },
    RunStdout {
        run_id: String,
        chunk: String,
    },
    RunStderr {
        run_id: String,
        chunk: String,
    },
    RunDone {
        run_id: String,
        exit_code: i32,
        run_ms: u128,
        killed: bool,
        timed_out: bool,
    },
    DebugStopped {
        run_id: String,
        exited: bool,
        reason: String,
        exit_code: String,
        file: String,
        line: u64,
        locals: Vec<DebugLocalVar>,
        frames: Vec<DebugFrame>,
    },
    DebugEvalResult {
        run_id: String,
        expr: String,
        value: String,
    },
    DebugDone {
        run_id: String,
        killed: bool,
    },
    ProjectsList(Vec<ProjectFileEntry>),
    FileOpened {
        path: String,
        filename: String,
        content: String,
    },
    ProjectFileRenamed {
        old_path: String,
        new_path: String,
        new_name: String,
    },
    UpdateAvailable {
        version: String,
        current_version: String,
        exe_url: String,
        exe_sha256: String,
        notes: String,
        release_url: String,
        silent: bool,
    },
    UpdateUpToDate {
        current_version: String,
        silent: bool,
    },
    UpdateProgress {
        downloaded: u64,
        total: u64,
        percent: u64,
    },
    UpdateRestarting,
    UpdateError {
        error: String,
        silent: bool,
    },
    ForceClose,
}

#[derive(Clone)]
pub struct AppPaths {
    pub compiler_bin: Option<PathBuf>,
    pub gcc_path: Option<PathBuf>,
    pub gpp_path: Option<PathBuf>,
    pub gdb_path: Option<PathBuf>,
    pub data_dir: PathBuf,
    pub projects_dir: PathBuf,
    pub build_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub state_file: PathBuf,
    pub startup_files: Vec<PathBuf>,
}

pub struct RunningChild {
    pub run_id: String,
    pub pid: u32,
    pub stdin: Arc<Mutex<Option<ChildStdin>>>,
    pub killed: Arc<AtomicBool>,
    #[allow(dead_code)]
    pub timed_out: Arc<AtomicBool>,
}

pub struct DebugSession {
    pub run_id: String,
    pub pid: u32,
    pub stdin: Arc<Mutex<Option<ChildStdin>>>,
    pub killed: Arc<AtomicBool>,
    pub last_eval_expr: Arc<Mutex<Option<String>>>,
}

pub struct BackendState {
    pub paths: AppPaths,
    pub compiler_info: CompilerInfo,
    pub active_run: Mutex<Option<RunningChild>>,
    pub active_debug: Mutex<Option<DebugSession>>,
    pub tx: Sender<BackendEvent>,
    pub waker: Mutex<Option<Waker>>,
}

impl BackendState {
    pub fn new(tx: Sender<BackendEvent>) -> Arc<Self> {
        let paths = discover_paths();
        let compiler_info = build_compiler_info(&paths);
        Arc::new(Self {
            paths,
            compiler_info,
            active_run: Mutex::new(None),
            active_debug: Mutex::new(None),
            tx,
            waker: Mutex::new(None),
        })
    }

    pub fn set_waker(&self, waker: Waker) {
        let mut guard = self.waker.lock().unwrap();
        if guard.is_none() {
            *guard = Some(waker);
        }
    }

    pub fn emit(&self, event: BackendEvent) {
        let _ = self.tx.send(event);
        if let Some(w) = self.waker.lock().unwrap().as_ref() {
            w.wake();
        }
    }
}

pub fn is_supported_source_ext(path: &Path) -> bool {
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    matches!(ext.as_str(), "c" | "cpp" | "cc" | "cxx" | "h" | "hpp" | "hh")
}

pub fn discover_paths() -> AppPaths {
    let exe_path = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("."));
    let exe_dir = exe_path
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| PathBuf::from("."));
    let cwd = std::env::current_dir().unwrap_or_else(|_| exe_dir.clone());

    let mut candidates = vec![
        exe_dir.join("compiler").join("w64devkit").join("bin"),
        exe_dir.join("compiler").join("bin"),
        exe_dir.join("w64devkit").join("bin"),
        exe_dir.join("bin"),
        cwd.join("compiler").join("w64devkit").join("bin"),
    ];

    for base in [&exe_dir, &cwd] {
        for ancestor in base.ancestors().take(5) {
            candidates.push(ancestor.join("compiler").join("w64devkit").join("bin"));
            candidates.push(
                ancestor
                    .join("Compiler Pro")
                    .join("compiler")
                    .join("w64devkit")
                    .join("bin"),
            );
        }
    }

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
        let fallback = std::env::temp_dir().join("CompilerProCPUIData");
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
    if let (Some(bin), Some(gcc), Some(gpp)) =
        (&paths.compiler_bin, &paths.gcc_path, &paths.gpp_path)
    {
        let gcc_version = query_tool_version(gcc, bin);
        let gpp_version = query_tool_version(gpp, bin);
        let gcc_short = gcc_version
            .split_whitespace()
            .last()
            .map(|v| format!("GCC {v}"))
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

pub fn sanitize_filename(name: &str) -> String {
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
                if let Some(&next) = chars.peek()
                    && (next == quote_char || next == '\\')
                {
                    cur.push(next);
                    chars.next();
                    continue;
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
    fs::create_dir_all(&run_dir)
        .map_err(|e| format!("Failed to create build directory: {e}"))?;

    let active_clean = sanitize_filename(active_file);
    let mut source_names: Vec<String> = Vec::new();
    let mut uses_cpp = is_cpp_source(&active_clean);

    for f in files {
        let cname = sanitize_filename(&f.name);
        let include_file = cname == active_clean || is_header(&cname) || multi_file;
        if include_file {
            let target = run_dir.join(&cname);
            fs::write(&target, f.content.as_bytes())
                .map_err(|e| format!("Failed to write {cname}: {e}"))?;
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

#[allow(clippy::too_many_arguments)]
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
        format!(
            "-std={}",
            if cpp_std.is_empty() { "c++20" } else { cpp_std }
        )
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
        if let Some(obj_path) =
            get_or_build_unbuf_obj(compiler_exe, compiler_bin, cache_dir, language)
        {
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
                format!("Failed to invoke compiler: {e}"),
                display_cmd,
            )
        }
    }
}

fn spawn_stream_reader<R: Read + Send + 'static>(
    mut reader: R,
    state: Arc<BackendState>,
    run_id: String,
    is_stderr: bool,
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
                        if is_stderr {
                            state.emit(BackendEvent::RunStderr {
                                run_id: run_id.clone(),
                                chunk,
                            });
                        } else {
                            state.emit(BackendEvent::RunStdout {
                                run_id: run_id.clone(),
                                chunk,
                            });
                        }
                        truncated = true;
                        continue;
                    }
                    total_bytes += n;
                    let chunk = String::from_utf8_lossy(&buf[..n]).to_string();
                    if is_stderr {
                        state.emit(BackendEvent::RunStderr {
                            run_id: run_id.clone(),
                            chunk,
                        });
                    } else {
                        state.emit(BackendEvent::RunStdout {
                            run_id: run_id.clone(),
                            chunk,
                        });
                    }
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

pub fn kill_pid_tree(pid: u32) {
    let _ = Command::new("taskkill")
        .args(["/PID", &pid.to_string(), "/T", "/F"])
        .creation_flags(CREATE_NO_WINDOW)
        .output();
}

pub fn kill_active_process(state: &Arc<BackendState>) {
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

pub struct RunRequest {
    pub run_id: String,
    pub active_file: String,
    pub language: String,
    pub files: Vec<SourceFilePayload>,
    pub stdin_text: String,
    pub cli_args: String,
    pub flags: String,
    pub c_std: String,
    pub cpp_std: String,
    pub static_link: bool,
    pub syntax_only: bool,
    pub multi_file: bool,
    pub timeout_secs: u64,
}

pub fn start_run(state: Arc<BackendState>, req: RunRequest) {
    kill_active_process(&state);

    thread::spawn(move || {
        let (work_dir, source_names, uses_cpp) = match prepare_build_workspace(
            &state.paths.build_dir,
            &req.run_id,
            &req.active_file,
            &req.files,
            req.multi_file,
        ) {
            Ok(p) => p,
            Err(e) => {
                state.emit(BackendEvent::CompileDone {
                    run_id: req.run_id,
                    success: false,
                    compile_ms: 0,
                    stdout: String::new(),
                    stderr: e,
                    command: String::new(),
                    syntax_only: req.syntax_only,
                    debug_mode: false,
                });
                return;
            }
        };

        let effective_lang = if req.multi_file && uses_cpp {
            "cpp"
        } else {
            req.language.as_str()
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
                state.emit(BackendEvent::CompileDone {
                    run_id: req.run_id,
                    success: false,
                    compile_ms: 0,
                    stdout: String::new(),
                    stderr: "Portable GCC/G++ compiler not found in compiler/ directory."
                        .to_string(),
                    command: String::new(),
                    syntax_only: req.syntax_only,
                    debug_mode: false,
                });
                let _ = fs::remove_dir_all(&work_dir);
                return;
            }
        };

        let out_exe = work_dir.join("program.exe");

        state.emit(BackendEvent::CompileStart {
            run_id: req.run_id.clone(),
            command: format!(
                "{} ...",
                compiler_exe
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("gcc")
            ),
        });

        let (ok, compile_ms, c_out, c_err, display_cmd) = compile_sources(
            &compiler_exe,
            &compiler_bin,
            &state.paths.cache_dir,
            &work_dir,
            &source_names,
            &out_exe,
            effective_lang,
            &req.c_std,
            &req.cpp_std,
            &req.flags,
            req.static_link,
            req.syntax_only,
            true,
            false,
        );

        state.emit(BackendEvent::CompileDone {
            run_id: req.run_id.clone(),
            success: ok,
            compile_ms,
            stdout: c_out,
            stderr: c_err,
            command: display_cmd,
            syntax_only: req.syntax_only,
            debug_mode: false,
        });

        if !ok || req.syntax_only {
            let _ = fs::remove_dir_all(&work_dir);
            return;
        }

        let cli_args = split_cli_args(&req.cli_args);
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
                state.emit(BackendEvent::RunStderr {
                    run_id: req.run_id.clone(),
                    chunk: format!("Failed to start compiled program: {e}\n"),
                });
                state.emit(BackendEvent::RunDone {
                    run_id: req.run_id,
                    exit_code: -1,
                    run_ms: 0,
                    killed: false,
                    timed_out: false,
                });
                let _ = fs::remove_dir_all(&work_dir);
                return;
            }
        };

        let pid = child.id();
        let mut child_stdin = child.stdin.take();
        if !req.stdin_text.is_empty()
            && let Some(mut s) = child_stdin.take()
        {
            let mut normalized = req.stdin_text;
            if !normalized.ends_with('\n') {
                normalized.push('\n');
            }
            let _ = s.write_all(normalized.as_bytes());
            let _ = s.flush();
            drop(s);
        }

        let stdin_arc = Arc::new(Mutex::new(child_stdin));
        let killed_flag = Arc::new(AtomicBool::new(false));
        let timed_out_flag = Arc::new(AtomicBool::new(false));
        let finished_flag = Arc::new(AtomicBool::new(false));

        {
            let mut guard = state.active_run.lock().unwrap();
            *guard = Some(RunningChild {
                run_id: req.run_id.clone(),
                pid,
                stdin: stdin_arc.clone(),
                killed: killed_flag.clone(),
                timed_out: timed_out_flag.clone(),
            });
        }

        if req.timeout_secs > 0 {
            let fin = finished_flag.clone();
            let to = timed_out_flag.clone();
            let kil = killed_flag.clone();
            let timeout_secs = req.timeout_secs;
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

        let stdout_handle = child
            .stdout
            .take()
            .map(|r| spawn_stream_reader(r, state.clone(), req.run_id.clone(), false));
        let stderr_handle = child
            .stderr
            .take()
            .map(|r| spawn_stream_reader(r, state.clone(), req.run_id.clone(), true));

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
            if guard.as_ref().map(|a| a.run_id.as_str()) == Some(req.run_id.as_str()) {
                *guard = None;
            }
        }

        state.emit(BackendEvent::RunDone {
            run_id: req.run_id,
            exit_code,
            run_ms,
            killed: was_killed,
            timed_out: was_timed_out,
        });

        let _ = fs::remove_dir_all(&work_dir);
    });
}

pub fn write_active_stdin(state: &Arc<BackendState>, run_id: &str, data: &str) {
    let guard = state.active_run.lock().unwrap();
    if let Some(active) = guard.as_ref()
        && active.run_id == run_id
    {
        let mut stdin_guard = active.stdin.lock().unwrap();
        if let Some(stdin) = stdin_guard.as_mut() {
            let _ = stdin.write_all(data.as_bytes());
            let _ = stdin.flush();
        }
    }
}

pub fn send_active_stdin_eof(state: &Arc<BackendState>, run_id: &str) {
    let guard = state.active_run.lock().unwrap();
    if let Some(active) = guard.as_ref()
        && active.run_id == run_id
    {
        let mut stdin_guard = active.stdin.lock().unwrap();
        let _ = stdin_guard.take();
    }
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
        let _ = writeln!(s, "{cmd}");
        let _ = s.flush();
    }
}

pub struct DebugStartRequest {
    pub run_id: String,
    pub active_file: String,
    pub language: String,
    pub files: Vec<SourceFilePayload>,
    pub cli_args: String,
    pub flags: String,
    pub c_std: String,
    pub cpp_std: String,
    pub multi_file: bool,
    pub breakpoints: Vec<BreakpointPayload>,
}

pub fn start_debug(state: Arc<BackendState>, req: DebugStartRequest) {
    kill_active_process(&state);

    thread::spawn(move || {
        let Some(gdb_exe) = state.paths.gdb_path.clone() else {
            state.emit(BackendEvent::CompileDone {
                run_id: req.run_id,
                success: false,
                compile_ms: 0,
                stdout: String::new(),
                stderr: "Portable gdb.exe not found in compiler/ directory.".to_string(),
                command: String::new(),
                syntax_only: false,
                debug_mode: true,
            });
            return;
        };

        let (work_dir, source_names, uses_cpp) = match prepare_build_workspace(
            &state.paths.build_dir,
            &req.run_id,
            &req.active_file,
            &req.files,
            req.multi_file,
        ) {
            Ok(p) => p,
            Err(e) => {
                state.emit(BackendEvent::CompileDone {
                    run_id: req.run_id,
                    success: false,
                    compile_ms: 0,
                    stdout: String::new(),
                    stderr: e,
                    command: String::new(),
                    syntax_only: false,
                    debug_mode: true,
                });
                return;
            }
        };

        let effective_lang = if req.multi_file && uses_cpp {
            "cpp"
        } else {
            req.language.as_str()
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
            &req.c_std,
            &req.cpp_std,
            &req.flags,
            false,
            false,
            true,
            true,
        );

        state.emit(BackendEvent::CompileDone {
            run_id: req.run_id.clone(),
            success: ok,
            compile_ms,
            stdout: c_out,
            stderr: c_err,
            command: display_cmd,
            syntax_only: false,
            debug_mode: true,
        });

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
                state.emit(BackendEvent::RunStderr {
                    run_id: req.run_id.clone(),
                    chunk: format!("Failed to start GDB: {e}\n"),
                });
                state.emit(BackendEvent::DebugDone {
                    run_id: req.run_id,
                    killed: true,
                });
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
                run_id: req.run_id.clone(),
                pid,
                stdin: stdin_arc.clone(),
                killed: killed_flag.clone(),
                last_eval_expr: last_eval_expr.clone(),
            });
        }

        send_gdb_cmd(&stdin_arc, "-gdb-set new-console off");
        if !req.cli_args.trim().is_empty() {
            send_gdb_cmd(&stdin_arc, &format!("-exec-arguments {}", req.cli_args));
        }

        if req.breakpoints.is_empty() {
            send_gdb_cmd(&stdin_arc, "-break-insert -t main");
        } else {
            for bp in &req.breakpoints {
                let clean = sanitize_filename(&bp.file);
                send_gdb_cmd(&stdin_arc, &format!("-break-insert {clean}:{}", bp.line));
            }
        }
        send_gdb_cmd(&stdin_arc, "-exec-run");

        let stdout = child.stdout.take();
        let stderr = child.stderr.take();

        let err_handle = stderr
            .map(|r| spawn_stream_reader(r, state.clone(), req.run_id.clone(), true));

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

                if let Some(rest) = trimmed.strip_prefix("*stopped") {
                    let map = MiParser::new(rest).parse_results();
                    let reason = map
                        .get("reason")
                        .and_then(|v| v.as_str())
                        .unwrap_or("stopped")
                        .to_string();

                    if reason == "exited-normally"
                        || reason == "exited"
                        || reason == "exited-signalled"
                    {
                        let exit_code = map
                            .get("exit-code")
                            .and_then(|v| v.as_str())
                            .unwrap_or("0")
                            .to_string();
                        state.emit(BackendEvent::DebugStopped {
                            run_id: req.run_id.clone(),
                            exited: true,
                            reason,
                            exit_code,
                            file: String::new(),
                            line: 0,
                            locals: vec![],
                            frames: vec![],
                        });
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
                    pending_locals = map
                        .get("variables")
                        .cloned()
                        .unwrap_or(Value::Array(vec![]));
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
                    state.emit(BackendEvent::DebugEvalResult {
                        run_id: req.run_id.clone(),
                        expr,
                        value: val,
                    });
                } else if trimmed.starts_with("^error,msg=") {
                    let rest = &trimmed["^error".len()..];
                    let map = MiParser::new(rest).parse_results();
                    let msg = map
                        .get("msg")
                        .and_then(|v| v.as_str())
                        .unwrap_or("GDB error")
                        .to_string();
                    if let Some(expr) = last_eval_expr.lock().unwrap().take() {
                        state.emit(BackendEvent::DebugEvalResult {
                            run_id: req.run_id.clone(),
                            expr,
                            value: format!("Error: {msg}"),
                        });
                    } else {
                        state.emit(BackendEvent::RunStderr {
                            run_id: req.run_id.clone(),
                            chunk: format!("[GDB] {msg}\n"),
                        });
                    }
                } else if trimmed.starts_with('@') {
                    let text = unescape_mi_stream(trimmed);
                    state.emit(BackendEvent::RunStdout {
                        run_id: req.run_id.clone(),
                        chunk: text,
                    });
                } else if trimmed.starts_with('~') {
                    let text = unescape_mi_stream(trimmed);
                    if text.contains("Program received signal") {
                        state.emit(BackendEvent::RunStderr {
                            run_id: req.run_id.clone(),
                            chunk: text,
                        });
                    }
                } else if trimmed == "(gdb)"
                    || trimmed.starts_with('=')
                    || trimmed.starts_with('&')
                    || trimmed.starts_with('^')
                    || trimmed.starts_with('*')
                {
                    // MI protocol chatter ignored
                } else if !trimmed.is_empty() {
                    state.emit(BackendEvent::RunStdout {
                        run_id: req.run_id.clone(),
                        chunk: format!("{trimmed}\n"),
                    });
                }

                if pending_stop_reason.is_some() && !waiting_vars && !waiting_frames {
                    let locals = pending_locals
                        .as_array()
                        .map(|arr| {
                            arr.iter()
                                .filter_map(|v| serde_json::from_value::<DebugLocalVar>(v.clone()).ok())
                                .collect()
                        })
                        .unwrap_or_default();
                    let frames = pending_frames
                        .as_array()
                        .map(|arr| {
                            arr.iter()
                                .filter_map(|item| {
                                    let f = item.get("frame").unwrap_or(item);
                                    serde_json::from_value::<DebugFrame>(f.clone()).ok()
                                })
                                .collect()
                        })
                        .unwrap_or_default();

                    state.emit(BackendEvent::DebugStopped {
                        run_id: req.run_id.clone(),
                        exited: false,
                        reason: pending_stop_reason.take().unwrap_or_default(),
                        exit_code: String::new(),
                        file: pending_stop_file.take().unwrap_or_default(),
                        line: pending_stop_line.take().unwrap_or(0),
                        locals,
                        frames,
                    });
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
            if guard.as_ref().map(|d| d.run_id.as_str()) == Some(req.run_id.as_str()) {
                *guard = None;
            }
        }

        state.emit(BackendEvent::DebugDone {
            run_id: req.run_id,
            killed: was_killed,
        });
        let _ = fs::remove_dir_all(&work_dir);
    });
}

pub enum DebugCommand {
    Continue,
    Next,
    Step,
    Finish,
    Eval(String),
    ToggleBp { file: String, line: u32, enabled: bool },
}

pub fn send_debug_command(state: &Arc<BackendState>, cmd: DebugCommand) {
    let guard = state.active_debug.lock().unwrap();
    let Some(dbg) = guard.as_ref() else { return };
    match cmd {
        DebugCommand::Continue => send_gdb_cmd(&dbg.stdin, "-exec-continue"),
        DebugCommand::Next => send_gdb_cmd(&dbg.stdin, "-exec-next"),
        DebugCommand::Step => send_gdb_cmd(&dbg.stdin, "-exec-step"),
        DebugCommand::Finish => send_gdb_cmd(&dbg.stdin, "-exec-finish"),
        DebugCommand::Eval(expr) => {
            let clean = expr.replace(['\n', '\r'], " ");
            *dbg.last_eval_expr.lock().unwrap() = Some(clean.clone());
            send_gdb_cmd(
                &dbg.stdin,
                &format!("-data-evaluate-expression \"{}\"", clean.replace('"', "\\\"")),
            );
        }
        DebugCommand::ToggleBp {
            file,
            line,
            enabled,
        } => {
            let clean = sanitize_filename(&file);
            if enabled {
                send_gdb_cmd(&dbg.stdin, &format!("-break-insert {clean}:{line}"));
            }
        }
    }
}

fn sanitize_segment(raw: &str, fallback: &str) -> String {
    let clean: String = raw
        .trim()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | ' ') {
                c
            } else {
                '_'
            }
        })
        .collect();
    if clean.is_empty() || clean == "." || clean == ".." {
        fallback.to_string()
    } else {
        clean
    }
}

pub fn sanitize_rel_project_path(name: &str) -> PathBuf {
    let mut out = PathBuf::new();
    for part in name.split(['/', '\\']) {
        let t = part.trim();
        if t.is_empty() || t == "." || t == ".." {
            continue;
        }
        out.push(sanitize_segment(t, "item"));
    }
    if out.as_os_str().is_empty() {
        out.push("Main.c");
    }
    out
}

fn is_inside_dir(root: &Path, target: &Path) -> bool {
    let Ok(r) = fs::canonicalize(root) else {
        return false;
    };
    let Ok(t) = fs::canonicalize(target) else {
        return false;
    };
    t.starts_with(&r) && t != r
}

fn walk_project_dir(
    root: &Path,
    dir: &Path,
    depth: usize,
    items: &mut Vec<ProjectFileEntry>,
) {
    if depth > 10 {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut dirs = Vec::new();
    let mut files = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_string();
        if name.is_empty() || name.starts_with('.') {
            continue;
        }
        if path.is_dir() {
            dirs.push((name, path));
        } else if path.is_file() && is_supported_source_ext(&path) {
            files.push((name, path));
        }
    }
    dirs.sort_by(|a, b| a.0.to_ascii_lowercase().cmp(&b.0.to_ascii_lowercase()));
    files.sort_by(|a, b| a.0.to_ascii_lowercase().cmp(&b.0.to_ascii_lowercase()));

    for (name, path) in dirs {
        let rel_path = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        items.push(ProjectFileEntry {
            name,
            path: path.display().to_string(),
            rel_path,
            is_dir: true,
            depth,
        });
        walk_project_dir(root, &path, depth + 1, items);
    }

    for (name, path) in files {
        let rel_path = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        items.push(ProjectFileEntry {
            name,
            path: path.display().to_string(),
            rel_path,
            is_dir: false,
            depth,
        });
    }
}

pub fn list_project_files(projects_dir: &Path) -> Vec<ProjectFileEntry> {
    let mut items = Vec::new();
    walk_project_dir(projects_dir, projects_dir, 0, &mut items);
    items
}

pub fn create_project_file(state: &Arc<BackendState>, name: &str, content: &str) {
    let rel = sanitize_rel_project_path(name);
    let target = state.paths.projects_dir.join(&rel);
    if let Some(parent) = target.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if fs::write(&target, content.as_bytes()).is_ok() {
        let filename = target
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("Main.c")
            .to_string();
        let files = list_project_files(&state.paths.projects_dir);
        state.emit(BackendEvent::ProjectsList(files));
        state.emit(BackendEvent::FileOpened {
            path: target.display().to_string(),
            filename,
            content: content.to_string(),
        });
    }
}

pub fn create_project_folder(state: &Arc<BackendState>, name: &str) {
    let rel = sanitize_rel_project_path(name);
    let target = state.paths.projects_dir.join(&rel);
    if fs::create_dir_all(&target).is_ok() {
        let files = list_project_files(&state.paths.projects_dir);
        state.emit(BackendEvent::ProjectsList(files));
    }
}

pub fn rename_project_file(state: &Arc<BackendState>, old_str: &str, new_raw: &str) {
    let old_path = PathBuf::from(old_str);
    if !is_inside_dir(&state.paths.projects_dir, &old_path) {
        return;
    }
    let Some(parent) = old_path.parent() else {
        return;
    };
    let new_name = sanitize_segment(new_raw, "renamed");
    let new_path = parent.join(&new_name);
    if !new_path.exists() && fs::rename(&old_path, &new_path).is_ok() {
        let files = list_project_files(&state.paths.projects_dir);
        state.emit(BackendEvent::ProjectsList(files));
        if new_path.is_file() {
            state.emit(BackendEvent::ProjectFileRenamed {
                old_path: old_str.to_string(),
                new_path: new_path.display().to_string(),
                new_name,
            });
        }
    }
}

pub fn delete_project_file(state: &Arc<BackendState>, path_str: &str) {
    let path = PathBuf::from(path_str);
    if !is_inside_dir(&state.paths.projects_dir, &path) {
        return;
    }
    let ok = if path.is_dir() {
        fs::remove_dir_all(&path).is_ok()
    } else if path.is_file() {
        fs::remove_file(&path).is_ok()
    } else {
        false
    };
    if ok {
        let files = list_project_files(&state.paths.projects_dir);
        state.emit(BackendEvent::ProjectsList(files));
    }
}

pub fn open_terminal(state: &BackendState) {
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

pub fn open_projects_folder(state: &BackendState) {
    let _ = Command::new("explorer.exe")
        .arg(&state.paths.projects_dir)
        .spawn();
}

pub fn open_github_url(url: &str) {
    if url.starts_with(GITHUB_REPO_URL) {
        let _ = Command::new("cmd.exe")
            .args(["/C", "start", "", url])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn();
    }
}

#[derive(serde::Deserialize)]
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

fn parse_semver(raw: &str) -> (u32, u32, u32) {
    let clean = raw.trim().trim_start_matches(['v', 'V']);
    let core = clean.split(['-', '+']).next().unwrap_or("");
    let mut parts = core.split('.');
    let major = parts.next().and_then(|s| s.parse::<u32>().ok()).unwrap_or(0);
    let minor = parts.next().and_then(|s| s.parse::<u32>().ok()).unwrap_or(0);
    let patch = parts.next().and_then(|s| s.parse::<u32>().ok()).unwrap_or(0);
    (major, minor, patch)
}

pub fn check_update(state: Arc<BackendState>, silent: bool) {
    thread::spawn(move || {
        let resp = match ureq::get(UPDATE_MANIFEST_URL)
            .set("User-Agent", &format!("CompilerPro/{APP_VERSION}"))
            .timeout(Duration::from_secs(12))
            .call()
        {
            Ok(r) => r,
            Err(e) => {
                state.emit(BackendEvent::UpdateError {
                    error: format!("Could not check for updates: {e}"),
                    silent,
                });
                return;
            }
        };

        let body = match resp.into_string() {
            Ok(s) => s,
            Err(e) => {
                state.emit(BackendEvent::UpdateError {
                    error: format!("Failed to read update manifest: {e}"),
                    silent,
                });
                return;
            }
        };

        let manifest: UpdateManifest = match serde_json::from_str(&body) {
            Ok(m) => m,
            Err(e) => {
                state.emit(BackendEvent::UpdateError {
                    error: format!("Invalid update manifest: {e}"),
                    silent,
                });
                return;
            }
        };

        let _ = &manifest.tag;
        if parse_semver(&manifest.version) > parse_semver(APP_VERSION) {
            let release_url = if manifest.release_url.is_empty() {
                format!("{GITHUB_REPO_URL}/releases/latest")
            } else {
                manifest.release_url
            };
            state.emit(BackendEvent::UpdateAvailable {
                version: manifest.version,
                current_version: APP_VERSION.to_string(),
                exe_url: manifest.exe_url,
                exe_sha256: manifest.exe_sha256,
                notes: manifest.notes,
                release_url,
                silent,
            });
        } else {
            state.emit(BackendEvent::UpdateUpToDate {
                current_version: APP_VERSION.to_string(),
                silent,
            });
        }
    });
}

pub fn install_update(state: Arc<BackendState>, exe_url: String, expected_sha_raw: String) {
    thread::spawn(move || {
        let expected_sha = expected_sha_raw.trim().to_ascii_lowercase();
        let allowed_prefix = format!("{GITHUB_REPO_URL}/releases/download/");
        if !exe_url.starts_with(&allowed_prefix)
            || expected_sha.len() != 64
            || !expected_sha.chars().all(|c| c.is_ascii_hexdigit())
        {
            state.emit(BackendEvent::UpdateError {
                error: "Invalid update download URL or SHA-256 checksum.".to_string(),
                silent: false,
            });
            return;
        }

        let current_exe = match std::env::current_exe() {
            Ok(p) => p,
            Err(e) => {
                state.emit(BackendEvent::UpdateError {
                    error: format!("Cannot locate current executable: {e}"),
                    silent: false,
                });
                return;
            }
        };

        let part_path = state.paths.data_dir.join("CompilerPro_update.exe.part");
        let staged_path = state.paths.data_dir.join("CompilerPro_update.exe");
        let _ = fs::remove_file(&part_path);
        let _ = fs::remove_file(&staged_path);

        let resp = match ureq::get(&exe_url)
            .set("User-Agent", &format!("CompilerPro/{APP_VERSION}"))
            .timeout(Duration::from_secs(120))
            .call()
        {
            Ok(r) => r,
            Err(e) => {
                state.emit(BackendEvent::UpdateError {
                    error: format!("Download failed: {e}"),
                    silent: false,
                });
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
                state.emit(BackendEvent::UpdateError {
                    error: format!("Cannot write update file: {e}"),
                    silent: false,
                });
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
                        state.emit(BackendEvent::UpdateError {
                            error: format!("Disk write error during update: {e}"),
                            silent: false,
                        });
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
                        state.emit(BackendEvent::UpdateProgress {
                            downloaded,
                            total: total_bytes,
                            percent,
                        });
                        last_emit = Instant::now();
                    }
                }
                Err(e) => {
                    let _ = fs::remove_file(&part_path);
                    state.emit(BackendEvent::UpdateError {
                        error: format!("Network read error during update: {e}"),
                        silent: false,
                    });
                    return;
                }
            }
        }

        let _ = out_file.flush();
        drop(out_file);

        state.emit(BackendEvent::UpdateProgress {
            downloaded,
            total: total_bytes.max(downloaded),
            percent: 100,
        });

        let actual_sha: String = hasher
            .finalize()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();

        if actual_sha != expected_sha {
            let _ = fs::remove_file(&part_path);
            state.emit(BackendEvent::UpdateError {
                error: format!(
                    "SHA-256 verification failed! Expected {expected_sha}, got {actual_sha}"
                ),
                silent: false,
            });
            return;
        }

        if let Err(e) = fs::rename(&part_path, &staged_path) {
            let _ = fs::remove_file(&part_path);
            state.emit(BackendEvent::UpdateError {
                error: format!("Failed to stage update binary: {e}"),
                silent: false,
            });
            return;
        }

        let bat_path = state.paths.data_dir.join("apply_update.bat");
        let pid = std::process::id();
        let bat_content = format!(
            "@echo off\r\nsetlocal\r\nset \"PID={pid}\"\r\nset \"NEW={}\"\r\nset \"CUR={}\"\r\n:waitloop\r\ntasklist /FI \"PID eq %PID%\" 2>NUL | find /I \"%PID%\" >NUL\r\nif not errorlevel 1 (\r\n    timeout /t 1 /nobreak >nul\r\n    goto waitloop\r\n)\r\nmove /y \"%NEW%\" \"%CUR%\" >nul\r\nif errorlevel 1 (\r\n    copy /y \"%NEW%\" \"%CUR%\" >nul\r\n    del /q \"%NEW%\" >nul 2>&1\r\n)\r\nstart \"\" \"%CUR%\"\r\ndel /q \"%~f0\" >nul 2>&1\r\n",
            staged_path.display(),
            current_exe.display()
        );

        if let Err(e) = fs::write(&bat_path, bat_content.as_bytes()) {
            state.emit(BackendEvent::UpdateError {
                error: format!("Failed to create updater script: {e}"),
                silent: false,
            });
            return;
        }

        if let Err(e) = Command::new("cmd.exe")
            .args(["/C", &bat_path.display().to_string()])
            .creation_flags(CREATE_NO_WINDOW | DETACHED_PROCESS)
            .spawn()
        {
            state.emit(BackendEvent::UpdateError {
                error: format!("Failed to launch updater script: {e}"),
                silent: false,
            });
            return;
        }

        state.emit(BackendEvent::UpdateRestarting);
        thread::sleep(Duration::from_millis(150));
        state.emit(BackendEvent::ForceClose);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::parse_diagnostics;
    use std::sync::mpsc;

    static BACKEND_TEST_MUTEX: Mutex<()> = Mutex::new(());

    fn make_isolated_backend(name: &str) -> (Arc<BackendState>, mpsc::Receiver<BackendEvent>, PathBuf) {
        let (tx, rx) = mpsc::channel();
        let base = BackendState::new(tx);
        let temp_root = std::env::temp_dir().join(format!(
            "compiler_pro_cpui_test_{name}_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&temp_root);
        let build_dir = temp_root.join("build");
        let cache_dir = temp_root.join("cache");
        let projects_dir = temp_root.join("projects");
        let _ = fs::create_dir_all(&build_dir);
        let _ = fs::create_dir_all(&cache_dir);
        let _ = fs::create_dir_all(&projects_dir);

        let mut paths = base.paths.clone();
        paths.data_dir = temp_root.clone();
        paths.projects_dir = projects_dir;
        paths.build_dir = build_dir;
        paths.cache_dir = cache_dir;
        paths.state_file = temp_root.join("state.json");

        let isolated = Arc::new(BackendState {
            paths,
            compiler_info: base.compiler_info.clone(),
            active_run: Mutex::new(None),
            active_debug: Mutex::new(None),
            tx: base.tx.clone(),
            waker: Mutex::new(None),
        });
        drop(base);
        (isolated, rx, temp_root)
    }

    fn collect_events_until<F>(
        rx: &mpsc::Receiver<BackendEvent>,
        timeout: Duration,
        mut done: F,
    ) -> Vec<BackendEvent>
    where
        F: FnMut(&BackendEvent) -> bool,
    {
        let start = Instant::now();
        let mut events = Vec::new();
        while start.elapsed() < timeout {
            match rx.recv_timeout(Duration::from_millis(100)) {
                Ok(ev) => {
                    let is_done = done(&ev);
                    events.push(ev);
                    if is_done {
                        break;
                    }
                }
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
        events
    }

    #[test]
    fn test_toolchain_discovery_finds_portable_gcc_gpp_gdb() {
        let paths = discover_paths();
        assert!(paths.gcc_path.is_some(), "gcc.exe should be discovered");
        assert!(paths.gpp_path.is_some(), "g++.exe should be discovered");
        assert!(paths.gdb_path.is_some(), "gdb.exe should be discovered");
    }

    #[test]
    fn test_c_compile_stdin_and_argv_run() {
        let _guard = BACKEND_TEST_MUTEX.lock().unwrap();
        let (state, rx, temp_root) = make_isolated_backend("c_run");

        let code = r#"
#include <stdio.h>
int main(int argc, char** argv) {
    int a = 0, b = 0;
    if (scanf("%d %d", &a, &b) != 2) return 2;
    printf("SUM=%d ARG=%s\n", a + b, argc > 1 ? argv[1] : "none");
    return 0;
}
"#;
        start_run(
            Arc::clone(&state),
            RunRequest {
                run_id: "r1".into(),
                active_file: "main.c".into(),
                language: "c".into(),
                files: vec![SourceFilePayload {
                    name: "main.c".into(),
                    content: code.into(),
                }],
                stdin_text: "17 25\n".into(),
                cli_args: "hello_arg".into(),
                flags: "-Wall".into(),
                c_std: "c17".into(),
                cpp_std: "c++20".into(),
                static_link: true,
                syntax_only: false,
                multi_file: false,
                timeout_secs: 10,
            },
        );

        let events = collect_events_until(&rx, Duration::from_secs(20), |ev| {
            matches!(ev, BackendEvent::RunDone { .. })
        });
        let _ = fs::remove_dir_all(&temp_root);

        let compile_ok = events.iter().any(|ev| {
            matches!(
                ev,
                BackendEvent::CompileDone {
                    success: true,
                    ..
                }
            )
        });
        assert!(compile_ok, "C compilation should succeed: {events:?}");

        let stdout_all: String = events
            .iter()
            .filter_map(|ev| match ev {
                BackendEvent::RunStdout { chunk, .. } => Some(chunk.as_str()),
                _ => None,
            })
            .collect();
        assert!(
            stdout_all.contains("SUM=42 ARG=hello_arg"),
            "unexpected stdout: {stdout_all:?}"
        );

        let exit_zero = events.iter().any(|ev| {
            matches!(
                ev,
                BackendEvent::RunDone {
                    exit_code: 0,
                    timed_out: false,
                    ..
                }
            )
        });
        assert!(exit_zero, "C run should exit with code 0: {events:?}");
    }

    #[test]
    fn test_cpp_multifile_compile_and_run() {
        let _guard = BACKEND_TEST_MUTEX.lock().unwrap();
        let (state, rx, temp_root) = make_isolated_backend("cpp_multi");

        let main_cpp = r#"
#include <iostream>
#include "math_helper.hpp"
int main() {
    std::cout << "MUL=" << multiply(6, 7) << std::endl;
    return 0;
}
"#;
        let helper_hpp = "#pragma once\nint multiply(int a, int b);\n";
        let helper_cpp = "int multiply(int a, int b) { return a * b; }\n";

        start_run(
            Arc::clone(&state),
            RunRequest {
                run_id: "r2".into(),
                active_file: "main.cpp".into(),
                language: "cpp".into(),
                files: vec![
                    SourceFilePayload {
                        name: "main.cpp".into(),
                        content: main_cpp.into(),
                    },
                    SourceFilePayload {
                        name: "math_helper.hpp".into(),
                        content: helper_hpp.into(),
                    },
                    SourceFilePayload {
                        name: "math_helper.cpp".into(),
                        content: helper_cpp.into(),
                    },
                ],
                stdin_text: String::new(),
                cli_args: String::new(),
                flags: "-Wall".into(),
                c_std: "c17".into(),
                cpp_std: "c++20".into(),
                static_link: true,
                syntax_only: false,
                multi_file: true,
                timeout_secs: 10,
            },
        );

        let events = collect_events_until(&rx, Duration::from_secs(20), |ev| {
            matches!(ev, BackendEvent::RunDone { .. })
        });
        let _ = fs::remove_dir_all(&temp_root);

        let stdout_all: String = events
            .iter()
            .filter_map(|ev| match ev {
                BackendEvent::RunStdout { chunk, .. } => Some(chunk.as_str()),
                _ => None,
            })
            .collect();
        assert!(
            stdout_all.contains("MUL=42"),
            "unexpected multi-file C++ stdout: {stdout_all:?}; events: {events:?}"
        );
    }

    #[test]
    fn test_diagnostic_parsing_extracts_errors_and_warnings() {
        let sample = "main.c:4:12: error: expected ';' before 'return'\nmain.c:2:9: warning: unused variable 'x' [-Wunused-variable]\n";
        let diags = parse_diagnostics(sample);
        assert_eq!(diags.len(), 2);
        assert_eq!(diags[0].file, "main.c");
        assert_eq!(diags[0].line, 4);
        assert_eq!(diags[0].col, 12);
        assert!(!diags[0].is_warning);
        assert!(diags[1].is_warning);
    }

    #[test]
    fn test_gdb_mi2_breakpoint_step_locals_eval_and_continue() {
        let _guard = BACKEND_TEST_MUTEX.lock().unwrap();
        let (state, rx, temp_root) = make_isolated_backend("gdb_dbg");

        let code = r#"#include <stdio.h>
int compute(int x) {
    int doubled = x * 2;
    return doubled + 3;
}
int main(void) {
    int a = 10;
    int b = compute(a);
    printf("RES=%d\n", b);
    return 0;
}
"#;
        start_debug(
            Arc::clone(&state),
            DebugStartRequest {
                run_id: "d1".into(),
                active_file: "dbg_main.c".into(),
                language: "c".into(),
                files: vec![SourceFilePayload {
                    name: "dbg_main.c".into(),
                    content: code.into(),
                }],
                cli_args: String::new(),
                flags: String::new(),
                c_std: "c17".into(),
                cpp_std: "c++20".into(),
                multi_file: false,
                breakpoints: vec![BreakpointPayload {
                    file: "dbg_main.c".into(),
                    line: 8,
                }],
            },
        );

        let initial_events = collect_events_until(&rx, Duration::from_secs(20), |ev| {
            matches!(ev, BackendEvent::DebugStopped { .. } | BackendEvent::CompileDone { success: false, .. })
        });

        let first_stop = initial_events.iter().find_map(|ev| match ev {
            BackendEvent::DebugStopped {
                exited,
                line,
                locals,
                frames,
                ..
            } => Some((*exited, *line, locals.clone(), frames.clone())),
            _ => None,
        });
        let Some((exited, line, locals, frames)) = first_stop else {
            let _ = fs::remove_dir_all(&temp_root);
            panic!("GDB did not emit DebugStopped: {initial_events:?}");
        };
        assert!(!exited, "expected breakpoint stop, not exit");
        assert_eq!(line, 8, "expected stop on line 8");
        assert!(
            locals.iter().any(|v| v.name == "a" && v.value == "10"),
            "expected local 'a' == 10, got {locals:?}"
        );
        assert!(
            frames.iter().any(|f| f.func == "main"),
            "expected frame 'main', got {frames:?}"
        );

        // Evaluate expression and step over line 8
        send_debug_command(&state, DebugCommand::Eval("a + 5".into()));
        let eval_events = collect_events_until(&rx, Duration::from_secs(10), |ev| {
            matches!(ev, BackendEvent::DebugEvalResult { .. })
        });
        let eval_val = eval_events.iter().find_map(|ev| match ev {
            BackendEvent::DebugEvalResult { value, .. } => Some(value.clone()),
            _ => None,
        });
        assert_eq!(eval_val.as_deref(), Some("15"));

        send_debug_command(&state, DebugCommand::Next);
        let step_events = collect_events_until(&rx, Duration::from_secs(10), |ev| {
            matches!(ev, BackendEvent::DebugStopped { .. })
        });
        let step_locals = step_events
            .iter()
            .find_map(|ev| match ev {
                BackendEvent::DebugStopped { locals, line, .. } => Some((*line, locals.clone())),
                _ => None,
            })
            .expect("expected DebugStopped after Next");
        assert_eq!(step_locals.0, 9);
        assert!(
            step_locals
                .1
                .iter()
                .any(|v| v.name == "b" && v.value == "23"),
            "expected local 'b' == 23 after step, got {:?}",
            step_locals.1
        );

        send_debug_command(&state, DebugCommand::Continue);
        let finish_events = collect_events_until(&rx, Duration::from_secs(10), |ev| {
            matches!(ev, BackendEvent::DebugDone { .. })
        });
        kill_active_process(&state);
        let _ = fs::remove_dir_all(&temp_root);

        assert!(
            finish_events
                .iter()
                .any(|ev| matches!(ev, BackendEvent::DebugDone { .. })),
            "expected DebugDone after Continue: {finish_events:?}"
        );
    }

    #[test]
    fn test_project_subfolders_create_rename_delete() {
        let _guard = BACKEND_TEST_MUTEX.lock().unwrap();
        let (state, _rx, temp_root) = make_isolated_backend("proj_tree");

        create_project_folder(&state, "utils/math");
        create_project_file(&state, "utils/math/vec.cpp", "int v = 1;\n");

        let list = list_project_files(&state.paths.projects_dir);
        assert!(
            list.iter().any(|e| e.is_dir && e.rel_path == "utils" && e.depth == 0),
            "expected root folder utils in {list:?}"
        );
        assert!(
            list.iter()
                .any(|e| e.is_dir && e.rel_path == "utils/math" && e.depth == 1),
            "expected nested folder utils/math in {list:?}"
        );
        let vec_entry = list
            .iter()
            .find(|e| !e.is_dir && e.rel_path == "utils/math/vec.cpp" && e.depth == 2)
            .expect("expected nested file utils/math/vec.cpp")
            .clone();

        rename_project_file(&state, &vec_entry.path, "vec2.cpp");
        let list2 = list_project_files(&state.paths.projects_dir);
        assert!(
            list2
                .iter()
                .any(|e| !e.is_dir && e.rel_path == "utils/math/vec2.cpp"),
            "expected renamed nested file in {list2:?}"
        );

        let utils_dir = list2
            .iter()
            .find(|e| e.is_dir && e.rel_path == "utils")
            .unwrap()
            .path
            .clone();
        delete_project_file(&state, &utils_dir);
        assert!(
            list_project_files(&state.paths.projects_dir).is_empty(),
            "deleting folder should remove tree cleanly"
        );
        let _ = fs::remove_dir_all(&temp_root);
    }
}
