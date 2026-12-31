; prov_curl: one HTTP request through the system curl, on the event loop (post_with_headers
; in ../src/provider.rs, timeouts as in provider/http_idle.rs). Options and body go to
; curl's stdin as `--config -`, so no credential is ever in an argv; a body over 32 KiB
; goes through a 0600 file that is removed when the transfer ends.
%include "inc/typo.inc"
%include "src/provider.inc"

INLINE_BODY equ 32 * 1024
READ_SIZE   equ 32 * 1024
STDERR_KEEP equ 4096
HEAD_LIMIT  equ 1 << 20
MAX_ANSWER  equ 512 << 20

struc TR
    .c        resb CURL_size
    .res      resb CURLRES_size
    .flags    resq 1
    .pid      resq 1
    .in_fd    resq 1
    .out_fd   resq 1            ; -1 once closed
    .err_fd   resq 1
    .wait     resq 1            ; wait status
    .head     resb BUF_size     ; bytes until the headers are whole
    .errb     resb BUF_size
    .msg      resb BUF_size
    .temp     resq 1            ; NUL-terminated path, or 0
    .temp_len resq 1
    .timer    resq 1
    .start    resq 1
    .last     resq 1
    .count    resq 1
    .io       resq 1            ; read buffer
endstruc
TF_EXITED  equ 1
TF_HEADDONE equ 2               ; headers parsed, or there are none
TF_CANCEL  equ 4
TF_TIMEOUT equ 8
TF_STOP    equ 16
TF_FAILED  equ 32
TF_DONE    equ 64

section .bss
alignb 8
temps:     resq 32              ; paths of body files still on disk
temps_len: resq 32
temps_hooked: resb 1

section .text

; prov_quoted: append a curl config string.  in rdi = BUF*, rsi, rdx = text
%define quoted prov_quoted
FUNC quoted
    ENTER
    mov rbx, rdi
    mov r12, rsi
    lea r13, [rsi + rdx]
    mov sil, '"'
    call buf_byte
.next:
    cmp r12, r13
    jae .done
    movzx r14d, byte [r12]
    inc r12
    mov r15d, r14d
    cmp r14d, '\'
    je .escape
    cmp r14d, '"'
    je .escape
    mov r15d, 'n'
    cmp r14d, 10
    je .escape
    mov r15d, 'r'
    cmp r14d, 13
    je .escape
    mov rdi, rbx
    mov esi, r14d
    call buf_byte
    jmp .next
.escape:
    mov rdi, rbx
    mov sil, '\'
    call buf_byte
    mov rdi, rbx
    mov esi, r15d
    call buf_byte
    jmp .next
.done:
    mov rdi, rbx
    mov sil, '"'
    call buf_byte
    LEAVE

; url_is_private: does the URL hold something ps must not show?  in rdi, rsi = url
PRIV url_is_private
    ENTER
    mov r12, rdi
    mov r13, rsi
    LSTR rdx, rcx, "://"
    call str_find
    mov rbx, r12
    lea r14, [r12 + r13]            ; end
    test rax, rax
    js .authority
    lea rbx, [r12 + rax + 3]
.authority:
    cmp rbx, r14
    jae .query
    movzx eax, byte [rbx]
    cmp eax, '/'
    je .query
    cmp eax, '?'
    je .query
    cmp eax, '#'
    je .query
    cmp eax, '@'
    je .yes
    inc rbx
    jmp .authority
.query:
    mov rdi, r12
    mov rsi, r13
    mov dl, '?'
    call str_find_byte
    test rax, rax
    js .no
    lea rbx, [r12 + rax + 1]
.pair:
    cmp rbx, r14
    jae .no
    mov r12, rbx                    ; name start
.name:
    cmp rbx, r14
    jae .named
    cmp byte [rbx], '='
    je .named
    cmp byte [rbx], '&'
    je .named
    inc rbx
    jmp .name
.named:
    mov r13, rbx
    sub r13, r12
    jz .skip
    STREQ r12, r13, "alt"
    jnz .skip
    STREQ r12, r13, "beta"
    jnz .skip
    STREQ r12, r13, "api-version"
    jz .yes
.skip:
    cmp rbx, r14
    jae .no
    inc rbx
    cmp byte [rbx - 1], '&'
    jne .skip
    jmp .pair
.yes:
    mov eax, 1
    LEAVE
.no:
    xor eax, eax
    LEAVE

; redact: append stderr text with credentials in URLs hidden.
; in rdi = BUF*, rsi, rdx = text
PRIV redact
    ENTER
    mov rbx, rdi
    mov r12, rsi
    lea r13, [rsi + rdx]
    mov r14d, 1                     ; at a boundary
.next:
    cmp r12, r13
    jae .done
    test r14d, r14d
    jz .copy
    ; scheme://
    mov r15, r12
.scheme:
    cmp r15, r13
    jae .noscheme
    movzx eax, byte [r15]
    cmp eax, ':'
    je .colon
    mov ecx, eax
    or ecx, 32
    sub ecx, 'a'
    cmp ecx, 26
    jb .schar
    cmp r15, r12
    je .noscheme
    sub eax, '0'
    cmp eax, 10
    jb .schar
    movzx eax, byte [r15]
    cmp eax, '+'
    je .schar
    cmp eax, '.'
    je .schar
    cmp eax, '-'
    jne .noscheme
.schar:
    inc r15
    jmp .scheme
.colon:
    lea rax, [r15 + 3]
    cmp rax, r13
    ja .noscheme
    cmp word [r15 + 1], '//'
    jne .noscheme
    cmp r15, r12
    je .noscheme
    add r15, 3
    jmp .user
.noscheme:
    mov r15, r12
.user:
    ; the last '@' before a blank or quote
    mov rax, r15
    xor ecx, ecx
.find:
    cmp rax, r13
    jae .found
    movzx edx, byte [rax]
    cmp edx, ' '
    jbe .found
    cmp edx, 39
    je .found
    cmp edx, '"'
    je .found
    cmp edx, '@'
    jne .find_next
    mov rcx, rax
.find_next:
    inc rax
    jmp .find
.found:
    test rcx, rcx
    jz .copy
    mov [rsp], rcx
    mov rdi, rbx
    mov rsi, r12
    mov rdx, r15
    sub rdx, r12
    call buf_append
    mov rdi, rbx
    LSTR rsi, rdx, "***@"
    call buf_append
    mov r12, [rsp]
    inc r12
    xor r14d, r14d
    jmp .next
.copy:
    movzx r15d, byte [r12]
    mov rdi, rbx
    mov esi, r15d
    call buf_byte
    inc r12
    xor r14d, r14d
    cmp r15d, ' '
    jbe .boundary
    cmp r15d, 39
    je .boundary
    cmp r15d, '"'
    je .boundary
    cmp r15d, '('
    je .boundary
    cmp r15d, '['
    je .boundary
    cmp r15d, '='
    jne .next
.boundary:
    mov r14d, 1
    jmp .next
.done:
    LEAVE

; temp_remove_all: the exit function: no request body stays on disk
PRIV temp_remove_all
    ENTER
    xor ebx, ebx
.next:
    lea rax, [temps]
    mov rdi, [rax + rbx * 8]
    test rdi, rdi
    jz .skip
    lea rax, [temps_len]
    mov rsi, [rax + rbx * 8]
    call file_unlink
.skip:
    inc ebx
    cmp ebx, 32
    jb .next
    LEAVE

; temp_slot: replace the entry equal to rdi by rsi, rdx
PRIV temp_slot
    lea rax, [temps]
    xor ecx, ecx
.next:
    cmp [rax + rcx * 8], rdi
    je .found
    inc ecx
    cmp ecx, 32
    jb .next
    ret
.found:
    mov [rax + rcx * 8], rsi
    lea rax, [temps_len]
    mov [rax + rcx * 8], rdx
    ret

; prov_curl: see src/hooks.inc.  in rdi = CURL*   out rax = handle
FUNC prov_curl
    ENTER SPAWN_size + BUF_size + 160
    ; L(0) SPAWN, L(SPAWN_size) config, then argv
    %define CONF L(SPAWN_size)
    %define ARGV L(SPAWN_size + BUF_size)
    mov r12, rdi
    mov rdi, [r12 + CURL.arena]
    mov esi, TR_size
    call arena_zalloc
    mov rbx, rax
    lea rdi, [rbx + TR.c]
    mov rsi, r12
    mov edx, CURL_size
    call mem_copy
    mov rdi, [r12 + CURL.arena]
    mov esi, READ_SIZE
    call arena_alloc
    mov [rbx + TR.io], rax
    mov qword [rbx + TR.out_fd], -1
    mov qword [rbx + TR.err_fd], -1
    lea rdi, [L(0)]
    mov esi, SPAWN_size + BUF_size
    call mem_zero
    ; headers
    mov r13, [rbx + TR.c + CURL.headers]
    test r13, r13
    jz .body
    mov r14, [r13 + BUF.ptr]
    mov r15, [r13 + BUF.len]
    add r15, r14
.header:
    cmp r14, r15
    jae .body
    lea rdi, [CONF]
    LSTR rsi, rdx, "header = "
    call buf_append
    lea rdi, [CONF]
    mov rsi, [r14 + STR.ptr]
    mov rdx, [r14 + STR.len]
    call quoted
    lea rdi, [CONF]
    mov sil, 10
    call buf_byte
    add r14, STR_size
    jmp .header
.body:
    lea rdi, [CONF]
    LSTR rsi, rdx, "data-binary = "
    call buf_append
    mov r14, [rbx + TR.c + CURL.body + STR.ptr]
    mov r15, [rbx + TR.c + CURL.body + STR.len]
    cmp r15, INLINE_BODY
    jbe .inline
    mov rdi, [rbx + TR.c + CURL.arena]
    LSTR rsi, rdx, "typo-request-body-"
    mov rcx, r14
    mov r8, r15
    call file_temp
    test rax, rax
    js .inline                      ; a full disk: the body goes inline
    mov [rbx + TR.temp], rdx
    mov r13, rdx
    mov edi, eax
    call sys_close
    mov rdi, r13
    call str_len
    mov [rbx + TR.temp_len], rax
    cmp byte [temps_hooked], 0
    jne .hooked
    mov byte [temps_hooked], 1
    lea rdi, [temp_remove_all]
    call exit_add
.hooked:
    xor edi, edi
    mov rsi, r13
    mov rdx, [rbx + TR.temp_len]
    call temp_slot
    ; "@path"
    mov qword [rbx + TR.head + BUF.len], 0
    lea rdi, [rbx + TR.head]
    mov sil, '@'
    call buf_byte
    lea rdi, [rbx + TR.head]
    mov rsi, r13
    mov rdx, [rbx + TR.temp_len]
    call buf_append
    lea rdi, [CONF]
    mov rsi, [rbx + TR.head + BUF.ptr]
    mov rdx, [rbx + TR.head + BUF.len]
    call quoted
    mov qword [rbx + TR.head + BUF.len], 0
    jmp .url
.inline:
    lea rdi, [CONF]
    mov rsi, r14
    mov rdx, r15
    call quoted
.url:
    lea rdi, [CONF]
    mov sil, 10
    call buf_byte
    mov rdi, [rbx + TR.c + CURL.url + STR.ptr]
    mov rsi, [rbx + TR.c + CURL.url + STR.len]
    call url_is_private
    mov r14d, eax
    test eax, eax
    jz .spawn
    lea rdi, [CONF]
    LSTR rsi, rdx, "url = "
    call buf_append
    lea rdi, [CONF]
    mov rsi, [rbx + TR.c + CURL.url + STR.ptr]
    mov rdx, [rbx + TR.c + CURL.url + STR.len]
    call quoted
    lea rdi, [CONF]
    mov sil, 10
    call buf_byte
.spawn:
    ; argv
    lea rdi, [ARGV]
    lea rsi, [curl_args]
    mov edx, curl_args_end - curl_args
    call mem_copy
    xor eax, eax
    lea r15, [ARGV + (curl_args_end - curl_args)]
    mov [r15 + 8], rax
    test r14d, r14d
    jnz .no_url
    mov rdi, [rbx + TR.c + CURL.arena]
    mov rsi, [rbx + TR.c + CURL.url + STR.ptr]
    mov rdx, [rbx + TR.c + CURL.url + STR.len]
    call arena_dup
.no_url:
    mov [r15], rax
    lea rax, [ARGV]
    mov [L(0) + SPAWN.argv], rax
    mov qword [L(0) + SPAWN.flags], SP_PIPE_IN | SP_PIPE_OUT | SP_PIPE_ERR | SP_GROUP | SP_LISTED | SP_NONBLOCK
    lea rdi, [L(0)]
    call proc_spawn
    test rax, rax
    jns .started
    mov rdi, rax
    call err_text
    mov rsi, rax
    lea rdi, [rbx + TR.msg]
    call buf_append
    or qword [rbx + TR.flags], TF_FAILED | TF_EXITED | TF_HEADDONE
    lea rdi, [finish]
    mov rsi, rbx
    call loop_defer
    jmp .out
.started:
    mov rax, [L(0) + SPAWN.pid]
    mov [rbx + TR.pid], rax
    mov rax, [L(0) + SPAWN.out_fd]
    mov [rbx + TR.out_fd], rax
    mov rax, [L(0) + SPAWN.err_fd]
    mov [rbx + TR.err_fd], rax
    mov r14, [L(0) + SPAWN.in_fd]
    mov edi, r14d
    mov rsi, [CONF + BUF.ptr]
    mov rdx, [CONF + BUF.len]
    call sys_write_all              ; a curl that left early shows in its exit status
    mov edi, r14d
    call sys_close
    mov edi, [rbx + TR.out_fd]
    mov esi, 1
    lea rdx, [on_stdout]
    mov rcx, rbx
    call loop_fd_add
    mov edi, [rbx + TR.err_fd]
    mov esi, 1
    lea rdx, [on_stderr]
    mov rcx, rbx
    call loop_fd_add
    mov edi, [rbx + TR.pid]
    lea rsi, [on_exit]
    mov rdx, rbx
    call loop_child_add
    call time_mono_ms
    mov [rbx + TR.start], rax
    mov [rbx + TR.last], rax
    mov rdi, rbx
    call arm
.out:
    lea rdi, [CONF]
    call buf_free
    mov rax, rbx
    LEAVE

; deadline: in rdi = TR*   out rax = the next deadline (monotonic ms) or -1, edx = kind
; (0 idle, 1 headers, 2 request), rcx = its limit
PRIV deadline
    mov r8, -1
    xor edx, edx
    xor ecx, ecx
    mov rax, [rdi + TR.c + CURL.idle_ms]
    test rax, rax
    jz .headers
    mov r8, rax
    add r8, [rdi + TR.last]
    mov rcx, rax
.headers:
    test qword [rdi + TR.flags], TF_HEADDONE
    jnz .total
    mov rax, [rdi + TR.c + CURL.headers_ms]
    test rax, rax
    jz .total
    mov r9, rax
    add r9, [rdi + TR.start]
    cmp r9, r8
    ja .total
    mov r8, r9
    mov rcx, rax
    mov edx, 1
.total:
    mov rax, [rdi + TR.c + CURL.total_ms]
    test rax, rax
    jz .done
    mov r9, rax
    add r9, [rdi + TR.start]
    cmp r9, r8
    ja .done
    mov r8, r9
    mov rcx, rax
    mov edx, 2
.done:
    mov rax, r8
    ret

; arm: set the timer for the next deadline.  in rdi = TR*
PRIV arm
    push rbx
    push r12
    sub rsp, 8
    mov rbx, rdi
    call deadline
    cmp rax, -1
    je .out
    mov r12, rax
    call time_mono_ms
    mov rdi, r12
    sub rdi, rax
    jge .set
    xor edi, edi
.set:
    lea rsi, [on_timer]
    mov rdx, rbx
    call loop_timer_add
    mov [rbx + TR.timer], rax
.out:
    add rsp, 8
    pop r12
    pop rbx
    ret

PRIV on_timer                       ; (rdi = TR*)
    ENTER 32
    mov rbx, rdi
    mov qword [rbx + TR.timer], 0
    call deadline
    cmp rax, -1
    je .out
    mov r12, rax
    mov r13, rdx
    mov r14, rcx
    call time_mono_ms
    cmp rax, r12
    jae .expired
    mov rdi, rbx
    call arm
    jmp .out
.expired:
    lea rsi, [t_idle]
    cmp r13, 1
    jb .say
    lea rsi, [t_headers]
    je .say
    lea rsi, [t_total]
.say:
    lea rdi, [rbx + TR.msg]
    BFMT rdi, "%z after %ums", rsi, r14
    or qword [rbx + TR.flags], TF_TIMEOUT
    mov rdi, rbx
    call end_child
.out:
    LEAVE

; end_child: kill curl; its pipes close and the exit is reported.  in rdi = TR*
PRIV end_child
    sub rsp, 8
    test qword [rdi + TR.flags], TF_EXITED
    jnz .out
    mov edi, [rdi + TR.pid]
    mov esi, 9
    call proc_kill_group
.out:
    add rsp, 8
    ret

; prov_curl_cancel: in rdi = handle
FUNC prov_curl_cancel
    sub rsp, 8
    test qword [rdi + TR.flags], TF_DONE | TF_CANCEL
    jnz .out
    or qword [rdi + TR.flags], TF_CANCEL
    call end_child
.out:
    add rsp, 8
    ret

PRIV on_stderr                      ; (rdi = TR*)
    push rbx
    mov rbx, rdi
    call read_stderr
    pop rbx
    ret

; read_stderr: rbx = TR*. One read; the first STDERR_KEEP bytes are kept.
PRIV read_stderr
    sub rsp, 8
    cmp qword [rbx + TR.err_fd], -1
    je .out
.again:
    mov edi, [rbx + TR.err_fd]
    mov rsi, [rbx + TR.io]
    mov edx, READ_SIZE
    call sys_read
    cmp rax, -EAGAIN
    je .out
    test rax, rax
    jle .close
    mov rdx, STDERR_KEEP
    sub rdx, [rbx + TR.errb + BUF.len]
    jbe .out
    cmp rax, rdx
    cmovb rdx, rax
    lea rdi, [rbx + TR.errb]
    mov rsi, [rbx + TR.io]
    call buf_append
    jmp .out
.close:
    mov edi, [rbx + TR.err_fd]
    call loop_fd_del
    mov edi, [rbx + TR.err_fd]
    call sys_close
    mov qword [rbx + TR.err_fd], -1
.out:
    add rsp, 8
    ret

; data: give bytes to the caller.  rbx = TR*, rsi, rdx = bytes
PRIV data
    sub rsp, 8
    test rdx, rdx
    jz .out
    test qword [rbx + TR.flags], TF_STOP | TF_CANCEL | TF_FAILED | TF_TIMEOUT
    jnz .out
    mov rax, [rbx + TR.c + CURL.on_data]
    test rax, rax
    jz .out
    mov rdi, [rbx + TR.c + CURL.ctx]
    call rax
    test eax, eax
    jz .out
    or qword [rbx + TR.flags], TF_STOP
    mov rdi, rbx
    call end_child
.out:
    add rsp, 8
    ret

; fail: rbx = TR*, rsi, rdx = message; ends the transfer
PRIV fail
    sub rsp, 8
    or qword [rbx + TR.flags], TF_FAILED | TF_HEADDONE
    lea rdi, [rbx + TR.msg]
    call buf_append
    mov rdi, rbx
    call end_child
    add rsp, 8
    ret

; headers: try to read the header block gathered in .head.  rbx = TR*
PRIV headers
    ENTER 64
    ; L(0) status, L(8) node, L(16) reason, L(24) reason len
.again:
    mov r12, [rbx + TR.head + BUF.ptr]
    mov r13, [rbx + TR.head + BUF.len]
    cmp r13, 5
    jae .check
    mov rdi, r12
    mov rsi, r13
    LSTR rdx, rcx, "HTTP/"
    mov rcx, r13
    call str_eq
    test eax, eax
    jnz .out                        ; still could be
    jmp .none
.check:
    cmp dword [r12], "HTTP"
    jne .none
    cmp byte [r12 + 4], '/'
    jne .none
    ; the block ends at an empty line
    lea r14, [r12 + r13]
    mov r15, r12
.line:
    mov rdi, r15
    mov rsi, r14
    sub rsi, r15
    mov dl, 10
    call str_find_byte
    test rax, rax
    js .incomplete
    mov rcx, rax
    lea r15, [r15 + rax + 1]
    test rcx, rcx
    jz .whole
    cmp rcx, 1
    jne .line
    cmp byte [r15 - 2], 13
    jne .line
.whole:
    ; r15 = first byte after the block; parse the lines
    mov rax, [rbx + TR.c + CURL.arena]
    mov rdi, rax
    call json_new_obj
    mov [L(8)], rax
    ; status line: HTTP/x code reason
    mov rdi, r12
    mov rsi, r15
    sub rsi, r12
    mov dl, 10
    call str_find_byte
    lea r13, [r12 + rax]            ; end of the status line
    mov r14, r12
.proto:
    cmp r14, r13
    jae .bad
    cmp byte [r14], ' '
    je .code_at
    inc r14
    jmp .proto
.code_at:
    cmp byte [r14], ' '
    jne .code
    inc r14
    jmp .code_at
.code:
    xor eax, eax
    xor ecx, ecx
.digit:
    cmp r14, r13
    jae .coded
    movzx edx, byte [r14]
    sub edx, '0'
    cmp edx, 9
    ja .coded
    imul eax, eax, 10
    add eax, edx
    inc ecx
    inc r14
    cmp ecx, 5
    jb .digit
.coded:
    test ecx, ecx
    jz .bad
    mov [L(0)], rax
    mov rdi, r14
    mov rsi, r13
    sub rsi, r14
    call str_trim
    mov [L(16)], rax
    mov [L(24)], rdx
    lea r14, [r13 + 1]              ; first header
.header:
    cmp r14, r15
    jae .parsed
    mov rdi, r14
    mov rsi, r15
    sub rsi, r14
    mov dl, 10
    call str_find_byte
    lea r13, [r14 + rax]
    mov rdi, r14
    mov rsi, rax
    mov dl, ':'
    call str_find_byte
    test rax, rax
    js .next_header
    mov r12, rax                    ; name length
    lea rdi, [r14 + rax + 1]
    mov rsi, r13
    sub rsi, rdi
    call str_trim
    mov [L(32)], rax
    mov [L(40)], rdx
    ; the name in lower case, the value made valid UTF-8
    mov qword [rbx + TR.msg + BUF.len], 0
    lea rdi, [rbx + TR.msg]
    mov rsi, r14
    mov rdx, r12
    call utf8_lossy
    mov rax, [rbx + TR.msg + BUF.len]
    mov [L(48)], rax
    mov rdi, [rbx + TR.c + CURL.arena]
    mov rsi, [rbx + TR.msg + BUF.ptr]
    mov rdx, rax
    call arena_dup
    mov r12, rax
    xor ecx, ecx
.lower:
    cmp rcx, [L(48)]
    jae .lowered
    movzx eax, byte [r12 + rcx]
    sub eax, 'A'
    cmp eax, 25
    ja .keep
    or byte [r12 + rcx], 32
.keep:
    inc rcx
    jmp .lower
.lowered:
    mov qword [rbx + TR.msg + BUF.len], 0
    ; join repeated headers with ", "
    mov rdi, [L(8)]
    mov rsi, r12
    mov rdx, [L(48)]
    call json_get_str
    test rax, rax
    jz .value
    mov rsi, rax
    lea rdi, [rbx + TR.msg]
    call buf_append
    lea rdi, [rbx + TR.msg]
    LSTR rsi, rdx, ", "
    call buf_append
.value:
    lea rdi, [rbx + TR.msg]
    mov rsi, [L(32)]
    mov rdx, [L(40)]
    call utf8_lossy
    mov rdi, [rbx + TR.c + CURL.arena]
    mov rsi, [rbx + TR.msg + BUF.ptr]
    mov rdx, [rbx + TR.msg + BUF.len]
    call arena_dup
    mov r9, rdx
    mov r8, rax
    mov rdi, [rbx + TR.c + CURL.arena]
    mov rsi, [L(8)]
    mov rdx, r12
    mov rcx, [L(48)]
    call json_set_str
    mov qword [rbx + TR.msg + BUF.len], 0
.next_header:
    lea r14, [r13 + 1]
    jmp .header
.parsed:
    ; drop the block; 1xx answers are followed by another one
    mov rsi, r15
    sub rsi, [rbx + TR.head + BUF.ptr]
    lea rdi, [rbx + TR.head]
    call buf_consume
    mov rax, [L(0)]
    cmp rax, 101
    je .final
    cmp rax, 100
    jb .final
    cmp rax, 200
    jb .again
.final:
    or qword [rbx + TR.flags], TF_HEADDONE
    mov [rbx + TR.res + CURLRES.status], rax
    mov rax, [rbx + TR.c + CURL.on_head]
    test rax, rax
    jz .rest
    mov rdi, [rbx + TR.c + CURL.ctx]
    mov esi, [L(0)]
    mov rdx, [L(8)]
    mov rcx, [L(16)]
    mov r8, [L(24)]
    call rax
    jmp .rest
.none:
    or qword [rbx + TR.flags], TF_HEADDONE
.rest:
    mov rsi, [rbx + TR.head + BUF.ptr]
    mov rdx, [rbx + TR.head + BUF.len]
    call data
    mov qword [rbx + TR.head + BUF.len], 0
    jmp .out
.incomplete:
    cmp r13, HEAD_LIMIT
    jb .out
.bad:
    LSTR rsi, rdx, "Expected HTTP response status"
    call fail
.out:
    LEAVE

PRIV on_stdout                      ; (rdi = TR*)
    ENTER
    mov rbx, rdi
    call read_stdout
    LEAVE

; read_stdout: rbx = TR*. One read. out eax = 1 when that ended the transfer: the
; callback may have released the request, and the TR with it.
PRIV read_stdout
    push r12
    cmp qword [rbx + TR.out_fd], -1
    je .out
    mov edi, [rbx + TR.out_fd]
    mov rsi, [rbx + TR.io]
    mov edx, READ_SIZE
    call sys_read
    cmp rax, -EAGAIN
    je .out
    test rax, rax
    jle .eof
    mov r12, rax
    mov qword [rbx + TR.res + CURLRES.received], 1
    call time_mono_ms
    mov [rbx + TR.last], rax
    add [rbx + TR.count], r12
    cmp qword [rbx + TR.count], MAX_ANSWER
    ja .large
    test qword [rbx + TR.flags], TF_STOP | TF_CANCEL | TF_FAILED | TF_TIMEOUT
    jnz .out
    test qword [rbx + TR.flags], TF_HEADDONE
    jnz .body
    lea rdi, [rbx + TR.head]
    mov rsi, [rbx + TR.io]
    mov rdx, r12
    call buf_append
    call headers
    jmp .out
.body:
    mov rsi, [rbx + TR.io]
    mov rdx, r12
    call data
    jmp .out
.large:
    LSTR rsi, rdx, "The provider's answer is larger than 512 MB, so Typo stopped reading it."
    call fail
    jmp .out
.eof:
    mov edi, [rbx + TR.out_fd]
    call loop_fd_del
    mov edi, [rbx + TR.out_fd]
    call sys_close
    mov qword [rbx + TR.out_fd], -1
    test qword [rbx + TR.flags], TF_EXITED
    jz .out
    mov rdi, rbx
    call finish
    mov eax, 1
    pop r12
    ret
.out:
    xor eax, eax
    pop r12
    ret

PRIV on_exit                        ; (rdi = TR*, esi = wait status)
    ENTER
    mov rbx, rdi
    or qword [rbx + TR.flags], TF_EXITED
    mov [rbx + TR.wait], rsi
    ; take what is still in the pipe
.drain:
    cmp qword [rbx + TR.out_fd], -1
    je .done
    mov edi, [rbx + TR.out_fd]
    mov esi, 1
    xor edx, edx
    call sys_poll1
    test rax, rax
    jle .done                       ; the loop calls again when more is there
    call read_stdout
    test eax, eax
    jz .drain
    LEAVE
.done:
    cmp qword [rbx + TR.out_fd], -1
    jne .out
    mov rdi, rbx
    call finish
.out:
    LEAVE

; finish: the transfer is over; report it once.  in rdi = TR*
PRIV finish
    ENTER
    mov rbx, rdi
    test qword [rbx + TR.flags], TF_DONE
    jnz .out
    ; headers that never ended
    test qword [rbx + TR.flags], TF_HEADDONE | TF_CANCEL | TF_TIMEOUT | TF_FAILED
    jnz .headed
    mov r12, [rbx + TR.head + BUF.len]
    test r12, r12
    jz .headed
    cmp r12, 5
    jb .short
    LSTR rsi, rdx, "Incomplete HTTP response headers"
    lea rdi, [rbx + TR.msg]
    call buf_append
    or qword [rbx + TR.flags], TF_FAILED
    jmp .headed
.short:
    mov rsi, [rbx + TR.head + BUF.ptr]
    mov rdx, r12
    or qword [rbx + TR.flags], TF_HEADDONE
    call data
.headed:
    or qword [rbx + TR.flags], TF_DONE
    call read_stderr
    cmp qword [rbx + TR.err_fd], -1
    je .closed
    mov edi, [rbx + TR.err_fd]
    call loop_fd_del
    mov edi, [rbx + TR.err_fd]
    call sys_close
    mov qword [rbx + TR.err_fd], -1
.closed:
    mov rdi, [rbx + TR.timer]
    test rdi, rdi
    jz .untimed
    call loop_timer_del
.untimed:
    mov r12, [rbx + TR.temp]
    test r12, r12
    jz .kept
    mov rdi, r12
    mov rsi, [rbx + TR.temp_len]
    call file_unlink
    mov rdi, r12
    xor esi, esi
    xor edx, edx
    call temp_slot
.kept:
    mov edi, [rbx + TR.wait]
    call proc_exit_code
    mov [rbx + TR.res + CURLRES.exit], rax
    xor eax, eax
    test qword [rbx + TR.flags], TF_STOP
    setnz al
    mov [rbx + TR.res + CURLRES.stopped], rax
    ; stderr: trimmed, credentials hidden
    mov rdi, [rbx + TR.errb + BUF.ptr]
    mov rsi, [rbx + TR.errb + BUF.len]
    test rsi, rsi
    jz .said
    mov qword [rbx + TR.head + BUF.len], 0
    lea rdi, [rbx + TR.head]
    mov rsi, [rbx + TR.errb + BUF.ptr]
    mov rdx, [rbx + TR.errb + BUF.len]
    call utf8_lossy
    mov rdi, [rbx + TR.head + BUF.ptr]
    mov rsi, [rbx + TR.head + BUF.len]
    call str_trim
    mov r12, rax
    mov r13, rdx
    mov qword [rbx + TR.errb + BUF.len], 0
    lea rdi, [rbx + TR.errb]
    mov rsi, r12
    mov rdx, r13
    call redact
    mov rdi, [rbx + TR.c + CURL.arena]
    mov rsi, [rbx + TR.errb + BUF.ptr]
    mov rdx, [rbx + TR.errb + BUF.len]
    call arena_dup
    mov [rbx + TR.res + CURLRES.stderr + STR.ptr], rax
    mov [rbx + TR.res + CURLRES.stderr + STR.len], rdx
.said:
    test qword [rbx + TR.flags], TF_CANCEL
    jnz .cancelled
    test qword [rbx + TR.flags], TF_TIMEOUT | TF_FAILED
    jz .report
    mov qword [rbx + TR.res + CURLRES.result], -E_MSG
    mov rdi, [rbx + TR.c + CURL.arena]
    mov rsi, [rbx + TR.msg + BUF.ptr]
    mov rdx, [rbx + TR.msg + BUF.len]
    call arena_dup
    mov [rbx + TR.res + CURLRES.msg + STR.ptr], rax
    mov [rbx + TR.res + CURLRES.msg + STR.len], rdx
    jmp .report
.cancelled:
    mov qword [rbx + TR.res + CURLRES.result], -E_CANCELLED
.report:
    lea rdi, [rbx + TR.head]
    call buf_free
    lea rdi, [rbx + TR.errb]
    call buf_free
    lea rdi, [rbx + TR.msg]
    call buf_free
    mov rax, [rbx + TR.c + CURL.on_done]
    test rax, rax
    jz .out
    mov rdi, [rbx + TR.c + CURL.ctx]
    lea rsi, [rbx + TR.res]
    call rax
.out:
    LEAVE

section .rodata
a0: db "curl", 0
a1: db "--disable", 0
a2: db "--dump-header", 0
a3: db "-", 0
a4: db "--suppress-connect-headers", 0
a5: db "--globoff", 0
a6: db "--proto", 0
a7: db "=http,https", 0
a8: db "--silent", 0
a9: db "--show-error", 0
a10: db "--no-buffer", 0
a11: db "--fail-with-body", 0
a12: db "--config", 0
align 8
curl_args: dq a0, a1, a2, a3, a4, a5, a6, a7, a8, a9, a10, a11, a12, a3
curl_args_end:
t_idle: db "HTTP provider idle timeout", 0
t_headers: db "HTTP response headers timed out", 0
t_total: db "Provider request timed out", 0
