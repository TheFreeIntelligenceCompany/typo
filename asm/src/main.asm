; Commands: which entry point handles what was typed, and the parts that need no module:
; --version, --help, `typo guide` and argument errors. Follows run_cli_with and run_args in
; ../src/lib.rs.
%include "inc/typo.inc"

%ifndef TYPO_VERSION
%error "TYPO_VERSION is set by the Makefile from ../Cargo.toml"
%endif

EMBED help_text, "../src/help.txt"
EMBED guide_index, "../src/guide/index.md"
EMBED guide_settings, "../src/guide/settings.md"
EMBED guide_models, "../src/guide/models.md"
EMBED guide_tools, "../src/guide/tools.md"
EMBED guide_mcp, "../src/guide/mcp.md"
EMBED guide_skills, "../src/guide/skills.md"
EMBED guide_secrets, "../src/guide/secrets.md"
EMBED guide_subagents, "../src/guide/subagents.md"
EMBED guide_hooks, "../src/guide/hooks.md"
EMBED guide_extensions, "../src/guide/extensions.md"
EMBED guide_extensions_reference, "../docs/EXTENSIONS.md"
EMBED guide_schedule, "../src/guide/schedule.md"
EMBED guide_statusline, "../src/guide/statusline.md"
EMBED guide_permissions, "../src/guide/permissions.md"
EMBED guide_automation, "../src/guide/automation.md"
STRDEF typo_version, TYPO_VERSION

section .rodata
%macro ROW 3                        ; name, pointer or function, second value
    [section .rodata.own]
%%s: db %1
%%e:
    __SECT__
    dq %%s, %%e - %%s, %2, %3
%endmacro
align 8
; First argument -> entry point. The second value is 1 when the entry wants the command
; name as its first argument.
commands:
    ROW "install", pkg_cli, 1
    ROW "remove", pkg_cli, 1
    ROW "uninstall", pkg_cli, 1
    ROW "list", pkg_cli, 1
    ROW "update", pkg_cli, 1
    ROW "extension", ext_cli, 0
    ROW "extensions", ext_cli, 0
    ROW "mcp", mcp_cli, 0
    ROW "preview", media_cli, 0
    ROW "config", pkg_config_cli, 0
    ROW "auth", signin_auth_cli, 0
    ROW "timp", freepi_timp_cli, 0
    ROW "secret", policy_secret_cli, 0
    ROW "trigger", auto_trigger_cli, 0
    ROW "cron", auto_cron_cli, 0
    ROW "dream", hist_dream_cli, 0
    ROW "journal", hist_journal_cli, 0
    ROW "guide", guide_cli, 0
    ROW "harnesses", acp_harnesses_cli, 0
    ROW "panel", scr_panel_cli, 0
    ROW "classify", auto_classify_cli, 0
    ROW "acp", acp_cli, 0
    ROW "workflow", agents_workflow_cli, 0
    ROW "logout", signin_logout_cli, 0
    dq 0
guides:                             ; "index" is found by name but not listed
    ROW "index", guide_index, guide_index_len
    ROW "settings", guide_settings, guide_settings_len
    ROW "models", guide_models, guide_models_len
    ROW "tools", guide_tools, guide_tools_len
    ROW "mcp", guide_mcp, guide_mcp_len
    ROW "skills", guide_skills, guide_skills_len
    ROW "secrets", guide_secrets, guide_secrets_len
    ROW "subagents", guide_subagents, guide_subagents_len
    ROW "hooks", guide_hooks, guide_hooks_len
    ROW "extensions", guide_extensions, guide_extensions_len
    ROW "extensions-reference", guide_extensions_reference, guide_extensions_reference_len
    ROW "schedule", guide_schedule, guide_schedule_len
    ROW "statusline", guide_statusline, guide_statusline_len
    ROW "permissions", guide_permissions, guide_permissions_len
    ROW "automation", guide_automation, guide_automation_len
    dq 0

; "command verb" pairs that are unmistakably a command typed after a flag. Aliases of one
; command are rows of their own.
%macro VERBS 2
    [section .rodata.own]
%%s: db %1
%%e: db "|", %2, "|"
%%f:
    __SECT__
    dq %%s, %%e - %%s, %%e, %%f - %%e
%endmacro
misplaced:
    VERBS "cron", "add|create|list|ls|show|run|pause|disable|resume|enable|delete|remove|rm|logs"
    VERBS "trigger", "add|list|ls|rm|remove|delete|fire|test|serve|install|uninstall|status"
    VERBS "mcp", "list|login|logout|add|remove|bus-bridge"
    VERBS "secret", "set|list|ls|rm|remove|delete|get|run|path"
    VERBS "extension", "new|list|check"
    VERBS "extensions", "new|list|check"
    VERBS "auth", "check|print-api-key|print-bearer-token"
    dq 0

section .text

; find_row: in rdi = table of ROW, rsi, rdx = name  out rax = row, or 0
PRIV find_row
    push rbx
    push r12
    push r13
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
.next:
    mov rdi, [rbx]
    test rdi, rdi
    jz .none
    mov rsi, [rbx + 8]
    mov rdx, r12
    mov rcx, r13
    call str_eq
    test eax, eax
    jnz .found
    add rbx, 32
    jmp .next
.none:
    xor ebx, ebx
.found:
    mov rax, rbx
    pop r13
    pop r12
    pop rbx
    ret

; main_dispatch: run the command line.
; in  rdi = array of STR (arguments without the program name), rsi = count
; out eax = exit code
FUNC main_dispatch
    ENTER
    mov rbx, rdi
    mov r12, rsi
    test rsi, rsi
    jz .run
    lea rdi, [commands]
    mov rsi, [rbx + STR.ptr]
    mov rdx, [rbx + STR.len]
    call find_row
    test rax, rax
    jz .run
    cmp qword [rax + 24], 0
    jne .call
    add rbx, STR_size
    dec r12
.call:
    mov rdi, rbx
    mov rsi, r12
    call [rax + 16]
    LEAVE
.run:
    mov rdi, rbx
    mov rsi, r12
    call args_parse
    mov rdi, rax
    call main_run
    LEAVE

; main_run: everything that is not a subcommand (run_args).
; in  rdi = ARGS* from args_parse       out eax = exit code
FUNC main_run
    ENTER STAT_size
    mov r15, rdi
    ; errors stop here, warnings do not
    mov rbx, [r15 + ARGS.diagnostics + BUF.ptr]
    mov r12, [r15 + ARGS.diagnostics + BUF.len]
    add r12, rbx
.diagnostic:
    cmp rbx, r12
    jae .diagnosed
    mov rcx, [rbx + ARGDIAG.text + STR.ptr]
    mov rdx, [rbx + ARGDIAG.text + STR.len]
    cmp qword [rbx + ARGDIAG.is_error], 0
    je .warning
    ERRLN "Error: %s", rcx, rdx
    jmp .diagnostic_next
.warning:
    ERRLN "Warning: %s", rcx, rdx
.diagnostic_next:
    add rbx, ARGDIAG_size
    jmp .diagnostic
.diagnosed:
    cmp qword [r15 + ARGS.errors], 0
    jne .fail
    mov rdi, r15
    call check_misplaced
    test eax, eax
    jnz .fail
    cmp byte [r15 + ARGS.version], 0
    jne .version
    cmp byte [r15 + ARGS.describe], 0
    jne .describe
    cmp qword [r15 + ARGS.export + STR.ptr], 0
    jne .export
    STREQ [r15 + ARGS.mode + STR.ptr], [r15 + ARGS.mode + STR.len], "rpc"
    jz .checks
    cmp qword [r15 + ARGS.file_args + BUF.len], 0
    je .checks
    ERRLN "Error: @file arguments are not supported in RPC mode"
    jmp .fail
.checks:
    mov rdi, r15
    call args_check
    JERR .report
    cmp byte [r15 + ARGS.help], 0
    jne .help
    cmp qword [r15 + ARGS.import_source + STR.ptr], 0
    je .cwd
    mov rdi, r15
    call args_interactive
    test eax, eax
    jnz .cwd
    ERRLN "Use --import in an interactive terminal to choose a session."
    jmp .fail
.cwd:
    lea rdi, [arena_perm]
    call sys_cwd
    test rax, rax
    jns .session
    mov rdi, rax
    call err_text
    mov rcx, rax
    ERRLN "The current folder no longer exists or cannot be read (%s). Change to another folder and run typo again.", rcx, rdx
    jmp .fail
.session:
    mov rdi, r15
    call session_main
    LEAVE
.version:
    lea rdi, [typo_version]
    mov esi, typo_version_len
    call out_line
    JERR .report
    xor eax, eax
    LEAVE
.describe:
    call agent_describe
    LEAVE
.export:
    mov rdi, r15
    call hist_export_cli
    LEAVE
.report:
    mov rdi, rax
    call err_report
.fail:
    mov eax, 1
    LEAVE

.help:
    call init_auth_storage
    mov edi, 1
    call sys_isatty
    test eax, eax
    jz .help_plain
    call sys_term_size
    test rax, rax
    jnz .columns
    LSTR rdi, rsi, "COLUMNS"
    call env_get
    mov rdi, rax
    mov rsi, rdx
    call str_trim
    mov rdi, rax
    mov rsi, rdx
    call str_to_u64
    test edx, edx
    jz .help_plain
    test rax, rax
    jz .help_plain
.columns:
    cmp rax, 80
    jae .help_plain
    mov rdi, rax
    call help_narrow
    jmp .help_flags
.help_plain:
    lea rdi, [help_text]
    mov esi, help_text_len
    call out_write
.help_flags:
    JERR .report
    mov rdi, r15
    call ext_help
    cmp rax, -E_NOTIMPL
    jne .help_result
    ; no extension host yet: only say so when there is an extension to ask
    cmp qword [r15 + ARGS.extension + BUF.len], 0
    je .help_done
.help_result:
    test rax, rax
    jns .help_done
    mov rdi, rax
    call err_text
    mov rcx, rax
    ERRLN "Unable to list extension flags: %s", rcx, rdx
.help_done:
    xor eax, eax
    LEAVE

; check_misplaced: `typo --offline cron list` would send "cron list" to the model.
; in  rdi = ARGS*           out eax = 1 when it was reported
PRIV check_misplaced
    ENTER 32
    cmp qword [rdi + ARGS.messages + BUF.len], STR_size * 2
    jb .no
    mov r12, [rdi + ARGS.messages + BUF.ptr]
    lea rdi, [misplaced]
    mov rsi, [r12 + STR.ptr]
    mov rdx, [r12 + STR.len]
    call find_row
    mov rbx, rax
    test rax, rax
    jz .no
    mov r13, [r12 + STR_size + STR.ptr]
    mov r14, [r12 + STR_size + STR.len]
    mov rdi, r13
    mov rsi, r14
    mov edx, '|'
    call str_find_byte
    test rax, rax
    jns .no
    lea rdi, [arena_tmp]
    call arena_mark
    mov [L(0)], rax
    mov [L(8)], rdx
    lea rdi, [arena_tmp]
    lea rsi, [r14 + 2]
    call arena_alloc                ; "|verb|"
    mov r15, rax
    mov byte [r15], '|'
    lea rdi, [r15 + 1]
    mov rsi, r13
    mov rdx, r14
    call mem_copy
    mov byte [r15 + r14 + 1], '|'
    mov rdi, [rbx + 16]
    mov rsi, [rbx + 24]
    mov rdx, r15
    lea rcx, [r14 + 2]
    call str_find
    mov r15, rax
    lea rdi, [arena_tmp]
    mov rsi, [L(0)]
    mov rdx, [L(8)]
    call arena_release
    test r15, r15
    js .no
    mov rcx, [r12 + STR.ptr]
    mov rdx, [r12 + STR.len]
    ERRLN "`%s` is a command: put it first, as in `typo %s %s`. To send these words as a prompt, quote them as one argument.", rcx, rdx, rcx, rdx, r13, r14
    mov eax, 1
    LEAVE
.no:
    xor eax, eax
    LEAVE

; init_auth_storage: make an empty auth.json when there is none. Failure is not an error.
PRIV init_auth_storage
    ENTER 32
    lea rdi, [arena_tmp]
    call arena_mark
    mov [L(0)], rax
    mov [L(8)], rdx
    call env_agent_dir
    JERR .out
    mov r12, rax
    mov r13, rdx
    mov rsi, rax
    lea rdi, [arena_tmp]
    LSTR rcx, r8, "auth.json"
    call path_join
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
    lea rdi, [arena_tmp]
    mov rsi, [L(0)]
    mov rdx, [L(8)]
    call arena_release
    LEAVE

; guide_cli: `typo guide [topic]`.  in rdi = array of STR, rsi = count  out eax = code
FUNC guide_cli
    ENTER BUF_size + 8
    LSTR r12, r13, "index"
    test rsi, rsi
    jz .find
    cmp qword [rdi + STR.len], 0
    je .find
    mov r12, [rdi + STR.ptr]
    mov r13, [rdi + STR.len]
.find:
    lea rdi, [guides]
    mov rsi, r12
    mov rdx, r13
    call find_row
    test rax, rax
    jz .unknown
    mov rdi, [rax + 16]
    mov rsi, [rax + 24]
    call out_write
    test rax, rax
    js .report
    xor eax, eax
    LEAVE
.report:
    mov rdi, rax
    call err_report
    LEAVE
.unknown:
    lea r14, [L(0)]
    mov qword [r14 + BUF.ptr], 0
    mov qword [r14 + BUF.len], 0
    mov qword [r14 + BUF.cap], 0
    lea rbx, [guides + 32]
    BFMT r14, "%s", qword [rbx], qword [rbx + 8]
.name:
    add rbx, 32
    cmp qword [rbx], 0
    je .print
    BFMT r14, ", %s", qword [rbx], qword [rbx + 8]
    jmp .name
.print:
    mov rcx, [r14 + BUF.ptr]
    mov rdx, [r14 + BUF.len]
    ERRLN "No guide topic `%s`. Topics: %s", r12, r13, rcx, rdx
    mov eax, 1
    LEAVE

; ---------------------------------------------------------------------------
; Help on a terminal narrower than 80 columns: two sections are laid out with each
; command above its description (cli_help.rs). The help text has only one-column
; characters.
; ---------------------------------------------------------------------------

; help_narrow: in rdi = columns  out rax = 0 / -errno
PRIV help_narrow
    ENTER BUF_size * 2 + 16
    %define .out_buf L(0)
    %define .words   L(BUF_size)
    mov r15, rdi
    lea rdi, [.out_buf]
    mov esi, BUF_size * 2
    call mem_zero
    lea r12, [help_text]            ; what is not yet copied
    lea r13, [help_text + help_text_len]
    LSTR rdx, rcx, "Terminal media and FreePi commands", 10
    call .section
    LSTR rdx, rcx, "Subagents & peer messaging", 10
    call .section
    lea rdi, [.out_buf]
    mov rsi, r12
    mov rdx, r13
    sub rdx, r12
    call buf_append
    mov rdi, [.out_buf + BUF.ptr]
    mov rsi, [.out_buf + BUF.len]
    call out_write
    mov rbx, rax
    lea rdi, [.out_buf]
    call buf_free
    lea rdi, [.words]
    call buf_free
    mov rax, rbx
    LEAVE

.section:                           ; rdx, rcx = title line; the sections come in order
    push rcx
    mov rdi, r12
    mov rsi, r13
    sub rsi, r12
    call str_find
    pop rcx
    test rax, rax
    js .section_out
    lea rdx, [rax + rcx]            ; up to and with the title
    push rdx
    lea rdi, [.out_buf]
    mov rsi, r12
    dec rdx                         ; its line break is written before each line
    call buf_append
    pop rdx
    add r12, rdx
    mov qword [.words + BUF.len], 0
    xor r14d, r14d                  ; 1 while a command's description is collected
.line:
    mov rdi, r12
    mov rsi, r13
    sub rsi, r12
    jz .section_end
    cmp byte [r12], 10
    je .section_end                 ; the empty line behind the section stays as it is
    mov edx, 10
    call str_find_byte
    test rax, rax
    js .section_end
    mov rbx, rax                    ; length of the line
    ; a command line starts with two spaces, more spaces, then "/" or "--", and has a
    ; double space before the description
    cmp rbx, 2
    jb .continued
    cmp word [r12], '  '
    jne .continued
    mov rdi, r12
    mov rsi, rbx
    call .trim_front
    test rsi, rsi
    jz .continued
    cmp byte [rdi], '/'
    je .maybe
    cmp rsi, 2
    jb .continued
    cmp word [rdi], '--'
    jne .continued
.maybe:
    push rdi
    push rsi
    LSTR rdx, rcx, "  "
    call str_find
    pop rsi
    pop rdi
    test rax, rax
    js .continued
    push rdi
    push rsi
    push rax
    sub rsp, 8
    call .flush                     ; the command before this one
    add rsp, 8
    pop rax
    pop rsi
    pop rdi
    push rdi
    push rsi
    push rax
    sub rsp, 8
    mov rsi, rdi
    mov rdx, rax
    mov ecx, 2                      ; the command, by itself
    call .wrap
    add rsp, 8
    pop rax
    pop rsi
    pop rdi
    add rdi, rax
    sub rsi, rax
    call .trim_front
    mov rdx, rsi
    mov rsi, rdi
    lea rdi, [.words]
    call buf_append
    mov r14d, 1
    jmp .next_line
.continued:
    test r14d, r14d
    jz .next_line
    mov rdi, r12
    mov rsi, rbx
    call .trim_front
    test rsi, rsi
    jz .next_line
    push rdi
    push rsi
    lea rdi, [.words]
    mov esi, ' '
    call buf_byte
    pop rdx
    pop rsi
    lea rdi, [.words]
    call buf_append
.next_line:
    lea r12, [r12 + rbx + 1]
    jmp .line
.section_end:
    call .flush
    lea rdi, [.out_buf]
    mov esi, 10
    call buf_byte
.section_out:
    ret

.trim_front:                        ; rdi, rsi = text
    test rsi, rsi
    jz .trimmed
    cmp byte [rdi], ' '
    jne .trimmed
    inc rdi
    dec rsi
    jmp .trim_front
.trimmed:
    ret

.flush:                             ; the collected description, indented by 4
    test r14d, r14d
    jz .trimmed
    xor r14d, r14d
    mov rsi, [.words + BUF.ptr]
    mov rdx, [.words + BUF.len]
    test rdx, rdx
    jz .trimmed
    mov ecx, 4
    call .wrap
    mov qword [.words + BUF.len], 0
    ret

.wrap:                              ; rsi, rdx = text, ecx = indent of the first line
    push rbx
    push r12
    push r13
    push r14
    mov rbx, rsi
    lea r12, [rsi + rdx]
    call .new_line                  ; r13 = columns left, r14 = columns used
.word:
    cmp rbx, r12
    jae .wrapped
    cmp byte [rbx], ' '
    jne .word_start
    inc rbx
    jmp .word
.word_start:
    mov rsi, rbx
    xor edx, edx                    ; its bytes
    xor eax, eax                    ; its characters
.measure:
    lea rcx, [rbx + rdx]
    cmp rcx, r12
    jae .measured
    mov cl, [rcx]
    cmp cl, ' '
    je .measured
    inc rdx
    and cl, 0xc0
    cmp cl, 0x80
    je .measure
    inc rax
    jmp .measure
.measured:
    add rbx, rdx
    test r14, r14
    jz .place
    lea rcx, [r14 + rax + 1]
    cmp rcx, r13
    jbe .space
    cmp rax, r13
    ja .long
    push rsi
    push rdx
    push rax
    sub rsp, 8
    mov ecx, 4
    call .new_line
    add rsp, 8
    pop rax
    pop rdx
    pop rsi
    jmp .place
.long:                              ; longer than a line: start it here if there is room
    lea rcx, [r14 + 2]
    cmp rcx, r13
    jbe .space
    push rsi
    push rdx
    mov ecx, 4
    call .new_line
    pop rdx
    pop rsi
    jmp .break
.space:
    push rsi
    push rdx
    push rax
    sub rsp, 8
    lea rdi, [.out_buf]
    mov esi, ' '
    call buf_byte
    add rsp, 8
    pop rax
    pop rdx
    pop rsi
    inc r14
.place:
    cmp rax, r13
    ja .break
    add r14, rax
    lea rdi, [.out_buf]
    call buf_append
    jmp .word
.break:                             ; character by character
    test rdx, rdx
    jz .word
    cmp r14, r13
    jb .room
    push rsi
    push rdx
    mov ecx, 4
    call .new_line
    pop rdx
    pop rsi
.room:
    push rsi
    push rdx
    lea rdi, [.out_buf]
    movzx esi, byte [rsi]
    call buf_byte
    pop rdx
    pop rsi
    inc rsi
    dec rdx
    jz .word_broken
    mov al, [rsi]
    and al, 0xc0
    cmp al, 0x80
    je .room
    inc r14
    jmp .break
.word_broken:
    inc r14
    jmp .word
.wrapped:
    pop r14
    pop r13
    pop r12
    pop rbx
    ret

.new_line:                          ; ecx = indent
    push rcx
    lea rdi, [.out_buf]
    mov esi, 10
    call buf_byte
    pop rdx
    mov r13, r15                    ; at least 8 columns, however narrow the terminal
    sub r13, rdx
    cmp r13, 8
    mov eax, 8
    cmovl r13, rax
    xor r14d, r14d
    lea rdi, [.out_buf]
    mov esi, ' '
    jmp buf_fill
