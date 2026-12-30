; Shared by the agent_*.asm files only. What other modules call is in src/hooks.inc.
%ifndef AGENT_INC
%define AGENT_INC
%include "inc/typo.inc"

; src/agent.asm
API agent_declare, agent_undeclare, agent_permits, ag_tools_dirty
API ag_args, ag_model, ag_think, ag_defs, ag_names, ag_cwd, ag_sets, ag_nsets
API ag_steer, ag_follow, ag_all_steer, ag_all_follow, ag_auto_compact, ag_auto_retry
API ag_max_retries, ag_refuse, ag_settings, ag_model_error, ag_busyq, ag_idle
API a_run, a_req, a_evt, a_q
API ag_emit, ag_event, ag_clone, ag_queue_event, ag_queue_count, ag_clamp, ag_levels
API ag_context, ag_level_names, ag_policy, ag_rules_note
; src/agent_prompt.asm
API ag_sections
; src/agent_error.asm
API ag_plain_error, ag_shown_name
; src/agent_loop.asm
API ag_dequeue, ag_enqueue, ag_queue_clear, ag_failure, ag_spent

; KSTR arena, object, "key", "value": put a constant string. Operands as for JSETS.
%macro KSTR 4
    mov rdi, %1
    mov rsi, %2
    LSTR rdx, rcx, %3
    LSTR r8, r9, %4
    call json_set_str
%endmacro
; EVENT "type": rax = a new event object in a_evt carrying that type.
%macro EVENT 1
    LSTR rdi, rsi, %1
    call ag_event
%endmacro
%endif
