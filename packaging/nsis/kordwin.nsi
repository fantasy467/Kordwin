; Kordwin NSIS installer (P5-D) — per-user install, no admin required.
; Build via: cargo run -p xtask -- setup-win
;   -DSTAGE=<dir with kordwin.exe, WebView2Loader.dll, README.txt>
;   -DOUTFILE=<out\kordwin-setup-<version>.exe>
;   -DVERSION=<version>
; Data policy: %LOCALAPPDATA%\Kordwin (DB, DPAPI cookies, queue, logs) is NEVER
; touched by install/upgrade; uninstall keeps it by default (explicit opt-in
; to delete; silent uninstall keeps it).
Unicode true
!include "MUI2.nsh"
!include "LogicLib.nsh"
!include "nsDialogs.nsh"

!ifndef VERSION
  !define VERSION "0.1.0"
!endif
!ifndef STAGE
  !error "STAGE define is required (staging dir with kordwin.exe / WebView2Loader.dll / README.txt)"
!endif
!ifndef OUTFILE
  !define OUTFILE "out\kordwin-setup-${VERSION}.exe"
!endif

Name "Kordwin"
OutFile "${OUTFILE}"
InstallDir "$LOCALAPPDATA\Programs\Kordwin"
InstallDirRegKey HKCU "Software\Kordwin" "InstallDir"
RequestExecutionLevel user
ManifestDPIAware true
SetCompressor /SOLID lzma
ShowInstDetails show
ShowUnInstDetails show
BrandingText "Kordwin ${VERSION} · per-user install"

!define MUI_ABORTWARNING
!define MUI_ICON "${__FILEDIR__}\..\windows\kordwin.ico"
!define MUI_UNICON "${__FILEDIR__}\..\windows\kordwin.ico"
!define MUI_HEADERIMAGE
!define MUI_HEADERIMAGE_BITMAP "${__FILEDIR__}\kordwin-header.bmp"
!define MUI_WELCOMEFINISHPAGE_BITMAP "${__FILEDIR__}\kordwin-welcome.bmp"
!define MUI_WELCOMEPAGE_TITLE "欢迎安装 Kordwin"
!define MUI_WELCOMEPAGE_TEXT "Kordwin 是一款第三方、非官方的 YouTube Music 桌面客户端。$\r$\n$\r$\n安装到当前用户目录（无需管理员权限），不会修改或删除已有用户数据。$\r$\n$\r$\n点击「下一步」继续。"
!define MUI_FINISHPAGE_TITLE "Kordwin ${VERSION} 安装完成"
!define MUI_FINISHPAGE_TEXT "Kordwin 已安装到当前用户目录。$\r$\n用户数据位于 %LOCALAPPDATA%\Kordwin，安装与升级不会修改或删除其中的数据库、登录态与播放队列。"
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
Page custom DesktopOptionsPage DesktopOptionsLeave
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGEEX "${__FILEDIR__}\lang" "SimpChinese"
!insertmacro MUI_LANGUAGE "English"

Section "Kordwin 主程序（必需）" SecMain
  SectionIn RO
  SetOutPath "$INSTDIR"
  ; Upgrade: replace binaries only; user data dir is never referenced here.
  Delete "$INSTDIR\kordwin.exe"
  File "${STAGE}\kordwin.exe"
  File "${STAGE}\WebView2Loader.dll"
  File "${STAGE}\README.txt"
  WriteUninstaller "$INSTDIR\uninstall.exe"

  CreateDirectory "$SMPROGRAMS\Kordwin"
  CreateShortcut "$SMPROGRAMS\Kordwin\Kordwin.lnk" "$INSTDIR\kordwin.exe" "" "$INSTDIR\kordwin.exe" 0
  CreateShortcut "$SMPROGRAMS\Kordwin\卸载 Kordwin.lnk" "$INSTDIR\uninstall.exe" "" "$INSTDIR\uninstall.exe" 0

  WriteRegStr HKCU "Software\Kordwin" "InstallDir" "$INSTDIR"
  WriteRegStr HKCU "Software\Kordwin" "Version" "${VERSION}"
  !define UNKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\Kordwin"
  WriteRegStr HKCU "${UNKEY}" "DisplayName" "Kordwin"
  WriteRegStr HKCU "${UNKEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNKEY}" "Publisher" "Kordwin"
  WriteRegStr HKCU "${UNKEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNKEY}" "DisplayIcon" "$INSTDIR\kordwin.exe"
  WriteRegStr HKCU "${UNKEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${UNKEY}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKCU "${UNKEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNKEY}" "NoRepair" 1
  WriteRegDWORD HKCU "${UNKEY}" "EstimatedSize" 11000
SectionEnd

Section "桌面快捷方式（可选）" SecDesktop
  ; Silent installs skip the options page ($DesktopShortcutState empty), so
  ; only an explicit interactive uncheck ("0") skips the desktop shortcut.
  ${If} $DesktopShortcutState != "0"
    CreateShortcut "$DESKTOP\Kordwin.lnk" "$INSTDIR\kordwin.exe" "" "$INSTDIR\kordwin.exe" 0
  ${EndIf}
SectionEnd

Var DesktopShortcutCheckbox
Var DesktopShortcutState
Var DesktopOptionsDialog

Function DesktopOptionsPage
  !insertmacro MUI_HEADER_TEXT "安装选项" "选择是否创建桌面快捷方式。"
  nsDialogs::Create 1018
  Pop $DesktopOptionsDialog
  ${If} $DesktopOptionsDialog == error
    Abort
  ${EndIf}
  ${NSD_CreateCheckbox} 0u 0u 100% 16u "在桌面创建 Kordwin 快捷方式"
  Pop $DesktopShortcutCheckbox
  ${If} $DesktopShortcutState == ""
    StrCpy $DesktopShortcutState "1"
  ${EndIf}
  ${If} $DesktopShortcutState == "1"
    ${NSD_Check} $DesktopShortcutCheckbox
  ${EndIf}
  ${NSD_CreateLabel} 0u 26u 100% 32u "桌面快捷方式为可选项；安装完成后也可以随时手动创建。Kordwin 安装在当前用户目录，无需管理员权限。"
  Pop $0
  nsDialogs::Show
FunctionEnd

Function DesktopOptionsLeave
  ${NSD_GetState} $DesktopShortcutCheckbox $DesktopShortcutState
FunctionEnd

Section "Uninstall"
  Delete "$DESKTOP\Kordwin.lnk"
  Delete "$SMPROGRAMS\Kordwin\Kordwin.lnk"
  Delete "$SMPROGRAMS\Kordwin\卸载 Kordwin.lnk"
  RMDir "$SMPROGRAMS\Kordwin"
  Delete "$INSTDIR\kordwin.exe"
  Delete "$INSTDIR\WebView2Loader.dll"
  Delete "$INSTDIR\README.txt"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
  DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Kordwin"
  DeleteRegKey HKCU "Software\Kordwin"
  ; User data (%LOCALAPPDATA%\Kordwin) is kept by default. Silent uninstall
  ; always keeps it; interactive uninstall asks with default = No.
  IfSilent kordwin_keep_data
  MessageBox MB_YESNO|MB_ICONQUESTION|MB_DEFBUTTON2 "是否同时删除 Kordwin 用户数据？$\r$\n位置：%LOCALAPPDATA%\Kordwin（数据库、登录态 cookies、播放队列、日志）$\r$\n默认保留（选择「否」即保留，可继续使用或重装后恢复）。" IDNO kordwin_keep_data
  RMDir /r "$LOCALAPPDATA\Kordwin"
kordwin_keep_data:
SectionEnd
