; What a finished hook run tells its callback (src/policy_hooks.asm).
%ifndef POLICY_HOOKS_INC
%define POLICY_HOOKS_INC

EV_SESSION_START equ 0
EV_SESSION_END   equ 1
EV_PROMPT        equ 2
EV_PRE_TOOL      equ 3
EV_POST_TOOL     equ 4
EV_STOP          equ 5
EV_NOTIFY        equ 6

HP_ALLOW equ 1
HP_ASK   equ 2
HP_DENY  equ 3

struc HOOKRUN
    .arena    resb ARENA_size
    .mapped   resq 1
    .blocked  resq 1             ; 1: .block says why the action is refused
    .block    resb BUF_size
    .context  resb BUF_size      ; text for the model
    .perm     resq 1             ; HP_*, 0 none
    .updated  resq 1             ; node: replacement arguments, or 0
endstruc
%endif
