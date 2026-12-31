; Server-sent events: the line and field rules of `read` in ../src/stream.rs. Feed bytes in
; any pieces; the callback sees one event at a time.
%include "inc/typo.inc"
HOT
%include "src/provider.inc"

LINE_LIMIT equ 64 << 20
UNFRAMED_MAX equ 8192

section .text

; prefix: does the line (r12, r13) begin with rdi, rsi? then eax = 1 and rdx, rcx = the
; value after the colon with one leading space dropped
PRIV prefix
    sub rsp, 8
    mov rdx, rdi
    mov rcx, rsi
    mov [rsp], rsi
    mov rdi, r12
    mov rsi, r13
    call str_starts
    test eax, eax
    jz .out
    mov rcx, [rsp]
    lea rdx, [r12 + rcx]
    neg rcx
    add rcx, r13
    jz .yes
    cmp byte [rdx], ' '
    jne .yes
    inc rdx
    dec rcx
.yes:
    mov eax, 1
.out:
    add rsp, 8
    ret

; line: one complete line. rbx = SSE*, rsi, rdx = the line, r15d = 1 at end of stream
; out eax = 0 go on, 1 stop, negative
PRIV line
    ENTER BUF_size + 16
    mov r12, rsi
    mov r13, rdx
    ; a stray byte costs one replacement character
    mov rdi, r12
    mov rsi, r13
    call utf8_check
    cmp rax, r13
    lea rdi, [L(0)]
    mov esi, BUF_size
    je .valid
    call mem_zero
    lea rdi, [L(0)]
    mov rsi, r12
    mov rdx, r13
    call utf8_lossy
    mov r12, [L(0) + BUF.ptr]
    mov r13, [L(0) + BUF.len]
    jmp .checked
.valid:
    call mem_zero
.checked:
    test qword [rbx + SSE.flags], SF_NOT_FIRST
    jnz .not_first
    or qword [rbx + SSE.flags], SF_NOT_FIRST
    cmp r13, 3
    jb .not_first
    cmp word [r12], 0xbbef
    jne .not_first
    cmp byte [r12 + 2], 0xbf
    jne .not_first
    add r12, 3
    sub r13, 3
.not_first:
    test r13, r13
    jnz .field
    ; an empty line ends the event
    xor r14d, r14d                  ; has data
    test qword [rbx + SSE.flags], SF_SAW_DATA
    setnz r14b
    and qword [rbx + SSE.flags], ~SF_SAW_DATA
    cmp qword [rbx + SSE.anthropic], 0
    je .dispatch
    STREQ [rbx + SSE.event + BUF.ptr], [rbx + SSE.event + BUF.len], "error"
    jnz .error_event
    lea rdi, [kept_events]
.known:
    cmp byte [rdi], 0
    je .unknown
    mov [L(BUF_size)], rdi
    call str_len
    mov rsi, rax
    mov rdi, [L(BUF_size)]
    mov rdx, [rbx + SSE.event + BUF.ptr]
    mov rcx, [rbx + SSE.event + BUF.len]
    mov [L(BUF_size + 8)], rsi
    call str_eq
    test eax, eax
    jnz .dispatch
    mov rdi, [L(BUF_size)]
    add rdi, [L(BUF_size + 8)]
    inc rdi
    jmp .known
.unknown:
    mov qword [rbx + SSE.data + BUF.len], 0
    jmp .dispatch
.error_event:
    ERRF "%s", qword [rbx + SSE.data + BUF.ptr], qword [rbx + SSE.data + BUF.len]
    jmp .out
.dispatch:
    cmp qword [rbx + SSE.data + BUF.len], 0
    jne .send
    cmp qword [rbx + SSE.sdk], 0
    je .idle
    test r14d, r14d
    jnz .send
    cmp qword [rbx + SSE.event + BUF.len], 0
    je .idle
.send:
    mov rdi, [rbx + SSE.ctx]
    mov rsi, rbx
    mov edx, r15d
    call [rbx + SSE.cb]
    mov qword [rbx + SSE.data + BUF.len], 0
    mov qword [rbx + SSE.event + BUF.len], 0
    jmp .out
.idle:
    mov qword [rbx + SSE.event + BUF.len], 0
    xor eax, eax
    jmp .out
.field:
    lea rdi, [s_data]
    mov esi, 5
    call prefix
    test eax, eax
    jz .not_data
    mov r12, rdx
    mov r13, rcx
    or qword [rbx + SSE.flags], SF_FRAMED
    test qword [rbx + SSE.flags], SF_SAW_DATA
    jz .first_data
    lea rdi, [rbx + SSE.data]
    mov sil, 10
    call buf_byte
.first_data:
    or qword [rbx + SSE.flags], SF_SAW_DATA
    cmp qword [rbx + SSE.data + BUF.len], LINE_LIMIT
    ja .large
    lea rdi, [rbx + SSE.data]
    mov rsi, r12
    mov rdx, r13
    call buf_append
    jmp .idle_line
.not_data:
    cmp qword [rbx + SSE.anthropic], 0
    jne .named
    cmp qword [rbx + SSE.sdk], 0
    je .unframed
.named:
    lea rdi, [s_event]
    mov esi, 6
    call prefix
    test eax, eax
    jz .unframed
    mov r12, rdx
    mov r13, rcx
    mov qword [rbx + SSE.event + BUF.len], 0
    lea rdi, [rbx + SSE.event]
    mov rsi, r12
    mov rdx, r13
    call buf_append
    jmp .idle_line
.unframed:
    test qword [rbx + SSE.flags], SF_FRAMED
    jnz .idle_line
    cmp qword [rbx + SSE.unframed + BUF.len], UNFRAMED_MAX
    jae .idle_line
    cmp byte [r12], ':'
    je .idle_line
    lea rdi, [rbx + SSE.unframed]
    mov rsi, r12
    mov rdx, r13
    call buf_append
    lea rdi, [rbx + SSE.unframed]
    mov sil, 10
    call buf_byte
.idle_line:
    xor eax, eax
    jmp .out
.large:
    ERRF "The provider's answer is larger than 64 MB in one event, so Typo stopped reading it."
.out:
    mov r12, rax
    lea rdi, [L(0)]
    call buf_free
    mov rax, r12
    LEAVE

; sse_feed: in rdi = SSE*, rsi, rdx = bytes
; out rax = 0 go on, 1 stop (the callback said so), negative: its error
FUNC sse_feed
    ENTER
    mov rbx, rdi
    mov r12, rsi
    lea r13, [rsi + rdx]
    xor r15d, r15d
.next:
    cmp r12, r13
    jae .more
    test qword [rbx + SSE.flags], SF_AFTER_CR
    jz .scan
    and qword [rbx + SSE.flags], ~SF_AFTER_CR
    cmp byte [r12], 10
    jne .scan
    inc r12
    jmp .next
.scan:
    mov rax, r12
.find:
    cmp rax, r13
    jae .partial
    cmp byte [rax], 10
    je .end
    cmp byte [rax], 13
    je .cr
    inc rax
    jmp .find
.cr:
    or qword [rbx + SSE.flags], SF_AFTER_CR
.end:
    lea r14, [rax + 1]
    cmp qword [rbx + SSE.line + BUF.len], 0
    jne .joined
    mov rsi, r12
    mov rdx, rax
    sub rdx, r12
    call line
    jmp .done
.joined:
    mov rsi, r12
    mov rdx, rax
    sub rdx, r12
    lea rdi, [rbx + SSE.line]
    call buf_append
    mov rsi, [rbx + SSE.line + BUF.ptr]
    mov rdx, [rbx + SSE.line + BUF.len]
    call line
    mov qword [rbx + SSE.line + BUF.len], 0
.done:
    mov r12, r14
    test eax, eax
    jz .next
    LEAVE
.partial:
    mov rdx, r13
    sub rdx, r12
    mov rax, rdx
    add rax, [rbx + SSE.line + BUF.len]
    cmp rax, LINE_LIMIT
    ja .large
    lea rdi, [rbx + SSE.line]
    mov rsi, r12
    call buf_append
.more:
    xor eax, eax
    LEAVE
.large:
    ERRF "The provider's answer is larger than 64 MB in one line, so Typo stopped reading it."
    LEAVE

; sse_eof: the stream ended: finish the last line and event.  in rdi = SSE*
; out as sse_feed
FUNC sse_eof
    ENTER
    mov rbx, rdi
    mov r15d, 1
    cmp qword [rbx + SSE.line + BUF.len], 0
    je .blank
    mov rsi, [rbx + SSE.line + BUF.ptr]
    mov rdx, [rbx + SSE.line + BUF.len]
    xor r15d, r15d
    call line
    mov qword [rbx + SSE.line + BUF.len], 0
    test eax, eax
    jnz .out
    mov r15d, 1
.blank:
    lea rsi, [s_data]
    xor edx, edx
    call line
.out:
    LEAVE

; sse_free: in rdi = SSE*
FUNC sse_free
    ENTER
    mov rbx, rdi
    lea rdi, [rbx + SSE.line]
    call buf_free
    lea rdi, [rbx + SSE.data]
    call buf_free
    lea rdi, [rbx + SSE.event]
    call buf_free
    lea rdi, [rbx + SSE.unframed]
    call buf_free
    LEAVE

section .rodata
s_data: db "data:"
s_event: db "event:"
kept_events: db "completion",0,"message",0,"message_start",0,"message_delta",0,"message_stop",0,"content_block_start",0,"content_block_delta",0,"content_block_stop",0,0
