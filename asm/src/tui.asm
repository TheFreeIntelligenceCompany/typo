; Module "tui": the terminal interface. This file sets the terminal up and gives it back,
; runs the loop, and sends keys, signals and size changes where they belong.
; Specification: terminal.rs, interactive.rs in ../src. Contracts: src/hooks.inc.
;   tui_width.asm   cells, clusters, cleaning, wrapping
;   tui_keys.asm    bytes of the terminal to keys, pastes, mouse reports
;   tui_editor.asm  the input editor
;   tui_view.asm    transcript, footer, both screen modes
;   tui_cmds.asm    submitting, slash commands, "!" commands, agent events
%include "inc/typo.inc"
%include "src/tui.inc"
API pol_dialog_key
%include "src/screens.inc"
API ag_rules_note

TCGETS     equ 0x5401
TCSETS     equ 0x5402
TCSETSW    equ 0x5403
TERMIOS    equ 36
ESC_MS     equ 100
FRAME_MS   equ 10
CTRL_C_MS  equ 500
SIGHUP_N   equ 1
SIGINT_N   equ 2
SIGQUIT_N  equ 3
SIGTERM_N  equ 15
SIGTSTP_N  equ 20
SIGWINCH_N equ 28
WHEEL_ROWS equ 3

section .bss
first_prompts:  resq 1              ; BUF* of STR rows given on the command line
first_images:   resq 1
alignb 16
saved:        resb TERMIOS
raw:          resb TERMIOS
entered:      resq 1
render_timer: resq 1
esc_timer:    resq 1
last_ctrl_c:  resq 1
inbuf:        resb BUF_size
readbuf:      resb 4096
tmp:          resb BUF_size
run_arena:    resb ARENA_size
quitting:     resq 1

section .rodata
seq_alt_on:    db 27, "[?1049h", 27, "[?1000h", 27, "[?1002h", 27, "[?1006h"
seq_alt_on_len equ $ - seq_alt_on
seq_on:        db 27, "[?7l", 27, "[?2004h", 27, "[>7u", 27, "[?u", 27, "[c", 27, "[?25l"
seq_on_len     equ $ - seq_on
seq_off:       db 27, "[?2026l", 27, "[?7h", 27, "[0m", 27, "[<u", 27, "[>4;0m", 27, "[?25h", 27, "[?2004l"
seq_off_len    equ $ - seq_off
seq_alt_off:   db 27, "[?1006l", 27, "[?1002l", 27, "[?1000l", 27, "[?1049l"
seq_alt_off_len equ $ - seq_alt_off
seq_modify:    db 27, "[>4;2m"
seq_modify_len equ $ - seq_modify
crlf:          db 13, 10

section .text

; tui_out: write to the terminal.  in rdi, rsi = bytes
FUNC tui_out
    ENTER
    mov rdx, rsi
    mov rsi, rdi
    mov edi, 1
    call sys_write_all
    test rax, rax
    jns .done
    mov qword [entered], 0          ; the terminal is gone
    mov edi, 1
    call tui_quit
.done:
    LEAVE

; tui_term_enter: raw mode and the modes of the screen. out rax = 0 / -errno
FUNC tui_term_enter
    ENTER
    cmp qword [entered], 0
    jne .ok
    xor edi, edi
    mov esi, TCGETS
    lea rdx, [saved]
    SYSCALL SYS_ioctl
    test rax, rax
    js .done
    mov ecx, TERMIOS
    lea rsi, [saved]
    lea rdi, [raw]
    rep movsb
    ; input bytes as typed: no echo, lines, signals or flow control
    and dword [raw], ~(0x2 | 0x10 | 0x20 | 0x40 | 0x80 | 0x100 | 0x400)
    and dword [raw + 12], ~(0x1 | 0x2 | 0x8 | 0x40 | 0x8000)
    mov byte [raw + 17 + 5], 0      ; VTIME
    mov byte [raw + 17 + 6], 1      ; VMIN
    xor edi, edi
    mov esi, TCSETS
    lea rdx, [raw]
    SYSCALL SYS_ioctl
    test rax, rax
    js .done
    mov qword [entered], 1
    cmp qword [tui_full], 0
    je .common
    lea rdi, [seq_alt_on]
    mov esi, seq_alt_on_len
    call tui_out
.common:
    lea rdi, [seq_on]
    mov esi, seq_on_len
    call tui_out
.ok:
    xor eax, eax
.done:
    LEAVE

; tui_term_leave: give the terminal back as it was. Safe to call twice; also run at exit.
FUNC tui_term_leave
    ENTER
    cmp qword [entered], 0
    je .done
    mov qword [entered], 0
    mov edi, 1
    lea rsi, [seq_off]
    mov edx, seq_off_len
    call sys_write_all
    cmp qword [tui_full], 0
    jne .alt
    mov edi, 1                      ; below the interface, for what follows
    lea rsi, [crlf]
    mov edx, 2
    call sys_write_all
    jmp .mode
.alt:
    mov edi, 1
    lea rsi, [seq_alt_off]
    mov edx, seq_alt_off_len
    call sys_write_all
.mode:
    xor edi, edi
    mov esi, TCSETS
    lea rdx, [saved]
    SYSCALL SYS_ioctl
.done:
    LEAVE

PRIV render_now
    ENTER
    mov qword [render_timer], 0
    cmp qword [entered], 0
    je .done
    call tui_render
.done:
    LEAVE

; tui_dirty: something on the screen changed; it is drawn shortly.
FUNC tui_dirty
    ENTER
    cmp qword [render_timer], 0
    jne .done
    cmp qword [entered], 0
    je .done
    mov edi, FRAME_MS
    lea rsi, [render_now]
    xor edx, edx
    call loop_timer_add
    mov [render_timer], rax
.done:
    LEAVE

; tui_quit: leave the loop.  in rdi = exit code
FUNC tui_quit
    ENTER
    mov qword [quitting], 1
    call loop_stop
    LEAVE

; tui_notice: a line for the transcript.  in rdi, rsi = text
FUNC tui_notice
    ENTER
    mov rbx, rdi
    mov r12, rsi
    mov edi, BK_NOTICE
    call tui_block_new
    lea rdi, [rax + BLK.text]
    mov rsi, rbx
    mov rdx, r12
    call tui_clean
    call tui_dirty
    LEAVE

; ---- input ----

; changed: after a key or paste
PRIV changed
    ENTER
    call tui_complete_update
    call tui_dirty
    LEAVE

; tui_paste: in rdi, rsi = pasted bytes
FUNC tui_paste
    ENTER
    call tui_ed_paste
    call changed
    LEAVE

; tui_mouse: an SGR mouse report.  in rdi = button, rsi = column, rdx = row, ecx = release
FUNC tui_mouse
    ENTER
    cmp qword [tui_full], 0
    je .done
    mov rax, rdi
    and eax, ~(4 | 8 | 16)          ; modifiers
    cmp eax, 64
    jne .down
    mov edi, WHEEL_ROWS
    jmp .scroll
.down:
    cmp eax, 65
    jne .done
    mov rdi, -WHEEL_ROWS
.scroll:
    call tui_scroll
    call tui_dirty
.done:
    LEAVE

; tui_probe_reply: the terminal answered; rdi = 1 when it knows the kitty keyboard
; protocol, else ask for xterm's modifyOtherKeys
FUNC tui_probe_reply
    ENTER
    test rdi, rdi
    jnz .done
    lea rdi, [seq_modify]
    mov esi, seq_modify_len
    call tui_out
.done:
    LEAVE

; tui_key: one key.  in rdi = key
FUNC tui_key
    ENTER
    mov rbx, rdi
    ; a question about a tool call takes every key
    call pol_dialog_key
    test eax, eax
    jnz .after
    ; an open list of commands takes its keys first
    mov rdi, rbx
    call tui_complete_key
    test eax, eax
    jnz .after
    mov rdi, rbx
    call scr_remap                  ; keybindings.json
    test rax, rax
    jz .after
    mov rbx, rax
    mov rax, M_CTRL | 'c'
    cmp rbx, rax
    je .ctrl_c
    mov qword [tui_status + BUF.len], 0
    mov rax, M_CTRL | 'd'
    cmp rbx, rax
    je .ctrl_d
    cmp rbx, K_ESC
    je .escape
    cmp rbx, K_ENTER
    je .enter
    mov rax, M_ALT | K_ENTER
    cmp rbx, rax
    je .follow
    mov rax, M_ALT | K_UP
    cmp rbx, rax
    je .unqueue
    mov rax, M_CTRL | 'o'
    cmp rbx, rax
    je .tools
    mov rax, M_CTRL | 't'
    cmp rbx, rax
    je .thinking
    mov rax, M_SHIFT | K_TAB
    cmp rbx, rax
    je .cycle
    mov rax, M_CTRL | 'l'
    cmp rbx, rax
    je .models
    mov rax, M_CTRL | 'x'
    cmp rbx, rax
    je .copy
    mov rax, M_CTRL | 'g'
    cmp rbx, rax
    je .external
    mov rax, M_CTRL | 'z'
    cmp rbx, rax
    je .suspend
    cmp qword [tui_full], 0
    je .editor
    cmp rbx, K_PGUP
    je .page_up
    cmp rbx, K_PGDN
    je .page_down
.editor:
    mov rdi, rbx
    call tui_ed_key
    jmp .after
.ctrl_c:
    call tui_ed_text
    test rdx, rdx
    jz .empty
    call tui_ed_clear
    mov qword [tui_status + BUF.len], 0
    mov qword [last_ctrl_c], 0
    jmp .after
.empty:
    call time_mono_ms
    mov r12, rax
    mov rcx, rax
    sub rcx, [last_ctrl_c]
    cmp qword [last_ctrl_c], 0
    je .first
    cmp rcx, CTRL_C_MS
    jbe .quit
.first:
    mov [last_ctrl_c], r12
    mov qword [tui_status + BUF.len], 0
    lea rdi, [tui_status]
    LSTR rsi, rdx, "Press Ctrl+C again to exit"
    call buf_append
    jmp .after
.ctrl_d:
    call tui_ed_text
    test rdx, rdx
    jnz .editor
.quit:
    xor edi, edi
    call tui_quit
    LEAVE
.escape:
    call tui_escape
    jmp .after
.enter:
    ; a backslash before the cursor asks for a new line
    call tui_ed_cursor
    test rax, rax
    jz .submit
    mov r12, rax
    call tui_ed_text
    cmp byte [rax + r12 - 1], '\'
    jne .submit
    mov edi, K_BACK
    call tui_ed_key
    mov rdi, M_SHIFT | K_ENTER
    call tui_ed_key
    jmp .after
.submit:
    call tui_submit
    jmp .after
.follow:
    call tui_follow_up
    jmp .after
.unqueue:
    call tui_unqueue
    jmp .after
.tools:
    call tui_toggle_tools
    jmp .after
.thinking:
    call tui_toggle_thinking
    jmp .after
.cycle:
    call tui_cycle_thinking
    jmp .after
.models:
    call tui_models
    jmp .after
.copy:
    call tui_copy
    jmp .after
.external:
    call tui_external_editor
    jmp .after
.suspend:
    call tui_term_leave
    xor edi, edi
    mov esi, SIGTSTP_N
    SYSCALL SYS_kill                ; stops here until the shell continues us
    call tui_term_enter
    call resize_screen
    jmp .after
.page_up:
    mov rdi, [tui_rows]
    shr rdi, 1
    call tui_scroll
    jmp .after
.page_down:
    mov rdi, [tui_rows]
    shr rdi, 1
    neg rdi
    call tui_scroll
.after:
    call changed
    LEAVE

API tui_toggle_tools, tui_toggle_thinking, tui_cycle_thinking, tui_copy, tui_models

; tui_external_editor: edit the text in $VISUAL or $EDITOR.
FUNC tui_external_editor
    ENTER SPAWN_size + 96
%define SP L(96)
    LSTR rdi, rsi, "VISUAL"
    call env_get
    test rdx, rdx
    jnz .have
    LSTR rdi, rsi, "EDITOR"
    call env_get
    test rdx, rdx
    jnz .have
    mov qword [tui_status + BUF.len], 0
    lea rdi, [tui_status]
    LSTR rsi, rdx, "Set $VISUAL or $EDITOR to edit in an external editor"
    call buf_append
    LEAVE
.have:
    ; the shell command: <editor> "$1"
    mov qword [tmp + BUF.len], 0
    mov rsi, rax
    lea rdi, [tmp]
    call buf_append
    lea rdi, [tmp]
    LSTR rsi, rdx, ` "$1"`
    call buf_append
    lea rdi, [tmp]
    call buf_z
    lea rdi, [run_arena]
    mov rsi, [tmp + BUF.ptr]
    mov rdx, [tmp + BUF.len]
    call arena_dup
    mov [L(16)], rax
    mov qword [tmp + BUF.len], 0
    lea rdi, [tmp]
    call tui_ed_expand
    lea rdi, [run_arena]
    LSTR rsi, rdx, "typo-prompt-"
    mov rcx, [tmp + BUF.ptr]
    mov r8, [tmp + BUF.len]
    test rcx, rcx
    jnz .text
    lea rcx, [crlf]
    xor r8d, r8d
.text:
    call file_temp
    test rax, rax
    js .done
    mov r12, rdx                    ; path
    mov edi, eax
    call sys_close
    lea rdi, [SP]
    mov esi, SPAWN_size
    call mem_zero
    LSTR rax, rdx, "/bin/sh"
    mov [SP + SPAWN.path], rax
    mov [L(0)], rax
    ZSTR rax, "-c"
    mov [L(8)], rax
    ZSTR rax, "sh"
    mov [L(24)], rax
    mov [L(32)], r12
    mov qword [L(40)], 0
    lea rax, [L(0)]
    mov [SP + SPAWN.argv], rax
    call tui_term_leave
    lea rdi, [SP]
    call proc_spawn
    test rax, rax
    js .restore
    mov edi, eax
    call proc_wait
    mov edi, edx
    call proc_exit_code
    test eax, eax
    jnz .restore                    ; the editor failed: keep the text
    mov rdi, r12
    call str_len
    mov rdx, rax
    lea rdi, [run_arena]
    mov rsi, r12
    mov ecx, 1 << 22
    call file_read
    test rax, rax
    js .restore
    mov r13, rax
    mov r14, rdx
    test rdx, rdx
    jz .set
    cmp byte [rax + rdx - 1], 10
    jne .set
    dec r14
.set:
    mov qword [tmp + BUF.len], 0
    lea rdi, [tmp]
    mov rsi, r13
    mov rdx, r14
    call tui_clean
    mov rdi, [tmp + BUF.ptr]
    mov rsi, [tmp + BUF.len]
    call tui_ed_set
.restore:
    mov rdi, r12
    call str_len
    mov rsi, rax
    mov rdi, r12
    call file_unlink
    call tui_term_enter
    call resize_screen
.done:
    lea rdi, [run_arena]
    call arena_reset
    LEAVE

; ---- the loop ----

; feed: decode what is in the input buffer.  in rdi = 1 when the escape wait ran out
PRIV feed
    ENTER
    mov rbx, rdi
.next:
    cmp qword [quitting], 0
    jne .drop
    cmp qword [inbuf + BUF.len], 0
    je .done
    mov rdi, [inbuf + BUF.ptr]
    mov rsi, [inbuf + BUF.len]
    mov rdx, rbx
    call tui_decode
    test rax, rax
    jz .wait
    mov rsi, rax
    lea rdi, [inbuf]
    call buf_consume
    jmp .next
.wait:
    cmp qword [tui_in_paste], 0
    jne .done
    mov edi, ESC_MS
    lea rsi, [esc_expired]
    xor edx, edx
    call loop_timer_add
    mov [esc_timer], rax
    jmp .done
.drop:
    mov qword [inbuf + BUF.len], 0
.done:
    LEAVE

PRIV esc_expired
    ENTER
    mov qword [esc_timer], 0
    mov edi, 1
    call feed
    LEAVE

PRIV input_ready
    ENTER
    xor edi, edi
    lea rsi, [readbuf]
    mov edx, 4096
    call sys_read
    cmp rax, -EAGAIN
    je .done
    test rax, rax
    jle .gone
    mov rbx, rax
    mov rdi, [esc_timer]
    test rdi, rdi
    jz .append
    call loop_timer_del
    mov qword [esc_timer], 0
.append:
    lea rdi, [inbuf]
    lea rsi, [readbuf]
    mov rdx, rbx
    call buf_append
    xor edi, edi
    call feed
    jmp .done
.gone:
    xor edi, edi                    ; the terminal was closed
    call loop_fd_del
    mov qword [entered], 0
    xor edi, edi
    call tui_quit
.done:
    LEAVE

; resize_screen: take the terminal's size and draw everything again
PRIV resize_screen
    ENTER
    call sys_term_size
    test rax, rax
    jnz .cols
    mov eax, 80
.cols:
    test rdx, rdx
    jnz .rows
    mov edx, 24
.rows:
    mov [tui_cols], rax
    mov [tui_rows], rdx
    call tui_repaint
    call tui_dirty
    LEAVE

PRIV on_winch
    ENTER
    call resize_screen
    LEAVE

; in  rdi = context, esi = signal
PRIV on_signal
    ENTER
    lea edi, [rsi + 128]
    call tui_quit
    LEAVE

; welcome_block: the card: model and folder
PRIV welcome_block
    ENTER
    mov edi, BK_WELCOME
    call tui_block_new
    mov rbx, rax
    call agent_model
    test rax, rax
    jle .none
    mov r12, rax
    JSTR r12, "provider"
    test rax, rax
    jz .none
    lea rdi, [rbx + BLK.text]
    mov rsi, rax
    call tui_clean
    lea rdi, [rbx + BLK.text]
    LSTR rsi, rdx, "/"
    call buf_append
    JSTR r12, "id"
    test rax, rax
    jz .folder
    lea rdi, [rbx + BLK.text]
    mov rsi, rax
    call tui_clean
    jmp .folder
.none:
    mov qword [rbx + BLK.flags], 1  ; the card says how to connect
    lea rdi, [rbx + BLK.text]
    LSTR rsi, rdx, "not connected, run /login"
    call buf_append
.folder:
    lea rdi, [rbx + BLK.title]
    mov rsi, [tui_cwd]
    mov rdx, [tui_cwd + STR.len]
    call tui_clean
    LEAVE

; tui_run: the terminal interface.  in rdi = ARGS*  out eax = exit code
FUNC tui_run
    ENTER 64
    mov rbx, rdi
    xor edi, edi
    call sys_isatty
    test eax, eax
    jz .no_tty
    mov edi, 1
    call sys_isatty
    test eax, eax
    jz .no_tty
    call sess_cwd
    test rax, rax
    js .report
    mov [tui_cwd], rax
    mov [tui_cwd + STR.len], rdx
    ; screen mode: the flag, else the setting; full screen unless it says regular
    mov r12, [rbx + ARGS.tui_mode]
    mov r13, [rbx + ARGS.tui_mode + STR.len]
    test r12, r12
    jnz .mode
    call cfg_settings
    test rax, rax
    jle .full
    JSTR rax, "tuiMode"
    mov r12, rax
    mov r13, rdx
    test rax, rax
    jz .full
.mode:
    mov rdi, r12
    mov rsi, r13
    LSTR rdx, rcx, "regular"
    call str_eq
    xor eax, 1
    mov [tui_full], rax
    jmp .size
.full:
    mov qword [tui_full], 1
.size:
    call resize_screen
    call tui_footer_load
    mov rdi, rbx
    call agent_init
    mov r14, rax
    test rax, rax
    js .no_agent
    lea rdi, [tui_on_event]
    xor esi, esi
    call agent_subscribe
    call agent_tell_cut_off
    call agent_prompts
    test rax, rax
    js .bad_prompt
    mov [first_prompts], rax
    mov [first_images], rdx
.no_agent:
    call welcome_block
    cmp r14, 0
    jge .loaded
    cmp r14, -E_NOTIMPL
    je .absent
    mov rdi, r14
    call err_text
    mov rdi, rax
    mov rsi, rdx
    call tui_notice
    jmp .loaded
.absent:
    LSTR rdi, rsi, "The agent is not part of this build yet: prompts cannot be sent. ! runs shell commands."
    call tui_notice
.loaded:
    call cfg_models_error
    test rax, rax
    jz .no_problem
    cmp qword [tui_full], 0
    jne .problem_row
    ERRLN "models.json error: %s", rax, rdx
    jmp .no_problem
.problem_row:
    mov qword [tmp + BUF.len], 0
    lea r12, [tmp]
    BFMT r12, "models.json error: %s", rax, rdx
    mov rdi, [tmp + BUF.ptr]
    mov rsi, [tmp + BUF.len]
    call tui_notice
.no_problem:
    mov qword [tmp + BUF.len], 0
    lea rdi, [tmp]
    LSTR rsi, rdx, 10
    call cfg_api_notes
    mov rsi, [tmp + BUF.len]
    test rsi, rsi
    jz .rules
    mov rdi, [tmp + BUF.ptr]
    inc rdi                         ; the first newline
    dec rsi
    cmp qword [tui_full], 0
    jne .api_rows
    ERRLN "%s", rdi, rsi
    jmp .rules
.api_rows:
    call tui_notice
.rules:
    mov rdi, [ag_rules_note + STR.ptr]
    mov rsi, [ag_rules_note + STR.len]
    test rdi, rdi
    jz .model_note
    call tui_notice
.model_note:
    call cfg_model_note
    test rax, rax
    jz .history
    mov rdi, rax
    mov rsi, rdx
    call tui_notice
.history:
    call tui_load_session
    call sess_damage
    test rax, rax
    jz .whole
    mov rdi, rax
    mov rsi, rdx
    call tui_notice
.whole:
    call sess_busy
    test eax, eax
    jz .ours
    call sess_busy_text
    mov rdi, rax
    call err_text
    mov rdi, rax
    mov rsi, rdx
    call tui_notice
.ours:
    cmp qword [rbx + ARGS.file_args + BUF.len], 0
    je .enter
    LSTR rdi, rsi, "@file arguments are not attached in this build yet"
    call tui_notice
.enter:
    lea rdi, [tui_term_leave]
    call exit_add
    call tui_term_enter
    test rax, rax
    js .report
    mov edi, SIGWINCH_N
    lea rsi, [on_winch]
    xor edx, edx
    call loop_signal_add
    mov edi, SIGTERM_N
    lea rsi, [on_signal]
    xor edx, edx
    call loop_signal_add
    mov edi, SIGHUP_N
    lea rsi, [on_signal]
    xor edx, edx
    call loop_signal_add
    mov edi, SIGQUIT_N
    lea rsi, [on_signal]
    xor edx, edx
    call loop_signal_add
    mov edi, SIGINT_N
    lea rsi, [on_signal]
    xor edx, edx
    call loop_signal_add
    xor edi, edi
    mov esi, 1
    lea rdx, [input_ready]
    xor ecx, ecx
    call loop_fd_add
    test rax, rax
    js .report
    call resize_screen
    ; prompts given on the command line
    xor r12d, r12d
.messages:
    mov rax, [first_prompts]
    test rax, rax
    jz .run
    cmp r12, [rax + BUF.len]
    jae .run
    mov r13, [rax + BUF.ptr]
    add r13, r12
    test r12, r12
    jnz .typed
    cmp qword [rbx + ARGS.file_args + BUF.len], 0
    je .typed
    mov rdi, [r13]                  ; the text of files is not typed, and pictures come with it
    mov rsi, [r13 + STR.len]
    mov rdx, [first_images]
    call agent_prompt
    test rax, rax
    jns .sent
    mov rdi, rax
    call err_text
    mov rdi, rax
    mov rsi, rdx
    call tui_notice
    jmp .sent
.typed:
    mov rdi, [r13]
    mov rsi, [r13 + STR.len]
    call tui_ed_set
    test r12, r12
    jnz .later
    call tui_submit
    jmp .sent
.later:
    call tui_follow_up
.sent:
    add r12, STR_size
    jmp .messages
.run:
    call tui_dirty
    cmp qword [quitting], 0
    jne .stopped
    call loop_run
    jmp .out
.stopped:
    xor eax, eax
.out:
    mov r15, rax                    ; exit code
    mov r12, [entered]
    call tui_term_leave
    test r12, r12
    jz .code
    test r15, r15
    jnz .code
    ; as the Rust version: the screen scrolls away and a short goodbye stays
    mov qword [tmp + BUF.len], 0
    lea r13, [tmp]
    mov r14, [tui_rows]
    BFMT r13, "%c[%u;1H", 27, r14
.scroll:
    test r14, r14
    jz .bye
    mov rdi, r13
    lea rsi, [crlf]
    mov edx, 2
    call buf_append
    dec r14
    jmp .scroll
.bye:
    BFMT r13, "%c[H%c[2JBye from Typo!%c%c", 27, 27, 13, 10
    mov rdi, [tmp + BUF.ptr]
    mov rsi, [tmp + BUF.len]
    call tui_out
.code:
    mov rax, r15
    LEAVE
.bad_prompt:
    mov eax, 1
    LEAVE
.no_tty:
    ERRLN "Error: the terminal interface needs a terminal; use --print or --mode rpc"
    mov eax, 1
    LEAVE
.report:
    mov r12, rax
    call tui_term_leave
    mov rdi, r12
    call err_report
    mov eax, 1
    LEAVE
