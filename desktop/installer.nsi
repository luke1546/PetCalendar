Unicode true
!include MUI2.nsh
!include FileFunc.nsh
!include WordFunc.nsh
!define VERSION "4.1.6"
!ifndef APP_DIRECTORY
  !define APP_DIRECTORY "..\dist\app"
!endif
!ifdef QA_BUILD
  !define PRODUCT "PetCalendarDesktopQA"
  !define LINK "펫 캘린더 QA"
  !define OLD_LINK "업무 캘린더 QA"
  !ifndef OUTPUT_FILE
    !define OUTPUT_FILE "..\dist\PetCalendar-Setup-QA-Final.exe"
  !endif
!else
  !define PRODUCT "PetCalendarDesktop"
  !define LINK "펫 캘린더"
  !define OLD_LINK "업무 캘린더"
  !ifndef OUTPUT_FILE
    !define OUTPUT_FILE "..\dist\PetCalendar-Setup.exe"
  !endif
!endif
OutFile "${OUTPUT_FILE}"
Name "펫 캘린더"
InstallDir "$LOCALAPPDATA\Programs\PetCalendar"
InstallDirRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\${PRODUCT}" "InstallLocation"
RequestExecutionLevel user
SetCompressor /SOLID lzma
BrandingText "펫 캘린더"
Icon "..\calendar.ico"
VIProductVersion "4.1.6.0"
VIAddVersionKey /LANG=1042 "ProductName" "펫 캘린더"
VIAddVersionKey /LANG=1042 "FileDescription" "펫 캘린더 설치"
VIAddVersionKey /LANG=1042 "FileVersion" "4.1.6.0"
VIAddVersionKey /LANG=1042 "LegalCopyright" "PetCalendar"
!define MUI_ABORTWARNING
!define MUI_FINISHPAGE_RUN "$INSTDIR\PetCalendar.exe"
!define MUI_FINISHPAGE_RUN_FUNCTION LaunchCalendar
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!define MUI_PAGE_CUSTOMFUNCTION_SHOW ShowShortcutOptions
!define MUI_PAGE_CUSTOMFUNCTION_LEAVE SaveShortcutOptions
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_LANGUAGE "Korean"
Var DataDir
Var Staged
Var Previous
Var AutoStart
Var DesktopShortcut
Var AutoStartCheck
Var DesktopShortcutCheck
Var Updating
Var UpdateRestart
!macro CleanPayload Directory
  Delete "${Directory}\PetCalendar.exe"
  Delete "${Directory}\PetCalendar.exe.config"
  Delete "${Directory}\RemovePetCalendar.exe"
  Delete "${Directory}\calendar.ico"
  Delete "${Directory}\notification.wav"
  Delete "${Directory}\public\index.html"
  Delete "${Directory}\public\app.mjs"
  Delete "${Directory}\public\model.mjs"
  Delete "${Directory}\public\styles.css"
  Delete "${Directory}\public\icon.svg"
  Delete "${Directory}\public\holidays.json"
  Delete "${Directory}\public\tour-cat.png"
  Delete "${Directory}\EMOJI-LICENSE.md"
  Delete "${Directory}\FONT-LICENSE.md"
  Delete "${Directory}\webview2\Microsoft.Web.WebView2.Core.dll"
  Delete "${Directory}\webview2\Microsoft.Web.WebView2.WinForms.dll"
  Delete "${Directory}\webview2\WebView2Loader.dll"
  Delete "${Directory}\webview2\LICENSE.txt"
  Delete "${Directory}\webview2\source.json"
  RMDir "${Directory}\public"
  RMDir "${Directory}\webview2"
  RMDir "${Directory}"
!macroend
Function LaunchCalendar
  Exec '"$INSTDIR\PetCalendar.exe" --data-dir "$DataDir"'
FunctionEnd
Function ShowShortcutOptions
  IfRebootFlag done
  ${NSD_CreateCheckbox} 120u 110u 195u 12u "시작프로그램에 등록하기"
  Pop $AutoStartCheck
  SetCtlColors $AutoStartCheck "${MUI_TEXTCOLOR}" "${MUI_BGCOLOR}"
  ${NSD_Check} $AutoStartCheck
  ${NSD_CreateCheckbox} 120u 130u 195u 12u "바탕화면에 바로가기 만들기"
  Pop $DesktopShortcutCheck
  SetCtlColors $DesktopShortcutCheck "${MUI_TEXTCOLOR}" "${MUI_BGCOLOR}"
  ${NSD_Check} $DesktopShortcutCheck
done:
FunctionEnd
Function SaveShortcutOptions
  IfRebootFlag done
  ${NSD_GetState} $AutoStartCheck $AutoStart
  ${NSD_GetState} $DesktopShortcutCheck $DesktopShortcut
  Call ApplyShortcuts
done:
FunctionEnd
Function ApplyShortcuts
  ${If} $DesktopShortcut == ${BST_CHECKED}
    CreateShortcut "$DESKTOP\${LINK}.lnk" "$INSTDIR\PetCalendar.exe" '--data-dir "$DataDir"' "$INSTDIR\PetCalendar.exe" 0
  ${Else}
    Delete "$DESKTOP\${LINK}.lnk"
  ${EndIf}
  ${If} $AutoStart == ${BST_CHECKED}
    CreateShortcut "$SMSTARTUP\${LINK}.lnk" "$INSTDIR\PetCalendar.exe" '--data-dir "$DataDir"' "$INSTDIR\PetCalendar.exe" 0
  ${Else}
    Delete "$SMSTARTUP\${LINK}.lnk"
  ${EndIf}
FunctionEnd
Function .onInit
  SetShellVarContext current
  System::Call 'kernel32::CreateMutexW(p 0, i 0, w "Local\PetCalendarInstaller-${PRODUCT}") p.r0 ?e'
  Pop $R1
  ${If} $0 = 0
  ${OrIf} $R1 = 183
    MessageBox MB_OK|MB_ICONEXCLAMATION "다른 펫 캘린더 설치가 진행 중입니다." /SD IDOK
    SetErrorLevel 1
    Abort
  ${EndIf}
  ${GetParameters} $R0
  ${GetOptions} $R0 "/UPDATE=" $Updating
  ${If} $Updating == 1
    ReadRegStr $INSTDIR HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\${PRODUCT}" "InstallLocation"
    ReadRegStr $DataDir HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\${PRODUCT}" "DataDir"
    ReadRegStr $R1 HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\${PRODUCT}" "DisplayVersion"
    ${VersionCompare} "${VERSION}" "$R1" $R2
    ${If} $R1 == ""
    ${OrIf} $R2 != 1
    ${OrIf} $DataDir == ""
    ${OrIf} $INSTDIR == ""
    ${OrIfNot} ${FileExists} "$INSTDIR\PetCalendar.exe"
      SetErrorLevel 1
      Abort
    ${EndIf}
    SetSilent silent
    Return
  ${EndIf}
  StrCpy $AutoStart ${BST_CHECKED}
  StrCpy $DesktopShortcut ${BST_CHECKED}
  ReadRegStr $R0 HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\${PRODUCT}" "InstallLocation"
!ifndef QA_BUILD
  StrCmp $R0 "" 0 known_install
  ReadRegStr $R0 HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\WorkCalendarDesktop" "InstallLocation"
!endif
  StrCmp $R0 "" check_desktop known_install
check_desktop:
  IfFileExists "$DESKTOP\${LINK}.lnk" known_install 0
  IfFileExists "$DESKTOP\${OLD_LINK}.lnk" known_install startup_done
known_install:
  IfFileExists "$SMSTARTUP\${LINK}.lnk" startup_done 0
  IfFileExists "$SMSTARTUP\${OLD_LINK}.lnk" startup_done startup_disabled
startup_disabled:
  StrCpy $AutoStart ${BST_UNCHECKED}
startup_done:
  StrCpy $DataDir "$LOCALAPPDATA\PetCalendar\data"
  ReadRegStr $R1 HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\${PRODUCT}" "DataDir"
!ifndef QA_BUILD
  StrCmp $R1 "" 0 use_registered_data
  ReadRegStr $R1 HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\WorkCalendarDesktop" "DataDir"
  StrCmp $R1 "$LOCALAPPDATA\WorkCalendar\data" data_ready
!endif
!ifndef QA_BUILD
use_registered_data:
!endif
  StrCmp $R1 "" data_ready
  StrCpy $DataDir $R1
data_ready:
  ${GetParameters} $R0
  StrCpy $R1 ""
  ${GetOptions} $R0 "/DATA=" $R1
  StrCmp $R1 "" +2
    StrCpy $DataDir $R1
FunctionEnd
Section "펫 캘린더" Main
  InitPluginsDir
  StrCpy $Staged "$INSTDIR\.install-staging"
  SetOutPath "$Staged"
  ClearErrors
  File /r "${APP_DIRECTORY}\*.*"
  IfErrors staging_failed
  ExecWait '"$Staged\PetCalendar.exe" --data-dir "$DataDir" --validate-install --silent' $0
  IfErrors staging_failed
  StrCmp $0 0 staging_ok
staging_failed:
  StrCmp $Updating 1 update_failed
  MessageBox MB_OK|MB_ICONSTOP "필수 실행 구성 요소를 확인하지 못했습니다. .NET Framework 4.8 설치 상태를 확인해 주세요." /SD IDOK
  Abort
staging_ok:
  StrCpy $UpdateRestart 1
  ExecWait '"$Staged\PetCalendar.exe" --data-dir "$DataDir" --prepare-install --silent' $0
  ${If} ${Errors}
  ${OrIf} $0 != 0
    StrCmp $Updating 1 update_failed
    MessageBox MB_OK|MB_ICONSTOP "기존 캘린더의 저장·종료를 완료하지 못했습니다. 기존 기록은 보존했습니다." /SD IDOK
    Abort
  ${EndIf}
  StrCpy $Previous "$PLUGINSDIR\previous"
  CreateDirectory "$Previous"
  ${If} ${FileExists} "$INSTDIR\PetCalendar.exe"
    ClearErrors
    CopyFiles /SILENT /FILESONLY "$INSTDIR\*.*" "$Previous"
    ${If} ${Errors}
      StrCmp $Updating 1 update_failed
      MessageBox MB_OK|MB_ICONSTOP "기존 설치 파일을 백업하지 못했습니다." /SD IDOK
      Abort
    ${EndIf}
  ${EndIf}
  CreateDirectory "$INSTDIR"
  SetOutPath "$INSTDIR"
  ClearErrors
  File /r "${APP_DIRECTORY}\*.*"
  IfErrors install_failed
  ExecWait '"$INSTDIR\PetCalendar.exe" --data-dir "$DataDir" --validate-install --silent' $0
  IfErrors install_failed
  StrCmp $0 0 install_ok
install_failed:
  CopyFiles /SILENT "$Previous\*.*" "$INSTDIR"
  ExecWait '"$Staged\PetCalendar.exe" --data-dir "$DataDir" --rollback-install --silent'
  StrCmp $Updating 1 update_failed
  MessageBox MB_OK|MB_ICONSTOP "설치하지 못했습니다. 기존 기록과 바로가기를 복원했습니다." /SD IDOK
  Abort
install_ok:
  !insertmacro CleanPayload "$Staged"
  ${If} $Updating != 1
    CreateDirectory "$SMPROGRAMS\${LINK}"
    CreateShortcut "$SMPROGRAMS\${LINK}\${LINK}.lnk" "$INSTDIR\PetCalendar.exe" '--data-dir "$DataDir"' "$INSTDIR\PetCalendar.exe" 0
    ${If} ${Silent}
      Call ApplyShortcuts
    ${EndIf}
  ${EndIf}
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\${PRODUCT}" "DisplayName" "펫 캘린더"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\${PRODUCT}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\${PRODUCT}" "Publisher" "PetCalendar"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\${PRODUCT}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\${PRODUCT}" "DisplayIcon" "$INSTDIR\PetCalendar.exe,0"
!ifdef QA_BUILD
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\${PRODUCT}" "UninstallString" '$\"$INSTDIR\RemovePetCalendar.exe$\" --qa'
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\${PRODUCT}" "QuietUninstallString" '$\"$INSTDIR\RemovePetCalendar.exe$\" --qa /S'
!else
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\${PRODUCT}" "UninstallString" '$\"$INSTDIR\RemovePetCalendar.exe$\"'
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\${PRODUCT}" "QuietUninstallString" '$\"$INSTDIR\RemovePetCalendar.exe$\" /S'
!endif
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\${PRODUCT}" "DataDir" "$DataDir"
  WriteRegDWORD HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\${PRODUCT}" "NoModify" 1
  WriteRegDWORD HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\${PRODUCT}" "NoRepair" 1
  ExecWait '"$INSTDIR\PetCalendar.exe" --data-dir "$DataDir" --finish-display-rename "${OLD_LINK}" --silent' $0
!ifndef QA_BUILD
  ExecWait '"$INSTDIR\PetCalendar.exe" --data-dir "$DataDir" --finish-brand-upgrade --silent' $0
  StrCmp $0 0 +2
    MessageBox MB_OK|MB_ICONEXCLAMATION "새 캘린더는 설치했지만 이전 설치 파일을 정리하지 못했습니다. 사용자 기록은 보존했습니다." /SD IDOK
!endif
  ${If} $Updating == 1
    Call LaunchCalendar
  ${EndIf}
  Goto done
update_failed:
  !insertmacro CleanPayload "$Staged"
  ${If} $UpdateRestart == 1
    Call LaunchCalendar
    MessageBox MB_OK|MB_ICONEXCLAMATION "펫 캘린더를 업데이트하지 못했습니다. 기존 설치로 다시 열었습니다."
  ${EndIf}
  SetErrorLevel 1
  Abort
done:
SectionEnd
