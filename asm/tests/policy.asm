; Test program for the permission rules: it links the real objects, loads the rules of a
; folder as Typo does, and prints the verdict on every call read from stdin.
;
;   policy [typo flags]     stdin: {"cwd": "...", "calls": [{"name": "...", "args": {...}}],
;                                   "session": ["bash"]}
;   one line per call: {"v": "allow" | "deny" | "ask" | "classify", "r": reason}
%include "src/policy.inc"

section .bss
alignb 8
input:  resb BUF_size
output: resb BUF_size
arena:  resb ARENA_size

section .text

FUNC main_dispatch
    ENTER 48
    call args_parse
    mov r15, rax
    xor edi, edi
    lea rsi, [input]
    xor edx, edx
    call fd_read_all
    lea rdi, [arena]
    mov rsi, [input + BUF.ptr]
    mov rdx, [input + BUF.len]
    call json_parse
    test rax, rax
    js .bad
    mov r12, rax
    JSTR r12, "cwd"
    mov rsi, rax
    mov rdi, r15
    call cfg_load
    test rax, rax
    js .bad
    mov rdi, r15
    call policy_init
    JGET r12, "session"
    mov rdi, rax
    call json_first
    mov rbx, rax
.session:
    test rbx, rbx
    jz .calls
    mov rdi, rbx
    call json_str
    mov rdi, rax
    mov rsi, rdx
    call pol_session_add
    mov rbx, [rbx + JN.next]
    jmp .session
.calls:
    JGET r12, "calls"
    mov rdi, rax
    call json_first
    mov rbx, rax
.call:
    test rbx, rbx
    jz .done
    lea rdi, [arena_tmp]
    call arena_mark
    mov [L(0)], rax
    mov [L(8)], rdx
    lea rdi, [pol_tmp]
    call arena_reset
    JSTR rbx, "name"
    mov r13, rax
    mov r14, rdx
    JGET rbx, "args"
    mov rdx, rax
    mov rdi, r13
    mov rsi, r14
    mov ecx, 1
    call pol_evaluate
    mov r13d, eax
    mov qword [output + BUF.len], 0
    lea r14, [output]
    LSTR rax, rdx, "allow"
    cmp r13d, V_ALLOW
    je .put
    LSTR rax, rdx, "deny"
    cmp r13d, V_DENY
    je .put
    LSTR rax, rdx, "ask"
    cmp r13d, V_ASK
    je .put
    LSTR rax, rdx, "classify"
.put:
    mov [L(16)], rax
    mov [L(24)], rdx
    BFMT r14, '{"v":"%s","r":', qword [L(16)], qword [L(24)]
    lea rdi, [output]
    mov rsi, [pol_said + STR.ptr]
    mov rdx, [pol_said + STR.len]
    call json_write_str
    lea rdi, [output]
    LSTR rsi, rdx, "}", 10
    call buf_append
    mov edi, 1
    mov rsi, [output + BUF.ptr]
    mov rdx, [output + BUF.len]
    call sys_write_all
    lea rdi, [arena_tmp]
    mov rsi, [L(0)]
    mov rdx, [L(8)]
    call arena_release
    mov rbx, [rbx + JN.next]
    jmp .call
.done:
    xor eax, eax
    LEAVE
.bad:
    mov rdi, rax
    call err_report
    LEAVE
