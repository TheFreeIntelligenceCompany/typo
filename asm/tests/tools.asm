; Test program for the tools: it links the real objects, runs tool calls read from stdin
; as JSON on the real event loop, and prints one JSON line for every update and result.
;
;   tools            {"cwd": "...", "calls": [{"name": "...", "args": {...},
;                     "cancelAfterMs": 50, "preview": true, "then": {"path", "content"}}],
;                     "settings": {...}, "sequential": true, "updates": true}
;   tools definitions   a JSON array of tool names on stdin
%include "src/tools.inc"

section .bss
alignb 8
input:      resb BUF_size
output:     resb BUF_size
arena:      resb ARENA_size
pending:    resq 1
done_flag:  resq 1
request:    resq 1
show_updates: resq 1

section .text

; emit: print {"<kind>": index, "isError": flag, "result": node}
; in  rdi = key, rsi = key length, rdx = index, rcx = node, r8 = error flag
PRIV emit
    ENTER 16
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    mov r14, rcx
    mov r15, r8
    mov qword [output + BUF.len], 0
    lea rdi, [output]
    LSTR rsi, rdx, '{"'
    call buf_append
    lea rdi, [output]
    mov rsi, rbx
    mov rdx, r12
    call buf_append
    lea rdi, [output]
    LSTR rsi, rdx, '":'
    call buf_append
    lea rdi, [output]
    mov rsi, r13
    call buf_u64
    lea rdi, [output]
    LSTR rsi, rdx, ',"isError":'
    call buf_append
    LSTR rsi, rdx, "false"
    test r15, r15
    jz .flag
    LSTR rsi, rdx, "true"
.flag:
    lea rdi, [output]
    call buf_append
    lea rdi, [output]
    LSTR rsi, rdx, ',"result":'
    call buf_append
    test r14, r14
    jz .null
    lea rdi, [output]
    mov rsi, r14
    call json_write
    jmp .close
.null:
    lea rdi, [output]
    LSTR rsi, rdx, "null"
    call buf_append
.close:
    lea rdi, [output]
    LSTR rsi, rdx, "}", 10
    call buf_append
    mov edi, 1
    mov rsi, [output + BUF.ptr]
    mov rdx, [output + BUF.len]
    call sys_write_all
    LEAVE

PRIV on_done
    push rbx
    mov rbx, rdi                    ; TOOLCALL*
    mov rcx, rsi
    mov r8d, edx
    LSTR rdi, rsi, "done"
    mov rdx, [rbx + TOOLCALL.priv]
    call emit
    mov qword [rbx + TOOLCALL.priv + 8], 1
    dec qword [pending]
    cmp qword [pending], 0
    jne .out
    mov qword [done_flag], 1
.out:
    pop rbx
    ret

PRIV on_update
    push rbx
    mov rbx, rdi
    mov rcx, rsi
    xor r8d, r8d
    LSTR rdi, rsi, "update"
    mov rdx, [rbx + TOOLCALL.priv]
    call emit
    pop rbx
    ret

PRIV on_cancel
    sub rsp, 8
    call tool_cancel
    add rsp, 8
    ret

; start_call: in rdi = call node, rsi = index     out rax = TOOLCALL*
PRIV start_call
    ENTER 32
    mov r12, rdi
    mov r13, rsi
    lea rdi, [arena]
    mov esi, TOOLCALL_size
    call arena_zalloc
    mov rbx, rax
    lea rax, [arena]
    mov [rbx + TOOLCALL.arena], rax
    mov [rbx + TOOLCALL.priv], r13
    JSTR r12, "name"
    mov [rbx + TOOLCALL.name + STR.ptr], rax
    mov [rbx + TOOLCALL.name + STR.len], rdx
    JGET r12, "args"
    mov [rbx + TOOLCALL.args], rax
    JSTR [request], "cwd"
    mov [rbx + TOOLCALL.cwd + STR.ptr], rax
    mov [rbx + TOOLCALL.cwd + STR.len], rdx
    lea rax, [on_done]
    mov [rbx + TOOLCALL.done], rax
    cmp qword [show_updates], 0
    je .no_updates
    lea rax, [on_update]
    mov [rbx + TOOLCALL.update], rax
.no_updates:
    mov [rbx + TOOLCALL.ctx], rbx
    JGET r12, "preview"
    test rax, rax
    jz .run
    mov rdi, rbx
    call tool_preview
    mov rcx, rax
    xor r8d, r8d
    test rax, rax
    jns .shown
    mov rdi, rax
    call err_text
    lea rdi, [arena]
    mov rsi, rax
    call json_new_str_copy
    mov rcx, rax
    mov r8d, 1
.shown:
    LSTR rdi, rsi, "preview"
    mov rdx, r13
    call emit
    ; something else changes a file before the call runs
    JGET r12, "then"
    test rax, rax
    jz .run
    mov r14, rax
    JSTR r14, "path"
    mov r15, rax
    mov [L(0)], rdx
    JSTR r14, "content"
    mov rcx, rax
    mov r8, rdx
    mov rdi, r15
    mov rsi, [L(0)]
    mov rdx, rcx
    mov rcx, r8
    mov r8d, 0o644
    call file_write_atomic
.run:
    inc qword [pending]
    mov qword [done_flag], 0
    mov rdi, rbx
    call tool_start
    test rax, rax
    jle .out
    mov r14, rax
    JGET r12, "cancelAfterMs"
    test rax, rax
    jz .out
    mov rdi, rax
    call json_i64
    mov rdi, rax
    lea rsi, [on_cancel]
    mov rdx, r14
    call loop_timer_add
.out:
    mov rax, rbx
    LEAVE

FUNC main_dispatch
    ENTER 16
    mov r12, rdi
    mov r13, rsi
    xor edi, edi
    lea rsi, [input]
    xor edx, edx
    call fd_read_all
    lea rdi, [arena]
    mov rsi, [input + BUF.ptr]
    mov rdx, [input + BUF.len]
    call json_parse
    test rax, rax
    jle .bad
    mov [request], rax
    cmp r13, 1
    jae .definitions
    JGET [request], "settings"
    mov [tool_settings_override], rax
    JGET [request], "updates"
    mov rdi, rax
    xor esi, esi
    call json_bool
    mov [show_updates], rax
    JGET [request], "sequential"
    mov rdi, rax
    mov esi, 1
    call json_bool
    mov r15, rax
    JGET [request], "calls"
    mov rdi, rax
    call json_first
    mov r14, rax
    xor ebx, ebx
.call:
    test r14, r14
    jz .wait
    mov rdi, r14
    mov rsi, rbx
    call start_call
    inc rbx
    mov r14, [r14 + JN.next]
    test r15, r15
    jz .call
    cmp qword [pending], 0
    je .call
    lea rdi, [done_flag]
    call loop_run_until
    jmp .call
.wait:
    cmp qword [pending], 0
    je .fine
    lea rdi, [done_flag]
    call loop_run_until
.fine:
    xor eax, eax
    LEAVE
.definitions:
    mov rdi, [request]
    call json_len
    mov r14, rax
    lea rdi, [arena]
    imul rsi, rax, STR_size
    call arena_zalloc
    mov r15, rax
    mov r12, rax
    mov rdi, [request]
    call json_first
    mov rbx, rax
.name:
    test rbx, rbx
    jz .built
    mov rdi, rbx
    call json_str
    mov [r12], rax
    mov [r12 + 8], rdx
    add r12, STR_size
    mov rbx, [rbx + JN.next]
    jmp .name
.built:
    lea rdi, [arena]
    mov rsi, r15
    mov rdx, r14
    call tool_definitions
    mov rsi, rax
    lea rdi, [output]
    call json_write
    mov edi, 1
    mov rsi, [output + BUF.ptr]
    mov rdx, [output + BUF.len]
    call sys_write_all
    xor eax, eax
    LEAVE
.bad:
    mov eax, 2
    LEAVE
