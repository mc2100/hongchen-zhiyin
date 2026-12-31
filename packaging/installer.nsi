; 红尘之音 0.1.0 — Windows 安装程序（NSIS 3 / Unicode）
;
; 编译前请把 jiyin.exe、LICENSE、使用说明.txt、icon.ico 放到本目录，
; 或直接运行 scripts\build-release.ps1 自动准备并打包。
; 默认装到当前用户的 %LOCALAPPDATA%\Programs\HongChenZhiYin，不需要管理员权限。

Unicode true

!include "MUI2.nsh"

!define APP_NAME "红尘之音"
!define APP_NAME_EN "Hongchen Zhiyin"
!define APP_VERSION "0.1.0"
!define APP_PUBLISHER "红尘之音"
!define UNINST_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\HongChenZhiYin"
!define APP_KEY "Software\HongChenZhiYin"

Name "${APP_NAME} ${APP_VERSION}"
OutFile "HongChenZhiYin-v0.1.0-win-x64-Setup.exe"
InstallDir "$LOCALAPPDATA\Programs\HongChenZhiYin"
InstallDirRegKey HKCU "${APP_KEY}" "InstallDir"
RequestExecutionLevel user
Icon "icon.ico"
UninstallIcon "icon.ico"

VIProductVersion "0.1.0.0"
VIAddVersionKey /LANG=2052 "ProductName" "红尘之音"
VIAddVersionKey /LANG=2052 "FileDescription" "红尘之音 0.1.0 安装程序"
VIAddVersionKey /LANG=2052 "FileVersion" "0.1.0.0"
VIAddVersionKey /LANG=2052 "ProductVersion" "0.1.0"
VIAddVersionKey /LANG=2052 "CompanyName" "红尘之音"
VIAddVersionKey /LANG=2052 "LegalCopyright" "Copyright (C) 2026 红尘之音 contributors"

!define MUI_ABORTWARNING
!define MUI_ICON "icon.ico"
!define MUI_UNICON "icon.ico"
!define MUI_WELCOMEPAGE_TITLE "欢迎安装 ${APP_NAME} ${APP_VERSION}"
!define MUI_WELCOMEPAGE_TEXT "红尘之音是一款本地优先、可扩展的 Rust + GPUI 桌面音乐播放器。$\r$\n$\r$\n安装程序会把红尘之音装到你的用户目录（不需要管理员权限），并在开始菜单创建快捷方式。你的设置、插件、曲库和缓存不会被安装程序改动。$\r$\n$\r$\n本版本为纯净版，不包含预装插件、样式包或用户数据，可在“插件”页按需下载。$\r$\n$\r$\n点击「下一步」继续。"
!define MUI_COMPONENTSPAGE_TEXT_TOP "选择要安装的组件："
!define MUI_DIRECTORYPAGE_TEXT_TOP "选择红尘之音的安装位置："
!define MUI_FINISHPAGE_RUN "$INSTDIR\jiyin.exe"
!define MUI_FINISHPAGE_RUN_TEXT "立即运行红尘之音"
!define MUI_FINISHPAGE_TITLE "安装完成"
!define MUI_FINISHPAGE_TEXT "红尘之音 ${APP_VERSION} 已安装完成。$\r$\n$\r$\n开始菜单和桌面（如勾选）已创建快捷方式；以后想卸载，可在「设置 → 应用」里找到「红尘之音」，或运行安装目录下的 uninstall.exe。卸载不会删除 %APPDATA%\jiyin 里的个人数据。"

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH

!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES

!insertmacro MUI_LANGUAGE "SimpChinese"

LangString DESC_MAIN ${LANG_SIMPCHINESE} "红尘之音主程序（必需，纯净化，不含预装插件与用户数据）。"
LangString DESC_DESKTOP ${LANG_SIMPCHINESE} "在桌面创建「红尘之音」快捷方式。"

Section "红尘之音主程序（必需）" SEC_MAIN
  SectionIn RO

  ; 正在运行时 exe 被占用，File 会失败——先提示并自动关闭旧进程
  nsExec::ExecToStack 'cmd /c tasklist /FI "IMAGENAME eq jiyin.exe" /NH | find /I "jiyin.exe"'
  Pop $0
  Pop $1
  StrCmp $0 "0" 0 not_running
    MessageBox MB_OKCANCEL|MB_ICONEXCLAMATION "检测到红尘之音正在运行。$\r$\n安装前需要先关闭它，是否现在自动关闭（未保存的播放进度会丢失）？" IDOK do_kill
    Abort "安装已取消。"
  do_kill:
    nsExec::ExecToStack 'cmd /c taskkill /IM jiyin.exe /F'
    Pop $0
    Pop $1
    Sleep 600
  not_running:

  SetOutPath "$INSTDIR"
  File "jiyin.exe"
  File "LICENSE"
  File "使用说明.txt"
  WriteUninstaller "$INSTDIR\uninstall.exe"

  SetShellVarContext current
  CreateDirectory "$SMPROGRAMS\红尘之音"
  CreateShortcut "$SMPROGRAMS\红尘之音\红尘之音.lnk" "$INSTDIR\jiyin.exe" "" "$INSTDIR\jiyin.exe" 0
  CreateShortcut "$SMPROGRAMS\红尘之音\卸载 红尘之音.lnk" "$INSTDIR\uninstall.exe" "" "$INSTDIR\uninstall.exe" 0

  ; 控制面板「应用和功能」的卸载条目
  WriteRegStr HKCU "${APP_KEY}" "InstallDir" "$INSTDIR"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayName" "${APP_NAME}"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayVersion" "${APP_VERSION}"
  WriteRegStr HKCU "${UNINST_KEY}" "Publisher" "${APP_PUBLISHER}"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayIcon" "$INSTDIR\jiyin.exe,0"
  WriteRegStr HKCU "${UNINST_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINST_KEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${UNINST_KEY}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKCU "${UNINST_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINST_KEY}" "NoRepair" 1
  WriteRegDWORD HKCU "${UNINST_KEY}" "EstimatedSize" 32000
SectionEnd

Section "桌面快捷方式" SEC_DESKTOP
  SetShellVarContext current
  CreateShortcut "$DESKTOP\红尘之音.lnk" "$INSTDIR\jiyin.exe" "" "$INSTDIR\jiyin.exe" 0
SectionEnd

Section "Uninstall"
  SetShellVarContext current
  Delete "$DESKTOP\红尘之音.lnk"
  Delete "$SMPROGRAMS\红尘之音\红尘之音.lnk"
  Delete "$SMPROGRAMS\红尘之音\卸载 红尘之音.lnk"
  RMDir "$SMPROGRAMS\红尘之音"
  Delete "$INSTDIR\jiyin.exe"
  Delete "$INSTDIR\LICENSE"
  Delete "$INSTDIR\使用说明.txt"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
  DeleteRegKey HKCU "${UNINST_KEY}"
  DeleteRegKey HKCU "${APP_KEY}"
SectionEnd

!insertmacro MUI_FUNCTION_DESCRIPTION_BEGIN
  !insertmacro MUI_DESCRIPTION_TEXT ${SEC_MAIN} $(DESC_MAIN)
  !insertmacro MUI_DESCRIPTION_TEXT ${SEC_DESKTOP} $(DESC_DESKTOP)
!insertmacro MUI_FUNCTION_DESCRIPTION_END
