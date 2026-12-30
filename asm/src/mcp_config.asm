; mcp.json: loading, validation and tool exposure (../src/mcp/list.rs load/validate).
%include "inc/typo.inc"
%include "src/mcp.inc"

section .rodata
x_codemode: db "codemode"
x_cmdeferred: db "codemode-deferred"
x_deferred: db "deferred"
x_direct:   db "direct"
x_hidden:   db "hidden"
align 8
exp_names:  dq x_codemode, 8, x_deferred, 8, x_direct, 6, x_hidden, 6

section .text

; mcf_exposure_name: in edi = EX_*       out rax, rdx = text
FUNC mcf_exposure_name
    lea rax, [exp_names]
    mov ecx, edi
    shl ecx, 4
    mov rdx, [rax + rcx + 8]
    mov rax, [rax + rcx]
    ret

; exp_parse: in rdi = node or 0       out eax = EX_* or -1
PRIV exp_parse
    push rbx
    call json_str
    test rax, rax
    jz .bad
    mov r8, rax
    mov r9, rdx
    mov rdi, rax
    mov rsi, rdx
    lea rdx, [x_cmdeferred]
    mov ecx, 17
    call str_eq
    test eax, eax
    jnz .codemode
    xor ebx, ebx
.next:
    mov edi, ebx
    call mcf_exposure_name
    mov rcx, rdx
    mov rdx, rax
    mov rdi, r8
    mov rsi, r9
    push r8
    push r9
    call str_eq
    pop r9
    pop r8
    test eax, eax
    jnz .found
    inc ebx
    cmp ebx, 4
    jb .next
.bad:
    mov eax, -1
    pop rbx
    ret
.found:
    mov eax, ebx
    pop rbx
    ret
.codemode:
    xor eax, eax
    pop rbx
    ret

; glob: does a pattern with "*" match?  in rdi, rsi = pattern, rdx, rcx = text  out eax
PRIV glob
    mov r8, -1                  ; pattern position after the last star
    xor r9d, r9d                ; text position to resume at
    xor r10d, r10d              ; pattern position
    xor r11d, r11d              ; text position
.next:
    cmp r11, rcx
    jae .tail
    cmp r10, rsi
    jae .back
    movzx eax, byte [rdi + r10]
    cmp al, '*'
    jne .lit
    inc r10
    mov r8, r10
    mov r9, r11
    jmp .next
.lit:
    cmp al, [rdx + r11]
    jne .back
    inc r10
    inc r11
    jmp .next
.back:
    cmp r8, -1
    je .no
    inc r9
    mov r11, r9
    mov r10, r8
    jmp .next
.tail:
    cmp r10, rsi
    jae .yes
    cmp byte [rdi + r10], '*'
    jne .no
    inc r10
    jmp .tail
.yes:
    mov eax, 1
    ret
.no:
    xor eax, eax
    ret

; mcf_exposure: how a tool of a server is offered.
; in  rdi = cfg node, rsi, rdx = tool name (rsi = 0: the server's own)   out eax = EX_*
FUNC mcf_exposure
    ENTER 16
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    test r12, r12
    jz .server
    JGET rbx, "toolExposure"
    mov r14, rax
    mov rdi, rax
    mov rsi, r12
    mov rdx, r13
    call json_get
    mov rdi, rax
    call json_str
    test rax, rax
    jz .patterns
    mov rdi, r14
    mov rsi, r12
    mov rdx, r13
    call json_get
    mov rdi, rax
    call exp_parse
    test eax, eax
    jns .out
.patterns:
    mov rdi, r14
    call json_first
    mov r15, rax
.pattern:
    test r15, r15
    jz .server
    mov rdi, [r15 + JN.key]
    mov rsi, [r15 + JN.klen]
    mov dl, '*'
    call str_find_byte
    test rax, rax
    js .skip
    mov rdi, [r15 + JN.key]
    mov rsi, [r15 + JN.klen]
    mov rdx, r12
    mov rcx, r13
    call glob
    test eax, eax
    jz .skip
    mov rdi, r15
    call exp_parse
    test eax, eax
    jns .out
    jmp .server
.skip:
    mov r15, [r15 + JN.next]
    jmp .pattern
.server:
    JGET rbx, "exposure"
    mov rdi, rax
    call exp_parse
    test eax, eax
    jns .out
    xor eax, eax
.out:
    LEAVE

; mcf_uses: does the server or one of its tools have this exposure?
; in  rdi = cfg, esi = EX_*      out eax
FUNC mcf_uses
    ENTER
    mov rbx, rdi
    mov r12d, esi
    JGET rbx, "exposure"
    mov rdi, rax
    call exp_parse
    cmp eax, r12d
    je .yes
    JGET rbx, "toolExposure"
    mov rdi, rax
    call json_first
    mov r13, rax
.next:
    test r13, r13
    jz .no
    mov rdi, r13
    call exp_parse
    cmp eax, r12d
    je .yes
    mov r13, [r13 + JN.next]
    jmp .next
.yes:
    mov eax, 1
    LEAVE
.no:
    xor eax, eax
    LEAVE

; mcf_needs_script: in rdi = cfg       out eax
FUNC mcf_needs_script
    ENTER
    mov rbx, rdi
    JGET rbx, "exposure"
    test rax, rax
    jz .yes
    mov rdi, rbx
    xor esi, esi
    call mcf_uses
    LEAVE
.yes:
    mov eax, 1
    LEAVE

; ---- URLs ----

; url_split: in rdi, rsi = url    out rax = scheme length (4 http, 5 https; 0 = bad),
; rdx = offset of host, rcx = end of authority, r8 = start of host after user info
PRIV url_split
    ENTER
    mov rbx, rdi
    mov r12, rsi
    xor r13d, r13d
    LSTR rdx, rcx, "https://"
    mov rdi, rbx
    mov rsi, r12
    cmp r12, 8
    jb .http
    mov rsi, 8
    mov rcx, 8
    call str_eq_ci
    test eax, eax
    jz .http
    mov r13d, 5
    jmp .auth
.http:
    cmp r12, 7
    jb .bad
    mov rdi, rbx
    mov esi, 7
    LSTR rdx, rcx, "http://"
    call str_eq_ci
    test eax, eax
    jz .bad
    mov r13d, 4
.auth:
    lea r14, [r13 + 3]          ; host offset
    mov r15, r14
.scan:
    cmp r15, r12
    jae .end
    movzx eax, byte [rbx + r15]
    cmp al, '/'
    je .end
    cmp al, '?'
    je .end
    cmp al, '#'
    je .end
    cmp al, ' '
    jbe .bad
    inc r15
    jmp .scan
.end:
    mov r8, r14
    mov rax, r14
.user:
    cmp rax, r15
    jae .done
    cmp byte [rbx + rax], '@'
    jne .u2
    lea r8, [rax + 1]
.u2:
    inc rax
    jmp .user
.done:
    cmp r8, r15
    jae .bad
    mov rax, r13
    mov rdx, r14
    mov rcx, r15
    LEAVE
.bad:
    xor eax, eax
    LEAVE

; port_of: split host[:port]. in rdi, rsi = authority without user info
; out rax = host length, rdx = port value or -1, ecx = 0 bad
PRIV port_of
    mov rax, rsi
    mov rdx, -1
    xor r8d, r8d                ; position of the last ':' after any ']'
    mov r9, -1
.scan:
    cmp r8, rsi
    jae .done
    movzx ecx, byte [rdi + r8]
    cmp cl, ']'
    jne .c
    mov r9, -1
    jmp .n
.c:
    cmp cl, ':'
    jne .n
    mov r9, r8
.n:
    inc r8
    jmp .scan
.done:
    mov ecx, 1
    cmp r9, -1
    je .out
    mov rax, r9
    test rax, rax
    jz .bad
    lea r8, [r9 + 1]
    cmp r8, rsi
    jae .out
    xor edx, edx
.digit:
    movzx ecx, byte [rdi + r8]
    sub ecx, '0'
    cmp ecx, 9
    ja .bad
    imul rdx, rdx, 10
    add rdx, rcx
    cmp rdx, 65535
    ja .bad
    inc r8
    cmp r8, rsi
    jb .digit
    mov ecx, 1
.out:
    ret
.bad:
    xor ecx, ecx
    ret

; mcf_url_ok: an http or https URL with a host?  in rdi, rsi = url     out eax
FUNC mcf_url_ok
    ENTER
    mov rbx, rdi
    call url_split
    test rax, rax
    jz .no
    lea rdi, [rbx + r8]
    mov rsi, rcx
    sub rsi, r8
    call port_of
    mov eax, ecx
    LEAVE
.no:
    xor eax, eax
    LEAVE

; mcf_url_secure: https, or http on the loopback.  in rdi, rsi = url    out eax
FUNC mcf_url_secure
    ENTER
    mov rbx, rdi
    call url_split
    test rax, rax
    jz .no
    cmp rax, 5
    je .yes
    lea r12, [rbx + r8]
    mov rsi, rcx
    sub rsi, r8
    mov rdi, r12
    call port_of
    mov r13, rax
    mov rdi, r12
    mov rsi, r13
    LSTR rdx, rcx, "localhost"
    call str_eq_ci
    test eax, eax
    jnz .yes
    STREQ r12, r13, "127.0.0.1"
    jnz .yes
    STREQ r12, r13, "[::1]"
    jnz .yes
.no:
    xor eax, eax
    LEAVE
.yes:
    mov eax, 1
    LEAVE

; mcf_url_norm: append the URL as the url crate prints it, for the key of stored sign-ins:
; lower case scheme and host, no default port, "/" for an empty path.
; in  rdi = BUF*, rsi, rdx = a URL that mcf_url_ok takes
FUNC mcf_url_norm
    ENTER 48
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    mov rdi, rsi
    mov rsi, rdx
    call url_split
    test rax, rax
    jz .raw
    mov [L(0)], rax             ; scheme length
    mov [L(8)], rcx             ; end of authority
    mov [L(16)], r8             ; host
    mov rdi, rbx
    mov rsi, r12
    mov rdx, rax
    call str_lower
    mov rdi, rbx
    LSTR rsi, rdx, "://"
    call buf_append
    mov rax, [L(0)]
    lea rsi, [r12 + rax + 3]
    mov rdx, [L(16)]
    sub rdx, rax
    sub rdx, 3
    mov rdi, rbx
    call buf_append             ; user info
    mov rax, [L(16)]
    lea rdi, [r12 + rax]
    mov rsi, [L(8)]
    sub rsi, rax
    mov r14, rdi
    mov r15, rsi
    call port_of
    mov [L(24)], rdx
    mov [L(32)], rax
    mov rdi, rbx
    mov rsi, r14
    mov rdx, rax
    call str_lower
    mov rax, [L(24)]
    cmp rax, -1
    je .path
    cmp qword [L(0)], 4
    jne .tls
    cmp rax, 80
    je .path
    jmp .port
.tls:
    cmp rax, 443
    je .path
.port:
    mov rdi, rbx
    mov sil, ':'
    call buf_byte
    mov rdi, rbx
    mov rsi, [L(24)]
    call buf_u64
.path:
    mov rax, [L(8)]
    cmp rax, r13
    jae .slash
    cmp byte [r12 + rax], '/'
    je .rest
    mov rdi, rbx
    mov sil, '/'
    call buf_byte
.rest:
    mov rax, [L(8)]
    lea rsi, [r12 + rax]
    mov rdx, r13
    sub rdx, rax
    mov rdi, rbx
    call buf_append
    LEAVE
.slash:
    mov rdi, rbx
    mov sil, '/'
    call buf_byte
    LEAVE
.raw:
    mov rdi, rbx
    mov rsi, r12
    mov rdx, r13
    call buf_append
    LEAVE

; ---- validation ----

; is_str: in rdi = node or 0     out eax
PRIV is_str
    call json_type
    cmp eax, JT_STR
    sete al
    movzx eax, al
    ret

; all_str: an object or array (edx = JT_*) holding only strings?  in rdi = node   out eax
PRIV all_str
    ENTER
    mov rbx, rdi
    mov r12d, edx
    call json_type
    cmp eax, r12d
    jne .no
    mov rdi, rbx
    call json_first
    mov rbx, rax
.next:
    test rbx, rbx
    jz .yes
    cmp byte [rbx + JN.type], JT_STR
    jne .no
    mov rbx, [rbx + JN.next]
    jmp .next
.yes:
    mov eax, 1
    LEAVE
.no:
    xor eax, eax
    LEAVE

%macro SFAIL 1                      ; server "name": why
    LSTR r14, r15, %1
    jmp .fail
%endmacro

; mcf_validate: may this entry be used?
; in  rdi, rsi = name, rdx = cfg node, rcx = NUL-terminated scope
; out rax = 0 / -E_MSG
FUNC mcf_validate
    ENTER 64
    mov r12, rdi
    mov r13, rsi
    mov rbx, rdx
    mov [L(0)], rcx
    test r13, r13
    jz .name
    xor ecx, ecx
.chars:
    movzx eax, byte [r12 + rcx]
    cmp al, '_'
    je .cok
    cmp al, '-'
    je .cok
    mov edx, eax
    sub edx, '0'
    cmp edx, 9
    jbe .cok
    or eax, 32
    sub eax, 'a'
    cmp eax, 25
    ja .name
.cok:
    inc rcx
    cmp rcx, r13
    jb .chars
    mov rdi, rbx
    call json_type
    cmp eax, JT_OBJ
    je .obj
    ERRF 'server "%s" must be an object', r12, r13
    jmp .out
.name:
    ERRF 'invalid server name "%s" (use letters, digits, "_" and "-")', r12, r13
    jmp .out
.obj:
    JGET rbx, "exposure"
    test rax, rax
    jz .toolexp
    mov rdi, rax
    call exp_parse
    test eax, eax
    jns .toolexp
    SFAIL `exposure must be one of "codemode", "deferred", "direct", "hidden"`
.toolexp:
    JGET rbx, "toolExposure"
    test rax, rax
    jz .enabled
    mov r14, rax
    mov rdi, rax
    call json_type
    cmp eax, JT_OBJ
    je .te
    SFAIL "toolExposure must map tool names to exposures"
.te:
    mov rdi, r14
    call json_first
    mov r14, rax
.te_next:
    test r14, r14
    jz .enabled
    mov rdi, r14
    call exp_parse
    test eax, eax
    jns .te_ok
    mov r8, [r14 + JN.key]
    mov r9, [r14 + JN.klen]
    ERRF `server "%s": toolExposure "%s" must be one of "codemode", "deferred", "direct", "hidden"`, r12, r13, r8, r9
    jmp .out
.te_ok:
    mov r14, [r14 + JN.next]
    jmp .te_next
.enabled:
    JGET rbx, "enabled"
    test rax, rax
    jz .desc
    cmp byte [rax + JN.type], JT_BOOL
    je .desc
    SFAIL "enabled must be a boolean"
.desc:
    JGET rbx, "description"
    test rax, rax
    jz .timeout
    cmp byte [rax + JN.type], JT_STR
    je .timeout
    SFAIL "description must be a string"
.timeout:
    JGET rbx, "timeout"
    test rax, rax
    jz .type
    mov rdi, rax
    call json_f64
    test eax, eax
    jz .badtime
    xorpd xmm1, xmm1
    comisd xmm0, xmm1
    jbe .badtime
    movq rax, xmm0
    mov rcx, 0x7ff0000000000000
    cmp rax, rcx
    jb .type
.badtime:
    SFAIL "timeout must be a positive number of seconds"
.type:
    JGET rbx, "type"
    mov r14, rax                ; type node or 0
    JIS r14, "sse"
    test eax, eax
    jz .url
    SFAIL "legacy SSE transport is not supported; use the streamable HTTP URL"
.url:
    JGET rbx, "url"
    mov rdi, rax
    call json_str
    test rax, rax
    jz .stdio
    mov [L(8)], rax
    mov [L(16)], rdx
    test r14, r14
    jz .http
    JIS r14, "http"
    test eax, eax
    jnz .http
    JIS r14, "streamable-http"
    test eax, eax
    jz .stdio
.http:
    mov rdi, [L(8)]
    mov rsi, [L(16)]
    call mcf_url_ok
    test eax, eax
    jnz .headers
    SFAIL "url must be an http or https URL"
.headers:
    JGET rbx, "headers"
    test rax, rax
    jz .oauth
    mov rdi, rax
    mov edx, JT_OBJ
    call all_str
    test eax, eax
    jnz .oauth
    SFAIL "headers must map names to strings"
.oauth:
    JGET rbx, "oauth"
    test rax, rax
    jz .auth
    mov rdi, rax
    call oauth_settings
    test rax, rax
    jz .auth
    mov r14, rax
    mov r15, rdx
    jmp .fail
.auth:
    JGET rbx, "auth"
    test rax, rax
    jz .good
    JSTR rax, "provider"
    test rax, rax
    jz .noprov
    test rdx, rdx
    jnz .secure
.noprov:
    SFAIL "auth.provider must be a provider name"
.secure:
    mov rdi, [L(8)]
    mov rsi, [L(16)]
    call mcf_url_secure
    test eax, eax
    jnz .scope
    SFAIL "auth requires an https URL, or http on localhost, 127.0.0.1, or [::1]"
.scope:
    mov rax, [L(0)]
    cmp byte [rax], 'p'
    jne .good
    SFAIL "auth is only allowed in the global mcp.json"
.stdio:
    JGET rbx, "command"
    mov rdi, rax
    call is_str
    test eax, eax
    jz .neither
    test r14, r14
    jz .cwd
    JIS r14, "stdio"
    test eax, eax
    jz .neither
.cwd:
    JGET rbx, "cwd"
    test rax, rax
    jz .args
    cmp byte [rax + JN.type], JT_STR
    je .args
    SFAIL "cwd must be a string"
.args:
    JGET rbx, "args"
    test rax, rax
    jz .env
    mov rdi, rax
    mov edx, JT_ARR
    call all_str
    test eax, eax
    jnz .env
    SFAIL "args must be an array of strings"
.env:
    JGET rbx, "env"
    test rax, rax
    jz .good
    mov rdi, rax
    mov edx, JT_OBJ
    call all_str
    test eax, eax
    jnz .good
    SFAIL "env must map names to strings"
.neither:
    ERRF 'server "%s" needs either "command" (stdio) or "url" (streamable HTTP)', r12, r13
    jmp .out
.fail:
    ERRF 'server "%s": %s', r12, r13, r14, r15
    jmp .out
.good:
    xor eax, eax
.out:
    LEAVE

; oauth_settings: oauth_store.rs validate_settings.  in rdi = node
; out rax, rdx = reason, or 0
PRIV oauth_settings
    ENTER 32
    mov rbx, rdi
    call json_type
    cmp eax, JT_OBJ
    je .obj
    LSTR rax, rdx, "oauth must be an object"
    LEAVE
.obj:
    lea r12, [oauth_texts]
.text:
    mov rsi, [r12]
    test rsi, rsi
    jz .port
    mov rdi, rbx
    mov rdx, [r12 + 8]
    call json_get
    test rax, rax
    jz .text_next
    mov rdi, rax
    call json_str
    test rax, rax
    jz .text_bad
    mov rdi, rax
    mov rsi, rdx
    call str_trim_js
    test rdx, rdx
    jnz .text_next
.text_bad:
    mov rax, [r12 + 16]
    mov rdx, [r12 + 24]
    LEAVE
.text_next:
    add r12, 32
    jmp .text
.port:
    JGET rbx, "callbackPort"
    xor r13d, r13d              ; port, 0 = unset
    test rax, rax
    jz .url
    mov rdi, rax
    call json_i64
    test edx, edx
    jz .badport
    cmp rax, 1
    jl .badport
    cmp rax, 65535
    jg .badport
    mov r13, rax
.url:
    JSTR rbx, "callbackUrl"
    test rax, rax
    jz .meta
    mov r14, rax
    mov r15, rdx
    ; http://<loopback>[:port]/path without user, query or fragment
    mov rdi, rax
    mov rsi, rdx
    call mcf_url_ok
    test eax, eax
    jz .badurl
    mov rdi, r14
    mov rsi, r15
    call url_split
    cmp rax, 4
    jne .badurl
    cmp r8, rdx
    jne .badurl
    mov [L(0)], r8
    mov [L(8)], rcx
    mov rdi, r14
    mov rsi, r15
    call mcf_url_secure
    test eax, eax
    jz .badurl
    mov rdi, r14
    mov rsi, r15
    mov dl, '?'
    call str_find_byte
    test rax, rax
    jns .badurl
    mov rdi, r14
    mov rsi, r15
    mov dl, '#'
    call str_find_byte
    test rax, rax
    jns .badurl
    mov rax, [L(0)]
    lea rdi, [r14 + rax]
    mov rsi, [L(8)]
    sub rsi, rax
    call port_of
    test r13, r13
    jz .meta
    cmp rdx, -1
    jne .have_port
    mov rdx, 80
.have_port:
    cmp rdx, r13
    je .meta
    LSTR rax, rdx, "oauth.callbackPort must match the port in oauth.callbackUrl"
    LEAVE
.meta:
    JSTR rbx, "authServerMetadataUrl"
    test rax, rax
    jz .good
    mov r14, rax
    mov r15, rdx
    mov rdi, rax
    mov rsi, rdx
    call mcf_url_secure
    test eax, eax
    jnz .good
    LSTR rax, rdx, "oauth.authServerMetadataUrl must be an https URL, or http on localhost, 127.0.0.1, or [::1]"
    LEAVE
.badurl:
    LSTR rax, rdx, "oauth.callbackUrl must be an http URL on localhost, 127.0.0.1, or [::1] without a query or fragment"
    LEAVE
.badport:
    LSTR rax, rdx, "oauth.callbackPort must be a port number"
    LEAVE
.good:
    xor eax, eax
    LEAVE

section .rodata
%macro OTEXT 1
    [section .rodata.own]
%%k: db %1
%%ke:
%%m: db "oauth.", %1, " must be a non-empty string"
%%me:
    __SECT__
    dq %%k, %%ke - %%k, %%m, %%me - %%m
%endmacro
align 8
oauth_texts:
    OTEXT "clientId"
    OTEXT "clientSecret"
    OTEXT "clientName"
    OTEXT "scope"
    dq 0
section .text

; mcf_same_tools_name: would two server names give the same tool names ("-" is "_")?
; in  rdi, rsi = a, rdx, rcx = b       out eax
FUNC mcf_same_tools_name
    cmp rsi, rcx
    jne .no
    xor ecx, ecx
.next:
    cmp rcx, rsi
    jae .yes
    mov al, [rdi + rcx]
    mov r8b, [rdx + rcx]
    cmp al, '-'
    jne .a
    mov al, '_'
.a:
    cmp r8b, '-'
    jne .b
    mov r8b, '_'
.b:
    cmp al, r8b
    jne .no
    inc rcx
    jmp .next
.yes:
    mov eax, 1
    ret
.no:
    xor eax, eax
    ret

; push_error: add "<source>: <text>" to the errors.  in rdi = ARENA*, rsi = BUF* of STR,
; rdx, rcx = source, r8, r9 = text (source may be 0 length)
PRIV push_error
    ENTER BUF_size + 8
    mov rbx, rdi
    mov r12, rsi
    mov r13, r8
    mov r14, r9
    xor eax, eax
    mov [L(0)], rax
    mov [L(8)], rax
    mov [L(16)], rax
    test rcx, rcx
    jz .text
    lea rdi, [L(0)]
    mov rsi, rdx
    mov rdx, rcx
    call buf_append
    lea rdi, [L(0)]
    LSTR rsi, rdx, ": "
    call buf_append
.text:
    lea rdi, [L(0)]
    mov rsi, r13
    mov rdx, r14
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

; mcf_load: read <dir>/mcp.json into the list of servers; a later file replaces a server of
; the same name.
; in  rdi = ARENA*, rsi, rdx = dir, rcx = NUL-terminated scope, r8 = BUF* of SRV*, r9 =
;     BUF* of STR for errors
FUNC mcf_load
    ENTER 128
    mov rbx, rdi
    mov [L(0)], rcx
    mov [L(8)], r8
    mov [L(16)], r9
    mov rcx, rsi
    mov r8, rdx
    LSTR rsi, rdx, "mcp.json"
    xchg rcx, rsi
    xchg r8, rdx
    ; path_join(arena, dir, "mcp.json")
    mov rdi, rbx
    call path_join
    mov [L(24)], rax            ; source path
    mov [L(32)], rdx
    mov rdi, rbx
    mov rsi, rax
    call sutil_json_file
    cmp rax, -ENOENT
    je .out
    test rax, rax
    jns .parsed
    mov rdi, rax
    call err_text
    mov r8, rax
    mov r9, rdx
    mov rdi, rbx
    mov rsi, [L(16)]
    mov rdx, [L(24)]
    mov rcx, [L(32)]
    call push_error
    jmp .out
.parsed:
    mov r12, rax                ; document
    mov rdi, rax
    call json_type
    cmp eax, JT_OBJ
    jne .shape
    JGET r12, "mcpServers"
    mov r13, rax
    test rax, rax
    jz .auto
    cmp byte [rax + JN.type], JT_OBJ
    jne .shape
.auto:
    JGET r12, "autoEnableCodemode"
    test rax, rax
    jz .servers
    cmp byte [rax + JN.type], JT_BOOL
    je .servers
    LSTR r8, r9, "autoEnableCodemode must be a boolean"
    mov rdi, rbx
    mov rsi, [L(16)]
    mov rdx, [L(24)]
    mov rcx, [L(32)]
    call push_error
.servers:
    mov rdi, r13
    call json_first
    mov r13, rax
.next:
    test r13, r13
    jz .out
    mov rdi, [r13 + JN.key]
    mov rsi, [r13 + JN.klen]
    mov rdx, r13
    mov rcx, [L(0)]
    call mcf_validate
    test rax, rax
    jns .valid
    mov rdi, rax
    call err_text
    mov r8, rax
    mov r9, rdx
    mov rdi, rbx
    mov rsi, [L(16)]
    mov rdx, [L(24)]
    mov rcx, [L(32)]
    call push_error
    jmp .skip
.valid:
    ; is there one with the same tool names?
    mov r14, [L(8)]
    xor r15d, r15d
.find:
    cmp r15, [r14 + BUF.len]
    jae .new
    mov rax, [r14 + BUF.ptr]
    mov r12, [rax + r15]
    mov rdi, [r12 + SRV.name]
    mov rsi, [r12 + SRV.name + 8]
    mov rdx, [r13 + JN.key]
    mov rcx, [r13 + JN.klen]
    call mcf_same_tools_name
    test eax, eax
    jnz .same
    add r15, 8
    jmp .find
.same:
    mov rdi, [r12 + SRV.name]
    mov rsi, [r12 + SRV.name + 8]
    mov rdx, [r13 + JN.key]
    mov rcx, [r13 + JN.klen]
    call str_eq
    test eax, eax
    jnz .fill
    xor eax, eax
    mov [L(40)], rax
    mov [L(48)], rax
    mov [L(56)], rax
    mov r14, [r13 + JN.key]
    mov r15, [r13 + JN.klen]
    lea rdi, [L(40)]
    BFMT rdi, 'server "%s" conflicts with "%s"', r14, r15, qword [r12 + SRV.name], qword [r12 + SRV.name + 8]
    mov rdi, rbx
    mov rsi, [L(16)]
    mov rdx, [L(24)]
    mov rcx, [L(32)]
    mov r8, [L(40)]
    mov r9, [L(48)]
    call push_error
    lea rdi, [L(40)]
    call buf_free
    jmp .skip
.new:
    mov rdi, rbx
    mov esi, SRV_size
    call arena_zalloc
    mov r12, rax
    mov rdi, rbx
    mov esi, 16
    call arena_zalloc
    mov [r12 + SRV.arena], rax
    mov [L(64)], r12
    mov rdi, [L(8)]
    lea rsi, [L(64)]
    mov edx, 8
    call buf_append
.fill:
    mov rax, [r13 + JN.key]
    mov [r12 + SRV.name], rax
    mov rax, [r13 + JN.klen]
    mov [r12 + SRV.name + 8], rax
    mov [r12 + SRV.cfg], r13
    mov rax, [L(0)]
    mov [r12 + SRV.scope], rax
    mov rax, [L(24)]
    mov [r12 + SRV.source], rax
    mov rax, [L(32)]
    mov [r12 + SRV.source + 8], rax
.skip:
    mov r13, [r13 + JN.next]
    jmp .next
.shape:
    LSTR r8, r9, 'expected an object with an "mcpServers" object'
    mov rdi, rbx
    mov rsi, [L(16)]
    mov rdx, [L(24)]
    mov rcx, [L(32)]
    call push_error
.out:
    LEAVE

; mcf_project_dir: <cwd>/.pi.  in rdi = ARENA*, rsi, rdx = cwd      out rax, rdx
FUNC mcf_project_dir
    mov rcx, rsi
    mov r8, rdx
    mov rsi, rcx
    mov rdx, r8
    LSTR rcx, r8, ".pi"
    jmp path_join

; mcf_trusted: has the folder a saved "trusted" decision?  in rdi = ARENA*, rsi, rdx = cwd
; out eax = 1 trusted, 0 not; -E_MSG when the trust list is bad
FUNC mcf_trusted
    ENTER 32
    mov rbx, rdi
    call path_canonical
    test rax, rax
    js .no
    mov r12, rax
    mov r13, rdx
    call env_agent_dir
    test rax, rax
    js .out
    mov rcx, rax
    mov r8, rdx
    mov rsi, rcx
    mov rdx, r8
    mov rdi, rbx
    LSTR rcx, r8, "trust.json"
    call path_join
    mov rsi, rax
    mov rdi, rbx
    call sutil_json_file
    cmp rax, -ENOENT
    je .no
    test rax, rax
    js .bad
    mov rdi, rax
    mov rsi, r12
    mov rdx, r13
    call scfg_saved_trust
    test rax, rax
    js .out
    cmp rax, 1
    sete al
    movzx eax, al
    jmp .out
.bad:
    ERRF "trust.json is not a valid trust list; fix or delete it"
    jmp .out
.no:
    xor eax, eax
.out:
    LEAVE
