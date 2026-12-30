; Configuration files: settings.json (global and project, merged as resources.rs does),
; trust.json, auth.json and the locked atomic update of them.
%include "inc/typo.inc"
%include "src/session.inc"

section .bss
alignb 16
arena_cfg:  resb ARENA_size
c_user:     resq 1                  ; global settings, an object
c_project:  resq 1                  ; project settings, 0 when not trusted or absent
c_merged:   resq 1                  ; what cfg_settings answers
c_trusted:  resq 1
c_cwd:      resb STR_size           ; canonical project folder
c_agent:    resb STR_size
c_warned:   resb BUF_size           ; the warnings about broken files that were printed
c_problem:  resb STR_size           ; settings.json whose permissionMode cannot be known, or 0
c_unknown:  resq 1                  ; 1 = the file could not be read, 0 = the mode is not text

section .rodata
%macro NAME 1
    [section .rodata.own]
%%s: db %1
%%e:
    __SECT__
    dq %%s, %%e - %%s
%endmacro
align 8
project_resources:
    NAME "settings.json"
    NAME "mcp.json"
    NAME "harnesses.json"
    NAME "permissions.json"
    NAME "extensions"
    NAME "codemode"
    NAME "workflows"
    NAME "skills"
    NAME "agents"
    NAME "prompts"
    NAME "themes"
    NAME "SYSTEM.md"
    NAME "APPEND_SYSTEM.md"
    dq 0

section .text

; scfg_agent_dir: the configuration folder.  out rax, rdx; rax = negative on failure
FUNC scfg_agent_dir
    jmp env_agent_dir

; scfg_cwd: the project folder cfg_load used.  out rax, rdx
FUNC scfg_cwd
    mov rax, [c_cwd]
    mov rdx, [c_cwd + 8]
    ret

FUNC scfg_project_settings
    mov rax, [c_project]
    ret

FUNC scfg_global
    mov rax, [c_user]
    ret

; agent_file: in  rdi, rsi = name  out rax, rdx = <agent>/name; rax negative on failure
PRIV agent_file
    push rbx
    push r12
    sub rsp, 8
    mov rbx, rdi
    mov r12, rsi
    call env_agent_dir
    JERR .out
    mov rdi, rax
    mov rsi, rdx
    mov rdx, rbx
    mov rcx, r12
    call sutil_join
.out:
    add rsp, 8
    pop r12
    pop rbx
    ret

; ---- settings.json ----

; migrate_settings: in  rdi = ARENA*, rsi = settings object (Pi's older key names)
PRIV migrate_settings
    ENTER 32
    mov r12, rdi
    mov rbx, rsi
    ; queueMode -> steeringMode
    JGET rbx, "queueMode"
    test rax, rax
    jz .transport
    JGET rbx, "steeringMode"
    test rax, rax
    jnz .transport
    mov rdi, rbx
    LSTR rsi, rdx, "queueMode"
    call json_remove
    mov r8, rax
    mov rdi, r12
    mov rsi, rbx
    LSTR rdx, rcx, "steeringMode"
    call json_set
.transport:
    JGET rbx, "transport"
    test rax, rax
    jnz .skills
    JGET rbx, "websockets"
    test rax, rax
    jz .skills
    cmp byte [rax + JN.type], JT_BOOL
    jne .skills
    LSTR r8, r9, "sse"
    cmp byte [rax + JN.flag], 0
    je .put_transport
    LSTR r8, r9, "websocket"
.put_transport:
    mov rdi, r12
    mov rsi, rbx
    LSTR rdx, rcx, "transport"
    call json_set_str
    mov rdi, rbx
    LSTR rsi, rdx, "websockets"
    call json_remove
.skills:
    JGET rbx, "skills"
    test rax, rax
    jz .retry
    cmp byte [rax + JN.type], JT_OBJ
    jne .retry
    mov rdi, rbx
    LSTR rsi, rdx, "skills"
    call json_remove
    mov r13, rax
    JGET r13, "enableSkillCommands"
    test rax, rax
    jz .directories
    JGET rbx, "enableSkillCommands"
    test rax, rax
    jnz .directories
    mov rdi, r13
    LSTR rsi, rdx, "enableSkillCommands"
    call json_remove
    mov r8, rax
    mov rdi, r12
    mov rsi, rbx
    LSTR rdx, rcx, "enableSkillCommands"
    call json_set
.directories:
    mov rdi, r13
    LSTR rsi, rdx, "customDirectories"
    call json_remove
    mov r14, rax
    test rax, rax
    jz .retry
    cmp byte [rax + JN.type], JT_ARR
    jne .retry
    cmp qword [rax + JN.len], 0
    je .retry
    mov rdi, r12
    mov rsi, rbx
    mov r8, r14
    LSTR rdx, rcx, "skills"
    call json_set
.retry:
    JGET rbx, "retry"
    test rax, rax
    jz .out
    cmp byte [rax + JN.type], JT_OBJ
    jne .out
    mov r13, rax
    mov rdi, r13
    LSTR rsi, rdx, "maxDelayMs"
    call json_remove
    test rax, rax
    jz .out
    cmp byte [rax + JN.type], JT_NUM
    jne .out
    mov r14, rax
    JGET r13, "provider"
    mov r15, rax
    test rax, rax
    jz .make
    cmp byte [rax + JN.type], JT_OBJ
    jne .make
    JGET r15, "maxRetryDelayMs"
    test rax, rax
    jz .put_delay
    cmp byte [rax + JN.type], JT_NULL
    jne .out
    jmp .put_delay
.make:
    mov rdi, r12
    call json_new_obj
    mov r15, rax
    mov r8, rax
    mov rdi, r12
    mov rsi, r13
    LSTR rdx, rcx, "provider"
    call json_set
.put_delay:
    mov rdi, r12
    mov rsi, r15
    mov r8, r14
    LSTR rdx, rcx, "maxRetryDelayMs"
    call json_set
.out:
    LEAVE

; scfg_settings_of: read <folder>/settings.json strictly.
; in  rdi = ARENA*, rsi, rdx = folder       out rax = object; -E_MSG
FUNC scfg_settings_of
    ENTER 16
    mov rbx, rdi
    mov rdi, rsi
    mov rsi, rdx
    LSTR rdx, rcx, "settings.json"
    call sutil_join
    mov r12, rax
    mov r13, rdx
    mov rdi, rbx
    mov rsi, rax
    mov rcx, 64 << 20
    call file_read
    test rax, rax
    jns .read
    cmp rax, -ENOENT
    je .empty
    cmp rax, -ENOTDIR
    je .empty
    mov rdi, rax
    call err_text
    ERRF "%s: %s", r12, r13, rax, rdx
    jmp .out
.read:
    test rdx, rdx
    jz .empty
    mov rsi, rax
    cmp rdx, 3
    jb .parse
    cmp word [rax], 0xbbef
    jne .parse
    cmp byte [rax + 2], 0xbf
    jne .parse
    add rsi, 3
    sub rdx, 3
.parse:
    ; bytes that are not UTF-8 are read as U+FFFD, as from_utf8_lossy does
    mov r14, rsi
    mov r15, rdx
    mov rdi, rsi
    mov rsi, rdx
    call utf8_check
    cmp rax, r15
    je .json
    sub rsp, BUF_size + 8
    mov qword [rsp], 0
    mov qword [rsp + 8], 0
    mov qword [rsp + 16], 0
    mov rdi, rsp
    mov rsi, r14
    mov rdx, r15
    call utf8_lossy
    mov rdi, rbx
    mov rsi, rsp
    call buf_dup
    mov r14, rax
    mov r15, rdx
    mov rdi, rsp
    call buf_free
    add rsp, BUF_size + 8
.json:
    mov rdi, rbx
    mov rsi, r14
    mov rdx, r15
    call json_parse
    test rax, rax
    jns .parsed
    mov rdi, rax
    call err_text
    ERRF "%s: %s", r12, r13, rax, rdx
    jmp .out
.parsed:
    cmp byte [rax + JN.type], JT_OBJ
    jne .shape
    mov r14, rax
    mov rdi, rbx
    mov rsi, rax
    call migrate_settings
    mov rax, r14
    jmp .out
.shape:
    ERRF "%s: expected a settings object", r12, r13
    jmp .out
.empty:
    mov rdi, rbx
    call json_new_obj
.out:
    LEAVE

; runtime_settings: a broken file is warned about, once, and read as empty. A file that may
; have limited the tools and does not say how is kept for cfg_mode_problem.
; in  rsi, rdx = folder     out rax = object
PRIV runtime_settings
    ENTER
    mov r13, rsi
    mov r14, rdx
    lea rdi, [arena_cfg]
    call scfg_settings_of
    mov rbx, rax
    xor r15d, r15d
    test rax, rax
    jns .mode
    mov rdi, rax
    call err_text
    mov r12, rax
    mov rbx, rdx
    mov rdi, [c_warned + BUF.ptr]
    mov rsi, [c_warned + BUF.len]
    mov rdx, r12
    mov rcx, rbx
    call str_find
    test rax, rax
    jns .warned
    lea rdi, [c_warned]
    mov rsi, r12
    mov rdx, rbx
    call buf_append
    ERRLN "Warning: Invalid settings file %s", r12, rbx
.warned:
    lea rdi, [arena_cfg]
    call json_new_obj
    mov rbx, rax
    mov r15d, 1
    jmp .problem
.mode:
    JGET rbx, "permissionMode"
    mov rdi, rax
    call json_type
    test eax, eax
    jz .out
    cmp eax, JT_STR
    je .out
.problem:
    cmp qword [c_problem + STR.ptr], 0
    jne .out                        ; the global file comes first
    lea rdi, [arena_cfg]
    mov rsi, r13
    mov rdx, r14
    LSTR rcx, r8, "settings.json"
    call path_join
    mov [c_problem + STR.ptr], rax
    mov [c_problem + STR.len], rdx
    mov [c_unknown], r15
.out:
    mov rax, rbx
    LEAVE

; cfg_mode_problem: the settings file that may have limited the tools but cannot be understood.
; out rax = -E_MSG with a sentence about it, 0 when there is none
FUNC cfg_mode_problem
    xor eax, eax
    cmp qword [c_problem + STR.ptr], 0
    je .out
    sub rsp, 8
    LSTR rcx, r8, 'has a "permissionMode" that is not text'
    cmp qword [c_unknown], 0
    je .say
    LSTR rcx, r8, "could not be read"
.say:
    ERRF "%s %s, so Typo asks before every change until it is fixed.", qword [c_problem + STR.ptr], qword [c_problem + STR.len], rcx, r8
    add rsp, 8
.out:
    ret

; cfg_spend_limit: is a spending limit set?  in rdi = ARGS*
; out rax = 0 no; 1 yes, or a value that cannot be read as an amount
FUNC cfg_spend_limit
    sub rsp, 8
    mov rsi, [rdi + ARGS.spend_limit + STR.len]
    mov rdi, [rdi + ARGS.spend_limit + STR.ptr]
    test rdi, rdi
    jz .setting
    call args_spend_limit
    jmp .judge
.setting:
    call cfg_settings
    JGET rax, "sessionSpendLimit"
    mov rdi, rax
    call spend_value
.judge:
    test rax, rax
    setnz al
    movzx eax, al
    add rsp, 8
    ret

; merge_objects: in  rdi = base object, rsi = overrides (both in arena_cfg)
PRIV merge_objects
    push rbx
    push r12
    push r13
    push r14
    sub rsp, 8
    mov rbx, rdi
    mov rdi, rsi
    call json_first
    mov r12, rax
.next:
    test r12, r12
    jz .out
    mov rdi, rbx
    mov rsi, [r12 + JN.key]
    mov rdx, [r12 + JN.klen]
    call json_get
    mov r13, rax
    test rax, rax
    jz .replace
    cmp byte [rax + JN.type], JT_OBJ
    jne .replace
    cmp byte [r12 + JN.type], JT_OBJ
    jne .replace
    mov rdi, r13
    mov rsi, r12
    call merge_objects
    jmp .step
.replace:
    lea rdi, [arena_cfg]
    mov rsi, r12
    call json_clone
    mov r8, rax
    lea rdi, [arena_cfg]
    mov rsi, rbx
    mov rdx, [r12 + JN.key]
    mov rcx, [r12 + JN.klen]
    call json_set
.step:
    mov r12, [r12 + JN.next]
    jmp .next
.out:
    add rsp, 8
    pop r14
    pop r13
    pop r12
    pop rbx
    ret

; all_changes: is every element a "+name" or "-name" text?  in rdi = array  out eax
PRIV all_changes
    mov rax, rdi
    test rax, rax
    jz .no
    cmp byte [rax + JN.type], JT_ARR
    jne .no
    mov rax, [rax + JN.ptr]
    cmp qword [rdi + JN.len], 0
    je .yes
.next:
    cmp byte [rax + JN.type], JT_STR
    jne .no
    cmp qword [rax + JN.len], 0
    je .no
    mov rcx, [rax + JN.ptr]
    cmp byte [rcx], '+'
    je .ok
    cmp byte [rcx], '-'
    jne .no
.ok:
    mov rax, [rax + JN.next]
    test rax, rax
    jnz .next
.yes:
    mov eax, 1
    ret
.no:
    xor eax, eax
    ret

; scfg_merge: global settings overlaid with the project's.
; in  rdi = global, rsi = project       out rax = new object in arena_cfg
FUNC scfg_merge
    ENTER 16
    mov rbx, rdi
    mov r12, rsi
    lea rdi, [arena_cfg]
    mov rsi, rbx
    call json_clone
    mov r13, rax
    mov rdi, rax
    mov rsi, r12
    call merge_objects
    JGET rbx, "defaultTools"
    mov r14, rax
    test rax, rax
    jz .out
    cmp byte [rax + JN.type], JT_ARR
    jne .out
    JGET r12, "defaultTools"
    mov r15, rax
    mov rdi, rax
    call all_changes
    test eax, eax
    jz .out
    lea rdi, [arena_cfg]
    mov rsi, r14
    call json_clone
    mov [L(0)], rax
    mov rdi, r15
    call json_first
    mov r14, rax
.add:
    test r14, r14
    jz .put
    lea rdi, [arena_cfg]
    mov rsi, r14
    call json_clone
    mov rsi, rax
    mov rdi, [L(0)]
    call json_push
    mov r14, [r14 + JN.next]
    jmp .add
.put:
    mov r8, [L(0)]
    lea rdi, [arena_cfg]
    mov rsi, r13
    LSTR rdx, rcx, "defaultTools"
    call json_set
.out:
    mov rax, r13
    LEAVE

; ---- what a project may not loosen (permissions.rs restrict_project_settings) ----

; strictness of a permission mode value: unrestricted 0, auto 1, ask 2, read-only 3,
; -1 when it is not a mode.  in rdi = node or 0       out rax
PRIV mode_rank
    sub rsp, 8
    call json_str
    test rax, rax
    jz .none
    mov rdi, rax
    mov rsi, rdx
    call args_permission_mode
    test rax, rax
    jz .none
    movzx ecx, byte [rax]
    xor eax, eax
    cmp cl, 'u'
    je .out
    mov eax, 1
    cmp rdx, 4                      ; "auto"
    je .out
    mov eax, 2
    cmp cl, 'a'
    je .out
    mov eax, 3
    jmp .out
.none:
    mov rax, -1
.out:
    add rsp, 8
    ret

; hot_reload_rank: auto 0, ask and anything unknown 1, deny 2; edx = 1 when understood
PRIV hot_reload_rank
    push rbx
    push r12
    sub rsp, 8
    call json_str
    mov ebx, 1
    xor r12d, r12d
    test rax, rax
    jz .out
    mov rdi, rax
    mov rsi, rdx
    call str_trim_js
    mov rdi, rax
    mov rsi, rdx
%macro POLICY 2
    push rdi
    push rsi
    LSTR rdx, rcx, %1
    call str_eq_ci
    pop rsi
    pop rdi
    mov ecx, %2
    test eax, eax
    jnz .found
%endmacro
    POLICY "ask", 1
    POLICY "prompt", 1
    POLICY "confirm", 1
    POLICY "auto", 0
    POLICY "allow", 0
    POLICY "always", 0
    POLICY "deny", 2
    POLICY "off", 2
    POLICY "never", 2
    jmp .out
.found:
    mov ebx, ecx
    mov r12d, 1
.out:
    mov eax, ebx
    mov edx, r12d
    add rsp, 8
    pop r12
    pop rbx
    ret

; spend value: in rdi = node or 0       out rax = 1 limit in xmm0, 0 none, negative unreadable
PRIV spend_value
    push rbx
    sub rsp, 16
    mov rbx, rdi
    xor eax, eax
    test rdi, rdi
    jz .out
    cmp byte [rdi + JN.type], JT_NULL
    je .out
    cmp byte [rdi + JN.type], JT_STR
    je .text
    cmp byte [rdi + JN.type], JT_NUM
    jne .bad
    call json_f64
    xorpd xmm1, xmm1
    ucomisd xmm0, xmm1
    jbe .bad_number
    mov eax, 1
    jmp .out
.text:
    mov rsi, [rbx + JN.len]
    mov rdi, [rbx + JN.ptr]
    call args_spend_limit
    jmp .out
.bad_number:
    mov rdi, [rbx + JN.ptr]
    mov rsi, [rbx + JN.len]
    call args_spend_limit
    jmp .out
.bad:
    mov rax, -E_MSG
.out:
    add rsp, 16
    pop rbx
    ret

; restrict: take out of the merged settings what would loosen the user's choice.
; uses [rbx] = user, r12 = project, r13 = merged, r15 = global permissions.json or 0
PRIV restrict_project
    ENTER 48
    mov rbx, rdi                    ; user
    mov r12, rsi                    ; project
    mov r13, rdx                    ; merged
    LSTR rdi, rsi, "permissions.json"
    call agent_file
    xor r15d, r15d
    test rax, rax
    js .mode
    mov rsi, rax
    lea rdi, [arena_cfg]
    call sutil_json_file
    test rax, rax
    js .mode
    mov r15, rax
.mode:
    JGET r12, "permissionMode"
    test rax, rax
    jz .threshold
    mov r14, rax
    ; what the user chose
    JGET rbx, "permissionMode"
    mov rdi, rax
    test rax, rax
    jz .global_mode
    cmp byte [rax + JN.type], JT_STR
    jne .global_mode
    call mode_rank
    test rax, rax
    jns .chosen
    xor eax, eax
    jmp .chosen
.global_mode:
    JGET r15, "mode"
    mov rdi, rax
    call mode_rank
    mov [L(0)], rax
    JGET r15, "permissionMode"
    mov rdi, rax
    call mode_rank
    cmp rax, [L(0)]
    jge .max
    mov rax, [L(0)]
.max:
    test rax, rax
    jns .chosen
    xor eax, eax
.chosen:
    mov [L(8)], rax
    cmp byte [r14 + JN.type], JT_STR
    jne .drop_mode
    mov rdi, r14
    call mode_rank
    test rax, rax
    js .threshold                   ; not a mode: it stays and refuses every tool
    cmp rax, [L(8)]
    jg .threshold
.drop_mode:
    LSTR rdi, rsi, "permissionMode"
    call .restore
.threshold:
    JGET r12, "permissionClassifierThreshold"
    test rax, rax
    jz .spend
    mov r14, rax
    JGET rbx, "permissionClassifierThreshold"
    mov rdi, rax
    call json_f64
    test eax, eax
    jnz .have_threshold
    JGET r15, "classifierThreshold"
    mov rdi, rax
    call json_f64
    test eax, eax
    jnz .have_threshold
    mov rax, __float64__(0.85)
    movq xmm0, rax
.have_threshold:
    movsd [L(16)], xmm0
    mov rdi, r14
    call json_f64
    test eax, eax
    jz .drop_threshold
    ucomisd xmm0, [L(16)]
    ja .spend
.drop_threshold:
    LSTR rdi, rsi, "permissionClassifierThreshold"
    call .restore
.spend:
    JGET r12, "sessionSpendLimit"
    test rax, rax
    jz .reload
    mov rdi, rax
    call spend_value
    cmp rax, 1
    jne .drop_spend
    movsd [L(16)], xmm0
    JGET rbx, "sessionSpendLimit"
    mov rdi, rax
    call spend_value
    test rax, rax
    js .drop_spend
    jz .reload
    ucomisd xmm0, [L(16)]
    jae .reload
.drop_spend:
    LSTR rdi, rsi, "sessionSpendLimit"
    call .restore
.reload:
    JGET r12, "hotReloadPolicy"
    test rax, rax
    jz .exec
    mov rdi, rax
    call hot_reload_rank
    test edx, edx
    jz .drop_reload
    mov [L(0)], rax
    JGET rbx, "hotReloadPolicy"
    mov rdi, rax
    call hot_reload_rank
    cmp [L(0)], rax
    jge .exec
.drop_reload:
    LSTR rdi, rsi, "hotReloadPolicy"
    call .restore
.exec:
    JGET r12, "allowSelfBinaryExec"
    test rax, rax
    jz .per_window
    cmp byte [rax + JN.type], JT_BOOL
    jne .per_window
    cmp byte [rax + JN.flag], 0
    je .per_window
    JGET rbx, "allowSelfBinaryExec"
    test rax, rax
    jz .drop_exec
    cmp byte [rax + JN.type], JT_BOOL
    jne .drop_exec
    cmp byte [rax + JN.flag], 0
    jne .per_window
.drop_exec:
    LSTR rdi, rsi, "allowSelfBinaryExec"
    call .restore
.per_window:
    JGET r12, "hotReloadMaxPerWindow"
    test rax, rax
    jz .classifiers
    mov r14, rax
    mov qword [L(0)], 5
    JGET rbx, "hotReloadMaxPerWindow"
    mov rdi, rax
    call json_i64
    test edx, edx
    jz .have_window
    mov [L(0)], rax
.have_window:
    mov rdi, r14
    call json_i64
    test edx, edx
    jz .drop_window
    test rax, rax
    js .drop_window
    cmp rax, [L(0)]
    jle .classifiers
.drop_window:
    LSTR rdi, rsi, "hotReloadMaxPerWindow"
    call .restore
.classifiers:
    JGET r12, "permissionClassifierModel"
    test rax, rax
    jz .default_classifier
    LSTR rdi, rsi, "permissionClassifierModel"
    call .restore
.default_classifier:
    JGET r12, "defaultClassifierModel"
    test rax, rax
    jz .out
    LSTR rdi, rsi, "defaultClassifierModel"
    call .restore
.out:
    LEAVE

.restore:                           ; rdi, rsi = key: the user's value, or none
    push rdi
    push rsi
    sub rsp, 8
    mov rdx, rsi
    mov rsi, rdi
    mov rdi, rbx
    call json_get
    test rax, rax
    jz .remove
    lea rdi, [arena_cfg]
    mov rsi, rax
    call json_clone
    mov r8, rax
    mov rcx, [rsp + 8]
    mov rdx, [rsp + 16]
    lea rdi, [arena_cfg]
    mov rsi, r13
    call json_set
    jmp .restored
.remove:
    mov rdi, r13
    mov rsi, [rsp + 16]
    mov rdx, [rsp + 8]
    call json_remove
.restored:
    add rsp, 24
    ret

; ---- trust ----

; in_folder: does <folder>/<name> exist?  in rdi, rsi = folder, rdx, rcx = name  out eax
PRIV in_folder
    sub rsp, 8
    call sutil_join
    mov rdi, rax
    mov rsi, rdx
    call file_exists
    add rsp, 8
    ret

; shared_skills: is there a .agents/skills from the folder up to the repository root,
; other than the one in the home folder?  in rdi, rsi = folder  out eax
PRIV shared_skills
    ENTER 64
    mov r12, rdi
    mov r13, rsi
    ; the user's own, real path
    mov qword [L(0)], 0
    mov qword [L(8)], 0
    mov qword [L(16)], 0
    mov qword [L(24)], 0
    call env_home
    test rax, rax
    jz .walk
    mov rdi, rax
    mov rsi, rdx
    LSTR rdx, rcx, ".agents/skills"
    call sutil_join
    mov [L(0)], rax
    mov [L(8)], rdx
    lea rdi, [arena_perm]
    mov rsi, rax
    call path_canonical
    test rax, rax
    js .walk
    mov [L(16)], rax
    mov [L(24)], rdx
.walk:
    mov rdi, r12
    mov rsi, r13
    LSTR rdx, rcx, ".agents/skills"
    call sutil_join
    mov r14, rax
    mov r15, rdx
    mov rdi, rax
    mov rsi, rdx
    call file_exists
    test eax, eax
    jz .root
    mov rdi, r14
    mov rsi, r15
    mov rdx, [L(0)]
    mov rcx, [L(8)]
    call str_eq
    test eax, eax
    jnz .root
    lea rdi, [arena_perm]
    mov rsi, r14
    mov rdx, r15
    call path_canonical
    test rax, rax
    js .found
    mov rdi, rax
    mov rsi, rdx
    mov rdx, [L(16)]
    mov rcx, [L(24)]
    call str_eq
    test eax, eax
    jz .found
.root:
    mov rdi, r12
    mov rsi, r13
    LSTR rdx, rcx, ".git"
    call in_folder
    test eax, eax
    jnz .none
    cmp r13, 1
    jbe .none
    mov rdi, r12
    mov rsi, r13
    call path_dir
    mov r12, rax
    mov r13, rdx
    jmp .walk
.found:
    mov eax, 1
    LEAVE
.none:
    xor eax, eax
    LEAVE

; scfg_has_resources: does the folder hold anything that needs trust?
; in  rdi, rsi = canonical folder       out eax
FUNC scfg_has_resources
    ENTER 16
    mov r12, rdi
    mov r13, rsi
    LSTR rdx, rcx, ".pi"
    call sutil_join
    mov r14, rax
    mov r15, rdx
    lea rbx, [project_resources]
.next:
    cmp qword [rbx], 0
    je .shared
    mov rdi, r14
    mov rsi, r15
    mov rdx, [rbx]
    mov rcx, [rbx + 8]
    call in_folder
    test eax, eax
    jnz .yes
    add rbx, 16
    jmp .next
.shared:
    mov rdi, r12
    mov rsi, r13
    call shared_skills
    test eax, eax
    jnz .yes
    mov rdi, r12
    mov rsi, r13
    LSTR rdx, rcx, ".claude/settings.json"
    call in_folder
    test eax, eax
    jnz .yes
    mov rdi, r12
    mov rsi, r13
    LSTR rdx, rcx, ".claude/settings.local.json"
    call in_folder
    test eax, eax
    jnz .yes
    xor eax, eax
    LEAVE
.yes:
    mov eax, 1
    LEAVE

; scfg_saved_trust: the decision stored for a folder or the nearest folder above it.
; in  rdi = store node, rsi, rdx = canonical folder
; out rax = 0 none, 1 trusted, 2 not trusted; -E_MSG for a bad list
FUNC scfg_saved_trust
    ENTER 16
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    cmp byte [rbx + JN.type], JT_OBJ
    jne .bad
    mov rax, [rbx + JN.ptr]
    cmp qword [rbx + JN.len], 0
    je .walk
.check:
    test rax, rax
    jz .walk
    cmp byte [rax + JN.type], JT_BOOL
    ja .bad
    mov rax, [rax + JN.next]
    jmp .check
.walk:
    mov rdi, rbx
    mov rsi, r12
    mov rdx, r13
    call json_get
    test rax, rax
    jz .up
    cmp byte [rax + JN.type], JT_BOOL
    jne .up
    mov ecx, 2
    mov edx, 1
    cmp byte [rax + JN.flag], 0
    cmovne ecx, edx
    mov eax, ecx
    LEAVE
.up:
    cmp r13, 1
    jbe .none
    mov rdi, r12
    mov rsi, r13
    call path_dir
    mov r12, rax
    mov r13, rdx
    jmp .walk
.none:
    xor eax, eax
    LEAVE
.bad:
    LSTR rdi, rsi, "trust.json"
    call agent_file
    ERRF "%s is not a valid trust list; fix or delete it", rax, rdx
    LEAVE

; trust_store: in rdi = ARENA*  out rax = node of <agent>/trust.json; -E_MSG
PRIV trust_store
    ENTER
    mov rbx, rdi
    LSTR rdi, rsi, "trust.json"
    call agent_file
    JERR .out
    mov r12, rax
    mov r13, rdx
    mov rdi, rbx
    mov rsi, rax
    call sutil_json_file
    test rax, rax
    jns .out
    cmp rax, -ENOENT
    je .empty
    mov rdi, rax
    call err_text
    ERRF "%s: %s", r12, r13, rax, rdx
    jmp .out
.empty:
    mov rdi, rbx
    call json_new_obj
.out:
    LEAVE

; scfg_project_trust: may the files of this folder be used?
; in  rdi = ARGS*, rsi, rdx = canonical folder, rcx = global settings
; out rax = 0 / 1; -E_MSG
FUNC scfg_project_trust
    ENTER 16
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    mov r14, rcx
    cmp byte [rbx + ARGS.trust], 1
    je .yes
    cmp byte [rbx + ARGS.trust], 2
    je .no
    mov rdi, r12
    mov rsi, r13
    call scfg_has_resources
    test eax, eax
    jz .yes
    lea rdi, [arena_cfg]
    call trust_store
    JERR .out
    mov rdi, rax
    mov rsi, r12
    mov rdx, r13
    call scfg_saved_trust
    JERR .out
    cmp eax, 1
    je .yes
    cmp eax, 2
    je .no
    JSTR r14, "defaultProjectTrust"
    test rax, rax
    jz .ask
    mov r12, rax
    mov r13, rdx
    STREQ r12, r13, "always"
    jnz .yes
    STREQ r12, r13, "never"
    jnz .no
.ask:
    mov rdi, rbx
    call args_interactive
    test eax, eax
    jz .no
    ERRLN "Warning: the trust question is not implemented in the assembly build yet, so the files of this project are not loaded. Start with --approve to load them."
.no:
    xor eax, eax
    jmp .out
.yes:
    mov eax, 1
.out:
    LEAVE

; cfg_load: in  rdi = ARGS*, rsi, rdx = project folder      out rax = 0 / -E_MSG
FUNC cfg_load
    ENTER 16
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    mov qword [c_user], 0
    mov qword [c_project], 0
    mov qword [c_merged], 0
    mov qword [c_trusted], 0
    mov qword [c_problem + STR.ptr], 0
    lea rdi, [arena_cfg]
    call arena_reset
    call smod_reset
    ; trust and ancestors follow the physical folder
    lea rdi, [arena_perm]
    mov rsi, r12
    mov rdx, r13
    call path_canonical
    test rax, rax
    js .plain
    mov r12, rax
    mov r13, rdx
.plain:
    mov [c_cwd], r12
    mov [c_cwd + 8], r13
    call env_agent_dir
    JERR .out
    mov [c_agent], rax
    mov [c_agent + 8], rdx
    mov rsi, rax
    call runtime_settings
    mov [c_user], rax
    mov [c_merged], rax
    mov rdi, rbx
    mov rsi, r12
    mov rdx, r13
    mov rcx, rax
    call scfg_project_trust
    JERR .out
    mov [c_trusted], rax
    test rax, rax
    jz .done
    mov rdi, r12
    mov rsi, r13
    LSTR rdx, rcx, ".pi"
    call sutil_join
    mov rsi, rax
    call runtime_settings
    mov [c_project], rax
    cmp qword [rax + JN.len], 0
    je .done
    mov rdi, [c_user]
    mov rsi, rax
    call scfg_merge
    mov [c_merged], rax
    mov rdi, [c_user]
    mov rsi, [c_project]
    mov rdx, rax
    call restrict_project
.done:
    xor eax, eax
.out:
    LEAVE

; cfg_settings: merged settings; the global file when cfg_load was not called. Never 0.
FUNC cfg_settings
    mov rax, [c_merged]
    test rax, rax
    jz .load
    ret
.load:
    ENTER
    call env_agent_dir
    JERR .none
    mov rsi, rax
    call runtime_settings
    jmp .keep
.none:
    lea rdi, [arena_cfg]
    call json_new_obj
.keep:
    mov [c_user], rax
    mov [c_merged], rax
    LEAVE

; cfg_trusted: out eax = 1 when project resources may be used
FUNC cfg_trusted
    mov eax, [c_trusted]
    ret

; cfg_save: change one key of the global settings.json.
; in  rdi, rsi = key, rdx = node or 0 to remove     out rax = 0 / error
FUNC cfg_save
    ENTER 32
    mov [L(0)], rdi
    mov [L(8)], rsi
    mov [L(16)], rdx
    LSTR rdi, rsi, "settings.json"
    lea rdx, [apply_key]
    lea rcx, [L(0)]
    call scfg_update_json
    JERR .out
    ; the merged settings follow
    mov rax, [c_merged]
    test rax, rax
    jz .ok
    lea rdi, [c_user]
    call .apply
    mov rax, [c_merged]
    cmp rax, [c_user]
    je .ok
    lea rdi, [c_merged]
    call .apply
.ok:
    xor eax, eax
.out:
    LEAVE
.apply:                             ; rdi = holder of an object in arena_cfg
    push rbx
    mov rbx, [rdi]
    cmp qword [L(16)], 0
    je .drop
    lea rdi, [arena_cfg]
    mov rsi, [L(0)]
    mov rdx, [L(8)]
    call arena_dup
    mov [L(0)], rax
    lea rdi, [arena_cfg]
    mov rsi, [L(16)]
    call json_clone
    mov r8, rax
    lea rdi, [arena_cfg]
    mov rsi, rbx
    mov rdx, [L(0)]
    mov rcx, [L(8)]
    call json_set
    pop rbx
    ret
.drop:
    mov rdi, rbx
    mov rsi, [L(0)]
    mov rdx, [L(8)]
    call json_remove
    pop rbx
    ret

; apply_key: callback of cfg_save.  in rdi = document, rsi = ARENA*, rdx = {key, len, node}
PRIV apply_key
    push rbx
    push r12
    push r13
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    cmp qword [r13 + 16], 0
    je .drop
    mov rdi, r12
    mov rsi, [r13 + 16]
    call json_clone
    mov r8, rax
    mov rdi, r12
    mov rsi, rbx
    mov rdx, [r13]
    mov rcx, [r13 + 8]
    call json_set
    jmp .out
.drop:
    mov rdi, rbx
    mov rsi, [r13]
    mov rdx, [r13 + 8]
    call json_remove
.out:
    xor eax, eax
    pop r13
    pop r12
    pop rbx
    ret

; ---- auth.json ----

; scfg_auth_json: the credential store; a missing or empty file is {}.
; in  rdi = ARENA*      out rax = node; -E_MSG
FUNC scfg_auth_json
    ENTER
    mov rbx, rdi
    LSTR rdi, rsi, "auth.json"
    call agent_file
    JERR .out
    mov r12, rax
    mov r13, rdx
    mov rdi, rbx
    mov rsi, rax
    xor ecx, ecx
    call file_read
    test rax, rax
    jns .read
    cmp rax, -ENOENT
    je .empty
    jmp .error
.read:
    mov rsi, rax
    cmp rdx, 3
    jb .length
    cmp word [rax], 0xbbef
    jne .length
    cmp byte [rax + 2], 0xbf
    jne .length
    add rsi, 3
    sub rdx, 3
.length:
    test rdx, rdx
    jz .empty
    mov rdi, rbx
    call json_parse
    test rax, rax
    js .error
    cmp byte [rax + JN.type], JT_NULL
    jne .out
    ERRF "%s: expected an auth object", r12, r13
    jmp .out
.error:
    mov rdi, rax
    call err_text
    ERRF "%s: %s", r12, r13, rax, rdx
    jmp .out
.empty:
    mov rdi, rbx
    call json_new_obj
.out:
    LEAVE

; scfg_init_auth: make an empty auth.json when there is none; failure is not an error.
FUNC scfg_init_auth
    ENTER
    call env_agent_dir
    JERR .out
    mov r12, rax
    mov r13, rdx
    LSTR rdi, rsi, "auth.json"
    call agent_file
    JERR .out
    mov rbx, rax
    mov r14, rdx
    mov rdi, rax
    mov rsi, rdx
    call file_exists
    test eax, eax
    jnz .out
    mov rdi, r12
    mov rsi, r13
    mov edx, 0o777
    call dir_make_all
    JERR .out
    mov rdi, rbx
    mov rsi, r14
    LSTR rdx, rcx, "{}"
    xor r8d, r8d
    call file_create
.out:
    LEAVE

; ---- locked update ----

; keep_comments: copy a file aside before rewriting it when it holds comments.
; in  rdi = ARENA*, rsi, rdx = path     out rax = 0 / error
PRIV keep_comments
    ENTER STAT_size + 32
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    mov rcx, 64 << 20
    call file_read
    test rax, rax
    jns .read
    cmp rax, -ENOENT
    jne .out
    xor eax, eax
    jmp .out
.read:
    mov r14, rax
    mov r15, rdx
    mov rdi, rax
    mov rsi, rdx
    call utf8_check
    cmp rax, r15
    jne .keep
    ; a // outside a string is a comment
    xor ecx, ecx                    ; position
    xor edx, edx                    ; inside a string
.scan:
    cmp rcx, r15
    jae .none
    movzx eax, byte [r14 + rcx]
    test edx, edx
    jz .outside
    cmp al, '\'
    jne .quote
    add rcx, 2
    jmp .scan
.quote:
    cmp al, '"'
    jne .step
    xor edx, edx
    jmp .step
.outside:
    cmp al, '"'
    jne .slash
    mov edx, 1
    jmp .step
.slash:
    cmp al, '/'
    jne .step
    cmp byte [r14 + rcx + 1], '/'
    je .keep
.step:
    inc rcx
    jmp .scan
.none:
    xor eax, eax
    jmp .out
.keep:
    mov qword [L(STAT_size)], 1     ; number of the copy
.name:
    sub rsp, BUF_size + 8
    mov qword [rsp], 0
    mov qword [rsp + 8], 0
    mov qword [rsp + 16], 0
    mov rdi, rsp
    mov rsi, r12
    mov rdx, r13
    call buf_append
    mov rdi, rsp
    LSTR rsi, rdx, ".bak"
    call buf_append
    cmp qword [L(STAT_size)], 1
    je .built
    mov rdi, rsp
    mov esi, '.'
    call buf_byte
    mov rdi, rsp
    mov rsi, [L(STAT_size)]
    call buf_u64
.built:
    mov rdi, rbx
    mov rsi, rsp
    call buf_dup
    mov [L(STAT_size + 8)], rax
    mov [L(STAT_size + 16)], rdx
    mov rdi, rsp
    call buf_free
    add rsp, BUF_size + 8
    mov rdi, [L(STAT_size + 8)]
    mov rsi, [L(STAT_size + 16)]
    mov rdx, r14
    mov rcx, r15
    xor r8d, r8d
    call file_create
    cmp rax, -EEXIST
    jne .out
    inc qword [L(STAT_size)]
    jmp .name
.out:
    LEAVE

; scfg_update_json: read a configuration file, let the callback change the object, and
; replace the file, all under Pi's lock.
; in  rdi, rsi = file name, rdx = callback(rdi = object, rsi = ARENA*, rdx = context) ->
;     rax = 0 to write, 1 to leave the file, negative error; rcx = context
; out rax = 0 / negative
FUNC scfg_update_json
    ENTER BUF_size + STAT_size + 96
    %define .name   L(0)
    %define .nlen   L(8)
    %define .fn     L(16)
    %define .ctx    L(24)
    %define .path   L(32)
    %define .plen   L(40)
    %define .lock   L(48)
    %define .llen   L(56)
    %define .doc    L(64)
    %define .mode   L(72)
    %define .buf    L(96)
    %define .stat   L(96 + BUF_size)
    mov [.name], rdi
    mov [.nlen], rsi
    mov [.fn], rdx
    mov [.ctx], rcx
    xor eax, eax
    mov [.buf], rax
    mov [.buf + 8], rax
    mov [.buf + 16], rax
    mov rdi, [.name]
    mov rsi, [.nlen]
    call agent_file
    JERR .out
    mov [.path], rax
    mov [.plen], rdx
    call env_agent_dir
    mov rdi, rax
    mov rsi, rdx
    mov edx, 0o777
    call dir_make_all
    JERR .out
    ; how long to wait, and when a lock is stale
    mov rdi, [.name]
    mov rsi, [.nlen]
    LSTR rdx, rcx, "auth.json"
    call str_eq
    mov edx, 180
    mov ecx, 10000
    test eax, eax
    jz .lock_it
    mov edx, 30000
    mov ecx, 30000
.lock_it:
    mov rdi, [.path]
    mov rsi, [.plen]
    call sutil_lock
    JERR .out
    mov [.lock], rax
    mov [.llen], rdx
    ; read
    mov rdi, [.name]
    mov rsi, [.nlen]
    LSTR rdx, rcx, "settings.json"
    call str_eq
    test eax, eax
    jz .auth
    call env_agent_dir
    mov rsi, rax
    lea rdi, [arena_cfg]
    call scfg_settings_of
    jmp .have
.auth:
    mov rdi, [.name]
    mov rsi, [.nlen]
    LSTR rdx, rcx, "auth.json"
    call str_eq
    test eax, eax
    jz .plain
    lea rdi, [arena_cfg]
    call scfg_auth_json
    jmp .have
.plain:
    lea rdi, [arena_cfg]
    mov rsi, [.path]
    mov rdx, [.plen]
    call sutil_json_file
    cmp rax, -ENOENT
    jne .have
    lea rdi, [arena_cfg]
    call json_new_obj
.have:
    test rax, rax
    js .unlock
    mov [.doc], rax
    cmp byte [rax + JN.type], JT_OBJ
    jne .shape
    mov rdi, rax
    lea rsi, [arena_cfg]
    mov rdx, [.ctx]
    call [.fn]
    test rax, rax
    js .unlock
    jnz .unchanged
    ; write
    lea rdi, [.buf]
    mov rsi, [.doc]
    mov edx, 2
    call json_write_pretty
    JERR .unlock
    mov rdi, [.name]
    mov rsi, [.nlen]
    LSTR rdx, rcx, "auth.json"
    call str_eq
    mov r12d, eax
    test eax, eax
    jz .newline
    mov rax, [.doc]
    cmp qword [rax + JN.len], 0
    jne .newline
    jmp .mode_of
.newline:
    lea rdi, [.buf]
    mov esi, 10
    call buf_byte
.mode_of:
    ; credentials are owner-only on every write, other files keep their mode
    mov qword [.mode], 0o600
    test r12d, r12d
    jnz .backup
    mov rdi, [.path]
    mov rsi, [.plen]
    lea rdx, [.stat]
    call file_stat
    test rax, rax
    js .backup
    mov eax, [.stat + STAT.mode]
    and eax, 0o7777
    mov [.mode], rax
.backup:
    test r12d, r12d
    jnz .replace
    lea rdi, [arena_cfg]
    mov rsi, [.path]
    mov rdx, [.plen]
    call keep_comments
    JERR .unlock
.replace:
    mov rdi, [.path]
    mov rsi, [.plen]
    mov rdx, [.buf]
    mov rcx, [.buf + 8]
    mov r8, [.mode]
    call file_write_atomic
    jmp .unlock
.shape:
    ERRF "Expected %s to contain an object", qword [.name], qword [.nlen]
    jmp .unlock
.unchanged:
    xor eax, eax
.unlock:
    mov r12, rax
    mov rdi, [.lock]
    mov rsi, [.llen]
    call sutil_unlock
    mov rax, r12
.out:
    mov r12, rax
    lea rdi, [.buf]
    call buf_free
    mov rax, r12
    LEAVE
%undef .name
%undef .nlen
%undef .fn
%undef .ctx
%undef .path
%undef .plen
%undef .lock
%undef .llen
%undef .doc
%undef .mode
%undef .buf
%undef .stat

; scfg_session_dir_setting: the folder for session files, when one was configured:
; --session-dir, TYPO_SESSION_DIR, PI_CODING_AGENT_SESSION_DIR, the project's sessionDir
; (before the trust question only a folder inside the project counts), the global one.
; in  rdi = ARGS*, rsi, rdx = launch folder
; out rax, rdx = absolute path; 0, 0 when unset; rax negative on failure
FUNC scfg_session_dir_setting
    ENTER 64
    mov rbx, rdi
    mov [L(0)], rsi
    mov [L(8)], rdx
    mov r12, [rbx + ARGS.session_dir + STR.ptr]
    mov r13, [rbx + ARGS.session_dir + STR.len]
    test r12, r12
    jz .env
    test r13, r13
    jnz .resolve
.env:
    LSTR rdi, rsi, "TYPO_SESSION_DIR"
    call env_get
    mov r12, rax
    mov r13, rdx
    test rdx, rdx
    jnz .resolve
    LSTR rdi, rsi, "PI_CODING_AGENT_SESSION_DIR"
    call env_get
    mov r12, rax
    mov r13, rdx
    test rdx, rdx
    jnz .resolve
    call env_agent_dir
    JERR .out
    mov rsi, rax
    call runtime_settings
    mov r14, rax                    ; global
    cmp byte [rbx + ARGS.trust], 2
    je .global
    lea rdi, [arena_perm]
    mov rsi, [L(0)]
    mov rdx, [L(8)]
    call path_canonical
    test rax, rax
    js .global
    mov [L(16)], rax
    mov [L(24)], rdx
    mov rdi, rax
    mov rsi, rdx
    LSTR rdx, rcx, ".pi"
    call sutil_join
    mov rsi, rax
    call runtime_settings
    JSTR rax, "sessionDir"
    test rax, rax
    jz .global
    mov r12, rax
    mov r13, rdx
    cmp byte [rbx + ARGS.trust], 1
    je .local
    lea rdi, [arena_cfg]
    call trust_store
    JERR .out
    mov rdi, rax
    mov rsi, [L(16)]
    mov rdx, [L(24)]
    call scfg_saved_trust
    JERR .out
    cmp eax, 1
    je .local
    cmp eax, 2
    je .global
    JSTR r14, "defaultProjectTrust"
    mov rdi, rax
    mov rsi, rdx
    LSTR rdx, rcx, "always"
    call str_eq
    test eax, eax
    jnz .local
    mov rdi, [L(16)]
    mov rsi, [L(24)]
    mov rdx, r12
    mov rcx, r13
    call stays_inside
    test eax, eax
    jz .global
.local:
    test r13, r13
    jnz .resolve
.global:
    JSTR r14, "sessionDir"
    mov r12, rax
    mov r13, rdx
    test rdx, rdx
    jnz .resolve
    xor eax, eax
    xor edx, edx
    jmp .out
.resolve:
    lea rdi, [arena_perm]
    mov rsi, r12
    mov rdx, r13
    call path_from_input
    JERR .out
    mov rcx, rax
    mov r8, rdx
    lea rdi, [arena_perm]
    mov rsi, [L(0)]
    mov rdx, [L(8)]
    call path_resolve
.out:
    LEAVE

; stays_inside: is a configured folder a plain path below the project, with no "..", "~"
; or link leading elsewhere?  in rdi, rsi = project, rdx, rcx = folder  out eax
PRIV stays_inside
    ENTER STAT_size + 16
    mov r12, rdi
    mov r13, rsi
    mov r14, rdx
    mov r15, rcx
    test r15, r15
    jz .yes
    cmp byte [r14], '~'
    je .no
    cmp byte [r14], '/'
    je .no
    xor ebx, ebx                    ; start of the part
.part:
    cmp rbx, r15
    jae .yes
    lea rdi, [r14 + rbx]
    mov rsi, r15
    sub rsi, rbx
    mov edx, '/'
    call str_find_byte
    mov rcx, r15
    sub rcx, rbx
    test rax, rax
    cmovs rax, rcx
    mov [L(STAT_size)], rax         ; length of the part
    test rax, rax
    jz .step
    cmp byte [r14 + rbx], '.'
    jne .normal
    cmp rax, 1
    je .step
    cmp rax, 2
    jne .normal
    cmp byte [r14 + rbx + 1], '.'
    je .no
.normal:
    mov rdi, r12
    mov rsi, r13
    lea rdx, [r14 + rbx]
    mov rcx, [L(STAT_size)]
    call sutil_join
    mov r12, rax
    mov r13, rdx
    mov rdi, rax
    mov rsi, rdx
    lea rdx, [L(0)]
    call file_lstat
    test rax, rax
    js .step
    mov eax, [L(STAT.mode)]
    and eax, S_IFMT
    cmp eax, S_IFLNK
    je .no
.step:
    add rbx, [L(STAT_size)]
    inc rbx
    jmp .part
.yes:
    mov eax, 1
    LEAVE
.no:
    xor eax, eax
    LEAVE
