; Token refresh under the lock of auth.json (../src/extensions/oauth.rs and the refresh of each
; ../src/*_oauth.rs). Claude subscriptions have no sign-in here.
%include "inc/typo.inc"
%include "src/signin.inc"
API provider_config

struc SGR                           ; context of the locked update
    .p      resb STR_size
    .arena  resq 1                  ; for the record given back
    .trigger resq 1                 ; ms of validity still needed
    .result resq 1
endstruc

section .rodata
align 8
; provider, refresh function (rdi = stored record, out rax = new record or -E_MSG)
refreshers:
%macro REFRESHER 2
    [section .rodata.own]
%%s: db %1
%%e:
    __SECT__
    dq %%s, %%e - %%s, %2
%endmacro
    REFRESHER "xai", r_xai
    REFRESHER "kimi-coding", r_kimi
    REFRESHER "meta", r_meta
    REFRESHER "openai", r_chatgpt
    REFRESHER "openai-codex", r_codex
    REFRESHER "github-copilot", r_copilot
    REFRESHER "openrouter", r_same
    dq 0

form_type:  db "Content-Type: application/x-www-form-urlencoded", 0
form_headers: dq form_type, 0

section .bss
alignb 8
form:       resb BUF_size
line:       resb BUF_size

section .text

; signin_refresh: see src/hooks.inc.  in rdi, rsi = provider, rdx = record, rcx = ARENA*
; out rax = a record that is still valid; -E_MSG
FUNC signin_refresh
    ENTER
    mov r8d, 300000
    xor r9d, r9d
    call sg_ensure
    LEAVE

; sg_ensure: a record that stays valid for a while, refreshed when it does not.
; in  rdi, rsi = provider, rdx = record, rcx = ARENA*, r8 = ms needed, r9 = 1: it must hold
;     that long, or the answer is an error
FUNC sg_ensure
    ENTER SGR_size + 16
    mov [L(SGR.p)], rdi
    mov [L(SGR.p + 8)], rsi
    mov [L(SGR.arena)], rcx
    mov [L(SGR.trigger)], r8
    mov [L(SGR_size)], r9
    mov rbx, rdx
    mov rdi, rdx
    mov rsi, r8
    call sg_expiring
    test eax, eax
    mov rax, rbx
    jz .out
    LSTR rdi, rsi, "auth.json"
    lea rdx, [locked]
    lea rcx, [L(0)]
    call scfg_update_json
    test rax, rax
    js .failed
    mov rax, [L(SGR.result)]
    cmp qword [L(SGR_size)], 0
    je .out
    mov rbx, rax
    mov rdi, rax
    mov rsi, [L(SGR.trigger)]
    call sg_expiring
    test eax, eax
    mov rax, rbx
    jz .out
    ERRF "OAuth refresh returned a token that expires too soon for %s", qword [L(SGR.p)], qword [L(SGR.p + 8)]
    jmp .out
.failed:
    ; a refresh the server turned down will not succeed until the next sign-in
    mov rdi, rax
    call err_text
    mov rbx, rax
    mov r12, rdx
    lea rdi, [sg_arena]
    mov rsi, rbx
    mov rdx, r12
    call arena_dup
    mov rbx, rax
    lea r13, [refusals]
.sign:
    cmp qword [r13], 0
    je .fail
    mov rdi, [r13]
    call str_len
    mov rcx, rax
    mov rdx, [r13]
    mov rdi, rbx
    mov rsi, r12
    cmp r13, refusals + 16
    jb .prefix
    call str_find
    test rax, rax
    jns .refused
    jmp .next
.prefix:
    call str_starts
    test eax, eax
    jnz .refused
.next:
    add r13, 8
    jmp .sign
.refused:
    mov rdi, rbx
    mov rsi, r12
    LSTR rdx, rcx, "/login"
    call str_find
    test rax, rax
    jns .fail
.dot:
    cmp byte [rbx + r12 - 1], '.'
    jne .hint
    dec r12
    jnz .dot
.hint:
    ERRF "%s. Run /login %s to sign in again.", rbx, r12, qword [L(SGR.p)], qword [L(SGR.p + 8)]
    jmp .out
.fail:
    ERRF "%s", rbx, r12
.out:
    LEAVE
section .rodata
align 8
refusals:   dq s401, s403, p400, p401, p403, q400, q401, q403, sgrant, 0
s401: db "401 ", 0
s403: db "403 ", 0
p400: db "(400)", 0
p401: db "(401)", 0
p403: db "(403)", 0
q400: db "status 400", 0
q401: db "status 401", 0
q403: db "status 403", 0
sgrant: db "invalid_grant", 0
section .text

; locked: the change of auth.json, with the refresh inside its lock.
; in  rdi = the file's object, rsi = its ARENA*, rdx = SGR*    out as scfg_update_json
PRIV locked
    ENTER 16
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    mov rsi, [rdx + SGR.p]
    mov rdx, [rdx + SGR.p + 8]
    call json_get
    mov r14, rax
    mov rdi, rax
    mov rsi, [r13 + SGR.trigger]
    call sg_expiring
    test eax, eax
    jz .keep
    mov rdi, [r13 + SGR.p]
    mov rsi, [r13 + SGR.p + 8]
    mov rdx, r14
    call sg_refresh_record
    test rax, rax
    js .out
    mov r15, rax
    mov rdi, r12
    mov rsi, rax
    call json_clone
    mov r8, rax
    mov rdi, r12
    mov rsi, rbx
    mov rdx, [r13 + SGR.p]
    mov rcx, [r13 + SGR.p + 8]
    call json_set
    mov rdi, [r13 + SGR.arena]
    mov rsi, r15
    call json_clone
    mov [r13 + SGR.result], rax
    xor eax, eax
    jmp .out
.keep:
    mov rdi, [r13 + SGR.arena]
    mov rsi, r14
    call json_clone
    mov [r13 + SGR.result], rax
    mov eax, 1
.out:
    LEAVE

; sg_refresh_record: one refresh grant.  in rdi, rsi = provider, rdx = stored record
; out rax = new record; -E_MSG
FUNC sg_refresh_record
    ENTER
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    call sg_gateway
    test rax, rax
    jz .table
    mov rdi, r13
    mov rsi, rax
    call r_radius
    jmp .out
.table:
    lea r14, [refreshers]
.row:
    cmp qword [r14], 0
    je .unknown
    mov rdi, [r14]
    mov rsi, [r14 + 8]
    mov rdx, rbx
    mov rcx, r12
    call str_eq
    test eax, eax
    jnz .found
    add r14, 24
    jmp .row
.found:
    mov rdi, r13
    call [r14 + 16]
    jmp .out
.unknown:
    ERRF "OAuth extension host exited"
.out:
    LEAVE

; sg_gateway: the Radius gateway of a provider, without "/v1" and trailing slashes.
; in  rdi, rsi = provider      out rax = NUL-terminated URL or 0
FUNC sg_gateway
    ENTER
    mov rbx, rdi
    mov r12, rsi
    call provider_config
    mov r13, rax
    JGET r13, "oauth"
    mov rdi, rax
    LSTR rsi, rdx, "radius"
    call json_is
    test eax, eax
    jz .builtin
    JSTR r13, "baseUrl"
    test rax, rax
    jz .builtin
    mov r14, rax
    mov r15, rdx
.slash:
    test r15, r15
    jz .take
    cmp byte [r14 + r15 - 1], '/'
    jne .v1
    dec r15
    jmp .slash
.v1:
    cmp r15, 3
    jb .take
    cmp word [r14 + r15 - 3], "/v"
    jne .take
    cmp byte [r14 + r15 - 1], '1'
    jne .take
    sub r15, 3
.take:
    mov rsi, r14
    mov rdx, r15
    call sg_copy
    jmp .out
.builtin:
    STREQ rbx, r12, "radius"
    jz .none
    ZSTR rax, "https://radius.pi.dev"
    jmp .out
.none:
    xor eax, eax
.out:
    LEAVE

; sg_supported: a provider whose sign-in Typo can renew.  in rdi, rsi     out eax
FUNC sg_supported
    ENTER
    mov rbx, rdi
    mov r12, rsi
    lea r13, [supported]
.next:
    cmp qword [r13], 0
    je .gateway
    mov rdi, rbx
    mov rsi, r12
    mov rdx, [r13]
    call sg_is
    test eax, eax
    jnz .out
    add r13, 8
    jmp .next
.gateway:
    mov rdi, rbx
    mov rsi, r12
    call sg_gateway
    test rax, rax
    setnz al
    movzx eax, al
.out:
    LEAVE
section .rodata
align 8
supported:  dq p1, p2, p3, p4, p5, p6, p7, p8, 0
p1: db "free-pi", 0
p2: db "openai", 0
p3: db "openai-codex", 0
p4: db "kimi-coding", 0
p5: db "meta", 0
p6: db "xai", 0
p7: db "github-copilot", 0
p8: db "openrouter", 0
section .text

; sg_expiring: does the record lapse within a while?  in rdi = record or 0, rsi = ms
; out eax = 1; "expires" is read as JavaScript's Number() reads it
FUNC sg_expiring
    ENTER 16
    mov r12, 1 << 62                ; adding to the clock must not wrap
    cmp rsi, r12
    cmovb r12, rsi
    JGET rdi, "expires"
    test rax, rax
    jz .no
    mov rbx, rax
    xorpd xmm0, xmm0
    movzx eax, byte [rax + JN.type]
    cmp eax, JT_NULL
    je .have
    cmp eax, JT_BOOL
    jne .not_bool
    movzx eax, byte [rbx + JN.flag]
    cvtsi2sd xmm0, eax
    jmp .have
.not_bool:
    cmp eax, JT_STR
    jne .number
    mov rdi, [rbx + JN.ptr]
    mov rsi, [rbx + JN.len]
    call str_trim
    test rdx, rdx
    jz .have                        ; Number("") is 0, xmm0 still is
    mov rdi, rax
    mov rsi, rdx
    call str_to_f64
    test eax, eax
    jz .no
    jmp .have
.number:
    mov rdi, rbx
    call json_f64
    test eax, eax
    jz .no
.have:
    movsd [L(0)], xmm0
    call time_now_ms
    add rax, r12
    cvtsi2sd xmm1, rax
    movsd xmm0, [L(0)]
    xor eax, eax
    ucomisd xmm1, xmm0
    jp .out                         ; NaN asks for nothing
    setae al
    jmp .out
.no:
    xor eax, eax
.out:
    LEAVE

r_same:
    mov rax, rdi
    ret

; grant: POST the form built in `form`.  in rdi = URL, rsi = max-time or 0
; out rax = status, rdx = body; -E_MSG
PRIV grant
    ENTER
    mov r8, rsi
    lea rsi, [form_headers]
    mov rdx, [form + BUF.ptr]
    mov rcx, [form + BUF.len]
    call sg_request
    LEAVE

; field_of: a member that must be text.  in rdi = object, rsi = key, rdx = the words before
; the key in the error, rcx = words after it     out rax, rdx; -E_MSG
PRIV field_of
    ENTER
    mov rbx, rsi
    mov r12, rdx
    mov r13, rcx
    call sg_field
    test rax, rax
    jnz .out
    mov rdi, rbx
    call str_len
    mov r14, rax
    mov rdi, r12
    call str_len
    mov r15, rax
    mov rdi, r13
    call str_len
    ERRF "%s%s%s", r12, r15, rbx, r14, r13, rax
.out:
    LEAVE
%macro NEED 4                       ; object, key, words before, words after; jumps to .out
    mov rdi, %1
    ZSTR rsi, %2
    ZSTR rdx, %3
    ZSTR rcx, %4
    call field_of
    JERR .out
%endmacro
%macro FORM 3                       ; key, value ptr, value length
    mov rdx, %2
    mov rcx, %3
    ZSTR rsi, %1
    lea rdi, [form]
    call sg_form
%endmacro
%macro FORMS 2                      ; key, constant value
    ZSTR rdx, %2
    ZSTR rsi, %1
    call form_text
%endmacro

; form_text: in rsi = key, rdx = NUL-terminated value
PRIV form_text
    push rbx
    push r12
    push r13
    mov rbx, rsi
    mov r12, rdx
    mov rdi, rdx
    call str_len
    mov rcx, rax
    mov rdx, r12
    mov rsi, rbx
    lea rdi, [form]
    call sg_form
    pop r13
    pop r12
    pop rbx
    ret

; ---- xAI ----

%define XAI_CLIENT "b1a00492-073a-47ea-816f-4c329264a828"

PRIV r_xai
    ENTER 16
    mov rbx, rdi
    NEED rbx, "refresh", "Invalid xAI OAuth response field: ", ""
    mov r12, rax
    mov r13, rdx
    mov qword [form + BUF.len], 0
    FORMS "grant_type", "refresh_token"
    FORM "refresh_token", r12, r13
    FORMS "client_id", XAI_CLIENT
    ZSTR rdi, "https://auth.x.ai/oauth2/token"
    ZSTR rsi, "30"
    call grant
    JERR .out
    mov r14, rax
    mov r15, rdx
    cmp byte [rdx + JN.type], JT_NULL
    jne .parsed
    ERRF "xAI OAuth returned invalid JSON (HTTP %u)", r14
    jmp .out
.parsed:
    mov rax, r14
    call sg_ok
    jnz .good
    mov rdi, r15
    mov rsi, r14
    LSTR rdx, rcx, "token refresh"
    call sg_xai_failure
    jmp .out
.good:
    mov rdi, r15
    mov rsi, r12
    mov rdx, r13
    call sg_xai_credential
.out:
    LEAVE

; sg_xai_failure: "xAI OAuth <action> failed (HTTP n): error: description"
; in  rdi = body, rsi = status, rdx, rcx = action     out rax = -E_MSG
FUNC sg_xai_failure
    ENTER
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    mov r14, rcx
    mov qword [line + BUF.len], 0
    ZSTR rsi, "error"
    call .part
    ZSTR rsi, "error_description"
    call .part
    ERRF "xAI OAuth %s failed (HTTP %u)%s", r13, r14, r12, qword [line + BUF.ptr], qword [line + BUF.len]
    LEAVE
.part:
    sub rsp, 8
    mov rdi, rbx
    call sg_field
    test rax, rax
    jz .none
    mov r15, rax
    push rdx
    push rdx
    lea rdi, [line]
    LSTR rsi, rdx, ": "
    call buf_append
    pop rdx
    pop rdx
    lea rdi, [line]
    mov rsi, r15
    call buf_append
.none:
    add rsp, 8
    ret

; sg_xai_credential: the record of a token reply.  in rdi = body, rsi, rdx = the refresh
; token so far (0: a reply must bring one)    out rax = record; -E_MSG
FUNC sg_xai_credential
    ENTER 48
    mov rbx, rdi
    mov [L(0)], rsi
    mov [L(8)], rdx
    NEED rbx, "access_token", "Invalid xAI OAuth response field: ", ""
    mov r12, rax
    mov r13, rdx
    cmp qword [L(0)], 0
    je .must
    JGET rbx, "refresh_token"
    test rax, rax
    jz .kept
.must:
    NEED rbx, "refresh_token", "Invalid xAI OAuth response field: ", ""
    mov [L(0)], rax
    mov [L(8)], rdx
.kept:
    mov rax, 0x40AC200000000000     ; 3600.0
    movq xmm0, rax
    movsd [L(16)], xmm0
    JGET rbx, "expires_in"
    test rax, rax
    jz .timed
    mov rdi, rbx
    ZSTR rsi, "expires_in"
    call sg_number
    test eax, eax
    jz .bad
    xorpd xmm1, xmm1
    ucomisd xmm0, xmm1
    jbe .bad
    movsd [L(16)], xmm0
.timed:
    movsd xmm0, [L(16)]
    call sg_millis_plus
    sub rax, 300000
    mov r14, rax
    mov rdi, r12
    mov rsi, r13
    mov rdx, [L(0)]
    mov rcx, [L(8)]
    mov r8, r14
    call sg_tokens
    jmp .out
.bad:
    ERRF "Invalid xAI OAuth response field: expires_in"
.out:
    LEAVE

; sg_tokens: {type, access, refresh, expires}.  in rdi, rsi = access, rdx, rcx = refresh,
; r8 = expires      out rax = record
FUNC sg_tokens
    ENTER 16
    mov r12, rdi
    mov r13, rsi
    mov r14, rdx
    mov r15, rcx
    mov [L(0)], r8
    call sg_record
    mov rbx, rax
    mov rcx, r12
    mov r8, r13
    mov rdi, rax
    LSTR rsi, rdx, "access"
    call sg_set
    mov rcx, r14
    mov r8, r15
    mov rdi, rbx
    LSTR rsi, rdx, "refresh"
    call sg_set
    mov rcx, [L(0)]
    mov rdi, rbx
    LSTR rsi, rdx, "expires"
    call sg_seti
    mov rax, rbx
    LEAVE

; ---- Kimi Code ----

%define KIMI_CLIENT "17e5f671-d194-4dfb-9706-5516cb48c098"

; sg_kimi_url: the endpoint of KIMI_CODE_OAUTH_HOST, KIMI_OAUTH_HOST or auth.kimi.com.
; in  rdi = NUL-terminated path after /api/oauth/   out rax = NUL-terminated URL
FUNC sg_kimi_url
    ENTER 32
    mov rbx, rdi
    LSTR rdi, rsi, "KIMI_CODE_OAUTH_HOST"
    call env_get
    test rax, rax
    jz .second
    test rdx, rdx
    jnz .have
.second:
    LSTR rdi, rsi, "KIMI_OAUTH_HOST"
    call env_get
    test rax, rax
    jz .default
    test rdx, rdx
    jnz .have
.default:
    LSTR rax, rdx, "https://auth.kimi.com"
.have:
    mov r12, rax
    mov r13, rdx
.slash:
    test r13, r13
    jz .build
    cmp byte [r12 + r13 - 1], '/'
    jne .build
    dec r13
    jmp .slash
.build:
    mov rdi, rbx
    call str_len
    mov r14, rax
    mov qword [line + BUF.len], 0
    lea r15, [line]
    BFMT r15, "%s/api/oauth/%s", r12, r13, rbx, r14
    lea rdi, [sg_arena]
    lea rsi, [line]
    call buf_dup
    LEAVE

PRIV r_kimi
    ENTER 32
    mov rbx, rdi
    NEED rbx, "refresh", "Missing Kimi Code ", " token"
    mov r12, rax
    mov r13, rdx
    mov qword [L(0)], 0             ; attempt
.try:
    mov rcx, [L(0)]
    test rcx, rcx
    jz .send
    dec ecx
    mov edi, 1000
    shl edi, cl
    call time_sleep_ms
.send:
    mov qword [form + BUF.len], 0
    FORMS "grant_type", "refresh_token"
    FORM "refresh_token", r12, r13
    FORMS "client_id", KIMI_CLIENT
    ZSTR rdi, "token"
    call sg_kimi_url
    mov rdi, rax
    ZSTR rsi, "30"
    call grant
    test rax, rax
    jns .replied
    cmp qword [L(0)], 3
    jae .out
    jmp .again
.replied:
    mov r14, rax
    mov r15, rdx
    call sg_ok
    jz .refused
    mov rdi, r15
    call sg_kimi_token
    jmp .out
.refused:
    cmp r14, 401
    je .unauthorized
    cmp r14, 403
    je .unauthorized
    mov rdi, r15
    ZSTR rsi, "error"
    call sg_field
    test rax, rax
    jz .status
    STREQ rax, rdx, "invalid_grant"
    jnz .unauthorized
.status:
    cmp qword [L(0)], 3
    jae .failed
    cmp r14, 429
    je .again
    cmp r14, 500
    jae .again
.failed:
    ERRF "Kimi Code token refresh failed with status %u", r14
    jmp .out
.unauthorized:
    ERRF "Kimi Code token refresh unauthorized (status %u)", r14
    jmp .out
.again:
    inc qword [L(0)]
    jmp .try
.out:
    LEAVE

; sg_kimi_token: in rdi = body     out rax = record; -E_MSG
FUNC sg_kimi_token
    ENTER 16
    mov rbx, rdi
    ZSTR rsi, "expires_in"
    call sg_number
    test eax, eax
    jz .bad
    xorpd xmm1, xmm1
    ucomisd xmm0, xmm1
    jbe .bad
    call sg_millis_plus
    mov r14, rax
    NEED rbx, "access_token", "Missing Kimi Code token field", ""
    mov r12, rax
    mov r13, rdx
    NEED rbx, "refresh_token", "Missing Kimi Code token field", ""
    mov rcx, rdx
    mov rdx, rax
    mov rdi, r12
    mov rsi, r13
    mov r8, r14
    call sg_tokens
    jmp .out
.bad:
    ERRF "Invalid Kimi Code token expiry"
.out:
    LEAVE

; ---- Meta ----

PRIV r_meta
    ENTER
    mov rbx, rdi
    NEED rbx, "refresh", "Missing Meta identity token", ""
    mov rdi, rax
    mov rsi, rdx
    call sg_meta_mint
.out:
    LEAVE

; sg_meta_detail: ": " and what the server said.  in rdi = body     out in `line`
FUNC sg_meta_detail
    ENTER
    mov rbx, rdi
    mov qword [line + BUF.len], 0
    lea r12, [detail_keys]
.key:
    mov rsi, [r12]
    test rsi, rsi
    jz .out
    add r12, 8
    mov rdi, rbx
    call sg_field
    test rax, rax
    jz .key
    mov rdi, rax
    mov rsi, rdx
    call str_trim
    test rdx, rdx
    jz .key
    mov r13, rax
    mov r14, rdx
    lea rdi, [line]
    LSTR rsi, rdx, ": "
    call buf_append
    lea rdi, [line]
    mov rsi, r13
    mov rdx, r14
    call buf_append
.out:
    LEAVE
section .rodata
align 8
detail_keys: dq dk1, dk2, dk3, dk4, 0
dk1: db "error_description", 0
dk2: db "detail", 0
dk3: db "message", 0
dk4: db "error", 0
section .text

; sg_meta_mint: a Model API key for a day.  in rdi, rsi = identity token
; out rax = record; -E_MSG
FUNC sg_meta_mint
    ENTER 64
    mov r12, rdi
    mov r13, rsi
    xor ecx, ecx
.control:
    cmp rcx, rsi
    jae .clean
    cmp byte [rdi + rcx], 32
    jb .invalid
    cmp byte [rdi + rcx], 127
    je .invalid
    inc rcx
    jmp .control
.invalid:
    ERRF "Invalid Meta identity token"
    jmp .out
.clean:
    mov qword [line + BUF.len], 0
    lea rbx, [line]
    BFMT rbx, "Authorization: Bearer %s", r12, r13
    lea rdi, [sg_arena]
    lea rsi, [line]
    call buf_dup
    mov [L(0)], rax
    ZSTR rax, "Content-Type: application/json"
    mov [L(8)], rax
    ZSTR rax, "x-api-version: 1.0.0"
    mov [L(16)], rax
    mov qword [L(24)], 0
    ZSTR rdi, "https://api.meta.ai/muse-code/key"
    lea rsi, [L(0)]
    LSTR rdx, rcx, "{}"
    ZSTR r8, "30"
    call sg_request
    JERR .out
    mov r14, rax
    mov r15, rdx
    cmp r14, 401
    je .expired
    cmp r14, 403
    je .expired
    call sg_ok
    jz .failed
    mov rdi, r15
    ZSTR rsi, "api_key"
    call sg_field
    test rax, rax
    jz .nokey
    mov rbx, rax
    mov [L(32)], rdx
    call time_now_ms
    add rax, 86400000
    mov r8, rax
    mov rdi, rbx
    mov rsi, [L(32)]
    mov rdx, r12
    mov rcx, r13
    call sg_tokens
    jmp .out
.expired:
    mov rdi, r15
    call sg_meta_detail
    ERRF "Meta session expired (status %u). Run `/login meta` to sign in again.%s", r14, qword [line + BUF.ptr], qword [line + BUF.len]
    jmp .out
.failed:
    mov rdi, r15
    call sg_meta_detail
    ERRF "Meta API key mint failed with status %u%s", r14, qword [line + BUF.ptr], qword [line + BUF.len]
    jmp .out
.nokey:
    mov rdi, r15
    ZSTR rsi, "action_url"
    call sg_field
    test rax, rax
    jz .plain
    mov rbx, rax
    mov r12, rdx
    mov rdi, rax
    mov rsi, rdx
    LSTR rdx, rcx, "http"
    call str_starts
    test eax, eax
    jz .plain
    ERRF "Meta did not issue an API key. Complete setup at %s", rbx, r12
    jmp .out
.plain:
    ERRF "Meta did not issue an API key."
.out:
    LEAVE

; ---- ChatGPT (provider "openai") ----

; sg_chatgpt_grant: an authorization code or refresh grant with the form so far in `form`.
; in  rdi, rsi = client id, rdx = 1 for a sign-in     out rax = record; -E_MSG
FUNC sg_chatgpt_grant
    ENTER 96
    mov r12, rdi
    mov r13, rsi
    mov [L(0)], rdx
    FORM "client_id", r12, r13
    FORMS "resource", "https://api.openai.com/v1"
    ZSTR rdi, "https://auth.openai.com/api/accounts/oauth/token"
    ZSTR rsi, "60"
    call grant
    JERR .out
    mov r14, rax
    mov rbx, rdx
    call sg_ok
    jnz .good
    ERRF "OpenAI OAuth token request failed (%u)", r14
    jmp .out
.good:
    cmp byte [rbx + JN.type], JT_OBJ
    je .object
    ERRF "OpenAI OAuth token response must be an object"
    jmp .out
.object:
    cmp qword [L(0)], 0
    je .fields
    mov rdi, rbx
    ZSTR rsi, "id_token"
    call sg_field
    test rax, rax
    jnz .fields
    ERRF "OpenAI OAuth token response did not contain an ID token"
    jmp .out
.fields:
%macro OPENAI 3                     ; key, where to keep the text and its length
    NEED rbx, %1, "OpenAI OAuth token response has invalid ", ""
    mov [%2], rax
    mov [%3], rdx
%endmacro
    OPENAI "access_token", L(8), L(16)
    OPENAI "refresh_token", L(24), L(32)
    OPENAI "scope", L(40), L(48)
    mov rdi, rbx
    ZSTR rsi, "expires_in"
    call sg_number
    test eax, eax
    jz .ttl
    xorpd xmm1, xmm1
    ucomisd xmm0, xmm1
    jbe .ttl
    movsd [L(56)], xmm0
    ; the scopes, which must include the one that pays for requests
    lea rdi, [sg_arena]
    call json_new_arr
    mov [L(64)], rax
    mov r14, [L(40)]
    mov r15, [L(48)]
    add r15, r14
    mov qword [L(72)], 0
.scope:
    cmp r14, r15
    jae .scoped
    cmp byte [r14], ' '
    ja .word
    inc r14
    jmp .scope
.word:
    mov rbx, r14
.end:
    inc r14
    cmp r14, r15
    jae .push
    cmp byte [r14], ' '
    ja .end
.push:
    mov rsi, rbx
    mov rdx, r14
    sub rdx, rbx
    STREQ rsi, rdx, "chatgpt.tokens.use.direct"
    jz .other
    mov qword [L(72)], 1
.other:
    mov rsi, rbx
    mov rdx, r14
    sub rdx, rbx
    call sg_copy
    mov rsi, rax
    lea rdi, [sg_arena]
    call json_new_str
    mov rsi, rax
    mov rdi, [L(64)]
    call json_push
    jmp .scope
.scoped:
    cmp qword [L(72)], 0
    jne .granted
    ERRF "OpenAI OAuth grant did not include chatgpt.tokens.use.direct"
    jmp .out
.granted:
    call sg_record
    mov rbx, rax
    mov rcx, [L(8)]
    mov r8, [L(16)]
    mov rdi, rax
    LSTR rsi, rdx, "access"
    call sg_set
    mov rcx, [L(24)]
    mov r8, [L(32)]
    mov rdi, rbx
    LSTR rsi, rdx, "refresh"
    call sg_set
    mov rcx, r12
    mov r8, r13
    mov rdi, rbx
    LSTR rsi, rdx, "clientId"
    call sg_set
    lea rdi, [sg_arena]
    mov rsi, rbx
    LSTR rdx, rcx, "scopes"
    mov r8, [L(64)]
    call json_set
    ; now + ttl * 1000 - 180000, in floating point as the Rust version writes it
    call time_now_ms
    cvtsi2sd xmm0, rax
    movsd xmm1, [L(56)]
    mulsd xmm1, [thousand]
    addsd xmm0, xmm1
    subsd xmm0, [margin]
    lea rdi, [sg_arena]
    mov rsi, rbx
    LSTR rdx, rcx, "expires"
    call json_set_f64
    mov rax, rbx
    jmp .out
.ttl:
    ERRF "OpenAI OAuth token response has invalid expires_in"
.out:
    LEAVE
section .rodata
align 8
thousand:   dq 1000.0
margin:     dq 180000.0
section .text

PRIV r_chatgpt
    ENTER 32
    mov rbx, rdi
    NEED rbx, "clientId", "Stored OpenAI OAuth credential does not contain an issued client ID; reconnect ChatGPT", ""
    mov r12, rax
    mov r13, rdx
    NEED rbx, "refresh", "OpenAI OAuth token response has invalid ", ""
    mov r14, rax
    mov r15, rdx
    mov qword [form + BUF.len], 0
    FORMS "grant_type", "refresh_token"
    FORM "refresh_token", r14, r15
    mov rdi, r12
    mov rsi, r13
    xor edx, edx
    call sg_chatgpt_grant
.out:
    LEAVE

; ---- OpenAI Codex ----

%define CODEX_CLIENT "app_EMoamEEZ73f0CkXaXp7hrann"

; sg_codex_token: the form so far in `form` to OpenAI's token endpoint.
; out rax = record; -E_MSG
FUNC sg_codex_token
    ENTER 48
    FORMS "client_id", CODEX_CLIENT
    ZSTR rdi, "https://auth.openai.com/oauth/token"
    xor esi, esi
    call grant
    JERR .out
    mov r14, rax
    mov rbx, rdx
    call sg_ok
    jnz .good
    ERRF "OpenAI Codex token request failed (%u)", r14
    jmp .out
.good:
    NEED rbx, "access_token", "Missing ", " in OpenAI Codex OAuth response"
    mov r12, rax
    mov r13, rdx
    NEED rbx, "refresh_token", "Missing ", " in OpenAI Codex OAuth response"
    mov r14, rax
    mov r15, rdx
    mov rdi, rbx
    ZSTR rsi, "expires_in"
    call sg_number
    test eax, eax
    jz .ttl
    xorpd xmm1, xmm1
    ucomisd xmm0, xmm1
    jb .ttl
    call sg_millis_plus
    mov [L(0)], rax
    mov rdi, r12
    mov rsi, r13
    call sg_account_id
    test rax, rax
    jz .account
    mov [L(8)], rax
    mov [L(16)], rdx
    mov rdi, r12
    mov rsi, r13
    mov rdx, r14
    mov rcx, r15
    mov r8, [L(0)]
    call sg_tokens
    mov rbx, rax
    mov rdi, rax
    LSTR rsi, rdx, "accountId"
    mov rcx, [L(8)]
    mov r8, [L(16)]
    call sg_set
    mov rax, rbx
    jmp .out
.account:
    ERRF "Failed to extract accountId from token"
    jmp .out
.ttl:
    ERRF "Missing expires_in in OpenAI Codex token response"
.out:
    LEAVE

; sg_account_id: the ChatGPT workspace a token is for.  in rdi, rsi = token
; out rax, rdx; rax = 0 when the token does not say
FUNC sg_account_id
    ENTER
    call sg_jwt
    JGET rax, "https://api.openai.com/auth"
    mov rdi, rax
    ZSTR rsi, "chatgpt_account_id"
    call sg_field
    LEAVE

PRIV r_codex
    ENTER
    mov rbx, rdi
    NEED rbx, "refresh", "Missing ", " in OpenAI Codex OAuth response"
    mov r12, rax
    mov r13, rdx
    mov qword [form + BUF.len], 0
    FORMS "grant_type", "refresh_token"
    FORM "refresh_token", r12, r13
    call sg_codex_token
.out:
    LEAVE

; ---- Radius ----

; sg_radius_url: <gateway>/v1/oauth<path>, https:// when the gateway has no scheme. The
; gateway's own path is replaced, as URL joining does.
; in  rdi = NUL-terminated gateway, rsi = NUL-terminated path   out rax = URL
FUNC sg_radius_url
    ENTER
    mov rbx, rdi
    mov r12, rsi
    call str_len
    mov r13, rax
    mov rdi, rbx
    mov rsi, rax
    LSTR rdx, rcx, "://"
    call str_find
    LSTR r14, r15, "https://"
    xor ecx, ecx                    ; where the authority starts
    test rax, rax
    js .scheme
    xor r15d, r15d
    lea rcx, [rax + 3]
.scheme:
    mov [line + BUF.len], r15       ; reused as scratch for the authority's end
    mov rax, rcx
.authority:
    cmp rax, r13
    jae .cut
    cmp byte [rbx + rax], '/'
    je .cut
    cmp byte [rbx + rax], '?'
    je .cut
    cmp byte [rbx + rax], '#'
    je .cut
    inc rax
    jmp .authority
.cut:
    mov r13, rax
    mov rdi, r12
    call str_len
    push rax
    push rax
    mov qword [line + BUF.len], 0
    lea rdi, [line]
    mov rsi, r14
    mov rdx, r15
    call buf_append
    pop rax
    pop rax
    mov r14, rax
    lea r15, [line]
    BFMT r15, "%s/v1/oauth%s", rbx, r13, r12, r14
    lea rdi, [sg_arena]
    lea rsi, [line]
    call buf_dup
    LEAVE

; sg_radius_credential: in rdi = status, rsi = body   out rax = record; -E_MSG. No field of a
; token reply is required.
FUNC sg_radius_credential
    ENTER 16
    mov r14, rdi
    mov rbx, rsi
    mov rax, rdi
    call sg_ok
    jnz .good
    mov rdi, rbx
    mov rsi, r14
    call sg_radius_failure
    jmp .out
.good:
    cmp byte [rbx + JN.type], JT_NULL
    jne .object
    ERRF "Invalid Radius OAuth response"
    jmp .out
.object:
    call sg_record
    mov r12, rax
    mov rdi, rbx
    ZSTR rsi, "expires_in"
    call sg_number
    test eax, eax
    jnz .lifetime
    mov rax, 0x7ff8000000000000
    movq xmm0, rax
.lifetime:
    movsd [L(0)], xmm0
    call time_now_ms
    cvtsi2sd xmm1, rax
    movsd xmm0, [L(0)]
    mulsd xmm0, [thousand]
    addsd xmm0, xmm1
    subsd xmm0, [minute]
    lea rdi, [sg_arena]
    mov rsi, r12
    LSTR rdx, rcx, "expires"
    call json_set_f64
    lea r13, [copies]
.copy:
    cmp qword [r13], 0
    je .done
    mov rdi, [r13]
    call str_len
    mov rdx, rax
    mov rsi, [r13]
    mov rdi, rbx
    call json_get
    test rax, rax
    jz .next
    mov rsi, rax
    lea rdi, [sg_arena]
    call json_clone
    mov r14, rax
    mov rdi, [r13 + 8]
    call str_len
    mov rcx, rax
    mov rdx, [r13 + 8]
    lea rdi, [sg_arena]
    mov rsi, r12
    mov r8, r14
    call json_set
.next:
    add r13, 16
    jmp .copy
.done:
    mov rax, r12
.out:
    LEAVE
section .rodata
align 8
minute:     dq 60000.0
copies:     dq c1, c2, c3, c4, c5, c5, 0
c1: db "access_token", 0
c2: db "access", 0
c3: db "refresh_token", 0
c4: db "refresh", 0
c5: db "scope", 0
section .text

; sg_radius_failure: in rdi = body, rsi = status      out rax = -E_MSG
FUNC sg_radius_failure
    ENTER
    mov rbx, rdi
    mov r12, rsi
    ZSTR rsi, "error_description"
    call sg_field
    test rax, rax
    jnz .said
    mov rdi, rbx
    ZSTR rsi, "error"
    call sg_field
    test rax, rax
    jnz .said
    xor edx, edx
.said:
    mov r13, rax
    mov r14, rdx
    ERRF "Radius OAuth request failed (%u) %s", r12, r13, r14
    LEAVE

; r_radius: in rdi = stored record, rsi = gateway
PRIV r_radius
    ENTER 16
    mov rbx, rdi
    mov r14, rsi
    ZSTR rsi, "refresh"
    call sg_field
    mov r12, rax
    mov r13, rdx
    test rax, rax
    jnz .have
    JGET rbx, "refresh"
    test rax, rax
    jnz .empty
    LSTR r12, r13, "undefined"
    jmp .have
.empty:
    xor r13d, r13d
.have:
    mov qword [form + BUF.len], 0
    FORMS "grant_type", "refresh_token"
    FORMS "client_id", "pi-gateway"
    FORM "refresh_token", r12, r13
    mov rdi, r14
    ZSTR rsi, "/token"
    call sg_radius_url
    mov rdi, rax
    xor esi, esi
    call grant
    JERR .out
    mov rdi, rax
    mov rsi, rdx
    call sg_radius_credential
.out:
    LEAVE

; ---- GitHub Copilot ----

%define INDIVIDUAL "https://api.individual.githubcopilot.com"

; sg_domain: the host of what the user typed, lowercase.  in rdi, rsi = text
; out rax, rdx; rax = 0 when there is none
FUNC sg_domain
    ENTER
    call str_trim
    mov rbx, rax
    mov r12, rdx
    mov rdi, rax
    mov rsi, rdx
    LSTR rdx, rcx, "://"
    call str_find
    test rax, rax
    js .host
    lea rbx, [rbx + rax + 3]
    sub r12, rax
    sub r12, 3
.host:
    xor r13d, r13d                  ; length of the authority
.end:
    cmp r13, r12
    jae .cut
    movzx eax, byte [rbx + r13]
    cmp al, '/'
    je .cut
    cmp al, '?'
    je .cut
    cmp al, '#'
    je .cut
    cmp al, '@'
    jne .step
    lea rbx, [rbx + r13 + 1]        ; user information is no part of the host
    sub r12, r13
    dec r12
    jmp .host
.step:
    cmp al, ' '
    jbe .none
    inc r13
    jmp .end
.cut:
    mov rdi, rbx
    mov rsi, r13
    mov dl, ':'
    call str_find_byte
    test rax, rax
    js .port
    mov r13, rax
.port:
    test r13, r13
    jz .none
    mov qword [line + BUF.len], 0
    lea rdi, [line]
    mov rsi, rbx
    mov rdx, r13
    call str_lower
    lea rdi, [sg_arena]
    lea rsi, [line]
    call buf_dup
    jmp .out
.none:
    xor eax, eax
.out:
    LEAVE

; sg_copilot_base: the API of an access token.  in rdi, rsi = token, rdx, rcx = enterprise
; domain or 0       out rax, rdx = base URL
FUNC sg_copilot_base
    ENTER 16
    mov r14, rdx
    mov r15, rcx
    mov rbx, rdi
    mov r12, rsi
    LSTR rdx, rcx, "proxy-ep="
    call str_find
    test rax, rax
    js .enterprise
    lea rbx, [rbx + rax + 9]
    sub r12, rax
    sub r12, 9
    mov rdi, rbx
    mov rsi, r12
    mov dl, ';'
    call str_find_byte
    test rax, rax
    js .whole
    mov r12, rax
.whole:
    test r12, r12
    jz .enterprise
    mov qword [line + BUF.len], 0
    lea r13, [line]
    mov rdi, rbx
    mov rsi, r12
    LSTR rdx, rcx, "proxy."
    call str_starts
    test eax, eax
    jz .plain
    add rbx, 6
    sub r12, 6
    BFMT r13, "https://api.%s", rbx, r12
    jmp .built
.plain:
    BFMT r13, "https://%s", rbx, r12
    jmp .built
.enterprise:
    test r14, r14
    jz .individual
    mov qword [line + BUF.len], 0
    lea r13, [line]
    BFMT r13, "https://copilot-api.%s", r14, r15
.built:
    lea rdi, [sg_arena]
    lea rsi, [line]
    call buf_dup
    jmp .out
.individual:
    LSTR rax, rdx, INDIVIDUAL
.out:
    LEAVE

; sg_copilot: one request to GitHub or Copilot, with the reply's status line.
; in  rdi = NUL-terminated URL, rsi = token, rdx = its length (0: none), rcx = list of
;     further headers ended by 0, r8, r9 = body (r9 = -1: GET)
; out rax = body node of a 2xx reply; -E_MSG "<status> <reason>: <words>"
FUNC sg_copilot
    ENTER 64
    mov r12, rdi
    mov r13, rsi
    mov r14, rdx
    mov r15, rcx
    mov [L(0)], r8
    mov [L(8)], r9
    mov qword [form + BUF.len], 0
    lea rbx, [form]
    mov rdi, r12
    call str_len
    mov rcx, rax
    mov rdx, r12
    ZSTR rsi, "url"
    mov rdi, rbx
    call sg_line
    mov rdi, rbx
    LSTR rsi, rdx, {"include", 10, "suppress-connect-headers", 10, "max-time = 30", 10}
    call buf_append
    ZSTR rax, "User-Agent: GitHubCopilotChat/0.35.0"
    call .header
    test r14, r14
    jz .more
    mov qword [line + BUF.len], 0
    lea r12, [line]
    BFMT r12, "Authorization: Bearer %s", r13, r14
    mov rcx, [line + BUF.len]
    mov rdx, [line + BUF.ptr]
    ZSTR rsi, "header"
    mov rdi, rbx
    call sg_line
.more:
    cmp qword [r15], 0
    je .body
    mov rax, [r15]
    call .header
    add r15, 8
    jmp .more
.body:
    cmp qword [L(8)], -1
    je .send
    mov rdi, rbx
    ZSTR rsi, "data-binary"
    mov rdx, [L(0)]
    mov rcx, [L(8)]
    call sg_line
.send:
    mov rdi, rbx
    call sg_post
    JERR .out
    mov r12, rax                    ; status
    mov r13, rdx                    ; headers and body
    mov r14, rcx
    mov rdi, rdx
    mov rsi, rcx
    LSTR rdx, rcx, {13, 10, 13, 10}
    call str_find
    mov r15, r13                    ; body
    mov [L(16)], r14
    xor ecx, ecx
    mov [L(24)], rcx                ; reason
    mov [L(32)], rcx
    test rax, rax
    js .split
    lea r15, [r13 + rax + 4]
    mov rcx, r14
    sub rcx, rax
    sub rcx, 4
    mov [L(16)], rcx
    ; the reason: what follows the status on the first line
    mov rdi, r13
    mov rsi, rax
    add rsi, 2
    mov dl, 13
    call str_find_byte
    mov r14, rax
    xor ecx, ecx
    xor edx, edx                    ; spaces seen
.reason:
    cmp rcx, r14
    jae .split
    cmp byte [r13 + rcx], ' '
    lea rcx, [rcx + 1]
    jne .reason
    inc edx
    cmp edx, 2
    jne .reason
    lea rax, [r13 + rcx]
    mov [L(24)], rax
    mov rax, r14
    sub rax, rcx
    mov [L(32)], rax
.split:
    mov rdi, r15
    mov rsi, [L(16)]
    call sg_reply
    mov rbx, rdx
    mov rax, r12
    call sg_ok
    jz .refused
    mov rax, rbx
    cmp byte [rbx + JN.type], JT_NULL
    jne .out
    ERRF "The server did not answer like GitHub. Check the company address, then run /login again."
    jmp .out
.refused:
    lea r14, [said_keys]
.said:
    mov rsi, [r14]
    test rsi, rsi
    jz .raw
    add r14, 8
    mov rdi, rbx
    call sg_field
    test rax, rax
    jz .said
    mov r13, rax
    mov r14, rdx
    jmp .brief
.raw:
    mov rdi, r15
    mov rsi, [L(16)]
    call str_trim
    mov r13, rax
    mov r14, rdx
    test rdx, rdx
    jz .brief
    cmp byte [rax], '<'             ; a web page says nothing here
    jne .brief
    xor r14d, r14d
.brief:
    mov rdi, r13
    mov rsi, r14
    call sg_brief
    ERRF "%u %s: %s", r12, qword [L(24)], qword [L(32)], rax, rdx
.out:
    LEAVE
.header:                            ; rax = NUL-terminated header
    push rax
    push rax
    sub rsp, 8
    mov rdi, rax
    call str_len
    add rsp, 8
    mov rcx, rax
    pop rdx
    pop rdx
    ZSTR rsi, "header"
    mov rdi, rbx
    jmp sg_line
section .rodata
align 8
said_keys:  dq dk1, dk3, dk4, 0
section .text

; sg_brief: the start of a server's words on one line, 200 characters at most.
; in  rdi, rsi = text       out rax, rdx
FUNC sg_brief
    ENTER
    mov rbx, rdi
    mov r12, rsi
    xor r13d, r13d                  ; bytes taken
    xor r14d, r14d                  ; characters
    mov qword [line + BUF.len], 0
.next:
    cmp r13, r12
    jae .done
    movzx eax, byte [rbx + r13]
    mov ecx, eax
    and ecx, 0xc0
    cmp ecx, 0x80
    je .take
    cmp r14d, 200
    je .cut
    inc r14d
.take:
    cmp al, 32
    jb .space
    cmp al, 127
    jne .put
.space:
    mov al, ' '
.put:
    lea rdi, [line]
    mov esi, eax
    call buf_byte
    inc r13
    jmp .next
.cut:
    lea rdi, [line]
    LSTR rsi, rdx, "…"
    call buf_append
.done:
    lea rdi, [sg_arena]
    lea rsi, [line]
    call buf_dup
    LEAVE

; sg_copilot_exchange: the Copilot token of a GitHub token.
; in  rdi, rsi = GitHub token, rdx, rcx = enterprise domain or 0    out rax = record; -E_MSG
FUNC sg_copilot_exchange
    ENTER 64
    mov r12, rdi
    mov r13, rsi
    mov r14, rdx
    mov r15, rcx
    test rdx, rdx
    jnz .named
    LSTR rdx, rcx, "github.com"
.named:
    push rcx
    push rdx
    mov qword [line + BUF.len], 0
    lea rbx, [line]
    pop rax
    pop rcx
    mov [L(16)], rax
    mov [L(24)], rcx
    BFMT rbx, "https://api.%s/copilot_internal/v2/token", qword [L(16)], qword [L(24)]
    lea rdi, [sg_arena]
    lea rsi, [line]
    call buf_dup
    mov rdi, rax
    mov rsi, r12
    mov rdx, r13
    lea rcx, [editor_headers]
    mov r9, -1
    call sg_copilot
    JERR .out
    mov rbx, rax
    mov rdi, rax
    ZSTR rsi, "token"
    call sg_field
    test rax, rax
    jz .bad
    mov [L(0)], rax
    mov [L(8)], rdx
    mov rdi, rbx
    ZSTR rsi, "expires_at"
    call sg_number
    test eax, eax
    jz .bad
    mulsd xmm0, [thousand]
    subsd xmm0, [five_minutes]
    movsd [L(16)], xmm0
    mov rdi, [L(0)]
    mov rsi, [L(8)]
    mov rdx, r12
    mov rcx, r13
    xor r8d, r8d
    call sg_tokens
    mov rbx, rax
    lea rdi, [sg_arena]
    mov rsi, rax
    LSTR rdx, rcx, "expires"
    movsd xmm0, [L(16)]
    call json_set_f64
    test r14, r14
    jz .done
    mov rdi, rbx
    LSTR rsi, rdx, "enterpriseUrl"
    mov rcx, r14
    mov r8, r15
    call sg_set
.done:
    mov rax, rbx
    jmp .out
.bad:
    ERRF "Invalid Copilot token response fields"
.out:
    LEAVE
section .rodata
align 8
five_minutes: dq 300000.0
editor_headers: dq ch1, ch2, ch3, 0
model_headers:  dq ch1, ch2, ch3, ch4, 0
ch1: db "Editor-Version: vscode/1.107.0", 0
ch2: db "Editor-Plugin-Version: copilot-chat/0.35.0", 0
ch3: db "Copilot-Integration-Id: vscode-chat", 0
ch4: db "X-GitHub-Api-Version: 2026-06-01", 0
section .text

; sg_copilot_discover: the models this account may use, as record.availableModelIds.
; in  rdi = record, rsi, rdx = base URL    out rax = models reply; -E_MSG
FUNC sg_copilot_discover
    ENTER 64
    mov rbx, rdi
    mov r14, rsi
    mov r15, rdx
    ZSTR rsi, "access"
    call sg_field
    test rax, rax
    jz .missing
    mov r12, rax
    mov r13, rdx
    mov qword [line + BUF.len], 0
    lea rdi, [line]
    mov rsi, r14
    mov rdx, r15
    call buf_append
    lea rdi, [line]
    LSTR rsi, rdx, "/models"
    call buf_append
    lea rdi, [sg_arena]
    lea rsi, [line]
    call buf_dup
    mov rdi, rax
    mov rsi, r12
    mov rdx, r13
    lea rcx, [model_headers]
    mov r9, -1
    call sg_copilot
    JERR .out
    mov r12, rax
    JGET rax, "data"
    test rax, rax
    jz .bad
    cmp byte [rax + JN.type], JT_ARR
    jne .bad
    mov r13, rax
    ; only the individual service falls back to what policy enables
    STREQ r14, r15, INDIVIDUAL
    mov [L(0)], rax
    mov rdi, r13
    call json_first
    mov r14, rax
.any:
    test r14, r14
    jz .collect
    mov rdi, r14
    call picked
    test eax, eax
    jz .any_next
    mov qword [L(0)], 0
.any_next:
    mov r14, [r14 + JN.next]
    jmp .any
.collect:
    lea rdi, [sg_arena]
    call json_new_arr
    mov r15, rax
    mov rdi, r13
    call json_first
    mov r14, rax
.model:
    test r14, r14
    jz .done
    mov rdi, r14
    call usable
    test rax, rax
    jz .next
    mov [L(8)], rax
    mov [L(16)], rdx
    mov rdi, r14
    call picked
    test eax, eax
    jnz .add
    cmp qword [L(0)], 0
    je .next
    mov rdi, r14
    ZSTR rsi, "enabled"
    call policy_state
    test eax, eax
    jz .next
.add:
    mov rsi, [L(8)]
    mov rdx, [L(16)]
    call sg_copy
    mov rsi, rax
    lea rdi, [sg_arena]
    call json_new_str
    mov rsi, rax
    mov rdi, r15
    call json_push
.next:
    mov r14, [r14 + JN.next]
    jmp .model
.done:
    lea rdi, [sg_arena]
    mov rsi, rbx
    LSTR rdx, rcx, "availableModelIds"
    mov r8, r15
    call json_set
    mov rax, r12
    jmp .out
.missing:
    ERRF "Missing Copilot access token"
    jmp .out
.bad:
    ERRF "Invalid Copilot models response"
.out:
    LEAVE

; usable: the id of a model that has tools.  in rdi = model    out rax, rdx or rax = 0
PRIV usable
    ENTER
    mov rbx, rdi
    JGET rdi, "capabilities"
    JGET rax, "supports"
    JGET rax, "tool_calls"
    test rax, rax
    jz .has
    cmp byte [rax + JN.type], JT_BOOL
    jne .has
    cmp byte [rax + JN.flag], 0
    je .no
.has:
    JSTR rbx, "id"
    jmp .out
.no:
    xor eax, eax
.out:
    LEAVE

; picked: offered in the picker and not disabled.  in rdi = model      out eax
PRIV picked
    ENTER
    mov rbx, rdi
    call usable
    test rax, rax
    jz .no
    JGET rbx, "model_picker_enabled"
    mov rdi, rax
    xor esi, esi
    call json_bool
    test eax, eax
    jz .no
    mov rdi, rbx
    ZSTR rsi, "disabled"
    call policy_state
    xor eax, 1
    jmp .out
.no:
    xor eax, eax
.out:
    LEAVE

; policy_state: is model.policy.state this?  in rdi = model, rsi = NUL text    out eax
PRIV policy_state
    ENTER
    mov rbx, rsi
    JGET rdi, "policy"
    JGET rax, "state"
    mov r12, rax
    mov rdi, rbx
    call str_len
    mov rdx, rax
    mov rdi, r12
    mov rsi, rbx
    call json_is
    LEAVE

PRIV r_copilot
    ENTER 48
    mov rbx, rdi
    NEED rbx, "refresh", "Missing GitHub ", " token"
    mov r12, rax
    mov r13, rdx
    xor r14d, r14d
    xor r15d, r15d
    mov rdi, rbx
    ZSTR rsi, "enterpriseUrl"
    call sg_field
    test rax, rax
    jz .exchange
    mov rdi, rax
    mov rsi, rdx
    call sg_domain
    mov r14, rax
    mov r15, rdx
    test rax, rax
    jnz .exchange
    xor r15d, r15d
.exchange:
    mov rdi, r12
    mov rsi, r13
    mov rdx, r14
    mov rcx, r15
    call sg_copilot_exchange
    JERR .out
    mov rbx, rax
    mov rdi, rax
    ZSTR rsi, "access"
    call sg_field
    mov rdi, rax
    mov rsi, rdx
    mov rdx, r14
    mov rcx, r15
    call sg_copilot_base
    mov rsi, rax
    mov rdi, rbx
    call sg_copilot_discover
    JERR .out
    mov rax, rbx
.out:
    LEAVE
