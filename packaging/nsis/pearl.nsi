; Pearl NSIS installer (P5-D) — per-user install, no admin required.
; Build via: cargo run -p xtask -- setup-win
;   -DSTAGE=<dir with pearl.exe, WebView2Loader.dll, README.txt>
;   -DOUTFILE=<out\pearl-p5-setup-<version>.exe>
;   -DVERSION=<version>
; Data policy: %LOCALAPPDATA%\Pearl (DB, DPAPI cookies, queue, logs) is NEVER
; touched by install/upgrade; uninstall keeps it by default (explicit opt-in
; to delete; silent uninstall keeps it).
Unicode true
!include "MUI2.nsh"
!include "LogicLib.nsh"

!ifndef VERSION
  !define VERSION "0.1.0"
!endif
!ifndef STAGE
  !error "STAGE define is required (staging dir with pearl.exe / WebView2Loader.dll / README.txt)"
!endif
!ifndef OUTFILE
  !define OUTFILE "out\pearl-p5-setup-${VERSION}.exe"
!endif

Name "Pearl"
OutFile "${OUTFILE}"
InstallDir "$LOCALAPPDATA\Programs\Pearl"
InstallDirRegKey HKCU "Software\Pearl" "InstallDir"
RequestExecutionLevel user
SetCompressor /SOLID lzma
ShowInstDetails show
ShowUnInstDetails show
BrandingText "Pearl ${VERSION} · per-user install"

!define MUI_ABORTWARNING
!define MUI_FINISHPAGE_TITLE "Pearl ${VERSION} 安装完成"
!define MUI_FINISHPAGE_TEXT "Pearl 已安装到当前用户目录。$\r$\n用户数据位于 %LOCALAPPDATA%\Pearl，安装与升级不会修改或删除其中的数据库、登录态与播放队列。"
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "SimpChinese"
!insertmacro MUI_LANGUAGE "English"

Section "Pearl 主程序（必需）" SecMain
  SectionIn RO
  SetOutPath "$INSTDIR"
  ; Upgrade: replace binaries only; user data dir is never referenced here.
  Delete "$INSTDIR\pearl.exe"
  File "${STAGE}\pearl.exe"
  File "${STAGE}\WebView2Loader.dll"
  File "${STAGE}\README.txt"
  WriteUninstaller "$INSTDIR\uninstall.exe"

  CreateDirectory "$SMPROGRAMS\Pearl"
  CreateShortcut "$SMPROGRAMS\Pearl\Pearl.lnk" "$INSTDIR\pearl.exe"
  CreateShortcut "$SMPROGRAMS\Pearl\卸载 Pearl.lnk" "$INSTDIR\uninstall.exe"

  WriteRegStr HKCU "Software\Pearl" "InstallDir" "$INSTDIR"
  WriteRegStr HKCU "Software\Pearl" "Version" "${VERSION}"
  !define UNKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\Pearl"
  WriteRegStr HKCU "${UNKEY}" "DisplayName" "Pearl"
  WriteRegStr HKCU "${UNKEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNKEY}" "Publisher" "Pearl"
  WriteRegStr HKCU "${UNKEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNKEY}" "DisplayIcon" "$INSTDIR\pearl.exe"
  WriteRegStr HKCU "${UNKEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${UNKEY}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKCU "${UNKEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNKEY}" "NoRepair" 1
  WriteRegDWORD HKCU "${UNKEY}" "EstimatedSize" 11000
SectionEnd

Section "桌面快捷方式（可选）" SecDesktop
  CreateShortcut "$DESKTOP\Pearl.lnk" "$INSTDIR\pearl.exe"
SectionEnd

!insertmacro MUI_FUNCTION_DESCRIPTION_BEGIN
  !insertmacro MUI_DESCRIPTION_TEXT ${SecMain} "安装 Pearl 到当前用户目录 %LOCALAPPDATA%\Programs\Pearl（无需管理员权限）。安装/升级不会修改或删除用户数据 %LOCALAPPDATA%\Pearl（数据库、登录态、播放队列、日志）。"
  !insertmacro MUI_DESCRIPTION_TEXT ${SecDesktop} "在桌面创建 Pearl 快捷方式（可选）。"
!insertmacro MUI_FUNCTION_DESCRIPTION_END

Section "Uninstall"
  Delete "$DESKTOP\Pearl.lnk"
  Delete "$SMPROGRAMS\Pearl\Pearl.lnk"
  Delete "$SMPROGRAMS\Pearl\卸载 Pearl.lnk"
  RMDir "$SMPROGRAMS\Pearl"
  Delete "$INSTDIR\pearl.exe"
  Delete "$INSTDIR\WebView2Loader.dll"
  Delete "$INSTDIR\README.txt"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
  DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Pearl"
  DeleteRegKey HKCU "Software\Pearl"
  ; User data (%LOCALAPPDATA%\Pearl) is kept by default. Silent uninstall
  ; always keeps it; interactive uninstall asks with default = No.
  IfSilent pearl_keep_data
  MessageBox MB_YESNO|MB_ICONQUESTION|MB_DEFBUTTON2 "是否同时删除 Pearl 用户数据？$\r$\n位置：%LOCALAPPDATA%\Pearl（数据库、登录态 cookies、播放队列、日志）$\r$\n默认保留（选择「否」即保留，可继续使用或重装后恢复）。" IDNO pearl_keep_data
  RMDir /r "$LOCALAPPDATA\Pearl"
pearl_keep_data:
SectionEnd
