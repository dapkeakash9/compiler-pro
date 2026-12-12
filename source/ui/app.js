(() => {
  const SAMPLES = [
    {
      label: "Hello, World! (C)",
      lang: "c",
      filename: "Main.c",
      code: `#include <stdio.h>

int main() {
    printf("Hello, World!\\n");
    return 0;
}`
    },
    {
      label: "Hello, World! (C++)",
      lang: "cpp",
      filename: "Main.cpp",
      code: `#include <iostream>

int main() {
    std::cout << "Hello, World!\\n";
    return 0;
}`
    }
  ];

  const DEFAULT_C_CODE = SAMPLES[0].code;
  const DEFAULT_CPP_CODE = SAMPLES[1].code;

  const C_CPP_HEADERS = [
    "stdio.h", "stdlib.h", "string.h", "math.h", "ctype.h", "stdbool.h",
    "stdint.h", "time.h", "limits.h", "errno.h", "assert.h",
    "iostream", "vector", "string", "algorithm", "numeric", "cmath",
    "map", "unordered_map", "set", "unordered_set", "queue", "stack",
    "deque", "utility", "iomanip", "fstream", "sstream", "memory", "functional"
  ];

  const C_CPP_WORDS = [
    "auto", "break", "case", "char", "const", "continue", "default", "do",
    "double", "else", "enum", "extern", "float", "for", "goto", "if",
    "inline", "int", "long", "register", "restrict", "return", "short",
    "signed", "sizeof", "static", "struct", "switch", "typedef", "union",
    "unsigned", "void", "volatile", "while", "bool", "true", "false",
    "nullptr", "class", "namespace", "using", "public", "private",
    "protected", "template", "typename", "virtual", "override", "new",
    "delete", "try", "catch", "throw", "constexpr", "noexcept",
    "printf", "scanf", "fprintf", "fscanf", "sprintf", "sscanf", "snprintf",
    "fgets", "puts", "putchar", "getchar", "fflush", "fopen", "fclose",
    "fread", "fwrite", "malloc", "calloc", "realloc", "free", "memcpy",
    "memset", "memmove", "strlen", "strcpy", "strncpy", "strcat", "strcmp",
    "strstr", "strchr", "atoi", "atof", "strtol", "qsort", "bsearch",
    "abs", "labs", "sqrt", "pow", "sin", "cos", "tan", "floor", "ceil",
    "std::cout", "std::cin", "std::cerr", "std::endl", "std::string",
    "std::vector", "std::map", "std::unordered_map", "std::set", "std::pair",
    "std::sort", "std::reverse", "std::min", "std::max", "std::swap",
    "std::getline", "std::accumulate", "std::make_pair", "std::unique_ptr",
    "push_back", "emplace_back", "pop_back", "size", "empty", "clear",
    "begin", "end", "find", "insert", "erase", "#include", "#define",
    "#ifndef", "#ifdef", "#endif", "#pragma once", "int main()", "int main(int argc, char *argv[])"
  ];

  const state = {
    tabs: [
      {
        id: "tab-1",
        name: "Main.c",
        lang: "c",
        content: DEFAULT_C_CODE,
        savedPath: null,
        dirty: false
      }
    ],
    activeTabId: "tab-1",
    theme: "light",
    settings: {
      cStd: "c17",
      cppStd: "c++20",
      flags: "-Wall -Wextra",
      fontSize: 14,
      tabSize: 4,
      staticLink: false,
      lowEndMode: true,
      highlightErrors: true,
      autocomplete: true,
      multiFile: false,
      timeoutSecs: 0,
      accentPalette: "blue",
      accentCustom: "#2563eb"
    },
    history: [],
    compilerInfo: null,
    activeRunId: null,
    running: false,
    debugging: false,
    debugLine: null, // { file, line }
    breakpoints: {}, // { [filename]: number[] }
    diagnostics: [], // { file, line, col, kind, message }
    openOutputTabs: ["io", "build", "debug"],
    activeOutputPanel: "console",
    drawerMode: null, // "files" | "history" | null
    splitPercent: 58,
    renameMode: null,
    pendingConfirm: null,
    pendingSaveQueue: null
  };

  let editor = null;
  let suppressChange = false;
  let saveStateTimer = null;
  let runCounter = 1;
  let currentConsoleStdout = "";
  let currentConsoleStderr = "";

  const $ = (id) => document.getElementById(id);

  function postBackend(type, payload = {}) {
    if (window.ipc && typeof window.ipc.postMessage === "function") {
      window.ipc.postMessage(JSON.stringify({ type, ...payload }));
    }
  }

  function detectLangFromFilename(name) {
    const lower = (name || "").toLowerCase();
    if (lower.endsWith(".cpp") || lower.endsWith(".cc") || lower.endsWith(".cxx") || lower.endsWith(".hpp") || lower.endsWith(".hh")) {
      return "cpp";
    }
    return "c";
  }

  function isHeaderFile(name) {
    const lower = (name || "").toLowerCase();
    return lower.endsWith(".h") || lower.endsWith(".hpp") || lower.endsWith(".hh");
  }

  function activeTab() {
    return state.tabs.find((t) => t.id === state.activeTabId) || state.tabs[0];
  }

  function scheduleSaveState() {
    clearTimeout(saveStateTimer);
    saveStateTimer = setTimeout(() => {
      const snapshot = {
        tabs: state.tabs,
        activeTabId: state.activeTabId,
        theme: state.theme,
        settings: state.settings,
        history: state.history.slice(0, 15).map((h) => ({
          ...h,
          stdout: (h.stdout || "").slice(0, 4000),
          stderr: (h.stderr || "").slice(0, 4000)
        })),
        breakpoints: state.breakpoints,
        openOutputTabs: state.openOutputTabs,
        splitPercent: state.splitPercent,
        stdinText: $("stdin-textarea").value,
        cliArgs: $("cli-args-input").value
      };
      postBackend("save_state", { state_json: JSON.stringify(snapshot) });
    }, 350);
  }

  const ACCENT_PALETTES = {
    blue:    { light: "#2563eb", lightHover: "#1d4ed8", brandLight: "#3b5bdb", dark: "#3b82f6", darkHover: "#2563eb", brandDark: "#60a5fa" },
    emerald: { light: "#059669", lightHover: "#047857", brandLight: "#059669", dark: "#10b981", darkHover: "#059669", brandDark: "#34d399" },
    violet:  { light: "#7c3aed", lightHover: "#6d28d9", brandLight: "#7c3aed", dark: "#8b5cf6", darkHover: "#7c3aed", brandDark: "#a78bfa" },
    rose:    { light: "#e11d48", lightHover: "#be123c", brandLight: "#e11d48", dark: "#f43f5e", darkHover: "#e11d48", brandDark: "#fb7185" },
    amber:   { light: "#d97706", lightHover: "#b45309", brandLight: "#d97706", dark: "#f59e0b", darkHover: "#d97706", brandDark: "#fbbf24" },
    teal:    { light: "#0d9488", lightHover: "#0f766e", brandLight: "#0d9488", dark: "#14b8a6", darkHover: "#0d9488", brandDark: "#2dd4bf" }
  };

  function applyAccentPalette() {
    const root = document.documentElement;
    const isDark = state.theme === "dark";
    const palKey = state.settings.accentPalette || "blue";

    if (palKey === "custom") {
      const hex = /^#[0-9a-fA-F]{6}$/.test(state.settings.accentCustom || "") ? state.settings.accentCustom : "#2563eb";
      root.style.setProperty("--blue", hex);
      root.style.setProperty("--blue-hover", `color-mix(in srgb, ${hex} 84%, #000000)`);
      root.style.setProperty("--brand", isDark ? `color-mix(in srgb, ${hex} 82%, #ffffff)` : hex);
    } else {
      const p = ACCENT_PALETTES[palKey] || ACCENT_PALETTES.blue;
      root.style.setProperty("--blue", isDark ? p.dark : p.light);
      root.style.setProperty("--blue-hover", isDark ? p.darkHover : p.lightHover);
      root.style.setProperty("--brand", isDark ? p.brandDark : p.brandLight);
    }
    syncPaletteUI();
  }

  function syncPaletteUI() {
    const palKey = state.settings.accentPalette || "blue";
    document.querySelectorAll("#set-palette-swatches .palette-swatch").forEach((btn) => {
      btn.classList.toggle("active", btn.dataset.palette === palKey);
    });
    if ($("set-accent-custom")) {
      const customHex = palKey === "custom"
        ? (state.settings.accentCustom || "#2563eb")
        : ((ACCENT_PALETTES[palKey] || ACCENT_PALETTES.blue).light);
      $("set-accent-custom").value = customHex;
    }
  }

  function applyTheme(theme) {
    state.theme = theme === "dark" ? "dark" : "light";
    document.documentElement.setAttribute("data-theme", state.theme);
    $("icon-sun").classList.toggle("hidden", state.theme === "dark");
    $("icon-moon").classList.toggle("hidden", state.theme === "light");
    $("status-theme-label").textContent = state.theme === "dark" ? "Dark ⇄" : "Light ⇄";
    applyAccentPalette();
  }

  function applyEditorSettings() {
    if (!editor) return;
    const cmEl = editor.getWrapperElement();
    cmEl.style.fontSize = `${state.settings.fontSize}px`;
    if ($("top-font-slider")) $("top-font-slider").value = String(state.settings.fontSize);
    if ($("top-font-value")) $("top-font-value").textContent = `${state.settings.fontSize}px`;
    editor.setOption("tabSize", Number(state.settings.tabSize));
    editor.setOption("indentUnit", Number(state.settings.tabSize));
    editor.refresh();
  }

  function updateFontSize(newSize) {
    const sz = Math.min(26, Math.max(11, Number(newSize) || 14));
    state.settings.fontSize = sz;
    applyEditorSettings();
    scheduleSaveState();
  }

  function updateLanguageUI(lang) {
    $("lang-label").textContent = lang === "cpp" ? "C++" : "C";
    const std = lang === "cpp" ? state.settings.cppStd.toUpperCase() : state.settings.cStd.toUpperCase();
    const ver = state.compilerInfo ? state.compilerInfo.gcc_short : "GCC Portable";
    const mf = state.settings.multiFile ? " · Multi-file" : "";
    $("status-compiler").textContent = `${lang === "cpp" ? "G++" : "GCC"} (${std})${mf} · ${ver}`;
  }

  // --- Error & Warning Line Highlighting ---
  function parseDiagnostics(rawText) {
    const list = [];
    if (!rawText) return list;
    const lines = rawText.split(/\r?\n/);
    const re = /^([^\r\n:]+):(\d+):(\d+):\s*(fatal error|error|warning):\s*(.+)$/i;
    for (const ln of lines) {
      const m = ln.match(re);
      if (m) {
        const fileBase = m[1].split(/[\\/]/).pop();
        list.push({
          file: fileBase,
          line: Math.max(1, parseInt(m[2], 10)),
          col: Math.max(1, parseInt(m[3], 10)),
          kind: m[4].toLowerCase().includes("warning") ? "warning" : "error",
          message: m[5].trim()
        });
      }
    }
    return list;
  }

  function clearDiagnosticMarkers() {
    if (!editor) return;
    editor.clearGutter("err-gutter");
    const count = editor.lineCount();
    for (let i = 0; i < count; i++) {
      editor.removeLineClass(i, "background", "cm-error-line");
      editor.removeLineClass(i, "background", "cm-warn-line");
    }
  }

  function applyDiagnosticMarkers() {
    if (!editor) return;
    clearDiagnosticMarkers();
    if (!state.settings.highlightErrors || state.diagnostics.length === 0) return;

    const tab = activeTab();
    if (!tab) return;
    const tabLower = tab.name.toLowerCase();
    const byLine = new Map();

    for (const d of state.diagnostics) {
      if (d.file.toLowerCase() !== tabLower) continue;
      const lineIdx = d.line - 1;
      if (lineIdx < 0 || lineIdx >= editor.lineCount()) continue;
      const prev = byLine.get(lineIdx);
      if (!prev || (prev.kind === "warning" && d.kind === "error")) {
        byLine.set(lineIdx, d);
      }
    }

    byLine.forEach((d, lineIdx) => {
      editor.addLineClass(lineIdx, "background", d.kind === "error" ? "cm-error-line" : "cm-warn-line");
      const marker = document.createElement("div");
      marker.className = d.kind === "error" ? "gutter-dot-err" : "gutter-dot-warn";
      marker.textContent = d.kind === "error" ? "●" : "▲";
      marker.title = `${d.kind.toUpperCase()} (Ln ${d.line}, Col ${d.col}): ${d.message}`;
      editor.setGutterMarker(lineIdx, "err-gutter", marker);
    });
  }

  // --- Breakpoints & Debug Line Markers ---
  function getBreakpointsForFile(filename) {
    const key = (filename || "").toLowerCase();
    return state.breakpoints[key] || [];
  }

  function toggleBreakpoint(lineOneBased) {
    const tab = activeTab();
    if (!tab) return;
    const key = tab.name.toLowerCase();
    const list = state.breakpoints[key] ? [...state.breakpoints[key]] : [];
    const idx = list.indexOf(lineOneBased);
    let enabled = false;
    if (idx >= 0) {
      list.splice(idx, 1);
    } else {
      list.push(lineOneBased);
      list.sort((a, b) => a - b);
      enabled = true;
    }
    state.breakpoints[key] = list;
    renderBreakpoints();
    scheduleSaveState();

    if (state.debugging && enabled) {
      postBackend("debug_cmd", { cmd: "toggle_bp", file: tab.name, line: lineOneBased, enabled: true });
    }
  }

  function renderBreakpoints() {
    if (!editor) return;
    editor.clearGutter("bp-gutter");
    const tab = activeTab();
    if (!tab) return;
    const bps = getBreakpointsForFile(tab.name);
    for (const ln of bps) {
      const idx = ln - 1;
      if (idx >= 0 && idx < editor.lineCount()) {
        const dot = document.createElement("div");
        dot.className = "gutter-dot-bp";
        dot.textContent = "●";
        dot.title = `Breakpoint at line ${ln} (click to remove)`;
        editor.setGutterMarker(idx, "bp-gutter", dot);
      }
    }
  }

  function applyDebugLineMarker() {
    if (!editor) return;
    const count = editor.lineCount();
    for (let i = 0; i < count; i++) {
      editor.removeLineClass(i, "background", "cm-debug-line");
    }
    if (!state.debugging || !state.debugLine) return;
    const tab = activeTab();
    if (!tab) return;
    const dbgFile = (state.debugLine.file || "").split(/[\\/]/).pop().toLowerCase();
    if (dbgFile && dbgFile !== tab.name.toLowerCase()) return;
    const idx = (state.debugLine.line || 0) - 1;
    if (idx >= 0 && idx < count) {
      editor.addLineClass(idx, "background", "cm-debug-line");
      editor.scrollIntoView({ line: idx, ch: 0 }, 100);
    }
  }

  // --- Tabs ---
  function renderTabs() {
    const container = $("tabs-list");
    container.innerHTML = "";
    state.tabs.forEach((tab) => {
      const el = document.createElement("div");
      el.className = "editor-tab" + (tab.id === state.activeTabId ? " active" : "");
      el.title = tab.savedPath || tab.name;

      const tag = document.createElement("span");
      const isHdr = isHeaderFile(tab.name);
      tag.className = "tab-lang-tag " + (isHdr ? "tag-h" : tab.lang === "cpp" ? "tag-cpp" : "tag-c");
      tag.textContent = isHdr ? "H" : tab.lang === "cpp" ? "C++" : "C";

      const title = document.createElement("span");
      title.textContent = tab.name;

      el.appendChild(tag);
      el.appendChild(title);

      if (tab.dirty) {
        const dot = document.createElement("span");
        dot.className = "tab-dirty";
        dot.title = "Unsaved changes";
        el.appendChild(dot);
      }

      if (state.tabs.length > 1) {
        const closeBtn = document.createElement("button");
        closeBtn.className = "tab-close";
        closeBtn.textContent = "×";
        closeBtn.title = "Close tab";
        closeBtn.addEventListener("click", (e) => {
          e.stopPropagation();
          requestCloseTab(tab.id);
        });
        el.appendChild(closeBtn);
      }

      el.addEventListener("click", () => switchTab(tab.id));
      el.addEventListener("dblclick", (e) => {
        e.stopPropagation();
        openRenameModal("rename-tab", tab.name, tab.id);
      });

      container.appendChild(el);
    });
  }

  function switchTab(tabId) {
    const current = activeTab();
    if (current && editor) {
      current.content = editor.getValue();
    }
    state.activeTabId = tabId;
    const next = activeTab();
    if (!next) return;

    suppressChange = true;
    editor.setValue(next.content);
    editor.setOption("mode", next.lang === "cpp" ? "text/x-c++src" : "text/x-csrc");
    suppressChange = false;
    editor.clearHistory();
    editor.focus();

    updateLanguageUI(next.lang);
    renderTabs();
    renderBreakpoints();
    applyDiagnosticMarkers();
    applyDebugLineMarker();
    updateCursorStatus();
    scheduleSaveState();
  }

  function performCloseTab(tabId) {
    if (state.tabs.length <= 1) return;
    const idx = state.tabs.findIndex((t) => t.id === tabId);
    if (idx === -1) return;
    state.tabs.splice(idx, 1);
    if (state.activeTabId === tabId) {
      const fallback = state.tabs[Math.max(0, idx - 1)];
      state.activeTabId = fallback.id;
      suppressChange = true;
      editor.setValue(fallback.content);
      editor.setOption("mode", fallback.lang === "cpp" ? "text/x-c++src" : "text/x-csrc");
      suppressChange = false;
      updateLanguageUI(fallback.lang);
    }
    renderTabs();
    renderBreakpoints();
    applyDiagnosticMarkers();
    applyDebugLineMarker();
    scheduleSaveState();
  }

  function requestCloseTab(tabId) {
    if (state.tabs.length <= 1) return;
    const tab = state.tabs.find((t) => t.id === tabId);
    if (!tab) return;
    if (!tab.dirty) {
      performCloseTab(tabId);
      return;
    }
    openConfirmModal(
      `Save changes to "${tab.name}" before closing?`,
      () => {
        saveSpecificTab(tab, false, () => performCloseTab(tabId));
      },
      () => performCloseTab(tabId)
    );
  }

  function createNewTab(name, content, savedPath = null, markDirty = false) {
    const cleanName = name.trim();
    if (!cleanName) return;
    const existing = state.tabs.find((t) => {
      if (savedPath && t.savedPath) return t.savedPath.toLowerCase() === savedPath.toLowerCase();
      return t.name.toLowerCase() === cleanName.toLowerCase() && !t.savedPath && !savedPath;
    });
    if (existing) {
      if (content !== undefined && savedPath) {
        existing.content = content;
        existing.dirty = false;
      }
      switchTab(existing.id);
      return;
    }

    const lang = detectLangFromFilename(cleanName);
    const defaultBody = lang === "cpp" ? DEFAULT_CPP_CODE : DEFAULT_C_CODE;
    const tab = {
      id: "tab-" + Date.now() + "-" + Math.floor(Math.random() * 1000),
      name: cleanName,
      lang,
      content: content !== undefined ? content : isHeaderFile(cleanName) ? `#pragma once\n` : defaultBody,
      savedPath,
      dirty: savedPath ? false : !!markDirty
    };
    state.tabs.push(tab);
    switchTab(tab.id);
  }

  function switchLanguage(newLang) {
    const tab = activeTab();
    if (!tab) return;
    if (tab.lang === newLang) return;

    tab.lang = newLang;
    const wasDefaultC = tab.content.trim() === DEFAULT_C_CODE.trim();
    const wasDefaultCpp = tab.content.trim() === DEFAULT_CPP_CODE.trim();

    if (!tab.savedPath) {
      const stem = tab.name.replace(/\.(c|cpp|cc|cxx)$/i, "");
      tab.name = `${stem}.${newLang === "cpp" ? "cpp" : "c"}`;
    }
    if (wasDefaultC && newLang === "cpp") {
      tab.content = DEFAULT_CPP_CODE;
      suppressChange = true;
      editor.setValue(tab.content);
      suppressChange = false;
    } else if (wasDefaultCpp && newLang === "c") {
      tab.content = DEFAULT_C_CODE;
      suppressChange = true;
      editor.setValue(tab.content);
      suppressChange = false;
    }

    editor.setOption("mode", newLang === "cpp" ? "text/x-c++src" : "text/x-csrc");
    updateLanguageUI(newLang);
    renderTabs();
    renderBreakpoints();
    applyDiagnosticMarkers();
    scheduleSaveState();
  }

  // --- C/C++ Offline Autocomplete ---
  function registerCCppHintHelper() {
    if (!window.CodeMirror || typeof CodeMirror.registerHelper !== "function") return;
    CodeMirror.registerHelper("hint", "clike", (cm) => {
      const cur = cm.getCursor();
      const lineText = cm.getLine(cur.line);
      const before = lineText.slice(0, cur.ch);

      // Header completion after #include <
      const incMatch = before.match(/#\s*include\s*<([a-zA-Z0-9_.]*)$/);
      if (incMatch) {
        const prefix = incMatch[1].toLowerCase();
        const from = CodeMirror.Pos(cur.line, cur.ch - incMatch[1].length);
        const list = C_CPP_HEADERS.filter((h) => h.toLowerCase().startsWith(prefix)).map((h) => ({
          text: h + ">",
          displayText: h
        }));
        return { list, from, to: cur };
      }

      const wordMatch = before.match(/([a-zA-Z_#][a-zA-Z0-9_:]*)$/);
      const prefix = wordMatch ? wordMatch[1] : "";
      const from = CodeMirror.Pos(cur.line, cur.ch - prefix.length);

      // Collect identifiers from active editor buffer
      const docWords = new Set();
      const text = cm.getValue();
      const idMatches = text.match(/\b[a-zA-Z_][a-zA-Z0-9_]{2,}\b/g);
      if (idMatches) {
        for (const w of idMatches) {
          if (w !== prefix) docWords.add(w);
        }
      }

      const pool = Array.from(new Set([...docWords, ...C_CPP_WORDS]));
      const lowPrefix = prefix.toLowerCase();
      const filtered = pool
        .filter((item) => {
          if (!lowPrefix) return true;
          return item.toLowerCase().startsWith(lowPrefix) || item.toLowerCase().includes(lowPrefix);
        })
        .sort((a, b) => {
          const aStarts = a.toLowerCase().startsWith(lowPrefix) ? 0 : 1;
          const bStarts = b.toLowerCase().startsWith(lowPrefix) ? 0 : 1;
          if (aStarts !== bStarts) return aStarts - bStarts;
          return a.localeCompare(b);
        })
        .slice(0, 30);

      return { list: filtered, from, to: cur };
    });
  }

  // --- C/C++ Auto-Formatter (Shift+Alt+F) ---
  function formatCCppCode(code, indentWidth) {
    const unit = " ".repeat(indentWidth);
    const lines = code.replace(/\r\n/g, "\n").split("\n");
    const out = [];
    let indent = 0;
    let inBlockComment = false;

    for (let raw of lines) {
      const trimmed = raw.trim();
      if (!trimmed) {
        out.push("");
        continue;
      }

      if (inBlockComment) {
        out.push(unit.repeat(indent) + trimmed);
        if (trimmed.includes("*/")) inBlockComment = false;
        continue;
      }

      if (trimmed.startsWith("#")) {
        out.push(trimmed);
        continue;
      }

      // Count leading closing braces
      let leadingClose = 0;
      for (const ch of trimmed) {
        if (ch === "}") leadingClose++;
        else break;
      }
      indent = Math.max(0, indent - leadingClose);

      const isCaseOrAccess = /^(case\b.*:|default\s*:|public\s*:|private\s*:|protected\s*:)/.test(trimmed);
      const effectiveIndent = isCaseOrAccess ? Math.max(0, indent - 1) : indent;
      out.push(unit.repeat(effectiveIndent) + trimmed);

      // Scan braces outside strings/comments
      let openBraces = 0;
      let closeBraces = 0;
      let inStr = false;
      let strCh = "";
      let esc = false;

      for (let i = 0; i < trimmed.length; i++) {
        const ch = trimmed[i];
        const nxt = trimmed[i + 1];
        if (inStr) {
          if (esc) { esc = false; continue; }
          if (ch === "\\") { esc = true; continue; }
          if (ch === strCh) inStr = false;
          continue;
        }
        if (ch === "/" && nxt === "/") break;
        if (ch === "/" && nxt === "*") {
          inBlockComment = true;
          i++;
          continue;
        }
        if (ch === '"' || ch === "'") {
          inStr = true;
          strCh = ch;
          continue;
        }
        if (ch === "{") openBraces++;
        else if (ch === "}") closeBraces++;
      }

      const netAfterLeading = openBraces - Math.max(0, closeBraces - leadingClose);
      indent = Math.max(0, indent + netAfterLeading);
    }

    return out.join("\n").replace(/\n{3,}/g, "\n\n");
  }

  function formatActiveEditor() {
    if (!editor) return;
    const cur = editor.getCursor();
    const scroll = editor.getScrollInfo();
    const formatted = formatCCppCode(editor.getValue(), Number(state.settings.tabSize) || 4);
    if (formatted !== editor.getValue()) {
      editor.operation(() => {
        editor.setValue(formatted);
        editor.setCursor({ line: Math.min(cur.line, editor.lineCount() - 1), ch: cur.ch });
      });
      editor.scrollTo(scroll.left, scroll.top);
      setStatus("ready", "Code formatted");
    }
  }

  // --- Status & Run / Debug State ---
  function setStatus(kind, text) {
    const el = $("status-state");
    el.className = "status-item " + (
      kind === "compiling" ? "status-compiling" :
      kind === "error" ? "status-error" : "status-ready"
    );
    $("status-text").textContent = text;
  }

  function setRunButtonState(running) {
    state.running = running;
    const btn = $("btn-run");
    btn.classList.toggle("running", running);
    $("run-label").textContent = running ? "Stop" : "Run";
    $("run-icon-play").classList.toggle("hidden", running);
    $("run-icon-stop").classList.toggle("hidden", !running);
    $("interactive-stdin-bar").classList.toggle("hidden", !running);
    if (running) {
      $("interactive-stdin-input").value = "";
    }
  }

  function setDebugUIState(active, paused = false) {
    state.debugging = active;
    $("dbg-start").disabled = active;
    $("dbg-continue").disabled = !active || !paused;
    $("dbg-next").disabled = !active || !paused;
    $("dbg-step").disabled = !active || !paused;
    $("dbg-finish").disabled = !active || !paused;
    $("dbg-stop").disabled = !active;
    $("dbg-eval-input").disabled = !active || !paused;
    $("dbg-eval-btn").disabled = !active || !paused;
    if (!active) {
      state.debugLine = null;
      applyDebugLineMarker();
    }
  }

  function renderOutputTabs() {
    ["io", "build", "debug"].forEach((panel) => {
      const isOpen = state.openOutputTabs.includes(panel);
      const tabBtn = document.querySelector(`.output-tab[data-panel="${panel}"]`);
      if (tabBtn) tabBtn.classList.toggle("hidden", !isOpen);
      const chk = document.querySelector(`[data-check-panel="${panel}"]`);
      if (chk) chk.textContent = isOpen ? "✓" : "";
    });
  }

  function closeOutputTab(panel) {
    if (panel === "console") return;
    state.openOutputTabs = state.openOutputTabs.filter((p) => p !== panel);
    if (state.activeOutputPanel === panel) {
      switchOutputPanel("console");
    }
    renderOutputTabs();
    scheduleSaveState();
  }

  function switchOutputPanel(panel) {
    if (panel !== "console" && !state.openOutputTabs.includes(panel)) {
      state.openOutputTabs.push(panel);
      renderOutputTabs();
    }
    state.activeOutputPanel = panel;
    document.querySelectorAll(".output-tab").forEach((b) => {
      b.classList.toggle("active", b.dataset.panel === panel);
    });
    document.querySelectorAll(".output-panel").forEach((p) => {
      p.classList.toggle("active", p.id === `panel-${panel}`);
    });
  }

  function escapeHtml(str) {
    return String(str)
      .replace(/&/g, "&amp;")
      .replace(/</g, "&lt;")
      .replace(/>/g, "&gt;");
  }

  function linkifyDiagnostics(text) {
    const escaped = escapeHtml(text);
    return escaped.replace(/([^\s:<>"]+\.(?:c|cpp|cc|cxx|h|hpp)):(\d+):(\d+):/gi, (m, file, line, col) => {
      return `<span class="diag-link" data-file="${escapeHtml(file)}" data-line="${line}" data-col="${col}">${m}</span>`;
    });
  }

  function renderConsole() {
    const el = $("console-output");
    if (!currentConsoleStdout && !currentConsoleStderr) {
      el.innerHTML = `<div class="console-placeholder">${state.running ? "Running..." : "Program finished with no output."}</div>`;
      return;
    }
    let html = "";
    if (currentConsoleStdout) {
      html += `<span class="console-stdout">${escapeHtml(currentConsoleStdout)}</span>`;
    }
    if (currentConsoleStderr) {
      html += `<span class="console-stderr">${linkifyDiagnostics(currentConsoleStderr)}</span>`;
    }
    el.innerHTML = html;
    el.scrollTop = el.scrollHeight;
  }

  function jumpToLocation(fileHint, line, col) {
    const base = fileHint.split(/[\\/]/).pop().toLowerCase();
    const target = state.tabs.find((t) => t.name.toLowerCase() === base);
    if (target && target.id !== state.activeTabId) {
      switchTab(target.id);
    }
    const ln = Math.max(0, Number(line) - 1);
    const ch = Math.max(0, Number(col) - 1);
    editor.focus();
    editor.setCursor({ line: ln, ch });
    editor.scrollIntoView({ line: ln, ch }, 100);
  }

  function runCode(syntaxOnly = false) {
    if (state.running && !syntaxOnly) {
      postBackend("stop_run", { run_id: state.activeRunId });
      return;
    }

    const tab = activeTab();
    if (!tab) return;
    tab.content = editor.getValue();

    if (isHeaderFile(tab.name) && !state.settings.multiFile) {
      currentConsoleStdout = "";
      currentConsoleStderr = "Cannot run a header file directly. Switch to a .c or .cpp source tab.\n";
      renderConsole();
      switchOutputPanel("console");
      return;
    }

    state.diagnostics = [];
    applyDiagnosticMarkers();

    const runId = "run-" + (++runCounter);
    state.activeRunId = runId;
    currentConsoleStdout = "";
    currentConsoleStderr = "";
    $("console-output").innerHTML = `<div class="console-placeholder">Compiling ${escapeHtml(tab.name)}...</div>`;
    $("exec-time").textContent = "";
    const badge = $("exec-badge");
    badge.className = "exec-badge spin";
    badge.textContent = "⋯";
    badge.classList.remove("hidden");

    setStatus("compiling", syntaxOnly ? "Checking syntax..." : "Compiling...");
    if (!syntaxOnly) setRunButtonState(true);
    switchOutputPanel("console");

    postBackend("run", {
      run_id: runId,
      active_file: tab.name,
      language: tab.lang,
      files: state.tabs.map((t) => ({ name: t.name, content: t.content })),
      stdin_text: $("stdin-textarea").value,
      cli_args: $("cli-args-input").value,
      flags: state.settings.flags,
      c_std: state.settings.cStd,
      cpp_std: state.settings.cppStd,
      static_link: !!state.settings.staticLink,
      syntax_only: !!syntaxOnly,
      multi_file: !!state.settings.multiFile,
      timeout_secs: Number(state.settings.timeoutSecs) || 0
    });
  }

  function startDebug() {
    if (state.debugging || state.running) return;
    const tab = activeTab();
    if (!tab) return;
    tab.content = editor.getValue();

    if (isHeaderFile(tab.name) && !state.settings.multiFile) {
      switchOutputPanel("debug");
      $("dbg-status-banner").textContent = "Switch to a .c or .cpp source tab to debug.";
      return;
    }

    state.diagnostics = [];
    applyDiagnosticMarkers();

    const runId = "dbg-" + (++runCounter);
    state.activeRunId = runId;
    currentConsoleStdout = "";
    currentConsoleStderr = "";
    $("console-output").innerHTML = `<div class="console-placeholder">Starting GDB debug session...</div>`;
    $("dbg-locals").innerHTML = `<div class="console-placeholder">Compiling with -g -O0...</div>`;
    $("dbg-stack").innerHTML = `<div class="console-placeholder">Waiting...</div>`;
    $("dbg-eval-out").classList.add("hidden");
    $("dbg-status-banner").textContent = "Compiling with debug symbols (-g -O0)...";
    setDebugUIState(true, false);
    setStatus("compiling", "Debugging...");
    switchOutputPanel("debug");

    const bps = [];
    Object.entries(state.breakpoints).forEach(([fileLower, lines]) => {
      const matchedTab = state.tabs.find((t) => t.name.toLowerCase() === fileLower);
      const fname = matchedTab ? matchedTab.name : fileLower;
      lines.forEach((ln) => bps.push({ file: fname, line: ln }));
    });

    postBackend("debug_start", {
      run_id: runId,
      active_file: tab.name,
      language: tab.lang,
      files: state.tabs.map((t) => ({ name: t.name, content: t.content })),
      cli_args: $("cli-args-input").value,
      flags: state.settings.flags,
      c_std: state.settings.cStd,
      cpp_std: state.settings.cppStd,
      multi_file: !!state.settings.multiFile,
      breakpoints: bps
    });
  }

  function updateCursorStatus() {
    if (!editor) return;
    const pos = editor.getCursor();
    $("status-cursor").textContent = `Ln ${pos.line + 1}, Col ${pos.ch + 1}`;
  }

  function toggleDrawer(mode) {
    if (state.drawerMode === mode) {
      state.drawerMode = null;
    } else {
      state.drawerMode = mode;
    }

    $("act-files").classList.toggle("active", state.drawerMode === "files");
    $("act-history").classList.toggle("active", state.drawerMode === "history");
    $("side-drawer").classList.toggle("hidden", state.drawerMode === null);
    $("drawer-files").classList.toggle("hidden", state.drawerMode !== "files");
    $("drawer-history").classList.toggle("hidden", state.drawerMode !== "history");

    if (state.drawerMode === "files") {
      postBackend("list_projects");
    } else if (state.drawerMode === "history") {
      renderHistory();
    }
    setTimeout(() => editor && editor.refresh(), 50);
  }

  function renderProjectFiles(files) {
    const list = $("project-files-list");
    list.innerHTML = "";
    if (!files || files.length === 0) {
      list.innerHTML = `<div class="drawer-empty">No saved files in projects/ yet.<br/>Click Save or + to create one.</div>`;
      return;
    }
    files.forEach((f) => {
      const item = document.createElement("div");
      item.className = "drawer-item";
      const lang = detectLangFromFilename(f.name);
      const badgeCls = isHeaderFile(f.name) ? "badge-h" : lang === "cpp" ? "badge-cpp" : "badge-c";
      const badgeTxt = isHeaderFile(f.name) ? "H" : lang === "cpp" ? "C++" : "C";

      const left = document.createElement("span");
      left.className = "drawer-item-name";
      left.innerHTML = `<span class="lang-badge ${badgeCls}">${badgeTxt}</span><span>${escapeHtml(f.name)}</span>`;

      const acts = document.createElement("span");
      acts.className = "drawer-item-actions";

      const renBtn = document.createElement("button");
      renBtn.className = "drawer-act-btn";
      renBtn.title = "Rename file";
      renBtn.textContent = "✎";
      renBtn.addEventListener("click", (e) => {
        e.stopPropagation();
        openRenameModal("rename-project-file", f.name, null, f.path);
      });

      const delBtn = document.createElement("button");
      delBtn.className = "drawer-act-btn del";
      delBtn.title = "Delete file";
      delBtn.textContent = "🗑";
      delBtn.addEventListener("click", (e) => {
        e.stopPropagation();
        postBackend("delete_project_file", { path: f.path });
      });

      acts.appendChild(renBtn);
      acts.appendChild(delBtn);
      item.appendChild(left);
      item.appendChild(acts);

      item.addEventListener("click", () => {
        postBackend("read_local_file", { path: f.path });
      });
      list.appendChild(item);
    });
  }

  function renderHistory() {
    const list = $("history-list");
    list.innerHTML = "";
    if (state.history.length === 0) {
      list.innerHTML = `<div class="drawer-empty">No runs yet.</div>`;
      return;
    }
    state.history.forEach((h) => {
      const item = document.createElement("div");
      item.className = "drawer-item";
      item.innerHTML = `
        <span class="drawer-item-name">
          <span style="color:${h.ok ? "var(--ok)" : "var(--danger)"};font-weight:700;">${h.ok ? "✓" : "✕"}</span>
          <span>${escapeHtml(h.file)}</span>
        </span>
        <span style="font-size:11px;color:var(--text-subtle);">${h.ms} ms</span>
      `;
      item.title = `${h.time} · ${h.ok ? "Success" : "Failed"} (${h.ms} ms)`;
      item.addEventListener("click", () => {
        currentConsoleStdout = h.stdout || "";
        currentConsoleStderr = h.stderr || "";
        renderConsole();
        $("exec-time").textContent = `${h.ms} ms`;
        const badge = $("exec-badge");
        badge.className = "exec-badge " + (h.ok ? "ok" : "err");
        badge.textContent = h.ok ? "✓" : "✕";
        badge.classList.remove("hidden");
        switchOutputPanel("console");
      });
      list.appendChild(item);
    });
  }

  function openRenameModal(mode, initialValue, tabId = null, filePath = null) {
    state.renameMode = { mode, tabId, filePath };
    $("rename-title").textContent =
      mode === "rename-tab" ? "Rename Tab" :
      mode === "rename-project-file" ? "Rename Project File" :
      mode === "new-project-file" ? "Create File in Projects Folder" : "New File Tab";
    $("rename-input").value = initialValue || "";
    $("modal-rename").classList.remove("hidden");
    setTimeout(() => {
      $("rename-input").focus();
      $("rename-input").select();
    }, 30);
  }

  function confirmRenameModal() {
    const val = $("rename-input").value.trim();
    if (!val || !state.renameMode) return;
    const { mode, tabId, filePath } = state.renameMode;
    $("modal-rename").classList.add("hidden");

    if (mode === "new-tab") {
      createNewTab(val);
    } else if (mode === "rename-tab") {
      const t = state.tabs.find((x) => x.id === tabId);
      if (t) {
        t.name = val;
        t.lang = detectLangFromFilename(val);
        t.savedPath = null;
        if (t.id === state.activeTabId) {
          editor.setOption("mode", t.lang === "cpp" ? "text/x-c++src" : "text/x-csrc");
          updateLanguageUI(t.lang);
        }
        renderTabs();
        renderOutputTabs();
        renderBreakpoints();
        applyDiagnosticMarkers();
        scheduleSaveState();
      }
    } else if (mode === "new-project-file") {
      const lang = detectLangFromFilename(val);
      const body = isHeaderFile(val) ? "#pragma once\n" : (lang === "cpp" ? DEFAULT_CPP_CODE : DEFAULT_C_CODE);
      postBackend("create_project_file", { name: val, content: body });
    } else if (mode === "rename-project-file" && filePath) {
      postBackend("rename_project_file", { old_path: filePath, new_name: val });
    }
  }

  function openConfirmModal(message, onSave, onDiscard) {
    state.pendingConfirm = { onSave, onDiscard };
    $("confirm-message").textContent = message;
    $("modal-confirm").classList.remove("hidden");
  }

  function closeConfirmModal() {
    state.pendingConfirm = null;
    $("modal-confirm").classList.add("hidden");
  }

  function closeAllDropdowns() {
    document.querySelectorAll(".dropdown-menu").forEach((m) => m.classList.add("hidden"));
  }

  function saveSpecificTab(tab, forceSaveAs, onDone = null) {
    if (!tab) return;
    if (tab.id === state.activeTabId && editor) {
      tab.content = editor.getValue();
    }
    state.pendingSaveQueue = onDone ? { tabId: tab.id, callback: onDone } : null;
    if (forceSaveAs || !tab.savedPath) {
      postBackend("save_file_as", { tab_id: tab.id, default_name: tab.name, content: tab.content });
    } else {
      postBackend("save_file", { tab_id: tab.id, path: tab.savedPath, content: tab.content, default_name: tab.name });
    }
  }

  function saveActiveFile(forceSaveAs = false) {
    saveSpecificTab(activeTab(), forceSaveAs, null);
  }

  function handleAppCloseRequest() {
    const dirtyTabs = state.tabs.filter((t) => t.dirty);
    if (dirtyTabs.length === 0) {
      postBackend("window_action", { action: "force_close" });
      return;
    }
    const names = dirtyTabs.map((t) => t.name).join(", ");
    openConfirmModal(
      `You have unsaved changes in: ${names}. Save before exiting?`,
      () => {
        const saveNext = (idx) => {
          if (idx >= dirtyTabs.length) {
            postBackend("window_action", { action: "force_close" });
            return;
          }
          saveSpecificTab(dirtyTabs[idx], false, () => saveNext(idx + 1));
        };
        saveNext(0);
      },
      () => {
        postBackend("window_action", { action: "force_close" });
      }
    );
  }

  function initEditor() {
    registerCCppHintHelper();

    editor = CodeMirror($("editor-host"), {
      value: activeTab().content,
      mode: activeTab().lang === "cpp" ? "text/x-c++src" : "text/x-csrc",
      lineNumbers: true,
      gutters: ["bp-gutter", "CodeMirror-linenumbers", "err-gutter"],
      matchBrackets: true,
      autoCloseBrackets: true,
      styleActiveLine: true,
      indentUnit: state.settings.tabSize,
      tabSize: state.settings.tabSize,
      indentWithTabs: false,
      extraKeys: {
        Tab: (cm) => {
          if (cm.somethingSelected()) cm.indentSelection("add");
          else cm.replaceSelection(" ".repeat(cm.getOption("indentUnit")), "end");
        },
        "Shift-Tab": "indentLess",
        "Alt-Up": () => moveEditorLines(-1),
        "Alt-Down": () => moveEditorLines(1),
        "Shift-Alt-Up": () => duplicateEditorLines(-1),
        "Shift-Alt-Down": () => duplicateEditorLines(1),
        "Ctrl-Shift-K": () => deleteEditorLines(),
        "Ctrl-Space": "autocomplete",
        "Ctrl-/": "toggleComment",
        "Shift-Alt-F": () => formatActiveEditor(),
        "Ctrl-Enter": () => runCode(false),
        "F2": () => openRenameModal("rename-tab", activeTab().name, activeTab().id),
        "F5": () => runCode(false),
        "Shift-F5": () => forceStopExecution(),
        "F6": () => startDebug(),
        "F7": () => runCode(true),
        "F9": () => toggleBreakpoint(editor.getCursor().line + 1),
        "Ctrl-S": () => saveActiveFile(false),
        "Ctrl-Shift-S": () => saveActiveFile(true),
        "Ctrl-O": () => postBackend("open_file"),
        "Ctrl-F": () => openFindBar(false),
        "Ctrl-H": () => openFindBar(true),
        "Ctrl-G": () => openGoToLineModal()
      }
    });

    editor.on("gutterClick", (_cm, line, gutter) => {
      if (gutter === "CodeMirror-linenumbers" || gutter === "bp-gutter") {
        toggleBreakpoint(line + 1);
      }
    });

    editor.on("inputRead", (cm, change) => {
      if (!state.settings.autocomplete || !change.text || change.origin !== "+input") return;
      const ch = change.text[0];
      if (!ch) return;
      const cur = cm.getCursor();
      const lineBefore = cm.getLine(cur.line).slice(0, cur.ch);
      if (/#\s*include\s*<[a-zA-Z0-9_.]*$/.test(lineBefore) || /[a-zA-Z_][a-zA-Z0-9_:]{1,}$/.test(lineBefore)) {
        cm.showHint({ completeSingle: false });
      }
    });

    editor.on("change", () => {
      if (suppressChange) return;
      const tab = activeTab();
      if (tab) {
        tab.content = editor.getValue();
        tab.dirty = true;
        renderTabs();
        scheduleSaveState();
      }
    });

    editor.on("cursorActivity", updateCursorStatus);

    // Ctrl + Mouse Wheel zoom synced with top-bar slider
    $("editor-host").addEventListener("wheel", (e) => {
      if (!e.ctrlKey) return;
      e.preventDefault();
      const delta = e.deltaY < 0 ? 1 : -1;
      updateFontSize(state.settings.fontSize + delta);
    }, { passive: false });

    applyEditorSettings();
  }

  function moveEditorLines(dir) {
    if (!editor) return;
    const from = editor.getCursor("from");
    const to = editor.getCursor("to");
    const startLine = from.line;
    const endLine = (to.line > from.line && to.ch === 0) ? to.line - 1 : to.line;
    const total = editor.lineCount();
    if (dir < 0 && startLine === 0) return;
    if (dir > 0 && endLine >= total - 1) return;

    editor.operation(() => {
      if (dir < 0) {
        const swapText = editor.getLine(startLine - 1);
        const block = [];
        for (let i = startLine; i <= endLine; i++) block.push(editor.getLine(i));
        block.push(swapText);
        editor.replaceRange(block.join("\n"), { line: startLine - 1, ch: 0 }, { line: endLine, ch: editor.getLine(endLine).length });
        editor.setSelection({ line: from.line - 1, ch: from.ch }, { line: to.line - 1, ch: to.ch });
      } else {
        const swapText = editor.getLine(endLine + 1);
        const block = [swapText];
        for (let i = startLine; i <= endLine; i++) block.push(editor.getLine(i));
        editor.replaceRange(block.join("\n"), { line: startLine, ch: 0 }, { line: endLine + 1, ch: editor.getLine(endLine + 1).length });
        editor.setSelection({ line: from.line + 1, ch: from.ch }, { line: to.line + 1, ch: to.ch });
      }
    });
  }

  function duplicateEditorLines(dir) {
    if (!editor) return;
    const from = editor.getCursor("from");
    const to = editor.getCursor("to");
    const startLine = from.line;
    const endLine = (to.line > from.line && to.ch === 0) ? to.line - 1 : to.line;
    const block = [];
    for (let i = startLine; i <= endLine; i++) block.push(editor.getLine(i));
    const joined = block.join("\n");
    const count = endLine - startLine + 1;

    editor.operation(() => {
      if (dir < 0) {
        editor.replaceRange(joined + "\n", { line: startLine, ch: 0 });
        editor.setSelection({ line: from.line, ch: from.ch }, { line: to.line, ch: to.ch });
      } else {
        const lineLen = editor.getLine(endLine).length;
        editor.replaceRange("\n" + joined, { line: endLine, ch: lineLen });
        editor.setSelection({ line: from.line + count, ch: from.ch }, { line: to.line + count, ch: to.ch });
      }
    });
  }

  function deleteEditorLines() {
    if (!editor) return;
    const from = editor.getCursor("from");
    const to = editor.getCursor("to");
    const startLine = from.line;
    const endLine = (to.line > from.line && to.ch === 0) ? to.line - 1 : to.line;
    const total = editor.lineCount();

    editor.operation(() => {
      if (total === 1) {
        editor.setValue("");
      } else if (endLine < total - 1) {
        editor.replaceRange("", { line: startLine, ch: 0 }, { line: endLine + 1, ch: 0 });
      } else {
        const prevLen = editor.getLine(startLine - 1).length;
        editor.replaceRange("", { line: startLine - 1, ch: prevLen }, { line: endLine, ch: editor.getLine(endLine).length });
      }
    });
  }

  function forceStopExecution() {
    if (state.running) postBackend("stop_run", { run_id: state.activeRunId });
    if (state.debugging) postBackend("debug_stop");
  }

  function cycleTab(dir) {
    if (state.tabs.length <= 1) return;
    const idx = state.tabs.findIndex((t) => t.id === state.activeTabId);
    const nextIdx = (idx + dir + state.tabs.length) % state.tabs.length;
    switchTab(state.tabs[nextIdx].id);
  }

  function openGoToLineModal() {
    if (!editor) return;
    const maxLine = editor.lineCount();
    $("gotoline-max").textContent = String(maxLine);
    $("gotoline-input").max = String(maxLine);
    $("gotoline-input").value = String(editor.getCursor().line + 1);
    $("modal-gotoline").classList.remove("hidden");
    setTimeout(() => {
      $("gotoline-input").focus();
      $("gotoline-input").select();
    }, 30);
  }

  function confirmGoToLine() {
    if (!editor) return;
    const maxLine = editor.lineCount();
    const ln = Math.min(maxLine, Math.max(1, parseInt($("gotoline-input").value, 10) || 1));
    $("modal-gotoline").classList.add("hidden");
    editor.focus();
    editor.setCursor({ line: ln - 1, ch: 0 });
    editor.scrollIntoView({ line: ln - 1, ch: 0 }, 100);
  }

  function openShortcutsModal() {
    const groups = [
      {
        title: "Build, Run & Debug",
        items: [
          ["Run / Stop Program", "F5 / Ctrl+Enter"],
          ["Force Stop", "Shift+F5"],
          ["Check Syntax", "F7"],
          ["Start GDB Debug", "F6"],
          ["Continue / Step Over", "F8 / F10"],
          ["Step Into / Step Out", "F11 / Shift+F11"],
          ["Toggle Breakpoint", "F9"]
        ]
      },
      {
        title: "Files & Tabs",
        items: [
          ["New Untitled Tab", "Ctrl+N"],
          ["Close Active Tab", "Ctrl+W"],
          ["Next / Prev Tab", "Ctrl+Tab / Ctrl+Shift+Tab"],
          ["Rename Active Tab", "F2"],
          ["Open Local File", "Ctrl+O"],
          ["Save / Save As", "Ctrl+S / Ctrl+Shift+S"]
        ]
      },
      {
        title: "Code Editing",
        items: [
          ["Indent / Unindent", "Tab / Shift+Tab"],
          ["Move Line Up / Down", "Alt+Up / Alt+Down"],
          ["Duplicate Line", "Shift+Alt+Up / Down"],
          ["Delete Line", "Ctrl+Shift+K"],
          ["Toggle Comment", "Ctrl+/"],
          ["Autocomplete", "Ctrl+Space"],
          ["Format Code", "Shift+Alt+F"],
          ["Find / Replace", "Ctrl+F / Ctrl+H"],
          ["Go to Line", "Ctrl+G"]
        ]
      },
      {
        title: "Panels, Theme & Tools",
        items: [
          ["Switch Right Panel", "Alt+1 / 2 / 3 / 4"],
          ["Clear Console", "Ctrl+L"],
          ["Toggle Explorer", "Ctrl+B"],
          ["Toggle Theme", "Ctrl+Shift+T"],
          ["Zoom In / Out", "Ctrl+= / - / Wheel"],
          ["Open CMD Terminal", "Ctrl+`"],
          ["Settings", "Ctrl+,"],
          ["Shortcuts Help", "F1"]
        ]
      }
    ];
    $("shortcuts-body").innerHTML = groups.map((g) => `
      <div>
        <div class="shortcut-group-title">${escapeHtml(g.title)}</div>
        <div class="shortcut-list">
          ${g.items.map(([label, key]) => `
            <div class="shortcut-item">
              <span>${escapeHtml(label)}</span>
              <span class="kbd-key">${escapeHtml(key)}</span>
            </div>
          `).join("")}
        </div>
      </div>
    `).join("");
    $("modal-shortcuts").classList.remove("hidden");
  }

  function openFindBar(focusReplace = false) {
    $("find-bar").classList.remove("hidden");
    const sel = editor.getSelection();
    if (sel) $("find-input").value = sel;
    const target = focusReplace ? $("replace-input") : $("find-input");
    target.focus();
    target.select();
  }

  function findNext(reverse = false) {
    const query = $("find-input").value;
    if (!query) return;
    const cursor = editor.getSearchCursor(query, editor.getCursor(), { caseFold: true });
    if (!cursor.find(reverse)) {
      const wrap = editor.getSearchCursor(query, reverse ? { line: editor.lastLine(), ch: 99999 } : { line: 0, ch: 0 }, { caseFold: true });
      if (!wrap.find(reverse)) return;
      editor.setSelection(wrap.from(), wrap.to());
      editor.scrollIntoView(wrap.from(), 60);
      return;
    }
    editor.setSelection(cursor.from(), cursor.to());
    editor.scrollIntoView(cursor.from(), 60);
  }

  function initSplitter() {
    const splitter = $("splitter");
    const container = $("split-container");
    const leftPane = $("editor-pane");
    let dragging = false;

    splitter.addEventListener("mousedown", (e) => {
      e.preventDefault();
      dragging = true;
      splitter.classList.add("dragging");
      document.body.style.cursor = "col-resize";
    });

    window.addEventListener("mousemove", (e) => {
      if (!dragging) return;
      const rect = container.getBoundingClientRect();
      const pct = ((e.clientX - rect.left) / rect.width) * 100;
      const clamped = Math.min(80, Math.max(25, pct));
      state.splitPercent = clamped;
      leftPane.style.width = `${clamped}%`;
    });

    window.addEventListener("mouseup", () => {
      if (!dragging) return;
      dragging = false;
      splitter.classList.remove("dragging");
      document.body.style.cursor = "";
      editor && editor.refresh();
      scheduleSaveState();
    });
  }

  // Backend message receiver
  window.__onBackendMessage = (msg) => {
    switch (msg.type) {
      case "init_done": {
        state.compilerInfo = msg.compiler;
        if (msg.saved_state) {
          try {
            const s = JSON.parse(msg.saved_state);
            if (Array.isArray(s.tabs) && s.tabs.length > 0) {
              state.tabs = s.tabs.map((t) => ({
                ...t,
                dirty: t.dirty || (!t.savedPath && /^untitled\s+\d+/i.test(t.name || ""))
              }));
            }
            if (s.activeTabId) state.activeTabId = s.activeTabId;
            if (s.theme) applyTheme(s.theme);
            if (s.settings) Object.assign(state.settings, s.settings);
            if (Array.isArray(s.history)) state.history = s.history;
            if (s.breakpoints && typeof s.breakpoints === "object") state.breakpoints = s.breakpoints;
            if (Array.isArray(s.openOutputTabs)) state.openOutputTabs = s.openOutputTabs;
            if (typeof s.splitPercent === "number") {
              state.splitPercent = s.splitPercent;
              $("editor-pane").style.width = `${s.splitPercent}%`;
            }
            if (typeof s.stdinText === "string") $("stdin-textarea").value = s.stdinText;
            if (typeof s.cliArgs === "string") $("cli-args-input").value = s.cliArgs;
            const t = activeTab();
            if (t && editor) {
              suppressChange = true;
              editor.setValue(t.content);
              editor.setOption("mode", t.lang === "cpp" ? "text/x-c++src" : "text/x-csrc");
              suppressChange = false;
            }
            applyEditorSettings();
          } catch (_) {}
        }

        if (Array.isArray(msg.startup_files) && msg.startup_files.length > 0) {
          msg.startup_files.forEach((f) => createNewTab(f.filename, f.content, f.path));
        }

        renderTabs();
        renderOutputTabs();
        renderBreakpoints();
        applyAccentPalette();
        updateLanguageUI(activeTab().lang);
        $("info-badge-text").textContent = msg.compiler.found ? msg.compiler.gcc_short : "No Compiler";
        if (!msg.compiler.found) {
          currentConsoleStderr = "Portable GCC/G++ compiler was not found in compiler/ folder.\n";
          renderConsole();
        }
        setTimeout(() => postBackend("check_update", { silent: true }), 2500);
        break;
      }

      case "compile_start": {
        if (msg.run_id !== state.activeRunId) return;
        $("build-log-content").innerHTML = `<div class="build-cmd">$ ${escapeHtml(msg.command)}</div><div>Compiling...</div>`;
        break;
      }

      case "compile_done": {
        if (msg.run_id !== state.activeRunId) return;
        const diag = (msg.stderr || "") + (msg.stdout || "");
        state.diagnostics = parseDiagnostics(diag);
        applyDiagnosticMarkers();

        $("build-log-content").innerHTML = `
          <div class="build-cmd">$ ${escapeHtml(msg.command)}</div>
          <div>Status: <strong style="color:${msg.success ? "var(--ok)" : "var(--danger)"}">${msg.success ? "Succeeded" : "Failed"}</strong> (${msg.compile_ms} ms)</div>
          <div style="margin-top:8px;">${diag ? linkifyDiagnostics(diag) : "<span style='color:var(--text-subtle)'>No compiler warnings or errors.</span>"}</div>
        `;

        if (!msg.success) {
          currentConsoleStdout = "";
          currentConsoleStderr = diag || "Compilation failed.\n";
          renderConsole();
          $("exec-time").textContent = `${msg.compile_ms} ms`;
          const badge = $("exec-badge");
          badge.className = "exec-badge err";
          badge.textContent = "✕";
          setRunButtonState(false);
          if (msg.debug_mode) {
            setDebugUIState(false);
            $("dbg-status-banner").textContent = "Compilation failed. See Console / Build Log.";
            switchOutputPanel("console");
          }
          setStatus("error", "Build Failed");
          state.history.unshift({
            file: activeTab().name,
            ok: false,
            ms: msg.compile_ms,
            time: new Date().toLocaleTimeString(),
            stdout: "",
            stderr: currentConsoleStderr
          });
          if (state.drawerMode === "history") renderHistory();
          scheduleSaveState();
        } else if (msg.syntax_only) {
          currentConsoleStdout = diag ? "" : "Syntax check passed with zero errors or warnings.\n";
          currentConsoleStderr = diag;
          renderConsole();
          $("exec-time").textContent = `${msg.compile_ms} ms`;
          const badge = $("exec-badge");
          badge.className = "exec-badge ok";
          badge.textContent = "✓";
          setStatus("ready", "Syntax OK");
        } else if (msg.debug_mode) {
          $("dbg-status-banner").textContent = "Running under GDB...";
          setStatus("compiling", "Debugging...");
        } else {
          $("console-output").innerHTML = `<div class="console-placeholder">Running...</div>`;
          setStatus("compiling", "Running...");
        }
        break;
      }

      case "run_stdout": {
        if (msg.run_id !== state.activeRunId) return;
        currentConsoleStdout += msg.chunk;
        renderConsole();
        break;
      }

      case "run_stderr": {
        if (msg.run_id !== state.activeRunId) return;
        currentConsoleStderr += msg.chunk;
        renderConsole();
        break;
      }

      case "run_done": {
        if (msg.run_id !== state.activeRunId) return;
        setRunButtonState(false);
        const ok = msg.exit_code === 0 && !msg.killed && !msg.timed_out;
        if (msg.killed) {
          currentConsoleStderr += "\n[Process stopped by user]\n";
        } else if (msg.timed_out) {
          currentConsoleStderr += "\n[Execution timed out — infinite-loop guard triggered]\n";
        } else if (msg.exit_code !== 0) {
          currentConsoleStderr += `\n[Exited with code ${msg.exit_code}]\n`;
        }
        renderConsole();

        $("exec-time").textContent = `${msg.run_ms} ms`;
        const badge = $("exec-badge");
        badge.className = "exec-badge " + (ok ? "ok" : "err");
        badge.textContent = ok ? "✓" : "✕";
        setStatus(ok ? "ready" : "error", ok ? "Ready" : msg.timed_out ? "Timed Out" : `Exit ${msg.exit_code}`);

        state.history.unshift({
          file: activeTab().name,
          ok,
          ms: msg.run_ms,
          time: new Date().toLocaleTimeString(),
          stdout: currentConsoleStdout.slice(0, 4000),
          stderr: currentConsoleStderr.slice(0, 4000)
        });
        state.history = state.history.slice(0, 15);
        if (state.drawerMode === "history") renderHistory();
        scheduleSaveState();
        break;
      }

      case "debug_stopped": {
        if (msg.run_id !== state.activeRunId) return;
        if (msg.exited) {
          setDebugUIState(false);
          $("dbg-status-banner").textContent = `Program exited (${msg.reason}, code ${msg.exit_code || 0}).`;
          setStatus("ready", "Debug Finished");
          break;
        }

        state.debugLine = { file: msg.file || "", line: Number(msg.line) || 0 };
        setDebugUIState(true, true);
        if (state.debugLine.line > 0) {
          jumpToLocation(state.debugLine.file || activeTab().name, state.debugLine.line, 1);
          applyDebugLineMarker();
        }
        $("dbg-status-banner").textContent = `Paused (${msg.reason}) at ${ (msg.file || "").split(/[\\/]/).pop() || activeTab().name }:${msg.line}`;
        setStatus("compiling", `Paused at Ln ${msg.line}`);

        // Render locals
        const locals = Array.isArray(msg.locals) ? msg.locals : [];
        if (locals.length === 0) {
          $("dbg-locals").innerHTML = `<div class="console-placeholder">No local variables in current scope.</div>`;
        } else {
          $("dbg-locals").innerHTML = locals.map((v) => `
            <div class="dbg-row">
              <span class="dbg-row-name">${escapeHtml(v.name || "")} <span style="color:var(--text-subtle);font-weight:400;">(${escapeHtml(v.type || "")})</span></span>
              <span class="dbg-row-val">${escapeHtml(v.value !== undefined ? v.value : "?")}</span>
            </div>
          `).join("");
        }

        // Render call stack
        const frames = Array.isArray(msg.frames) ? msg.frames : [];
        if (frames.length === 0) {
          $("dbg-stack").innerHTML = `<div class="console-placeholder">No frames.</div>`;
        } else {
          $("dbg-stack").innerHTML = frames.map((item) => {
            const f = item.frame || item;
            const fileBase = (f.file || "").split(/[\\/]/).pop();
            return `
              <div class="dbg-row" style="cursor:pointer;" onclick="void(0)">
                <span class="dbg-row-name">#${escapeHtml(f.level || "0")} ${escapeHtml(f.func || "??")}</span>
                <span class="dbg-row-val">${fileBase ? `${escapeHtml(fileBase)}:${escapeHtml(f.line || "?")}` : ""}</span>
              </div>
            `;
          }).join("");
        }
        break;
      }

      case "debug_eval_result": {
        const out = $("dbg-eval-out");
        out.classList.remove("hidden");
        out.textContent = `${msg.expr} = ${msg.value}`;
        break;
      }

      case "debug_done": {
        if (msg.run_id !== state.activeRunId) return;
        setDebugUIState(false);
        if (msg.killed) {
          $("dbg-status-banner").textContent = "Debug session stopped.";
          setStatus("ready", "Ready");
        }
        break;
      }

      case "file_saved": {
        const t = (msg.tab_id ? state.tabs.find((x) => x.id === msg.tab_id) : null) || activeTab();
        if (t && msg.path) {
          t.savedPath = msg.path;
          t.name = msg.filename || t.name;
          t.lang = detectLangFromFilename(t.name);
          t.dirty = false;
          renderTabs();
          if (t.id === state.activeTabId) updateLanguageUI(t.lang);
          setStatus("ready", `Saved ${t.name}`);
          if (state.drawerMode === "files") postBackend("list_projects");
          scheduleSaveState();

          if (state.pendingSaveQueue && state.pendingSaveQueue.tabId === t.id) {
            const cb = state.pendingSaveQueue.callback;
            state.pendingSaveQueue = null;
            cb && cb();
          }
        }
        break;
      }

      case "save_cancelled": {
        state.pendingSaveQueue = null;
        break;
      }

      case "file_opened": {
        if (msg.filename) {
          createNewTab(msg.filename, msg.content, msg.path);
          setStatus("ready", `Opened ${msg.filename}`);
        }
        break;
      }

      case "projects_list": {
        renderProjectFiles(msg.files || []);
        break;
      }

      case "project_file_renamed": {
        const t = state.tabs.find((x) => x.savedPath && x.savedPath.toLowerCase() === (msg.old_path || "").toLowerCase());
        if (t) {
          t.savedPath = msg.new_path;
          t.name = msg.new_name;
          t.lang = detectLangFromFilename(t.name);
          renderTabs();
          if (t.id === state.activeTabId) {
            editor.setOption("mode", t.lang === "cpp" ? "text/x-c++src" : "text/x-csrc");
            updateLanguageUI(t.lang);
          }
          scheduleSaveState();
        }
        break;
      }

      case "confirm_close": {
        handleAppCloseRequest();
        break;
      }

      case "window_state": {
        const isMax = !!msg.maximized;
        $("icon-win-max").classList.toggle("hidden", isMax);
        $("icon-win-restore").classList.toggle("hidden", !isMax);
        $("win-max").title = isMax ? "Restore" : "Maximize";
        break;
      }

      case "clipboard_paste": {
        const txt = msg.text || "";
        if (!txt) break;
        if (msg.target === "editor" && editor) {
          editor.focus();
          editor.replaceSelection(txt);
        } else if (msg.target === "stdin") {
          insertAtCursor($("stdin-textarea"), txt);
          scheduleSaveState();
        } else if (msg.target === "interactive") {
          insertAtCursor($("interactive-stdin-input"), txt);
        }
        break;
      }

      case "update_status": {
        handleUpdateStatus(msg);
        break;
      }

      case "update_progress": {
        const pct = Math.min(100, Math.max(0, Number(msg.percent) || 0));
        const mbDone = ((Number(msg.downloaded) || 0) / (1024 * 1024)).toFixed(2);
        const mbTotal = msg.total ? ((Number(msg.total) || 0) / (1024 * 1024)).toFixed(2) : "?";
        $("update-progress-wrap").classList.remove("hidden");
        $("update-progress-bar").style.width = `${pct}%`;
        $("update-progress-label").textContent = `${pct}% (${mbDone} MB / ${mbTotal} MB)`;
        break;
      }
    }
  };

  function insertAtCursor(el, text) {
    if (!el) return;
    el.focus();
    const start = el.selectionStart ?? el.value.length;
    const end = el.selectionEnd ?? el.value.length;
    el.value = el.value.slice(0, start) + text + el.value.slice(end);
    const pos = start + text.length;
    el.setSelectionRange(pos, pos);
  }

  function hideCtxMenu() {
    $("editor-ctx-menu").classList.add("hidden");
  }

  function showCtxMenu(x, y, items) {
    const menu = $("editor-ctx-menu");
    menu.innerHTML = "";
    items.forEach((item) => {
      if (item.divider) {
        const d = document.createElement("div");
        d.className = "ctx-divider";
        menu.appendChild(d);
        return;
      }
      const btn = document.createElement("button");
      btn.className = "ctx-item";
      btn.disabled = !!item.disabled;
      btn.innerHTML = `<span>${escapeHtml(item.label)}</span>${item.shortcut ? `<span class="ctx-shortcut">${escapeHtml(item.shortcut)}</span>` : ""}`;
      btn.addEventListener("click", () => {
        hideCtxMenu();
        item.action && item.action();
      });
      menu.appendChild(btn);
    });

    menu.classList.remove("hidden");
    const rect = menu.getBoundingClientRect();
    const left = Math.min(x, window.innerWidth - rect.width - 8);
    const top = Math.min(y, window.innerHeight - rect.height - 8);
    menu.style.left = `${Math.max(4, left)}px`;
    menu.style.top = `${Math.max(4, top)}px`;
  }

  function wireEvents() {
    // Borderless window controls & drag region
    $("win-min").addEventListener("click", () => postBackend("window_action", { action: "minimize" }));
    $("win-max").addEventListener("click", () => postBackend("window_action", { action: "maximize" }));
    $("win-close").addEventListener("click", () => handleAppCloseRequest());

    const topbar = document.querySelector(".topbar");
    topbar.addEventListener("mousedown", (e) => {
      if (e.button !== 0) return;
      if (e.target.closest("button, input, select, a, .dropdown-menu, .font-slider-wrap, .win-controls")) return;
      postBackend("window_action", { action: "drag" });
    });
    topbar.addEventListener("dblclick", (e) => {
      if (e.target.closest("button, input, select, a, .dropdown-menu, .font-slider-wrap, .win-controls")) return;
      postBackend("window_action", { action: "maximize" });
    });

    // Font size slider on top bar
    $("top-font-slider").addEventListener("input", (e) => {
      updateFontSize(e.target.value);
    });

    // Dropdown toggles
    $("btn-lang").addEventListener("click", (e) => {
      e.stopPropagation();
      const wasHidden = $("menu-lang").classList.contains("hidden");
      closeAllDropdowns();
      if (wasHidden) $("menu-lang").classList.remove("hidden");
    });

    $("menu-lang").querySelectorAll(".menu-item").forEach((btn) => {
      btn.addEventListener("click", () => {
        closeAllDropdowns();
        switchLanguage(btn.dataset.lang);
      });
    });

    $("btn-more").addEventListener("click", (e) => {
      e.stopPropagation();
      const wasHidden = $("menu-more").classList.contains("hidden");
      closeAllDropdowns();
      if (wasHidden) {
        $("menu-more").classList.remove("hidden");
        $("menu-view-sub").classList.add("hidden");
      }
    });

    const viewWrap = $("btn-menu-view").parentElement;
    viewWrap.addEventListener("mouseenter", () => $("menu-view-sub").classList.remove("hidden"));
    viewWrap.addEventListener("mouseleave", () => $("menu-view-sub").classList.add("hidden"));
    $("btn-menu-view").addEventListener("click", (e) => {
      e.stopPropagation();
      $("menu-view-sub").classList.toggle("hidden");
    });

    $("menu-view-sub").querySelectorAll("[data-view-panel]").forEach((btn) => {
      btn.addEventListener("click", (e) => {
        e.stopPropagation();
        const panel = btn.dataset.viewPanel;
        closeAllDropdowns();
        switchOutputPanel(panel);
        scheduleSaveState();
      });
    });

    $("menu-more").querySelectorAll(".menu-item[data-action]").forEach((btn) => {
      btn.addEventListener("click", () => {
        closeAllDropdowns();
        const act = btn.dataset.action;
        if (act === "debug") startDebug();
        else if (act === "check") runCode(true);
        else if (act === "format") formatActiveEditor();
        else if (act === "open-file") postBackend("open_file");
        else if (act === "save-as") saveActiveFile(true);
        else if (act === "open-terminal") postBackend("open_terminal");
        else if (act === "open-projects") postBackend("open_folder");
        else if (act === "settings") openSettingsModal();
        else if (act === "shortcuts") openShortcutsModal();
        else if (act === "check-updates") openUpdateCheck();
      });
    });

    document.addEventListener("click", () => {
      closeAllDropdowns();
      hideCtxMenu();
    });

    document.addEventListener("contextmenu", (e) => {
      e.preventDefault();
      closeAllDropdowns();

      if (e.target.closest(".CodeMirror")) {
        const hasSel = editor && editor.somethingSelected();
        showCtxMenu(e.clientX, e.clientY, [
          {
            label: "Cut",
            shortcut: "Ctrl+X",
            disabled: !hasSel,
            action: () => {
              const sel = editor.getSelection();
              if (sel) {
                postBackend("clipboard_set", { text: sel });
                editor.replaceSelection("");
              }
            }
          },
          {
            label: "Copy",
            shortcut: "Ctrl+C",
            disabled: !hasSel,
            action: () => {
              const sel = editor.getSelection();
              if (sel) postBackend("clipboard_set", { text: sel });
            }
          },
          {
            label: "Paste",
            shortcut: "Ctrl+V",
            action: () => postBackend("clipboard_get", { target: "editor" })
          },
          { divider: true },
          {
            label: "Select All",
            shortcut: "Ctrl+A",
            action: () => {
              editor.focus();
              editor.execCommand("selectAll");
            }
          },
          {
            label: "Toggle Comment",
            shortcut: "Ctrl+/",
            action: () => {
              editor.focus();
              editor.execCommand("toggleComment");
            }
          },
          {
            label: "Format Code",
            shortcut: "Shift+Alt+F",
            action: () => formatActiveEditor()
          },
          {
            label: "Find / Replace",
            shortcut: "Ctrl+F",
            action: () => openFindBar()
          },
          { divider: true },
          {
            label: state.running ? "Stop Program" : "Run Code",
            shortcut: "F5",
            action: () => runCode(false)
          }
        ]);
      } else if (e.target.closest("#stdin-textarea") || e.target.closest("#interactive-stdin-input")) {
        const el = e.target.closest("textarea, input");
        const targetName = el.id === "stdin-textarea" ? "stdin" : "interactive";
        const hasSel = el.selectionStart !== el.selectionEnd;
        showCtxMenu(e.clientX, e.clientY, [
          {
            label: "Cut",
            shortcut: "Ctrl+X",
            disabled: !hasSel,
            action: () => {
              const sel = el.value.slice(el.selectionStart, el.selectionEnd);
              if (sel) {
                postBackend("clipboard_set", { text: sel });
                insertAtCursor(el, "");
                if (targetName === "stdin") scheduleSaveState();
              }
            }
          },
          {
            label: "Copy",
            shortcut: "Ctrl+C",
            disabled: !hasSel,
            action: () => {
              const sel = el.value.slice(el.selectionStart, el.selectionEnd);
              if (sel) postBackend("clipboard_set", { text: sel });
            }
          },
          {
            label: "Paste",
            shortcut: "Ctrl+V",
            action: () => postBackend("clipboard_get", { target: targetName })
          },
          { divider: true },
          {
            label: "Select All",
            shortcut: "Ctrl+A",
            action: () => {
              el.focus();
              el.select();
            }
          }
        ]);
      } else if (e.target.closest("#console-output") || e.target.closest("#build-log-content")) {
        const selText = window.getSelection ? window.getSelection().toString() : "";
        showCtxMenu(e.clientX, e.clientY, [
          {
            label: "Copy",
            shortcut: "Ctrl+C",
            disabled: !selText,
            action: () => {
              if (selText) postBackend("clipboard_set", { text: selText });
            }
          },
          {
            label: "Clear Console",
            action: () => $("btn-clear-console").click()
          }
        ]);
      } else {
        hideCtxMenu();
      }
    });

    // Core action buttons
    $("btn-run").addEventListener("click", () => runCode(false));
    $("btn-check").addEventListener("click", () => runCode(true));
    $("btn-save").addEventListener("click", () => saveActiveFile(false));
    $("btn-terminal").addEventListener("click", () => postBackend("open_terminal"));

    // Debug panel buttons
    $("dbg-start").addEventListener("click", startDebug);
    $("dbg-continue").addEventListener("click", () => {
      setDebugUIState(true, false);
      $("dbg-status-banner").textContent = "Running under GDB...";
      postBackend("debug_cmd", { cmd: "continue" });
    });
    $("dbg-next").addEventListener("click", () => {
      setDebugUIState(true, false);
      postBackend("debug_cmd", { cmd: "next" });
    });
    $("dbg-step").addEventListener("click", () => {
      setDebugUIState(true, false);
      postBackend("debug_cmd", { cmd: "step" });
    });
    $("dbg-finish").addEventListener("click", () => {
      setDebugUIState(true, false);
      postBackend("debug_cmd", { cmd: "finish" });
    });
    $("dbg-stop").addEventListener("click", () => postBackend("debug_stop"));

    const evalWatch = () => {
      const expr = $("dbg-eval-input").value.trim();
      if (!expr || !state.debugging) return;
      postBackend("debug_cmd", { cmd: "eval", expr });
    };
    $("dbg-eval-btn").addEventListener("click", evalWatch);
    $("dbg-eval-input").addEventListener("keydown", (e) => {
      if (e.key === "Enter") evalWatch();
    });

    // Theme toggles
    const toggleTheme = () => {
      applyTheme(state.theme === "light" ? "dark" : "light");
      scheduleSaveState();
    };
    $("btn-theme").addEventListener("click", toggleTheme);
    $("btn-status-theme").addEventListener("click", toggleTheme);

    // Activity bar
    $("act-files").addEventListener("click", () => toggleDrawer("files"));
    $("act-history").addEventListener("click", () => toggleDrawer("history"));
    $("act-search").addEventListener("click", () => {
      if ($("find-bar").classList.contains("hidden")) openFindBar();
      else $("find-bar").classList.add("hidden");
    });
    $("act-settings").addEventListener("click", openSettingsModal);

    // Drawer actions
    $("btn-open-disk").addEventListener("click", () => postBackend("open_file"));
    $("btn-new-project-file").addEventListener("click", () => openRenameModal("new-project-file", "program.c"));
    $("btn-refresh-files").addEventListener("click", () => postBackend("list_projects"));
    $("btn-clear-history").addEventListener("click", () => {
      state.history = [];
      renderHistory();
      scheduleSaveState();
    });

  function createNextUntitledTab() {
    const ext = activeTab().lang === "cpp" ? "cpp" : "c";
    const used = new Set(
      state.tabs.map((t) => {
        const m = t.name.match(/^untitled\s+(\d+)(?:\.[^.]+)?$/i);
        return m ? parseInt(m[1], 10) : 0;
      })
    );
    let n = 1;
    while (used.has(n)) n++;
    createNewTab(`untitled ${n}.${ext}`, undefined, null, true);
  }

  // Tab add
    $("btn-add-tab").addEventListener("click", () => {
      createNextUntitledTab();
    });

    // Output panel tabs & close buttons
    document.querySelectorAll(".output-tab-close").forEach((btn) => {
      btn.addEventListener("click", (e) => {
        e.stopPropagation();
        closeOutputTab(btn.dataset.closePanel);
      });
    });

    document.querySelectorAll(".output-tab").forEach((btn) => {
      btn.addEventListener("click", () => switchOutputPanel(btn.dataset.panel));
    });

    $("btn-clear-console").addEventListener("click", () => {
      currentConsoleStdout = "";
      currentConsoleStderr = "";
      $("console-output").innerHTML = `<div class="console-placeholder">Console cleared.</div>`;
      $("exec-time").textContent = "";
      $("exec-badge").classList.add("hidden");
    });

    $("btn-clear-stdin").addEventListener("click", () => {
      $("stdin-textarea").value = "";
      scheduleSaveState();
    });
    $("stdin-textarea").addEventListener("input", scheduleSaveState);
    $("cli-args-input").addEventListener("input", scheduleSaveState);

    // Interactive stdin
    const sendInteractiveLine = () => {
      if (!state.running) return;
      const inp = $("interactive-stdin-input");
      const val = inp.value;
      inp.value = "";
      currentConsoleStdout += val + "\n";
      renderConsole();
      postBackend("stdin_write", { run_id: state.activeRunId, data: val + "\n" });
    };
    $("btn-send-stdin").addEventListener("click", sendInteractiveLine);
    $("interactive-stdin-input").addEventListener("keydown", (e) => {
      if (e.key === "Enter") {
        e.preventDefault();
        sendInteractiveLine();
      }
    });
    $("btn-send-eof").addEventListener("click", () => {
      if (state.running) postBackend("stdin_eof", { run_id: state.activeRunId });
    });

    // Clickable compiler error jump links
    document.addEventListener("click", (e) => {
      const link = e.target.closest(".diag-link");
      if (link) {
        jumpToLocation(link.dataset.file, link.dataset.line, link.dataset.col);
      }
    });

    // Find bar
    $("btn-find-next").addEventListener("click", () => findNext(false));
    $("btn-find-prev").addEventListener("click", () => findNext(true));
    $("find-input").addEventListener("keydown", (e) => {
      if (e.key === "Enter") findNext(e.shiftKey);
      if (e.key === "Escape") $("find-bar").classList.add("hidden");
    });
    $("btn-replace-one").addEventListener("click", () => {
      const rep = $("replace-input").value;
      if (editor.somethingSelected()) editor.replaceSelection(rep);
      findNext(false);
    });
    $("btn-replace-all").addEventListener("click", () => {
      const q = $("find-input").value;
      const rep = $("replace-input").value;
      if (!q) return;
      const cur = editor.getSearchCursor(q, { line: 0, ch: 0 }, { caseFold: true });
      editor.operation(() => {
        while (cur.findNext()) cur.replace(rep);
      });
    });
    $("btn-find-close").addEventListener("click", () => $("find-bar").classList.add("hidden"));

    // Modals
    document.querySelectorAll("[data-close]").forEach((btn) => {
      btn.addEventListener("click", () => $(btn.dataset.close).classList.add("hidden"));
    });

    document.querySelectorAll("#set-palette-swatches .palette-swatch").forEach((btn) => {
      btn.addEventListener("click", () => {
        state.settings.accentPalette = btn.dataset.palette;
        applyAccentPalette();
        scheduleSaveState();
      });
    });

    $("set-accent-custom").addEventListener("input", (e) => {
      state.settings.accentPalette = "custom";
      state.settings.accentCustom = e.target.value;
      applyAccentPalette();
      scheduleSaveState();
    });

    $("btn-save-settings").addEventListener("click", () => {
      state.settings.cStd = $("set-c-std").value;
      state.settings.cppStd = $("set-cpp-std").value;
      state.settings.flags = $("set-flags").value.trim();
      state.settings.fontSize = Math.min(26, Math.max(11, Number($("set-font-size").value) || 14));
      state.settings.tabSize = Number($("set-tab-size").value) || 4;
      state.settings.timeoutSecs = Number($("set-timeout").value) || 0;
      state.settings.highlightErrors = $("set-highlight-errors").checked;
      state.settings.autocomplete = $("set-autocomplete").checked;
      state.settings.multiFile = $("set-multi-file").checked;
      state.settings.lowEndMode = $("set-low-end").checked;
      state.settings.staticLink = $("set-static").checked;
      applyEditorSettings();
      applyDiagnosticMarkers();
      updateLanguageUI(activeTab().lang);
      $("modal-settings").classList.add("hidden");
      scheduleSaveState();
    });

    $("btn-info").addEventListener("click", () => {
      const c = state.compilerInfo || {};
      $("info-modal-body").innerHTML = `
        <div class="info-kv" style="text-align:center;padding:10px 12px;">
          <span style="font-size:13.5px;font-weight:700;color:var(--brand);">Compiler Pro v2.3.1</span>
          <span style="font-size:12.5px;font-weight:600;color:var(--text);">Made with ❤️ by Akash Dapke</span>
        </div>
        <div class="info-kv"><span class="k">GCC (C Compiler)</span><span class="v">${escapeHtml(c.gcc_version || "Not found")}</span></div>
        <div class="info-kv"><span class="k">G++ (C++ Compiler)</span><span class="v">${escapeHtml(c.gpp_version || "Not found")}</span></div>
        <div class="info-kv"><span class="k">GDB Debugger</span><span class="v">${c.gdb_found ? escapeHtml(c.gdb_path) : "Not found"}</span></div>
        <div class="info-kv"><span class="k">Portable Projects Folder</span><span class="v">${escapeHtml(c.projects_dir || "")}</span></div>
        <div class="info-kv"><span class="k">Portable Data Folder</span><span class="v">${escapeHtml(c.data_dir || "")}</span></div>
        <p style="font-size:12px;color:var(--text-muted);line-height:1.45;">
          Copy this folder (including <strong>CompilerPro.exe</strong> and <strong>compiler\\</strong>) to any Windows 10/11 PC or USB drive and run directly — zero installation needed.
        </p>
      `;
      $("modal-info").classList.remove("hidden");
    });

    $("btn-info-check-update").addEventListener("click", () => {
      $("modal-info").classList.add("hidden");
      openUpdateCheck();
    });

    let pendingUpdatePayload = null;

    function openUpdateCheck() {
      pendingUpdatePayload = null;
      $("update-status-text").textContent = "Checking GitHub Releases for updates...";
      $("update-notes-box").classList.add("hidden");
      $("update-notes-box").textContent = "";
      $("update-progress-wrap").classList.add("hidden");
      $("update-progress-bar").style.width = "0%";
      $("btn-update-install").classList.add("hidden");
      $("btn-update-install").disabled = false;
      $("btn-update-github").classList.add("hidden");
      $("modal-update").classList.remove("hidden");
      postBackend("check_update", { silent: false });
    }

    function handleUpdateStatus(msg) {
      if (msg.status === "available") {
        pendingUpdatePayload = {
          exe_url: msg.exe_url,
          exe_sha256: msg.exe_sha256,
          release_url: msg.release_url
        };
        $("update-status-text").innerHTML = `A new version <strong>v${escapeHtml(msg.version)}</strong> is available! (Current: v${escapeHtml(msg.current_version)})<br><span style="font-size:11.5px;color:var(--text-muted);">SHA-256 verified GitHub Release</span>`;
        if (msg.notes) {
          $("update-notes-box").textContent = msg.notes;
          $("update-notes-box").classList.remove("hidden");
        } else {
          $("update-notes-box").classList.add("hidden");
        }
        $("update-progress-wrap").classList.add("hidden");
        $("btn-update-install").classList.remove("hidden");
        $("btn-update-install").disabled = false;
        $("btn-update-github").classList.remove("hidden");
        $("modal-update").classList.remove("hidden");
      } else if (msg.status === "up_to_date") {
        $("update-status-text").innerHTML = `You are running the latest version (<strong>v${escapeHtml(msg.current_version)}</strong>).`;
        $("update-notes-box").classList.add("hidden");
        $("update-progress-wrap").classList.add("hidden");
        $("btn-update-install").classList.add("hidden");
        $("btn-update-github").classList.add("hidden");
      } else if (msg.status === "restarting") {
        $("update-status-text").textContent = "SHA-256 verified! Applying update and restarting Compiler Pro...";
        $("btn-update-install").disabled = true;
      } else if (msg.status === "error") {
        $("update-status-text").innerHTML = `<span style="color:var(--danger);">${escapeHtml(msg.error || "Update check failed.")}</span>`;
        $("btn-update-install").disabled = false;
      }
    }

    $("btn-update-install").addEventListener("click", () => {
      if (!pendingUpdatePayload) return;
      $("btn-update-install").disabled = true;
      $("update-status-text").textContent = "Downloading update & verifying SHA-256...";
      $("update-progress-bar").style.width = "0%";
      $("update-progress-label").textContent = "Starting download...";
      $("update-progress-wrap").classList.remove("hidden");
      postBackend("install_update", {
        exe_url: pendingUpdatePayload.exe_url,
        exe_sha256: pendingUpdatePayload.exe_sha256
      });
    });

    $("btn-update-github").addEventListener("click", () => {
      if (pendingUpdatePayload && pendingUpdatePayload.release_url) {
        postBackend("open_url", { url: pendingUpdatePayload.release_url });
      }
    });

    $("btn-rename-confirm").addEventListener("click", confirmRenameModal);
    $("rename-input").addEventListener("keydown", (e) => {
      if (e.key === "Enter") confirmRenameModal();
      if (e.key === "Escape") $("modal-rename").classList.add("hidden");
    });

    $("btn-gotoline-go").addEventListener("click", confirmGoToLine);
    $("gotoline-input").addEventListener("keydown", (e) => {
      if (e.key === "Enter") confirmGoToLine();
      if (e.key === "Escape") $("modal-gotoline").classList.add("hidden");
    });

    // Unsaved changes confirm modal
    $("btn-confirm-save").addEventListener("click", () => {
      const cb = state.pendingConfirm && state.pendingConfirm.onSave;
      closeConfirmModal();
      cb && cb();
    });
    $("btn-confirm-discard").addEventListener("click", () => {
      const cb = state.pendingConfirm && state.pendingConfirm.onDiscard;
      closeConfirmModal();
      cb && cb();
    });
    $("btn-confirm-cancel").addEventListener("click", closeConfirmModal);
    $("btn-confirm-cancel-x").addEventListener("click", closeConfirmModal);

    // Global shortcuts
    window.addEventListener("keydown", (e) => {
      const keyLow = e.key.toLowerCase();
      const inInput = !!e.target.closest("input, textarea, select") && !e.target.closest(".CodeMirror");

      if (e.key === "Escape") {
        hideCtxMenu();
        closeAllDropdowns();
        $("find-bar").classList.add("hidden");
        ["modal-settings", "modal-info", "modal-update", "modal-rename", "modal-gotoline", "modal-shortcuts"].forEach((id) => {
          $(id).classList.add("hidden");
        });
        closeConfirmModal();
      } else if (e.key === "F1") {
        e.preventDefault();
        openShortcutsModal();
      } else if (e.key === "F2" && !inInput) {
        e.preventDefault();
        const t = activeTab();
        if (t) openRenameModal("rename-tab", t.name, t.id);
      } else if (e.key === "F5" && e.shiftKey) {
        e.preventDefault();
        forceStopExecution();
      } else if (e.key === "F5") {
        e.preventDefault();
        runCode(false);
      } else if (e.key === "F6") {
        e.preventDefault();
        startDebug();
      } else if (e.key === "F7") {
        e.preventDefault();
        runCode(true);
      } else if (e.key === "F8" && state.debugging) {
        e.preventDefault();
        $("dbg-continue").click();
      } else if (e.key === "F10" && state.debugging) {
        e.preventDefault();
        $("dbg-next").click();
      } else if (e.key === "F11" && e.shiftKey && state.debugging) {
        e.preventDefault();
        $("dbg-finish").click();
      } else if (e.key === "F11" && state.debugging) {
        e.preventDefault();
        $("dbg-step").click();
      } else if (e.altKey && !e.ctrlKey && !e.shiftKey && ["1", "2", "3", "4"].includes(e.key)) {
        e.preventDefault();
        const map = { "1": "console", "2": "io", "3": "build", "4": "debug" };
        switchOutputPanel(map[e.key]);
        scheduleSaveState();
      } else if (e.ctrlKey && e.key === "Tab") {
        e.preventDefault();
        cycleTab(e.shiftKey ? -1 : 1);
      } else if (e.ctrlKey && !e.shiftKey && keyLow === "w") {
        e.preventDefault();
        requestCloseTab(activeTab().id);
      } else if (e.ctrlKey && !e.shiftKey && keyLow === "g") {
        e.preventDefault();
        openGoToLineModal();
      } else if (e.ctrlKey && !e.shiftKey && keyLow === "h") {
        e.preventDefault();
        openFindBar(true);
      } else if (e.ctrlKey && !e.shiftKey && keyLow === "l") {
        e.preventDefault();
        $("btn-clear-console").click();
      } else if (e.ctrlKey && !e.shiftKey && keyLow === "b") {
        e.preventDefault();
        toggleDrawer("files");
      } else if (e.ctrlKey && !e.shiftKey && e.key === ",") {
        e.preventDefault();
        openSettingsModal();
      } else if (e.ctrlKey && !e.shiftKey && e.code === "Backquote") {
        e.preventDefault();
        postBackend("open_terminal");
      } else if (e.ctrlKey && e.shiftKey && keyLow === "t") {
        e.preventDefault();
        applyTheme(state.theme === "light" ? "dark" : "light");
        scheduleSaveState();
      } else if (e.ctrlKey && (e.key === "=" || e.key === "+")) {
        e.preventDefault();
        updateFontSize(state.settings.fontSize + 1);
      } else if (e.ctrlKey && e.key === "-") {
        e.preventDefault();
        updateFontSize(state.settings.fontSize - 1);
      } else if (e.ctrlKey && keyLow === "s") {
        e.preventDefault();
        saveActiveFile(e.shiftKey);
      } else if (e.ctrlKey && keyLow === "o") {
        e.preventDefault();
        postBackend("open_file");
      } else if (e.ctrlKey && keyLow === "n") {
        e.preventDefault();
        createNextUntitledTab();
      } else if (e.ctrlKey && !e.shiftKey && keyLow === "f") {
        e.preventDefault();
        openFindBar(false);
      }
    });
  }

  function openSettingsModal() {
    $("set-c-std").value = state.settings.cStd;
    $("set-cpp-std").value = state.settings.cppStd;
    $("set-flags").value = state.settings.flags;
    $("set-font-size").value = state.settings.fontSize;
    $("set-tab-size").value = String(state.settings.tabSize);
    $("set-timeout").value = String(state.settings.timeoutSecs || 0);
    $("set-highlight-errors").checked = state.settings.highlightErrors !== false;
    $("set-autocomplete").checked = state.settings.autocomplete !== false;
    $("set-multi-file").checked = !!state.settings.multiFile;
    $("set-low-end").checked = state.settings.lowEndMode !== false;
    $("set-static").checked = !!state.settings.staticLink;
    syncPaletteUI();
    $("modal-settings").classList.remove("hidden");
  }

  initEditor();
  initSplitter();
  wireEvents();
  renderTabs();
  renderOutputTabs();
  postBackend("init");
})();
