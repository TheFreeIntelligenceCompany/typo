; Error texts and messages on stderr.
%include "inc/typo.inc"

section .rodata
%include "inc/errno_text.inc"

section .bss
alignb 16
g_err:   resb BUF_size              ; the message behind -E_MSG
err_out: resb BUF_size

section .text

; err_fmt: set the message behind -E_MSG. Use the ERRF macro.
; in  rdi = NUL-terminated format (see buf_fmt), rsi = arguments    out rax = -E_MSG
; Arguments may point into the old message.
FUNC err_fmt
    push rbx
    push r12
    sub rsp, BUF_size + 16
    mov rdx, rsi
    mov rsi, rdi
    xor eax, eax
    mov [rsp + BUF.ptr], rax
    mov [rsp + BUF.len], rax
    mov [rsp + BUF.cap], rax
    mov rdi, rsp
    call buf_fmt
    lea rdi, [g_err]
    call buf_free
    mov rax, [rsp + BUF.ptr]
    mov [g_err + BUF.ptr], rax
    mov rax, [rsp + BUF.len]
    mov [g_err + BUF.len], rax
    mov rax, [rsp + BUF.cap]
    mov [g_err + BUF.cap], rax
    mov rax, -E_MSG
    add rsp, BUF_size + 16
    pop r12
    pop rbx
    ret

; err_text: words for an error code. System errors read as in Rust's io::Error:
; "No such file or directory (os error 2)". Valid until the next err_text or ERRF.
; in  rdi = negative code       out rax, rdx = text
FUNC err_text
    ENTER
    neg rdi
    mov rbx, rdi
    cmp rbx, E_MSG
    je .message
    cmp rbx, E_JSON_CHAR
    jb .own
    cmp rbx, E_JSON_DEPTH
    ja .own
    neg rbx
    mov rdi, rbx
    call json_err_text
    LEAVE
.own:
    lea rcx, [own_texts]
.next:
    mov rax, [rcx]
    test rax, rax
    jz .errno
    cmp rax, rbx
    je .own_found
    add rcx, 24
    jmp .next
.own_found:
    mov rax, [rcx + 8]
    mov rdx, [rcx + 16]
    LEAVE
.errno:
    lea rdi, [err_out]
    call buf_reset
    cmp rbx, ERRNO_MAX
    ja .unknown
    lea r12, [errno_text_rows]
    mov r13, rbx
.row:
    dec r13
    jz .have
    mov rdi, r12
    call str_len
    lea r12, [r12 + rax + 1]
    jmp .row
.have:
    cmp byte [r12], 0
    je .unknown
    lea r14, [err_out]
    BFMT r14, "%z (os error %u)", r12, rbx
    jmp .out
.unknown:
    lea r14, [err_out]
    BFMT r14, "Unknown error %u (os error %u)", rbx, rbx
.out:
    mov rax, [err_out + BUF.ptr]
    mov rdx, [err_out + BUF.len]
    LEAVE
.message:
    mov rax, [g_err + BUF.ptr]
    mov rdx, [g_err + BUF.len]
    test rax, rax
    jnz .has
    LSTR rax, rdx, "Unknown error"
.has:
    LEAVE

; err_print: write formatted text to stderr with terminal control characters removed.
; Use the ERRLN macro.  in rdi = NUL-terminated format, rsi = arguments
FUNC err_print
    push rbx
    sub rsp, BUF_size + 8
    mov rdx, rsi
    mov rsi, rdi
    xor eax, eax
    mov [rsp + BUF.ptr], rax
    mov [rsp + BUF.len], rax
    mov [rsp + BUF.cap], rax
    mov rdi, rsp
    call buf_fmt
    mov rdi, [rsp + BUF.ptr]
    mov rsi, [rsp + BUF.len]
    call str_strip_controls
    mov rdx, rax
    mov rsi, [rsp + BUF.ptr]
    mov edi, 2
    call sys_write_all
    mov rdi, rsp
    call buf_free
    add rsp, BUF_size + 8
    pop rbx
    ret

; err_report: write the text of an error code and a newline to stderr.
; in  rdi = negative code       out eax = 1, the exit code for it
FUNC err_report
    push rbx
    call err_text
    mov rcx, rax
    ERRLN "%s", rcx, rdx
    mov eax, 1
    pop rbx
    ret

; str_strip_controls: remove ANSI escape sequences and control characters other than
; newline and tab, in place, so that quoted text cannot drive the terminal.
; in  rdi, rsi = writable text      out rax = new length
FUNC str_strip_controls
    lea r8, [rdi + rsi]             ; end
    mov r9, rdi                     ; start
    mov rsi, rdi                    ; reading; rdi = writing
.loop:
    cmp rsi, r8
    jae .out
    movzx eax, byte [rsi]
    inc rsi
    cmp al, 27
    je .escape
    cmp al, 127
    je .loop
    cmp al, 32
    jae .maybe_c1
    cmp al, 10
    je .put
    cmp al, 9
    je .put
    jmp .loop
.maybe_c1:
    cmp al, 0xc2                    ; U+0080..U+009F are C2 80..9F
    jne .put
    cmp rsi, r8
    jae .put
    movzx ecx, byte [rsi]
    sub ecx, 0x80
    cmp ecx, 0x20
    jae .put
    inc rsi
    cmp ecx, 0x1b                   ; U+009B is CSI
    je .csi
    jmp .loop
.put:
    mov [rdi], al
    inc rdi
    jmp .loop
.escape:
    cmp rsi, r8
    jae .out
    movzx eax, byte [rsi]
    inc rsi
    cmp al, '['
    je .csi
    cmp al, ']'                     ; OSC, DCS, SOS, PM, APC run to BEL or ST
    je .string
    cmp al, 'P'
    je .string
    cmp al, 'X'
    je .string
    cmp al, '^'
    je .string
    cmp al, '_'
    je .string
    cmp al, 0x20                    ; ESC with intermediates, then one final byte
    jb .back
    cmp al, 0x2f
    ja .loop
.intermediate:
    cmp rsi, r8
    jae .out
    movzx eax, byte [rsi]
    inc rsi
    cmp al, 0x20
    jb .back
    cmp al, 0x2f
    jbe .intermediate
    jmp .loop
.back:                              ; a control inside a sequence is looked at again
    dec rsi
    jmp .loop
.csi:
    cmp rsi, r8
    jae .out
    movzx eax, byte [rsi]
    inc rsi
    cmp al, 0x20
    jb .back
    cmp al, 0x7f
    jae .back
    cmp al, 0x40
    jb .csi
    jmp .loop
.string:
    cmp rsi, r8
    jae .out
    movzx eax, byte [rsi]
    inc rsi
    cmp al, 7
    je .loop
    cmp al, 27
    jne .string
    cmp rsi, r8
    jae .out
    cmp byte [rsi], '\'
    jne .string
    inc rsi
    jmp .loop
.out:
    mov rax, rdi
    sub rax, r9
    ret

section .rodata
%macro OWNTEXT 2
    dq %1, %%s, %%e - %%s
    [section .rodata.own]
%%s: db %2
%%e: db 0
    __SECT__
%endmacro
align 8
own_texts:
    OWNTEXT E_NOTIMPL,   "Not implemented in the assembly build yet"
    OWNTEXT E_CANCELLED, "Request was aborted"
    OWNTEXT E_TIMEOUT,   "Timed out"
    OWNTEXT E_TOOBIG,    "Too much data"
    OWNTEXT E_RANGE,     "Number is malformed or out of range"
    OWNTEXT E_UTF8,      "stream did not contain valid UTF-8"
    dq 0
