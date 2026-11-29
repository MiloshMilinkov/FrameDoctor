; FrameDoctor NSIS hooks: uninstalling removes "Start with Windows".
; Updates run the old uninstaller with /UPDATE ($UpdateMode = 1): keep the setting then.
!macro NSIS_HOOK_PREUNINSTALL
  ${If} $UpdateMode <> 1
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "FrameDoctor"
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run" "FrameDoctor"
  ${EndIf}
!macroend
