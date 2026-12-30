; Declarations shared by the files of module "agents" (src/agents*.asm).
%ifndef AGENTS_INC
%define AGENTS_INC
%include "inc/typo.inc"
%include "src/tools.inc"

; A background shell (agents_shells.asm), in arena_perm for the life of the process.
struc SH
    .next    resq 1
    .num     resq 1                 ; sh-<num>
    .pid     resq 1                 ; 0 once collected
    .fd      resq 2                 ; stdout, stderr; -1 once at their end
    .status  resq 1                 ; SH_*
    .code    resq 1
    .start   resq 1                 ; monotonic ms
    .end     resq 1
    .deadline resq 1                ; monotonic ms, 0 = none
    .timeout resq 1                 ; ms, for the message
    .label   resb STR_size
    .cmd     resb STR_size
    .lines   resb BUF_size          ; kept output, each line ends in a newline
    .head    resq 1                 ; where the oldest kept line starts
    .nlines  resq 1                 ; lines kept
    .total   resq 1                 ; lines ever
    .part    resb 2 * BUF_size      ; the line being read from each pipe
    .cut     resq 2                 ; bytes already dropped from its front
endstruc
SH_RUNNING equ 0
SH_EXITED  equ 1
SH_STOPPED equ 2
SH_FAILED  equ 3

; src/agents_shells.asm
API sh_spawn, sh_tool, sh_cancel, sh_command, sh_started_result
; src/agents.asm
API ag_result, ag_json_const, ag_arg_str, ag_arg_u64
%endif
