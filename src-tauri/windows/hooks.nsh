; FrameDoctor NSIS hooks: uninstalling removes "Start with Windows".
!macro NSIS_HOOK_PREUNINSTALL
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "FrameDoctor"
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run" "FrameDoctor"
!macroend
