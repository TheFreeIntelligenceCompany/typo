; Module "policy": permission modes and rules (permissions.rs), the verdict on a tool call,
; and the answers the user has given. The asynchronous way through it (hooks, classifier,
; question, then the tool) is policy_gate.asm.
%include "src/policy.inc"
API pol_hooks_load, pol_hook_warnings, pol_problems
API scfg_cwd

section .bss
alignb 8
pol_said:       resb STR_size       ; why the last verdict was not "allow"
pol_cause:      resq 1              ; CAUSE_* of a question
pol_override:   resq 1              ; mode chosen with /permissions + 1, 0 none
pol_loaded:     resq 1
pol:            resb POL_size
arena_pol:      resb ARENA_size     ; what the loaded rules are made of; follows pol
other:          resb POL_size + ARENA_size  ; the rules that are not in use (typo mcp serve)
arena_keep:     resb ARENA_size     ; what lives as long as the process
tmp_text:       resb BUF_size

section .rodata
align 8
%macro TEXT 1
    [section .rodata.str]
    %%s: db %1
    %%e: db 0
    __SECT__
    dq %%s, %%e - %%s
%endmacro
; by MODE_*
pol_mode_values:
mode_values:
    TEXT "unrestricted"
    TEXT "auto"
    TEXT "ask"
    TEXT "read-only"
pol_mode_named:
mode_named:
    TEXT "Run freely (unrestricted)"
    TEXT "Ask when risky (auto)"
    TEXT "Ask me first (ask)"
    TEXT "Look only (read-only)"

section .text

; parse_mode: in rdi, rsi = text    out rax = MODE_*, or -1
FUNC pol_parse_mode
    ENTER
    call str_trim_js
    mov rdi, rax
    mov rsi, rdx
    call pol_lower
    mov r12, rax
    mov r13, rdx
    mov r14d, MODE_FREE
    ISWORD r12, r13, "unrestricted|off|bypass"
    jnz .found
    mov r14d, MODE_ASK
    ISWORD r12, r13, "ask|prompt|confirm"
    jnz .found
    mov r14d, MODE_AUTO
    ISWORD r12, r13, "auto|classifier|smart"
    jnz .found
    mov r14d, MODE_RO
    ISWORD r12, r13, "read-only|readonly|read_only"
    jnz .found
    mov rax, -1
    LEAVE
.found:
    mov rax, r14
    LEAVE

; keep: a copy that lives as long as the loaded rules.  in rdi, rsi      out rax, rdx
PRIV keep
    mov rdx, rsi
    mov rsi, rdi
    lea rdi, [arena_pol]
    jmp arena_dup

; warn: add a sentence to the warnings.  in rdi, rsi = text
PRIV warn
    ENTER
    call keep
    mov rsi, rax
    lea rdi, [pol + POL.warnings]
    call buf_str
    LEAVE

; tighten: mode = the stricter of it and rdi
PRIV tighten
    cmp rdi, [pol + POL.mode]
    jle .out
    mov [pol + POL.mode], rdi
.out:
    ret

; read_rules: a rules file.  in rdi, rsi = path (NUL-terminated)
; out rax = its root node (an empty object when there is none), or 0 with rdx, rcx = why it
; could not be read
PRIV read_rules
    ENTER STAT_size + 16
    mov r12, rdi
    mov r13, rsi
    lea rdx, [L(0)]
    call file_stat
    test rax, rax
    jns .there
    cmp rax, -ENOENT
    je .missing
    cmp rax, -ENOTDIR
    je .missing
    jmp .error
.there:
    mov eax, [L(0) + STAT.mode]
    and eax, S_IFMT
    cmp eax, S_IFREG
    jne .special
    lea rdi, [arena_pol]
    mov rsi, r12
    mov rdx, r13
    call json_parse_file
    test rax, rax
    js .error
    LEAVE
.special:
    LSTR rdx, rcx, "not a regular file"
    xor eax, eax
    LEAVE
.error:
    cmp rax, -E_UTF8
    jne .words
    LSTR rdx, rcx, "not UTF-8 text; fix or delete it"
    xor eax, eax
    LEAVE
.words:
    mov rdi, rax
    call err_text
    mov rdi, rax
    mov rsi, rdx
    call keep
    mov rcx, rdx
    mov rdx, rax
    xor eax, eax
    LEAVE
.missing:
    lea rdi, [arena_pol]
    call json_new_obj
    LEAVE

; broken: a rules file that cannot be understood may hold deny rules, so every tool is
; refused.  in rdi, rsi = path; rdx, rcx = the problem
PRIV broken
    ENTER 48
    mov r12, rdi
    mov r13, rsi
    mov r14, rdx
    mov r15, rcx
    mov qword [tmp_text + BUF.len], 0
    lea rbx, [tmp_text]
    BFMT rbx, "%s could not be read (%s), so every tool is refused. Fix it, then run /permissions reload or start Typo again.", r12, r13, r14, r15
    mov rdi, [tmp_text + BUF.ptr]
    mov rsi, [tmp_text + BUF.len]
    call keep
    mov [pol + POL.broken + STR.ptr], rax
    mov [pol + POL.broken + STR.len], rdx
    LEAVE

; a `deny` or `ask` entry that could never apply would leave open what the user meant to
; close.  in rdi = the file     out rax, rdx = what is wrong, or 0
PRIV unusable
    ENTER 112
%define ROOT L(0)
%define LIST L(8)
%define NAME L(16)
%define NLEN L(24)
%define ITEM L(32)
%define PATI L(40)
%define PATP L(48)
%define PATN L(56)
%define BRC L(64)            ; BUF
%define BI L(88)
    mov [ROOT], rdi
    xor eax, eax
    mov [BRC], rax
    mov [BRC + 8], rax
    mov [BRC + 16], rax
    mov qword [LIST], 0
.list:
    mov rax, [LIST]
    cmp rax, 2
    jae .none
    inc qword [LIST]
    LSTR rsi, rdx, "deny"
    test rax, rax
    jz .named
    LSTR rsi, rdx, "ask"
.named:
    mov [NAME], rsi
    mov [NLEN], rdx
    mov rdi, [ROOT]
    call json_get
    mov rbx, rax
    mov rdi, rax
    call json_type
    cmp eax, JT_ARR
    je .members
    cmp eax, JT_OBJ
    jne .list
.members:
    mov rdi, rbx
    call json_first
    mov [ITEM], rax
.item:
    mov rbx, [ITEM]
    test rbx, rbx
    jz .list
    mov rax, [rbx + JN.next]
    mov [ITEM], rax
    mov edi, PRULE_size
    call pol_alloc
    mov rsi, rax
    mov rdi, rbx
    call pol_rule_from
    test eax, eax
    jz .neither
    mov qword [PATI], 0
.pattern:
    mov rax, [PATI]
    cmp rax, 2
    jae .item
    inc qword [PATI]
    test rax, rax
    jnz .path
    mov rdi, rbx
    call json_str
    test rax, rax
    jnz .have
    JSTR rbx, "tool"
    jmp .have
.path:
    JSTR rbx, "path"
.have:
    test rax, rax
    jz .pattern
    mov [PATP], rax
    mov [PATN], rdx
    mov rdi, rax
    mov rsi, rdx
    call str_trim_js
    mov qword [BRC + 8], 0
    mov rdi, rax
    mov rsi, rdx
    lea rdx, [BRC]
    call pol_braces
    test eax, eax
    jz .pattern
    mov qword [BI], 0
.alt:
    mov rax, [BI]
    cmp rax, [BRC + 8]
    jae .pattern
    add qword [BI], STR_size
    add rax, [BRC]
    mov rdi, [rax]
    mov rsi, [rax + 8]
    call pol_glob_valid
    test eax, eax
    jnz .alt
    mov qword [tmp_text + BUF.len], 0
    lea rbx, [tmp_text]
    BFMT rbx, '"%s" has an invalid glob `%s`', qword [NAME], qword [NLEN], qword [PATP], qword [PATN]
    jmp .said
.neither:
    mov qword [tmp_text + BUF.len], 0
    lea rbx, [tmp_text]
    BFMT rbx, 'a "%s" entry is neither a tool name nor a rule object', qword [NAME], qword [NLEN]
.said:
    mov rdi, [tmp_text + BUF.ptr]
    mov rsi, [tmp_text + BUF.len]
    call keep
    mov rbx, rax
    mov r12, rdx
    lea rdi, [BRC]
    call buf_free
    mov rax, rbx
    mov rdx, r12
    LEAVE
.none:
    lea rdi, [BRC]
    call buf_free
    xor eax, eax
    xor edx, edx
    LEAVE
%undef ROOT
%undef LIST
%undef NAME
%undef NLEN
%undef ITEM
%undef PATI
%undef PATP
%undef PATN
%undef BRC
%undef BI

; is a member present and not null?  out rax = the node, or 0
%macro FIELD 2
    JGET %1, %2
    mov rdi, rax
    push rax
    push rax
    call json_type
    pop rdx
    pop rdx
    test eax, eax
    mov eax, 0
    jz %%out
    mov rax, rdx
%%out:
%endmacro

; mode_text: the mode a string node names.  in rdi = node or 0     out rax = MODE_* or -1
PRIV mode_text
    sub rsp, 8
    call json_str
    add rsp, 8
    test rax, rax
    jz .none
    mov rdi, rax
    mov rsi, rdx
    jmp pol_parse_mode
.none:
    mov rax, -1
    ret

; check_file: in rdi, rsi = path; rdx = its root, or 0 with r8, r9 = why
PRIV check_file
    ENTER 32
    mov r12, rdi
    mov r13, rsi
    mov r14, rdx
    mov r15, r8
    mov rbx, r9
    test rdx, rdx
    jnz .parsed
    mov rdx, r15
    mov rcx, rbx
    jmp .broken
.parsed:
    mov rdi, rdx
    call json_type
    test eax, eax
    jz .out
    LSTR rdx, rcx, "expected a JSON object"
    cmp eax, JT_OBJ
    jne .broken
    FIELD r14, "mode"
    test rax, rax
    jz .wrong
    mov rdi, rax
    call mode_text
    test rax, rax
    LSTR rdx, rcx, 'unknown "mode"'
    js .broken
.wrong:
    FIELD r14, "permissionMode"
    test rax, rax
    jz .lists
    mov rdi, rax
    call mode_text
    test rax, rax
    LSTR rdx, rcx, 'unknown "permissionMode"; the key here is "mode"'
    js .broken
.lists:
    FIELD r14, "deny"
    test rax, rax
    jz .ask
    cmp byte [rax + JN.type], JT_ARR
    LSTR rdx, rcx, '"deny" must be a list'
    jne .broken
.ask:
    FIELD r14, "ask"
    test rax, rax
    jz .allow
    cmp byte [rax + JN.type], JT_ARR
    LSTR rdx, rcx, '"ask" must be a list'
    jne .broken
.allow:
    FIELD r14, "allow"
    test rax, rax
    jz .globs
    cmp byte [rax + JN.type], JT_ARR
    LSTR rdx, rcx, '"allow" must be a list'
    jne .broken
.globs:
    mov rdi, r14
    call unusable
    test rax, rax
    jz .out
    mov rcx, rdx
    mov rdx, rax
.broken:
    mov rdi, r12
    mov rsi, r13
    call broken
.out:
    LEAVE

; wrong_key: `permissionMode` in a rules file, where the key is `mode`.
; in  rdi, rsi = path, rdx = root, ecx = 1 when settings.json decides
; out rax = the mode it asks for when that restricts, else -1
PRIV wrong_key
    ENTER 48
    mov r12, rdi
    mov r13, rsi
    mov r15, rcx
    mov rdi, rdx
    LSTR rsi, rdx, "permissionMode"
    call json_get
    mov rdi, rax
    call mode_text
    test rax, rax
    js .out
    mov r14, rax
    mov qword [tmp_text + BUF.len], 0
    lea rbx, [tmp_text]
    BFMT rbx, '%s uses "permissionMode"; in this file the key is "mode". ', r12, r13
    test r15, r15
    jz .effect
    BFMT rbx, "It has no effect, because the mode in settings.json comes first."
    jmp .warn
.effect:
    cmp r14, MODE_FREE
    je .ignored
    mov rax, r14
    shl rax, 4
    lea rcx, [mode_values]
    mov r12, [rcx + rax]
    mov r13, [rcx + rax + 8]
    BFMT rbx, "It is read as %s until you rename the key.", r12, r13
    jmp .warn
.ignored:
    BFMT rbx, "It is ignored until you rename the key."
.warn:
    mov rdi, [tmp_text + BUF.ptr]
    mov rsi, [tmp_text + BUF.len]
    call warn
    mov rax, -1
    cmp r14, MODE_FREE
    je .out
    mov rax, r14
.out:
    LEAVE

; rules_of: append the rules of one list.  in rdi = root, rsi, rdx = key, rcx = BUF* of
; PRULE, r8 = 1 for `allow`
PRIV rules_of
    ENTER PRULE_size + 16
    mov r14, rcx
    mov r15, r8
    call json_get
    mov rbx, rax
    mov rdi, rax
    call json_type
    cmp eax, JT_ARR
    jne .out
    mov rdi, rbx
    call json_first
    mov rbx, rax
.item:
    test rbx, rbx
    jz .out
    lea rdi, [L(0)]
    mov esi, PRULE_size
    call mem_zero
    mov rdi, rbx
    lea rsi, [L(0)]
    test r15, r15
    jnz .allow
    call pol_rule_from
    jmp .add
.allow:
    call pol_rule_allow_from
    test eax, eax
    jnz .add
    inc qword [pol + POL.skipped]
.add:
    test eax, eax
    jz .next
    mov rdi, r14
    lea rsi, [L(0)]
    mov edx, PRULE_size
    call buf_append
.next:
    mov rbx, [rbx + JN.next]
    jmp .item
.out:
    LEAVE

; take_model: in rdi = string node: the classifier model, when none is set yet
PRIV take_model
    sub rsp, 8
    cmp qword [pol + POL.model + STR.ptr], 0
    jne .out
    call json_str
    test rax, rax
    jz .out
    mov rdi, rax
    mov rsi, rdx
    call str_trim_js
    test rdx, rdx
    jz .out
    mov rdi, rax
    mov rsi, rdx
    call keep
    mov [pol + POL.model + STR.ptr], rax
    mov [pol + POL.model + STR.len], rdx
.out:
    add rsp, 8
    ret

; take_threshold: in rdi = node: 0.50 .. 0.99.  out eax = 1 when it was a number
PRIV take_threshold
    sub rsp, 8
    call json_f64
    add rsp, 8
    test eax, eax
    jz .out
    movsd xmm1, [threshold_low]
    maxsd xmm0, xmm1
    movsd xmm1, [threshold_high]
    minsd xmm0, xmm1
    movsd [pol + POL.threshold], xmm0
.out:
    ret

section .rodata
align 8
threshold_low:     dq 0.50
threshold_high:    dq 0.99
threshold_default: dq 0.85
section .text

; pol_load: the rules for a project folder.
; in  rdi, rsi = folder; rdx, rcx = the --permission-mode text (0 none); r8d = trusted
; The settings come from cfg_settings.
FUNC pol_load
    ENTER 112
%define CWD L(0)
%define CWDN L(8)
%define FLAG L(16)
%define FLAGN L(24)
%define TRUSTED L(32)
%define SMODE L(40)          ; the settings mode text, after the flag
%define SMODEN L(48)
%define PATH L(56)
%define PATHN L(64)
%define ROOT L(72)
%define WHY L(80)
%define WHYN L(88)
%define SETTINGS L(96)
    mov [CWD], rdi
    mov [CWDN], rsi
    mov [FLAG], rdx
    mov [FLAGN], rcx
    mov [TRUSTED], r8
    lea rdi, [arena_pol]
    call arena_reset
    xor eax, eax
    mov [pol + POL.configured], rax
    mov [pol + POL.skipped], rax
    mov [pol + POL.broken + STR.ptr], rax
    mov [pol + POL.broken + STR.len], rax
    mov [pol + POL.unreadable + STR.ptr], rax
    mov [pol + POL.model + STR.ptr], rax
    mov [pol + POL.model + STR.len], rax
    mov [pol + POL.warnings + BUF.len], rax
    mov [pol + POL.deny + BUF.len], rax
    mov [pol + POL.allow + BUF.len], rax
    mov [pol + POL.ask + BUF.len], rax
    mov [pol + POL.mode], rax       ; MODE_FREE
    mov qword [pol + POL.project], -1
    mov rax, [threshold_default]
    mov [pol + POL.threshold], rax
    mov rdi, [CWD]
    mov rsi, [CWDN]
    call keep
    mov [pol + POL.cwd + STR.ptr], rax
    mov [pol + POL.cwd + STR.len], rdx
    call cfg_settings
    mov [SETTINGS], rax
    ; the mode of the flag, else of settings.json
    mov qword [SMODEN], 0
    mov rax, [FLAG]
    mov rdx, [FLAGN]
    test rax, rax
    jnz .trim
    JSTR [SETTINGS], "permissionMode"
    test rax, rax
    jz .settled
.trim:
    mov rdi, rax
    mov rsi, rdx
    call str_trim_js
    mov [SMODE], rax
    mov [SMODEN], rdx
    test rdx, rdx
    jz .settled
    mov rdi, rax
    mov rsi, rdx
    call pol_parse_mode
    test rax, rax
    js .settled
    mov [pol + POL.mode], rax
    mov qword [pol + POL.configured], 1
.settled:
    JGET [SETTINGS], "permissionClassifierModel"
    mov rdi, rax
    call take_model
    JGET [SETTINGS], "permissionClassifierThreshold"
    mov rdi, rax
    call take_threshold
    ; the user's permissions.json
    call env_agent_dir
    test rax, rax
    js .broken_mode
    test rdx, rdx
    jz .broken_mode
    mov rsi, rax
    lea rdi, [arena_pol]
    LSTR rcx, r8, "permissions.json"
    call path_join
    mov [PATH], rax
    mov [PATHN], rdx
    mov rdi, rax
    mov rsi, rdx
    call read_rules
    mov [ROOT], rax
    mov [WHY], rdx
    mov [WHYN], rcx
    mov rdi, [PATH]
    mov rsi, [PATHN]
    mov rdx, rax
    mov r8, [WHY]
    mov r9, [WHYN]
    call check_file
    mov rbx, [ROOT]
    mov rdi, rbx
    call json_type
    cmp eax, JT_OBJ
    jne .broken_mode
    cmp qword [SMODEN], 0
    jne .wrong
    JGET rbx, "mode"
    mov rdi, rax
    call mode_text
    test rax, rax
    js .wrong
    mov [pol + POL.mode], rax
    mov qword [pol + POL.configured], 1
.wrong:
    mov rdi, [PATH]
    mov rsi, [PATHN]
    mov rdx, rbx
    xor ecx, ecx
    cmp qword [SMODEN], 0
    setne cl
    call wrong_key
    test rax, rax
    js .globals
    cmp qword [SMODEN], 0
    jne .globals
    mov rdi, rax
    call tighten
    mov qword [pol + POL.configured], 1
.globals:
    JGET rbx, "classifierModel"
    mov rdi, rax
    call take_model
    JGET [SETTINGS], "permissionClassifierThreshold"
    mov rdi, rax
    call json_type
    cmp eax, JT_NUM
    je .rules
    JGET rbx, "classifierThreshold"
    mov rdi, rax
    call take_threshold
.rules:
    mov rdi, rbx
    LSTR rsi, rdx, "deny"
    lea rcx, [pol + POL.deny]
    xor r8d, r8d
    call rules_of
    mov rdi, rbx
    LSTR rsi, rdx, "allow"
    lea rcx, [pol + POL.allow]
    mov r8d, 1
    call rules_of
    mov rdi, rbx
    LSTR rsi, rdx, "ask"
    lea rcx, [pol + POL.ask]
    xor r8d, r8d
    call rules_of
.broken_mode:
    ; a misspelled mode must not leave the session unrestricted
    cmp qword [SMODEN], 0
    je .project
    mov rdi, [SMODE]
    mov rsi, [SMODEN]
    call pol_parse_mode
    test rax, rax
    jns .project
    mov qword [tmp_text + BUF.len], 0
    lea rbx, [tmp_text]
    BFMT rbx, 'settings.json has an unknown "permissionMode" `%s`, so every tool is refused. Use unrestricted, ask, auto or read-only, then run /permissions reload or start Typo again.', qword [SMODE], qword [SMODEN]
    mov rdi, [tmp_text + BUF.ptr]
    mov rsi, [tmp_text + BUF.len]
    call keep
    mov [pol + POL.broken + STR.ptr], rax
    mov [pol + POL.broken + STR.len], rdx
.project:
    cmp qword [TRUSTED], 0
    je .unreadable
    lea rdi, [arena_pol]
    mov rsi, [CWD]
    mov rdx, [CWDN]
    LSTR rcx, r8, ".pi/permissions.json"
    call path_join
    mov [PATH], rax
    mov [PATHN], rdx
    mov rdi, rax
    mov rsi, rdx
    call read_rules
    mov [ROOT], rax
    mov [WHY], rdx
    mov [WHYN], rcx
    mov rdi, [PATH]
    mov rsi, [PATHN]
    mov rdx, rax
    mov r8, [WHY]
    mov r9, [WHYN]
    call check_file
    mov rbx, [ROOT]
    mov rdi, rbx
    call json_type
    cmp eax, JT_OBJ
    jne .unreadable
    JGET rbx, "mode"
    mov rdi, rax
    call mode_text
    test rax, rax
    js .pwrong
    mov [pol + POL.project], rax
    mov rdi, rax
    call tighten
.pwrong:
    mov rdi, [PATH]
    mov rsi, [PATHN]
    mov rdx, rbx
    xor ecx, ecx
    call wrong_key
    test rax, rax
    js .prules
    mov rdi, rax
    cmp rdi, [pol + POL.project]
    jle .ptight
    mov [pol + POL.project], rdi
.ptight:
    call tighten
.prules:
    mov rdi, rbx
    LSTR rsi, rdx, "deny"
    lea rcx, [pol + POL.deny]
    xor r8d, r8d
    call rules_of
    mov rdi, rbx
    LSTR rsi, rdx, "ask"
    lea rcx, [pol + POL.ask]
    xor r8d, r8d
    call rules_of
.unreadable:
    ; a settings file that cannot be understood may have chosen `read-only` or `ask`
    cmp qword [FLAG], 0
    jne .done
    call cfg_mode_problem
    test rax, rax
    jz .done
    cmp qword [pol + POL.mode], MODE_RO
    je .done
    mov rdi, rax
    call err_text
    mov rdi, rax
    mov rsi, rdx
    call keep
    mov [pol + POL.unreadable + STR.ptr], rax
    mov [pol + POL.unreadable + STR.len], rdx
    mov edi, MODE_ASK
    call tighten
    mov qword [pol + POL.configured], 1
.done:
    LEAVE
%undef CWD
%undef CWDN
%undef FLAG
%undef FLAGN
%undef TRUSTED
%undef SMODE
%undef SMODEN
%undef PATH
%undef PATHN
%undef ROOT
%undef WHY
%undef WHYN
%undef SETTINGS

; pol_problems: what is wrong with the rules and hooks, a "Warning:" line each.
; in  rdi = BUF*
FUNC pol_problems
    ENTER
    mov rbx, rdi
    cmp qword [pol + POL.broken + STR.ptr], 0
    je .rules
    BFMT rbx, "Warning: %s", qword [pol + POL.broken + STR.ptr], qword [pol + POL.broken + STR.len]
.rules:
    xor r12d, r12d
.warning:
    cmp r12, [pol + POL.warnings + BUF.len]
    jae .hooks
    call .line
    mov rax, [pol + POL.warnings + BUF.ptr]
    add rax, r12
    BFMT rbx, "Warning: %s", qword [rax], qword [rax + 8]
    add r12, STR_size
    jmp .warning
.hooks:
    call pol_hook_warnings
    mov r13, rax
    mov r14, rdx
    xor r12d, r12d
.hook:
    cmp r12, r14
    jae .unreadable
    call .line
    BFMT rbx, "Warning: hooks: %s", qword [r13 + r12], qword [r13 + r12 + 8]
    add r12, STR_size
    jmp .hook
.unreadable:
    cmp qword [pol + POL.unreadable + STR.ptr], 0
    je .out
    call .line
    BFMT rbx, "%s", qword [pol + POL.unreadable + STR.ptr], qword [pol + POL.unreadable + STR.len]
.out:
    LEAVE
.line:
    cmp qword [rbx + BUF.len], 0
    je .first
    sub rsp, 8
    mov rdi, rbx
    mov esi, 10
    call buf_byte
    add rsp, 8
.first:
    ret

; policy_init: load the rules for the open project.  in rdi = ARGS*    out rax = 0
FUNC policy_init
    ENTER
    mov r12, rdi
    lea rdi, [arena_tmp]
    call arena_mark
    mov r14, rax
    mov r15, rdx
    lea rdi, [pol_tmp]
    call arena_reset
    call scfg_cwd
    mov r13, rdx
    mov rbx, rax
    call cfg_trusted
    mov r8d, eax
    mov rdi, rbx
    mov rsi, r13
    mov rdx, [r12 + ARGS.permission_mode + STR.ptr]
    mov rcx, [r12 + ARGS.permission_mode + STR.len]
    call pol_load
    mov rax, [pol_override]
    test rax, rax
    jz .out
    dec rax
    mov [pol + POL.mode], rax
    mov qword [pol + POL.configured], 1
.out:
    mov qword [pol_loaded], 1
    call cfg_trusted
    mov edx, eax
    mov rdi, rbx
    mov rsi, r13
    call pol_hooks_load
    lea rdi, [arena_tmp]
    mov rsi, r14
    mov rdx, r15
    call arena_release
    xor eax, eax
    LEAVE

; pol_set_mode: the mode until typo exits (/permissions <mode>).  in rdi = MODE_*
FUNC pol_set_mode
    mov [pol + POL.mode], rdi
    mov qword [pol + POL.configured], 1
    inc rdi
    mov [pol_override], rdi
    ret

; only_reads: does this call change nothing?  in rdi, rsi = tool, rdx = arguments, ecx = 1
; for a tool of Typo's own    out eax
PRIV only_reads
    ENTER
    mov r12, rdi
    mov r13, rsi
    mov r14, rdx
    xor eax, eax
    test ecx, ecx
    jz .out
    ISWORD r12, r13, "workflow"
    jz .named
    JSTR r14, "action"
    test rax, rax
    jz .no
    ISWORD rax, rdx, "list|status"
    LEAVE
.named:
    ISWORD r12, r13, "read|grep|find|ls|git_inspect|todo|share_document|cron_list|list_peers|poll_messages|wait_for_message|list_subagents|wait_subagent|tool_search|search_skills|load_tools|classify|preview_3d_model|preview_media|bg_list|bg_output|ask_user|submit_plan"
    jz .no
    ISWORD r12, r13, "wait_subagent"
    jz .yes
    JSTR r14, "action"
    test rax, rax
    jz .yes
    ISWORD rax, rdx, "abort"
    jnz .no
.yes:
    mov eax, 1
    LEAVE
.no:
    xor eax, eax
.out:
    LEAVE

; pol_own_config: would the call change Typo's own settings, permissions or trust?
; in  rdi = arguments       out eax
FUNC pol_own_config
    ENTER 176
%define OWN L(0)             ; 7 STR
%define COUNT L(112)
%define ARGSN L(120)
%define IDX L(128)
%define ROWS L(136)
%define NROWS L(144)
    mov [ARGSN], rdi
    xor r14d, r14d                  ; own files so far
    call env_agent_dir
    test rax, rax
    js .proj
    test rdx, rdx
    jz .proj
    mov r12, rax
    mov r13, rdx
%macro OWNFILE 3
    lea rdi, [pol_tmp]
    mov rsi, %1
    mov rdx, %2
    LSTR rcx, r8, %3
    call path_join
    mov rdi, rax
    mov rsi, rdx
    call pol_real
    mov rdi, rax
    mov rsi, rdx
    call pol_dup
    mov rcx, r14
    shl rcx, 4
    mov [L(rcx)], rax
    mov [L(rcx + 8)], rdx
    inc r14
%endmacro
    OWNFILE r12, r13, "settings.json"
    OWNFILE r12, r13, "permissions.json"
    OWNFILE r12, r13, "mcp.json"
    OWNFILE r12, r13, "trust.json"
.proj:
    mov r12, [pol + POL.cwd + STR.ptr]
    mov r13, [pol + POL.cwd + STR.len]
    OWNFILE r12, r13, ".pi/settings.json"
    OWNFILE r12, r13, ".pi/permissions.json"
    OWNFILE r12, r13, ".pi/mcp.json"
    mov [COUNT], r14
    mov rdi, [ARGSN]
    call pol_each_path
    lea rdi, [pol_tmp]
    mov rsi, rax
    call buf_dup
    mov [ROWS], rax
    mov [NROWS], rdx
    mov qword [IDX], 0
.path:
    mov rax, [IDX]
    cmp rax, [NROWS]
    jae .no
    add qword [IDX], 24
    add rax, [ROWS]
    mov rdi, [rax]
    mov rsi, [rax + 8]
    call pol_resolve
    test rax, rax
    js .path
    mov rdi, rax
    mov rsi, rdx
    call pol_real
    mov r12, rax
    mov r13, rdx
    xor ebx, ebx
.own:
    cmp rbx, [COUNT]
    jae .path
    mov rcx, rbx
    shl rcx, 4
    inc rbx
    mov rdi, [L(rcx)]
    mov rsi, [L(rcx + 8)]
    mov rdx, r12
    mov rcx, r13
    call str_eq
    test eax, eax
    jz .own
    LEAVE
.no:
    xor eax, eax
    LEAVE
%undef OWN
%undef COUNT
%undef ARGSN
%undef IDX
%undef ROWS
%undef NROWS

; first_match: the first rule of a list that covers the call.  in rdi = BUF* of PRULE,
; rsi, rdx = tool, rcx = arguments, r8d = allow       out rax = PRULE*, or 0
PRIV first_match
    ENTER 48
    mov rbx, [rdi + BUF.ptr]
    mov r12, [rdi + BUF.len]
    add r12, rbx
    mov r13, rsi
    mov r14, rdx
    mov r15, rcx
    mov [L(0)], r8
.next:
    xor eax, eax
    cmp rbx, r12
    jae .out
    mov rdi, rbx
    mov rsi, r13
    mov rdx, r14
    mov rcx, r15
    mov r8, [L(0)]
    call pol_rule_matches
    add rbx, PRULE_size
    test eax, eax
    jz .next
    lea rax, [rbx - PRULE_size]
.out:
    LEAVE

; said: the reason of a verdict.  in rdi, rsi = text
PRIV said
    mov [pol_said + STR.ptr], rdi
    mov [pol_said + STR.len], rsi
    ret

; pol_session_has: was the tool allowed until exit?  in rdi, rsi = name     out eax
FUNC pol_session_has
    mov rdx, rsi
    mov rsi, rdi
    lea rdi, [pol + POL.session]
    jmp has_tool

PRIV has_tool
    ENTER
    mov rbx, [rdi + BUF.ptr]
    mov r12, [rdi + BUF.len]
    add r12, rbx
    mov r13, rsi
    mov r14, rdx
.next:
    xor eax, eax
    cmp rbx, r12
    jae .out
    mov rdi, [rbx]
    mov rsi, [rbx + 8]
    mov rdx, r13
    mov rcx, r14
    call str_eq
    add rbx, STR_size
    test eax, eax
    jz .next
.out:
    LEAVE

; pol_session_add: allow a tool until Typo exits; edit and write go together.
; in  rdi, rsi = name
FUNC pol_session_add
    ENTER
    mov r12, rdi
    mov r13, rsi
    ISWORD r12, r13, "edit|write"
    jz .one
    LSTR rdi, rsi, "edit"
    call .add
    LSTR rdi, rsi, "write"
    call .add
    LEAVE
.one:
    mov rdi, r12
    mov rsi, r13
    call .add
    LEAVE
.add:
    sub rsp, 8
    mov r14, rdi
    mov r15, rsi
    call pol_session_has
    test eax, eax
    jnz .there
    lea rdi, [arena_keep]
    mov rsi, r14
    mov rdx, r15
    call arena_dup
    mov rsi, rax
    lea rdi, [pol + POL.session]
    call buf_str
.there:
    add rsp, 8
    ret

; pol_session_forget: take such an answer back; edit and write go together.
; in  rdi, rsi = name       out eax = 1 when something was allowed
FUNC pol_session_forget
    ENTER 16
    mov r12, rdi
    mov r13, rsi
    ISWORD r12, r13, "edit|write"
    mov [L(0)], rax
    xor ebx, ebx                    ; read
    xor r15d, r15d                  ; written
    xor r14d, r14d                  ; something was dropped
.next:
    cmp rbx, [pol + POL.session + BUF.len]
    jae .done
    mov rax, [pol + POL.session + BUF.ptr]
    add rax, rbx
    add rbx, STR_size
    mov rdi, [rax]
    mov rsi, [rax + 8]
    cmp qword [L(0)], 0
    je .same
    ISWORD rdi, rsi, "edit|write"
    jnz .drop
    jmp .keep
.same:
    mov rdx, r12
    mov rcx, r13
    call str_eq
    test eax, eax
    jnz .drop
.keep:
    mov rax, [pol + POL.session + BUF.ptr]
    mov rsi, [rax + rbx - STR_size]
    mov rdx, [rax + rbx - STR_size + 8]
    mov [rax + r15], rsi
    mov [rax + r15 + 8], rdx
    add r15, STR_size
    jmp .next
.drop:
    mov r14d, 1
    jmp .next
.done:
    mov [pol + POL.session + BUF.len], r15
    mov eax, r14d
    LEAVE

; pol_reason_of: a rule's reason, or a sentence that names its tool.
; in  rdi = PRULE*, rsi, rdx = the sentence up to the name
PRIV reason_of
    ENTER
    mov r12, rdi
    cmp qword [r12 + PRULE.reason + STR.ptr], 0
    je .make
    mov rdi, [r12 + PRULE.reason + STR.ptr]
    mov rsi, [r12 + PRULE.reason + STR.len]
    call said
    LEAVE
.make:
    mov r13, rsi
    mov r14, rdx
    mov rdi, rsi
    mov rsi, rdx
    LSTR rax, rdx, "`"
    CAT rdi, rsi, qword [r12 + PRULE.tool + STR.ptr], qword [r12 + PRULE.tool + STR.len], rax, rdx
    mov rdi, rax
    mov rsi, rdx
    call said
    LEAVE

; pol_evaluate: the verdict on a tool call (PermissionPolicy::evaluate_static).
; in  rdi, rsi = tool name, rdx = arguments, ecx = 1 for a tool of Typo's own
; out eax = V_*; [pol_said] and [pol_cause] say why. The texts live until the next call.
FUNC pol_evaluate
    ENTER 32
    mov r12, rdi
    mov r13, rsi
    mov r14, rdx
    mov r15, rcx
    mov qword [pol_said + STR.len], 0
    mov qword [pol_cause], CAUSE_OTHER
    mov rdi, [pol + POL.broken + STR.ptr]
    test rdi, rdi
    jz .deny
    mov rsi, [pol + POL.broken + STR.len]
    call said
    jmp .refuse
.deny:
    lea rdi, [pol + POL.deny]
    mov rsi, r12
    mov rdx, r13
    mov rcx, r14
    xor r8d, r8d
    call first_match
    test rax, rax
    jz .credential
    mov rdi, rax
    LSTR rsi, rdx, "Denied by permissions rule for tool `"
    call reason_of
    jmp .refuse
.credential:
    mov rdi, r12
    mov rsi, r13
    mov rdx, r14
    call pol_credential
    test rax, rax
    jz .free
    mov rdi, rax
    mov rsi, rdx
    call said
    jmp .refuse
.free:
    cmp qword [pol + POL.mode], MODE_FREE
    je .allow
    mov rdi, r12
    mov rsi, r13
    mov rdx, r14
    call pol_destructive
    test rax, rax
    jz .reads
    mov rdi, rax
    mov rsi, rdx
    call said
    jmp .refuse
.reads:
    mov rdi, r12
    mov rsi, r13
    mov rdx, r14
    mov rcx, r15
    call only_reads
    mov ebx, eax
    cmp qword [pol + POL.mode], MODE_RO
    jne .ask
    test ebx, ebx
    jnz .ask
    LSTR rdi, rsi, "Look only is on, so `"
    LSTR rax, rdx, "` is blocked. Do not retry it; tell the user that this step needs another permission mode."
    CAT rdi, rsi, r12, r13, rax, rdx
    mov rdi, rax
    mov rsi, rdx
    call said
    jmp .refuse
.ask:
    lea rdi, [pol + POL.ask]
    mov rsi, r12
    mov rdx, r13
    mov rcx, r14
    xor r8d, r8d
    call first_match
    test rax, rax
    jz .readonly
    mov rdi, rax
    LSTR rsi, rdx, "Confirmation required by permissions rule for `"
    call reason_of
    mov qword [pol_cause], CAUSE_RULE
    jmp .question
.readonly:
    cmp qword [pol + POL.mode], MODE_RO
    je .allow
    test ebx, ebx
    jnz .allow
    lea rdi, [pol + POL.allow]
    mov rsi, r12
    mov rdx, r13
    mov rcx, r14
    mov r8d, 1
    call first_match
    test rax, rax
    jnz .allow
    ISWORD r12, r13, "edit|write"
    jz .session
    mov rdi, r14
    call pol_own_config
    test eax, eax
    jz .session
    LSTR rdi, rsi, "This changes Typo's own settings or permissions."
    call said
    mov qword [pol_cause], CAUSE_OWN
    jmp .question
.session:
    mov rdi, r12
    mov rsi, r13
    call pol_session_has
    test eax, eax
    jnz .allow
    cmp qword [pol + POL.mode], MODE_AUTO
    je .classify
    LSTR rdi, rsi, "Ask mode is on: Typo asks before edits and commands."
    call said
    mov qword [pol_cause], CAUSE_MODE
.question:
    mov eax, V_ASK
    LEAVE
.classify:
    mov eax, V_CLASSIFY
    LEAVE
.allow:
    mov eax, V_ALLOW
    LEAVE
.refuse:
    mov eax, V_DENY
    LEAVE

; pol_hides: does a deny rule keep a file from being read or searched?  grep over a folder
; asks this about each file it finds, because the call itself only names the folder.
; in  rdi, rsi = absolute path      out eax = 1 / 0
FUNC pol_hides
    ENTER 32
    mov r12, rdi
    mov r13, rsi
    xor eax, eax
    mov r14, [pol + POL.deny + BUF.ptr]
    mov r15, [pol + POL.deny + BUF.len]
    test r15, r15
    jz .out
    add r15, r14
    lea rdi, [arena_tmp]
    call arena_mark
    mov [L(0)], rax
    mov [L(8)], rdx
    lea rdi, [pol_tmp]
    call arena_reset
    lea rdi, [pol_tmp]
    call json_new_obj
    mov rbx, rax
    lea rdi, [pol_tmp]
    mov rsi, rbx
    LSTR rdx, rcx, "path"
    mov r8, r12
    mov r9, r13
    call json_set_str
.rule:
    cmp qword [r14 + PRULE.path + STR.ptr], 0
    je .next
    LSTR rsi, rdx, "read"
    call .covers
    jnz .done
    LSTR rsi, rdx, "grep"
    call .covers
    jnz .done
.next:
    add r14, PRULE_size
    xor eax, eax
    cmp r14, r15
    jb .rule
.done:
    mov ebx, eax
    lea rdi, [arena_tmp]
    mov rsi, [L(0)]
    mov rdx, [L(8)]
    call arena_release
    mov eax, ebx
.out:
    LEAVE
.covers:
    sub rsp, 8
    mov rdi, r14
    mov rcx, rbx
    xor r8d, r8d
    call pol_rule_matches
    add rsp, 8
    test eax, eax
    ret

; pol_serve_swap: exchange the rules in use with the others. typo mcp serve decides about its
; own calls with the rules of its folder, while a session may have been opened elsewhere.
FUNC pol_serve_swap
    mov ecx, (POL_size + ARENA_size) / 8
.next:
    mov rax, [pol + rcx * 8 - 8]
    xchg rax, [other + rcx * 8 - 8]
    mov [pol + rcx * 8 - 8], rax
    dec ecx
    jnz .next
    ret

; pol_serve_load: the rules for the calls that typo mcp serve runs itself. A mode on the
; command line replaces every other one (server.rs). They are in use when this returns.
; in  rdi, rsi = folder, rdx, rcx = mode of the flag, or 0      out rax, rdx = mode
FUNC pol_serve_load
    ENTER
    mov r12, rdx
    mov r13, rcx
    mov rbx, rdi
    mov r14, rsi
    call cfg_trusted
    mov r8d, eax
    mov rdi, rbx
    mov rsi, r14
    xor edx, edx
    xor ecx, ecx
    call pol_load
    test r12, r12
    jz .mode
    mov qword [pol + POL.unreadable + STR.ptr], 0
    mov rdi, r12
    mov rsi, r13
    call pol_parse_mode
    mov [pol + POL.mode], rax
.mode:
    mov rax, [pol + POL.mode]
    shl rax, 4
    mov rdx, [mode_values + rax + 8]
    mov rax, [mode_values + rax]
    LEAVE

section .text
