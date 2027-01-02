; Kordwin P9-R18 中文安装器（NSIS，per-user，无需管理员）
; 静默安装/升级：/S /D=目录（/D= 必须最后）；静默卸载：/S
Unicode true
!include "MUI2.nsh"
!include "LogicLib.nsh"
!include "nsDialogs.nsh"

!ifndef VERSION
  !define VERSION "0.1.0"
!endif
!ifndef STAGE
  !error "STAGE define is required"
!endif
!ifndef OUTFILE
  !define OUTFILE "out\kordwin-setup-p9-r18.exe"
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
BrandingText "Kordwin ${VERSION} · 中文安装向导"

!define MUI_ABORTWARNING
!define MUI_ICON "..\windows\kordwin.ico"
!define MUI_UNICON "..\windows\kordwin.ico"
!define MUI_HEADERIMAGE
!define MUI_HEADERIMAGE_BITMAP "kordwin-header.bmp"
!define MUI_WELCOMEFINISHPAGE_BITMAP "kordwin-welcome.bmp"
!define MUI_WELCOMEPAGE_TITLE "欢迎安装 Kordwin"
!define MUI_WELCOMEPAGE_TEXT "Kordwin 是一款第三方、非官方的 YouTube Music 桌面音乐播放器。$\r$\n$\r$\n本向导将把 Kordwin 安装到当前用户目录（默认 %LOCALAPPDATA%\Programs\Kordwin，无需管理员权限），不会修改或删除已有用户数据。$\r$\n$\r$\n点击「下一步」继续。"
!define MUI_LICENSEPAGE_TEXT_TOP "请阅读 Kordwin 许可证与第三方组件声明；接受后继续安装。"
!define MUI_LICENSEPAGE_CHECKBOX
!define MUI_FINISHPAGE_TITLE "Kordwin ${VERSION} 安装完成"
!define MUI_FINISHPAGE_TEXT "Kordwin 已安装完成。$\r$\n$\r$\n用户数据位于 %LOCALAPPDATA%\Kordwin（数据库、登录态、日志、代理配置），安装、覆盖升级与卸载都不会删除其中的用户数据。$\r$\n$\r$\n勾选下方选项可立即启动 Kordwin。"
!define MUI_FINISHPAGE_RUN "$INSTDIR\kordwin.exe"
!define MUI_FINISHPAGE_RUN_TEXT "立即运行 Kordwin"
!define MUI_FINISHPAGE_RUN_NOTCHECKED

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_LICENSE "${STAGE}\LICENSE.txt"
!insertmacro MUI_PAGE_DIRECTORY
Page custom OptionsPage OptionsLeave
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "SimpChinese"

Var DesktopShortcutCheckbox
Var DesktopShortcutState
Var OptionsDialog
Var PrevVersion

Function .onInit
  ReadRegStr $PrevVersion HKCU "Software\Kordwin" "Version"
  ${If} $PrevVersion != ""
    IfSilent kordwin_upgrade_ok
    MessageBox MB_OKCANCEL|MB_ICONINFORMATION "检测到已安装 Kordwin $PrevVersion。$\r$\n$\r$\n覆盖升级只替换程序文件，将保留 %LOCALAPPDATA%\Kordwin 中的数据库、登录态、日志与代理配置（用户数据不会被删除）。$\r$\n$\r$\n点击「确定」继续升级，点击「取消」退出。" IDOK kordwin_upgrade_ok
    Abort
  ${EndIf}
kordwin_upgrade_ok:
FunctionEnd

Function OptionsPage
  !insertmacro MUI_HEADER_TEXT "安装选项" "选择是否创建桌面快捷方式。"
  nsDialogs::Create 1018
  Pop $OptionsDialog
  ${If} $OptionsDialog == error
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
  ${NSD_CreateLabel} 0u 26u 100% 42u "Kordwin 安装在当前用户目录，无需管理员权限。桌面快捷方式为可选项；卸载程序时不会删除 %LOCALAPPDATA%\Kordwin 中的用户数据。"
  Pop $0
  nsDialogs::Show
FunctionEnd

Function OptionsLeave
  ${NSD_GetState} $DesktopShortcutCheckbox $DesktopShortcutState
FunctionEnd

Section "Kordwin 主程序（必需）" SecMain
  SectionIn RO
  SetOutPath "$INSTDIR"
  CreateDirectory "$INSTDIR\LICENSES"
  Delete "$INSTDIR\kordwin.exe"
  File "${STAGE}\kordwin.exe"
  File "${STAGE}\README.txt"
  File "${STAGE}\LICENSE.txt"
  File "${STAGE}\ATTRIBUTION.md"
  File "${STAGE}\LICENSES\CirrusMusic-MIT.txt"
  File "${STAGE}\LICENSES\m3shapes-Apache-2.0.txt"
  File "${STAGE}\yt_solver_NOTICE.txt"
  File "${STAGE}\yt_solver_UNLICENSE.txt"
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
SectionEnd

Section "桌面快捷方式（可选）" SecDesktop
  ${If} $DesktopShortcutState != "0"
    CreateShortcut "$DESKTOP\Kordwin.lnk" "$INSTDIR\kordwin.exe" "" "$INSTDIR\kordwin.exe" 0
  ${EndIf}
SectionEnd

Section "Uninstall"
  Delete "$DESKTOP\Kordwin.lnk"
  Delete "$SMPROGRAMS\Kordwin\Kordwin.lnk"
  Delete "$SMPROGRAMS\Kordwin\卸载 Kordwin.lnk"
  RMDir "$SMPROGRAMS\Kordwin"
  Delete "$INSTDIR\kordwin.exe"
  Delete "$INSTDIR\README.txt"
  Delete "$INSTDIR\LICENSE.txt"
  Delete "$INSTDIR\ATTRIBUTION.md"
  Delete "$INSTDIR\LICENSES\CirrusMusic-MIT.txt"
  Delete "$INSTDIR\LICENSES\m3shapes-Apache-2.0.txt"
  RMDir "$INSTDIR\LICENSES"
  Delete "$INSTDIR\yt_solver_NOTICE.txt"
  Delete "$INSTDIR\yt_solver_UNLICENSE.txt"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
  DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Kordwin"
  DeleteRegKey HKCU "Software\Kordwin"
  IfSilent kordwin_keep_data
  MessageBox MB_YESNO|MB_ICONQUESTION|MB_DEFBUTTON2 "是否同时删除 Kordwin 用户数据？$\r$\n位置：%LOCALAPPDATA%\Kordwin（数据库、登录态 cookies、播放队列、日志、代理配置）$\r$\n默认保留（选择「否」即保留，可继续使用或重装后恢复）。" IDNO kordwin_keep_data
  RMDir /r "$LOCALAPPDATA\Kordwin"
kordwin_keep_data:
SectionEnd
