; MCP client: JSON-RPC over a child's stdio or streamable HTTP through curl, on the event
; loop (../src/mcp/client.rs, stdio.rs, http.rs).
%include "inc/typo.inc"
%include "src/mcp.inc"
%include "src/provider.inc"

MAX_MESSAGE equ 16 << 20
STDERR_TAIL equ 64 << 10
ERROR_BODY  equ 4096
EPOLLIN     equ 1
EPOLLOUT    equ 4
SIGTERM     equ 15
SIGKILL     equ 9

section .bss
alignb 8
free_reqs:  resq 1
free_srvs:  resq 1
g_root:     resq 2              ; workspace uri, set by the first connect
g_rootname: resq 2
text:       resb BUF_size       ; scratch of one synchronous step
logline:    resb BUF_size

section .text

; ---- small helpers ----

; set_err: the failure text of a server.  in rdi = SRV*, rsi, rdx = text
PRIV set_err
    push rbx
    push r12
    push r13
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    mov qword [rbx + SRV.err + BUF.len], 0
    lea rdi, [rbx + SRV.err]
    mov rsi, r12
    mov rdx, r13
    call buf_append
    pop r13
    pop r12
    pop rbx
    ret

; mcc_err_text: in rdi = SRV*      out rax, rdx = why it failed
FUNC mcc_err_text
    mov rax, [rdi + SRV.err + BUF.ptr]
    mov rdx, [rdi + SRV.err + BUF.len]
    ret

; ---- requests ----

; req_new: in rdi = SRV*      out rax = zeroed REQ with its own arena
PRIV req_new
    push rbx
    push r12
    push r13
    mov r12, rdi
    mov rbx, [free_reqs]
    test rbx, rbx
    jz .fresh
    mov rax, [rbx + REQ.next]
    mov [free_reqs], rax
    mov r13, [rbx + REQ.arena]
    jmp .zero
.fresh:
    lea rdi, [arena_perm]
    mov esi, REQ_size
    call arena_zalloc
    mov rbx, rax
    lea rdi, [arena_perm]
    mov esi, ARENA_size
    call arena_zalloc
    mov r13, rax
.zero:
    mov rdi, rbx
    mov esi, REQ_size
    call mem_zero
    mov [rbx + REQ.arena], r13
    mov [rbx + REQ.srv], r12
    mov rax, rbx
    pop r13
    pop r12
    pop rbx
    ret

; req_free: in rdi = REQ* that is unlinked and has no transfer
PRIV req_free
    push rbx
    mov rbx, rdi
    lea rdi, [rbx + REQ.body]
    call buf_free
    mov rdi, [rbx + REQ.arena]
    call arena_reset
    mov rax, [free_reqs]
    mov [rbx + REQ.next], rax
    mov [free_reqs], rbx
    pop rbx
    ret

; unlink_req: take a request off its server's list.  in rdi = REQ*
PRIV unlink_req
    mov rax, [rdi + REQ.srv]
    lea rax, [rax + SRV.reqs]
.next:
    mov rcx, [rax]
    test rcx, rcx
    jz .out
    cmp rcx, rdi
    jne .step
    mov rdx, [rdi + REQ.next]
    mov [rax], rdx
    ret
.step:
    lea rax, [rcx + REQ.next]
    jmp .next
.out:
    ret

; finish: deliver the outcome of a request, once.
; in  rdi = REQ*, rsi = result node or 0, rdx, rcx = error text
PRIV finish
    ENTER
    mov rbx, rdi
    cmp qword [rbx + REQ.done], 0
    jne .out
    mov qword [rbx + REQ.done], 1
    mov r12, rsi
    mov r13, rdx
    mov r14, rcx
    mov rdi, [rbx + REQ.timer]
    test rdi, rdi
    jz .unlink
    call loop_timer_del
.unlink:
    mov rdi, rbx
    call unlink_req
    mov rax, [rbx + REQ.cb]
    test rax, rax
    jz .free
    mov rdi, [rbx + REQ.ctx]
    mov rsi, r12
    mov rdx, r13
    mov rcx, r14
    ; the request stays alive while the callback runs
    mov r15, [rbx + REQ.curl]
    mov qword [rbx + REQ.curl], -1
    call rax
    mov [rbx + REQ.curl], r15
.free:
    cmp qword [rbx + REQ.curl], 0
    jne .out                    ; on_done frees it
    mov rdi, rbx
    call req_free
.out:
    LEAVE

%macro FINISH_ERR 2                 ; request register, constant text
    mov rdi, %1
    xor esi, esi
    LSTR rdx, rcx, %2
    call finish
%endmacro

; on_timeout: (rdi = REQ*)
PRIV on_timeout
    ENTER 16
    mov rbx, rdi
    mov qword [rbx + REQ.timer], 0
    mov r12, [rbx + REQ.srv]
    mov rdi, rbx
    mov rsi, r12
    LSTR rdx, rcx, "Request timed out"
    call tell_cancelled
    mov rdi, [rbx + REQ.curl]
    test rdi, rdi
    jz .say
    call prov_curl_cancel
.say:
    mov qword [text + BUF.len], 0
    mov r13, [r12 + SRV.timeout]
    lea rdi, [text]
    BFMT rdi, "MCP request timed out after %ums", r13
    mov rdi, rbx
    xor esi, esi
    mov rdx, [text + BUF.ptr]
    mov rcx, [text + BUF.len]
    call finish
    LEAVE

; tell_cancelled: notifications/cancelled for a request other than initialize
; in  rdi = REQ*, rsi = SRV*, rdx, rcx = reason
PRIV tell_cancelled
    ENTER
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    mov r14, rcx
    STREQ [rbx + REQ.method], [rbx + REQ.method + 8], "initialize"
    jnz .out
    mov rdi, [rbx + REQ.arena]
    call json_new_obj
    mov r15, rax
    mov rdi, [rbx + REQ.arena]
    JSETI rdi, r15, "requestId", [rbx + REQ.id]
    mov rdi, [rbx + REQ.arena]
    JSETS rdi, r15, "reason", r13, r14
    mov rdi, r12
    LSTR rsi, rdx, "notifications/cancelled"
    mov rcx, r15
    xor r8d, r8d
    xor r9d, r9d
    call notify
.out:
    LEAVE

; mcc_cancel: stop a pending request.  in rdi = REQ*
FUNC mcc_cancel
    ENTER
    mov rbx, rdi
    cmp qword [rbx + REQ.done], 0
    jne .out
    mov rsi, [rbx + REQ.srv]
    LSTR rdx, rcx, "Aborted"
    call tell_cancelled
    mov rdi, [rbx + REQ.curl]
    test rdi, rdi
    jz .say
    call prov_curl_cancel
.say:
    FINISH_ERR rbx, "MCP request aborted"
.out:
    LEAVE

; envelope: build the JSON-RPC message of a request into the text buffer
; in  rdi = REQ*       out text = the message
PRIV envelope
    ENTER 16
    mov rbx, rdi
    mov rdi, [rbx + REQ.arena]
    call json_new_obj
    mov r12, rax
    mov rdi, [rbx + REQ.arena]
    LSTR r8, r9, "2.0"
    mov rsi, r12
    LSTR rdx, rcx, "jsonrpc"
    call json_set_str
    cmp qword [rbx + REQ.id], 0
    je .method
    mov rax, [rbx + REQ.id]
    mov [L(0)], rax
    cmp qword [rbx + REQ.kind], RQ_NOTIFY
    je .method
    mov rdi, [rbx + REQ.arena]
    JSETI rdi, r12, "id", [L(0)]
.method:
    cmp qword [rbx + REQ.method + 8], 0
    je .params                  ; a reply: id and result or error
    mov rdi, [rbx + REQ.arena]
    JSETS rdi, r12, "method", [rbx + REQ.method], [rbx + REQ.method + 8]
.params:
    mov r13, [rbx + REQ.params]
    test r13, r13
    jz .write
    cmp qword [rbx + REQ.method + 8], 0
    jne .plain
    ; reply: the members of params are members of the message
    mov r14, [r13 + JN.ptr]
.member:
    test r14, r14
    jz .write
    mov r15, [r14 + JN.next]
    mov qword [r14 + JN.next], 0
    mov rdi, [rbx + REQ.arena]
    mov rsi, r12
    mov rdx, [r14 + JN.key]
    mov rcx, [r14 + JN.klen]
    mov r8, r14
    call json_set
    mov r14, r15
    jmp .member
.plain:
    mov rdi, [rbx + REQ.arena]
    JSETN rdi, r12, "params", r13
.write:
    mov qword [text + BUF.len], 0
    lea rdi, [text]
    mov rsi, r12
    call json_write
    LEAVE

; ---- sending ----

; stdin_write: queue bytes for a server's stdin.  in rdi = SRV*, rsi, rdx = bytes
PRIV stdin_write
    ENTER
    mov rbx, rdi
    cmp qword [rbx + SRV.in_fd], 0
    je .out
    lea rdi, [rbx + SRV.wbuf]
    call buf_append
    mov rdi, rbx
    call on_writable
.out:
    LEAVE

; on_writable: (rdi = SRV*) write what is queued
PRIV on_writable
    ENTER
    mov rbx, rdi
.next:
    cmp qword [rbx + SRV.wbuf + BUF.len], 0
    je .empty
    mov edi, [rbx + SRV.in_fd]
    mov rsi, [rbx + SRV.wbuf + BUF.ptr]
    mov rdx, [rbx + SRV.wbuf + BUF.len]
    call sys_write
    cmp rax, -EAGAIN
    je .wait
    test rax, rax
    js .broken
    lea rdi, [rbx + SRV.wbuf]
    mov rsi, rax
    call buf_consume
    jmp .next
.wait:
    mov edi, [rbx + SRV.in_fd]
    mov esi, EPOLLOUT
    lea rdx, [on_writable]
    mov rcx, rbx
    call loop_fd_add
    LEAVE
.broken:                        ; the server left; its stdout tells
    mov qword [rbx + SRV.wbuf + BUF.len], 0
.empty:
    mov edi, [rbx + SRV.in_fd]
    call loop_fd_del
    LEAVE

; send: put a request on the wire.  in rdi = REQ*
PRIV send
    ENTER 16
    mov rbx, rdi
    mov r12, [rbx + REQ.srv]
    call envelope
    cmp qword [r12 + SRV.http], 0
    jne .http
    lea rdi, [text]
    mov sil, 10
    call buf_byte
    mov rdi, r12
    mov rsi, [text + BUF.ptr]
    mov rdx, [text + BUF.len]
    call stdin_write
    ; a message without a reply is done once it is queued
    cmp qword [rbx + REQ.kind], RQ_NOTIFY
    jne .out
    mov rdi, rbx
    xor esi, esi
    xor edx, edx
    xor ecx, ecx
    call finish
    jmp .out
.http:
    mov rdi, rbx
    call post
.out:
    LEAVE

; header: append "name: value" to the header rows.  in rdi = ARENA*, rsi = BUF* rows,
; rdx, rcx = name, r8, r9 = value
PRIV header
    ENTER BUF_size + 8
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    mov r14, rcx
    xor eax, eax
    mov [L(0)], rax
    mov [L(8)], rax
    mov [L(16)], rax
    mov r15, r8
    mov [L(24)], r9
    lea rdi, [L(0)]
    mov rsi, r13
    mov rdx, r14
    call buf_append
    lea rdi, [L(0)]
    LSTR rsi, rdx, ": "
    call buf_append
    lea rdi, [L(0)]
    mov rsi, r15
    mov rdx, [L(24)]
    call buf_append
    mov rdi, rbx
    lea rsi, [L(0)]
    call buf_dup
    mov rsi, rax
    mov rdi, r12
    call buf_str
    lea rdi, [L(0)]
    call buf_free
    LEAVE

%macro HDR 1                        ; value in r8, r9; arena rbx+REQ.arena, rows L(0)
    mov rdi, [rbx + REQ.arena]
    lea rsi, [L(0)]
    LSTR rdx, rcx, %1
    call header
%endmacro

; post: send the message in text by HTTP.  in rdi = REQ*
PRIV post
    ENTER CURL_size + BUF_size + 16
    mov rbx, rdi
    mov r12, [rbx + REQ.srv]
    lea rdi, [L(0)]
    mov esi, CURL_size + BUF_size
    call mem_zero
    ; configured headers except those set below
    mov rdi, [r12 + SRV.headers]
    call json_first
    mov r13, rax
.conf:
    test r13, r13
    jz .fixed
    lea r14, [fixed_headers]
.skip:
    mov rdx, [r14]
    test rdx, rdx
    jz .keep
    mov rcx, [r14 + 8]
    mov rdi, [r13 + JN.key]
    mov rsi, [r13 + JN.klen]
    call str_eq_ci
    test eax, eax
    jnz .dropped
    add r14, 16
    jmp .skip
.keep:
    mov rdi, [rbx + REQ.arena]
    lea rsi, [L(0)]
    mov rdx, [r13 + JN.key]
    mov rcx, [r13 + JN.klen]
    mov r8, [r13 + JN.ptr]
    mov r9, [r13 + JN.len]
    call header
.dropped:
    mov r13, [r13 + JN.next]
    jmp .conf
.fixed:
    LSTR r8, r9, "application/json, text/event-stream"
    HDR "accept"
    LSTR r8, r9, "application/json"
    HDR "content-type"
    cmp qword [r12 + SRV.token + 8], 0
    je .session
    mov rax, [rbx + REQ.arena]
    mov rdi, rax
    mov rsi, [r12 + SRV.token]
    mov rdx, [r12 + SRV.token + 8]
    call bearer
    mov r8, rax
    mov r9, rdx
    HDR "authorization"
.session:
    cmp qword [r12 + SRV.session + BUF.len], 0
    je .version
    mov rdi, [rbx + REQ.arena]
    mov rsi, [r12 + SRV.session + BUF.ptr]
    mov rdx, [r12 + SRV.session + BUF.len]
    call arena_dup
    mov r8, rax
    mov r9, rdx
    HDR "mcp-session-id"
.version:
    cmp qword [r12 + SRV.version + 8], 0
    je .send
    mov r8, [r12 + SRV.version]
    mov r9, [r12 + SRV.version + 8]
    HDR "mcp-protocol-version"
.send:
    mov qword [rbx + REQ.status], 0
    mov qword [rbx + REQ.sse], -1
    mov qword [rbx + REQ.scan], 0
    mov qword [rbx + REQ.body + BUF.len], 0
    mov rax, [rbx + REQ.arena]
    mov [L(BUF_size) + CURL.arena], rax
    mov rax, [r12 + SRV.url]
    mov [L(BUF_size) + CURL.url], rax
    mov rax, [r12 + SRV.url + 8]
    mov [L(BUF_size) + CURL.url + 8], rax
    lea rax, [L(0)]
    mov [L(BUF_size) + CURL.headers], rax
    mov rax, [text + BUF.ptr]
    mov [L(BUF_size) + CURL.body], rax
    mov rax, [text + BUF.len]
    mov [L(BUF_size) + CURL.body + 8], rax
    ; a goodbye must not hold up the exit
    cmp qword [rbx + REQ.kind], RQ_NOTIFY
    jne .cbs
    mov qword [L(BUF_size) + CURL.total_ms], 1000
.cbs:
    lea rax, [on_head]
    mov [L(BUF_size) + CURL.on_head], rax
    lea rax, [on_data]
    mov [L(BUF_size) + CURL.on_data], rax
    lea rax, [on_done]
    mov [L(BUF_size) + CURL.on_done], rax
    mov [L(BUF_size) + CURL.ctx], rbx
    lea rdi, [L(BUF_size)]
    call prov_curl
    mov [rbx + REQ.curl], rax
    lea rdi, [L(0)]
    call buf_free
    LEAVE

; bearer: "Bearer <token>" in an arena.  in rdi = ARENA*, rsi, rdx = token
PRIV bearer
    ENTER BUF_size + 8
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    xor eax, eax
    mov [L(0)], rax
    mov [L(8)], rax
    mov [L(16)], rax
    lea rdi, [L(0)]
    BFMT rdi, "Bearer %s", r12, r13
    mov rdi, rbx
    lea rsi, [L(0)]
    call buf_dup
    mov r12, rax
    mov r13, rdx
    lea rdi, [L(0)]
    call buf_free
    mov rax, r12
    mov rdx, r13
    LEAVE

section .rodata
%macro HNAME 1
    [section .rodata.own]
%%s: db %1
%%e:
    __SECT__
    dq %%s, %%e - %%s
%endmacro
align 8
fixed_headers:
    HNAME "accept"
    HNAME "content-type"
    HNAME "mcp-session-id"
    HNAME "mcp-protocol-version"
    dq 0
section .text

; ---- HTTP replies ----

; on_head: (rdi = REQ*, esi = status, rdx = headers object)
PRIV on_head
    ENTER 32
    mov rbx, rdi
    mov r12, rdx
    mov [rbx + REQ.status], rsi
    mov r13, [rbx + REQ.srv]
    JSTR r12, "content-type"
    test rax, rax
    jz .session
    mov r14, rax
    mov r15, rdx
    mov rdi, rax
    mov rsi, rdx
    mov dl, ';'
    call str_find_byte
    test rax, rax
    js .whole
    mov r15, rax
.whole:
    mov rdi, r14
    mov rsi, r15
    call str_trim
    mov [rbx + REQ.ctype], rax
    mov [rbx + REQ.ctype + 8], rdx
    mov r14, rax
    mov r15, rdx
    mov rdi, rax
    mov rsi, rdx
    LSTR rdx, rcx, "text/event-stream"
    call str_eq_ci
    test eax, eax
    jz .json
    mov qword [rbx + REQ.sse], 1
    jmp .session
.json:
    mov rdi, r14
    mov rsi, r15
    LSTR rdx, rcx, "application/json"
    call str_eq_ci
    test eax, eax
    jz .session
    mov qword [rbx + REQ.sse], 0
.session:
    mov rax, [rbx + REQ.status]
    sub eax, 200
    cmp eax, 100
    jae .challenge
    JSTR r12, "mcp-session-id"
    test rax, rax
    jz .out
    test rdx, rdx
    jz .out
    mov r14, rax
    mov r15, rdx
    mov qword [r13 + SRV.session + BUF.len], 0
    lea rdi, [r13 + SRV.session]
    mov rsi, r14
    mov rdx, r15
    call buf_append
    jmp .out
.challenge:
    ; a 403 asks for a sign-in only when the scope is too small
    mov rax, [rbx + REQ.status]
    cmp eax, 401
    je .auth
    cmp eax, 403
    jne .out
    JSTR r12, "www-authenticate"
    test rax, rax
    jz .out
    mov rdi, rax
    mov rsi, rdx
    LSTR rdx, rcx, "insufficient_scope"
    call str_find
    test rax, rax
    js .out
.auth:
    mov qword [rbx + REQ.challenge], 1
.out:
    LEAVE

; on_data: (rdi = REQ*, rsi, rdx = bytes)    out eax = 1 to end the transfer
PRIV on_data
    ENTER
    mov rbx, rdi
    cmp qword [rbx + REQ.done], 0
    jne .enough
    cmp qword [rbx + REQ.body + BUF.len], MAX_MESSAGE
    ja .big
    lea rdi, [rbx + REQ.body]
    call buf_append
    mov rax, [rbx + REQ.status]
    sub eax, 200
    cmp eax, 100
    jae .more
    cmp qword [rbx + REQ.sse], 1
    jne .more
    mov rdi, rbx
    xor esi, esi
    call events
    cmp qword [rbx + REQ.done], 0
    jne .enough
.more:
    xor eax, eax
    LEAVE
.big:
    FINISH_ERR rbx, "MCP HTTP message exceeds 16777216 bytes"
.enough:
    mov eax, 1
    LEAVE

; events: dispatch the whole server-sent events received so far
; in  rdi = REQ*, esi = 1 at the end of the stream (a last event may lack its blank line)
PRIV events
    ENTER BUF_size + 40
    mov rbx, rdi
    mov [L(BUF_size)], rsi
    xor eax, eax
    mov [L(0)], rax             ; data of the event
    mov [L(8)], rax
    mov [L(16)], rax
    mov r12, [rbx + REQ.scan]   ; start of the event being read
    mov r13, r12                ; position
.line:
    cmp r13, [rbx + REQ.body + BUF.len]
    jae .end
    mov rdi, [rbx + REQ.body + BUF.ptr]
    add rdi, r13
    mov rsi, [rbx + REQ.body + BUF.len]
    sub rsi, r13
    mov dl, 10
    call str_find_byte
    test rax, rax
    js .partial
    mov r14, [rbx + REQ.body + BUF.ptr]
    add r14, r13                ; line
    mov r15, rax                ; length
    lea r13, [r13 + rax + 1]
    test r15, r15
    jz .blank
    cmp byte [r14 + r15 - 1], 13
    jne .field
    dec r15
    jz .blank
.field:
    cmp r15, 5
    jb .line
    cmp dword [r14], "data"
    jne .line
    cmp byte [r14 + 4], ':'
    jne .line
    add r14, 5
    sub r15, 5
    test r15, r15
    jz .add
    cmp byte [r14], ' '
    jne .add
    inc r14
    dec r15
.add:
    cmp qword [L(8)], 0
    je .first
    lea rdi, [L(0)]
    mov sil, 10
    call buf_byte
.first:
    lea rdi, [L(0)]
    mov rsi, r14
    mov rdx, r15
    call buf_append
    jmp .line
.blank:
    mov r12, r13
    mov [rbx + REQ.scan], r12
    call .deliver
    cmp qword [rbx + REQ.done], 0
    jne .out
    jmp .line
.partial:
    cmp qword [L(BUF_size)], 0
    je .out
.end:
    cmp qword [L(BUF_size)], 0
    je .out
    call .deliver
.out:
    lea rdi, [L(0)]
    call buf_free
    LEAVE
.deliver:                           ; the data buffer of the frame
    sub rsp, 8
    cmp qword [L(8)], 0
    je .none
    mov rdi, rbx
    mov rsi, [L(0)]
    mov rdx, [L(8)]
    call http_message
    mov qword [L(8)], 0
.none:
    add rsp, 8
    ret

; http_message: one JSON text of an HTTP reply.  in rdi = REQ*, rsi, rdx = text
PRIV http_message
    ENTER
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    mov rdi, [rbx + REQ.arena]
    call json_parse_copy
    test rax, rax
    js .bad
    mov r14, rax
    mov rdi, rax
    JSTR rdi, "jsonrpc"
    STREQ rax, rdx, "2.0"
    jz .version
    mov rdi, [rbx + REQ.srv]
    mov rsi, r14
    call dispatch
    jmp .out
.version:
    FINISH_ERR rbx, "Invalid JSON-RPC version"
    jmp .out
.bad:
    mov rdi, rax
    call err_text
    mov rcx, rdx
    mov rdx, rax
    mov rdi, rbx
    xor esi, esi
    call finish
.out:
    LEAVE

; nothing_answered: "Nothing answered at host[:port]. Start the server or fix its address."
; in  rdi = SRV*; result in text
PRIV nothing_answered
    ENTER
    mov rbx, rdi
    mov qword [text + BUF.len], 0
    lea rdi, [logline]
    mov qword [logline + BUF.len], 0
    mov rsi, [rbx + SRV.url]
    mov rdx, [rbx + SRV.url + 8]
    call mcf_url_norm
    ; the authority of the normal form
    mov rdi, [logline + BUF.ptr]
    mov rsi, [logline + BUF.len]
    LSTR rdx, rcx, "://"
    call str_find
    mov r12, [logline + BUF.ptr]
    lea r12, [r12 + rax + 3]
    mov r13, [logline + BUF.len]
    sub r13, rax
    sub r13, 3
    mov rdi, r12
    mov rsi, r13
    mov dl, '/'
    call str_find_byte
    test rax, rax
    js .all
    mov r13, rax
.all:
    mov rdi, r12
    mov rsi, r13
    mov dl, '@'
    call str_find_byte
    test rax, rax
    js .say
    lea r12, [r12 + rax + 1]
    sub r13, rax
    dec r13
.say:
    lea rdi, [text]
    BFMT rdi, "Nothing answered at %s. Start the server or fix its address.", r12, r13
    LEAVE

; on_done: (rdi = REQ*, rsi = CURLRES*)
PRIV on_done
    ENTER 32
    mov rbx, rdi
    mov r12, rsi
    mov qword [rbx + REQ.curl], 0
    cmp qword [rbx + REQ.done], 0
    jne .free
    mov r13, [rbx + REQ.srv]
    mov r14, [rbx + REQ.status]
    test r14, r14
    jnz .status
    mov qword [r13 + SRV.status], 0
    mov rax, [r12 + CURLRES.exit]
    cmp rax, 6
    je .refused
    cmp rax, 7
    je .refused
    FINISH_ERR rbx, "MCP HTTP connection closed before response headers"
    jmp .out
.refused:
    mov rdi, r13
    call nothing_answered
    jmp .fail_text
.status:
    mov [r13 + SRV.status], r14
    cmp qword [rbx + REQ.challenge], 0
    je .not_auth
    ; only a server that could take a sign-in asks for one
    JGET [r13 + SRV.cfg], "auth"
    test rax, rax
    jnz .sign_in
    cmp qword [r13 + SRV.http], 2   ; 2: it has its own Authorization header
    je .not_auth
.sign_in:
    mov qword [r13 + SRV.state], ST_AUTH
    FINISH_ERR rbx, "MCP server requires sign-in"
    jmp .out
.not_auth:
    cmp r14, 401
    jne .expired
    FINISH_ERR rbx, "MCP server requires authentication"
    jmp .out
.expired:
    cmp r14, 404
    jne .code
    cmp qword [r13 + SRV.session + BUF.len], 0
    je .code
    mov qword [rbx + REQ.expired], 1
    cmp qword [rbx + REQ.retried], 0
    jne .say_expired
    STREQ [rbx + REQ.method], [rbx + REQ.method + 8], "initialize"
    jnz .say_expired
    cmp qword [rbx + REQ.kind], RQ_NOTIFY
    je .say_expired
    mov rdi, rbx
    call renew
    jmp .out
.say_expired:
    FINISH_ERR rbx, "MCP session expired"
    jmp .out
.code:
    lea rax, [r14 - 200]
    cmp rax, 100
    jb .ok
    mov qword [text + BUF.len], 0
    lea rdi, [text]
    BFMT rdi, "MCP HTTP request failed with status %u", r14
    mov r14, [rbx + REQ.body + BUF.len]
    cmp r14, ERROR_BODY
    jbe .capped
    mov r14d, ERROR_BODY
.capped:
    mov rdi, [rbx + REQ.body + BUF.ptr]
    mov rsi, r14
    call str_trim
    mov r14, rax
    mov r15, rdx
    test rdx, rdx
    jz .fail_text
    lea rdi, [text]
    LSTR rsi, rdx, ": "
    call buf_append
    mov qword [logline + BUF.len], 0
    lea rdi, [logline]
    mov rsi, r14
    mov rdx, r15
    call utf8_lossy
    mov rdi, [logline + BUF.ptr]
    mov rsi, [logline + BUF.len]
    call utf8_count
    cmp rax, 500
    jbe .body
    ; the first 497 characters and "..."
    mov r14, [logline + BUF.ptr]
    xor r15d, r15d
    mov ecx, 497
.walk:
    inc r15
    mov al, [r14 + r15]
    and al, 0xc0
    cmp al, 0x80
    je .walk
    dec ecx
    jnz .walk
    mov [logline + BUF.len], r15
    lea rdi, [logline]
    LSTR rsi, rdx, "..."
    call buf_append
.body:
    lea rdi, [text]
    mov rsi, [logline + BUF.ptr]
    mov rdx, [logline + BUF.len]
    call buf_append
    jmp .fail_text
.ok:
    cmp qword [rbx + REQ.kind], RQ_NOTIFY
    je .notified
    cmp r14, 202
    je .acked
    cmp r14, 204
    je .acked
    cmp qword [rbx + REQ.sse], 0
    jl .ctype
    jg .stream
    mov rdi, rbx
    mov rsi, [rbx + REQ.body + BUF.ptr]
    mov rdx, [rbx + REQ.body + BUF.len]
    call http_message
    jmp .closed
.stream:
    mov rdi, rbx
    mov esi, 1
    call events
.closed:
    cmp qword [rbx + REQ.done], 0
    jne .out
    FINISH_ERR rbx, "MCP server closed the response stream"
    jmp .out
.notified:
    mov rdi, rbx
    xor esi, esi
    xor edx, edx
    xor ecx, ecx
    call finish
    jmp .out
.acked:
    FINISH_ERR rbx, "MCP HTTP request was acknowledged without a result"
    jmp .out
.ctype:
    mov r14, [rbx + REQ.ctype]
    mov r15, [rbx + REQ.ctype + 8]
    mov qword [text + BUF.len], 0
    lea rdi, [text]
    BFMT rdi, "Unexpected MCP HTTP content type: %s", r14, r15
.fail_text:
    mov rdi, rbx
    xor esi, esi
    mov rdx, [text + BUF.ptr]
    mov rcx, [text + BUF.len]
    call finish
.out:
    ; a request finished here is freed by finish; one finished earlier below
    LEAVE
.free:
    mov rdi, rbx
    call req_free
    LEAVE

; renew: the session expired; start a new one and send the request again, once.
; in  rdi = REQ*
PRIV renew
    ENTER
    mov rbx, rdi
    mov r12, [rbx + REQ.srv]
    mov qword [rbx + REQ.retried], 1
    mov qword [r12 + SRV.session + BUF.len], 0
    mov rdi, r12
    lea rsi, [renewed]
    mov rdx, rbx
    call initialize
    LEAVE

PRIV renewed                        ; (rdi = REQ*, rsi = result, rdx, rcx = error)
    ENTER
    mov rbx, rdi
    test rsi, rsi
    jnz .again
    mov r12, rdx
    mov r13, rcx
    mov rdi, rbx
    xor esi, esi
    mov rdx, r12
    mov rcx, r13
    call finish
    LEAVE
.again:
    mov rdi, [rbx + REQ.srv]
    LSTR rsi, rdx, "notifications/initialized"
    xor ecx, ecx
    lea r8, [resend]
    mov r9, rbx
    call notify
    LEAVE

PRIV resend                         ; (rdi = REQ*)
    jmp send

; ---- incoming messages ----

; dispatch: a parsed message from a server.  in rdi = SRV*, rsi = node
; A request's reply is taken from that server's pending list.
PRIV dispatch
    ENTER 64
    mov rbx, rdi
    mov r12, rsi
    JSTR r12, "method"
    test rax, rax
    jz .reply
    mov r13, rax
    mov r14, rdx
    JGET r12, "id"
    mov r15, rax
    STREQ r13, r14, "notifications/progress"
    jnz .progress
    test r15, r15
    jnz .request
    STREQ r13, r14, "notifications/message"
    jnz .log
    STREQ r13, r14, "notifications/tools/list_changed"
    jz .out
    mov qword [rbx + SRV.changed], 1
    cmp qword [rbx + SRV.state], ST_READY
    jne .out                    ; the handshake lists them anyway
    mov rax, [rbx + SRV.onchange]
    test rax, rax
    jz .out
    mov rdi, rax
    mov rsi, rbx
    call loop_defer
    jmp .out
.log:
    mov rdi, rbx
    mov rsi, r12
    call log_message
    jmp .out
.progress:
    JGET r12, "params"
    mov r13, rax
    JGET r13, "progress"
    mov rdi, rax
    call json_type
    cmp eax, JT_NUM
    jne .out
    JGET r13, "progressToken"
    mov rdi, rax
    call json_i64
    test edx, edx
    jz .out
    mov r14, rax
    mov r15, [rbx + SRV.reqs]
.find_p:
    test r15, r15
    jz .out
    cmp [r15 + REQ.id], r14
    jne .next_p
    STREQ [r15 + REQ.method], [r15 + REQ.method + 8], "tools/call"
    jz .out
    mov rdi, r15
    call arm
    mov rax, [r15 + REQ.progress]
    test rax, rax
    jz .out
    mov rdi, [r15 + REQ.ctx]
    mov rsi, r13
    call rax
    jmp .out
.next_p:
    mov r15, [r15 + REQ.next]
    jmp .find_p
.request:
    mov rdi, rbx
    mov rsi, r13
    mov rdx, r14
    mov rcx, r15
    call answer
    jmp .out
.reply:
    JGET r12, "id"
    mov rdi, rax
    call json_i64
    test edx, edx
    jz .out
    mov r13, rax
    mov r15, [rbx + SRV.reqs]
.find:
    test r15, r15
    jz .out
    cmp [r15 + REQ.id], r13
    jne .next
    cmp qword [r15 + REQ.kind], RQ_NOTIFY
    jne .found
.next:
    mov r15, [r15 + REQ.next]
    jmp .find
.found:
    JGET r12, "error"
    test rax, rax
    jz .result
    mov r14, rax
    STREQ [r15 + REQ.method], [r15 + REQ.method + 8], "resources/templates/list"
    jz .error
    JGET r14, "code"
    mov rdi, rax
    call json_i64
    cmp rax, -32601
    jne .error
    mov rdi, [r15 + REQ.arena]
    call json_new_obj
    mov r14, rax
    mov rdi, [r15 + REQ.arena]
    call json_new_arr
    mov rdi, [r15 + REQ.arena]
    JSETN rdi, r14, "resourceTemplates", rax
    jmp .deliver
.error:
    JSTR r14, "message"
    test rax, rax
    jnz .said
    LSTR rax, rdx, "MCP request failed"
.said:
    mov rcx, rdx
    mov rdx, rax
    mov rdi, r15
    xor esi, esi
    call finish
    jmp .out
.result:
    JGET r12, "result"
    test rax, rax
    jnz .check
    FINISH_ERR r15, "Missing MCP result"
    jmp .out
.check:
    mov r14, rax
    mov rdi, r15
    mov rsi, rax
    call validate_result
    test rax, rax
    jz .deliver
    mov rcx, rdx
    mov rdx, rax
    mov rdi, r15
    xor esi, esi
    call finish
    jmp .out
.deliver:
    mov rdi, r15
    mov rsi, r14
    xor edx, edx
    xor ecx, ecx
    call finish
.out:
    LEAVE

; validate_result: does the result have the shape its method promises? Fills in missing
; names and contents.  in rdi = REQ*, rsi = result node     out rax = 0, or rax, rdx = why
PRIV validate_result
    ENTER 64
    mov rbx, rdi
    mov r12, rsi
    mov r13, [rbx + REQ.method]
    mov r14, [rbx + REQ.method + 8]
    STREQ r13, r14, "tools/call"
    jnz .call
    STREQ r13, r14, "resources/read"
    jnz .read
    STREQ r13, r14, "tools/list"
    jnz .tools
    STREQ r13, r14, "resources/list"
    jnz .resources
    STREQ r13, r14, "resources/templates/list"
    jnz .templates
    jmp .good
.call:
    mov rdi, r12
    call json_type
    cmp eax, JT_OBJ
    jne .badcall
    JGET r12, "content"
    mov r13, rax
    test rax, rax
    jz .structured
    cmp byte [rax + JN.type], JT_ARR
    jne .badcall
.structured:
    JGET r12, "structuredContent"
    test rax, rax
    jz .content
    cmp byte [rax + JN.type], JT_OBJ
    je .content
    LSTR rax, rdx, "Invalid MCP tools/call structured content"
    jmp .out
.content:
    test r13, r13
    jnz .good
    mov rdi, [rbx + REQ.arena]
    call json_new_arr
    mov rdi, [rbx + REQ.arena]
    JSETN rdi, r12, "content", rax
    jmp .good
.badcall:
    LSTR rax, rdx, "Invalid MCP tools/call result"
    jmp .out
.read:
    JGET r12, "contents"
    mov r13, rax
    mov rdi, rax
    call json_type
    cmp eax, JT_ARR
    jne .badread
    mov rdi, r13
    call json_first
    mov r13, rax
.item:
    test r13, r13
    jz .good
    JSTR r13, "uri"
    test rax, rax
    jz .baditem
    JSTR r13, "text"
    test rax, rax
    jnz .item_ok
    JSTR r13, "blob"
    test rax, rax
    jz .baditem
.item_ok:
    mov r13, [r13 + JN.next]
    jmp .item
.baditem:
    LSTR rax, rdx, "Invalid contents in MCP resources/read result"
    jmp .out
.badread:
    LSTR rax, rdx, "Invalid MCP resources/read result"
    jmp .out
.tools:
    LSTR r15, rax, "tools"
    mov [L(0)], rax
    xor eax, eax
    mov [L(8)], rax             ; uri key: none
    jmp .list
.resources:
    LSTR r15, rax, "resources"
    mov [L(0)], rax
    LSTR rax, rcx, "uri"
    mov [L(8)], rax
    mov [L(16)], rcx
    jmp .list
.templates:
    LSTR r15, rax, "resourceTemplates"
    mov [L(0)], rax
    LSTR rax, rcx, "uriTemplate"
    mov [L(8)], rax
    mov [L(16)], rcx
.list:
    mov rdi, r12
    mov rsi, r15
    mov rdx, [L(0)]
    call json_get
    mov r13, rax
    mov rdi, rax
    call json_type
    cmp eax, JT_ARR
    jne .badlist
    mov rdi, r13
    call json_first
    mov r13, rax
.entry:
    test r13, r13
    jz .cursor
    cmp qword [L(8)], 0
    jne .named
    JSTR r13, "name"
    test rax, rax
    jz .badentry
    JGET r13, "inputSchema"
    mov rdi, rax
    call json_type
    cmp eax, JT_OBJ
    jne .badentry
    jmp .entry_ok
.named:
    mov rdi, r13
    mov rsi, [L(8)]
    mov rdx, [L(16)]
    call json_get_str
    test rax, rax
    jz .badentry
    mov [L(24)], rax
    mov [L(32)], rdx
    JGET r13, "name"
    test rax, rax
    jnz .has_name
    mov rdi, [rbx + REQ.arena]
    mov r8, [L(24)]
    mov r9, [L(32)]
    mov rsi, r13
    LSTR rdx, rcx, "name"
    call json_set_str
.has_name:
    JSTR r13, "name"
    test rax, rax
    jz .badentry
.entry_ok:
    mov r13, [r13 + JN.next]
    jmp .entry
.cursor:
    JGET r12, "nextCursor"
    test rax, rax
    jz .good
    mov r13, rax
    cmp byte [rax + JN.type], JT_NULL
    je .drop_cursor
    cmp byte [rax + JN.type], JT_STR
    jne .badcursor
    cmp qword [rax + JN.len], 0
    jne .good
.drop_cursor:
    mov rdi, r12
    LSTR rsi, rdx, "nextCursor"
    call json_remove
    jmp .good
.badcursor:
    LSTR r15, r14, "cursor"
    jmp .badfmt
.badlist:
    LSTR r15, r14, "result"
.badfmt:
    mov qword [text + BUF.len], 0
    mov r12, [rbx + REQ.method]
    mov r13, [rbx + REQ.method + 8]
    lea rdi, [text]
    BFMT rdi, "Invalid MCP %s %s", r12, r13, r15, r14
    jmp .texted
.badentry:
    mov qword [text + BUF.len], 0
    mov r12, [rbx + REQ.method]
    mov r13, [rbx + REQ.method + 8]
    lea rdi, [text]
    BFMT rdi, "Invalid entry in MCP %s result", r12, r13
.texted:
    mov rax, [text + BUF.ptr]
    mov rdx, [text + BUF.len]
    jmp .out
.good:
    xor eax, eax
.out:
    LEAVE

; answer: a request from the server: ping, roots/list, anything else is refused.
; in  rdi = SRV*, rsi, rdx = method, rcx = id node
PRIV answer
    ENTER 32
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    mov r14, rcx
    cmp byte [r14 + JN.type], JT_STR
    je .id_ok
    cmp byte [r14 + JN.type], JT_NUM
    jne .out
.id_ok:
    mov rdi, rbx
    call req_new
    mov r15, rax
    mov qword [r15 + REQ.kind], RQ_NOTIFY
    mov rdi, [r15 + REQ.arena]
    call json_new_obj
    mov [r15 + REQ.params], rax
    mov [L(0)], rax
    mov rdi, [r15 + REQ.arena]
    mov rsi, r14
    call json_clone
    mov rdi, [r15 + REQ.arena]
    JSETN rdi, [L(0)], "id", rax
    mov rdi, [r15 + REQ.arena]
    call json_new_obj
    mov r14, rax
    STREQ r12, r13, "ping"
    jnz .result
    STREQ r12, r13, "roots/list"
    jnz .roots
    mov rdi, [r15 + REQ.arena]
    JSETI rdi, r14, "code", -32601
    mov rdi, [r15 + REQ.arena]
    LSTR r8, r9, "Method not found"
    mov rsi, r14
    LSTR rdx, rcx, "message"
    call json_set_str
    mov rdi, [r15 + REQ.arena]
    JSETN rdi, [L(0)], "error", r14
    jmp .send
.roots:
    mov rdi, [r15 + REQ.arena]
    call json_new_obj
    mov r12, rax
    mov rdi, [r15 + REQ.arena]
    JSETS rdi, r12, "uri", [g_root], [g_root + 8]
    mov rdi, [r15 + REQ.arena]
    JSETS rdi, r12, "name", [g_rootname], [g_rootname + 8]
    mov rdi, [r15 + REQ.arena]
    call json_new_arr
    mov r13, rax
    mov rdi, rax
    mov rsi, r12
    call json_push
    mov rdi, [r15 + REQ.arena]
    JSETN rdi, r14, "roots", r13
.result:
    mov rdi, [r15 + REQ.arena]
    JSETN rdi, [L(0)], "result", r14
.send:
    mov rdi, r15
    call link_req
    mov rdi, r15
    call send
.out:
    LEAVE

; log_message: notifications/message goes to <agent>/mcp.log.  in rdi = SRV*, rsi = msg
PRIV log_message
    ENTER 96
    mov rbx, rdi
    mov r12, rsi
    call env_agent_dir
    test rax, rax
    js .out
    mov [L(0)], rax
    mov [L(8)], rdx
    mov rdi, rax
    mov rsi, rdx
    mov edx, 0o777
    call dir_make_all
    test rax, rax
    js .out
    JGET r12, "params"
    mov r13, rax                ; params or 0
    mov qword [logline + BUF.len], 0
    call time_now_ms
    mov rdi, rax
    lea rsi, [L(32)]
    call time_iso
    lea rdi, [logline]
    mov rsi, rax
    BFMT rdi, "%s [%s] ", rsi, rdx, qword [rbx + SRV.name], qword [rbx + SRV.name + 8]
    JSTR r13, "level"
    test rax, rax
    jnz .level
    LSTR rax, rdx, "info"
.level:
    lea rdi, [logline]
    mov rsi, rax
    call buf_append
    JSTR r13, "logger"
    test rax, rax
    jz .data
    test rdx, rdx
    jz .data
    lea rdi, [logline]
    mov r14, rax
    mov r15, rdx
    BFMT rdi, " %s:", r14, r15
.data:
    lea rdi, [logline]
    mov sil, ' '
    call buf_byte
    ; data: params.data of an object, else params itself
    mov r14, r13
    test r13, r13
    jz .undefined
    cmp byte [r13 + JN.type], JT_OBJ
    jne .value
    JGET r13, "data"
    mov r14, rax
    test rax, rax
    jz .undefined
.value:
    mov qword [text + BUF.len], 0
    mov rdi, r14
    call json_str
    test rax, rax
    jnz .lines
    lea rdi, [text]
    mov rsi, r14
    call json_write
    mov rax, [text + BUF.ptr]
    mov rdx, [text + BUF.len]
.lines:
    mov r14, rax
    lea r15, [rax + rdx]
.char:
    cmp r14, r15
    jae .done
    movzx eax, byte [r14]
    inc r14
    cmp al, 13
    jne .nl
    cmp r14, r15
    jae .put
    cmp byte [r14], 10
    je .char
.nl:
    cmp al, 10
    jne .put
    lea rdi, [logline]
    LSTR rsi, rdx, 10, "    "
    call buf_append
    jmp .char
.put:
    lea rdi, [logline]
    mov esi, eax
    call buf_byte
    jmp .char
.undefined:
    lea rdi, [logline]
    LSTR rsi, rdx, "undefined"
    call buf_append
.done:
    lea rdi, [logline]
    mov sil, 10
    call buf_byte
    mov rdi, [L(0)]
    mov rsi, [L(8)]
    call mcc_log_dir
    mov r14, rax
    mov r15, rdx
    lea rsi, [L(64)]
    ; rotate a large log
    sub rsp, STAT_size
    mov rdi, r14
    mov rsi, r15
    mov rdx, rsp
    call file_stat
    test rax, rax
    js .append
    cmp qword [rsp + STAT.size], 5 << 20
    jbe .append
    lea rdi, [arena_tmp]
    mov rsi, r14
    mov rdx, r15
    LSTR rcx, r8, ".1"
    mov qword [text + BUF.len], 0
    lea rdi, [text]
    BFMT rdi, "%s.1", r14, r15
    mov rdi, r14
    mov rsi, r15
    mov rdx, [text + BUF.ptr]
    mov rcx, [text + BUF.len]
    call file_rename
.append:
    add rsp, STAT_size
    mov rdi, r14
    mov rsi, r15
    mov rdx, [logline + BUF.ptr]
    mov rcx, [logline + BUF.len]
    mov r8d, 0o600
    call file_append
.out:
    LEAVE

; mcc_log_dir: <agent>/mcp.log.  in rdi, rsi = agent folder     out rax, rdx
FUNC mcc_log_dir
    mov rdx, rdi
    mov rcx, rsi
    mov rsi, rdx
    mov rdx, rcx
    lea rdi, [arena_perm]
    LSTR rcx, r8, "mcp.log"
    jmp path_join

; ---- public requests ----

; link_req: in rdi = REQ*
PRIV link_req
    mov rax, [rdi + REQ.srv]
    mov rcx, [rax + SRV.reqs]
    mov [rdi + REQ.next], rcx
    mov [rax + SRV.reqs], rdi
    ret

; arm: (re)start the time limit of a request.  in rdi = REQ*
PRIV arm
    push rbx
    mov rbx, rdi
    mov rdi, [rbx + REQ.timer]
    test rdi, rdi
    jz .set
    call loop_timer_del
.set:
    mov rax, [rbx + REQ.srv]
    mov rdi, [rax + SRV.timeout]
    lea rsi, [on_timeout]
    mov rdx, rbx
    call loop_timer_add
    mov [rbx + REQ.timer], rax
    pop rbx
    ret

; notify: send a notification.  in rdi = SRV*, rsi, rdx = method, rcx = params or 0,
; r8 = callback when sent or 0, r9 = context
PRIV notify
    ENTER 16
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    mov r14, rcx
    mov [L(0)], r8
    mov [L(8)], r9
    call req_new
    mov r15, rax
    mov qword [r15 + REQ.kind], RQ_NOTIFY
    mov [r15 + REQ.method], r12
    mov [r15 + REQ.method + 8], r13
    mov rax, [L(0)]
    mov [r15 + REQ.cb], rax
    mov rax, [L(8)]
    mov [r15 + REQ.ctx], rax
    test r14, r14
    jz .send
    mov rdi, [r15 + REQ.arena]
    mov rsi, r14
    call json_clone
    mov [r15 + REQ.params], rax
.send:
    mov rdi, r15
    call link_req
    mov rdi, r15
    call send
    LEAVE

; mcc_request: send a request.
; in  rdi = SRV*, rsi, rdx = method, rcx = params object or 0, r8 = callback(rdi = context,
;     rsi = result or 0, rdx, rcx = error), r9 = context
; out rax = REQ*; the callback never runs before this returns
FUNC mcc_request
    ENTER 16
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    mov r14, rcx
    mov [L(0)], r8
    mov [L(8)], r9
    call req_new
    mov r15, rax
    inc qword [rbx + SRV.next_id]
    mov rax, [rbx + SRV.next_id]
    mov [r15 + REQ.id], rax
    mov [r15 + REQ.method], r12
    mov [r15 + REQ.method + 8], r13
    mov rax, [L(0)]
    mov [r15 + REQ.cb], rax
    mov rax, [L(8)]
    mov [r15 + REQ.ctx], rax
    test r14, r14
    jz .empty
    mov rdi, [r15 + REQ.arena]
    mov rsi, r14
    call json_clone
    jmp .params
.empty:
    mov rdi, [r15 + REQ.arena]
    call json_new_obj
.params:
    mov [r15 + REQ.params], rax
    ; progress of a tool call keeps it alive
    STREQ r12, r13, "tools/call"
    jz .send
    mov rdi, [r15 + REQ.arena]
    call json_new_obj
    mov r14, rax
    mov rdi, [r15 + REQ.arena]
    JSETI rdi, r14, "progressToken", [r15 + REQ.id]
    mov rdi, [r15 + REQ.arena]
    JSETN rdi, [r15 + REQ.params], "_meta", r14
.send:
    mov rdi, r15
    call link_req
    mov rdi, r15
    call arm
    ; a server that is gone answers from the loop
    cmp qword [rbx + SRV.http], 0
    jne .go
    cmp qword [rbx + SRV.in_fd], 0
    jne .go
    mov rdi, [r15 + REQ.timer]
    call loop_timer_del
    xor edi, edi
    lea rsi, [gone]
    mov rdx, r15
    call loop_timer_add
    mov [r15 + REQ.timer], rax
    mov rax, r15
    LEAVE
.go:
    mov rdi, r15
    call send
    mov rax, r15
    LEAVE

PRIV gone                           ; (rdi = REQ*)
    ENTER
    mov rbx, rdi
    mov qword [rbx + REQ.timer], 0
    FINISH_ERR rbx, "MCP server closed stdin"
    LEAVE

; mcc_call: a request with its answer awaited.
; in  rdi = SRV*, rsi, rdx = method, rcx = params or 0, r8 = ARENA* for the result
; out rax = result node, or 0 and the server's error text says why
FUNC mcc_call
    ENTER 32
    mov rbx, rdi
    mov qword [L(0)], 0         ; done
    mov [L(16)], r8             ; arena
    lea r8, [called]
    lea r9, [L(0)]
    mov [L(24)], rbx
    call mcc_request
    lea rdi, [L(0)]
    call loop_run_until
    mov rax, [L(8)]
    LEAVE

PRIV called                         ; (rdi = frame of mcc_call, rsi, rdx, rcx)
    ENTER
    mov rbx, rdi
    mov qword [rbx], 1
    mov qword [rbx + 8], 0
    test rsi, rsi
    jz .error
    mov rdi, [rbx + 16]
    call json_clone
    mov [rbx + 8], rax
    LEAVE
.error:
    mov rsi, rdx
    mov rdx, rcx
    mov rdi, [rbx + 24]
    call set_err
    LEAVE

; mcc_pages: every page of a paginated list, synchronously.
; in  rdi = SRV*, rsi, rdx = method, rcx, r8 = member, r9 = ARENA*
; out rax = array node, or 0 with the server's error text
FUNC mcc_pages
    ENTER 96
    mov rbx, rdi
    mov [L(0)], rsi
    mov [L(8)], rdx
    mov [L(16)], rcx
    mov [L(24)], r8
    mov [L(32)], r9
    mov rdi, r9
    call json_new_arr
    mov r12, rax                ; items
    mov rdi, [L(32)]
    call json_new_obj
    mov r13, rax                ; cursors seen
    xor r14d, r14d              ; params
    xor r15d, r15d              ; pages
.page:
    mov rdi, rbx
    mov rsi, [L(0)]
    mov rdx, [L(8)]
    mov rcx, r14
    mov r8, [L(32)]
    call mcc_call
    test rax, rax
    jz .out
    mov [L(40)], rax
    mov rdi, rax
    mov rsi, [L(16)]
    mov rdx, [L(24)]
    call json_get
    mov rdi, rax
    call json_first
    mov [L(48)], rax
.item:
    mov rsi, [L(48)]
    test rsi, rsi
    jz .cursor
    mov rax, [rsi + JN.next]
    mov [L(48)], rax
    mov qword [rsi + JN.next], 0
    mov rdi, r12
    call json_push
    jmp .item
.cursor:
    JSTR [L(40)], "nextCursor"
    test rax, rax
    jz .done
    test rdx, rdx
    jz .done
    mov [L(56)], rax
    mov [L(64)], rdx
    mov rdi, r13
    mov rsi, rax
    call json_get
    test rax, rax
    jnz .dup
    inc r15
    cmp r15, 1000
    jae .many
    mov rdi, [L(32)]
    call json_new_null
    mov r8, rax
    mov rdi, [L(32)]
    mov rsi, r13
    mov rdx, [L(56)]
    mov rcx, [L(64)]
    call json_set
    mov rdi, [L(32)]
    call json_new_obj
    mov r14, rax
    mov rdi, [L(32)]
    JSETS rdi, r14, "cursor", [L(56)], [L(64)]
    jmp .page
.dup:
    mov qword [text + BUF.len], 0
    mov r14, [L(0)]
    mov r15, [L(8)]
    mov r12, [L(56)]
    mov r13, [L(64)]
    lea rdi, [text]
    BFMT rdi, "MCP %s returned duplicate cursor: %s", r14, r15, r12, r13
    jmp .fail
.many:
    mov qword [text + BUF.len], 0
    mov r14, [L(0)]
    mov r15, [L(8)]
    lea rdi, [text]
    BFMT rdi, "MCP %s exceeded 1000 pages", r14, r15
.fail:
    mov rdi, rbx
    mov rsi, [text + BUF.ptr]
    mov rdx, [text + BUF.len]
    call set_err
    xor eax, eax
    jmp .out
.done:
    mov rax, r12
.out:
    LEAVE

; ---- the handshake ----

; initialize: send "initialize".  in rdi = SRV*, rsi = callback, rdx = context
PRIV initialize
    ENTER 32
    mov rbx, rdi
    mov [L(0)], rsi
    mov [L(8)], rdx
    mov r12, [rbx + SRV.arena]
    mov rdi, r12
    LSTR rsi, rdx, `{"protocolVersion":"2025-11-25","capabilities":{"roots":{}},"clientInfo":{"name":"typo","version":""}}`
    call json_parse
    mov r13, rax
    JGET r13, "clientInfo"
    mov r14, rax
    mov rdi, r12
    LSTR r8, r9, TYPO_VERSION
    mov rsi, r14
    LSTR rdx, rcx, "version"
    call json_set_str
    mov rdi, rbx
    LSTR rsi, rdx, "initialize"
    mov rcx, r13
    mov r8, [L(0)]
    mov r9, [L(8)]
    call mcc_request
    LEAVE

; accept_initialize: check and keep the answer.  in rdi = SRV*, rsi = result
; out rax = 0, or rax, rdx = why
PRIV accept_initialize
    ENTER 32
    mov rbx, rdi
    mov r12, rsi
    JSTR r12, "protocolVersion"
    test rax, rax
    jz .bad
    mov r13, rax
    mov r14, rdx
    JGET r12, "capabilities"
    mov r15, rax
    mov rdi, rax
    call json_type
    cmp eax, JT_OBJ
    jne .bad
    JGET r12, "serverInfo"
    mov [L(0)], rax
    JSTR rax, "name"
    test rax, rax
    jz .bad
    JSTR [L(0)], "version"
    test rax, rax
    jz .bad
    JGET r12, "instructions"
    test rax, rax
    jz .versions
    cmp byte [rax + JN.type], JT_STR
    jne .bad
.versions:
    lea rax, [versions]
    mov [L(8)], rax
.version:
    mov rax, [L(8)]
    cmp qword [rax], 0
    je .unsupported
    mov rdi, r13
    mov rsi, r14
    mov rdx, [rax]
    mov rcx, 10
    call str_eq
    test eax, eax
    jnz .known
    add qword [L(8)], 8
    jmp .version
.unsupported:
    mov qword [text + BUF.len], 0
    lea rdi, [text]
    BFMT rdi, "MCP server selected unsupported protocol version %s", r13, r14
    mov rax, [text + BUF.ptr]
    mov rdx, [text + BUF.len]
    jmp .out
.known:
    mov rdi, [rbx + SRV.arena]
    mov rsi, r13
    mov rdx, r14
    call arena_dup
    mov [rbx + SRV.version], rax
    mov [rbx + SRV.version + 8], rdx
    mov rdi, [rbx + SRV.arena]
    mov rsi, r15
    call json_clone
    mov [rbx + SRV.caps], rax
    xor eax, eax
    mov [rbx + SRV.instr], rax
    mov [rbx + SRV.instr + 8], rax
    JSTR r12, "instructions"
    test rax, rax
    jz .good
    mov rdi, rax
    mov rsi, rdx
    call str_trim_js
    mov rsi, rax
    mov rdi, [rbx + SRV.arena]
    call arena_dup
    mov [rbx + SRV.instr], rax
    mov [rbx + SRV.instr + 8], rdx
.good:
    xor eax, eax
.out:
    LEAVE
.bad:
    LSTR rax, rdx, "Invalid MCP initialize result"
    LEAVE

section .rodata
v1: db "2025-11-25"
v2: db "2025-06-18"
v3: db "2025-03-26"
v4: db "2024-11-05"
align 8
versions: dq v1, v2, v3, v4, 0
section .text

; connected: the handshake ended.  in rdi = SRV*, esi = ST_*
PRIV connected
    ENTER
    mov rbx, rdi
    mov [rbx + SRV.state], rsi
    mov rax, [rbx + SRV.done]
    test rax, rax
    jz .out
    mov rdi, [rbx + SRV.ctx]
    mov rsi, rbx
    mov qword [rbx + SRV.done], 0
    call rax
.out:
    LEAVE

; setup_failed: a handshake step failed.  in rdi = SRV*, rsi, rdx = why
PRIV setup_failed
    ENTER 64
    mov rbx, rdi
    mov r14, rsi
    mov r15, rdx
    ; a failed refresh of a live connection keeps what it offered before
    cmp qword [rbx + SRV.state], ST_READY
    jne .real
    mov qword [rbx + SRV.done], 0
    LEAVE
.real:
    ; keep the text: closing may reuse the buffer it lies in
    mov rdi, rbx
    mov rsi, r14
    mov rdx, r15
    call set_err
    cmp qword [rbx + SRV.state], ST_AUTH
    je .auth
    ; a transient HTTP failure is tried again, after 250 and 1000 ms
    cmp qword [rbx + SRV.http], 0
    je .stdio
    mov rax, [rbx + SRV.status]
    test rax, rax
    jz .transient
    cmp rax, -1
    je .final
    cmp rax, 408
    je .transient
    cmp rax, 429
    je .transient
    cmp rax, 500
    je .transient
    cmp rax, 502
    jb .final
    cmp rax, 600
    jae .final
.transient:
    mov rax, [rbx + SRV.attempt]
    cmp rax, 2
    jae .final
    inc qword [rbx + SRV.attempt]
    mov edi, 250
    test rax, rax
    jz .wait
    mov edi, 1000
.wait:
    mov qword [rbx + SRV.session + BUF.len], 0
    lea rsi, [start_http]
    mov rdx, rbx
    call loop_timer_add
    mov [rbx + SRV.retry], rax
    LEAVE
.stdio:
    ; the end of stderr belongs to the reason
    mov rdi, rbx
    call drain_stderr
    mov rdi, rbx
    call close_transport
    mov rdi, [rbx + SRV.ebuf + BUF.ptr]
    mov rsi, [rbx + SRV.ebuf + BUF.len]
    call str_trim_js
    test rdx, rdx
    jz .final
    mov r14, rax
    mov r15, rdx
    ; the last 2000 characters
    mov rdi, rax
    mov rsi, rdx
    call utf8_count
    mov r12, rax
.cut:
    cmp r12, 2000
    jbe .append
.step:
    inc r14
    dec r15
    mov al, [r14]
    and al, 0xc0
    cmp al, 0x80
    je .step
    dec r12
    jmp .cut
.append:
    lea rdi, [rbx + SRV.err]
    mov sil, 10
    call buf_byte
    lea rdi, [rbx + SRV.err]
    mov rsi, r14
    mov rdx, r15
    call utf8_lossy
.final:
    mov rdi, rbx
    mov esi, ST_FAILED
    call connected
    LEAVE
.auth:
    mov rdi, rbx
    mov esi, ST_AUTH
    call connected
    LEAVE

PRIV on_initialize                  ; (rdi = SRV*, rsi, rdx, rcx)
    ENTER
    mov rbx, rdi
    test rsi, rsi
    jnz .got
    mov rsi, rdx
    mov rdx, rcx
    call setup_failed
    LEAVE
.got:
    call accept_initialize
    test rax, rax
    jz .ok
    mov rsi, rax
    mov rdi, rbx
    mov qword [rbx + SRV.status], -1
    call setup_failed
    LEAVE
.ok:
    mov rdi, rbx
    LSTR rsi, rdx, "notifications/initialized"
    xor ecx, ecx
    lea r8, [on_initialized]
    mov r9, rbx
    call notify
    LEAVE

PRIV on_initialized                 ; (rdi = SRV*, rsi, rdx, rcx = error of the post)
    ENTER
    mov rbx, rdi
    test rcx, rcx
    jz .ok
    mov rsi, rdx
    mov rdx, rcx
    call setup_failed
    LEAVE
.ok:
    mov rdi, [rbx + SRV.arena]
    call json_new_arr
    mov [rbx + SRV.pages], rax
    mov rdi, [rbx + SRV.arena]
    call json_new_obj
    mov [rbx + SRV.cursors], rax
    mov qword [rbx + SRV.npages], 0
    JGET [rbx + SRV.caps], "tools"
    test rax, rax
    jz .none
    mov rdi, rbx
    xor esi, esi
    call list_page
    LEAVE
.none:
    mov rax, [rbx + SRV.pages]
    mov [rbx + SRV.tools], rax
    mov rdi, rbx
    mov esi, ST_READY
    call connected
    LEAVE

; list_page: ask for one page of tools.  in rdi = SRV*, rsi = params or 0
PRIV list_page
    ENTER
    mov rcx, rsi
    LSTR rsi, rdx, "tools/list"
    mov r9, rdi
    lea r8, [on_page]
    call mcc_request
    LEAVE

PRIV on_page                        ; (rdi = SRV*, rsi, rdx, rcx)
    ENTER 48
    mov rbx, rdi
    test rsi, rsi
    jnz .got
    mov rsi, rdx
    mov rdx, rcx
    call setup_failed
    LEAVE
.got:
    mov r12, rsi
    JGET r12, "tools"
    mov rdi, rax
    call json_first
    mov r13, rax
.item:
    test r13, r13
    jz .cursor
    mov r14, [r13 + JN.next]
    ; a name listed twice is offered once
    JSTR r13, "name"
    mov [L(0)], rax
    mov [L(8)], rdx
    mov rdi, [rbx + SRV.pages]
    call json_first
    mov r15, rax
.seen:
    test r15, r15
    jz .new
    JSTR r15, "name"
    mov rdi, rax
    mov rsi, rdx
    mov rdx, [L(0)]
    mov rcx, [L(8)]
    call str_eq
    test eax, eax
    jnz .dup
    mov r15, [r15 + JN.next]
    jmp .seen
.dup:
    ERRLN `Warning: MCP: %s: lists the tool "%s" twice; the first is used.`, qword [rbx + SRV.name], qword [rbx + SRV.name + 8], qword [L(0)], qword [L(8)]
    jmp .next
.new:
    mov rdi, [rbx + SRV.arena]
    mov rsi, r13
    call json_clone
    mov rdi, [rbx + SRV.pages]
    mov rsi, rax
    call json_push
.next:
    mov r13, r14
    jmp .item
.cursor:
    JSTR r12, "nextCursor"
    test rax, rax
    jz .done
    test rdx, rdx
    jz .done
    mov r13, rax
    mov r14, rdx
    mov rdi, [rbx + SRV.cursors]
    mov rsi, rax
    call json_get
    test rax, rax
    jnz .again
    inc qword [rbx + SRV.npages]
    cmp qword [rbx + SRV.npages], 1000
    jae .many
    mov rdi, [rbx + SRV.arena]
    mov rsi, r13
    mov rdx, r14
    call arena_dup
    mov r13, rax
    mov rdi, [rbx + SRV.arena]
    call json_new_null
    mov r8, rax
    mov rdi, [rbx + SRV.arena]
    mov rsi, [rbx + SRV.cursors]
    mov rdx, r13
    mov rcx, r14
    call json_set
    mov rdi, [rbx + SRV.arena]
    call json_new_obj
    mov r15, rax
    mov rdi, [rbx + SRV.arena]
    JSETS rdi, r15, "cursor", r13, r14
    mov rdi, rbx
    mov rsi, r15
    call list_page
    LEAVE
.again:
    mov qword [text + BUF.len], 0
    lea rdi, [text]
    BFMT rdi, "MCP tools/list returned duplicate cursor: %s", r13, r14
    jmp .fail
.many:
    mov qword [text + BUF.len], 0
    lea rdi, [text]
    LSTR rsi, rdx, "MCP tools/list exceeded 1000 pages"
    call buf_append
.fail:
    mov rdi, rbx
    mov qword [rbx + SRV.status], -1
    mov rsi, [text + BUF.ptr]
    mov rdx, [text + BUF.len]
    call setup_failed
    LEAVE
.done:
    mov rax, [rbx + SRV.pages]
    mov [rbx + SRV.tools], rax
    mov rdi, rbx
    mov esi, ST_READY
    call connected
    LEAVE

; mcc_relist: list the tools of a live connection again (tools/list_changed).
; in  rdi = SRV*, rsi = callback(rdi = context, rsi = SRV*), rdx = context. Ignored while
;     another listing runs.
FUNC mcc_relist
    ENTER
    mov rbx, rdi
    cmp qword [rbx + SRV.state], ST_READY
    jne .out
    cmp qword [rbx + SRV.done], 0
    jne .out
    mov [rbx + SRV.done], rsi
    mov [rbx + SRV.ctx], rdx
    mov qword [rbx + SRV.changed], 0
    mov rdi, rbx
    xor esi, esi
    xor edx, edx
    xor ecx, ecx
    call on_initialized
.out:
    LEAVE

; ---- stdio ----

; on_stdout: (rdi = SRV*)
PRIV on_stdout
    ENTER 32
    mov rbx, rdi
    mov r12, [rbx + SRV.out_fd]
    test r12, r12
    jz .out
    lea rdi, [rbx + SRV.rbuf]
    mov esi, 65536
    call buf_reserve
    mov rsi, rax
    mov edi, r12d
    mov edx, 65536
    call sys_read
    cmp rax, -EAGAIN
    je .out
    test rax, rax
    jle .eof
    add [rbx + SRV.rbuf + BUF.len], rax
.line:
    mov rdi, [rbx + SRV.rbuf + BUF.ptr]
    mov rsi, [rbx + SRV.rbuf + BUF.len]
    mov dl, 10
    call str_find_byte
    test rax, rax
    js .partial
    cmp rax, MAX_MESSAGE
    ja .big
    mov r13, rax
    mov rdi, [rbx + SRV.rbuf + BUF.ptr]
    mov rsi, rax
    call str_trim
    test rdx, rdx
    jz .consume
    mov r14, rax
    mov r15, rdx
    ; stdout noise is discarded, like a reply that cannot be read
    lea rdi, [arena_tmp]
    call arena_mark
    mov [L(0)], rax
    mov [L(8)], rdx
    lea rdi, [arena_tmp]
    mov rsi, r14
    mov rdx, r15
    call json_parse_copy
    test rax, rax
    js .release
    mov r14, rax
    mov rdi, rax
    call valid_message
    test eax, eax
    jz .release
    mov rdi, rbx
    mov rsi, r14
    call dispatch
.release:
    lea rdi, [arena_tmp]
    mov rsi, [L(0)]
    mov rdx, [L(8)]
    call arena_release
    cmp [rbx + SRV.out_fd], r12
    jne .out                    ; a callback closed this connection
.consume:
    lea rdi, [rbx + SRV.rbuf]
    lea rsi, [r13 + 1]
    call buf_consume
    jmp .line
.partial:
    cmp qword [rbx + SRV.rbuf + BUF.len], MAX_MESSAGE
    ja .big
.out:
    LEAVE
.big:
    mov rdi, rbx
    LSTR rsi, rdx, "MCP stdio message exceeds 16777216 bytes"
    call lost
    LEAVE
.eof:
    cmp qword [rbx + SRV.rbuf + BUF.len], 0
    je .clean
    mov rdi, rbx
    LSTR rsi, rdx, "MCP stdio server closed with an incomplete JSON-RPC message"
    call lost
    LEAVE
.clean:
    mov rdi, rbx
    xor esi, esi
    xor edx, edx
    call lost
    LEAVE

; valid_message: does a stdout line look like JSON-RPC?  in rdi = node   out eax
PRIV valid_message
    ENTER
    mov rbx, rdi
    call json_type
    cmp eax, JT_OBJ
    jne .no
    JSTR rbx, "jsonrpc"
    STREQ rax, rdx, "2.0"
    jz .no
    JSTR rbx, "method"
    mov r12, rax
    JGET rbx, "id"
    test rax, rax
    jz .notification
    cmp byte [rax + JN.type], JT_STR
    je .id
    cmp byte [rax + JN.type], JT_NUM
    jne .no
.id:
    test r12, r12
    jnz .yes
    JGET rbx, "result"
    test rax, rax
    jz .error
    JGET rbx, "error"
    test rax, rax
    jz .yes
    jmp .no
.error:
    JGET rbx, "error"
    mov r12, rax
    JGET r12, "code"
    mov rdi, rax
    call json_type
    cmp eax, JT_NUM
    jne .no
    JSTR r12, "message"
    test rax, rax
    jnz .yes
    jmp .no
.notification:
    test r12, r12
    jnz .yes
.no:
    xor eax, eax
    LEAVE
.yes:
    mov eax, 1
    LEAVE

; on_stderr: (rdi = SRV*) keep the end of what the server says
PRIV on_stderr
    ENTER
    mov rbx, rdi
    mov r12, [rbx + SRV.err_fd]
    test r12, r12
    jz .out
    lea rdi, [rbx + SRV.ebuf]
    mov esi, 8192
    call buf_reserve
    mov rsi, rax
    mov edi, r12d
    mov edx, 8192
    call sys_read
    cmp rax, -EAGAIN
    je .out
    test rax, rax
    jle .eof
    add [rbx + SRV.ebuf + BUF.len], rax
    mov rax, [rbx + SRV.ebuf + BUF.len]
    cmp rax, STDERR_TAIL
    jbe .out
    lea rsi, [rax - STDERR_TAIL]
    lea rdi, [rbx + SRV.ebuf]
    call buf_consume
    jmp .out
.eof:
    mov edi, r12d
    call loop_fd_del
    mov edi, r12d
    call sys_close
    mov qword [rbx + SRV.err_fd], 0
.out:
    LEAVE

; drain_stderr: read what is left of stderr, for at most 100 ms.  in rdi = SRV*
PRIV drain_stderr
    ENTER
    mov rbx, rdi
    call time_mono_ms
    lea r12, [rax + 100]
.next:
    cmp qword [rbx + SRV.err_fd], 0
    je .out
    call time_mono_ms
    mov rdx, r12
    sub rdx, rax
    jle .out
    mov edi, [rbx + SRV.err_fd]
    mov esi, 1
    call sys_poll1
    test rax, rax
    jle .out
    mov rdi, rbx
    call on_stderr
    jmp .next
.out:
    LEAVE

; lost: the connection is over; fail what is pending.  in rdi = SRV*, rsi, rdx = a reason
; of the framing, or rsi = 0 when the server just closed
PRIV lost
    ENTER BUF_size + 8
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    xor eax, eax
    mov [L(0)], rax
    mov [L(8)], rax
    mov [L(16)], rax
    call drain_stderr
    mov r14, [rbx + SRV.state]
    test r12, r12
    jz .closed
    ; framing error
    cmp r14, ST_READY
    jne .plain
    lea rdi, [L(0)]
    BFMT rdi, 'MCP server "%s": %s. The next call restarts it; ask the tool for less output if one result was too large.', qword [rbx + SRV.name], qword [rbx + SRV.name + 8], r12, r13
    jmp .say
.plain:
    lea rdi, [L(0)]
    mov rsi, r12
    mov rdx, r13
    call buf_append
    jmp .say
.closed:
    cmp r14, ST_READY
    je .stopped
    lea rdi, [L(0)]
    LSTR rsi, rdx, "MCP connection closed"
    call buf_append
    jmp .say
.stopped:
    lea rdi, [L(0)]
    BFMT rdi, 'MCP connection closed: server "%s" stopped', qword [rbx + SRV.name], qword [rbx + SRV.name + 8]
    mov rdi, [rbx + SRV.ebuf + BUF.ptr]
    mov rsi, [rbx + SRV.ebuf + BUF.len]
    call str_trim_js
    test rdx, rdx
    jz .say
    mov r14, rax
    mov r15, rdx
    ; its last line, at most 500 characters
    mov rdi, rax
    mov rsi, rdx
    mov dl, 10
    call str_rfind_byte
    test rax, rax
    js .line
    lea r14, [r14 + rax + 1]
    sub r15, rax
    dec r15
.line:
    mov rdi, r14
    mov rsi, r15
    call utf8_count
    mov r12, rax
.cut:
    cmp r12, 500
    jbe .tail
.step:
    inc r14
    dec r15
    mov al, [r14]
    and al, 0xc0
    cmp al, 0x80
    je .step
    dec r12
    jmp .cut
.tail:
    lea rdi, [L(0)]
    LSTR rsi, rdx, ": "
    call buf_append
    lea rdi, [L(0)]
    mov rsi, r14
    mov rdx, r15
    call utf8_lossy
    mov r14, [rbx + SRV.state]
.say:
    mov r14, [rbx + SRV.state]
    cmp r14, ST_READY
    jne .setup
    ; an established connection: pending calls get the reason
    mov rdi, rbx
    call close_transport
    mov qword [rbx + SRV.state], ST_CLOSED
    mov rdi, rbx
    mov rsi, [L(0)]
    mov rdx, [L(8)]
    call set_err
    mov rdi, rbx
    call fail_all
    jmp .out
.setup:
    mov rdi, rbx
    mov rsi, [L(0)]
    mov rdx, [L(8)]
    call set_err
    mov rdi, rbx
    call fail_all
.out:
    lea rdi, [L(0)]
    call buf_free
    LEAVE

; fail_all: fail every pending request with the server's error text.  in rdi = SRV*
PRIV fail_all
    ENTER BUF_size + 8
    mov rbx, rdi
    xor eax, eax
    mov [L(0)], rax
    mov [L(8)], rax
    mov [L(16)], rax
    lea rdi, [L(0)]
    mov rsi, [rbx + SRV.err + BUF.ptr]
    mov rdx, [rbx + SRV.err + BUF.len]
    call buf_append
.next:
    mov r12, [rbx + SRV.reqs]
    test r12, r12
    jz .done
    mov rdi, r12
    xor esi, esi
    mov rdx, [L(0)]
    mov rcx, [L(8)]
    call finish
    jmp .next
.done:
    lea rdi, [L(0)]
    call buf_free
    LEAVE

; close_fd: stop watching and close a pipe.  in rdi = address of the fd
PRIV close_fd
    push rbx
    mov rbx, rdi
    cmp qword [rbx], 0
    je .out
    mov edi, [rbx]
    call loop_fd_del
    mov edi, [rbx]
    call sys_close
    mov qword [rbx], 0
.out:
    pop rbx
    ret

; reaped: has the child of a server ended?  in rdi = SRV*    out eax = 1
PRIV reaped
    push rbx
    mov rbx, rdi
    cmp qword [rbx + SRV.pid], 0
    je .yes
    mov edi, [rbx + SRV.pid]
    call proc_try_wait
    cmp rax, 0
    je .no
.yes:
    mov eax, 1
    pop rbx
    ret
.no:
    xor eax, eax
    pop rbx
    ret

; close_transport: close stdin, give the server 500 ms, then SIGTERM its group and SIGKILL
; what is left after 500 ms (2 s when the server did not leave by itself).
; in  rdi = SRV*
PRIV close_transport
    ENTER
    mov rbx, rdi
    cmp qword [rbx + SRV.http], 0
    jne .out
    lea rdi, [rbx + SRV.in_fd]
    call close_fd
    mov qword [rbx + SRV.wbuf + BUF.len], 0
    mov r12, [rbx + SRV.pid]
    test r12, r12
    jz .pipes
    ; it may be writing its last words: keep the pipes open until it left
    call time_mono_ms
    lea r13, [rax + 500]
    xor r14d, r14d              ; exited
.wait:
    mov edi, r12d
    call proc_try_wait
    test rax, rax
    jnz .exited
    call time_mono_ms
    cmp rax, r13
    jae .term
    mov edi, 5
    call time_sleep_ms
    jmp .wait
.exited:
    mov r14d, 1
.term:
    mov edi, r12d
    mov esi, SIGTERM
    call proc_kill_group
    call time_mono_ms
    lea r13, [rax + 500]
    test r14d, r14d
    jnz .group
    add r13, 1500
.group:
    test r14d, r14d
    jnz .probe
    mov edi, r12d
    call proc_try_wait
    test rax, rax
    jz .probe
    mov r14d, 1
.probe:
    mov edi, r12d
    xor esi, esi
    call proc_kill_group
    test rax, rax
    jnz .gone                   ; nobody left
    call time_mono_ms
    cmp rax, r13
    jae .kill
    mov edi, 5
    call time_sleep_ms
    jmp .group
.kill:
    mov edi, r12d
    mov esi, SIGKILL
    call proc_kill_group
.gone:
    test r14d, r14d
    jnz .forget
    mov edi, r12d
    mov esi, SIGKILL
    call proc_kill
    mov edi, r12d
    call proc_wait
.forget:
    mov edi, r12d
    call proc_unlist
    mov qword [rbx + SRV.pid], 0
.pipes:
    lea rdi, [rbx + SRV.out_fd]
    call close_fd
    lea rdi, [rbx + SRV.err_fd]
    call close_fd
    mov qword [rbx + SRV.rbuf + BUF.len], 0
.out:
    LEAVE

; mcc_close: end a connection; pending requests are dropped without callbacks.
; in  rdi = SRV*
FUNC mcc_close
    ENTER
    mov rbx, rdi
    mov rdi, [rbx + SRV.retry]
    test rdi, rdi
    jz .reqs
    call loop_timer_del
    mov qword [rbx + SRV.retry], 0
.reqs:
    mov r12, [rbx + SRV.reqs]
    test r12, r12
    jz .closed
    mov qword [r12 + REQ.cb], 0
    mov rdi, [r12 + REQ.curl]
    test rdi, rdi
    jz .drop
    call prov_curl_cancel
.drop:
    mov rdi, r12
    xor esi, esi
    xor edx, edx
    xor ecx, ecx
    call finish
    jmp .reqs
.closed:
    mov rdi, rbx
    call close_transport
    mov qword [rbx + SRV.done], 0
    cmp qword [rbx + SRV.state], ST_BUSY
    jne .out
    mov qword [rbx + SRV.state], ST_IDLE
.out:
    LEAVE

; ---- starting ----

; expand_home: "~" and "~/x" are below the home folder.  in rdi = ARENA*, rsi, rdx = text
; out rax, rdx = NUL-terminated text
PRIV expand_home
    ENTER
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    test r13, r13
    jz .copy
    cmp byte [r12], '~'
    jne .copy
    cmp r13, 1
    je .home
    cmp byte [r12 + 1], '/'
    jne .copy
.home:
    mov rdi, r12
    mov rsi, r13
    cmp r13, 2
    ja .sub
    call env_home
    test rax, rax
    jz .copy
    mov rsi, rax
    mov rdi, rbx
    call arena_dup
    LEAVE
.sub:
    call env_home
    test rax, rax
    jz .copy
    mov rsi, rax
    mov rdi, rbx
    lea rcx, [r12 + 2]
    lea r8, [r13 - 2]
    call path_join
    LEAVE
.copy:
    mov rdi, rbx
    mov rsi, r12
    mov rdx, r13
    call arena_dup
    LEAVE

; child_environment: ours without what Typo passes between its own processes, plus env.
; in  rdi = ARENA*, rsi = env object or 0       out rax = envp, or -E_MSG
PRIV child_environment
    ENTER 16
    mov rbx, rdi
    mov r12, rsi
    call proc_child_env
    mov r13, rax
    lea r14, [internal]
.scrub:
    cmp qword [r14], 0
    je .add
    mov rdi, rbx
    mov rsi, r13
    mov rdx, [r14]
    mov rcx, [r14 + 8]
    xor r8d, r8d
    xor r9d, r9d
    call proc_env_set
    mov r13, rax
    add r14, 16
    jmp .scrub
.add:
    mov rdi, r12
    call json_first
    mov r14, rax
.next:
    test r14, r14
    jz .done
    mov rdi, [r14 + JN.ptr]
    mov rsi, [r14 + JN.len]
    xor edx, edx
    call smod_resolve
    test rax, rax
    js .out
    mov [L(0)], rax
    mov [L(8)], rdx
    mov rdi, rax
    mov rsi, rdx
    call tool_nul
    test rax, rax
    js .out
    mov rdi, [r14 + JN.key]
    mov rsi, [r14 + JN.klen]
    call tool_nul
    test rax, rax
    js .out
    mov r8, [L(0)]
    mov r9, [L(8)]
    mov rdi, rbx
    mov rsi, r13
    mov rdx, [r14 + JN.key]
    mov rcx, [r14 + JN.klen]
    call proc_env_set
    mov r13, rax
    mov r14, [r14 + JN.next]
    jmp .next
.done:
    mov rax, r13
.out:
    LEAVE

section .rodata
%macro INAME 1
    [section .rodata.own]
%%s: db %1
%%e:
    __SECT__
    dq %%s, %%e - %%s
%endmacro
align 8
internal:
    INAME "TYPO_BUS_SOCKET"
    INAME "TYPO_BUS_TOKEN"
    INAME "TYPO_SUBAGENT_API_KEY"
    INAME "TYPO_SUBAGENT_ASK"
    INAME "TYPO_SUBAGENT_ALLOW_EDITS"
    INAME "TYPO_SUBAGENT_DETACHED"
    INAME "TYPO_SUBAGENT_CONVERSATIONS"
    INAME "TYPO_SUBAGENT_RESULT_FILE"
    dq 0
section .text

; start_stdio: spawn the server.  in rdi = SRV*, rsi, rdx = workspace
; out rax = 0 / negative with the server's error text
PRIV start_stdio
    ENTER SPAWN_size + 80
    mov rbx, rdi
    mov [L(SPAWN_size)], rsi
    mov [L(SPAWN_size + 8)], rdx
    lea rdi, [L(0)]
    mov esi, SPAWN_size
    call mem_zero
    mov r12, [rbx + SRV.arena]
    ; argv
    JGET [rbx + SRV.cfg], "args"
    mov r13, rax
    mov rdi, rax
    call json_len
    mov r14, rax
    mov rdi, r12
    lea rsi, [rax * 8 + 16]
    call arena_alloc
    mov r15, rax                ; argv
    JSTR [rbx + SRV.cfg], "command"
    mov [L(SPAWN_size + 16)], rax
    mov [L(SPAWN_size + 24)], rdx
    mov rdi, rax
    mov rsi, rdx
    call tool_nul                   ; it would run another program than the one named
    test rax, rax
    js .msg
    mov rdi, r12
    mov rsi, [L(SPAWN_size + 16)]
    mov rdx, [L(SPAWN_size + 24)]
    call expand_home
    mov [r15], rax
    mov [L(SPAWN_size + 32)], r15
    mov rdi, r13
    call json_first
    mov r13, rax
.arg:
    add r15, 8
    test r13, r13
    jz .args_done
    mov rdi, [r13 + JN.ptr]
    mov rsi, [r13 + JN.len]
    call tool_nul
    test rax, rax
    js .msg
    mov rdi, r12
    mov rsi, [r13 + JN.ptr]
    mov rdx, [r13 + JN.len]
    call expand_home
    mov [r15], rax
    mov r13, [r13 + JN.next]
    jmp .arg
.args_done:
    mov qword [r15], 0
    ; folder
    mov rax, [L(SPAWN_size)]
    mov [L(SPAWN_size + 40)], rax
    mov rax, [L(SPAWN_size + 8)]
    mov [L(SPAWN_size + 48)], rax
    JSTR [rbx + SRV.cfg], "cwd"
    test rax, rax
    jz .env
    mov [L(SPAWN_size + 56)], rax
    mov [L(SPAWN_size + 64)], rdx
    mov rdi, rax
    mov rsi, rdx
    call tool_nul
    test rax, rax
    js .msg
    mov rdi, r12
    mov rsi, [L(SPAWN_size + 56)]
    mov rdx, [L(SPAWN_size + 64)]
    call expand_home
    mov rcx, rax
    mov r8, rdx
    mov rdi, r12
    mov rsi, [L(SPAWN_size)]
    mov rdx, [L(SPAWN_size + 8)]
    call path_join
    mov [L(SPAWN_size + 40)], rax
    mov [L(SPAWN_size + 48)], rdx
.env:
    mov rdi, r12
    mov rsi, [L(SPAWN_size + 40)]
    mov rdx, [L(SPAWN_size + 48)]
    call arena_dup
    mov [L(SPAWN_size + 40)], rax
    JGET [rbx + SRV.cfg], "env"
    mov rsi, rax
    mov rdi, r12
    call child_environment
    test rax, rax
    js .msg
    mov [L(0) + SPAWN.envp], rax
    mov rax, [L(SPAWN_size + 32)]
    mov [L(0) + SPAWN.argv], rax
    mov rax, [L(SPAWN_size + 40)]
    mov [L(0) + SPAWN.cwd], rax
    mov qword [L(0) + SPAWN.flags], SP_PIPE_IN | SP_PIPE_OUT | SP_PIPE_ERR | SP_GROUP | SP_LISTED | SP_NONBLOCK
    lea rdi, [L(0)]
    call proc_spawn
    test rax, rax
    jns .started
    cmp rax, -ENOENT
    jne .msg
    mov rdi, [L(SPAWN_size + 40)]
    mov rsi, [L(SPAWN_size + 48)]
    call file_kind
    mov qword [text + BUF.len], 0
    cmp eax, S_IFDIR
    je .noprog
    mov r13, [L(SPAWN_size + 40)]
    mov r14, [L(SPAWN_size + 48)]
    lea rdi, [text]
    BFMT rdi, "could not start: the folder %s does not exist.", r13, r14
    jmp .say
.noprog:
    mov r13, [L(SPAWN_size + 16)]
    mov r14, [L(SPAWN_size + 24)]
    lea rdi, [text]
    BFMT rdi, 'could not start: "%s" not found. Install it or give its full path.', r13, r14
.say:
    mov rdi, rbx
    mov rsi, [text + BUF.ptr]
    mov rdx, [text + BUF.len]
    call set_err
    mov rax, -E_MSG
    LEAVE
.msg:
    mov rdi, rax
    call err_text
    mov rsi, rax
    mov rdi, rbx
    call set_err
    mov rax, -E_MSG
    LEAVE
.started:
    mov rax, [L(0) + SPAWN.pid]
    mov [rbx + SRV.pid], rax
    mov rax, [L(0) + SPAWN.in_fd]
    mov [rbx + SRV.in_fd], rax
    mov rax, [L(0) + SPAWN.out_fd]
    mov [rbx + SRV.out_fd], rax
    mov rax, [L(0) + SPAWN.err_fd]
    mov [rbx + SRV.err_fd], rax
    mov edi, [rbx + SRV.out_fd]
    mov esi, EPOLLIN
    lea rdx, [on_stdout]
    mov rcx, rbx
    call loop_fd_add
    mov edi, [rbx + SRV.err_fd]
    mov esi, EPOLLIN
    lea rdx, [on_stderr]
    mov rcx, rbx
    call loop_fd_add
    xor eax, eax
    LEAVE

; configure_http: URL, headers, stored sign-in.  in rdi = SRV*
; out rax = 0 / negative with the server's error text
PRIV configure_http
    ENTER 64
    mov rbx, rdi
    mov r12, [rbx + SRV.arena]
    JSTR [rbx + SRV.cfg], "url"
    mov [rbx + SRV.url], rax
    mov [rbx + SRV.url + 8], rdx
    mov rdi, r12
    call json_new_obj
    mov [rbx + SRV.headers], rax
    JGET [rbx + SRV.cfg], "headers"
    mov rdi, rax
    call json_first
    mov r13, rax
.header:
    test r13, r13
    jz .token
    mov rdi, [r13 + JN.ptr]
    mov rsi, [r13 + JN.len]
    xor edx, edx
    call smod_resolve
    test rax, rax
    js .msg
    mov r14, rax
    mov r15, rdx
    mov rdi, r12
    mov rsi, rax
    call arena_dup
    mov r14, rax
    ; names and values that cannot be header lines are refused
    mov rdi, [r13 + JN.key]
    mov rsi, [r13 + JN.klen]
    call safe_name
    test eax, eax
    jz .bad
    mov rdi, r14
    mov rsi, r15
    call safe_value
    test eax, eax
    jz .bad
    mov rdi, r12
    mov r8, r14
    mov r9, r15
    mov rsi, [rbx + SRV.headers]
    mov rdx, [r13 + JN.key]
    mov rcx, [r13 + JN.klen]
    call json_set_str
    mov rdi, [r13 + JN.key]
    mov rsi, [r13 + JN.klen]
    LSTR rdx, rcx, "authorization"
    call str_eq_ci
    test eax, eax
    jz .next
    mov qword [rbx + SRV.http], 2
.next:
    mov r13, [r13 + JN.next]
    jmp .header
.token:
    JGET [rbx + SRV.cfg], "auth"
    test rax, rax
    jnz .done
    cmp qword [rbx + SRV.http], 2
    je .done
    mov rdi, [rbx + SRV.url]
    mov rsi, [rbx + SRV.url + 8]
    call mcf_url_secure
    test eax, eax
    jz .done
    mov rdi, rbx
    call stored_token
.done:
    xor eax, eax
    LEAVE
.bad:
    mov rdi, rbx
    LSTR rsi, rdx, "Invalid MCP HTTP header"
    call set_err
    mov rax, -E_MSG
    LEAVE
.msg:
    mov rdi, rax
    call err_text
    mov rsi, rax
    mov rdi, rbx
    call set_err
    mov rax, -E_MSG
    LEAVE

; stored_token: the access token of an earlier `mcp login` (mcp-auth.json). Renewal with
; the refresh token is not implemented.  in rdi = SRV*
PRIV stored_token
    ENTER BUF_size + 40
    mov rbx, rdi
    mov r12, [rbx + SRV.arena]
    call env_agent_dir
    test rax, rax
    js .out
    mov rsi, rax
    mov rdi, r12
    LSTR rcx, r8, "mcp-auth.json"
    call path_join
    mov rsi, rax
    mov rdi, r12
    call sutil_json_file
    test rax, rax
    js .out
    mov r13, rax
    xor eax, eax
    mov [L(0)], rax
    mov [L(8)], rax
    mov [L(16)], rax
    lea rdi, [L(0)]
    LSTR rsi, rdx, "mcp__"
    call buf_append
    mov r14, [rbx + SRV.name]
    mov r15, [rbx + SRV.name + 8]
.name:
    test r15, r15
    jz .bar
    movzx esi, byte [r14]
    cmp esi, '-'
    jne .put
    mov esi, '_'
.put:
    lea rdi, [L(0)]
    call buf_byte
    inc r14
    dec r15
    jmp .name
.bar:
    lea rdi, [L(0)]
    mov sil, '|'
    call buf_byte
    mov r14, [L(8)]             ; where the legacy key starts
    lea rdi, [L(0)]
    mov rsi, [rbx + SRV.url]
    mov rdx, [rbx + SRV.url + 8]
    call mcf_url_norm
    mov rdi, r13
    mov rsi, [L(0)]
    mov rdx, [L(8)]
    call json_get
    test rax, rax
    jnz .state
    mov rsi, [L(0)]
    add rsi, r14
    mov rdx, [L(8)]
    sub rdx, r14
    mov rdi, r13
    call json_get
.state:
    mov rdi, rax
    LSTR rsi, rdx, "tokens.access_token"
    call json_path
    mov rdi, rax
    call json_str
    test rax, rax
    jz .free
    test rdx, rdx
    jz .free
    mov r14, rax
    mov r15, rdx
    mov rdi, rax
    mov rsi, rdx
    call safe_value
    test eax, eax
    jz .free
    mov [rbx + SRV.token], r14
    mov [rbx + SRV.token + 8], r15
.free:
    lea rdi, [L(0)]
    call buf_free
.out:
    LEAVE

; safe_value / safe_name: in rdi, rsi = text    out eax
PRIV safe_value
    xor ecx, ecx
.next:
    cmp rcx, rsi
    jae .yes
    movzx eax, byte [rdi + rcx]
    inc rcx
    cmp al, 9
    je .next
    cmp al, 32
    jb .no
    cmp al, 127
    jne .next
.no:
    xor eax, eax
    ret
.yes:
    mov eax, 1
    ret

PRIV safe_name
    test rsi, rsi
    jz .no
    xor ecx, ecx
.next:
    cmp rcx, rsi
    jae .yes
    movzx eax, byte [rdi + rcx]
    inc rcx
    cmp al, 33
    jb .no
    cmp al, 126
    ja .no
    lea r8, [separators]
.sep:
    cmp byte [r8], 0
    je .next
    cmp al, [r8]
    je .no
    inc r8
    jmp .sep
.no:
    xor eax, eax
    ret
.yes:
    mov eax, 1
    ret
section .rodata
separators: db '"(),/:;<=>?@[\]{}', 0
section .text

PRIV start_http                     ; (rdi = SRV*) begin a handshake over HTTP
    ENTER
    mov rbx, rdi
    mov qword [rbx + SRV.retry], 0
    mov qword [rbx + SRV.status], -1
    lea rsi, [on_initialize]
    mov rdx, rbx
    call initialize
    LEAVE

; mcc_connect: connect a server and list its tools.
; in  rdi = SRV*, rsi, rdx = workspace, rcx = callback(rdi = context, rsi = SRV*), r8 =
;     context. The callback runs once, never before this returns.
FUNC mcc_connect
    ENTER 64
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    mov [rbx + SRV.done], rcx
    mov [rbx + SRV.ctx], r8
    mov rdi, [rbx + SRV.arena]
    call arena_reset
    xor eax, eax
    mov [rbx + SRV.state], rax
    mov [rbx + SRV.tools], rax
    mov [rbx + SRV.caps], rax
    mov [rbx + SRV.attempt], rax
    mov [rbx + SRV.changed], rax
    mov [rbx + SRV.token + 8], rax
    mov [rbx + SRV.version + 8], rax
    mov qword [rbx + SRV.session + BUF.len], 0
    mov qword [rbx + SRV.err + BUF.len], 0
    mov qword [rbx + SRV.ebuf + BUF.len], 0
    mov qword [rbx + SRV.status], -1
    mov qword [rbx + SRV.state], ST_BUSY
    cmp qword [g_root], 0
    jne .root
    mov rdi, r12
    mov rsi, r13
    call workspace
.root:
    ; timeout in milliseconds, 60 s unless set
    mov qword [rbx + SRV.timeout], 60000
    JGET [rbx + SRV.cfg], "timeout"
    mov rdi, rax
    call json_f64
    test eax, eax
    jz .kind
    mulsd xmm0, [thousand]
    cvttsd2si rax, xmm0
    test rax, rax
    jg .timeout
    mov eax, 1
.timeout:
    mov [rbx + SRV.timeout], rax
.kind:
    JSTR [rbx + SRV.cfg], "url"
    test rax, rax
    jz .stdio
    JGET [rbx + SRV.cfg], "type"
    mov rdi, rax
    LSTR rsi, rdx, "stdio"
    call json_is
    test eax, eax
    jnz .stdio
    mov qword [rbx + SRV.http], 1
    mov rdi, rbx
    call configure_http
    test rax, rax
    js .failed
    mov edi, 0
    lea rsi, [start_http]
    mov rdx, rbx
    call loop_timer_add
    mov [rbx + SRV.retry], rax
    LEAVE
.stdio:
    mov qword [rbx + SRV.http], 0
    mov rdi, rbx
    mov rsi, r12
    mov rdx, r13
    call start_stdio
    test rax, rax
    js .failed
    mov rdi, rbx
    lea rsi, [on_initialize]
    mov rdx, rbx
    call initialize
    LEAVE
.failed:
    lea rdi, [failed_later]
    mov rsi, rbx
    call loop_defer
    LEAVE

PRIV failed_later                   ; (rdi = SRV*)
    mov esi, ST_FAILED
    jmp connected

section .rodata
align 8
thousand: dq 1000.0
section .text

; workspace: the root offered to servers: file:// URI and folder name of the workspace
; in  rdi, rsi = folder
PRIV workspace
    ENTER BUF_size + 8
    mov r12, rdi
    mov r13, rsi
    xor eax, eax
    mov [L(0)], rax
    mov [L(8)], rax
    mov [L(16)], rax
    lea rdi, [L(0)]
    LSTR rsi, rdx, "file://"
    call buf_append
    xor r14d, r14d
.byte:
    cmp r14, r13
    jae .done
    movzx ebx, byte [r12 + r14]
    inc r14
    mov eax, ebx
    or eax, 32
    sub eax, 'a'
    cmp eax, 25
    jbe .plain
    mov eax, ebx
    sub eax, '0'
    cmp eax, 9
    jbe .plain
    lea r15, [uri_plain]
.p:
    movzx eax, byte [r15]
    test eax, eax
    jz .enc
    cmp eax, ebx
    je .plain
    inc r15
    jmp .p
.enc:
    lea rdi, [L(0)]
    mov sil, '%'
    call buf_byte
    mov eax, ebx
    shr eax, 4
    lea rcx, [hexup]
    movzx esi, byte [rcx + rax]
    lea rdi, [L(0)]
    call buf_byte
    and ebx, 15
    lea rcx, [hexup]
    movzx esi, byte [rcx + rbx]
    lea rdi, [L(0)]
    call buf_byte
    jmp .byte
.plain:
    lea rdi, [L(0)]
    mov esi, ebx
    call buf_byte
    jmp .byte
.done:
    lea rdi, [arena_perm]
    lea rsi, [L(0)]
    call buf_dup
    mov [g_root], rax
    mov [g_root + 8], rdx
    lea rdi, [L(0)]
    call buf_free
    mov rdi, r12
    mov rsi, r13
    call path_base
    mov [g_rootname], rax
    mov [g_rootname + 8], rdx
    LEAVE
section .rodata
uri_plain: db "!$&'()*+,-./:;=@_", 0
hexup: db "0123456789ABCDEF"
section .text

; mcc_close_all: close every connection of a BUF of SRV*.  in rdi = BUF*
FUNC mcc_close_all
    ENTER
    mov rbx, rdi
    xor r12d, r12d
.next:
    cmp r12, [rbx + BUF.len]
    jae .done
    mov rax, [rbx + BUF.ptr]
    mov rdi, [rax + r12]
    call mcc_close
    add r12, 8
    jmp .next
.done:
    LEAVE
