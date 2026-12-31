; `typo auth check|print-api-key|print-bearer-token` and `typo logout`.
; Specification: ../src/auth_command.rs and run_logout in ../src/freepi/auth.rs.
%include "inc/typo.inc"
%include "src/signin.inc"
API provider_config, env_name, has_credentials, stored_kind, is_retired, cli_model
API resolve_value, m_fallback, m_quiet

K_CHECK  equ 0
K_KEY    equ 1
K_BEARER equ 2

section .bss
alignb 8
kind:       resq 1
want_json:  resq 1
want_cred:  resq 1
refresh:    resq 1
validity:   resq 1
o_args:     resq 1                  ; ARGS*
o_name:     resq 2                  ; the command's word
prov:       resq 2                  ; --provider, trimmed
model:      resq 2                  ; --model, trimmed
dir:        resq 2                  ; the agent folder
rest:       resb BUF_size           ; STR rows given to args_parse
out:        resb BUF_size
cands:      resb BUF_size           ; STR rows: providers to print from
creds:      resb BUF_size           ; STR rows: provider, value

section .rodata
help:
    db "Usage:", 10
    db "  typo auth print-api-key [--provider <provider>] [--model <model>]", 10
    db "  typo auth print-bearer-token [--provider <provider>] [--model <model>] [--min-expiry <duration>]", 10
    db "  typo auth check [--provider <provider>] [--model <model>] [--json] [--credentials] [--no-refresh]", 10, 10
    db "Auth commands require at least one of --provider or --model. Checks refresh expired OAuth credentials by default; --no-refresh prevents this. --credentials emits the credential, or includes it in JSON output."
help_len equ $ - help

section .text

; signin_auth_cli: typo auth.  in rdi = array of STR, rsi = count    out eax = exit code
FUNC signin_auth_cli
    ENTER 64
    mov rbx, rdi
    mov r12, rsi
    test rsi, rsi
    jz .help
    STREQ qword [rbx], qword [rbx + 8], "help"
    jnz .help
    xor r13d, r13d
.look:
    cmp r13, r12
    jae .parse
    mov rax, r13
    shl rax, 4
    STREQ qword [rbx + rax], qword [rbx + rax + 8], "--help"
    jnz .help
    mov rax, r13
    shl rax, 4
    STREQ qword [rbx + rax], qword [rbx + rax + 8], "-h"
    jnz .help
    inc r13
    jmp .look
.help:
    ADR rdi, help
    mov esi, help_len
    call out_line
    xor eax, eax
    jmp .out
.parse:
    mov rdi, rbx
    mov rsi, r12
    call parse
    test eax, eax
    jnz .out
    lea rdi, [sg_arena]
    call sys_cwd
    JERR .fatal
    cmp qword [kind], K_CHECK
    jne .store
    cmp qword [refresh], 0
    je .load
.store:
    call scfg_init_auth
.load:
    mov rdi, [o_args]
    LSTR rsi, rdx, "/"              ; no project: the answer is the user's own
    call cfg_load
    JERR .fatal
    call env_agent_dir
    JERR .fatal
    mov [dir], rax
    mov [dir + 8], rdx
    cmp qword [kind], K_CHECK
    jne .print
    call check
    jmp .out
.print:
    call print
    jmp .out
.fatal:
    mov rdi, rax
    call err_report
    mov eax, 1
.out:
    LEAVE

; parse: the options.  in rdi = array of STR, rsi = count    out eax = 0, or the exit code
PRIV parse
    ENTER 64
    mov rbx, rdi
    mov r12, rsi
    mov rax, [rbx]
    mov [o_name], rax
    mov rax, [rbx + 8]
    mov [o_name + 8], rax
    mov qword [validity], 300000
    mov qword [refresh], 1
    lea r13, [kinds]
    xor r14d, r14d
.kind:
    mov rdi, [o_name]
    mov rsi, [o_name + 8]
    mov rdx, [r13 + r14 * 8]
    call sg_is
    test eax, eax
    jnz .known
    inc r14d
    cmp r14d, 3
    jb .kind
    ERRLN "Error: Unknown auth command %c%s%c. Use %ctypo auth print-api-key%c, %ctypo auth print-bearer-token%c, or %ctypo auth check%c.", 34, qword [o_name], qword [o_name + 8], 34, 34, 34, 34, 34, 34, 34
    mov eax, 1
    jmp .out
.known:
    mov [kind], r14
    cmp r14d, K_BEARER
    jne .args
    mov qword [validity], 1800000
.args:
    mov r13d, 1                     ; index
.next:
    cmp r13, r12
    jae .parsed
    mov rax, r13
    shl rax, 4
    mov r14, [rbx + rax]
    mov r15, [rbx + rax + 8]
    inc r13
    lea rax, [switches]
    mov [L(0)], rax
.switch:
    mov rax, [L(0)]
    mov rdx, [rax]
    test rdx, rdx
    jz .expiry
    mov rdi, r14
    mov rsi, r15
    call sg_is
    test eax, eax
    jnz .is_switch
    add qword [L(0)], 16
    jmp .switch
.is_switch:
    cmp qword [kind], K_CHECK
    jne .only_check
    mov rax, [L(0)]
    mov rax, [rax + 8]
    xor qword [rax], 1
    jmp .next
.only_check:
    ERRLN "Error: %s is only supported by auth check", r14, r15
    jmp .one
.expiry:
    STREQ r14, r15, "--min-expiry"
    jz .keep
    cmp qword [kind], K_BEARER
    je .duration
    ERRLN "Error: --min-expiry is only supported by print-bearer-token"
    jmp .one
.duration:
    cmp r13, r12
    jae .bad_duration
    mov rax, r13
    shl rax, 4
    mov rdi, [rbx + rax]
    mov rsi, [rbx + rax + 8]
    inc r13
    call duration
    test edx, edx
    jz .bad_duration
    mov [validity], rax
    jmp .next
.bad_duration:
    ERRLN "Error: --min-expiry must use a duration such as 30m or 1h"
    jmp .usage_exit
.keep:
    lea rdi, [rest]
    mov rsi, r14
    mov rdx, r15
    call buf_str
    jmp .next
.parsed:
    mov rdi, [rest + BUF.ptr]
    mov rsi, [rest + BUF.len]
    shr rsi, 4
    call args_parse
    mov [o_args], rax
    mov rbx, rax
    ; an option no one knows
    cmp qword [rbx + ARGS.unknown_flags + BUF.len], 0
    je .diagnostics
    mov rax, [rbx + ARGS.unknown_flags + BUF.ptr]
    mov r14, [rax]
    mov r15, [rax + 8]
    mov rcx, [kind]
    lea rax, [suffixes]
    mov rdi, [rax + rcx * 8]
    mov [L(16)], rdi
    call str_len
    mov [L(24)], rax
    ERRLN "Unknown option --%s for %cauth %s%c.", r14, r15, 34, qword [o_name], qword [o_name + 8], 34
    ERRLN "Use %ctypo --help%c or %ctypo auth %s --provider <provider>%s%c.", 34, 34, 34, qword [o_name], qword [o_name + 8], qword [L(16)], qword [L(24)], 34
    jmp .one
.diagnostics:
    mov r14, [rbx + ARGS.diagnostics + BUF.ptr]
    mov r15, [rbx + ARGS.diagnostics + BUF.len]
    test r15, r15
    jz .positional
    add r15, r14
    mov qword [out + BUF.len], 0
    lea rdi, [out]
    LSTR rsi, rdx, "Error: "
    call buf_append
.diagnostic:
    lea rdi, [out]
    mov rsi, [r14 + ARGDIAG.text + STR.ptr]
    mov rdx, [r14 + ARGDIAG.text + STR.len]
    call buf_append
    lea rdi, [out]
    mov esi, 10
    call buf_byte
    add r14, ARGDIAG_size
    cmp r14, r15
    jb .diagnostic
    mov edi, 2
    mov rsi, [out + BUF.ptr]
    mov rdx, [out + BUF.len]
    call sys_write_all
    jmp .usage_exit
.positional:
    mov rax, [rbx + ARGS.api_key + STR.ptr]
    or rax, [rbx + ARGS.messages + BUF.len]
    or rax, [rbx + ARGS.file_args + BUF.len]
    jz .trim
    ERRLN "Error: Auth commands only accept --provider and --model"
    jmp .usage_exit
.trim:
    mov rdi, [rbx + ARGS.provider + STR.ptr]
    mov rsi, [rbx + ARGS.provider + STR.len]
    call str_trim
    mov [prov], rax
    mov [prov + 8], rdx
    mov rdi, [rbx + ARGS.model + STR.ptr]
    mov rsi, [rbx + ARGS.model + STR.len]
    call str_trim
    mov [model], rax
    mov [model + 8], rdx
    xor eax, eax
    cmp qword [prov + 8], 0
    jne .out
    cmp qword [model + 8], 0
    jne .out
    cmp qword [kind], K_CHECK
    jne .printing
    ERRLN "Error: Auth checks require --provider <provider> or --model <model>"
    jmp .usage_exit
.printing:
    ERRLN "Error: Credential printing requires --provider <provider> or --model <model>"
.usage_exit:                        ; a check that cannot be run answers 2
    mov eax, 1
    cmp qword [kind], K_CHECK
    jne .out
    mov eax, 2
    jmp .out
.one:
    mov eax, 1
.out:
    LEAVE

section .rodata
align 8
kinds:      dq n_check, n_key, n_bearer
n_check:    db "check", 0
n_key:      db "print-api-key", 0
n_bearer:   db "print-bearer-token", 0
suffixes:   dq s_check, s_key, s_bearer
s_check:    db " [--json] [--credentials] [--no-refresh]", 0
s_key:      db " [--model <model>]", 0
s_bearer:   db " [--model <model>] [--min-expiry <duration>]", 0
switches:   dq w_json, want_json, w_cred, want_cred, w_refresh, refresh, 0
w_json:     db "--json", 0
w_cred:     db "--credentials", 0
w_refresh:  db "--no-refresh", 0
section .text

; sg_is: in rdi, rsi = text, rdx = NUL-terminated text     out eax
FUNC sg_is
    push rdi
    push rsi
    push rdx
    mov rdi, rdx
    call str_len
    pop rdx
    pop rsi
    pop rdi
    mov rcx, rax
    jmp str_eq

; duration: digits and ms, s, m or h.  in rdi, rsi = text     out rax = ms, edx = 1 if valid
PRIV duration
    xor eax, eax                    ; value
    xor ecx, ecx                    ; position
    xor r8d, r8d                    ; overflowed
.digit:
    cmp rcx, rsi
    jae .bad
    movzx edx, byte [rdi + rcx]
    sub edx, '0'
    cmp edx, 10
    jae .unit
    imul rax, rax, 10
    jo .over
    add rax, rdx
    jnc .step
.over:
    mov r8d, 1
.step:
    inc rcx
    jmp .digit
.unit:
    test rcx, rcx
    jz .bad
    sub rsi, rcx
    add rdi, rcx
    movzx edx, byte [rdi]
    or edx, 32
    mov r9d, 1
    cmp rsi, 2
    jne .single
    cmp edx, 'm'
    jne .bad
    movzx edx, byte [rdi + 1]
    or edx, 32
    cmp edx, 's'
    jne .bad
    jmp .scale
.single:
    cmp rsi, 1
    jne .bad
    mov r9d, 1000
    cmp edx, 's'
    je .scale
    mov r9d, 60000
    cmp edx, 'm'
    je .scale
    mov r9d, 3600000
    cmp edx, 'h'
    jne .bad
.scale:
    test r8d, r8d
    jnz .huge
    mul r9
    test rdx, rdx
    jz .good
.huge:
    mov rax, -1
.good:
    mov edx, 1
    ret
.bad:
    xor edx, edx
    ret

; auth_file: auth.json as the command reads it: under the lock when it may refresh, else
; strictly as written.      out rax = node without a retired Claude sign-in; -E_MSG
PRIV auth_file
    ENTER 16
    lea rdi, [sg_arena]
    mov rsi, [dir]
    mov rdx, [dir + 8]
    LSTR rcx, r8, "auth.json"
    call path_join
    mov rbx, rax
    mov r12, rdx
    lea rdi, [sg_arena]
    mov rsi, rax
    xor ecx, ecx
    call file_read
    test rax, rax
    js .usual
    cmp qword [refresh], 0
    jne .usual
    cmp qword [kind], K_CHECK
    jne .usual
    test rdx, rdx                   ; an empty file is damage to a strict reader
    jz .damaged
.usual:
    lea rdi, [sg_arena]
    call scfg_auth_json
    JERR .out
    mov rbx, rax
    JGET rbx, "anthropic"
    mov rdi, rax
    call is_retired
    test eax, eax
    jz .keep
    mov rdi, rbx
    LSTR rsi, rdx, "anthropic"
    call json_remove
.keep:
    mov rax, rbx
    jmp .out
.damaged:
    mov rax, -E_MSG
.out:
    LEAVE

; selected: the provider of --model (and --provider).  in rdi, rsi = provider or 0
; out rax = model node or -E_MSG; m_fallback tells whether it was made up
PRIV selected
    ENTER
    mov rbx, [o_args]
    mov [rbx + ARGS.provider + STR.ptr], rdi
    mov [rbx + ARGS.provider + STR.len], rsi
    mov rax, [model]
    mov [rbx + ARGS.model + STR.ptr], rax
    mov rax, [model + 8]
    mov [rbx + ARGS.model + STR.len], rax
    mov qword [m_fallback], 0
    mov qword [m_quiet], 1
    mov rdi, rbx
    call cli_model
    LEAVE

; known: a provider Typo ships or models.json names.  in rdi, rsi      out eax
PRIV known
    ENTER
    mov rbx, rdi
    mov r12, rsi
    call env_name
    test rax, rax
    jnz .yes
    mov rdi, rbx
    mov rsi, r12
    call provider_config
    test rax, rax
    jz .no
    cmp byte [rax + JN.type], JT_OBJ
    jne .no
.yes:
    mov eax, 1
    LEAVE
.no:
    xor eax, eax
    LEAVE

; stored_token: what would sign a request to a provider now.
; in  rdi, rsi = provider, rdx = auth node, rcx = 1: refresh it when it lapses within
;     `validity`, r8 = 1: and it must hold that long
; out rax, rdx = text; rax = 0 when nothing is configured; negative error
PRIV stored_token
    ENTER 128
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    mov r14, rcx
    mov r15, r8
    mov rdi, rdx
    mov rsi, rbx
    mov rdx, r12
    call json_get
    mov [L(0)], rax
    JGET rax, "freepiByo"
    mov rdi, rax
    xor esi, esi
    call json_bool
    test eax, eax
    jnz .none
    mov rdi, [L(0)]
    call stored_kind
    cmp eax, 2
    je .oauth
    cmp eax, 3
    je .none
    ; a key: resolved exactly as for a request
    lea rdi, [sg_arena]
    call json_new_obj
    mov [L(8)], rax
    mov rdi, rax
    LSTR rsi, rdx, "provider"
    mov rcx, rbx
    mov r8, r12
    call sg_set
    lea rsi, [L(16)]
    mov rdi, [L(8)]
    lea rdx, [sg_arena]
    call cfg_auth
    test rax, rax
    js .no_key
    mov rax, [L(16 + AUTH.key + STR.ptr)]
    mov rdx, [L(16 + AUTH.key + STR.len)]
    test rdx, rdx
    jz .none
    jmp .out
.no_key:
    mov rbx, rax
    mov rdi, rax
    call err_text
    mov rdi, rax
    mov rsi, rdx
    LSTR rdx, rcx, "No API key found"
    call str_starts
    test eax, eax
    jnz .none
    mov rax, rbx
    jmp .out
.oauth:
    test r14, r14
    jz .access
    mov rdi, rbx
    mov rsi, r12
    call sg_supported
    test eax, eax
    jz .none
    mov rax, [validity]
    mov r8d, 300000
    cmp rax, r8
    cmova r8, rax
    mov r9, r15
    mov rdi, rbx
    mov rsi, r12
    mov rdx, [L(0)]
    lea rcx, [sg_arena]
    call sg_ensure
    test rax, rax
    js .out
    mov [L(0)], rax
    STREQ rbx, r12, "free-pi"
    jz .access
    ERRF "OAuth extension host exited"
    jmp .out
.access:
    JGET qword [L(0)], "access"
    mov rdi, rax
    call js_string
    jmp .out
.none:
    xor eax, eax
    xor edx, edx
.out:
    LEAVE

; js_string: String(value) of a truthy value, nothing for a falsy one.  in rdi = node or 0
; out rax, rdx; rax = 0 for a falsy value
PRIV js_string
    ENTER BUF_size + 8
    mov rbx, rdi
    call sutil_truthy
    test eax, eax
    jz .none
    cmp byte [rbx + JN.type], JT_STR
    jne .other
    mov rax, [rbx + JN.ptr]
    mov rdx, [rbx + JN.len]
    jmp .out
.other:
    xor eax, eax
    mov [L(0)], rax
    mov [L(8)], rax
    mov [L(16)], rax
    lea rdi, [L(0)]
    mov rsi, rbx
    call json_write
    lea rdi, [sg_arena]
    lea rsi, [L(0)]
    call buf_dup
    jmp .out
.none:
    xor eax, eax
    xor edx, edx
.out:
    LEAVE

; valid_record: what the strict reader accepts.  in rdi = record    out eax
PRIV valid_record
    ENTER
    mov rbx, rdi
    LSTR rsi, rdx, "api_key"
    call sutil_type_is
    test eax, eax
    jz .oauth
    JGET rbx, "key"
    test rax, rax
    jz .env
    cmp byte [rax + JN.type], JT_STR
    jne .no
.env:
    JGET rbx, "env"
    test rax, rax
    jz .yes
    cmp byte [rax + JN.type], JT_OBJ
    jne .no
    mov rdi, rax
    call json_first
    mov r12, rax
.value:
    test r12, r12
    jz .yes
    cmp byte [r12 + JN.type], JT_STR
    jne .no
    mov r12, [r12 + JN.next]
    jmp .value
.oauth:
    mov rdi, rbx
    call full_oauth
    test eax, eax
    jz .no
    mov rdi, rbx
    LSTR rsi, rdx, "oauth"
    call sutil_type_is
    jmp .out
.yes:
    mov eax, 1
    jmp .out
.no:
    xor eax, eax
.out:
    LEAVE

; full_oauth: access and refresh are texts and expires a finite number.  in rdi  out eax
PRIV full_oauth
    ENTER
    mov rbx, rdi
    JGET rbx, "access"
    mov rdi, rax
    call json_str
    test rax, rax
    jz .no
    JGET rbx, "refresh"
    mov rdi, rax
    call json_str
    test rax, rax
    jz .no
    mov rdi, rbx
    ZSTR rsi, "expires"
    call sg_number
    jmp .out
.no:
    xor eax, eax
.out:
    LEAVE

; ---- check ----

; put: a text member of the answer.  in rdi = object, rsi = key, rdx = value (NUL)
%macro PUT 3
    ZSTR r9, %2
    ZSTR r10, %3
    mov rdi, %1
    call put
%endmacro
PRIV put
    push rbx
    push r9
    push r10
    mov rbx, rdi
    mov rdi, r10
    call str_len
    mov r8, rax
    pop rcx                         ; value
    pop rsi                         ; key
    push rcx
    push r8
    push rsi
    mov rdi, rsi
    call str_len
    mov rdx, rax
    pop rsi
    pop r8
    pop rcx
    mov rdi, rbx
    call sg_set
    pop rbx
    ret

; check: `typo auth check`.      out eax = exit code
PRIV check
    ENTER 160
    %define .p      L(0)
    %define .plen   L(8)
    %define .ans    L(16)
    %define .auth   L(24)
    %define .rec    L(32)
    %define .cfg    L(40)
    %define .oauth  L(48)
    %define .value  L(56)
    %define .vlen   L(64)
    lea rdi, [sg_arena]
    call json_new_obj
    mov [.ans], rax
    cmp qword [model + 8], 0
    je .given
    mov rax, [prov]
    mov rdx, [prov + 8]
    mov rdi, rax
    test rdx, rdx
    jnz .with
    xor edi, edi
.with:
    mov rsi, rdx
    call selected
    test rax, rax
    js .broken
    mov rdi, rax
    LSTR rsi, rdx, "provider"
    call sutil_get_str
    jmp .named
.given:
    mov rax, [prov]
    mov rdx, [prov + 8]
.named:
    mov [.p], rax
    mov [.plen], rdx
    mov rdi, rax
    mov rsi, rdx
    call provider_config
    mov [.cfg], rax
    call cfg_models_error
    test rax, rax
    jnz .invalid
    mov rdi, [.p]
    mov rsi, [.plen]
    call known
    test eax, eax
    jnz .read
    PUT qword [.ans], "status", "not_ready"
    call .provider
    PUT qword [.ans], "reason", "provider_not_found"
    jmp .answer
.read:
    call auth_file
    JERR .invalid
    mov [.auth], rax
    cmp qword [refresh], 0
    jne .record
    cmp byte [rax + JN.type], JT_OBJ
    jne .invalid
    mov rdi, rax
    call json_first
    mov rbx, rax
.strict:
    test rbx, rbx
    jz .record
    mov rdi, rbx
    call valid_record
    test eax, eax
    jz .invalid
    mov rbx, [rbx + JN.next]
    jmp .strict
.record:
    mov rdi, [.auth]
    mov rsi, [.p]
    mov rdx, [.plen]
    call json_get
    mov [.rec], rax
    cmp qword [refresh], 0
    je .has
    mov rdi, rax
    LSTR rsi, rdx, "api_key"
    call sutil_type_is
    test eax, eax
    jz .has
    JGET qword [.rec], "key"
    test rax, rax
    jz .has
    cmp byte [rax + JN.type], JT_STR
    jne .invalid
.has:
    mov rdi, [.p]
    mov rsi, [.plen]
    mov rdx, [.auth]
    call has_credentials
    test eax, eax
    jnz .ready
    PUT qword [.ans], "status", "not_ready"
    call .provider
    PUT qword [.ans], "reason", "credentials_not_configured"
    jmp .answer
.ready:
    PUT qword [.ans], "status", "ready"
    call .provider
    mov rdi, [.rec]
    LSTR rsi, rdx, "oauth"
    call sutil_type_is
    mov [.oauth], rax
    test eax, eax
    jz .key_kind
    PUT qword [.ans], "authType", "oauth"
    jmp .value_of
.key_kind:
    PUT qword [.ans], "authType", "api_key"
    ; a variable name written without "$"
    mov rdi, [.rec]
    LSTR rsi, rdx, "api_key"
    call sutil_type_is
    mov rdi, [.cfg]
    LSTR rsi, rdx, "apiKey"
    test eax, eax
    jz .written
    mov rdi, [.rec]
    LSTR rsi, rdx, "key"
.written:
    call json_get_str
    test rax, rax
    jz .value_of
    mov rdi, rax
    mov rsi, rdx
    call forgotten_dollar
    test rax, rax
    jz .value_of
    mov rdi, [.ans]
    mov rcx, rax
    mov r8, rdx
    LSTR rsi, rdx, "warning"
    call sg_set
.value_of:
    mov rax, [want_cred]
    or rax, [refresh]
    jz .answer
    mov qword [.value], 0
    ; without a refresh a command reference is given as it is written
    cmp qword [refresh], 0
    jne .live
    cmp qword [.oauth], 0
    jne .stored
    JSTR qword [.rec], "key"
    test rdx, rdx
    jz .stored
    cmp byte [rax], '!'
    jne .stored
    JGET qword [.rec], "type"
    mov rdi, rax
    LSTR rsi, rdx, "api_key"
    call json_is
    test eax, eax
    jz .stored
    JSTR qword [.rec], "key"
    jmp .got
.live:
    cmp qword [.oauth], 0
    je .stored
    mov rdi, [.rec]
    call full_oauth
    test eax, eax
    jnz .stored
    mov rdi, [.rec]
    mov rsi, [validity]
    call sg_expiring
    test eax, eax
    jnz .stored
    JGET qword [.rec], "access"
    mov rdi, rax
    call js_string
    jmp .got
.stored:
    mov rdi, [.p]
    mov rsi, [.plen]
    mov rdx, [.auth]
    mov rcx, [refresh]
    xor r8d, r8d
    call stored_token
    test rax, rax
    js .broken
.got:
    mov [.value], rax
    mov [.vlen], rdx
    cmp qword [want_cred], 0
    je .answer
    test rax, rax
    jz .unavailable
    mov rdi, [.ans]
    mov rcx, rax
    mov r8, rdx
    LSTR rsi, rdx, "credentials"
    call sg_set
    jmp .answer
.unavailable:
    lea rdi, [sg_arena]
    call json_new_obj
    mov [.ans], rax
    PUT qword [.ans], "status", "not_ready"
    call .provider
    PUT qword [.ans], "reason", "credential_not_available"
    jmp .answer
.broken:
    ; whatever stopped the check: the answer names what was asked for
    mov rax, [prov]
    mov rdx, [prov + 8]
    test rdx, rdx
    jnz .asked
    mov rax, [model]
    mov rdx, [model + 8]
.asked:
    mov [.p], rax
    mov [.plen], rdx
.invalid:
    lea rdi, [sg_arena]
    call json_new_obj
    mov [.ans], rax
    PUT qword [.ans], "status", "invalid"
    call .provider
    PUT qword [.ans], "reason", "invalid_state"
.answer:
    cmp qword [want_json], 0
    je .plain
    mov qword [out + BUF.len], 0
    lea rdi, [out]
    mov rsi, [.ans]
    call json_write
    mov rdi, [out + BUF.ptr]
    mov rsi, [out + BUF.len]
    call out_line
    jmp .code
.plain:
    JSTR qword [.ans], "credentials"
    test rax, rax
    jnz .line
    JSTR qword [.ans], "status"
.line:
    mov rdi, rax
    mov rsi, rdx
    call out_line
    JSTR qword [.ans], "warning"
    test rax, rax
    jz .code
    mov rbx, rax
    mov r12, rdx
    ERRLN "Warning: %s", rbx, r12
.code:
    JSTR qword [.ans], "status"
    mov rbx, rax
    mov r12, rdx
    xor eax, eax
    STREQ rbx, r12, "ready"
    mov eax, 0
    jnz .out
    STREQ rbx, r12, "not_ready"
    mov eax, 1
    jnz .out
    mov eax, 2
.out:
    LEAVE
.provider:                          ; the "provider" member of the answer
    sub rsp, 8
    mov rdi, [.ans]
    LSTR rsi, rdx, "provider"
    mov rcx, [.p]
    mov r8, [.plen]
    call sg_set
    add rsp, 8
    ret
%undef .p
%undef .plen
%undef .ans
%undef .auth
%undef .rec
%undef .cfg
%undef .oauth
%undef .value
%undef .vlen

; forgotten_dollar: a key that reads like the name of a variable.  in rdi, rsi = key
; out rax, rdx = the warning; rax = 0
PRIV forgotten_dollar
    ENTER
    mov rbx, rdi
    mov r12, rsi
    test rsi, rsi
    jz .no
    movzx eax, byte [rdi]
    sub eax, 'A'
    cmp eax, 26
    jae .no
    xor ecx, ecx
    xor r13d, r13d                  ; has "_"
.byte:
    cmp rcx, r12
    jae .named
    movzx eax, byte [rbx + rcx]
    inc rcx
    cmp al, '_'
    jne .other
    mov r13d, 1
    jmp .byte
.other:
    lea edx, [rax - 'A']
    cmp edx, 26
    jb .byte
    sub eax, '0'
    cmp eax, 10
    jb .byte
    jmp .no
.named:
    test r13d, r13d
    jz .no
    lea r14, [endings]
.ending:
    cmp qword [r14], 0
    je .set
    mov rdi, [r14]
    call str_len
    mov rcx, rax
    mov rdx, [r14]
    mov rdi, rbx
    mov rsi, r12
    call str_ends
    test eax, eax
    jnz .warn
    add r14, 8
    jmp .ending
.set:
    mov rdi, rbx
    mov rsi, r12
    call env_get
    test rax, rax
    jz .no
.warn:
    mov qword [out + BUF.len], 0
    lea r15, [out]
    BFMT r15, "The API key looks like a variable name. Did you mean $%s?", rbx, r12
    lea rdi, [sg_arena]
    lea rsi, [out]
    call buf_dup
    jmp .out
.no:
    xor eax, eax
.out:
    LEAVE
section .rodata
align 8
endings:    dq e1, e2, e3, 0
e1: db "_KEY", 0
e2: db "_TOKEN", 0
e3: db "_SECRET", 0
section .text

; ---- print ----

; print: `typo auth print-api-key` / `print-bearer-token`.      out eax = exit code
PRIV print
    ENTER 128
    %define .auth   L(0)
    %define .p      L(8)
    %define .plen   L(16)
    %define .row    L(24)
    %define .end    L(32)
    %define .found  L(40)
    %define .value  L(48)
    %define .vlen   L(56)
    call cfg_models_error
    test rax, rax
    jnz .resolve
    call auth_file
    JERR .resolve
    mov [.auth], rax
    cmp byte [rax + JN.type], JT_OBJ
    jne .resolve
    mov rdi, rax
    call json_first
    mov rbx, rax
.null:
    test rbx, rbx
    jz .choose
    cmp byte [rbx + JN.type], JT_NULL
    je .resolve
    mov rbx, [rbx + JN.next]
    jmp .null
.choose:
    cmp qword [prov + 8], 0
    je .search
    mov rdi, [prov]
    mov rsi, [prov + 8]
    call known
    test eax, eax
    jnz .checked
    ERRLN "Error: Unknown provider %c%s%c. Use --list-models to see available providers.", 34, qword [prov], qword [prov + 8], 34
    jmp .fail
.checked:
    cmp qword [model + 8], 0
    je .one_provider
    mov rdi, [prov]
    mov rsi, [prov + 8]
    call selected
    JERR .report
.one_provider:
    lea rdi, [cands]
    mov rsi, [prov]
    mov rdx, [prov + 8]
    call buf_str
    jmp .collect
.search:
    ; every stored record whose provider lists the model
    mov rdi, [.auth]
    call json_first
    mov rbx, rax
.record:
    test rbx, rbx
    jz .sorted
    mov rdi, rbx
    LSTR rsi, rdx, "api_key"
    call sutil_type_is
    test eax, eax
    jnz .try
    mov rdi, rbx
    LSTR rsi, rdx, "oauth"
    call sutil_type_is
    test eax, eax
    jz .skip
.try:
    mov rdi, [rbx + JN.key]
    mov rsi, [rbx + JN.klen]
    call selected
    test rax, rax
    js .skip
    cmp qword [m_fallback], 0
    jne .skip
    lea rdi, [cands]
    mov rsi, [rbx + JN.key]
    mov rdx, [rbx + JN.klen]
    call buf_str
.skip:
    mov rbx, [rbx + JN.next]
    jmp .record
.sorted:
    cmp qword [cands + BUF.len], 0
    jne .sort
    ERRLN "Error: Model %c%s%c not found. Use --list-models to see available models.", 34, qword [model], qword [model + 8], 34
    jmp .fail
.sort:
    mov rdi, [cands + BUF.ptr]
    mov rsi, [cands + BUF.len]
    shr rsi, 4
    mov edx, STR_size
    lea rcx, [by_text]
    call mem_sort
.collect:
    mov rax, [cands + BUF.ptr]
    mov [.row], rax
    add rax, [cands + BUF.len]
    mov [.end], rax
.candidate:
    mov rax, [.row]
    cmp rax, [.end]
    jae .count
    mov rdx, [rax + 8]
    mov [.plen], rdx
    mov rax, [rax]
    mov [.p], rax
    mov rdi, [.auth]
    mov rsi, rax
    call json_get
    mov rdi, rax
    LSTR rsi, rdx, "oauth"
    call sutil_type_is
    mov ecx, eax
    cmp qword [kind], K_BEARER
    sete al
    movzx eax, al
    cmp eax, ecx
    je .fits
    cmp qword [prov + 8], 0
    je .next
    test ecx, ecx
    jz .not_oauth
    ERRLN "Error: Provider %c%s%c is configured with OAuth, not an API key", 34, qword [.p], qword [.plen], 34
    jmp .fail
.not_oauth:
    ERRLN "Error: Provider %c%s%c is not configured with an OAuth bearer token", 34, qword [.p], qword [.plen], 34
    jmp .fail
.fits:
    mov rdi, [.p]
    mov rsi, [.plen]
    mov rdx, [.auth]
    mov ecx, 1
    mov r8d, 1
    call stored_token
    test rax, rax
    js .resolve
    jz .next
    mov [.value], rax
    mov [.vlen], rdx
    lea rdi, [creds]
    mov rsi, [.p]
    mov rdx, [.plen]
    call buf_str
    lea rdi, [creds]
    mov rsi, [.value]
    mov rdx, [.vlen]
    call buf_str
.next:
    add qword [.row], STR_size
    jmp .candidate
.count:
    mov rax, [creds + BUF.len]
    cmp rax, STR_size * 2
    jne .not_one
    mov rax, [creds + BUF.ptr]
    mov rdi, [rax + STR_size]
    mov rsi, [rax + STR_size + 8]
    call out_line
    xor eax, eax
    jmp .out
.not_one:
    test rax, rax
    jnz .many
    cmp qword [kind], K_BEARER
    je .no_bearer
    ERRLN "Error: No usable API key is configured"
    jmp .fail
.no_bearer:
    ERRLN "Error: No usable OAuth bearer token is configured"
    jmp .fail
.many:
    mov qword [out + BUF.len], 0
    mov rbx, [creds + BUF.ptr]
    mov r12, rbx
    add r12, [creds + BUF.len]
.name:
    lea rdi, [out]
    mov rsi, [rbx]
    mov rdx, [rbx + 8]
    call buf_append
    add rbx, STR_size * 2
    cmp rbx, r12
    jae .named
    lea rdi, [out]
    LSTR rsi, rdx, ", "
    call buf_append
    jmp .name
.named:
    ERRLN "Error: Multiple configured providers matched (%s). Specify --provider.", qword [out + BUF.ptr], qword [out + BUF.len]
    jmp .fail
.report:
    mov rdi, rax
    call err_text
    mov rbx, rax
    mov r12, rdx
    mov rdi, rax
    mov rsi, rdx
    LSTR rdx, rcx, "Error: "
    call str_starts
    test eax, eax
    jnz .prefixed
    ERRLN "Error: %s", rbx, r12
    jmp .fail
.prefixed:
    ERRLN "%s", rbx, r12
    jmp .fail
.resolve:
    ERRLN "Error: Failed to resolve credential"
.fail:
    mov eax, 1
.out:
    LEAVE
%undef .auth
%undef .p
%undef .plen
%undef .row
%undef .end
%undef .found
%undef .value
%undef .vlen

PRIV by_text                        ; (rdi = STR*, rsi = STR*)
    mov rdx, [rsi]
    mov rcx, [rsi + 8]
    mov rsi, [rdi + 8]
    mov rdi, [rdi]
    jmp str_cmp

; ---- typo logout ----

; signin_logout_cli: sign out of FreePi: its server sessions, then the local credentials.
; in  rdi = array of STR, rsi = count    out eax = exit code
FUNC signin_logout_cli
    ENTER 64
    call env_agent_dir
    JERR .fatal
    mov [dir], rax
    mov [dir + 8], rdx
    ; the base address
    LSTR rdi, rsi, "FREEPI_BASE_URL"
    call env_get
    test rax, rax
    jz .default
    mov rdi, rax
    mov rsi, rdx
    call str_trim
    test rdx, rdx
    jnz .base
.default:
    LSTR rax, rdx, "https://api.freepi.ai"
.base:
    mov r14, rax
    mov r15, rdx
.slash:
    test r15, r15
    jz .stored
    cmp byte [r14 + r15 - 1], '/'
    jne .stored
    dec r15
    jmp .slash
.stored:
    xor ebx, ebx                    ; revoked
    mov rdi, r14
    mov rsi, r15
    call freepi_token
    test rax, rax
    jz .clear
    mov r12, rax
    mov r13, rdx
    ; a guest has no sessions to revoke
    mov rdi, rax
    mov rsi, rdx
    call sg_jwt
    test rax, rax
    jz .revoke
    mov [L(0)], rax
    JGET rax, "guest"
    mov rdi, rax
    xor esi, esi
    call json_bool
    test eax, eax
    jnz .clear
    JGET qword [L(0)], "role"
    mov rdi, rax
    LSTR rsi, rdx, "guest"
    call json_is
    test eax, eax
    jnz .clear
.revoke:
    mov qword [out + BUF.len], 0
    lea rbx, [out]
    BFMT rbx, "Authorization: Bearer %s", r12, r13
    lea rdi, [sg_arena]
    lea rsi, [out]
    call buf_dup
    mov [L(8)], rax
    ZSTR rax, "x-client-version: 0.1.56"
    mov [L(16)], rax
    mov qword [L(24)], 0
    mov qword [out + BUF.len], 0
    BFMT rbx, "%s/auth/logout-all", r14, r15
    lea rdi, [sg_arena]
    lea rsi, [out]
    call buf_dup
    mov rdi, rax
    lea rsi, [L(8)]
    xor edx, edx
    xor ecx, ecx                    ; POST with an empty body
    ZSTR r8, "5"
    call sg_request
    xor ebx, ebx
    test rax, rax
    js .clear
    call sg_ok
    setnz bl
.clear:
    lea r12, [freepi_files]
.file:
    mov rsi, [r12]
    test rsi, rsi
    jz .record
    mov rdi, rsi
    call str_len
    mov r8, rax
    lea rdi, [sg_arena]
    mov rsi, [dir]
    mov rdx, [dir + 8]
    mov rcx, [r12]
    call path_join
    mov rdi, rax
    mov rsi, rdx
    call file_unlink
    add r12, 8
    jmp .file
.record:
    LSTR rdi, rsi, "auth.json"
    lea rdx, [forget]
    xor ecx, ecx
    call scfg_update_json
    test ebx, ebx
    jz .local
    LSTR rdi, rsi, "Signed out of FreePi (server sessions revoked and local credentials cleared)."
    jmp .say
.local:
    LSTR rdi, rsi, "Signed out of FreePi (local credentials cleared)."
.say:
    call out_line
    xor eax, eax
    jmp .out
.fatal:
    mov rdi, rax
    call err_report
    mov eax, 1
.out:
    LEAVE
section .rodata
align 8
freepi_files: dq f1, f2, f3, 0
f1: db "credentials.json", 0
f2: db "pending-login.json", 0
f3: db "attribution.json", 0
section .text

PRIV forget                         ; (rdi = auth.json object)
    ENTER
    LSTR rsi, rdx, "free-pi"
    call json_remove
    xor eax, eax
    LEAVE

; freepi_token: the stored FreePi token for this server: credentials.json of the agent
; folder, then of ~/.free-pi/agent when no folder was chosen.
; in  rdi, rsi = base URL    out rax, rdx = token or rax = 0
PRIV freepi_token
    ENTER 32
    call origin
    test rax, rax
    jz .none
    mov r14, rax
    mov r15, rdx
    mov rdi, [dir]
    mov rsi, [dir + 8]
    call token_in
    test rax, rax
    jnz .out
    LSTR rdi, rsi, "TYPO_AGENT_DIR"
    call env_get
    test rax, rax
    jz .second
    test rdx, rdx
    jnz .none
.second:
    LSTR rdi, rsi, "PI_CODING_AGENT_DIR"
    call env_get
    test rax, rax
    jz .legacy
    test rdx, rdx
    jnz .none
.legacy:
    call env_home
    test rax, rax
    jz .none
    lea rdi, [sg_arena]
    mov rsi, rax
    ; rdx is the length already
    LSTR rcx, r8, ".free-pi/agent"
    call path_join
    mov rdi, rax
    mov rsi, rdx
    call token_in
    jmp .out
.none:
    xor eax, eax
.out:
    LEAVE

; token_in: in rdi, rsi = folder, r14, r15 = the wanted origin    out rax, rdx or rax = 0
PRIV token_in
    ENTER 16
    mov rdx, rsi
    mov rsi, rdi
    lea rdi, [sg_arena]
    LSTR rcx, r8, "credentials.json"
    call path_join
    mov rbx, rax
    mov r12, rdx
    mov rdi, rax
    mov rsi, rdx
    lea rdx, [L(0)]
    call .not_a_link
    test eax, eax
    jz .none
    lea rdi, [sg_arena]
    mov rsi, rbx
    mov rdx, r12
    call sutil_json_file
    test rax, rax
    js .none
    mov rbx, rax
    JSTR rbx, "token"
    test rax, rax
    jz .none
    mov rdi, rax
    mov rsi, rdx
    call str_trim
    test rdx, rdx
    jz .none
    mov r12, rax
    mov r13, rdx
    ; a token minted for another server stays where it is
    JSTR rbx, "issuer"
    test rax, rax
    jnz .issuer
    mov rdi, r12
    mov rsi, r13
    call sg_jwt
    JSTR rax, "iss"
    test rax, rax
    jz .take
.issuer:
    mov rdi, rax
    mov rsi, rdx
    call origin
    test rax, rax
    jz .take
    mov rdi, rax
    mov rsi, rdx
    mov rdx, r14
    mov rcx, r15
    call str_eq
    test eax, eax
    jz .none
.take:
    mov rax, r12
    mov rdx, r13
    jmp .out
.none:
    xor eax, eax
.out:
    LEAVE
.not_a_link:                        ; rdi, rsi = path
    ENTER STAT_size
    lea rdx, [L(0)]
    call file_lstat
    test rax, rax
    js .no
    mov eax, [L(STAT.mode)]
    and eax, 0o170000
    cmp eax, 0o100000
    sete al
    movzx eax, al
    LEAVE
.no:
    xor eax, eax
    LEAVE

; origin: scheme://host[:port] in lower case, without a default port.  in rdi, rsi = URL
; out rax, rdx; rax = 0 for no web address
PRIV origin
    ENTER
    call str_trim
    mov rbx, rax
    mov r12, rdx
    mov rdi, rax
    mov rsi, rdx
    LSTR rdx, rcx, "://"
    call str_find
    test rax, rax
    js .none
    mov r13, rax                    ; scheme length
    mov qword [out + BUF.len], 0
    lea rdi, [out]
    mov rsi, rbx
    mov rdx, rax
    call str_lower
    STREQ qword [out + BUF.ptr], qword [out + BUF.len], "http"
    mov r15d, 80
    jnz .scheme
    STREQ qword [out + BUF.ptr], qword [out + BUF.len], "https"
    mov r15d, 443
    jz .none
.scheme:
    lea rbx, [rbx + r13 + 3]
    sub r12, r13
    sub r12, 3
    xor r13d, r13d                  ; authority length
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
    lea rbx, [rbx + r13 + 1]
    sub r12, r13
    dec r12
    xor r13d, r13d
    jmp .end
.step:
    inc r13
    jmp .end
.cut:
    test r13, r13
    jz .none
    ; a port that is the scheme's own is left out
    mov rdi, rbx
    mov rsi, r13
    mov dl, ':'
    call str_rfind_byte
    test rax, rax
    js .host
    mov r14, rax
    lea rdi, [rbx + rax + 1]
    mov rsi, r13
    sub rsi, rax
    dec rsi
    call str_to_u64
    test edx, edx
    jz .host
    cmp rax, r15
    jne .host
    mov r13, r14
.host:
    lea rdi, [out]
    LSTR rsi, rdx, "://"
    call buf_append
    lea rdi, [out]
    mov rsi, rbx
    mov rdx, r13
    call str_lower
    lea rdi, [sg_arena]
    lea rsi, [out]
    call buf_dup
    jmp .out
.none:
    xor eax, eax
.out:
    LEAVE
