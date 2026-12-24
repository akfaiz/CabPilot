; The Windows installer of CabPilot. Build it with scripts\build-installer.ps1, which gives VERSION, SOURCE
; (dist\cabpilot-desktop), ASSETS (apps\desktop\assets) and OUTPUT.
;
; It installs for the current user only, so it asks for no administrator rights. It never touches the game: the
; plugin is only put beside the app, which copies it into the game when the player clicks Install.

Unicode true
!include "MUI2.nsh"
!include "x64.nsh"
!include "WinVer.nsh"
!include "FileFunc.nsh"

!define APP "CabPilot"
!define PROGRAM "cabpilot.exe"
!define PLUGIN "cabpilot_telemetry.dll"
!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${APP}"
!define WEBSITE "https://github.com/akfaiz/CabPilot"
; The name the running app holds: see apps\desktop\src\platform\single_instance.rs.
!define INSTANCE_MUTEX "Local\${APP}.Instance"
; Exit code of a silent run that found the app running.
!define EXIT_RUNNING 3

Name "${APP}"
OutFile "${OUTPUT}"
InstallDir "$LOCALAPPDATA\Programs\${APP}"
InstallDirRegKey HKCU "${UNINSTALL_KEY}" "InstallLocation"
RequestExecutionLevel user
ManifestDPIAware true
SetCompressor /SOLID lzma
BrandingText "${APP} ${VERSION}"

VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "${APP}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "FileDescription" "${APP} Setup"
VIAddVersionKey "LegalCopyright" "CabPilot contributors, GPL-3.0-or-later"

!define MUI_ICON "${ASSETS}\cabpilot.ico"
!define MUI_UNICON "${ASSETS}\cabpilot.ico"
; 164 x 314, drawn from the app icon. The path is that of this file.
!define MUI_WELCOMEFINISHPAGE_BITMAP "${__FILEDIR__}\side.bmp"
!define MUI_ABORTWARNING

; The GPL needs no consent to use the program, so its page informs and does not ask.
!define MUI_LICENSEPAGE_BUTTON "$(^NextBtn)"
!define MUI_LICENSEPAGE_TEXT_BOTTOM "$(TextLicense)"
!insertmacro MUI_PAGE_LICENSE "${SOURCE}\LICENSE.txt"
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_RUN "$INSTDIR\${PROGRAM}"
!define MUI_FINISHPAGE_TEXT_LARGE
!define MUI_FINISHPAGE_TEXT "$(TextFinish)"
!insertmacro MUI_PAGE_FINISH

!define MUI_UNCONFIRMPAGE_TEXT_TOP "$(TextUninstall)"
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_COMPONENTS
!insertmacro MUI_UNPAGE_INSTFILES

; The first is the one used where Windows has neither language.
!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "Indonesian"

LangString TextLicense ${LANG_ENGLISH} "${APP} is free software. You may use, share and change it under this license."
LangString TextLicense ${LANG_INDONESIAN} "${APP} adalah perangkat lunak bebas. Anda boleh memakai, membagikan, dan mengubahnya menurut lisensi ini."
LangString TextFinish ${LANG_ENGLISH} "Follow the checklist on the Overview page to add the plugin to your game and build your map.$\r$\n$\r$\nIf Windows Firewall asks, allow ${APP} on private networks so your tablet can connect."
LangString TextFinish ${LANG_INDONESIAN} "Ikuti daftar langkah di halaman Ringkasan untuk memasang plugin ke game dan membuat peta.$\r$\n$\r$\nJika Windows Firewall bertanya, izinkan ${APP} di jaringan privat agar tablet dapat tersambung."
LangString TextUninstall ${LANG_ENGLISH} "This removes ${APP} from your PC. If the plugin is in a game, it stays there. To take it out, cancel and choose Remove plugin on the Overview page of ${APP} first, or delete bin\win_x64\plugins\${PLUGIN} in the game's folder later."
LangString TextUninstall ${LANG_INDONESIAN} "Ini menghapus ${APP} dari PC Anda. Plugin yang terpasang di game tetap ada di sana. Untuk mencopotnya, batalkan dulu lalu pilih Copot plugin di halaman Ringkasan ${APP}, atau nanti hapus bin\win_x64\plugins\${PLUGIN} di folder game."
LangString TextRunning ${LANG_ENGLISH} "${APP} is running. Quit it from its icon in the notification area, then choose Retry."
LangString TextRunning ${LANG_INDONESIAN} "${APP} sedang berjalan. Keluar lewat ikonnya di area notifikasi, lalu pilih Coba Lagi."
LangString TextWindows ${LANG_ENGLISH} "${APP} needs 64-bit Windows 10 or newer."
LangString TextWindows ${LANG_INDONESIAN} "${APP} membutuhkan Windows 10 64-bit atau yang lebih baru."
LangString NameShortcut ${LANG_ENGLISH} "Desktop shortcut"
LangString NameShortcut ${LANG_INDONESIAN} "Pintasan di desktop"
LangString NameData ${LANG_ENGLISH} "Maps and settings"
LangString NameData ${LANG_INDONESIAN} "Peta dan pengaturan"
LangString AboutApp ${LANG_ENGLISH} "The app, the game plugin it installs for you, and the licenses."
LangString AboutApp ${LANG_INDONESIAN} "Aplikasi, plugin game yang dipasangkannya untuk Anda, dan lisensinya."
LangString AboutShortcut ${LANG_ENGLISH} "Put a shortcut to ${APP} on the desktop."
LangString AboutShortcut ${LANG_INDONESIAN} "Taruh pintasan ${APP} di desktop."
LangString AboutData ${LANG_ENGLISH} "Also delete the maps you built, the settings and the paired devices. Your tablet must be paired again afterwards."
LangString AboutData ${LANG_INDONESIAN} "Hapus juga peta yang sudah dibuat, pengaturan, dan perangkat yang dipasangkan. Setelah itu tablet harus dipasangkan ulang."

; Waits until the app is closed: Windows cannot replace a program that runs. A silent run gives up instead.
!macro WaitUntilClosed UN
Function ${UN}WaitUntilClosed
  check:
    System::Call 'kernel32::OpenMutexW(i 0x100000, i 0, w "${INSTANCE_MUTEX}") p .r0'
    IntPtrCmp $0 0 free
    System::Call 'kernel32::CloseHandle(p r0)'
    Goto running
  free:
    ; A map build runs the same file without that name.
    IfFileExists "$INSTDIR\${PROGRAM}" 0 closed
    ClearErrors
    FileOpen $0 "$INSTDIR\${PROGRAM}" a
    IfErrors running
    FileClose $0
    Goto closed
  running:
    IfSilent 0 ask
    SetErrorLevel ${EXIT_RUNNING}
    Quit
  ask:
    MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "$(TextRunning)" IDRETRY check
    Quit
  closed:
FunctionEnd
!macroend
!insertmacro WaitUntilClosed ""
!insertmacro WaitUntilClosed "un."

Function .onInit
  ${IfNot} ${RunningX64}
  ${OrIfNot} ${AtLeastWin10}
    MessageBox MB_OK|MB_ICONSTOP "$(TextWindows)" /SD IDOK
    SetErrorLevel 2
    Quit
  ${EndIf}
FunctionEnd

Section "${APP}" SectionApp
  SectionIn RO
  Call WaitUntilClosed
  SetOutPath "$INSTDIR"
  ; One name for every version: the shortcuts and the firewall rule of Windows stay valid after an update.
  File "/oname=${PROGRAM}" "${SOURCE}\cabpilot-${VERSION}.exe"
  File "${SOURCE}\${PLUGIN}"
  File "${SOURCE}\LICENSE.txt"
  File "${SOURCE}\PLUGIN-EXCEPTION.txt"
  SetOutPath "$INSTDIR\licenses"
  File "${SOURCE}\licenses\third-party.txt"
  File "${SOURCE}\licenses\rust-standard-library.html"
  SetOutPath "$INSTDIR"
  WriteUninstaller "$INSTDIR\uninstall.exe"
  CreateShortcut "$SMPROGRAMS\${APP}.lnk" "$INSTDIR\${PROGRAM}"

  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayName" "${APP}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayIcon" "$INSTDIR\${PROGRAM}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "Publisher" "CabPilot contributors"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "URLInfoAbout" "${WEBSITE}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${UNINSTALL_KEY}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "EstimatedSize" $0
SectionEnd

Section /o "$(NameShortcut)" SectionShortcut
  CreateShortcut "$DESKTOP\${APP}.lnk" "$INSTDIR\${PROGRAM}"
SectionEnd

!insertmacro MUI_FUNCTION_DESCRIPTION_BEGIN
  !insertmacro MUI_DESCRIPTION_TEXT ${SectionApp} "$(AboutApp)"
  !insertmacro MUI_DESCRIPTION_TEXT ${SectionShortcut} "$(AboutShortcut)"
!insertmacro MUI_FUNCTION_DESCRIPTION_END

; Only what the installer wrote is deleted, by name: the folder may hold files of the player.
Section "un.${APP}" SectionRemoveApp
  SectionIn RO
  Call un.WaitUntilClosed
  Delete "$INSTDIR\${PROGRAM}"
  Delete "$INSTDIR\${PLUGIN}"
  Delete "$INSTDIR\LICENSE.txt"
  Delete "$INSTDIR\PLUGIN-EXCEPTION.txt"
  Delete "$INSTDIR\licenses\third-party.txt"
  Delete "$INSTDIR\licenses\rust-standard-library.html"
  RMDir "$INSTDIR\licenses"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\${APP}.lnk"
  Delete "$DESKTOP\${APP}.lnk"
  DeleteRegKey HKCU "${UNINSTALL_KEY}"
SectionEnd

; Off unless the player ticks it, so a silent uninstall keeps the data. The folder is paths::default_data_dir.
Section /o "un.$(NameData)" SectionRemoveData
  RMDir /r "$LOCALAPPDATA\${APP}"
SectionEnd

!insertmacro MUI_UNFUNCTION_DESCRIPTION_BEGIN
  !insertmacro MUI_DESCRIPTION_TEXT ${SectionRemoveApp} "$(AboutApp)"
  !insertmacro MUI_DESCRIPTION_TEXT ${SectionRemoveData} "$(AboutData)"
!insertmacro MUI_UNFUNCTION_DESCRIPTION_END
