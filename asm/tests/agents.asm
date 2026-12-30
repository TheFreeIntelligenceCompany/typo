; Test program of module "agents": runs tool calls directly, without a model.
; stdin: {"calls": [{"name": "background_shell" | "workflow" | "bash", "args": {..}} |
;                   {"sleep": ms} | {"command": "arguments of /shells"}]}
; stdout: one line a step, {"error": bool, "result": ..}. Ends through sys_exit, so the
; exit hooks run.
%include "inc/typo.inc"
%include "src/agents.inc"
%include "src/agents_wf.inc"

section .bss
alignb 8
input:  resb BUF_size
out:    resb BUF_size
arena:  resb ARENA_size
call_:  resb TOOLCALL_size
done:   resq 1
slept:  resq 1
cwd:    resb STR_size

section .text

; in  rdi = context, rsi = result node, edx = 1 for an error
PRIV on_done
    ENTER
    mov qword [done], 1
    mov r12, rsi
    mov r13d, edx
    mov qword [out + BUF.len], 0
    lea r14, [out]
    LSTR rsi, rdx, `{"error":false,"result":`
    test r13d, r13d
    jz .head
    LSTR rsi, rdx, `{"error":true,"result":`
.head:
    mov rdi, r14
    call buf_append
    mov rdi, r14
    mov rsi, r12
    call json_write
    mov rdi, r14
    mov esi, '}'
    call buf_byte
    mov rdi, r14
    mov esi, 10
    call buf_byte
    mov rdi, [out + BUF.ptr]
    mov rsi, [out + BUF.len]
    call out_write
    LEAVE

; text_line: print a text as the result of a step.  in rdi, rsi = text, edx = error
PRIV text_line
    ENTER
    mov r12, rdi
    mov r13, rsi
    mov ebx, edx
    lea rdi, [arena]
    mov rsi, r12
    mov rdx, r13
    call json_new_str_copy
    mov rsi, rax
    mov edx, ebx
    call on_done
    LEAVE

PRIV on_slept
    mov qword [slept], 1
    ret

FUNC main_dispatch
    ENTER 16
    xor edi, edi
    lea rsi, [input]
    xor edx, edx
    call fd_read_all
    lea rdi, [arena]
    call sys_cwd
    mov [cwd], rax
    mov [cwd + 8], rdx
    lea rdi, [arena]
    mov rsi, [input + BUF.ptr]
    mov rdx, [input + BUF.len]
    call json_parse
    test rax, rax
    jle .bad
    JGET rax, "calls"
    mov rdi, rax
    call json_first
    mov rbx, rax
.next:
    test rbx, rbx
    jz .end
    JGET rbx, "sleep"
    test rax, rax
    jz .command
    mov rdi, rax
    call json_i64
    mov qword [slept], 0
    mov rdi, rax
    lea rsi, [on_slept]
    xor edx, edx
    call loop_timer_add
    lea rdi, [slept]
    call loop_run_until
    jmp .step
.command:
    JSTR rbx, "command"
    test rax, rax
    jz .call
    mov rdi, rax
    mov rsi, rdx
    mov qword [L(0)], 0
    mov r12, rdi
    mov r13, rsi
    mov qword [out + BUF.len], 0
    lea r14, [input]
    mov qword [r14 + BUF.len], 0
    mov rdx, r14
    mov rdi, r12
    mov rsi, r13
    call sh_command
    xor edx, edx
    test rax, rax
    jns .said
    mov rdi, rax
    call err_text
    mov [input + BUF.ptr], rax
    mov [input + BUF.len], rdx
    mov edx, 1
.said:
    mov rdi, [input + BUF.ptr]
    mov rsi, [input + BUF.len]
    call text_line
    mov qword [input + BUF.ptr], 0
    mov qword [input + BUF.cap], 0
    jmp .step
.call:
    lea rdi, [call_]
    mov esi, TOOLCALL_size
    call mem_zero
    lea rax, [arena]
    mov [call_ + TOOLCALL.arena], rax
    mov rax, [cwd]
    mov [call_ + TOOLCALL.cwd], rax
    mov rax, [cwd + 8]
    mov [call_ + TOOLCALL.cwd + 8], rax
    lea rax, [on_done]
    mov [call_ + TOOLCALL.done], rax
    JSTR rbx, "name"
    mov [call_ + TOOLCALL.name], rax
    mov [call_ + TOOLCALL.name + 8], rdx
    mov r12, rax
    JGET rbx, "args"
    mov [call_ + TOOLCALL.args], rax
    mov r13, rax
    mov qword [done], 0
    lea rdi, [call_]
    cmp byte [r12], 'w'
    jne .shell
    call wf_tool
    jmp .started
.shell:
    cmp byte [r12 + 2], 's'         ; bash
    jne .bg
    mov rsi, r13
    call agents_shell_bash
    test rax, rax
    js .failed
    mov rsi, rax
    xor edx, edx
    call on_done
    jmp .step
.bg:
    call sh_tool
.started:
    test rax, rax
    js .failed
    jz .step
    lea rdi, [done]
    call loop_run_until
    jmp .step
.failed:
    mov rdi, rax
    call err_text
    mov rdi, rax
    mov rsi, rdx
    mov edx, 1
    call text_line
.step:
    mov rbx, [rbx + JN.next]
    jmp .next
.end:
    xor edi, edi
    call sys_exit
.bad:
    mov eax, 2
    LEAVE
