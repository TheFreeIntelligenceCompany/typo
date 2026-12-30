; Test program for the session module: `session_driver <typo flags>`, commands on stdin.
; It opens the session as typo does and prints what each command returns, one line of
; compact JSON or text each, for tests/test_session_store.py.
%include "inc/typo.inc"

section .bss
alignb 16
input:   resb BUF_size
output:  resb BUF_size
work:    resb ARENA_size
args:    resq 1
auth:    resb AUTH_size

section .rodata
%macro COMMAND 2
    [section .rodata.own]
%%s: db %1
%%e:
    __SECT__
    dq %%s, %%e - %%s, %2
%endmacro
align 8
table:
    COMMAND "entries", do_entries
    COMMAND "header", do_header
    COMMAND "context", do_context
    COMMAND "branch", do_branch
    COMMAND "stats", do_stats
    COMMAND "forks", do_forks
    COMMAND "leaf", do_leaf
    COMMAND "file", do_file
    COMMAND "id", do_id
    COMMAND "cwd", do_cwd
    COMMAND "name", do_name
    COMMAND "setname", do_setname
    COMMAND "msg", do_msg
    COMMAND "append", do_append
    COMMAND "navigate", do_navigate
    COMMAND "fork", do_fork
    COMMAND "clone", do_clone
    COMMAND "new", do_new
    COMMAND "switch", do_switch
    COMMAND "damage", do_damage
    COMMAND "list", do_list
    COMMAND "model", do_model
    COMMAND "auth", do_auth
    dq 0

section .text

; main_dispatch: in rdi = array of STR, rsi = count
FUNC main_dispatch
    ENTER 16
    call args_parse
    mov [args], rax
    mov rdi, rax
    call sess_open
    test rax, rax
    js .fail
    cmp rax, 1
    je .declined
    call sess_cwd
    mov rdi, [args]
    mov rsi, rax
    call cfg_load
    JERR .fail
    xor edi, edi
    lea rsi, [input]
    xor edx, edx
    call fd_read_all
    JERR .fail
    mov r14, [input + BUF.ptr]
    mov r15, r14
    add r15, [input + BUF.len]
.line:
    cmp r14, r15
    jae .done
    mov rdi, r14
    mov rsi, r15
    sub rsi, r14
    mov edx, 10
    call str_find_byte
    mov r12, rax                    ; length of the line
    test rax, rax
    jns .have
    mov r12, r15
    sub r12, r14
.have:
    mov r13, r14
    lea r14, [r14 + r12 + 1]
    ; "command argument"
    mov rdi, r13
    mov rsi, r12
    mov edx, ' '
    call str_find_byte
    mov rbx, rax
    test rax, rax
    jns .split
    mov rbx, r12
.split:
    lea rax, [table]
    mov [L(0)], rax
.find:
    mov rax, [L(0)]
    cmp qword [rax], 0
    je .line
    mov rdi, r13
    mov rsi, rbx
    mov rdx, [rax]
    mov rcx, [rax + 8]
    call str_eq
    test eax, eax
    jnz .found
    add qword [L(0)], 24
    jmp .find
.found:
    lea rdi, [r13 + rbx + 1]
    mov rsi, r12
    sub rsi, rbx
    dec rsi
    jns .call
    xor esi, esi
.call:
    mov rax, [L(0)]
    call [rax + 16]
    lea rdi, [output]
    mov esi, 10
    call buf_byte
    mov rdi, [output + BUF.ptr]
    mov rsi, [output + BUF.len]
    call out_write
    mov qword [output + BUF.len], 0
    jmp .line
.declined:
    LSTR rdi, rsi, "declined"
    call out_line
.done:
    xor eax, eax
    LEAVE
.fail:
    mov rdi, rax
    call err_report
    mov eax, 1
    LEAVE

; node: write a node.  in rdi = node or 0
PRIV node
    test rdi, rdi
    jnz .write
    lea rdi, [output]
    LSTR rsi, rdx, "null"
    jmp buf_append
.write:
    mov rsi, rdi
    lea rdi, [output]
    jmp json_write

; text: in rdi, rsi
PRIV text
    mov rdx, rsi
    mov rsi, rdi
    lea rdi, [output]
    jmp buf_append

; result: "ok" or "error: ..."  in rax
PRIV result
    test rax, rax
    js .error
    LSTR rdi, rsi, "ok"
    jmp text
.error:
    sub rsp, 8
    mov rdi, rax
    call err_text
    mov r8, rax
    mov r9, rdx
    lea rdi, [output]
    LSTR rsi, rdx, "error: "
    push r8
    push r9
    call buf_append
    pop rdx
    pop rsi
    lea rdi, [output]
    call buf_append
    add rsp, 8
    ret

%macro SIMPLE 2                     ; name, function returning a node
PRIV %1
    sub rsp, 8
    call %2
    mov rdi, rax
    call node
    add rsp, 8
    ret
%endmacro
%macro ARENAED 2
PRIV %1
    sub rsp, 8
    lea rdi, [work]
    call %2
    mov rdi, rax
    call node
    add rsp, 8
    ret
%endmacro
    SIMPLE do_entries, sess_entries
    SIMPLE do_header, sess_header
    SIMPLE do_leaf, sess_leaf
    ARENAED do_context, sess_context
    ARENAED do_branch, sess_branch
    ARENAED do_stats, sess_stats
    ARENAED do_forks, sess_fork_messages

%macro TEXTUAL 2
PRIV %1
    sub rsp, 8
    call %2
    mov rdi, rax
    mov rsi, rdx
    call text
    add rsp, 8
    ret
%endmacro
    TEXTUAL do_file, sess_file
    TEXTUAL do_id, sess_id
    TEXTUAL do_cwd, sess_cwd
    TEXTUAL do_name, sess_name
    TEXTUAL do_damage, sess_damage

PRIV do_setname
    sub rsp, 8
    call sess_set_name
    call result
    add rsp, 8
    ret

; parsed: rdi, rsi = JSON -> node, or 0
PRIV parsed
    sub rsp, 8
    mov rdx, rsi
    mov rsi, rdi
    lea rdi, [work]
    call json_parse_copy
    add rsp, 8
    ret

PRIV do_msg
    sub rsp, 8
    call parsed
    mov rdi, rax
    call sess_append_message
    test rax, rax
    js .bad
    mov rdi, rax
    mov rsi, rdx
    call text
    add rsp, 8
    ret
.bad:
    call result
    add rsp, 8
    ret

PRIV do_append
    sub rsp, 8
    call parsed
    mov rdi, rax
    call sess_append
    test rax, rax
    js .bad
    mov rdi, rax
    mov rsi, rdx
    call text
    add rsp, 8
    ret
.bad:
    call result
    add rsp, 8
    ret

PRIV do_navigate
    sub rsp, 8
    call sess_navigate
    call result
    add rsp, 8
    ret

PRIV do_fork
    push rbx
    push r12
    sub rsp, 8
    call sess_fork
    mov rbx, rdx
    mov r12, rcx
    test rax, rax
    js .bad
    mov rdi, rbx
    mov rsi, r12
    call text
    jmp .out
.bad:
    call result
.out:
    add rsp, 8
    pop r12
    pop rbx
    ret

PRIV do_clone
    sub rsp, 8
    call sess_clone
    call result
    add rsp, 8
    ret

PRIV do_new
    sub rsp, 8
    test rsi, rsi
    jnz .parent
    xor edi, edi
.parent:
    call sess_new
    call result
    add rsp, 8
    ret

PRIV do_switch
    sub rsp, 8
    call sess_switch
    call result
    add rsp, 8
    ret

; list [all]: the sessions that can be resumed
PRIV do_list
    sub rsp, 8
    xor edx, edx
    test rsi, rsi
    setnz dl
    lea rdi, [work]
    mov rsi, [args]
    call sess_list
    mov rdi, rax
    call node
    add rsp, 8
    ret

; model: "provider/id level" of the model typo would start with
PRIV do_model
    ENTER 16
    mov rdi, [args]
    call cfg_model_pick
    test rax, rax
    js .bad
    mov rbx, rax
    JSTR rbx, "provider"
    mov rdi, rax
    mov rsi, rdx
    call text
    LSTR rdi, rsi, "/"
    call text
    JSTR rbx, "id"
    mov rdi, rax
    mov rsi, rdx
    call text
    call cfg_model_level
    test rax, rax
    jz .out
    mov r12, rax
    mov r13, rdx
    LSTR rdi, rsi, " "
    call text
    mov rdi, r12
    mov rsi, r13
    call text
.out:
    LEAVE
.bad:
    call result
    LEAVE

; auth: what a request for that model would send, with the key masked but for its length
PRIV do_auth
    ENTER 16
    mov rdi, [args]
    call cfg_model_pick
    test rax, rax
    js .bad
    mov rdi, rax
    lea rsi, [auth]
    lea rdx, [work]
    call cfg_auth
    test rax, rax
    js .bad
    mov rdi, [auth + AUTH.key + STR.ptr]
    mov rsi, [auth + AUTH.key + STR.len]
    call text
    LSTR rdi, rsi, " "
    call text
    mov rdi, [auth + AUTH.headers]
    call node
    LSTR rdi, rsi, " "
    call text
    mov rdi, [auth + AUTH.base_url + STR.ptr]
    mov rsi, [auth + AUTH.base_url + STR.len]
    call text
    mov rax, [auth + AUTH.kind]
    lea rdi, [output]
    mov esi, ' '
    call buf_byte
    lea rdi, [output]
    mov rsi, [auth + AUTH.kind]
    call buf_u64
    LEAVE
.bad:
    call result
    LEAVE
