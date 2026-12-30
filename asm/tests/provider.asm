; Test program for the provider module: `provider request` reads one JSON object on
; stdin, sends it through prov_start and prints every event as a JSON line, then
; prov_message as a last line. `provider partial` reads argument text per line.
; `provider parse` reads that object on the first line and the raw bytes of a reply
; after it, and feeds them to the decoder in pieces of "chunk" bytes.
; The object: {model, messages, tools, system, thinking, serviceTier, sessionId,
; maxTokens, options, auth: {key, headers, baseUrl, kind}, cancelAfter: events}.
%include "inc/typo.inc"
%include "src/provider.inc"

section .bss
alignb 16
input:      resb BUF_size
output:     resb BUF_size
arena:      resb ARENA_size
req:        resb PROVREQ_size
auth:       resb AUTH_size
handle:     resq 1
remaining:  resq 1              ; events before the cancel, -1 never
done:       resq 1
command:    resq 1
parsing:    resq 1
stream:     resb STR_size
chunk:      resq 1

section .text

PRIV put_line                       ; (rdi = node)
    push rbx
    mov rsi, rdi
    lea rdi, [output]
    call json_write
    lea rdi, [output]
    mov sil, 10
    call buf_byte
    mov edi, 1
    mov rsi, [output + BUF.ptr]
    mov rdx, [output + BUF.len]
    call sys_write_all
    mov qword [output + BUF.len], 0
    pop rbx
    ret

PRIV on_event                       ; (rdi = ctx, rsi = event)
    ENTER
    mov r12, rsi
    mov rdi, rsi
    call put_line
    JGET r12, "type"
    mov r13, rax
    mov rdi, rax
    LSTR rsi, rdx, "done"
    call json_is
    test eax, eax
    jnz .end
    mov rdi, r13
    LSTR rsi, rdx, "error"
    call json_is
    test eax, eax
    jnz .end
    cmp qword [remaining], 0
    jl .out
    dec qword [remaining]
    jg .out
    mov qword [remaining], -1
    lea rdi, [cancel_later]
    xor esi, esi
    call loop_defer
.out:
    LEAVE
.end:
    mov qword [done], 1
    call loop_stop
    LEAVE

PRIV cancel_later
    sub rsp, 8
    mov rdi, [handle]
    test rdi, rdi
    jz .out
    call prov_cancel
.out:
    add rsp, 8
    ret

; text: a string member as a STR.  in rdi = object, rsi = key, rdx = len, rcx = STR*
PRIV text
    ENTER
    mov rbx, rcx
    call json_get_str
    mov [rbx + STR.ptr], rax
    mov [rbx + STR.len], rdx
    LEAVE
%macro TEXT 3
    mov rdi, %1
    LSTR rsi, rdx, %2
    lea rcx, [%3]
    call text
%endmacro
%macro NODE 3
    JGET %1, %2
    mov [%3], rax
%endmacro

PRIV do_request
    ENTER 16
    mov rsi, [input + BUF.ptr]
    mov rdx, [input + BUF.len]
    cmp qword [parsing], 0
    je .whole
    mov rdi, rsi
    mov rsi, rdx
    mov edx, 10
    call str_find_byte
    mov rdx, rax
    mov rsi, [input + BUF.ptr]
    lea rcx, [rsi + rax + 1]
    mov [stream + STR.ptr], rcx
    mov rcx, [input + BUF.len]
    sub rcx, rax
    dec rcx
    mov [stream + STR.len], rcx
.whole:
    lea rdi, [arena]
    call json_parse
    test rax, rax
    js .bad
    mov rbx, rax
    lea rax, [arena]
    mov [req + PROVREQ.arena], rax
    NODE rbx, "model", req + PROVREQ.model
    NODE rbx, "messages", req + PROVREQ.messages
    NODE rbx, "tools", req + PROVREQ.tools
    NODE rbx, "options", req + PROVREQ.options
    TEXT rbx, "system", req + PROVREQ.system
    TEXT rbx, "thinking", req + PROVREQ.thinking
    TEXT rbx, "serviceTier", req + PROVREQ.service_tier
    TEXT rbx, "sessionId", req + PROVREQ.session_id
    JGET rbx, "maxTokens"
    mov rdi, rax
    call json_i64
    test edx, edx
    jz .no_max
    mov [req + PROVREQ.max_tokens], rax
.no_max:
    JGET rbx, "auth"
    mov r12, rax
    TEXT r12, "key", auth + AUTH.key
    TEXT r12, "baseUrl", auth + AUTH.base_url
    NODE r12, "headers", auth + AUTH.headers
    JGET r12, "kind"
    mov rdi, rax
    call json_i64
    test edx, edx
    jz .no_kind
    mov [auth + AUTH.kind], rax
.no_kind:
    lea rax, [auth]
    mov [req + PROVREQ.auth], rax
    mov qword [remaining], -1
    JGET rbx, "cancelAfter"
    mov rdi, rax
    call json_i64
    test edx, edx
    jz .no_cancel
    mov [remaining], rax
.no_cancel:
    JGET rbx, "chunk"
    mov rdi, rax
    call json_i64
    test edx, edx
    jz .no_chunk
    mov [chunk], rax
.no_chunk:
    lea rax, [on_event]
    mov [req + PROVREQ.cb], rax
    cmp qword [parsing], 0
    je .send
    call do_parse
    LEAVE
.send:
    lea rdi, [req]
    call prov_start
    mov [handle], rax
    cmp qword [remaining], 0
    jne .run
    mov rdi, rax
    call prov_cancel
.run:
    call loop_run
    mov rdi, [handle]
    call prov_message
    mov rdi, rax
    call put_line
    xor eax, eax
    cmp qword [done], 0
    sete al
    LEAVE
.bad:
    ERRLN "bad input"
    mov eax, 2
    LEAVE

; the decoder alone: no transfer
PRIV do_parse
    ENTER
    JGET [req + PROVREQ.model], "api"
    mov rdi, rax
    call json_str
    mov r12, rax
    mov r13, rdx
    mov r14d, PA_CHAT
    STREQ r12, r13, "openai-responses"
    jz .not_responses
    mov r14d, PA_RESPONSES
.not_responses:
    STREQ r12, r13, "anthropic-messages"
    jz .make
    mov r14d, PA_ANTHROPIC
.make:
    lea rdi, [req]
    mov rsi, r14
    mov rdx, r12
    mov rcx, r13
    call ps_new
    mov r15, rax
    mov r12, [stream + STR.ptr]
    mov r13, [stream + STR.len]
.piece:
    test r13, r13
    jz .end
    mov r14, [chunk]
    test r14, r14
    jz .all
    cmp r14, r13
    jbe .feed
.all:
    mov r14, r13
.feed:
    mov rdi, r15
    mov rsi, r12
    mov rdx, r14
    call ps_feed
    test eax, eax
    jnz .end
    add r12, r14
    sub r13, r14
    jmp .piece
.end:
    mov rdi, r15
    call ps_end_stream
    mov rdi, r15
    call prov_message
    mov rdi, rax
    call put_line
    xor eax, eax
    LEAVE

PRIV do_partial                     ; one tolerant parse per input line
    ENTER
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
    mov rcx, r15
    sub rcx, r14
    test rax, rax
    cmovs rax, rcx
    mov r12, rax
    lea rdi, [arena]
    mov rsi, r14
    mov rdx, rax
    call arena_dup
    mov rsi, rax
    lea rdi, [arena]
    mov rdx, r12
    call pu_partial
    mov rdi, rax
    call put_line
    lea r14, [r14 + r12 + 1]
    jmp .line
.done:
    xor eax, eax
    LEAVE

FUNC main_dispatch
    ENTER
    mov r12, [rdi + STR.ptr]
    mov r13, [rdi + STR.len]
    xor edi, edi
    lea rsi, [input]
    xor edx, edx
    call fd_read_all
    test rax, rax
    js .bad
    mov rdi, r12
    mov rsi, r13
    LSTR rdx, rcx, "parse"
    call str_eq
    mov [parsing], rax
    mov rdi, r12
    mov rsi, r13
    LSTR rdx, rcx, "partial"
    call str_eq
    test eax, eax
    jnz .partial
    call do_request
    LEAVE
.partial:
    call do_partial
    LEAVE
.bad:
    mov eax, 2
    LEAVE
