; Calls the agent module directly for tests/test_agent.py, as tests/core.asm does for the
; core:  agent sections [typo options]   the system prompt sections as JSON
;        agent rpc [typo options]        --mode rpc, without the session module's startup
%include "src/agent.inc"
API agent_init, ag_line

section .bss
alignb 8
t_args: resq 1

section .text

; main_dispatch: in rdi = STR array, rsi = count      out eax = exit code
FUNC main_dispatch
    ENTER
    mov r12, rdi
    mov r13, rsi
    test r13, r13
    jz .usage
    lea rdi, [r12 + STR_size]
    lea rsi, [r13 - 1]
    call args_parse
    mov [t_args], rax
    STREQ [r12 + STR.ptr], [r12 + STR.len], "rpc"
    jnz .rpc
    STREQ [r12 + STR.ptr], [r12 + STR.len], "sections"
    jz .usage
    mov rdi, [t_args]
    call agent_init
    test rax, rax
    js .fail
    ; the names of the selected tools stand for their definitions: only names matter here
    lea rdi, [arena_perm]
    call json_new_arr
    mov r14, rax
    xor ebx, ebx
.name:
    cmp rbx, [ag_names + BUF.len]
    jae .build
    lea rdi, [arena_perm]
    call json_new_obj
    mov r15, rax
    mov rdi, r14
    mov rsi, rax
    call json_push
    mov rax, [ag_names + BUF.ptr]
    add rax, rbx
    lea rdi, [arena_perm]
    JSETS rdi, r15, "name", [rax + STR.ptr], [rax + STR.len]
    add rbx, STR_size
    jmp .name
.build:
    mov [ag_defs], r14
    lea rdi, [arena_perm]
    call ag_sections
    mov rdi, rax
    call ag_line
    xor eax, eax
    LEAVE
.rpc:
    mov rdi, [t_args]
    call agent_run_rpc
    LEAVE
.usage:
    ERRLN "usage: agent sections|rpc [options]"
.fail:
    mov eax, 1
    LEAVE
