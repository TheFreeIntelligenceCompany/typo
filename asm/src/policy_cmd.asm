; Module "policy": the slash commands /permissions and /hooks (interactive.rs).
%include "src/policy.inc"

API pol_command, pol, pol_session_forget, pol_set_mode, pol_parse_mode, pol_load, cfg_save, cfg_settings
API pol_hooks_describe, cfg_trusted, scfg_cwd, pol_problems, ag_args

section .rodata
n_unrestricted: db "unrestricted"
n_auto:         db "auto"
n_ask:          db "ask"
n_readonly:     db "read-only"
align 8
values: dq n_unrestricted, 12, n_auto, 4, n_ask, 3, n_readonly, 9
m_free: db "Run freely"
m_auto: db "Ask when risky"
m_ask:  db "Ask me first"
m_ro:   db "Look only"
align 8
names:  dq m_free, 10, m_auto, 14, m_ask, 12, m_ro, 9
hundred: dq 100.0

manual:
    db "Change the mode until typo exits (it carries over /new and /resume) with /permissions <mode>:", 10
    db "  unrestricted  Run freely: all tools run unless a deny rule matches", 10
    db "  ask           Ask me first: before changes, unless an allow rule matches", 10
    db "  auto          Ask when risky: a classifier passes low-risk calls", 10
    db "  read-only     Look only: read-only tools and nothing else", 10
    db "Deny rules and the credential-file block apply in every mode. Destructive commands are blocked in every mode except Run freely (unrestricted).", 10
    db "/permissions save keeps the current mode for future runs.", 10
    db "/permissions reload rereads the rules and keeps the mode in use."
manual_len equ $ - manual

section .bss
tools: resb BUF_size            ; the approvals, sorted

section .text

; named: append "Name (value)".  in rbx = BUF*, rdi = MODE_*
PRIV named
    ENTER
    shl rdi, 4
    mov r12, rdi
    lea rax, [names]
    lea rcx, [values]
    BFMT rbx, "%s (%s)", qword [rax + r12], qword [rax + r12 + 8], qword [rcx + r12], qword [rcx + r12 + 8]
    LEAVE

PRIV compare_text
    mov r8, rdi
    mov r9, rsi
    mov rdi, [r8]
    mov rsi, [r8 + 8]
    mov rdx, [r9]
    mov rcx, [r9 + 8]
    jmp str_cmp

; approvals: append what is allowed until exit.  in rbx = BUF*
PRIV approvals
    ENTER
    mov qword [tools + BUF.len], 0
    lea rdi, [tools]
    mov rsi, [pol + POL.session + BUF.ptr]
    mov rdx, [pol + POL.session + BUF.len]
    call buf_append
    cmp qword [tools + BUF.len], 0
    jne .some
    BFMT rbx, "Allowed until you exit: nothing."
    LEAVE
.some:
    mov rdi, [tools + BUF.ptr]
    mov rsi, [tools + BUF.len]
    shr rsi, 4
    mov edx, STR_size
    lea rcx, [compare_text]
    xor r8d, r8d
    call mem_sort
    BFMT rbx, "Allowed until you exit: "
    xor r12d, r12d
.next:
    test r12, r12
    jz .name
    BFMT rbx, ", "
.name:
    mov rax, [tools + BUF.ptr]
    add rax, r12
    mov rdi, rbx
    mov rsi, [rax]
    mov rdx, [rax + 8]
    call buf_append
    add r12, STR_size
    cmp r12, [tools + BUF.len]
    jb .next
    mov rax, [tools + BUF.ptr]
    BFMT rbx, ". Take one back with /permissions forget %s.", qword [rax], qword [rax + 8]
    LEAVE

; pol_serve_text: append the state of the rules (format_summary).  in rdi = BUF*
FUNC pol_serve_text
    ENTER 16
    mov rbx, rdi
    BFMT rbx, "Permission mode: "
    mov rdi, [pol + POL.mode]
    call named
    cmp qword [pol + POL.model + STR.len], 0
    je .auto
    BFMT rbx, `\nClassifier model: %s (threshold `, qword [pol + POL.model + STR.ptr], qword [pol + POL.model + STR.len]
    jmp .threshold
.auto:
    BFMT rbx, `\nClassifier model: auto (first available classifier) (threshold `
.threshold:
    mov rdi, rbx
    movsd xmm0, [pol + POL.threshold]
    mulsd xmm0, [hundred]
    xor esi, esi
    call buf_f64_fixed
    mov rax, [pol + POL.deny + BUF.len]
    xor edx, edx
    mov ecx, PRULE_size
    div rcx
    mov r12, rax
    mov rax, [pol + POL.allow + BUF.len]
    xor edx, edx
    div rcx
    mov r13, rax
    mov rax, [pol + POL.ask + BUF.len]
    xor edx, edx
    div rcx
    mov r14, rax
    BFMT rbx, `%%)\nRules: %u deny, %u allow, %u ask`, r12, r13, r14
    mov r12, [pol + POL.skipped]
    test r12, r12
    jz .approvals
    LSTR r13, r14, "s"
    cmp r12, 1
    jne .skipped
    xor r14d, r14d
.skipped:
    BFMT rbx, `\n%u allow rule%s skipped: use only tool, path, command and reason.`, r12, r13, r14
.approvals:
    mov rdi, rbx
    mov esi, 10
    call buf_byte
    call approvals
    LEAVE

; summary: that and the manual.  in rbx = BUF*
PRIV summary
    ENTER
    mov rdi, rbx
    call pol_serve_text
    BFMT rbx, `\n\n`
    mov rdi, rbx
    lea rsi, [manual]
    mov edx, manual_len
    call buf_append
    LEAVE

; reload: read the rules again; the mode in use stays unless the rules are stricter.
; in  rbx = BUF*
PRIV reload
    ENTER
    mov r12, [pol + POL.mode]
    lea rdi, [arena_tmp]
    call arena_mark
    mov r14, rax
    mov r15, rdx
    lea rdi, [pol_tmp]
    call arena_reset
    call scfg_cwd
    mov r13, rdx
    push rax
    push rax
    call cfg_trusted
    mov r8d, eax
    pop rdi
    pop rax
    mov rsi, r13
    mov rax, [ag_args]
    mov rdx, [rax + ARGS.permission_mode + STR.ptr]
    mov rcx, [rax + ARGS.permission_mode + STR.len]
    call pol_load
    lea rdi, [arena_tmp]
    mov rsi, r14
    mov rdx, r15
    call arena_release
    LSTR r13, r14, "now"
    cmp [pol + POL.mode], r12
    ja .set
    mov [pol + POL.mode], r12
    LSTR r13, r14, "still"
.set:
    BFMT rbx, "Rules reloaded. Mode is %s ", r13, r14
    mov rdi, [pol + POL.mode]
    call named
    BFMT rbx, `.\n`
    call approvals
    ; what is broken or was skipped
    cmp qword [pol + POL.broken + STR.ptr], 0
    je .warnings
    BFMT rbx, `\n%s`, qword [pol + POL.broken + STR.ptr], qword [pol + POL.broken + STR.len]
.warnings:
    xor r12d, r12d
.warning:
    cmp r12, [pol + POL.warnings + BUF.len]
    jae .unreadable
    mov rax, [pol + POL.warnings + BUF.ptr]
    add rax, r12
    BFMT rbx, `\n%s`, qword [rax], qword [rax + 8]
    add r12, STR_size
    jmp .warning
.unreadable:
    cmp qword [pol + POL.unreadable + STR.ptr], 0
    je .out
    BFMT rbx, `\n%s`, qword [pol + POL.unreadable + STR.ptr], qword [pol + POL.unreadable + STR.len]
.out:
    LEAVE

; save: keep the mode in use in the global settings.json.  in rbx = BUF*
; out rax = 0 / -E_MSG
PRIV save
    ENTER 16
    mov r12, [pol + POL.mode]
    shl r12, 4
    lea rax, [values]
    mov r13, [rax + r12]
    mov r14, [rax + r12 + 8]
    lea rdi, [arena_perm]
    mov rsi, r13
    mov rdx, r14
    call json_new_str
    mov rdx, rax
    LSTR rdi, rsi, "permissionMode"
    call cfg_save
    test rax, rax
    js .out
    BFMT rbx, "Saved `%s` as permissionMode in settings.json; new typo runs start in it.", r13, r14
    mov rax, [ag_args]
    mov r15, [rax + ARGS.permission_mode + STR.ptr]
    test r15, r15
    jz .done
    mov rdi, r15
    mov rsi, [rax + ARGS.permission_mode + STR.len]
    mov rdx, r13
    mov rcx, r14
    call str_eq
    test eax, eax
    jnz .done
    mov rax, [ag_args]
    BFMT rbx, `\nThis run was started with --permission-mode \`%s\`.`, r15, qword [rax + ARGS.permission_mode + STR.len]
.done:
    xor eax, eax
.out:
    LEAVE

; pol_command: /permissions [...] and /hooks.
; in  rdi, rsi = command name, rdx, rcx = its argument, r8 = BUF* for the answer
; out rax = 0 / -E_MSG
FUNC pol_command
    ENTER 32
    mov rbx, r8
    mov r12, rdx
    mov r13, rcx
    STREQ rdi, rsi, "hooks"
    jz .permissions
    call cfg_trusted
    mov esi, eax
    mov rdi, rbx
    call pol_hooks_describe
    jmp .ok
.permissions:
    mov rdi, r12
    mov rsi, r13
    call str_trim_js
    mov r12, rax
    mov r13, rdx
    test rdx, rdx
    jz .summary
    mov rdi, rax
    mov rsi, rdx
    LSTR rdx, rcx, "status"
    call str_eq_ci
    test eax, eax
    jnz .summary
    mov rdi, r12
    mov rsi, r13
    LSTR rdx, rcx, "reload"
    call str_eq_ci
    test eax, eax
    jnz .reload
    mov rdi, r12
    mov rsi, r13
    LSTR rdx, rcx, "save"
    call str_eq_ci
    test eax, eax
    jnz .save
    mov rdi, r12
    mov rsi, r13
    LSTR rdx, rcx, "forget "
    call str_starts
    test eax, eax
    jnz .forget
    mov rdi, r12
    mov rsi, r13
    call pol_parse_mode
    test rax, rax
    js .unknown
    mov r14, rax
    mov rdi, rax
    call pol_set_mode
    BFMT rbx, "Permission mode: "
    mov rdi, r14
    call named
    BFMT rbx, ". Lasts until you exit; /permissions save keeps it."
    jmp .ok
.summary:
    call summary
    jmp .ok
.reload:
    call reload
    jmp .ok
.save:
    call save
    test rax, rax
    js .out
    jmp .ok
.forget:
    lea rdi, [r12 + 7]
    lea rsi, [r13 - 7]
    call str_trim_js
    mov r12, rax
    mov r13, rdx
    mov rdi, rax
    mov rsi, rdx
    call pol_session_forget
    test eax, eax
    jz .unallowed
    mov r14, r12
    mov r15, r13
    ISWORD r12, r13, "edit|write"
    jz .said
    LSTR r14, r15, "edit and write"
.said:
    BFMT rbx, "Typo asks again before it uses %s.", r14, r15
    jmp .ok
.unallowed:
    BFMT rbx, "%s was not allowed for this session.", r12, r13
.ok:
    xor eax, eax
.out:
    LEAVE
.unknown:
    ERRF "Unknown /permissions argument `%s`. Use `status`, `reload`, `save`, `forget <tool>`, `unrestricted`, `ask`, `auto`, or `read-only`.", r12, r13
    LEAVE
