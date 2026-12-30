; Shared by the context*.asm files only. What other modules call is in src/hooks.inc.
%ifndef CONTEXT_INC
%define CONTEXT_INC
%include "inc/typo.inc"

; the agent's events (src/agent.asm), in a_evt until the last emit returns
API ag_event, ag_emit, ag_clone, a_evt, ag_settings, ag_args, ag_defs, ag_auto_compact
API agent_thinking
; where sess_context notes the entry behind each message (src/session_proj.asm)
API sproj_sources

; src/context_retry.asm
API cr_match, cr_overflow, cr_overflow_message
; src/context_budget.asm
API cb_resolve, cb_policy, cb_chars, cb_msg_tokens, cb_dump_units, cb_tools_tokens
API cb_fit_messages
; src/context_compact.asm
API cc_start, cc_cancel, cc_busy, cc_will, cc_project, cc_tokens, cc_error
; src/context_auto.asm
API ca_system, ci_handoff, ci_save, ag_auto_retry, ag_current_system, ag_sys_parts
; src/context_tasks.asm
API ct_register, ct_restore, ct_todo, ct_goal_command
API ct_todo_command, ct_inject, ci_arm, cc_row, ca_appended
; src/context_cron.asm
API cj_command, cj_tool, cj_parse_interval

; A resolved context budget (cb_policy).
struc POLICY
    .reserve    resq 1
    .keep       resq 1
    .headroom   resq 1          ; 0 = not set
    .preview    resq 1          ; f64
    .safety     resq 1          ; f64
    .bpt        resq 1          ; f64
    .retention  resq 1          ; RET_*
    .telemetry  resq 1
    .window     resq 1
    .maxtok     resq 1
    .source     resb STR_size
endstruc
RET_OFF   equ 0
RET_DET   equ 1
RET_CLASS equ 2

; EV "type": rax = a new event of the agent carrying that type
%macro EV 1
    LSTR rdi, rsi, %1
    call ag_event
%endmacro
; EVS obj, "key", "text": a constant string member of an event
%macro EVS 3
    mov rsi, %1
    LSTR rdx, rcx, %2
    LSTR r8, r9, %3
    lea rdi, [a_evt]
    call json_set_str
%endmacro
%endif
