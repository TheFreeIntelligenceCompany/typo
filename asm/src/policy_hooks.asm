; Module "policy": config hooks (hooks.rs). Shell commands from the `hooks` section of
; settings.json run at fixed points of a session; they run side by side on the event loop.
%include "src/policy.inc"
%include "src/policy_hooks.inc"

API pol_hooks_load, pol_hooks_has, pol_hooks_run, pol_hooks_cancel, pol_hooks_describe
API pol_hook_warnings, pol_project_dir, pol_hooks_free
API pol_regex, pol_notify, sess_id, sess_file, scfg_cwd

MAX_OUTPUT  equ 1 << 20
MAX_JOBS    equ 64
TIMEOUT_DEFAULT equ 60

struc HENT
    .event    resq 1
    .matcher  resb STR_size
    .command  resb STR_size         ; NUL-ended
    .secs     resq 1                ; double
    .project  resq 1
endstruc

struc JOB
    .run      resq 1
    .entry    resq 1
    .pid      resq 1
    .in       resq 1                ; -1 closed
    .out      resq 1
    .err      resq 1
    .off      resq 1                ; of the input written so far
    .outb     resb BUF_size
    .errb     resb BUF_size
    .timer    resq 1
    .why      resb STR_size         ; set when the command did not finish on its own
    .trunc    resq 1
    .status   resq 1
    .done     resq 1
endstruc

struc RUNX
    .head     resb HOOKRUN_size
    .cb       resq 1
    .ctx      resq 1
    .event    resq 1
    .njobs    resq 1
    .left     resq 1
    .cancelled resq 1
    .stdin    resb BUF_size
    .jobs     resb MAX_JOBS * JOB_size
endstruc

section .bss
alignb 16
arena_hooks:   resb ARENA_size
entries:       resb BUF_size        ; HENT rows
warnings:      resb BUF_size        ; STR rows
scratch:       resb BUF_size
chunk:         resb 16384

section .rodata
ev0: db "SessionStart", 0
ev1: db "SessionEnd", 0
ev2: db "UserPromptSubmit", 0
ev3: db "PreToolUse", 0
ev4: db "PostToolUse", 0
ev5: db "Stop", 0
ev6: db "Notification", 0
align 8
events:  dq ev0, 12, ev1, 10, ev2, 16, ev3, 10, ev4, 11, ev5, 4, ev6, 12
double60: dq 60.0
double1000: dq 1000.0
double_max: dq 1.0e12
sh_path:  db "/bin/sh", 0
sh_name:  db "sh", 0
sh_c:     db "-c", 0

section .text

; keep: a NUL-ended copy in the hooks arena.  in rdi, rsi = text   out rax, rdx
PRIV keep
    mov rdx, rsi
    mov rsi, rdi
    lea rdi, [arena_hooks]
    jmp arena_dup

; warn: keep a warning.  in rdi, rsi = text
PRIV warn
    push rbx
    call keep
    mov rsi, rax
    lea rdi, [warnings]
    call buf_str
    pop rbx
    ret

%macro WARNF 1+
    mov qword [scratch + BUF.len], 0
    lea rbx, [scratch]
    BFMT rbx, %1
    mov rdi, [scratch + BUF.ptr]
    mov rsi, [scratch + BUF.len]
    call warn
%endmacro

; scope_name: in edi = project    out rax, rdx
PRIV scope_name
    LSTR rax, rdx, "user"
    test edi, edi
    jz .out
    LSTR rax, rdx, "project"
.out:
    ret

; add_section: the hooks of one settings file.  in rdi = its root node, rsi = project
PRIV add_section
    ENTER 176
%define SCOPE L(0)
%define SCOPEN L(8)
%define EVENT L(16)
%define GROUP L(24)
%define HOOK L(32)
%define MATCH L(40)
%define MATCHN L(48)
%define SECS L(56)
%define PROJECT L(64)
%define GROUPS L(72)
%define ENT L(80)            ; HENT
    mov [PROJECT], rsi
    mov r12, rdi
    mov rdi, rsi
    call scope_name
    mov [SCOPE], rax
    mov [SCOPEN], rdx
    JGET r12, "hooks"
    mov rbx, rax
    test rax, rax
    jz .out
    cmp byte [rax + JN.type], JT_NULL
    je .out
    cmp byte [rax + JN.type], JT_OBJ
    je .object
    WARNF "%s settings: `hooks` must be an object", qword [SCOPE], qword [SCOPEN]
    jmp .out
.object:
    mov rdi, rbx
    call json_first
    mov r13, rax                    ; the groups of one event
.event:
    test r13, r13
    jz .out
    xor r14d, r14d
    lea r15, [events]
.which:
    mov rdi, [r13 + JN.key]
    mov rsi, [r13 + JN.klen]
    mov rdx, [r15]
    mov rcx, [r15 + 8]
    call str_eq
    test eax, eax
    jnz .known
    add r15, 16
    inc r14d
    cmp r14d, 7
    jb .which
    WARNF "%s settings: unknown hook event `%s` (events: SessionStart, SessionEnd, UserPromptSubmit, PreToolUse, PostToolUse, Stop, Notification)", qword [SCOPE], qword [SCOPEN], qword [r13 + JN.key], qword [r13 + JN.klen]
    jmp .next_event
.known:
    mov [EVENT], r14
    cmp byte [r13 + JN.type], JT_ARR
    je .groups
    WARNF '%s settings: %s must be an array of {"matcher", "hooks"} groups; its hooks are not installed', qword [SCOPE], qword [SCOPEN], qword [r13 + JN.key], qword [r13 + JN.klen]
    jmp .next_event
.groups:
    mov rdi, r13
    call json_first
    mov r14, rax                    ; group
.group:
    test r14, r14
    jz .next_event
    JGET r14, "hooks"
    mov r15, rax
    mov rdi, rax
    call json_type
    cmp eax, JT_ARR
    je .hooks
    WARNF '%s settings: %s: each group needs a `hooks` array of {"command"} objects; one without it is not installed', qword [SCOPE], qword [SCOPEN], qword [r13 + JN.key], qword [r13 + JN.klen]
    jmp .next_group
.hooks:
    xor eax, eax
    mov [MATCH], rax
    mov [MATCHN], rax
    JGET r14, "matcher"
    test rax, rax
    jz .matched
    cmp byte [rax + JN.type], JT_NULL
    je .matched
    cmp byte [rax + JN.type], JT_STR
    je .string
    WARNF '%s settings: %s: `matcher` must be a string such as "bash|write"; this group matches everything', qword [SCOPE], qword [SCOPEN], qword [r13 + JN.key], qword [r13 + JN.klen]
    jmp .matched
.string:
    mov rdi, rax
    call json_str
    mov rdi, rax
    mov rsi, rdx
    call str_trim_js
    mov [MATCH], rax
    mov [MATCHN], rdx
    test rdx, rdx
    jz .matched
    cmp rdx, 1
    jne .check
    cmp byte [rax], '*'
    je .everything
.check:
    mov rdi, rax
    mov rsi, rdx
    xor edx, edx
    xor ecx, ecx
    call pol_regex
    test eax, eax
    jns .matched
    WARNF "%s settings: %s: invalid matcher `%s`: regex parse error", qword [SCOPE], qword [SCOPEN], qword [r13 + JN.key], qword [r13 + JN.klen], qword [MATCH], qword [MATCHN]
    jmp .next_group
.everything:
    ; `*` is shown as written and matches everything
    jmp .matched
.matched:
    mov rdi, r15
    call json_first
    mov r15, rax                    ; hook
.hook:
    test r15, r15
    jz .next_group
    JSTR r15, "command"
    test rax, rax
    jz .unsupported
    mov rdi, rax
    mov rsi, rdx
    call str_trim_js
    test rdx, rdx
    jz .unsupported
    mov [ENT + HENT.command + STR.ptr], rax
    mov [ENT + HENT.command + STR.len], rdx
    JSTR r15, "type"
    test rax, rax
    jz .kind                        ; absent means command
    STREQ rax, rdx, "command"
    jz .unsupported
.kind:
    mov rax, [double60]
    mov [SECS], rax
    JGET r15, "timeout"
    test rax, rax
    jz .timed
    cmp byte [rax + JN.type], JT_NULL
    je .timed
    cmp byte [rax + JN.type], JT_NUM
    jne .badtime
    mov rdi, rax
    call json_f64
    xorpd xmm1, xmm1
    ucomisd xmm0, xmm1
    jbe .badtime
    ucomisd xmm0, [double_max]
    ja .badtime
    movsd [SECS], xmm0
    jmp .timed
.badtime:
    WARNF "%s settings: %s: `timeout` must be a number of seconds above 0; using 60", qword [SCOPE], qword [SCOPEN], qword [r13 + JN.key], qword [r13 + JN.klen]
.timed:
    mov rdi, [ENT + HENT.command + STR.ptr]
    mov rsi, [ENT + HENT.command + STR.len]
    call keep
    mov [ENT + HENT.command + STR.ptr], rax
    mov rdi, [MATCH]
    mov rsi, [MATCHN]
    call keep
    mov [ENT + HENT.matcher + STR.ptr], rax
    mov [ENT + HENT.matcher + STR.len], rdx
    mov rax, [EVENT]
    mov [ENT + HENT.event], rax
    mov rax, [SECS]
    mov [ENT + HENT.secs], rax
    mov rax, [PROJECT]
    mov [ENT + HENT.project], rax
    lea rdi, [entries]
    lea rsi, [ENT]
    mov edx, HENT_size
    call buf_append
    jmp .next_hook
.unsupported:
    WARNF "%s settings: %s: only `command` hooks with a command are supported", qword [SCOPE], qword [SCOPEN], qword [r13 + JN.key], qword [r13 + JN.klen]
.next_hook:
    mov r15, [r15 + JN.next]
    jmp .hook
.next_group:
    mov r14, [r14 + JN.next]
    jmp .group
.next_event:
    mov r13, [r13 + JN.next]
    jmp .event
.out:
    LEAVE
%undef SCOPE
%undef SCOPEN
%undef EVENT
%undef GROUP
%undef HOOK
%undef MATCH
%undef MATCHN
%undef SECS
%undef PROJECT
%undef GROUPS
%undef ENT

; settings_of: parse <rdi, rsi = folder>/<rdx, rcx = name>.  out rax = root or 0
PRIV settings_of
    ENTER
    mov r8, rcx
    mov rcx, rdx
    mov rdx, rsi
    mov rsi, rdi
    lea rdi, [arena_hooks]
    call path_join
    lea rdi, [arena_hooks]
    mov rsi, rax
    call json_parse_file
    test rax, rax
    jns .out
    xor eax, eax
.out:
    LEAVE

; pol_hooks_load: the user's hooks, then a trusted project's.
; in  rdi, rsi = session folder, edx = trusted
FUNC pol_hooks_load
    ENTER
    mov r12, rdi
    mov r13, rsi
    mov r14d, edx
    mov qword [entries + BUF.len], 0
    mov qword [warnings + BUF.len], 0
    lea rdi, [arena_hooks]
    call arena_reset
    call env_agent_dir
    test rax, rax
    js .project
    mov rdi, rax
    mov rsi, rdx
    LSTR rdx, rcx, "settings.json"
    call settings_of
    test rax, rax
    jz .project
    mov rdi, rax
    xor esi, esi
    call add_section
.project:
    test r14d, r14d
    jz .out
    mov rdi, r12
    mov rsi, r13
    LSTR rdx, rcx, ".pi/settings.json"
    call settings_of
    test rax, rax
    jz .out
    mov rdi, rax
    mov esi, 1
    call add_section
.out:
    LEAVE

; pol_hooks_has: in edi = EV_*      out eax
FUNC pol_hooks_has
    mov rcx, [entries + BUF.ptr]
    mov rdx, rcx
    add rdx, [entries + BUF.len]
.next:
    xor eax, eax
    cmp rcx, rdx
    jae .out
    cmp [rcx + HENT.event], rdi
    lea rcx, [rcx + HENT_size]
    jne .next
    mov eax, 1
.out:
    ret

; pol_hook_warnings: out rax = STR rows, rdx = their bytes
FUNC pol_hook_warnings
    mov rax, [warnings + BUF.ptr]
    mov rdx, [warnings + BUF.len]
    ret

; pol_hooks_describe: what /hooks answers.  in rdi = BUF*, esi = the folder is trusted
FUNC pol_hooks_describe
    ENTER 16
    mov rbx, rdi
    mov r15d, esi
    mov rax, [entries + BUF.len]
    xor edx, edx
    mov ecx, HENT_size
    div rcx
    mov r14, rax
    test rax, rax
    jnz .count
    BFMT rbx, "No hooks configured. Add a `hooks` section to settings.json; see `typo guide hooks`."
    jmp .warnings
.count:
    BFMT rbx, "%u hook", r14
    cmp r14, 1
    je .one
    BFMT rbx, "s"
.one:
    mov rdi, rbx
    mov esi, ':'
    call buf_byte
    xor r12d, r12d                  ; event
.event:
    mov r13, [entries + BUF.ptr]
.entry:
    mov rax, [entries + BUF.ptr]
    add rax, [entries + BUF.len]
    cmp r13, rax
    jae .next_event
    cmp [r13 + HENT.event], r12
    jne .skip
    mov rax, r12
    shl rax, 4
    lea rcx, [events]
    BFMT rbx, `\n  %s`, qword [rcx + rax], qword [rcx + rax + 8]
    cmp qword [r13 + HENT.matcher + STR.len], 0
    je .command
    BFMT rbx, " [%s]", qword [r13 + HENT.matcher + STR.ptr], qword [r13 + HENT.matcher + STR.len]
.command:
    mov edi, [r13 + HENT.project]
    call scope_name
    mov [L(0)], rax
    mov [L(8)], rdx
    BFMT rbx, "  %s  (%s, ", qword [r13 + HENT.command + STR.ptr], qword [r13 + HENT.command + STR.len], qword [L(0)], qword [L(8)]
    mov rdi, rbx
    movsd xmm0, [r13 + HENT.secs]
    call buf_f64
    BFMT rbx, "s)"
.skip:
    add r13, HENT_size
    jmp .entry
.next_event:
    inc r12
    cmp r12, 7
    jb .event
.warnings:
    xor r12d, r12d
.warning:
    cmp r12, [warnings + BUF.len]
    jae .untrusted
    mov rax, [warnings + BUF.ptr]
    add rax, r12
    BFMT rbx, `\n  ! %s`, qword [rax], qword [rax + 8]
    add r12, STR_size
    jmp .warning
.untrusted:
    test r15d, r15d
    jnz .out
    BFMT rbx, `\nThis folder is not trusted, so hooks of its own are not loaded. /trust changes that.`
.out:
    LEAVE

; pol_project_dir: the nearest folder upwards with .git or .pi, else the folder itself.
; in  rdi = ARENA*, rsi, rdx = folder   out rax, rdx (NUL-ended)
FUNC pol_project_dir
    ENTER 16
    mov r12, rdi
    mov r13, rsi
    mov r14, rdx
    mov rbx, rdx                    ; length of the candidate
.candidate:
    mov rdi, r12
    mov rsi, r13
    mov rdx, rbx
    LSTR rcx, r8, ".git"
    call path_join
    mov rdi, rax
    mov rsi, rdx
    call file_exists
    test eax, eax
    jnz .found
    mov rdi, r12
    mov rsi, r13
    mov rdx, rbx
    LSTR rcx, r8, ".pi/."
    call path_join
    mov rdi, rax
    mov rsi, rdx
    call file_exists
    test eax, eax
    jnz .found
    cmp rbx, 1
    jbe .none
.up:
    dec rbx
    cmp byte [r13 + rbx], '/'
    jne .up
    test rbx, rbx
    jnz .candidate
    mov ebx, 1
    jmp .candidate
.none:
    mov rbx, r14
.found:
    mov rdi, r12
    mov rsi, r13
    mov rdx, rbx
    call arena_dup
    LEAVE

; ---- running ----

; matches: does an entry apply to the event's target?  in rdi = HENT*, rsi, rdx = target
; (0 = none), rcx = fields       out eax
PRIV matches
    ENTER
    mov r12, rdi
    mov r13, rsi
    mov r14, rdx
    mov r15, rcx
    cmp qword [r12 + HENT.matcher + STR.len], 0
    je .yes
    STREQ [r12 + HENT.matcher + STR.ptr], [r12 + HENT.matcher + STR.len], "*"
    jnz .yes
    test r13, r13
    jz .no
    mov rdi, [r12 + HENT.matcher + STR.ptr]
    mov rsi, [r12 + HENT.matcher + STR.len]
    mov rdx, r13
    mov rcx, r14
    call pol_regex
    cmp eax, 1
    je .yes
    ; a command started in the background is a shell command too
    STREQ r13, r14, "background_shell"
    jz .no
    JGET r15, "tool_input"
    mov rbx, rax
    JSTR rbx, "action"
    test rax, rax
    jz .no
    mov rdi, rax
    mov rsi, rdx
    call str_trim_js
    mov rdi, rax
    mov rsi, rdx
    LSTR rdx, rcx, "start"
    call str_eq_ci
    test eax, eax
    jz .no
    mov rdi, [r12 + HENT.matcher + STR.ptr]
    mov rsi, [r12 + HENT.matcher + STR.len]
    LSTR rdx, rcx, "bash"
    call pol_regex
    cmp eax, 1
    je .yes
    mov rdi, [r12 + HENT.matcher + STR.ptr]
    mov rsi, [r12 + HENT.matcher + STR.len]
    LSTR rdx, rcx, "powershell"
    call pol_regex
    cmp eax, 1
    je .yes
.no:
    xor eax, eax
    LEAVE
.yes:
    mov eax, 1
    LEAVE

; pol_hooks_run: run every matching command of an event.
; in  rdi = EV_*, rsi, rdx = target (0 = none), rcx = object of the event's own fields,
;     r8 = callback(rdi = context, rsi = HOOKRUN*), r9 = context
; out rax = 0 when nothing matches (no callback), else the run; the callback comes later,
;     from the loop, and the run is gone when it returns
FUNC pol_hooks_run
    ENTER 112
%define EV L(0)
%define TARGET L(8)
%define TLEN L(16)
%define FIELDS L(24)
%define CB L(32)
%define CTX L(40)
%define RUN L(48)
%define ENVP L(56)
%define CWD L(64)
%define CWDN L(72)
%define PROOT L(80)
%define EVNAME L(88)
%define EVLEN L(96)
    mov [EV], rdi
    mov [TARGET], rsi
    mov [TLEN], rdx
    mov [FIELDS], rcx
    mov [CB], r8
    mov [CTX], r9
    mov qword [RUN], 0
    mov rbx, [entries + BUF.ptr]
.entry:
    mov rax, [entries + BUF.ptr]
    add rax, [entries + BUF.len]
    cmp rbx, rax
    jae .collected
    mov rax, [EV]
    cmp [rbx + HENT.event], rax
    jne .skip
    mov rdi, rbx
    mov rsi, [TARGET]
    mov rdx, [TLEN]
    mov rcx, [FIELDS]
    call matches
    test eax, eax
    jz .skip
    cmp qword [RUN], 0
    jne .have
    mov edi, RUNX_size
    call mem_map
    mov [RUN], rax
    mov [rax + HOOKRUN.mapped], rdx
.have:
    ; the same command twice (user and project) runs once
    mov r12, [RUN]
    xor r13d, r13d
.seen:
    cmp r13, [r12 + RUNX.njobs]
    jae .new
    imul rax, r13, JOB_size
    mov rax, [r12 + RUNX.jobs + rax + JOB.entry]
    mov rdi, [rax + HENT.command + STR.ptr]
    mov rsi, [rax + HENT.command + STR.len]
    mov rdx, [rbx + HENT.command + STR.ptr]
    mov rcx, [rbx + HENT.command + STR.len]
    call str_eq
    test eax, eax
    jnz .skip
    inc r13
    jmp .seen
.new:
    cmp r13, MAX_JOBS
    jae .skip
    imul rax, r13, JOB_size
    lea rax, [r12 + RUNX.jobs + rax]
    mov [rax + JOB.run], r12
    mov [rax + JOB.entry], rbx
    mov qword [rax + JOB.in], -1
    mov qword [rax + JOB.out], -1
    mov qword [rax + JOB.err], -1
    inc qword [r12 + RUNX.njobs]
.skip:
    add rbx, HENT_size
    jmp .entry
.collected:
    mov r12, [RUN]
    test r12, r12
    jz .none
    mov rax, [CB]
    mov [r12 + RUNX.cb], rax
    mov rax, [CTX]
    mov [r12 + RUNX.ctx], rax
    mov rax, [EV]
    mov [r12 + RUNX.event], rax
    shl rax, 4
    lea rcx, [events]
    mov rdx, [rcx + rax + 8]
    mov rax, [rcx + rax]
    mov [EVNAME], rax
    mov [EVLEN], rdx
    ; the JSON the commands read
    lea rdi, [r12 + HOOKRUN.arena]
    call scfg_cwd
    mov [CWD], rax
    mov [CWDN], rdx
    lea rdi, [r12 + HOOKRUN.arena]
    mov rsi, rax
    call pol_project_dir
    mov [PROOT], rax
    lea rbx, [r12 + RUNX.stdin]
    BFMT rbx, '{"session_id":'
    call sess_id
    mov rdi, rbx
    mov rsi, rax
    call json_write_str
    BFMT rbx, ',"cwd":'
    mov rdi, rbx
    mov rsi, [CWD]
    mov rdx, [CWDN]
    call json_write_str
    BFMT rbx, ',"hook_event_name":"%s"', qword [EVNAME], qword [EVLEN]
    call sess_file
    test rax, rax
    jz .fields
    mov r13, rax
    mov r14, rdx
    BFMT rbx, ',"transcript_path":'
    mov rdi, rbx
    mov rsi, r13
    mov rdx, r14
    call json_write_str
.fields:
    mov rdi, [FIELDS]
    call json_first
    mov r13, rax
.field:
    test r13, r13
    jz .closed
    mov rdi, rbx
    mov esi, ','
    call buf_byte
    mov rdi, rbx
    mov rsi, [r13 + JN.key]
    mov rdx, [r13 + JN.klen]
    call json_write_str
    mov rdi, rbx
    mov esi, ':'
    call buf_byte
    mov rdi, rbx
    mov rsi, r13
    call json_write
    mov r13, [r13 + JN.next]
    jmp .field
.closed:
    mov rdi, rbx
    mov esi, '}'
    call buf_byte
    ; the environment
    mov rdi, [PROOT]
    call str_len
    mov [EVLEN + 8], rax
    lea rdi, [r12 + HOOKRUN.arena]
    mov rsi, [g_envp]
    LSTR rdx, rcx, "TYPO_PROJECT_DIR"
    mov r8, [PROOT]
    mov r9, [EVLEN + 8]
    call proc_env_set
    lea rdi, [r12 + HOOKRUN.arena]
    mov rsi, rax
    LSTR rdx, rcx, "CLAUDE_PROJECT_DIR"
    mov r8, [PROOT]
    mov r9, [EVLEN + 8]
    call proc_env_set
    mov r13, rax
    mov rax, [r12 + RUNX.event]
    shl rax, 4
    lea rcx, [events]
    mov r8, [rcx + rax]
    mov r9, [rcx + rax + 8]
    lea rdi, [r12 + HOOKRUN.arena]
    mov rsi, r13
    LSTR rdx, rcx, "TYPO_HOOK_EVENT"
    call proc_env_set
    mov [ENVP], rax
    ; start them all
    xor r13d, r13d
.start:
    cmp r13, [r12 + RUNX.njobs]
    jae .started
    imul rax, r13, JOB_size
    lea rdi, [r12 + RUNX.jobs + rax]
    mov rsi, [ENVP]
    mov rdx, [CWD]
    call start_job
    inc r13
    jmp .start
.started:
    cmp qword [r12 + RUNX.left], 0
    jne .running
    lea rdi, [finalize]
    mov rsi, r12
    call loop_defer
.running:
    mov rax, r12
    LEAVE
.none:
    xor eax, eax
    LEAVE
%undef EV
%undef TARGET
%undef TLEN
%undef FIELDS
%undef CB
%undef CTX
%undef RUN
%undef ENVP
%undef CWD
%undef CWDN
%undef PROOT
%undef EVNAME
%undef EVLEN

; job_why: the command did not finish by itself.  in rdi = JOB*, rsi, rdx = text
PRIV job_why
    push rbx
    mov rbx, rdi
    mov rax, [rbx + JOB.run]
    lea rdi, [rax + HOOKRUN.arena]
    call arena_dup
    mov [rbx + JOB.why + STR.ptr], rax
    mov [rbx + JOB.why + STR.len], rdx
    pop rbx
    ret

; start_job: in rdi = JOB*, rsi = environment, rdx = folder (NUL-ended)
PRIV start_job
    ENTER SPAWN_size + 64
%define SP L(0)
%define ARGV L(SPAWN_size)
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    lea rdi, [SP]
    mov esi, SPAWN_size
    call mem_zero
    lea rax, [sh_name]
    mov [ARGV], rax
    lea rax, [sh_c]
    mov [ARGV + 8], rax
    mov rax, [rbx + JOB.entry]
    mov rdi, [rax + HENT.command + STR.ptr]
    mov [ARGV + 16], rdi
    mov rsi, [rax + HENT.command + STR.len]
    call tool_nul                   ; the shell would run the part before it
    test rax, rax
    js .refused
    mov qword [ARGV + 24], 0
    lea rax, [sh_path]
    mov [SP + SPAWN.path], rax
    lea rax, [ARGV]
    mov [SP + SPAWN.argv], rax
    mov [SP + SPAWN.envp], r12
    mov [SP + SPAWN.cwd], r13
    mov qword [SP + SPAWN.flags], SP_PIPE_IN | SP_PIPE_OUT | SP_PIPE_ERR | SP_GROUP | SP_LISTED | SP_NONBLOCK
    lea rdi, [SP]
    call proc_spawn
    test rax, rax
    jns .running
.refused:
    mov rdi, rax
    call err_text
    mov r14, rax
    mov r15, rdx
    mov qword [scratch + BUF.len], 0
    lea r12, [scratch]
    BFMT r12, "could not start: %s", r14, r15
    mov rdi, rbx
    mov rsi, [scratch + BUF.ptr]
    mov rdx, [scratch + BUF.len]
    call job_why
    mov qword [rbx + JOB.done], 1
    LEAVE
.running:
    mov [rbx + JOB.pid], rax
    mov rax, [SP + SPAWN.in_fd]
    mov [rbx + JOB.in], rax
    mov rax, [SP + SPAWN.out_fd]
    mov [rbx + JOB.out], rax
    mov rax, [SP + SPAWN.err_fd]
    mov [rbx + JOB.err], rax
    mov rax, [rbx + JOB.run]
    inc qword [rax + RUNX.left]
    mov edi, [rbx + JOB.in]
    mov esi, 4                      ; EPOLLOUT
    lea rdx, [on_stdin]
    mov rcx, rbx
    call loop_fd_add
    mov edi, [rbx + JOB.out]
    mov esi, 1
    lea rdx, [on_output]
    mov rcx, rbx
    call loop_fd_add
    mov edi, [rbx + JOB.err]
    mov esi, 1
    lea rdx, [on_output]
    mov rcx, rbx
    call loop_fd_add
    mov rax, [rbx + JOB.entry]
    movsd xmm0, [rax + HENT.secs]
    mulsd xmm0, [double1000]
    cvtsd2si rdi, xmm0
    lea rsi, [on_timeout]
    mov rdx, rbx
    call loop_timer_add
    mov [rbx + JOB.timer], rax
    mov edi, [rbx + JOB.pid]
    lea rsi, [on_child]
    mov rdx, rbx
    call loop_child_add
    LEAVE
%undef SP
%undef ARGV

; drop: stop watching an fd of a job and close it.  in rdi = address of the fd
PRIV drop
    push rbx
    mov rbx, rdi
    mov rdi, [rbx]
    cmp rdi, -1
    je .out
    call loop_fd_del
    mov rdi, [rbx]
    call sys_close
    mov qword [rbx], -1
.out:
    pop rbx
    ret

; on_stdin: room for more of the event's JSON.  in rdi = JOB*
PRIV on_stdin
    ENTER
    mov rbx, rdi
    cmp qword [rbx + JOB.in], -1
    je .out
    mov r12, [rbx + JOB.run]
    mov rdx, [r12 + RUNX.stdin + BUF.len]
    sub rdx, [rbx + JOB.off]
    jz .close
    mov rsi, [r12 + RUNX.stdin + BUF.ptr]
    add rsi, [rbx + JOB.off]
    mov edi, [rbx + JOB.in]
    SYSCALL SYS_write
    cmp rax, -11                    ; EAGAIN
    je .out
    test rax, rax
    js .close                       ; the command does not read it
    add [rbx + JOB.off], rax
    mov rax, [rbx + JOB.off]
    cmp rax, [r12 + RUNX.stdin + BUF.len]
    jb .out
.close:
    lea rdi, [rbx + JOB.in]
    call drop
.out:
    LEAVE

; read_from: take what one stream holds.  in rbx = JOB*, r12 = address of its fd,
; r13 = its BUF
PRIV read_from
    push r14
.next:
    mov rdi, [r12]
    cmp rdi, -1
    je .out
    lea rsi, [chunk]
    mov edx, 16384
    call sys_read
    cmp rax, -11
    je .out
    cmp rax, 0
    jle .end
    mov rdx, MAX_OUTPUT
    sub rdx, [r13 + BUF.len]
    cmp rax, rdx
    jbe .all
    mov qword [rbx + JOB.trunc], 1
    mov rax, rdx
    test rax, rax
    jz .next
.all:
    mov rdi, r13
    lea rsi, [chunk]
    mov rdx, rax
    call buf_append
    jmp .next
.end:
    mov rdi, r12
    call drop
.out:
    pop r14
    ret

; on_output: in rdi = JOB*, esi = events, edx = fd
PRIV on_output
    ENTER
    mov rbx, rdi
    lea r12, [rbx + JOB.out]
    lea r13, [rbx + JOB.outb]
    cmp rdx, [r12]
    je .read
    lea r12, [rbx + JOB.err]
    lea r13, [rbx + JOB.errb]
.read:
    call read_from
    LEAVE

; stop_job: kill a command and everything it started.  in rdi = JOB*
PRIV stop_job
    mov edi, [rdi + JOB.pid]
    mov esi, 9
    jmp proc_kill_group

; on_timeout: in rdi = JOB*
PRIV on_timeout
    ENTER
    mov rbx, rdi
    mov qword [rbx + JOB.timer], 0
    mov qword [scratch + BUF.len], 0
    lea r12, [scratch]
    BFMT r12, "timed out after "
    mov rdi, r12
    mov rax, [rbx + JOB.entry]
    movsd xmm0, [rax + HENT.secs]
    call buf_f64
    BFMT r12, "s"
    mov rdi, rbx
    mov rsi, [scratch + BUF.ptr]
    mov rdx, [scratch + BUF.len]
    call job_why
    mov rdi, rbx
    call stop_job
    LEAVE

; on_child: a command ended.  in rdi = JOB*, esi = wait status
PRIV on_child
    ENTER
    mov rbx, rdi
    mov [rbx + JOB.status], rsi
    ; what it wrote; a process it left behind holding the pipes is not waited for
    lea r12, [rbx + JOB.out]
    lea r13, [rbx + JOB.outb]
    call read_from
    lea r12, [rbx + JOB.err]
    lea r13, [rbx + JOB.errb]
    call read_from
    lea rdi, [rbx + JOB.in]
    call drop
    lea rdi, [rbx + JOB.out]
    call drop
    lea rdi, [rbx + JOB.err]
    call drop
    mov rdi, [rbx + JOB.timer]
    test rdi, rdi
    jz .counted
    call loop_timer_del
.counted:
    mov qword [rbx + JOB.done], 1
    mov r12, [rbx + JOB.run]
    dec qword [r12 + RUNX.left]
    jnz .out
    mov rdi, r12
    call finalize
.out:
    LEAVE

; pol_hooks_cancel: kill what still runs; the callback still comes.  in rdi = run
FUNC pol_hooks_cancel
    ENTER
    mov r12, rdi
    cmp qword [r12 + RUNX.event], EV_SESSION_END
    je .out
    mov qword [r12 + RUNX.cancelled], 1
    xor r13d, r13d
.next:
    cmp r13, [r12 + RUNX.njobs]
    jae .out
    imul rax, r13, JOB_size
    lea rbx, [r12 + RUNX.jobs + rax]
    inc r13
    cmp qword [rbx + JOB.done], 0
    jne .next
    mov rdi, rbx
    LSTR rsi, rdx, "was cancelled"
    call job_why
    mov rdi, rbx
    call stop_job
    jmp .next
.out:
    LEAVE

; ---- what they decided ----

; add_line: append a text to one of the run's lists, lines apart.
; in  rdi = BUF*, rsi, rdx = text, rcx = separator length (1 or 2 newlines)
PRIV add_line
    ENTER
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    mov r14, rcx
    cmp qword [rbx + BUF.len], 0
    je .text
    mov rdi, rbx
    mov esi, 10
    call buf_byte
    cmp r14, 2
    jne .text
    mov rdi, rbx
    mov esi, 10
    call buf_byte
.text:
    mov rdi, rbx
    mov rsi, r12
    mov rdx, r13
    call utf8_lossy
    LEAVE

; block: in r15 = run, rsi, rdx = reason
PRIV block
    ENTER
    mov r12, rsi
    mov r13, rdx
    cmp qword [r15 + HOOKRUN.blocked], 0
    je .add
    mov rdi, [r15 + HOOKRUN.block + BUF.ptr]
    mov rsi, [r15 + HOOKRUN.block + BUF.len]
    mov rdx, r12
    mov rcx, r13
    call str_eq
    test eax, eax
    jnz .out
    ; join even when the reason so far is empty
    lea rdi, [r15 + HOOKRUN.block]
    mov esi, 10
    call buf_byte
    lea rdi, [r15 + HOOKRUN.block]
    mov rsi, r12
    mov rdx, r13
    call utf8_lossy
    LEAVE
.add:
    mov qword [r15 + HOOKRUN.blocked], 1
    lea rdi, [r15 + HOOKRUN.block]
    mov rsi, r12
    mov rdx, r13
    call utf8_lossy
.out:
    LEAVE

; notice: tell the user.  in rdi, rsi = text
PRIV notice
    jmp pol_notify

; permit: in r15 = run, edi = HP_*: the strictest wins
PRIV permit
    cmp rdi, [r15 + HOOKRUN.perm]
    jbe .out
    mov [r15 + HOOKRUN.perm], rdi
.out:
    ret

; interpret: merge one command's answer into the run.  in rdi = JOB*, r15 = run
PRIV interpret
    ENTER 80
%define CMD L(0)
%define CMDN L(8)
%define TEXT L(16)
%define TLEN L(24)
%define DENY L(32)           ; this command denied
%define WHY L(40)
%define WHYN L(48)
    mov rbx, rdi
    mov rax, [rbx + JOB.entry]
    mov rcx, [rax + HENT.command + STR.ptr]
    mov [CMD], rcx
    mov rcx, [rax + HENT.command + STR.len]
    mov [CMDN], rcx
    mov qword [scratch + BUF.len], 0
    lea r12, [scratch]
    cmp qword [rbx + JOB.why + STR.len], 0
    je .ran
    BFMT r12, "hook `%s` %s", qword [CMD], qword [CMDN], qword [rbx + JOB.why + STR.ptr], qword [rbx + JOB.why + STR.len]
    jmp .say
.ran:
    mov eax, [rbx + JOB.status]
    test al, 0x7f
    jnz .killed
    shr eax, 8
    and eax, 0xff
    jz .ok
    cmp eax, 2
    je .refused
    mov r13d, eax
    BFMT r12, "hook `%s` exited with %u", qword [CMD], qword [CMDN], r13
    jmp .detail
.killed:
    BFMT r12, "hook `%s` was killed", qword [CMD], qword [CMDN]
.detail:
    ; the first line of stderr that says something
    mov r13, [rbx + JOB.errb + BUF.ptr]
    mov r14, [rbx + JOB.errb + BUF.len]
.line:
    test r14, r14
    jz .say
    mov rdi, r13
    mov rsi, r14
    mov edx, 10
    call str_find_byte
    mov rcx, r14
    test rax, rax
    js .whole
    mov rcx, rax
.whole:
    mov [TLEN], rcx
    mov rdi, r13
    mov rsi, rcx
    call str_trim_js
    test rdx, rdx
    jnz .first
    mov rcx, [TLEN]
    cmp rcx, r14
    jae .say
    inc rcx
    add r13, rcx
    sub r14, rcx
    jmp .line
.first:
    mov r13, rax
    mov r14, rdx
    BFMT r12, ": "
    mov rdi, r12
    mov rsi, r13
    mov rdx, r14
    call utf8_lossy
.say:
    mov rdi, [scratch + BUF.ptr]
    mov rsi, [scratch + BUF.len]
    call notice
    LEAVE
.refused:
    mov rdi, [rbx + JOB.errb + BUF.ptr]
    mov rsi, [rbx + JOB.errb + BUF.len]
    call str_trim_js
    mov rsi, rax
    test rdx, rdx
    jnz .reasoned
    BFMT r12, "blocked by hook `%s`", qword [CMD], qword [CMDN]
    mov rsi, [scratch + BUF.ptr]
    mov rdx, [scratch + BUF.len]
.reasoned:
    call block
    LEAVE
.ok:
    mov rdi, [rbx + JOB.outb + BUF.ptr]
    mov rsi, [rbx + JOB.outb + BUF.len]
    call str_trim_js
    mov [TEXT], rax
    mov [TLEN], rdx
    cmp qword [rbx + JOB.trunc], 0
    je .whole_reply
    BFMT r12, "hook `%s` wrote over 1 MiB; the rest was cut off", qword [CMD], qword [CMDN]
    mov rdi, [scratch + BUF.ptr]
    mov rsi, [scratch + BUF.len]
    call notice
    ; a cut JSON reply cannot be read, and it may have said no
    cmp qword [TLEN], 0
    je .cut
    mov rax, [TEXT]
    cmp byte [rax], '{'
    jne .whole_reply
.cut:
    mov rax, [r15 + RUNX.event]
    cmp rax, EV_PRE_TOOL
    je .cut_block
    cmp rax, EV_PROMPT
    jne .out
.cut_block:
    mov qword [scratch + BUF.len], 0
    BFMT r12, "blocked because hook `%s` replied with over 1 MiB, which cannot be read", qword [CMD], qword [CMDN]
    mov rsi, [scratch + BUF.ptr]
    mov rdx, [scratch + BUF.len]
    call block
    LEAVE
.whole_reply:
    cmp qword [TLEN], 0
    je .out
    mov rax, [TEXT]
    cmp byte [rax], '{'
    jne .plain
    lea rdi, [r15 + HOOKRUN.arena]
    mov rsi, rax
    mov rdx, [TLEN]
    call json_parse
    test rax, rax
    js .plain
    cmp byte [rax + JN.type], JT_OBJ
    jne .plain
    mov r13, rax                    ; reply
    mov qword [DENY], 0
    JSTR r13, "decision"
    test rax, rax
    jz .message
    mov r14, rax
    mov rbx, rdx
    STREQ r14, rbx, "block"
    jz .approve
    JSTR r13, "reason"
    mov rsi, rax
    test rax, rax
    jnz .given
    mov qword [scratch + BUF.len], 0
    BFMT r12, "blocked by hook `%s`", qword [CMD], qword [CMDN]
    mov rsi, [scratch + BUF.ptr]
    mov rdx, [scratch + BUF.len]
.given:
    call block
    jmp .message
.approve:
    STREQ r14, rbx, "approve"
    jz .message
    mov edi, HP_ALLOW
    call permit
.message:
    JSTR r13, "systemMessage"
    test rax, rax
    jz .specific
    test rdx, rdx
    jz .specific
    mov rdi, rax
    mov rsi, rdx
    call notice
.specific:
    JGET r13, "hookSpecificOutput"
    mov r13, rax
    JSTR r13, "permissionDecision"
    test rax, rax
    jz .context
    mov r14, rax
    mov rbx, rdx
    STREQ r14, rbx, "allow"
    jnz .allows
    STREQ r14, rbx, "ask"
    jnz .asks
    STREQ r14, rbx, "deny"
    jz .context
    mov edi, HP_DENY
    call permit
    JSTR r13, "permissionDecisionReason"
    mov rsi, rax
    test rax, rax
    jnz .why
    mov qword [scratch + BUF.len], 0
    BFMT r12, "denied by hook `%s`", qword [CMD], qword [CMDN]
    mov rsi, [scratch + BUF.ptr]
    mov rdx, [scratch + BUF.len]
.why:
    call block
    jmp .context
.allows:
    mov edi, HP_ALLOW
    jmp .decided
.asks:
    mov edi, HP_ASK
.decided:
    call permit
.context:
    JSTR r13, "additionalContext"
    test rax, rax
    jz .input
    test rdx, rdx
    jz .input
    lea rdi, [r15 + HOOKRUN.context]
    mov rsi, rax
    mov ecx, 2
    cmp qword [r15 + RUNX.event], EV_POST_TOOL
    jne .sep_a
    mov ecx, 1
.sep_a:
    call add_line
.input:
    JGET r13, "updatedInput"
    test rax, rax
    jz .out
    cmp byte [rax + JN.type], JT_OBJ
    jne .out
    mov [r15 + HOOKRUN.updated], rax
    LEAVE
.plain:
    mov rax, [r15 + RUNX.event]
    cmp rax, EV_SESSION_START
    je .take
    cmp rax, EV_PROMPT
    jne .out
.take:
    lea rdi, [r15 + HOOKRUN.context]
    mov rsi, [TEXT]
    mov rdx, [TLEN]
    mov ecx, 2
    cmp qword [r15 + RUNX.event], EV_POST_TOOL
    jne .sep_b
    mov ecx, 1
.sep_b:
    call add_line
.out:
    LEAVE
%undef CMD
%undef CMDN
%undef TEXT
%undef TLEN
%undef DENY
%undef WHY
%undef WHYN

; finalize: every command has ended.  in rdi = run
PRIV finalize
    ENTER
    mov r15, rdi
    xor r13d, r13d
.next:
    cmp r13, [r15 + RUNX.njobs]
    jae .merged
    imul rax, r13, JOB_size
    lea rdi, [r15 + RUNX.jobs + rax]
    call interpret
    inc r13
    jmp .next
.merged:
    cmp qword [r15 + RUNX.cancelled], 0
    je .call
    cmp qword [r15 + HOOKRUN.blocked], 0
    jne .call
    mov rax, [r15 + RUNX.event]
    cmp rax, EV_PRE_TOOL
    je .stopped
    cmp rax, EV_PROMPT
    jne .call
.stopped:
    LSTR rsi, rdx, "cancelled while a hook was deciding"
    call block
.call:
    mov rdi, [r15 + RUNX.ctx]
    mov rsi, r15
    call [r15 + RUNX.cb]
    mov rdi, r15
    call pol_hooks_free
    LEAVE

; pol_hooks_free: give a run's memory back.  in rdi = run
FUNC pol_hooks_free
    ENTER
    mov r15, rdi
    xor r13d, r13d
.next:
    cmp r13, [r15 + RUNX.njobs]
    jae .run
    imul rax, r13, JOB_size
    lea rbx, [r15 + RUNX.jobs + rax]
    inc r13
    lea rdi, [rbx + JOB.outb]
    call buf_free
    lea rdi, [rbx + JOB.errb]
    call buf_free
    jmp .next
.run:
    lea rdi, [r15 + RUNX.stdin]
    call buf_free
    lea rdi, [r15 + HOOKRUN.block]
    call buf_free
    lea rdi, [r15 + HOOKRUN.context]
    call buf_free
    lea rdi, [r15 + HOOKRUN.arena]
    call arena_free
    mov rdi, r15
    mov rsi, [r15 + HOOKRUN.mapped]
    call mem_unmap
    LEAVE
