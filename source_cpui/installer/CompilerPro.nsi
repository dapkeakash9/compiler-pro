Unicode True
ManifestDPIAware true
RequestExecutionLevel user
SetCompressor /SOLID lzma

!include "MUI2.nsh"

!define APP_NAME "Compiler Pro"
!ifndef APP_VERSION
  !define APP_VERSION "2.5.0"
!endif
!ifndef STAGE_DIR
  !define STAGE_DIR "..\.."
!endif
!ifndef OUT_FILE
  !define OUT_FILE "..\..\CompilerPro-Setup_v${APP_VERSION}.exe"
!endif
!define APP_PUBLISHER "Akash Dapke"
!define APP_EXE "CompilerPro.exe"
!define UNINST_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\CompilerPro"

Name "${APP_NAME} v${APP_VERSION}"
OutFile "${OUT_FILE}"
InstallDir "$LOCALAPPDATA\Programs\Compiler Pro"
InstallDirRegKey HKCU "Software\CompilerPro" "InstallDir"
BrandingText "Compiler Pro - Made by Akash Dapke"

VIProductVersion "${APP_VERSION}.0"
VIAddVersionKey "ProductName" "${APP_NAME} Setup"
VIAddVersionKey "CompanyName" "${APP_PUBLISHER}"
VIAddVersionKey "FileDescription" "Compiler Pro v${APP_VERSION} - Portable C & C++ IDE Installer"
VIAddVersionKey "FileVersion" "${APP_VERSION}"
VIAddVersionKey "ProductVersion" "${APP_VERSION}"
VIAddVersionKey "LegalCopyright" "Made with love by Akash Dapke"

!define MUI_ICON "..\assets\app.ico"
!define MUI_UNICON "..\assets\app.ico"
!define MUI_ABORTWARNING

!define MUI_WELCOMEPAGE_TITLE "Welcome to Compiler Pro v${APP_VERSION} Setup"
!define MUI_WELCOMEPAGE_TEXT "This wizard will install Compiler Pro v${APP_VERSION} (Native CPUI C & C++ IDE with bundled GCC/G++ 16.2.0 & GDB) on your computer.$\r$\n$\r$\nZero WebView2 or external compiler setup required (~25 MB RAM).$\r$\n$\r$\nMade with love by Akash Dapke.$\r$\n$\r$\nClick Next to continue."

!define MUI_FINISHPAGE_RUN "$INSTDIR\${APP_EXE}"
!define MUI_FINISHPAGE_RUN_TEXT "Launch Compiler Pro"

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH

!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES

!insertmacro MUI_LANGUAGE "English"

Section "Compiler Pro IDE & GCC/G++ (Required)" SecMain
  SectionIn RO

  SetOutPath "$INSTDIR"
  File "${STAGE_DIR}\CompilerPro.exe"
  File "${STAGE_DIR}\README.txt"

  SetOutPath "$INSTDIR\projects"
  File /r "${STAGE_DIR}\projects\*.*"

  SetOutPath "$INSTDIR\compiler"
  File /r "${STAGE_DIR}\compiler\*.*"

  WriteRegStr HKCU "Software\CompilerPro" "InstallDir" "$INSTDIR"
  WriteUninstaller "$INSTDIR\Uninstall.exe"

  CreateDirectory "$SMPROGRAMS\${APP_NAME}"
  CreateShortCut "$SMPROGRAMS\${APP_NAME}\${APP_NAME}.lnk" "$INSTDIR\${APP_EXE}" "" "$INSTDIR\${APP_EXE}" 0
  CreateShortCut "$SMPROGRAMS\${APP_NAME}\Uninstall ${APP_NAME}.lnk" "$INSTDIR\Uninstall.exe" "" "$INSTDIR\Uninstall.exe" 0

  WriteRegStr HKCU "${UNINST_KEY}" "DisplayName" "${APP_NAME} (C & C++ IDE)"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayVersion" "${APP_VERSION}"
  WriteRegStr HKCU "${UNINST_KEY}" "Publisher" "${APP_PUBLISHER}"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayIcon" "$INSTDIR\${APP_EXE},0"
  WriteRegStr HKCU "${UNINST_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINST_KEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegDWORD HKCU "${UNINST_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINST_KEY}" "NoRepair" 1
SectionEnd

Section "Desktop Shortcut" SecDesktop
  CreateShortCut "$DESKTOP\${APP_NAME}.lnk" "$INSTDIR\${APP_EXE}" "" "$INSTDIR\${APP_EXE}" 0
SectionEnd

Section 'Add "Open with Compiler Pro" (.c/.cpp)' SecContextMenu
  !macro AddOpenWith EXT
    WriteRegStr HKCU "Software\Classes\SystemFileAssociations\${EXT}\shell\CompilerPro" "" "Open with Compiler Pro"
    WriteRegStr HKCU "Software\Classes\SystemFileAssociations\${EXT}\shell\CompilerPro" "Icon" "$INSTDIR\${APP_EXE},0"
    WriteRegStr HKCU "Software\Classes\SystemFileAssociations\${EXT}\shell\CompilerPro\command" "" '"$INSTDIR\${APP_EXE}" "%1"'
  !macroend
  !insertmacro AddOpenWith ".c"
  !insertmacro AddOpenWith ".cpp"
  !insertmacro AddOpenWith ".cc"
  !insertmacro AddOpenWith ".cxx"
  !insertmacro AddOpenWith ".h"
  !insertmacro AddOpenWith ".hpp"
SectionEnd

LangString DESC_SecMain ${LANG_ENGLISH} "Installs Compiler Pro v${APP_VERSION} Native IDE and the bundled GCC/G++ 16.2.0 + GDB toolchain."
LangString DESC_SecDesktop ${LANG_ENGLISH} "Creates a Compiler Pro shortcut on your Desktop."
LangString DESC_SecContextMenu ${LANG_ENGLISH} 'Adds "Open with Compiler Pro" to Windows Explorer right-click menu for C/C++ files.'

!insertmacro MUI_FUNCTION_DESCRIPTION_BEGIN
  !insertmacro MUI_DESCRIPTION_TEXT ${SecMain} $(DESC_SecMain)
  !insertmacro MUI_DESCRIPTION_TEXT ${SecDesktop} $(DESC_SecDesktop)
  !insertmacro MUI_DESCRIPTION_TEXT ${SecContextMenu} $(DESC_SecContextMenu)
!insertmacro MUI_FUNCTION_DESCRIPTION_END

Section "Uninstall"
  Delete "$DESKTOP\${APP_NAME}.lnk"
  Delete "$SMPROGRAMS\${APP_NAME}\${APP_NAME}.lnk"
  Delete "$SMPROGRAMS\${APP_NAME}\Uninstall ${APP_NAME}.lnk"
  RMDir "$SMPROGRAMS\${APP_NAME}"

  Delete "$INSTDIR\${APP_EXE}"
  Delete "$INSTDIR\README.txt"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir /r "$INSTDIR\compiler"
  RMDir /r "$INSTDIR\projects"
  RMDir /r "$INSTDIR\portable_data"
  RMDir "$INSTDIR"

  DeleteRegKey HKCU "${UNINST_KEY}"
  DeleteRegKey HKCU "Software\CompilerPro"
  DeleteRegKey HKCU "Software\Classes\SystemFileAssociations\.c\shell\CompilerPro"
  DeleteRegKey HKCU "Software\Classes\SystemFileAssociations\.cpp\shell\CompilerPro"
  DeleteRegKey HKCU "Software\Classes\SystemFileAssociations\.cc\shell\CompilerPro"
  DeleteRegKey HKCU "Software\Classes\SystemFileAssociations\.cxx\shell\CompilerPro"
  DeleteRegKey HKCU "Software\Classes\SystemFileAssociations\.h\shell\CompilerPro"
  DeleteRegKey HKCU "Software\Classes\SystemFileAssociations\.hpp\shell\CompilerPro"
SectionEnd
