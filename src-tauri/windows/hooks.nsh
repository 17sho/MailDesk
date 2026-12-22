!macro NSIS_HOOK_PREINSTALL
  ; 安装或覆盖升级前自动结束后台驻留托盘的旧版进程，避免文件占用报错
  nsExec::ExecToStack 'taskkill /F /IM maildesk.exe /IM MailDesk.exe'
!macroend

!macro NSIS_HOOK_POSTINSTALL
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  nsExec::ExecToStack 'taskkill /F /IM maildesk.exe /IM MailDesk.exe'
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
!macroend
