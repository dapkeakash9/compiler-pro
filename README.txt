Compiler Pro v2.5.0 — Native CPU-Rendered C & C++ IDE for Windows
=====================================================================

How to Run (Zero Installation Required):
1. Double-click `CompilerPro.exe` (or `CompilerPro-CPUI.exe`).
2. Write C or C++ code, switch languages via the top `C / C++` pill, and click `Run` (or press `F5` / `Ctrl+Enter`).

How to Use Portably on Any Windows 10/11 (64-bit) PC:
- Pure native CPU-rendered executable (~25 MB RAM, zero WebView2 or browser dependency).
- Copy `CompilerPro.exe` and the `compiler\` folder together to a USB drive or any folder on another Windows PC.
- Double-click `CompilerPro.exe` — no GCC, MinGW, VC++ Redistributable, or admin installation is required.
- All settings, open tabs, window layout, and build cache are stored locally in `portable_data\`, and saved files default to `projects\`.

Included Portable Toolchain:
- w64devkit (GCC 16.2.0 / G++ 16.2.0, GDB, MinGW-w64) in `compiler\w64devkit\bin\`

Shortcuts:
- Run / Stop: F5 or Ctrl+Enter
- Debug with GDB: F6 (Continue F8, Step Over F10, Step Into F11, Step Out Shift+F11, Breakpoint F9)
- Syntax Check (-Wall -Wextra): F7
- Next / Prev Error: F4 / Shift+F4
- Save / Save As: Ctrl+S / Ctrl+Shift+S
- Open / New / Close / Reopen Tab: Ctrl+O / Ctrl+N / Ctrl+W / Ctrl+Shift+W
- Find / Replace / Next Match: Ctrl+F / Ctrl+H / F3 / Shift+F3
- Toggle Comment / Word Wrap / Format: Ctrl+/ / Alt+Z / Shift+Alt+F
- Keyboard Shortcuts Help: F1
