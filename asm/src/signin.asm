; Module "signin": requests to the sign-in servers and the token refresh of every provider.
; Specification: ../src/{oauth_http,*_oauth}.rs, ../src/extensions/oauth.rs and
; ../src/mcp/oauth_refresh.rs (post_cancellable).
%include "inc/typo.inc"
%include "src/signin.inc"

section .bss
alignb 8
sg_arena:   resb ARENA_size         ; records and replies; small and rare, never reset
reply:      resb BUF_size           ; what curl wrote
conf:       resb BUF_size
tmp:        resb BUF_size

section .rodata
align 8
curl_argv:  dq a0, a1, a2, a3, a4, a5, a6, a7, a8, a9, a10, a11, a12, a13, 0
a0:  db "curl", 0
a1:  db "--disable", 0
a2:  db "--silent", 0
a3:  db "--globoff", 0
a4:  db "--write-out", 0
a5:  db 10, "%{http_code}", 0
a6:  db "--max-time", 0
a7:  db "15", 0
a8:  db "--max-filesize", 0
a9:  db "1048576", 0
a10: db "--header", 0
a11: db "Accept: application/json", 0
a12: db "--config", 0
a13: db "-", 0

section .text

; sg_enc: append application/x-www-form-urlencoded text. in rdi = BUF*, rsi, rdx = text
FUNC sg_enc
    ENTER
    mov rbx, rdi
    mov r12, rsi
    lea r13, [rsi + rdx]
.next:
    cmp r12, r13
    jae .out
    movzx r14d, byte [r12]
    inc r12
    mov eax, r14d
    or eax, 32
    sub eax, 'a'
    cmp eax, 26
    jb .plain
    lea eax, [r14 - '0']
    cmp eax, 10
    jb .plain
    cmp r14d, '*'
    je .plain
    cmp r14d, '-'
    je .plain
    cmp r14d, '.'
    je .plain
    cmp r14d, '_'
    je .plain
    cmp r14d, ' '
    je .space
    mov rdi, rbx
    mov esi, '%'
    call buf_byte
    mov eax, r14d
    shr eax, 4
    call .hex
    mov eax, r14d
    and eax, 15
    call .hex
    jmp .next
.space:
    mov r14d, '+'
.plain:
    mov rdi, rbx
    mov esi, r14d
    call buf_byte
    jmp .next
.out:
    LEAVE
.hex:
    sub rsp, 8
    add eax, '0'
    cmp eax, '9'
    jbe .put
    add eax, 'A' - '0' - 10
.put:
    mov esi, eax
    mov rdi, rbx
    call buf_byte
    add rsp, 8
    ret

; sg_form: append "key=value" of a form. in rdi = BUF*, rsi = NUL-terminated key, rdx, rcx =
; value
FUNC sg_form
    ENTER
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    mov r14, rcx
    cmp qword [rbx + BUF.len], 0
    je .first
    mov esi, '&'
    call buf_byte
.first:
    mov rdi, r12
    call str_len
    mov rdx, rax
    mov rdi, rbx
    mov rsi, r12
    call sg_enc
    mov rdi, rbx
    mov esi, '='
    call buf_byte
    mov rdi, rbx
    mov rsi, r13
    mov rdx, r14
    call sg_enc
    LEAVE

; sg_line: append `name = "value"` to a curl configuration.
; in  rdi = BUF*, rsi = NUL-terminated name, rdx, rcx = value
FUNC sg_line
    ENTER
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    mov r14, rcx
    mov rdi, rsi
    call str_len
    mov rdx, rax
    mov rdi, rbx
    mov rsi, r12
    call buf_append
    mov rdi, rbx
    LSTR rsi, rdx, " = "
    call buf_append
    mov rdi, rbx
    mov rsi, r13
    mov rdx, r14
    call prov_quoted
    mov rdi, rbx
    mov esi, 10
    call buf_byte
    LEAVE

; sg_post: run curl with a configuration and wait for it.
; in  rdi = BUF* configuration   out rax = HTTP status, rdx, rcx = body; -E_MSG
FUNC sg_post
    ENTER CAPTURE_size
    mov rbx, rdi
    lea rdi, [L(0)]
    mov esi, CAPTURE_size
    call mem_zero
    call proc_child_env
    mov [L(CAPTURE.envp)], rax
    lea rax, [curl_argv]
    mov [L(CAPTURE.argv)], rax
    mov rax, [rbx + BUF.ptr]
    mov [L(CAPTURE.in)], rax
    mov rax, [rbx + BUF.len]
    mov [L(CAPTURE.in_len)], rax
    mov qword [reply + BUF.len], 0
    lea rax, [reply]
    mov [L(CAPTURE.out)], rax
    mov qword [L(CAPTURE.max)], (1 << 20) + 64
    mov qword [L(CAPTURE.timeout)], 60000
    lea rdi, [L(0)]
    call proc_capture
    test rax, rax
    js .unreachable
    cmp qword [L(CAPTURE.status)], 0
    jne .unreachable
    ; the status is the last line
    mov r12, [reply + BUF.ptr]
    mov r13, [reply + BUF.len]
.back:
    test r13, r13
    jz .unreachable
    dec r13
    cmp byte [r12 + r13], 10
    jne .back
    lea rdi, [r12 + r13 + 1]
    mov rsi, [reply + BUF.len]
    sub rsi, r13
    dec rsi
    call str_to_u64                 ; rax = value, rdx = 1 when it is one
    mov rdx, r12
    mov rcx, r13
    jmp .out
.unreachable:
    ERRF "Could not reach the sign-in server. Check your connection and try again."
.out:
    LEAVE

; sg_request: one request to a sign-in server.
; in  rdi = NUL-terminated URL, rsi = 0 or a list of NUL-terminated headers ended by 0,
;     rdx, rcx = body (rcx = -1: none, a GET), r8 = max-time text or 0 (15 s)
; out rax = status, rdx = body parsed (a null node when it is no JSON); -E_MSG
FUNC sg_request
    ENTER 16
    mov r12, rdi
    mov r13, rsi
    mov r14, rdx
    mov r15, rcx
    mov [L(0)], r8
    mov qword [conf + BUF.len], 0
    lea rbx, [conf]
    LSTR rsi, rdx, "url"
    mov rcx, r12
    call .line
    test r13, r13
    jz .headed
.header:
    cmp qword [r13], 0
    je .headed
    LSTR rsi, rdx, "header"
    mov rcx, [r13]
    call .line
    add r13, 8
    jmp .header
.headed:
    cmp qword [L(0)], 0
    je .body
    LSTR rsi, rdx, "max-time"
    mov rcx, [L(0)]
    call .line
.body:
    cmp r15, -1
    je .send
    mov rdi, rbx
    LSTR rsi, rdx, "data-binary"
    mov rdx, r14
    mov rcx, r15
    call sg_line
.send:
    mov rdi, rbx
    call sg_post
    test rax, rax
    js .out
    mov r12, rax
    mov rdi, rdx
    mov rsi, rcx
    call sg_reply
    mov rax, r12
.out:
    LEAVE
.line:                              ; rsi = name, rcx = NUL-terminated value
    push rsi
    push rcx
    sub rsp, 8
    mov rdi, rcx
    call str_len
    add rsp, 8
    mov rcx, rax
    pop rdx
    pop rsi
    mov rdi, rbx
    jmp sg_line

; sg_reply: parse a body, a null node when it is no JSON.  in rdi, rsi = text  out rdx = node
FUNC sg_reply
    ENTER
    mov rbx, rdi
    mov r12, rsi
    mov rdx, rsi
    mov rsi, rdi
    lea rdi, [sg_arena]
    call arena_dup                  ; the nodes outlive the reply buffer
    lea rdi, [sg_arena]
    mov rsi, rax
    mov rdx, r12
    call json_parse
    test rax, rax
    jns .done
    lea rdi, [sg_arena]
    call json_new_null
.done:
    mov rdx, rax
    LEAVE

; sg_ok: is the status a success?  in rax = status  out ZF set when not
FUNC sg_ok
    lea rdx, [rax - 200]
    cmp rdx, 100
    mov edx, 1
    jb .yes
    xor edx, edx
.yes:
    test edx, edx
    ret

; sg_field: a text member that is not empty.  in rdi = object or 0, rsi = NUL-terminated key
; out rax, rdx; rax = 0 when absent, empty or no text
FUNC sg_field
    ENTER
    mov rbx, rdi
    mov r12, rsi
    mov rdi, rsi
    call str_len
    mov rdx, rax
    mov rdi, rbx
    mov rsi, r12
    call json_get_str
    test rdx, rdx
    jnz .out
    xor eax, eax
.out:
    LEAVE

; sg_number: a number member.  in rdi = object, rsi = NUL-terminated key
; out eax = 1 and xmm0; eax = 0 when it is no finite number
FUNC sg_number
    ENTER
    mov rbx, rdi
    mov r12, rsi
    mov rdi, rsi
    call str_len
    mov rdx, rax
    mov rdi, rbx
    mov rsi, r12
    call json_get
    mov rdi, rax
    call json_f64
    test eax, eax
    jz .out
    movq rcx, xmm0
    btr rcx, 63
    mov rdx, 0x7ff0000000000000
    cmp rcx, rdx
    jb .out
    xor eax, eax
.out:
    LEAVE

; sg_copy: a text kept with the records.  in rsi, rdx  out rax, rdx
FUNC sg_copy
    lea rdi, [sg_arena]
    jmp arena_dup

; sg_record: a new {"type":"oauth"}.  out rax = object
FUNC sg_record
    push rbx
    lea rdi, [sg_arena]
    call json_new_obj
    mov rbx, rax
    mov rdi, rax
    LSTR rsi, rdx, "type"
    LSTR rcx, r8, "oauth"
    call sg_set
    mov rax, rbx
    pop rbx
    ret

; sg_set: set a text member, copying the text.
; in  rdi = object, rsi, rdx = key (not copied), rcx, r8 = value
FUNC sg_set
    ENTER
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    mov rsi, rcx
    mov rdx, r8
    call sg_copy
    mov r8, rax
    mov r9, rdx
    lea rdi, [sg_arena]
    mov rsi, rbx
    mov rdx, r12
    mov rcx, r13
    call json_set_str
    LEAVE

; sg_seti: set a whole number.  in rdi = object, rsi, rdx = key, rcx = value
FUNC sg_seti
    ENTER
    mov r8, rcx
    mov rcx, rdx
    mov rdx, rsi
    mov rsi, rdi
    lea rdi, [sg_arena]
    call json_set_i64
    LEAVE

; sg_millis_plus: now + seconds * 1000, saturating.  in xmm0 = seconds  out rax
FUNC sg_millis_plus
    sub rsp, 24
    movsd [rsp], xmm0
    call time_now_ms
    movsd xmm0, [rsp]
    mulsd xmm0, [thousand]
    maxsd xmm0, [zero]
    minsd xmm0, [largest]
    cvttsd2si rdx, xmm0
    add rax, rdx
    add rsp, 24
    ret
section .rodata
align 8
thousand:   dq 1000.0
zero:       dq 0.0
largest:    dq 9.0e18
section .text

; sg_b64url: append base64url without padding.  in rdi = BUF*, rsi, rdx = bytes
FUNC sg_b64url
    ENTER
    mov rbx, rdi
    mov r12, rsi
    lea r13, [rsi + rdx]
    xor r14d, r14d                  ; bits held
    xor r15d, r15d                  ; how many
.byte:
    cmp r12, r13
    jae .rest
    shl r14d, 8
    movzx eax, byte [r12]
    or r14d, eax
    inc r12
    add r15d, 8
.out6:
    sub r15d, 6
    mov eax, r14d
    mov ecx, r15d
    shr eax, cl
    and eax, 63
    movzx esi, byte [alphabet + rax]
    mov rdi, rbx
    call buf_byte
    cmp r15d, 6
    jae .out6
    jmp .byte
.rest:
    test r15d, r15d
    jz .done
    mov ecx, 6
    sub ecx, r15d
    mov eax, r14d
    shl eax, cl
    and eax, 63
    movzx esi, byte [alphabet + rax]
    mov rdi, rbx
    call buf_byte
.done:
    LEAVE
section .rodata
alphabet:   db "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_"
section .text

; sg_jwt: the claims of a token of three parts.  in rdi, rsi = token
; out rax = node or 0
FUNC sg_jwt
    ENTER 16
    mov rbx, rdi
    mov r12, rsi
    mov dl, '.'
    call str_find_byte
    test rax, rax
    js .none
    lea rbx, [rbx + rax + 1]
    sub r12, rax
    dec r12
    mov rdi, rbx
    mov rsi, r12
    mov dl, '.'
    call str_find_byte
    test rax, rax
    js .none
    mov r13, rax                    ; length of the payload
    lea rdi, [rbx + rax + 1]
    mov rsi, r12
    sub rsi, rax
    dec rsi
    mov dl, '.'
    call str_find_byte              ; a fourth part is one too many
    test rax, rax
    jns .none
.pad:
    test r13, r13
    jz .none
    cmp byte [rbx + r13 - 1], '='
    jne .decode
    dec r13
    jmp .pad
.decode:
    mov qword [tmp + BUF.len], 0
    lea r12, [rbx + r13]
    xor r14d, r14d
    xor r15d, r15d
.next:
    cmp rbx, r12
    jae .parse
    movzx eax, byte [rbx]
    inc rbx
    mov ecx, 62
    cmp al, '+'
    je .have
    cmp al, '-'
    je .have
    mov ecx, 63
    cmp al, '/'
    je .have
    cmp al, '_'
    je .have
    lea ecx, [rax - 'A']
    cmp ecx, 26
    jb .have
    lea ecx, [rax - 'a']
    cmp ecx, 26
    jae .digit
    add ecx, 26
    jmp .have
.digit:
    lea ecx, [rax - '0']
    cmp ecx, 10
    jae .none
    add ecx, 52
.have:
    shl r14d, 6
    or r14d, ecx
    add r15d, 6
    cmp r15d, 8
    jb .next
    sub r15d, 8
    mov eax, r14d
    mov ecx, r15d
    shr eax, cl
    lea rdi, [tmp]
    mov esi, eax
    call buf_byte
    jmp .next
.parse:
    mov rdi, [tmp + BUF.ptr]
    mov rsi, [tmp + BUF.len]
    call sg_reply
    mov rax, rdx
    jmp .out
.none:
    xor eax, eax
.out:
    LEAVE
