; The command line: `args_parse` fills g_args the way parse_args in ../src/lib.rs does.
; Nothing exits here; problems are collected as rows of ARGS.diagnostics.
%include "inc/typo.inc"

; What a flag does. The operand is a field offset of ARGS.
KIND_ON     equ 1                   ; set a byte to 1
KIND_TEXT   equ 2                   ; required value into a STR
KIND_FILLED equ 3                   ; the same, but an empty value leaves the STR unset
KIND_LIST   equ 4                   ; required value, added to a list
KIND_COMMAS equ 5                   ; required comma list replaces a list, empty items kept
KIND_NAMES  equ 6                   ; the same without empty items
KIND_CALL   equ 7                   ; a function; the operand is its address

section .bss
alignb 16
g_args:  resb ARGS_size

section .rodata
%macro FLAG 3                       ; "text", kind, operand
    [section .rodata.own]
%%s: db %1
%%e:
    __SECT__
    dq %%s, %%e - %%s, %2, %3
%endmacro
align 8
flags:
    FLAG "--help", KIND_ON, ARGS.help
    FLAG "-h", KIND_ON, ARGS.help
    FLAG "--version", KIND_ON, ARGS.version
    FLAG "-v", KIND_ON, ARGS.version
    FLAG "--describe", KIND_ON, ARGS.describe
    FLAG "--continue", KIND_ON, ARGS.continue_session
    FLAG "-c", KIND_ON, ARGS.continue_session
    FLAG "--new", KIND_ON, ARGS.fresh
    FLAG "--import", KIND_CALL, on_import
    FLAG "--resume", KIND_ON, ARGS.resume
    FLAG "-r", KIND_ON, ARGS.resume
    FLAG "--no-session", KIND_ON, ARGS.no_session
    FLAG "--no-tools", KIND_ON, ARGS.no_tools
    FLAG "-nt", KIND_ON, ARGS.no_tools
    FLAG "--no-builtin-tools", KIND_ON, ARGS.no_builtin_tools
    FLAG "-nbt", KIND_ON, ARGS.no_builtin_tools
    FLAG "--no-extensions", KIND_ON, ARGS.no_extensions
    FLAG "-ne", KIND_ON, ARGS.no_extensions
    FLAG "--no-skills", KIND_ON, ARGS.no_skills
    FLAG "-ns", KIND_ON, ARGS.no_skills
    FLAG "--no-prompt-templates", KIND_ON, ARGS.no_prompt_templates
    FLAG "-np", KIND_ON, ARGS.no_prompt_templates
    FLAG "--no-themes", KIND_ON, ARGS.no_themes
    FLAG "--no-context-files", KIND_ON, ARGS.no_context_files
    FLAG "-nc", KIND_ON, ARGS.no_context_files
    FLAG "--subagents", KIND_ON, ARGS.subagents
    FLAG "--no-subagents", KIND_ON, ARGS.no_subagents
    FLAG "--peer-bus", KIND_ON, ARGS.peer_bus
    FLAG "--freehand", KIND_ON, ARGS.freehand
    FLAG "--tutorial", KIND_CALL, on_tutorial
    FLAG "--agent", KIND_CALL, on_agent
    FLAG "--fast", KIND_CALL, on_fast
    FLAG "--service-tier", KIND_CALL, on_service_tier
    FLAG "--max-subagent-depth", KIND_CALL, on_max_depth
    FLAG "--coordinator", KIND_CALL, on_coordinator
    FLAG "--auto-hot-reload", KIND_CALL, on_auto_hot_reload
    FLAG "--allow-self-exec", KIND_ON, ARGS.allow_self_exec
    FLAG "--hot-reload-policy", KIND_CALL, on_hot_reload_policy
    FLAG "--spend-limit", KIND_CALL, on_spend_limit
    FLAG "--permission-mode", KIND_CALL, on_permission_mode
    FLAG "--reload-handoff", KIND_CALL, on_reload_handoff
    FLAG "--verbose", KIND_ON, ARGS.verbose
    FLAG "--offline", KIND_ON, ARGS.offline
    FLAG "--timp", KIND_ON, ARGS.timp
    FLAG "--provider", KIND_FILLED, ARGS.provider
    FLAG "--model", KIND_FILLED, ARGS.model
    FLAG "--api-key", KIND_CALL, on_api_key
    FLAG "--system-prompt", KIND_TEXT, ARGS.system_prompt
    FLAG "--session", KIND_TEXT, ARGS.session
    FLAG "--session-id", KIND_TEXT, ARGS.session_id
    FLAG "--fork", KIND_TEXT, ARGS.fork
    FLAG "--session-dir", KIND_TEXT, ARGS.session_dir
    FLAG "--export", KIND_TEXT, ARGS.export
    FLAG "--append-system-prompt", KIND_LIST, ARGS.append_system_prompt
    FLAG "--extension", KIND_LIST, ARGS.extension
    FLAG "-e", KIND_LIST, ARGS.extension
    FLAG "--skill", KIND_LIST, ARGS.skill
    FLAG "--prompt-template", KIND_LIST, ARGS.prompt_template
    FLAG "--theme", KIND_LIST, ARGS.theme
    FLAG "--models", KIND_COMMAS, ARGS.models
    FLAG "--tools", KIND_CALL, on_tools
    FLAG "-t", KIND_CALL, on_tools
    FLAG "--exclude-tools", KIND_NAMES, ARGS.exclude_tools
    FLAG "-xt", KIND_NAMES, ARGS.exclude_tools
    FLAG "--approve", KIND_CALL, on_approve
    FLAG "-a", KIND_CALL, on_approve
    FLAG "--no-approve", KIND_CALL, on_no_approve
    FLAG "-na", KIND_CALL, on_no_approve
    FLAG "--name", KIND_CALL, on_name
    FLAG "-n", KIND_CALL, on_name
    FLAG "--print", KIND_CALL, on_print
    FLAG "-p", KIND_CALL, on_print
    FLAG "--list-models", KIND_CALL, on_list_models
    FLAG "--device-login", KIND_ON, ARGS.device_login
    FLAG "--redeem", KIND_TEXT, ARGS.redeem
    FLAG "--ref", KIND_TEXT, ARGS.referral_code
    FLAG "--src", KIND_TEXT, ARGS.signup_src
    FLAG "--thinking", KIND_CALL, on_thinking
    FLAG "--mode", KIND_CALL, on_mode
    FLAG "--tui-mode", KIND_CALL, on_tui_mode
    FLAG "--use-theme", KIND_CALL, on_use_theme
    dq 0

; word lists: "|" separated, for in_words
STRDEF words_import, "claude|codex|opencode"
STRDEF words_thinking, "off|minimal|low|medium|high|xhigh|max"
STRDEF words_tier_off, "off|standard|auto|default"
STRDEF words_tier, "fast|ultrafast|priority|flex"
STRDEF words_mode, "text|json|rpc|acp"
STRDEF words_tui_mode, "regular|fullscreen"
STRDEF words_with_subagents, "coordinator|tutorial"

section .text

; Registers of args_parse and of every on_* function:
;   rbx = next argument (STR*), r12 = end of the arguments
;   r13, r14 = the current argument; r15 = g_args

; args_parse: parse a command line into g_args. Texts are not copied.
; in  rdi = array of STR, rsi = count       out rax = g_args
FUNC args_parse
    ENTER 32
    mov rbx, rdi
    mov r12, rsi
    shl r12, 4
    add r12, rdi
    lea r15, [g_args]
    mov [L(0)], rsi
    mov rdi, r15
    mov esi, ARGS_size
    call mem_zero
    mov [r15 + ARGS.raw], rbx
    mov rax, [L(0)]
    mov [r15 + ARGS.raw_count], rax
.next:
    cmp rbx, r12
    jae .checks
    mov r13, [rbx + STR.ptr]
    mov r14, [rbx + STR.len]
    add rbx, STR_size
    test r14, r14
    jz .positional
    cmp byte [r13], '-'
    jne .positional
    cmp r14, 2
    jne .lookup
    cmp byte [r13 + 1], '-'
    je .rest
.lookup:
    lea r8, [flags]
.flag:
    mov rdx, [r8]
    test rdx, rdx
    jz .unknown
    mov rdi, r13
    mov rsi, r14
    mov rcx, [r8 + 8]
    call str_eq                     ; keeps r8
    test eax, eax
    jnz .found
    add r8, 32
    jmp .flag
.found:
    mov rax, [r8 + 16]
    mov rcx, [r8 + 24]
    cmp eax, KIND_ON
    je .on
    cmp eax, KIND_CALL
    je .call
    cmp rbx, r12                    ; the others need a value
    jae .no_value
    mov rsi, [rbx + STR.ptr]
    mov rdx, [rbx + STR.len]
    add rbx, STR_size
    lea rdi, [r15 + rcx]
    cmp eax, KIND_LIST
    je .list
    cmp eax, KIND_COMMAS
    je .commas
    cmp eax, KIND_NAMES
    je .names
    cmp eax, KIND_FILLED
    jne .text
    xor eax, eax
    test rdx, rdx
    cmovz rsi, rax                  ; empty: unset
.text:
    mov [rdi + STR.ptr], rsi
    mov [rdi + STR.len], rdx
    jmp .next
.on:
    mov byte [r15 + rcx], 1
    jmp .next
.call:
    call rcx
    jmp .next
.list:
    call buf_str
    jmp .next
.commas:
    mov ecx, 1
    call split_commas
    jmp .next
.names:
    xor ecx, ecx
    call split_commas
    jmp .next
.no_value:
    call no_value
    jmp .next
.positional:
    call add_positional
    jmp .next
.rest:                              ; everything behind "--" is a message or @file
    cmp rbx, r12
    jae .checks
    mov r13, [rbx + STR.ptr]
    mov r14, [rbx + STR.len]
    add rbx, STR_size
    call add_positional
    jmp .rest
.unknown:
    cmp r14, 2
    jb .unknown_short
    cmp byte [r13 + 1], '-'
    jne .unknown_short
    call on_long
    jmp .next
.unknown_short:
    ERRF "Unknown option: %s", r13, r14
    call add_error
    jmp .next

.checks:                            ; combinations that cannot work
    mov al, [r15 + ARGS.continue_session]
    or al, [r15 + ARGS.resume]
    movzx eax, al
    or rax, [r15 + ARGS.session + STR.ptr]
    or rax, [r15 + ARGS.session_id + STR.ptr]
    or rax, [r15 + ARGS.fork + STR.ptr]
    mov rbx, rax                    ; a session was chosen
    cmp byte [r15 + ARGS.fresh], 0
    je .import
    or rax, [r15 + ARGS.import_source + STR.ptr]
    jz .import
    ERRF "--new cannot be combined with a session selection."
    call add_error
.import:
    cmp qword [r15 + ARGS.import_source + STR.ptr], 0
    je .out
    movzx eax, byte [r15 + ARGS.no_session]
    or rax, rbx
    or rax, [r15 + ARGS.messages + BUF.len]
    or rax, [r15 + ARGS.file_args + BUF.len]
    jz .out
    ERRF "Choose a history with --import before sending messages or selecting another session."
    call add_error
.out:
    mov rax, r15
    LEAVE

; add_diagnostic: keep the text of g_err.  in edi = 1 error, 0 warning
PRIV add_diagnostic
    push rbx
    push rbp
    sub rsp, ARGDIAG_size + 8
    mov ebx, edi
    lea rdi, [arena_perm]
    lea rsi, [g_err]
    call buf_dup
    mov [rsp + ARGDIAG.is_error], rbx
    mov [rsp + ARGDIAG.text + STR.ptr], rax
    mov [rsp + ARGDIAG.text + STR.len], rdx
    add [r15 + ARGS.errors], rbx
    lea rdi, [r15 + ARGS.diagnostics]
    mov rsi, rsp
    mov edx, ARGDIAG_size
    call buf_append
    add rsp, ARGDIAG_size + 8
    pop rbp
    pop rbx
    ret
PRIV add_error
    mov edi, 1
    jmp add_diagnostic
PRIV add_warning
    xor edi, edi
    jmp add_diagnostic

; add_positional: the current argument is a message, or a file when it starts with "@"
PRIV add_positional
    lea rdi, [r15 + ARGS.messages]
    mov rsi, r13
    mov rdx, r14
    test rdx, rdx
    jz buf_str
    cmp byte [rsi], '@'
    jne buf_str
    lea rdi, [r15 + ARGS.file_args]
    inc rsi
    dec rdx
    jmp buf_str

PRIV no_value
    ERRF "Option %s requires a value", r13, r14
    jmp add_error

; peek_plain: is there a next argument that does not start with "-"?  out ZF clear if so
PRIV peek_plain
    xor eax, eax
    cmp rbx, r12
    jae .no
    inc eax
    cmp qword [rbx + STR.len], 0
    je .out
    mov rcx, [rbx + STR.ptr]
    cmp byte [rcx], '-'
    jne .out
.no:
    xor eax, eax
.out:
    test eax, eax
    ret

; take: the next argument  out rsi, rdx = its text (also left in r13, r14)
PRIV take
    mov rsi, [rbx + STR.ptr]
    mov rdx, [rbx + STR.len]
    add rbx, STR_size
    mov r13, rsi
    mov r14, rdx
    ret

; put: in rdi = STR*, rsi, rdx = text
PRIV put
    mov [rdi + STR.ptr], rsi
    mov [rdi + STR.len], rdx
    ret

; in_words: in rdi, rsi = text, rdx, rcx = "a|b|c", r8d = 1 to ignore ASCII case
; out ZF clear when the text is one of the words
PRIV in_words
    push rbx
    push r12
    push r13
    push r14
    push r15
    mov r12, rdi
    mov r13, rsi
    mov rbx, rdx
    mov r14, rcx
    mov r15d, r8d
.next:
    mov rdi, rbx
    mov rsi, r14
    mov edx, '|'
    call str_find_byte
    test rax, rax
    cmovs rax, r14
    push rax
    sub rsp, 8
    mov rdi, r12
    mov rsi, r13
    mov rdx, rbx
    mov rcx, rax
    lea rax, [str_eq]
    lea r8, [str_eq_ci]
    test r15d, r15d
    cmovnz rax, r8
    call rax
    add rsp, 8
    pop rcx
    test eax, eax
    jnz .out
    inc rcx
    cmp rcx, r14
    jae .none
    add rbx, rcx
    sub r14, rcx
    jmp .next
.none:
    xor eax, eax
.out:
    test eax, eax
    pop r15
    pop r14
    pop r13
    pop r12
    pop rbx
    ret

; split_commas: replace a list by the trimmed parts of a comma separated text.
; in  rdi = BUF*, rsi, rdx = text, ecx = 1 to keep empty parts
PRIV split_commas
    push rbx
    push r12
    push r13
    push r14
    push r15
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    mov r14d, ecx
    mov qword [rbx + BUF.len], 0
.next:
    mov rdi, r12
    mov rsi, r13
    mov edx, ','
    call str_find_byte
    mov r15, rax
    test rax, rax
    cmovs rax, r13
    mov rdi, r12
    mov rsi, rax
    call str_trim_js
    test rdx, rdx
    jnz .keep
    test r14d, r14d
    jz .skip
.keep:
    mov rdi, rbx
    mov rsi, rax
    call buf_str
.skip:
    test r15, r15
    js .out
    lea r12, [r12 + r15 + 1]
    sub r13, r15
    dec r13
    jmp .next
.out:
    pop r15
    pop r14
    pop r13
    pop r12
    pop rbx
    ret

; ---- flags with rules of their own ----

PRIV on_import                      ; the source may follow
    LSTR rsi, rdx, ""
    cmp rbx, r12
    jae .put
    mov rdi, [rbx + STR.ptr]
    mov rsi, [rbx + STR.len]
    lea rdx, [words_import]
    mov ecx, words_import_len
    mov r8d, 1
    call in_words
    LSTR rsi, rdx, ""
    test eax, eax
    jz .put
    call take
.put:
    lea rdi, [r15 + ARGS.import_source]
    jmp put

PRIV on_tutorial
    LSTR rsi, rdx, "tutorial"
    lea rdi, [r15 + ARGS.agent]
    call put
    jmp with_subagents

PRIV with_subagents                 ; unless --no-subagents came before
    cmp byte [r15 + ARGS.no_subagents], 0
    jne .out
    mov byte [r15 + ARGS.subagents], 1
.out:
    ret

PRIV on_agent
    call peek_plain
    jz .missing
    call take
    xor eax, eax
    test rdx, rdx
    cmovz rsi, rax
    lea rdi, [r15 + ARGS.agent]
    call put
    mov rdi, r13
    mov rsi, r14
    lea rdx, [words_with_subagents]
    mov ecx, words_with_subagents_len
    mov r8d, 1
    call in_words
    jnz with_subagents
    ret
.missing:
    ERRF "--agent requires an agent name (e.g. coordinator)"
    jmp add_error

PRIV on_fast
    LSTR rsi, rdx, "fast"
    lea rdi, [r15 + ARGS.service_tier]
    jmp put

PRIV on_service_tier
    call peek_plain
    jz .missing
    call take
    push rbx
    push r12
    sub rsp, 8
    ; the value, trimmed and lowered
    mov rdi, r13
    mov rsi, r14
    call str_trim_js
    mov rbx, rax
    mov r12, rdx
    mov rdi, rax
    mov rsi, rdx
    lea rdx, [words_tier_off]
    mov ecx, words_tier_off_len
    mov r8d, 1
    call in_words
    LSTR rsi, rdx, "off"
    test eax, eax
    jnz .set
    mov rdi, rbx
    mov rsi, r12
    lea rdx, [words_tier]
    mov ecx, words_tier_len
    mov r8d, 1
    call in_words
    jz .invalid
    sub rsp, BUF_size + 8
    mov qword [rsp + BUF.ptr], 0
    mov qword [rsp + BUF.len], 0
    mov qword [rsp + BUF.cap], 0
    mov rdi, rsp
    mov rsi, rbx
    mov rdx, r12
    call str_lower
    lea rdi, [arena_perm]
    mov rsi, rsp
    call buf_dup
    mov rbx, rax
    mov r12, rdx
    mov rdi, rsp
    call buf_free
    add rsp, BUF_size + 8
    mov rsi, rbx
    mov rdx, r12
.set:
    lea rdi, [r15 + ARGS.service_tier]
    call put
    jmp .out
.invalid:
    ERRF 'Invalid --service-tier "%s" (expected off, fast, ultrafast, priority, or flex)', r13, r14
    call add_error
.out:
    add rsp, 8
    pop r12
    pop rbx
    ret
.missing:
    ERRF "--service-tier requires off, fast, ultrafast, priority, or flex"
    jmp add_error

PRIV on_max_depth
    call peek_plain
    jz .missing
    call take
    mov rdi, r13
    mov rsi, r14
    test rsi, rsi
    jz .invalid
    cmp byte [rdi], '+'             ; Rust's parse takes a leading plus
    jne .parse
    inc rdi
    dec rsi
.parse:
    call str_to_u64
    test edx, edx
    jz .invalid
    mov ecx, 0xffffffff
    cmp rax, rcx
    ja .invalid
    mov [r15 + ARGS.max_subagent_depth], rax
    mov byte [r15 + ARGS.has_max_depth], 1
    ret
.invalid:
    ERRF 'Invalid --max-subagent-depth "%s" (expected non-negative integer)', r13, r14
    jmp add_error
.missing:
    ERRF "--max-subagent-depth requires a non-negative integer"
    jmp add_error

PRIV on_coordinator
    call peek_plain
    jz .missing
    call take
    lea rdi, [r15 + ARGS.coordinator]
    call put
    mov byte [r15 + ARGS.subagents], 1
    ret
.missing:
    ERRF "--coordinator requires a profile name"
    jmp add_error

PRIV on_auto_hot_reload
    LSTR rsi, rdx, "auto"
    lea rdi, [r15 + ARGS.hot_reload_policy]
    jmp put

; canonical: look a value up in a table of {alias, name} STR pairs, after trimming and
; without case.  in rdi, rsi = value, rdx = table  out rax, rdx = name; 0 when unknown
PRIV canonical
    push rbx
    push r12
    push r13
    mov rbx, rdx
    call str_trim_js
    mov r12, rax
    mov r13, rdx
.next:
    mov rdx, [rbx]
    test rdx, rdx
    jz .none
    mov rcx, [rbx + 8]
    mov rdi, r12
    mov rsi, r13
    call str_eq_ci
    test eax, eax
    jnz .found
    add rbx, 32
    jmp .next
.found:
    mov rax, [rbx + 16]
    mov rdx, [rbx + 24]
    jmp .out
.none:
    xor eax, eax
    xor edx, edx
.out:
    pop r13
    pop r12
    pop rbx
    ret

PRIV on_hot_reload_policy
    call peek_plain
    jz .missing
    call take
    mov rdi, r13
    mov rsi, r14
    lea rdx, [policy_names]
    call canonical
    test rax, rax
    jz .invalid
    mov rsi, rax
    lea rdi, [r15 + ARGS.hot_reload_policy]
    jmp put
.invalid:
    ERRF 'Invalid --hot-reload-policy "%s" (expected ask, auto, or deny)', r13, r14
    jmp add_error
.missing:
    ERRF "--hot-reload-policy requires ask, auto, or deny"
    jmp add_error

PRIV on_permission_mode
    call peek_plain
    jz .missing
    call take
    mov rdi, r13
    mov rsi, r14
    lea rdx, [mode_names]
    call canonical
    test rax, rax
    jz .invalid
    mov rsi, r13                    ; kept as it was typed
    mov rdx, r14
    lea rdi, [r15 + ARGS.permission_mode]
    jmp put
.invalid:
    ERRF 'Invalid --permission-mode "%s" (expected unrestricted, ask, auto, or read-only)', r13, r14
    jmp add_error
.missing:
    ERRF "--permission-mode requires unrestricted, ask, auto, or read-only"
    jmp add_error

; args_spend_limit: check a spending limit: dollars such as 5, 0.50 or $5, or off.
; in  rdi, rsi = text       out rax = 1 and xmm0 = dollars; 0 for no limit; -E_MSG
FUNC args_spend_limit
    ENTER
    call str_trim_js
    mov rbx, rax
    mov r12, rdx
    test rdx, rdx
    jz .off
    mov rdi, rax
    mov rsi, rdx
    LSTR rdx, rcx, "off"
    call str_eq_ci
    test eax, eax
    jnz .off
    mov rdi, rbx
    mov rsi, r12
    cmp byte [rdi], '$'
    jne .digits
    inc rdi
    dec rsi
.digits:
    lea rcx, [rdi + rsi]
    mov rax, rdi
.digit:
    cmp rax, rcx
    jae .number
    movzx edx, byte [rax]
    inc rax
    cmp dl, '.'
    je .digit
    sub edx, '0'
    cmp edx, 10
    jb .digit
    jmp .bad
.number:
    call str_to_f64
    test eax, eax
    jz .bad
    xorpd xmm1, xmm1
    ucomisd xmm0, xmm1
    jbe .bad
    movq rax, xmm0
    shr rax, 52
    cmp eax, 0x7ff
    je .bad
    mov eax, 1
    LEAVE
.off:
    xor eax, eax
    LEAVE
.bad:
    ERRF '"%s" is not a spending limit. Use a number of dollars such as 5 or 0.50, or off.', rbx, r12
    LEAVE

; args_check: refuse session flags that cannot go together, ids that could name a path and
; empty names (Session::validate and the checks around it in run_args).
; in  rdi = ARGS*           out rax = 0 / -E_MSG
FUNC args_check
    ENTER BUF_size + 8
    mov r15, rdi
    lea r14, [L(0)]
    mov qword [r14 + BUF.ptr], 0
    mov qword [r14 + BUF.len], 0
    mov qword [r14 + BUF.cap], 0
    ; the flags that conflict, as "--session, --continue"
    cmp qword [r15 + ARGS.session + STR.len], 0
    je .continue
    LSTR rsi, rdx, "--session"
    call .conflict
.continue:
    cmp byte [r15 + ARGS.continue_session], 0
    je .resume
    LSTR rsi, rdx, "--continue"
    call .conflict
.resume:
    cmp byte [r15 + ARGS.resume], 0
    je .id
    LSTR rsi, rdx, "--resume"
    call .conflict
.id:
    mov r12, [r14 + BUF.len]        ; the list that counts for --session-id
    cmp byte [r15 + ARGS.no_session], 0
    je .fork
    LSTR rsi, rdx, "--no-session"
    call .conflict
.fork:
    cmp qword [r15 + ARGS.fork + STR.len], 0
    je .session_id
    mov rdx, [r14 + BUF.len]
    test rdx, rdx
    jz .session_id
    mov rcx, [r14 + BUF.ptr]
    ERRF "Error: --fork cannot be combined with %s", rcx, rdx
    jmp .out
.session_id:
    cmp qword [r15 + ARGS.session_id + STR.ptr], 0
    je .name
    test r12, r12
    jz .check_id
    mov rcx, [r14 + BUF.ptr]
    ERRF "Error: --session-id cannot be combined with %s", rcx, r12
    jmp .out
.check_id:
    mov rdi, [r15 + ARGS.session_id + STR.ptr]
    mov rsi, [r15 + ARGS.session_id + STR.len]
    call args_check_id
    test eax, eax
    jnz .name
    ERRF "Error: Session id must be non-empty, contain only alphanumeric characters, '-', '_', and '.', and start and end with an alphanumeric character"
    jmp .out
.name:
    mov rdi, [r15 + ARGS.name + STR.ptr]
    test rdi, rdi
    jz .fine
    mov rsi, [r15 + ARGS.name + STR.len]
    call str_trim_js
    test rdx, rdx
    jnz .fine
    ERRF "Error: --name requires a non-empty value"
    jmp .out
.fine:
    xor eax, eax
.out:
    mov rbx, rax
    mov rdi, r14
    call buf_free
    mov rax, rbx
    LEAVE
.conflict:                          ; rsi, rdx = flag
    push rsi
    push rdx
    cmp qword [r14 + BUF.len], 0
    je .first
    LSTR rsi, rdx, ", "
    mov rdi, r14
    call buf_append
.first:
    pop rdx
    pop rsi
    mov rdi, r14
    jmp buf_append

; args_check_id: may this text be a session id? It becomes part of a file name.
; in  rdi, rsi = text       out eax = 1 / 0
FUNC args_check_id
    test rsi, rsi
    jz .no
    movzx ecx, byte [rdi]
    call .alnum
    jnc .no
    movzx ecx, byte [rdi + rsi - 1]
    call .alnum
    jnc .no
.next:
    movzx ecx, byte [rdi]
    cmp cl, '-'
    je .fine
    cmp cl, '_'
    je .fine
    cmp cl, '.'
    je .fine
    call .alnum
    jnc .no
.fine:
    inc rdi
    dec rsi
    jnz .next
    mov eax, 1
    ret
.no:
    xor eax, eax
    ret
.alnum:                             ; carry set when cl is an ASCII letter or digit
    lea eax, [rcx - '0']
    cmp eax, 10
    jb .is
    mov eax, ecx
    or eax, 32
    sub eax, 'a'
    cmp eax, 26
.is:
    ret

; args_interactive: would this invocation open the terminal interface?
; in  rdi = ARGS*           out eax = 1 / 0
FUNC args_interactive
    push rbx
    mov rbx, rdi
    cmp byte [rbx + ARGS.print], 0
    jne .no
    mov rdi, [rbx + ARGS.mode + STR.ptr]
    mov rsi, [rbx + ARGS.mode + STR.len]
    test rdi, rdi
    jz .terminal
    LSTR rdx, rcx, "rpc"
    call str_eq
    test eax, eax
    jnz .no
    mov rdi, [rbx + ARGS.mode + STR.ptr]
    mov rsi, [rbx + ARGS.mode + STR.len]
    LSTR rdx, rcx, "json"
    call str_eq
    test eax, eax
    jnz .no
.terminal:
    xor edi, edi
    call sys_isatty
    test eax, eax
    jz .out
    mov edi, 1
    call sys_isatty
.out:
    pop rbx
    ret
.no:
    xor eax, eax
    pop rbx
    ret

; args_permission_mode: canonical name of a permission mode, aliases included.
; in  rdi, rsi = text       out rax, rdx = "unrestricted", "ask", "auto" or "read-only"; 0
FUNC args_permission_mode
    lea rdx, [mode_names]
    jmp canonical

PRIV on_spend_limit
    call peek_plain
    jnz .value
    cmp rbx, r12                    ; a negative number is a value, and then a wrong one
    jae .missing
    mov rdi, [rbx + STR.ptr]
    mov rsi, [rbx + STR.len]
    call str_to_f64
    test eax, eax
    jz .missing
.value:
    call take
    mov rdi, r13
    mov rsi, r14
    call args_spend_limit
    JERR .invalid
    mov rsi, r13
    mov rdx, r14
    lea rdi, [r15 + ARGS.spend_limit]
    jmp put
.invalid:
    mov rcx, [g_err + BUF.ptr]
    mov rdx, [g_err + BUF.len]
    ERRF "--spend-limit: %s", rcx, rdx
    jmp add_error
.missing:
    ERRF "--spend-limit requires an amount in dollars, or off"
    jmp add_error

PRIV on_reload_handoff
    call peek_plain
    jz .missing
    call take
    lea rdi, [r15 + ARGS.reload_handoff]
    jmp put
.missing:
    ERRF "--reload-handoff requires a file path"
    jmp add_error

PRIV on_api_key
    cmp rbx, r12
    jae no_value
    call take
    test rdx, rdx
    jz .empty
    lea rdi, [r15 + ARGS.api_key]
    jmp put
.empty:
    ERRF "--api-key requires a value"
    jmp add_error

PRIV on_tools
    cmp rbx, r12
    jae no_value
    call take
    mov byte [r15 + ARGS.tool_allowlist], 1
    lea rdi, [r15 + ARGS.tools]
    xor ecx, ecx
    jmp split_commas

PRIV on_approve
    mov byte [r15 + ARGS.trust], 1
    ret
PRIV on_no_approve
    mov byte [r15 + ARGS.trust], 2
    ret

PRIV on_name
    cmp rbx, r12
    jae .missing
    call take
    lea rdi, [r15 + ARGS.name]
    jmp put
.missing:
    ERRF "--name requires a value"
    jmp add_error

PRIV on_print                       ; a message may follow, unless it looks like a flag
    mov byte [r15 + ARGS.print], 1
    cmp rbx, r12
    jae .out
    mov rdi, [rbx + STR.ptr]
    mov rsi, [rbx + STR.len]
    test rsi, rsi
    jz .message
    cmp byte [rdi], '@'
    je .out
    cmp byte [rdi], '-'
    jne .message
    LSTR rdx, rcx, "---"
    call str_starts
    test eax, eax
    jz .out
.message:
    call take
    lea rdi, [r15 + ARGS.messages]
    jmp buf_str
.out:
    ret

PRIV on_list_models
    mov byte [r15 + ARGS.list_models], 1
    xor esi, esi
    xor edx, edx
    call peek_plain
    jz .put
    cmp qword [rbx + STR.len], 0
    je .take
    mov rcx, [rbx + STR.ptr]
    cmp byte [rcx], '@'
    je .put
.take:
    call take
.put:
    lea rdi, [r15 + ARGS.list_query]
    jmp put

PRIV on_thinking
    cmp rbx, r12
    jae no_value
    call take
    mov rdi, r13
    mov rsi, r14
    lea rdx, [words_thinking]
    mov ecx, words_thinking_len
    xor r8d, r8d
    call in_words
    jz .invalid
    mov rsi, r13
    mov rdx, r14
    lea rdi, [r15 + ARGS.thinking]
    jmp put
.invalid:
    ERRF 'Invalid thinking level "%s". Valid values: off, minimal, low, medium, high, xhigh, max', r13, r14
    jmp add_warning

PRIV on_mode
    call peek_plain
    jz .missing
    call take
    mov rdi, r13
    mov rsi, r14
    lea rdx, [words_mode]
    mov ecx, words_mode_len
    xor r8d, r8d
    call in_words
    jz .invalid
    mov rsi, r13
    mov rdx, r14
    lea rdi, [r15 + ARGS.mode]
    jmp put
.invalid:
    ERRF 'Invalid mode "%s". Valid values: text, json, rpc', r13, r14
    jmp add_error
.missing:
    ERRF "--mode requires text, json, or rpc"
    jmp add_error

PRIV on_tui_mode
    call peek_plain
    jz .missing
    call take
    mov rdi, r13
    mov rsi, r14
    lea rdx, [words_tui_mode]
    mov ecx, words_tui_mode_len
    xor r8d, r8d
    call in_words
    jz .invalid
    mov rsi, r13
    mov rdx, r14
    lea rdi, [r15 + ARGS.tui_mode]
    jmp put
.invalid:
    ERRF 'Invalid TUI mode "%s". Valid values: regular, fullscreen', r13, r14
    jmp add_error
.missing:
    ERRF "--tui-mode requires regular or fullscreen"
    jmp add_error

PRIV on_use_theme
    call peek_plain
    jz .missing
    call take
    lea rdi, [r15 + ARGS.use_theme]
    jmp put
.missing:
    ERRF "--use-theme requires a theme name"
    jmp add_error

; on_long: --import=SOURCE, or a flag that an extension may know: --name, --name=value or
; --name value.
PRIV on_long
    ENTER 48
    ; ENTER saved the shared registers but LEAVE restores rbx, so the caller's position is
    ; advanced through the frame when a value is taken
    mov rdi, r13
    mov rsi, r14
    LSTR rdx, rcx, "--import="
    call str_starts
    test eax, eax
    jz .flag
    add r13, 9
    sub r14, 9
    mov rdi, r13
    mov rsi, r14
    lea rdx, [words_import]
    mov ecx, words_import_len
    mov r8d, 1
    call in_words
    jz .bad_import
    mov [r15 + ARGS.import_source + STR.ptr], r13
    mov [r15 + ARGS.import_source + STR.len], r14
    LEAVE
.bad_import:
    ERRF "Use --import with claude, codex or opencode."
    call add_error
    LEAVE
.flag:
    add r13, 2
    sub r14, 2
    mov [L(0)], r13
    mov [L(8)], r14
    mov qword [L(16)], 0            ; value
    mov qword [L(24)], 0
    mov rdi, r13
    mov rsi, r14
    mov edx, '='
    call str_find_byte
    test rax, rax
    js .separate
    mov [L(8)], rax
    lea rcx, [r13 + rax + 1]
    mov [L(16)], rcx
    sub r14, rax
    dec r14
    mov [L(24)], r14
    jmp .store
.separate:
    call peek_plain
    jz .store
    mov rsi, [rbx + STR.ptr]
    mov rdx, [rbx + STR.len]
    test rdx, rdx
    jz .value
    cmp byte [rsi], '@'
    je .store
.value:
    mov [L(16)], rsi
    mov [L(24)], rdx
    add qword [rbp - 8], STR_size   ; the saved rbx
.store:                             ; a repeated flag keeps its place, the last value wins
    mov r12, [r15 + ARGS.unknown_flags + BUF.ptr]
    mov r14, [r15 + ARGS.unknown_flags + BUF.len]
    add r14, r12
.row:
    cmp r12, r14
    jae .append
    mov rdi, [r12]
    mov rsi, [r12 + 8]
    mov rdx, [L(0)]
    mov rcx, [L(8)]
    call str_eq
    test eax, eax
    jnz .replace
    add r12, 32
    jmp .row
.replace:
    mov rax, [L(16)]
    mov [r12 + 16], rax
    mov rax, [L(24)]
    mov [r12 + 24], rax
    LEAVE
.append:
    lea rdi, [r15 + ARGS.unknown_flags]
    lea rsi, [L(0)]
    mov edx, 32
    call buf_append
    LEAVE

section .rodata
%macro ALIAS 2
    [section .rodata.own]
%%a: db %1
%%b: db %2
%%c:
    __SECT__
    dq %%a, %%b - %%a, %%b, %%c - %%b
%endmacro
align 8
policy_names:
    ALIAS "ask", "ask"
    ALIAS "prompt", "ask"
    ALIAS "confirm", "ask"
    ALIAS "auto", "auto"
    ALIAS "allow", "auto"
    ALIAS "always", "auto"
    ALIAS "deny", "deny"
    ALIAS "off", "deny"
    ALIAS "never", "deny"
    dq 0
mode_names:
    ALIAS "unrestricted", "unrestricted"
    ALIAS "off", "unrestricted"
    ALIAS "bypass", "unrestricted"
    ALIAS "ask", "ask"
    ALIAS "prompt", "ask"
    ALIAS "confirm", "ask"
    ALIAS "auto", "auto"
    ALIAS "classifier", "auto"
    ALIAS "smart", "auto"
    ALIAS "read-only", "read-only"
    ALIAS "readonly", "read-only"
    ALIAS "read_only", "read-only"
    dq 0

section .rodata
; the flags that take a value (takes_a_value in ../src/lib.rs), each between spaces
valued: db " "
    db "--api-key "
    db "--append-system-prompt "
    db "--exclude-tools "
    db "--export "
    db "--extension "
    db "--fork "
    db "--model "
    db "--models "
    db "--prompt-template "
    db "--provider "
    db "--redeem "
    db "--ref "
    db "--session "
    db "--session-dir "
    db "--session-id "
    db "--skill "
    db "--src "
    db "--system-prompt "
    db "--theme "
    db "--thinking "
    db "--tools "
    db "--agent "
    db "--hot-reload-policy "
    db "--max-subagent-depth "
    db "--mode "
    db "--name "
    db "--permission-mode "
    db "--reload-handoff "
    db "--service-tier "
    db "--spend-limit "
    db "--tui-mode "
    db "--use-theme "
valued_len equ $ - valued
section .bss
unknown_text:  resb BUF_size
unknown_error: resb BUF_size
section .text

; args_unknown_flags: refuse the flags no extension registered, as extensions.rs does.
; out rax = 0 / -E_MSG
FUNC args_unknown_flags
    ENTER 32
    xor r15d, r15d                  ; unknown ones
    mov r12, [g_args + ARGS.unknown_flags + BUF.ptr]
    mov r14, r12
    add r14, [g_args + ARGS.unknown_flags + BUF.len]
.row:
    cmp r12, r14
    jae .told
    ; "--model=x" reads as an extension's flag; the plain "--model" never gets here
    mov qword [unknown_text + BUF.len], 0
    lea rbx, [unknown_text]
    BFMT rbx, " --%s ", qword [r12], qword [r12 + 8]
    lea rdi, [valued]
    mov esi, valued_len
    mov rdx, [unknown_text + BUF.ptr]
    mov rcx, [unknown_text + BUF.len]
    call str_find
    test rax, rax
    js .unknown
    lea rbx, [unknown_error]
    call .line
    BFMT rbx, "Error: write --%s followed by a space and the value, not --%s=value", qword [r12], qword [r12 + 8], qword [r12], qword [r12 + 8]
    jmp .next
.unknown:
    inc r15
.next:
    add r12, 32
    jmp .row
.told:
    test r15, r15
    jz .all
    lea rbx, [unknown_error]
    call .line
    LSTR rsi, rdx, "Error: Unknown option: "
    cmp r15, 1
    je .noun
    LSTR rsi, rdx, "Error: Unknown options: "
.noun:
    mov rdi, rbx
    call buf_append
    mov r12, [g_args + ARGS.unknown_flags + BUF.ptr]
    xor r13d, r13d
.name:
    cmp r12, r14
    jae .all
    mov qword [unknown_text + BUF.len], 0
    lea rbx, [unknown_text]
    BFMT rbx, " --%s ", qword [r12], qword [r12 + 8]
    lea rdi, [valued]
    mov esi, valued_len
    mov rdx, [unknown_text + BUF.ptr]
    mov rcx, [unknown_text + BUF.len]
    call str_find
    test rax, rax
    jns .named
    lea rbx, [unknown_error]
    test r13, r13
    jz .first
    mov rdi, rbx
    LSTR rsi, rdx, ", "
    call buf_append
.first:
    inc r13
    BFMT rbx, "--%s", qword [r12], qword [r12 + 8]
.named:
    add r12, 32
    jmp .name
.all:
    xor eax, eax
    mov r12, [unknown_error + BUF.ptr]
    mov r13, [unknown_error + BUF.len]
    test r13, r13
    jz .out
    ERRF "%s", r12, r13
.out:
    LEAVE
.line:                              ; a new line, unless it is the first
    cmp qword [rbx + BUF.len], 0
    je .same
    sub rsp, 8
    mov rdi, rbx
    mov esi, 10
    call buf_byte
    add rsp, 8
.same:
    ret
