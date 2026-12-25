Unicode true
RequestExecutionLevel user
ManifestDPIAware true
SetCompressor /SOLID lzma
!include "MUI2.nsh"
!include "x64.nsh"
!include "WinVer.nsh"

!define APP_DIR "$LOCALAPPDATA\Programs\APKDev"
!define REG_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\dev.apkdev.toolkit"
!define WEBVIEW_KEY "Software\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}"

Name "APKDev"
OutFile "${OUTPUT_FILE}"
InstallDir "${APP_DIR}"
BrandingText "APKDev ${VERSION}"
VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "APKDev"
VIAddVersionKey "FileDescription" "APKDev 安装程序"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "APKDev"

!define MUI_ICON "${APP_ICON}"
!define MUI_UNICON "${APP_ICON}"
!define MUI_WELCOMEPAGE_TEXT "将为当前用户安装 APKDev，并创建开始菜单和桌面快捷方式。$\r$\n$\r$\n安装位置$\r$\n$INSTDIR$\r$\n$\r$\n更新前请先关闭正在运行的 APKDev。"
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "SimpChinese"

Function .onInit
  StrCpy $INSTDIR "${APP_DIR}"
  ; Windows 11 on ARM64 supports x64 user-mode applications through emulation.
  ${If} ${IsNativeARM64}
    ${IfNot} ${AtLeastWin11}
      MessageBox MB_ICONSTOP|MB_OK "ARM64 设备需要 Windows 11 或更高版本才能运行此 x64 应用。" /SD IDOK
      Abort
    ${EndIf}
  ${ElseIfNot} ${IsNativeAMD64}
  ${OrIfNot} ${AtLeastWin10}
    MessageBox MB_ICONSTOP|MB_OK "此安装包支持 Windows 10/11 x64 和 Windows 11 ARM64。" /SD IDOK
    Abort
  ${EndIf}

  ; The machine-wide WebView2 registration lives in the 32-bit registry view.
  SetRegView 32
  ReadRegStr $0 HKLM "${WEBVIEW_KEY}" "pv"
  ${If} $0 == ""
  ${OrIf} $0 == "0.0.0.0"
    ReadRegStr $0 HKCU "${WEBVIEW_KEY}" "pv"
    ${If} $0 == ""
    ${OrIf} $0 == "0.0.0.0"
      MessageBox MB_YESNO|MB_ICONINFORMATION|MB_DEFBUTTON2 "未检测到 Microsoft Edge WebView2 运行时。可以继续安装 APKDev，打开桌面界面前请先安装该运行时。$\r$\n$\r$\n现在打开微软官方下载页吗？" /SD IDNO IDNO skip
      ExecShell "open" "https://developer.microsoft.com/microsoft-edge/webview2/consumer/"
    ${EndIf}
  ${EndIf}
  skip:
  SetRegView 64
FunctionEnd

Var Stage
Var Previous

!macro Assets action
  !insertmacro ${action} "APKDev.exe"
  !ifdef NOTICES_FILE
    !insertmacro ${action} "THIRD_PARTY_NOTICES.txt"
  !endif
  !ifdef LICENSE_FILE
    !insertmacro ${action} "LICENSE.txt"
  !endif
  !ifdef WEBVIEW_DLL
    !insertmacro ${action} "WebView2Loader.dll"
  !endif
  !insertmacro ${action} "Uninstall.exe"
!macroend

; Check all staged files and locks before moving anything out of the way.
!macro Preflight item
  IfFileExists "$Stage\${item}" 0 cleanup
  ${If} ${FileExists} "$INSTDIR\${item}"
    StrCmp $Previous "$INSTDIR" 0 cleanup
    FileOpen $0 "$INSTDIR\${item}" a
    IfErrors cleanup
    FileClose $0
  ${EndIf}
!macroend

!macro Commit item
  ${If} ${FileExists} "$INSTDIR\${item}"
    Rename "$INSTDIR\${item}" "$Stage\old.${item}"
    IfErrors rollback
  ${EndIf}
  Rename "$Stage\${item}" "$INSTDIR\${item}"
  IfErrors rollback
!macroend

!macro Restore item
  ${IfNot} ${FileExists} "$Stage\${item}"
    Delete "$INSTDIR\${item}"
  ${EndIf}
  ${If} ${FileExists} "$Stage\old.${item}"
    Rename "$Stage\old.${item}" "$INSTDIR\${item}"
  ${EndIf}
!macroend

!macro RemoveStaged item
  Delete "$Stage\${item}"
!macroend

!macro RemoveBackup item
  Delete "$Stage\old.${item}"
!macroend

!macro Shortcut folder marker
  ${IfNot} ${FileExists} "${folder}\APKDev.lnk"
    ClearErrors
    CreateShortCut "${folder}\APKDev.lnk" "$INSTDIR\APKDev.exe"
    ${IfNot} ${Errors}
      WriteRegDWORD HKCU "${REG_KEY}" "${marker}" 1
    ${EndIf}
  ${EndIf}
!macroend

Section "APKDev"
  SetShellVarContext current
  ReadRegStr $Previous HKCU "${REG_KEY}" "InstallLocation"
  ${If} $Previous != ""
  ${AndIf} $Previous != "$INSTDIR"
    Abort "请先卸载其他目录中的 APKDev。"
  ${EndIf}
  ClearErrors
  SetOutPath "$INSTDIR"
  IfErrors failed
  GetTempFileName $Stage "$INSTDIR"
  IfErrors failed
  Delete "$Stage"
  SetOutPath "$Stage"
  IfErrors failed
  SetOverwrite try
  File /oname=APKDev.exe "${APP_EXE}"
  !ifdef NOTICES_FILE
    File /oname=THIRD_PARTY_NOTICES.txt "${NOTICES_FILE}"
  !endif
  !ifdef LICENSE_FILE
    File /oname=LICENSE.txt "${LICENSE_FILE}"
  !endif
  !ifdef WEBVIEW_DLL
    File /oname=WebView2Loader.dll "${WEBVIEW_DLL}"
  !endif
  WriteUninstaller "$Stage\Uninstall.exe"
  SetOutPath "$INSTDIR"
  IfErrors cleanup

  !insertmacro Assets Preflight
  !insertmacro Assets Commit
  WriteRegStr HKCU "${REG_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${REG_KEY}" "DisplayName" "APKDev"
  WriteRegStr HKCU "${REG_KEY}" "DisplayIcon" "$INSTDIR\APKDev.exe"
  WriteRegStr HKCU "${REG_KEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegDWORD HKCU "${REG_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${REG_KEY}" "NoRepair" 1
  IfErrors registration_failed
  WriteRegStr HKCU "${REG_KEY}" "DisplayVersion" "${VERSION}"
  IfErrors registration_failed

  !insertmacro Shortcut "$SMPROGRAMS" MenuLink
  !insertmacro Shortcut "$DESKTOP" DesktopLink
  !insertmacro Assets RemoveBackup
  RMDir "$Stage"
  Goto done

  registration_failed:
    StrCmp $Previous "" 0 rollback
    DeleteRegKey HKCU "${REG_KEY}"
  rollback:
    !insertmacro Assets Restore
  cleanup:
    !insertmacro Assets RemoveStaged
    ClearErrors
    RMDir "$Stage"
    IfErrors 0 failed
    MessageBox MB_ICONEXCLAMATION|MB_OK "请检查保留的文件目录：$Stage" /SD IDOK
  failed:
    Abort "安装未完成。请关闭 APKDev，检查目录权限和同名文件，然后重新安装。"
  done:
SectionEnd

Function un.onInit
  SetRegView 64
  StrCpy $INSTDIR "${APP_DIR}"
  ReadRegStr $0 HKCU "${REG_KEY}" "InstallLocation"
  StrCmp $0 "$INSTDIR" +2
  Abort "未找到当前用户的 APKDev 安装记录。"
FunctionEnd

!macro RemoveShortcut folder marker
  ReadRegDWORD $0 HKCU "${REG_KEY}" "${marker}"
  StrCmp $0 1 0 +2
  Delete "${folder}\APKDev.lnk"
!macroend

!macro RemoveAsset item
  ${If} ${FileExists} "$INSTDIR\${item}"
    Delete "$INSTDIR\${item}"
    IfErrors busy
  ${EndIf}
!macroend

Section "Uninstall"
  SetShellVarContext current
  retry:
    ClearErrors
    !insertmacro Assets RemoveAsset
    !insertmacro RemoveShortcut "$SMPROGRAMS" MenuLink
    !insertmacro RemoveShortcut "$DESKTOP" DesktopLink
    DeleteRegKey HKCU "${REG_KEY}"
    RMDir "$INSTDIR"
    Goto done
  busy:
    MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "无法删除应用文件。请关闭 APKDev 并检查目录权限，然后重试。" /SD IDCANCEL IDRETRY retry
    Abort "卸载未完成。可稍后重新运行卸载程序。"
  done:
SectionEnd
