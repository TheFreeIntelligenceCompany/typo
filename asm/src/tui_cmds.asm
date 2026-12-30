; Terminal interface: submitting, slash commands and their completion list, "!" shell
; commands, and the events of the agent that fill the transcript.
; Specification: interactive.rs, interactive/transcript.rs, editor_completion.rs,
; user_bash.rs, events.rs.
%include "inc/typo.inc"
%include "src/tui.inc"
API pol_command
API ag_failure, ag_plain_error

SHELL_KEEP  equ 50 * 1024
LIST_ROWS   equ 5

section .bss
alignb 16
tui_busy:        resq 1
compacting:      resq 1              ; what tui_busy is about
later:           resq 1              ; /compact waits for the end of the run
later_text:      resb BUF_size       ; with these instructions
tui_complete_open: resq 1
tui_queue:       resb BUF_size      ; rows of queued messages, '\n' ended
matches:         resb BUF_size      ; command numbers
selected:        resq 1
dismissed:       resq 1             ; Escape closed the list until the text changes
query:           resb BUF_size
spin_tick:       resq 1
spin_timer:      resq 1
cur_answer:      resq 1             ; BLK being streamed, or 0
cur_think:       resq 1
hide_thinking:   resq 1
ev_arena:        resb ARENA_size
work:            resb BUF_size      ; scratch for command answers
scratch:         resb BUF_size
work2:           resb BUF_size
held:            resb BUF_size      ; a mistyped command that Enter would send
shell_pid:       resq 1
shell_fd:        resq 1             ; -1 closed
shell_blk:       resq 1
shell_hold:      resq 1             ; keeps other Typos out of the session meanwhile
shell_status:    resq 1
shell_exited:    resq 1
shell_killed:    resq 1
shell_private:   resq 1             ; "!!": not for the model
shell_cmd:       resb BUF_size
chunk:           resb 8192

section .rodata
%include "src/tui_commands.inc"

spinner: db 0xe2,0xa0,0x8b, 0xe2,0xa0,0x99, 0xe2,0xa0,0xb9, 0xe2,0xa0,0xb8, 0xe2,0xa0,0xbc
         db 0xe2,0xa0,0xb4, 0xe2,0xa0,0xa6, 0xe2,0xa0,0xa7, 0xe2,0xa0,0x87, 0xe2,0xa0,0x8f
base64:  db "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/"

%macro NAMED 2                      ; label, text
%1: db %2
%1 %+ _len equ $ - %1
%endmacro
NAMED n_help, "help"
NAMED n_hotkeys, "hotkeys"
NAMED n_shortcuts, "shortcuts"
NAMED n_keys, "keys"
NAMED n_quit, "quit"
NAMED n_exit, "exit"
NAMED n_new, "new"
NAMED n_clear, "clear"
NAMED n_name, "name"
NAMED n_rename, "rename"
NAMED n_session, "session"
NAMED n_status, "status"
NAMED n_copy, "copy"
NAMED n_thinking, "thinking"
NAMED n_model, "model"
NAMED n_tools, "tools"
NAMED n_compact, "compact"
NAMED n_todo, "todo"
NAMED n_todos, "todos"
NAMED n_goal, "goal"
NAMED n_loop, "loop"
NAMED n_context, "context"
NAMED n_tasks, "tasks"
NAMED n_subagents, "subagents"
NAMED n_workflow, "workflow"
NAMED n_wf, "wf"
NAMED n_shells, "shells"
NAMED n_peers, "peers"
NAMED n_agent, "agent"
NAMED n_mode, "mode"
NAMED n_coordinator, "coordinator"
NAMED n_settings, "settings"
NAMED n_theme, "theme"
NAMED n_panel, "panel"
NAMED n_resume, "resume"
NAMED n_tree, "tree"
NAMED n_fork, "fork"
NAMED n_permissions, "permissions"
NAMED n_hooks, "hooks"
NAMED n_login, "login"
NAMED n_logout, "logout"
NAMED n_provider, "provider"
NAMED n_preview, "preview"
NAMED n_free, "free"
NAMED n_remote, "remote"
NAMED n_hive, "hive"
NAMED n_undo, "undo"
NAMED n_import, "import"
NAMED n_journal, "journal"
NAMED n_dream, "dream"

align 8
handlers:                           ; name, length, handler, function of another module
%macro H 2-3 0
    dq %1, %1 %+ _len, %2, %3
%endmacro
    H n_help, cmd_help
    H n_hotkeys, cmd_hotkeys
    H n_shortcuts, cmd_hotkeys
    H n_keys, cmd_hotkeys
    H n_quit, cmd_quit
    H n_exit, cmd_quit
    H n_new, cmd_new
    H n_clear, cmd_new
    H n_name, cmd_name
    H n_rename, cmd_name
    H n_session, cmd_session
    H n_status, cmd_session
    H n_copy, cmd_copy
    H n_thinking, cmd_thinking
    H n_model, cmd_model
    H n_tools, cmd_tools
    H n_compact, cmd_compact
    H n_todo, cmd_module, ctx_command
    H n_todos, cmd_module, ctx_command
    H n_goal, cmd_module, ctx_command
    H n_loop, cmd_module, ctx_command
    H n_context, cmd_module, ctx_command
    H n_tasks, cmd_module, agents_command
    H n_subagents, cmd_module, agents_command
    H n_workflow, cmd_module, agents_command
    H n_wf, cmd_module, agents_command
    H n_shells, cmd_module, agents_command
    H n_peers, cmd_module, agents_command
    H n_agent, cmd_module, agents_command
    H n_mode, cmd_module, agents_command
    H n_coordinator, cmd_module, agents_command
    H n_settings, cmd_module, scr_command
    H n_theme, cmd_module, scr_command
    H n_panel, cmd_module, scr_command
    H n_resume, cmd_module, scr_command
    H n_tree, cmd_module, scr_command
    H n_fork, cmd_module, scr_command
    H n_permissions, cmd_module, pol_command
    H n_hooks, cmd_module, pol_command
    H n_login, cmd_module, signin_command
    H n_logout, cmd_module, signin_command
    H n_provider, cmd_module, signin_command
    H n_preview, cmd_module, media_command
    H n_free, cmd_module, freepi_command
    H n_remote, cmd_module, auto_command
    H n_hive, cmd_module, auto_command
    H n_undo, cmd_module, hist_command
    H n_import, cmd_module, hist_command
    H n_journal, cmd_module, hist_command
    H n_dream, cmd_module, hist_command
handlers_end:

hotkeys_text:
    db "Enter send (steers a running turn)   Alt+Enter follow up   Alt+Up edit queued   Shift+Enter or Ctrl+J new line", 10
    db "Up/Down history   Ctrl+A/E line start/end   Alt+B/F word left/right", 10
    db "Ctrl+W delete word   Ctrl+U/K delete to start/end   Ctrl+Y paste back   Alt+Y older", 10
    db "Ctrl+- undo   Ctrl+] jump to character   Ctrl+G external editor   Ctrl+X copy answer", 10
    db "Ctrl+O tool output   Ctrl+T thinking   Shift+Tab thinking level   Ctrl+L models", 10
    db "Esc interrupt   Ctrl+C clear, twice to quit   Ctrl+D quit when empty   Ctrl+Z suspend", 10
    db "PageUp/PageDown and the wheel scroll the full screen view", 0
hotkeys_len equ $ - hotkeys_text - 1

section .text

; ---- transcript helpers ----

; notice_block: add an entry of one kind with clean text.
; in  rdi = BK_*, rsi, rdx = text       out rax = BLK*
PRIV add_block
    ENTER
    mov rbx, rsi
    mov r12, rdx
    call tui_block_new
    mov r13, rax
    lea rdi, [rax + BLK.text]
    mov rsi, rbx
    mov rdx, r12
    call tui_clean
    mov qword [tui_scroll_off], 0
    call tui_dirty
    mov rax, r13
    LEAVE

; fail: show an error of a call.  in rdi = negative code, rsi, rdx = what was asked for
PRIV fail
    ENTER
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    mov qword [work2 + BUF.len], 0
    lea r14, [work2]
    cmp rbx, -E_NOTIMPL
    jne .other
    BFMT r14, "%s is not available in the assembly build yet", r12, r13
    jmp .show
.other:
    mov rdi, rbx
    call err_text
    mov r12, rax
    mov r13, rdx
    BFMT r14, "%s", r12, r13
.show:
    mov edi, BK_ERROR
    mov rsi, [work2 + BUF.ptr]
    mov rdx, [work2 + BUF.len]
    call add_block
    LEAVE

; content_text: the text of a message's or result's content.
; in  rdi = content node (string or array), rsi = BUF* to append to
PRIV content_text
    ENTER
    mov rbx, rsi
    mov r12, rdi
    call json_str
    test rax, rax
    jz .parts
    mov rdi, rbx
    mov rsi, rax
    call tui_clean
    jmp .done
.parts:
    mov rdi, r12
    call json_first
    mov r12, rax
.next:
    test r12, r12
    jz .done
    JSTR r12, "type"
    test rax, rax
    jz .skip
    mov rdi, rax
    mov rsi, rdx
    LSTR rdx, rcx, "text"
    call str_eq
    test eax, eax
    jz .skip
    JSTR r12, "text"
    test rax, rax
    jz .skip
    mov r13, rax
    mov r14, rdx
    cmp qword [rbx + BUF.len], 0
    je .first
    mov rdi, rbx
    mov esi, 10
    call buf_byte
.first:
    mov rdi, rbx
    mov rsi, r13
    mov rdx, r14
    call tui_clean
.skip:
    mov r12, [r12 + JN.next]
    jmp .next
.done:
    LEAVE

; find_tool: the entry of a tool call.  in rdi = event or block with toolCallId
; in  rdi, rsi = id     out rax = BLK* or 0
PRIV find_tool
    ENTER
    mov r13, rdi
    mov r14, rsi
    mov rbx, [tui_blocks + BUF.len]
.next:
    test rbx, rbx
    jz .none
    sub rbx, 8
    mov rax, [tui_blocks + BUF.ptr]
    mov r12, [rax + rbx]
    cmp qword [r12 + BLK.kind], BK_TOOL
    jne .next
    mov rdi, [r12 + BLK.id]
    mov rsi, [r12 + BLK.id + STR.len]
    mov rdx, r13
    mov rcx, r14
    call str_eq
    test eax, eax
    jz .next
    mov rax, r12
    LEAVE
.none:
    xor eax, eax
    LEAVE

; new_tool: an entry for a tool call.  in rdi = name, rsi = length, rdx = id, rcx = length,
; r8 = arguments node        out rax = BLK*
PRIV new_tool
    ENTER 16
    mov r12, rdi
    mov r13, rsi
    mov r14, rdx
    mov r15, rcx
    mov [L(0)], r8
    mov edi, BK_TOOL
    call tui_block_new
    mov rbx, rax
    lea rdi, [arena_perm]
    mov rsi, r14
    mov rdx, r15
    call arena_dup
    mov [rbx + BLK.id], rax
    mov [rbx + BLK.id + STR.len], rdx
    ; the label of the row
    %macro LABEL 2
        mov rdi, r12
        mov rsi, r13
        LSTR rdx, rcx, %1
        call str_eq
        test eax, eax
        LSTR rax, rdx, %2
        jnz .labelled
    %endmacro
    LABEL "read", "Read"
    LABEL "bash", "Bash"
    LABEL "edit", "Edit"
    LABEL "write", "Write"
    LABEL "grep", "Grep"
    LABEL "find", "Find"
    LABEL "ls", "List"
    lea rdi, [arena_perm]
    mov rsi, r12
    mov rdx, r13
    call arena_dup
.labelled:
    mov [rbx + BLK.label], rax
    mov [rbx + BLK.label + STR.len], rdx
    ; what it works on
    mov qword [work2 + BUF.len], 0
    %macro DETAIL 1
        JSTR qword [L(0)], %1
        test rax, rax
        jnz .detail
    %endmacro
    DETAIL "command"
    DETAIL "pattern"
    DETAIL "path"
    DETAIL "file_path"
    mov rdi, [L(0)]
    call json_len
    test rax, rax
    jz .titled
    lea rdi, [work2]
    mov rsi, [L(0)]
    call json_write
    mov rax, [work2 + BUF.ptr]
    mov rdx, [work2 + BUF.len]
.detail:
    mov r12, rax
    mov r13, rdx
    lea rdi, [rbx + BLK.title]
    mov rsi, rax
    call tui_clean
.titled:
    mov rax, rbx
    LEAVE

; ---- agent events ----

; spin: advance the working indicator
PRIV spin
    ENTER
    mov qword [spin_timer], 0
    cmp qword [tui_busy], 0
    je .done
    inc qword [spin_tick]
    call tui_dirty
    mov edi, 80
    lea rsi, [spin]
    xor edx, edx
    call loop_timer_add
    mov [spin_timer], rax
.done:
    LEAVE

PRIV set_busy
    ENTER
    mov [tui_busy], rdi
    test rdi, rdi
    jz .done
    cmp qword [spin_timer], 0
    jne .done
    mov edi, 80
    lea rsi, [spin]
    xor edx, edx
    call loop_timer_add
    mov [spin_timer], rax
.done:
    call tui_dirty
    LEAVE

; set_failed: a tool block ended with an error.  in rdi = BLK*
; What the result of a refusal tells the model is put in words for the user.
PRIV set_failed
    ENTER
    mov rbx, rdi
    or qword [rbx + BLK.flags], BF_FAILED
    LSTR rdx, rcx, "The user denied this "
    LSTR r12, r13, "You denied this, so it did not run."
    call .begins
    jnz .denied
    LSTR rdx, rcx, "Look only is on, so "
    LSTR r12, r13, "Look only is on, so it did not run. Change that in /permissions."
    call .begins
    jz .done
.denied:
    or qword [rbx + BLK.flags], BF_DENIED
    mov qword [rbx + BLK.text + BUF.len], 0
    lea rdi, [rbx + BLK.text]
    mov rsi, r12
    mov rdx, r13
    call buf_append
.done:
    LEAVE
.begins:
    sub rsp, 8
    mov rdi, [rbx + BLK.text + BUF.ptr]
    mov rsi, [rbx + BLK.text + BUF.len]
    call str_starts
    add rsp, 8
    test eax, eax
    ret

; tui_spin: the working line and the queued messages.  in rdi = BUF*, rsi = columns
FUNC tui_spin
    ENTER
    mov rbx, rdi
    mov r12, rsi
    cmp qword [tui_busy], 0
    je .queue
    cmp r12, 38
    jl .queue
    mov rax, [spin_tick]
    xor edx, edx
    mov ecx, 10
    div rcx
    imul rdx, rdx, 3
    lea r13, [spinner]
    add r13, rdx
    mov r14d, 3
    BFMT rbx, " %c[38;5;86m%s%c[0m %c[38;5;247m", 27, r13, r14, 27, 27
    cmp qword [compacting], 0
    jne .compacting
    BFMT rbx, "Working%s (Esc to interrupt)", qword [p_dots], 3
    jmp .said
.compacting:
    BFMT rbx, `Compacting context \xC2\xB7 Esc to stop`
.said:
    BFMT rbx, "%c[0m%c%c", 27, 10, 10
.queue:
    mov r13, [tui_queue + BUF.ptr]
    mov r14, [tui_queue + BUF.len]
    add r14, r13
.row:
    cmp r13, r14
    jae .done
    mov rdi, r13
    mov rsi, r14
    sub rsi, r13
    mov dl, 10
    call str_find_byte
    cmp rax, -1
    je .done
    mov r15, rax
    ; rows longer than the screen are clipped by the terminal, autowrap being off
    BFMT rbx, " %c[38;5;243m", 27
    mov rax, r12
    sub rax, 2
    jle .skip
    cmp r15, rax                    ; bytes are never fewer than cells
    cmova r15, rax
    mov rdi, r13
    mov rsi, r15
    mov rdx, r15
    call utf8_floor
    mov rdi, rbx
    mov rsi, r13
    mov rdx, rax
    call buf_append
.skip:
    BFMT rbx, "%c[0m%c", 27, 10
    mov rdi, r13
    mov rsi, r14
    sub rsi, r13
    mov dl, 10
    call str_find_byte
    lea r13, [r13 + rax + 1]
    jmp .row
.done:
    LEAVE

section .rodata
dots: db 0xe2, 0x80, 0xa6
align 8
p_dots: dq dots
section .text

%macro IS 1                         ; is the event type this text?
    mov rdi, r13
    mov rsi, r14
    LSTR rdx, rcx, %1
    call str_eq
    test eax, eax
%endmacro

; delta_block: the block the stream is writing.  in rdi = slot address, rsi = BK_*
PRIV stream_block
    ENTER
    mov rbx, rdi
    mov r12, rsi
    mov rax, [rbx]
    test rax, rax
    jnz .done
    mov rdi, rsi
    call tui_block_new
    mov [rbx], rax
    cmp r12, BK_THINK
    jne .done
    cmp qword [hide_thinking], 0
    je .done
    or qword [rax + BLK.flags], BF_GONE
.done:
    mov rax, [rbx]
    LEAVE

; tui_on_event: an event of the agent, as json mode writes it.
; in  rdi = unused context, rsi = event node (valid only during the call)
FUNC tui_on_event
    ENTER 64
    mov rbx, rsi
    JSTR rbx, "type"
    test rax, rax
    jz .done
    mov r13, rax
    mov r14, rdx
    IS "agent_start"
    jz .n1
    mov edi, 1
    call set_busy
    jmp .done
.n1:
    IS "agent_end"
    jz .n2                          ; a compaction or a Stop hook may follow: still busy
    mov qword [tui_queue + BUF.len], 0
    mov qword [cur_answer], 0
    mov qword [cur_think], 0
    jmp .done
.n2:
    IS "agent_settled"
    jz .n2b
    xor edi, edi
    call set_busy
    mov qword [cur_answer], 0
    mov qword [cur_think], 0
    cmp qword [ag_failure + STR.ptr], 0
    jne .unsaved
    lea rdi, [compact_later]
    cmp qword [later], 0
    je .done
    xor esi, esi
    call loop_defer                 ; the run has to be over first
    jmp .done
.unsaved:
    ; the run could not be saved, so it ended without agent_end
    mov edi, BK_ERROR
    mov rsi, [ag_failure + STR.ptr]
    mov rdx, [ag_failure + STR.len]
    call add_block
    jmp .done
.n2b:
    IS "message_start"
    jz .n3
    mov qword [cur_answer], 0
    mov qword [cur_think], 0
    JGET rbx, "message"
    mov r12, rax
    JSTR r12, "role"
    test rax, rax
    jz .done
    mov r13, rax
    mov r14, rdx
    IS "user"
    jz .done
    mov qword [work + BUF.len], 0
    JGET r12, "content"
    mov rdi, rax
    lea rsi, [work]
    call content_text
    mov edi, BK_USER
    mov rsi, [work + BUF.ptr]
    mov rdx, [work + BUF.len]
    call add_block
    jmp .done
.n3:
    IS "message_update"
    jz .n4
    JGET rbx, "assistantMessageEvent"
    mov r12, rax
    JSTR r12, "type"
    test rax, rax
    jz .done
    mov r13, rax
    mov r14, rdx
    IS "text_start"
    jz .u1
    mov qword [cur_answer], 0
    jmp .done
.u1:
    IS "thinking_start"
    jz .u2
    mov qword [cur_think], 0
    jmp .done
.u2:
    lea r15, [cur_answer]
    mov qword [L(0)], BK_ANSWER
    IS "text_delta"
    jnz .delta
    lea r15, [cur_think]
    mov qword [L(0)], BK_THINK
    IS "thinking_delta"
    jz .done
.delta:
    JSTR r12, "delta"
    test rax, rax
    jz .done
    mov r13, rax
    mov r14, rdx
    mov rdi, r15
    mov rsi, [L(0)]
    call stream_block
    mov r15, rax
    lea rdi, [rax + BLK.text]
    mov rsi, r13
    mov rdx, r14
    call tui_clean
    mov rdi, r15
    call tui_block_dirty
    mov qword [tui_scroll_off], 0
    call tui_dirty
    jmp .done
.n4:
    IS "message_end"
    jz .n5
    JGET rbx, "message"
    mov r12, rax
    JSTR r12, "role"
    test rax, rax
    jz .done
    mov r13, rax
    mov r14, rdx
    IS "assistant"
    jz .done
    JGET r12, "usage"
    mov rdi, rax
    call tui_usage_add
    ; a reply that was not streamed
    mov rax, [cur_answer]
    or rax, [cur_think]
    jnz .stopped
    mov qword [work + BUF.len], 0
    JGET r12, "content"
    mov rdi, rax
    lea rsi, [work]
    call content_text
    cmp qword [work + BUF.len], 0
    je .stopped
    mov edi, BK_ANSWER
    mov rsi, [work + BUF.ptr]
    mov rdx, [work + BUF.len]
    call add_block
.stopped:
    mov qword [cur_answer], 0
    mov qword [cur_think], 0
    JSTR r12, "stopReason"
    test rax, rax
    jz .done
    mov r13, rax
    mov r14, rdx
    IS "error"
    jnz .error
    IS "aborted"
    jz .done
.error:
    mov qword [work + BUF.len], 0
    lea rdi, [work]
    mov rsi, r12
    call ag_plain_error
    test eax, eax
    jz .raw_error
    mov rdi, [work + BUF.ptr]
    mov rsi, [work + BUF.len]
    LSTR rdx, rcx, "Could not reach "
    call str_starts
    test eax, eax
    jz .worded
    lea rdi, [work]
    LSTR rsi, rdx, {" Press ", 0xe2, 0x86, 0x91, " to send your message again."}
    call buf_append
.worded:
    mov rax, [work + BUF.ptr]
    mov rdx, [work + BUF.len]
    jmp .say
.raw_error:
    JSTR r12, "errorMessage"
    test rax, rax
    jnz .say
    LSTR rax, rdx, "Operation aborted"
.say:
    mov edi, BK_ERROR
    mov rsi, rax
    call add_block
    jmp .done
.n5:
    IS "tool_execution_start"
    jz .n6
    JSTR rbx, "toolName"
    test rax, rax
    jz .done
    mov r13, rax
    mov r14, rdx
    JSTR rbx, "toolCallId"
    test rax, rax
    jz .done
    mov [L(0)], rax
    mov [L(8)], rdx
    JGET rbx, "args"
    mov r8, rax
    mov rdi, r13
    mov rsi, r14
    mov rdx, [L(0)]
    mov rcx, [L(8)]
    call new_tool
    or qword [rax + BLK.flags], BF_RUNNING
    mov qword [cur_answer], 0
    mov qword [cur_think], 0
    mov qword [tui_scroll_off], 0
    call tui_dirty
    jmp .done
.n6:
    lea r15, [s_partial]
    mov qword [L(16)], s_partial_len
    IS "tool_execution_update"
    jnz .result
    lea r15, [s_result]
    mov qword [L(16)], s_result_len
    mov qword [L(24)], 1
    IS "tool_execution_end"
    jnz .result2
    jmp .n7
.result:
    mov qword [L(24)], 0
.result2:
    JSTR rbx, "toolCallId"
    test rax, rax
    jz .done
    mov rdi, rax
    mov rsi, rdx
    call find_tool
    test rax, rax
    jz .done
    mov r12, rax
    mov rdi, rbx
    mov rsi, r15
    mov rdx, [L(16)]
    call json_get
    mov r15, rax
    mov qword [r12 + BLK.text + BUF.len], 0
    JGET r15, "content"
    mov rdi, rax
    lea rsi, [r12 + BLK.text]
    call content_text
    JGET r15, "details"
    mov rdi, rax
    LSTR rsi, rdx, "diff"
    call json_get_str
    test rax, rax
    jz .nodiff
    mov qword [r12 + BLK.diff + BUF.len], 0
    lea rdi, [r12 + BLK.diff]
    mov rsi, rax
    call tui_clean
.nodiff:
    cmp qword [L(24)], 0
    je .mark
    and qword [r12 + BLK.flags], ~BF_RUNNING
    JGET rbx, "isError"
    mov rdi, rax
    xor esi, esi
    call json_bool
    test eax, eax
    jz .mark
    mov rdi, r12
    call set_failed
.mark:
    mov rdi, r12
    call tui_block_dirty
    call tui_dirty
    jmp .done
.n7:
    IS "compaction_start"
    jz .n8
    mov qword [compacting], 1
    mov edi, 1
    call set_busy
    jmp .done
.n8:
    IS "compaction_end"
    jz .n9
    mov qword [compacting], 0
    call agent_busy
    mov edi, eax
    call set_busy
    JGET rbx, "result"
    test rax, rax
    jnz .compacted
    JGET rbx, "reason"
    mov rdi, rax
    LSTR rsi, rdx, "manual"
    call json_is
    test eax, eax
    jnz .done                       ; said by what asked for it
    JSTR rbx, "errorMessage"
    test rax, rax
    jz .done
    mov edi, BK_ERROR
    mov rsi, rax
    call add_block
    jmp .done
.compacted:
    mov r12, rax
    JGET r12, "tokensBefore"
    mov r13, rax
    JGET r12, "estimatedTokensAfter"
    mov r14, rax
    test r13, r13
    jz .done
    test r14, r14
    jz .done
    mov qword [work + BUF.len], 0
    lea r12, [work]
    BFMT r12, "Compacted %s tokens to approximately %s", qword [r13 + JN.ptr], qword [r13 + JN.len], qword [r14 + JN.ptr], qword [r14 + JN.len]
    mov rdi, r13
    call json_i64
    mov r13, rax
    mov rdi, r14
    call json_i64
    cmp rax, r13
    jl .smaller
    BFMT r12, "; the summary did not make the context smaller."
.smaller:
    mov edi, BK_NOTICE
    mov rsi, [work + BUF.ptr]
    mov rdx, [work + BUF.len]
    call add_block
    jmp .done
.n9:
    IS "auto_retry_start"
    jz .n10
    JSTR rbx, "errorMessage"
    test rax, rax
    jz .done
    mov r13, rax
    mov r14, rdx
    mov qword [tui_status + BUF.len], 0
    lea r12, [tui_status]
    BFMT r12, "Trying again after: "
    mov rdi, r12
    mov rsi, r13
    mov rdx, r14
    call tui_clean
    call tui_dirty
    jmp .done
.n10:
    IS "auto_retry_end"
    jz .n11
    mov qword [tui_status + BUF.len], 0
    call tui_dirty
    jmp .done
.n11:
    IS "queue_update"
    jz .done
    mov qword [tui_queue + BUF.len], 0
    LSTR rsi, rdx, "steering"
    LSTR rcx, r8, "Steering: "
    call queue_rows
    LSTR rsi, rdx, "followUp"
    LSTR rcx, r8, "Follow-up: "
    call queue_rows
    call tui_dirty
.done:
    LEAVE
section .rodata
s_partial: db "partialResult"
s_partial_len equ $ - s_partial
s_result: db "result"
s_result_len equ $ - s_result
section .text

; queue_rows: in rbx = event, rsi, rdx = member, rcx, r8 = label
PRIV queue_rows
    ENTER 32
    mov [L(0)], rcx
    mov [L(8)], r8
    mov rdi, rbx
    call json_get
    mov rdi, rax
    call json_first
    mov r12, rax
.next:
    test r12, r12
    jz .done
    mov rdi, r12
    call json_str
    test rax, rax
    jz .skip
    mov r13, rax
    mov r14, rdx
    mov rdi, r13
    mov rsi, r14
    mov dl, 10
    call str_find_byte
    cmp rax, -1
    cmovne r14, rax
    lea rdi, [tui_queue]
    mov rsi, [L(0)]
    mov rdx, [L(8)]
    call buf_append
    lea rdi, [tui_queue]
    mov rsi, r13
    mov rdx, r14
    call tui_clean
    lea rdi, [tui_queue]
    mov esi, 10
    call buf_byte
.skip:
    mov r12, [r12 + JN.next]
    jmp .next
.done:
    LEAVE

; tui_load_session: show the messages a continued session already has.
FUNC tui_load_session
    ENTER 64
    lea rdi, [ev_arena]
    call sess_context
    test rax, rax
    jle .done
    mov rdi, rax
    call json_first
    mov rbx, rax
.msg:
    test rbx, rbx
    jz .end
    JSTR rbx, "role"
    test rax, rax
    jz .next
    mov r13, rax
    mov r14, rdx
    IS "user"
    jz .r1
    mov qword [work + BUF.len], 0
    JGET rbx, "content"
    mov rdi, rax
    lea rsi, [work]
    call content_text
    mov edi, BK_USER
    mov rsi, [work + BUF.ptr]
    mov rdx, [work + BUF.len]
    call add_block
    mov rdi, [work + BUF.ptr]
    mov rsi, [work + BUF.len]
    call tui_ed_history_add
    jmp .next
.r1:
    IS "assistant"
    jz .r2
    JGET rbx, "usage"
    mov rdi, rax
    call tui_usage_add
    JGET rbx, "content"
    mov rdi, rax
    call json_first
    mov r12, rax
.part:
    test r12, r12
    jz .next
    JSTR r12, "type"
    test rax, rax
    jz .part_next
    mov r13, rax
    mov r14, rdx
    IS "text"
    jz .p1
    mov edi, BK_ANSWER
    JSTR r12, "text"
    jmp .said
.p1:
    IS "thinking"
    jz .p2
    JSTR r12, "thinking"
    test rax, rax
    jz .part_next
    mov rsi, rax
    mov edi, BK_THINK
    call add_block
    jmp .part_next
.p2:
    IS "toolCall"
    jz .part_next
    JSTR r12, "name"
    test rax, rax
    jz .part_next
    mov r13, rax
    mov r14, rdx
    JSTR r12, "id"
    test rax, rax
    jz .part_next
    mov [L(0)], rax
    mov [L(8)], rdx
    JGET r12, "arguments"
    mov r8, rax
    mov rdi, r13
    mov rsi, r14
    mov rdx, [L(0)]
    mov rcx, [L(8)]
    call new_tool
    jmp .part_next
.said:
    test rax, rax
    jz .part_next
    mov rsi, rax
    mov edi, BK_ANSWER
    call add_block
.part_next:
    mov r12, [r12 + JN.next]
    jmp .part
.r2:
    IS "toolResult"
    jz .r3
    JSTR rbx, "toolCallId"
    test rax, rax
    jz .next
    mov rdi, rax
    mov rsi, rdx
    call find_tool
    test rax, rax
    jz .next
    mov r12, rax
    JGET rbx, "content"
    mov rdi, rax
    lea rsi, [r12 + BLK.text]
    call content_text
    JGET rbx, "details"
    mov rdi, rax
    LSTR rsi, rdx, "diff"
    call json_get_str
    test rax, rax
    jz .nodiff
    lea rdi, [r12 + BLK.diff]
    mov rsi, rax
    call tui_clean
.nodiff:
    JGET rbx, "isError"
    mov rdi, rax
    xor esi, esi
    call json_bool
    test eax, eax
    jz .next
    mov rdi, r12
    call set_failed
    jmp .next
.r3:
    IS "bashExecution"
    jz .next
    mov edi, BK_SHELL
    call tui_block_new
    mov r12, rax
    call shell_header
    JSTR rbx, "command"
    test rax, rax
    jz .next
    lea rdi, [r12 + BLK.title]
    mov rsi, rax
    call tui_clean
    JSTR rbx, "output"
    test rax, rax
    jz .next
    lea rdi, [r12 + BLK.text]
    mov rsi, rax
    call tui_clean
.next:
    mov rbx, [rbx + JN.next]
    jmp .msg
.end:
    lea rdi, [ev_arena]
    call arena_reset
    call tui_dirty
.done:
    LEAVE

; shell_drop: end a running command without showing its result
PRIV shell_drop
    ENTER
    cmp qword [shell_blk], 0
    je .done
    mov edi, [shell_pid]
    mov esi, 9
    call proc_kill_group
    mov edi, [shell_pid]
    call loop_child_del
    mov edi, [shell_pid]
    call proc_wait
    call shell_close
    mov qword [shell_blk], 0
    mov qword [shell_pid], 0
    lea rdi, [shell_hold]
    call sess_unhold
.done:
    LEAVE

; shell_header: in r12 = BLK* of kind BK_SHELL
PRIV shell_header
    LSTR rax, rdx, "$"
    mov [r12 + BLK.label], rax
    mov [r12 + BLK.label + STR.len], rdx
    ret

; ---- "!" shell commands ----

; shell_read: take what the command wrote. out eax = 1 at the end of the output
PRIV shell_read
    ENTER
    mov r12d, 256                   ; a background child may write for ever
    mov rdi, [shell_fd]
    test rdi, rdi
    js .end
.again:
    mov edi, [shell_fd]
    lea rsi, [chunk]
    mov edx, 8192
    call sys_read
    cmp rax, -EAGAIN
    je .more
    test rax, rax
    jle .end
    mov rbx, [shell_blk]
    lea rdi, [rbx + BLK.text]
    lea rsi, [chunk]
    mov rdx, rax
    call tui_clean
    mov rax, [rbx + BLK.text + BUF.len]
    cmp rax, 2 * SHELL_KEEP
    jbe .kept
    lea rdi, [rbx + BLK.text]
    lea rsi, [rax - SHELL_KEEP]
    call buf_consume
.kept:
    mov rdi, rbx
    call tui_block_dirty
    call tui_dirty
    cmp qword [shell_exited], 0
    je .more
    dec r12d
    jnz .again
.end:
    mov eax, 1
    LEAVE
.more:
    xor eax, eax
    LEAVE

PRIV shell_close
    ENTER
    cmp qword [shell_fd], 0
    jl .done
    mov edi, [shell_fd]
    call loop_fd_del
    mov edi, [shell_fd]
    call sys_close
    mov qword [shell_fd], -1
.done:
    LEAVE

PRIV shell_ready
    ENTER
    call shell_read
    test eax, eax
    jz .done
    call shell_close
    call shell_finish
.done:
    LEAVE

; in  rdi = context, esi = wait status
PRIV shell_child
    ENTER
    mov [shell_status], rsi
    mov qword [shell_exited], 1
    ; what is in the pipe now is the output; a background child may hold it open for ever
    call shell_read
    call shell_close
    call shell_finish
    LEAVE

; shell_finish: once the command ended and its output is read, show and record the result.
PRIV shell_finish
    ENTER 48
    cmp qword [shell_exited], 0
    je .done
    cmp qword [shell_blk], 0
    je .done
    mov rbx, [shell_blk]
    mov qword [shell_blk], 0
    mov qword [shell_pid], 0
    and qword [rbx + BLK.flags], ~BF_RUNNING
    mov edi, [shell_status]
    call proc_exit_code
    mov r12d, eax                   ; exit code
    lea rdi, [ev_arena]
    call json_new_obj
    mov r13, rax
    JSETS rdi_arena, r13, "role", qword [p_role], 13
    lea rdi, [ev_arena]
    mov rsi, r13
    LSTR rdx, rcx, "command"
    mov r8, [shell_cmd + BUF.ptr]
    mov r9, [shell_cmd + BUF.len]
    call json_set_str
    lea rdi, [ev_arena]
    mov rsi, r13
    LSTR rdx, rcx, "output"
    mov r8, [rbx + BLK.text + BUF.ptr]
    mov r9, [rbx + BLK.text + BUF.len]
    test r8, r8
    jnz .has_out
    mov r8, [shell_cmd + BUF.ptr]
    xor r9d, r9d
.has_out:
    call json_set_str
    cmp qword [shell_killed], 0
    jne .no_code
    lea rdi, [ev_arena]
    mov rsi, r13
    LSTR rdx, rcx, "exitCode"
    mov r8, r12
    call json_set_i64
.no_code:
    lea rdi, [ev_arena]
    mov rsi, r13
    LSTR rdx, rcx, "cancelled"
    mov r8, [shell_killed]
    call json_set_bool
    lea rdi, [ev_arena]
    mov rsi, r13
    LSTR rdx, rcx, "truncated"
    xor r8d, r8d
    call json_set_bool
    call time_now_ms
    mov r8, rax
    lea rdi, [ev_arena]
    mov rsi, r13
    LSTR rdx, rcx, "timestamp"
    call json_set_i64
    lea rdi, [ev_arena]
    mov rsi, r13
    LSTR rdx, rcx, "excludeFromContext"
    mov r8, [shell_private]
    call json_set_bool
    mov rdi, r13
    call sess_append_message
    mov r13, rax
    lea rdi, [shell_hold]
    call sess_unhold
    lea rdi, [ev_arena]
    call arena_reset
    test r13, r13
    jns .noted
    mov rdi, r13
    LSTR rsi, rdx, "Saving the output"
    call fail
.noted:
    ; the note on the screen is not output
    test r12d, r12d
    jz .shown
    or qword [rbx + BLK.flags], BF_FAILED
    mov qword [work + BUF.len], 0
    lea r13, [work]
    cmp qword [shell_killed], 0
    je .code
    BFMT r13, "%cCommand aborted", 10
    jmp .note
.code:
    BFMT r13, "%cCommand exited with code %u", 10, r12
.note:
    lea rdi, [rbx + BLK.text]
    mov rsi, [work + BUF.ptr]
    mov rdx, [work + BUF.len]
    cmp qword [rdi + BUF.len], 0
    jne .add_note
    inc rsi                         ; nothing to separate it from
    dec rdx
.add_note:
    call buf_append
.shown:
    mov rdi, rbx
    call tui_block_dirty
    call tui_dirty
.done:
    LEAVE
section .rodata
role_shell: db "bashExecution"
align 8
p_role: dq role_shell
section .text
rdi_arena equ ev_arena

; shell_start: in rdi, rsi = command, rdx = 1 when the model must not see it
PRIV shell_start
    ENTER SPAWN_size + 64
%define SP L(64)
    mov rbx, rdi
    mov r12, rsi
    mov [shell_private], rdx
    cmp qword [shell_blk], 0
    je .free
    LSTR rsi, rdx, "A shell command is still running. Press Esc to stop it first."
    mov edi, BK_NOTICE
    call add_block
    LEAVE
.free:
    call sess_hold
    test rax, rax
    js .failed
    mov [shell_hold], rax
    mov qword [shell_cmd + BUF.len], 0
    lea rdi, [shell_cmd]
    mov rsi, rbx
    mov rdx, r12
    call buf_append
    lea rdi, [shell_cmd]
    call buf_z
    lea rdi, [SP]
    mov esi, SPAWN_size
    call mem_zero
    LSTR rax, rdx, "/bin/bash"
    mov [SP + SPAWN.path], rax
    mov [L(0)], rax
    mov qword [scratch + BUF.len], 0
    lea rdi, [scratch]
    mov rsi, [tui_cwd]
    mov rdx, [tui_cwd + STR.len]
    call buf_append
    lea rdi, [scratch]
    call buf_z
    mov rax, [scratch + BUF.ptr]
    mov [SP + SPAWN.cwd], rax
    ZSTR rax, "-c"
    mov [L(8)], rax
    mov rax, [shell_cmd + BUF.ptr]
    mov [L(16)], rax
    mov qword [L(24)], 0
    lea rax, [L(0)]
    mov [SP + SPAWN.argv], rax
    mov qword [SP + SPAWN.flags], SP_PIPE_OUT | SP_MERGE_ERR | SP_NULL_IN | SP_GROUP | SP_LISTED | SP_NONBLOCK
    lea rdi, [SP]
    call proc_spawn
    test rax, rax
    js .failed
    mov [shell_pid], rax
    mov rax, [SP + SPAWN.out_fd]
    mov [shell_fd], rax
    mov qword [shell_exited], 0
    mov qword [shell_killed], 0
    mov edi, BK_SHELL
    call tui_block_new
    mov [shell_blk], rax
    mov r12, rax
    call shell_header
    or qword [r12 + BLK.flags], BF_RUNNING
    lea rdi, [r12 + BLK.title]
    mov rsi, [shell_cmd + BUF.ptr]
    mov rdx, [shell_cmd + BUF.len]
    call tui_clean
    mov edi, [shell_fd]
    mov esi, 1
    lea rdx, [shell_ready]
    xor ecx, ecx
    call loop_fd_add
    mov edi, [shell_pid]
    lea rsi, [shell_child]
    xor edx, edx
    call loop_child_add
    mov qword [tui_scroll_off], 0
    call tui_dirty
    LEAVE
.failed:
    mov rbx, rax
    lea rdi, [shell_hold]
    call sess_unhold
    mov rdi, rbx
    LSTR rsi, rdx, "Running a command"
    call fail
    LEAVE

; tui_unqueue: put the messages still waiting to be sent before the draft in the editor.
FUNC tui_unqueue
    ENTER
    mov qword [work + BUF.len], 0
    lea rdi, [work]
    call agent_take_queue
    cmp qword [work + BUF.len], 0
    je .out
    mov qword [scratch + BUF.len], 0
    lea rdi, [scratch]
    call tui_ed_expand
    mov rdi, [scratch + BUF.ptr]
    mov rsi, [scratch + BUF.len]
    call str_trim
    test rdx, rdx
    jz .set
    lea rdi, [work]
    LSTR rsi, rdx, {10, 10}
    call buf_append
    lea rdi, [work]
    mov rsi, [scratch + BUF.ptr]
    mov rdx, [scratch + BUF.len]
    call buf_append
.set:
    mov rdi, [work + BUF.ptr]
    mov rsi, [work + BUF.len]
    call tui_ed_set
    call tui_dirty
.out:
    LEAVE

; tui_escape: stop what runs.  out eax = 1 when there was something to stop
FUNC tui_escape
    ENTER
    cmp qword [shell_blk], 0
    je .agent
    mov qword [shell_killed], 1
    mov edi, [shell_pid]
    mov esi, 9
    call proc_kill_group
    mov eax, 1
    LEAVE
.agent:
    cmp qword [tui_busy], 0
    je .idle
    call tui_unqueue                ; before the run ends: it would send them
    call agent_abort
    mov eax, 1
    LEAVE
.idle:
    xor eax, eax
    LEAVE

; ---- submitting ----

; tui_submit: send what the editor holds.
FUNC tui_submit
    ENTER 16
    call tui_complete_close
    mov qword [work + BUF.len], 0
    lea rdi, [work]
    call tui_ed_expand
    mov rdi, [work + BUF.ptr]
    mov rsi, [work + BUF.len]
    call str_trim
    mov rbx, rax
    mov r12, rdx
    test rdx, rdx
    jz .done
    mov qword [tui_status + BUF.len], 0
    mov rdi, rbx
    mov rsi, r12
    call tui_ed_history_add
    cmp byte [rbx], '!'
    je .shell
    cmp byte [rbx], '/'
    je .slash
.prompt:
    mov rdi, rbx
    mov rsi, r12
    xor edx, edx
    cmp qword [tui_busy], 0
    jne .steer
    call send
    jmp .sent
.steer:
    call agent_steer
.sent:
    test rax, rax
    js .refused
    call tui_ed_clear
    call tui_dirty
    LEAVE
.refused:
    mov rdi, rax                    ; the text stays in the editor
    LSTR rsi, rdx, "Sending a prompt"
    call fail
    LEAVE
.shell:
    xor r13d, r13d
    mov r14d, 1
    cmp r12, 1
    jbe .done
    cmp byte [rbx + 1], '!'
    jne .run
    mov r13d, 1
    mov r14d, 2
.run:
    lea rdi, [rbx + r14]
    mov rsi, r12
    sub rsi, r14
    call str_trim
    test rdx, rdx
    jz .done
    mov rbx, rax
    mov r12, rdx
    call tui_ed_clear
    mov rdi, rbx
    mov rsi, r12
    mov rdx, r13
    call shell_start
    LEAVE
.slash:
    ; name and arguments
    mov r13d, 1
.name:
    cmp r13, r12
    jae .named
    movzx eax, byte [rbx + r13]
    cmp al, ' '
    jbe .named
    cmp al, '/'                     ; a path, not a command
    je .prompt
    inc r13
    jmp .name
.named:
    lea r14, [rbx + 1]
    lea r15, [r13 - 1]
    lea rax, [handlers]
    mov [L(0)], rax
.find:
    mov rax, [L(0)]
    lea rcx, [handlers_end]
    cmp rax, rcx
    jae .unhandled
    mov rdi, r14
    mov rsi, r15
    mov rdx, [rax]
    mov rcx, [rax + 8]
    call str_eq
    test eax, eax
    jnz .run_it
    add qword [L(0)], 32
    jmp .find
.run_it:
    lea rdi, [rbx + r13]
    mov rsi, r12
    sub rsi, r13
    call str_trim
    mov rbx, rax                    ; arguments
    mov r12, rdx
    call tui_ed_clear
    mov rax, [L(0)]
    mov rdi, r14                    ; name
    mov rsi, r15
    mov rdx, rbx
    mov rcx, r12
    mov r8, [rax + 24]
    call [rax + 16]
    call tui_dirty
    LEAVE
.unhandled:
    mov rdi, r14
    mov rsi, r15
    call known_command
    test eax, eax
    jz .unknown
    call tui_ed_clear
    mov qword [work2 + BUF.len], 0
    lea r13, [work2]
    BFMT r13, "/%s", r14, r15
    mov rdi, -E_NOTIMPL
    mov rsi, [work2 + BUF.ptr]
    mov rdx, [work2 + BUF.len]
    ; fail writes work2 itself
    mov qword [work + BUF.len], 0
    lea rdi, [work]
    mov rsi, [work2 + BUF.ptr]
    mov rdx, [work2 + BUF.len]
    call buf_append
    mov rdi, -E_NOTIMPL
    mov rsi, [work + BUF.ptr]
    mov rdx, [work + BUF.len]
    call fail
    LEAVE
.unknown:
    ; Enter a second time sends it as a message
    mov rdi, [held + BUF.ptr]
    mov rsi, [held + BUF.len]
    mov rdx, rbx
    mov rcx, r12
    call str_eq
    test eax, eax
    jz .hold
    cmp qword [held + BUF.len], 0
    je .hold
    mov qword [held + BUF.len], 0
    jmp .prompt
.hold:
    mov qword [held + BUF.len], 0
    lea rdi, [held]
    mov rsi, rbx
    mov rdx, r12
    call buf_append
    mov qword [tui_status + BUF.len], 0
    lea r13, [tui_status]
    BFMT r13, "Unknown command /%s. Press Enter again to send it as a message.", r14, r15
    call tui_dirty
.done:
    LEAVE

; tui_follow_up: Alt+Enter: a message for after the run.
FUNC tui_follow_up
    ENTER
    cmp qword [tui_busy], 0
    jne .queue
    call tui_submit
    LEAVE
.queue:
    mov qword [work + BUF.len], 0
    lea rdi, [work]
    call tui_ed_expand
    mov rdi, [work + BUF.ptr]
    mov rsi, [work + BUF.len]
    call str_trim
    test rdx, rdx
    jz .done
    mov rdi, rax
    mov rsi, rdx
    xor edx, edx
    call agent_follow_up
    test rax, rax
    js .failed
    call tui_ed_clear
    call tui_dirty
    LEAVE
.failed:
    mov rdi, rax
    LSTR rsi, rdx, "Sending a follow-up"
    call fail
.done:
    LEAVE

; known_command: in rdi, rsi = name  out eax = 1 when the Rust version has it
PRIV known_command
    ENTER
    mov rbx, rdi
    mov r12, rsi
    lea r13, [commands]
    mov r14d, COMMANDS
.next:
    mov rdi, rbx
    mov rsi, r12
    mov rdx, [r13]
    mov rcx, [r13 + 8]
    call str_eq
    test eax, eax
    jnz .yes
    add r13, 32
    dec r14d
    jnz .next
    xor eax, eax
    LEAVE
.yes:
    mov eax, 1
    LEAVE

; ---- commands: rdi, rsi = name, rdx, rcx = arguments, r8 = the module's function ----

PRIV cmd_quit
    ENTER
    xor edi, edi
    call tui_quit
    LEAVE

PRIV cmd_help
    ENTER 16
    mov qword [work + BUF.len], 0
    lea rbx, [work]
    lea r12, [commands]
    mov r13d, COMMANDS
.next:
    BFMT rbx, "/%s  %s%c", qword [r12], qword [r12 + 8], qword [r12 + 16], qword [r12 + 24], 10
    add r12, 32
    dec r13d
    jnz .next
    mov edi, BK_NOTICE
    mov rsi, [work + BUF.ptr]
    mov rdx, [work + BUF.len]
    call add_block
    call cmd_hotkeys
    LEAVE

PRIV cmd_hotkeys
    ENTER
    lea rsi, [hotkeys_text]
    mov edx, hotkeys_len
    mov edi, BK_NOTICE
    call add_block
    LEAVE

PRIV cmd_new
    ENTER
    xor edi, edi
    xor esi, esi
    call sess_new
    test rax, rax
    js .failed
    call agent_session_changed
    call sess_cwd
    mov [tui_cwd], rax
    mov [tui_cwd + STR.len], rdx
    call tui_footer_load
    call shell_drop                 ; its entry goes away with the transcript
    call tui_blocks_clear
    call tui_usage_reset
    mov qword [cur_answer], 0
    mov qword [cur_think], 0
    LSTR rsi, rdx, "New session started"
    mov edi, BK_NOTICE
    call add_block
    LEAVE
.failed:
    mov rdi, rax
    LSTR rsi, rdx, "A new session"
    call fail
    LEAVE

PRIV cmd_name
    ENTER
    mov rbx, rdx
    mov r12, rcx
    test rcx, rcx
    jz .show
    mov rdi, rbx
    mov rsi, r12
    call sess_set_name
    test rax, rax
    js .failed
    call sess_name
    mov rbx, rax
    mov r12, rdx
    mov qword [work + BUF.len], 0
    lea r13, [work]
    BFMT r13, "Session name set: %s.", rbx, r12
    jmp .say
.show:
    call sess_name
    test rax, rax
    jz .unset
    js .unset
    mov rbx, rax
    mov r12, rdx
    mov qword [work + BUF.len], 0
    lea r13, [work]
    BFMT r13, "Session name: %s", rbx, r12
    jmp .say
.unset:
    mov qword [work + BUF.len], 0
    lea r13, [work]
    BFMT r13, "No name set. Use /name <name>."
.say:
    mov edi, BK_NOTICE
    mov rsi, [work + BUF.ptr]
    mov rdx, [work + BUF.len]
    call add_block
    LEAVE
.failed:
    mov rdi, rax
    LSTR rsi, rdx, "Naming the session"
    call fail
    LEAVE

PRIV cmd_session
    ENTER
    lea rdi, [ev_arena]
    call sess_stats
    test rax, rax
    jle .failed
    mov rsi, rax
    mov qword [work + BUF.len], 0
    lea rdi, [work]
    mov edx, 2
    call json_write_pretty
    mov edi, BK_NOTICE
    mov rsi, [work + BUF.ptr]
    mov rdx, [work + BUF.len]
    call add_block
    lea rdi, [ev_arena]
    call arena_reset
    LEAVE
.failed:
    mov rdi, rax
    LSTR rsi, rdx, "Session statistics"
    call fail
    LEAVE

; copy the last answer through the terminal (OSC 52)
PRIV cmd_copy
    ENTER
    mov rbx, [tui_blocks + BUF.len]
.find:
    test rbx, rbx
    jz .none
    sub rbx, 8
    mov rax, [tui_blocks + BUF.ptr]
    mov r12, [rax + rbx]
    cmp qword [r12 + BLK.kind], BK_ANSWER
    jne .find
    mov qword [work + BUF.len], 0
    lea r15, [work]
    BFMT r15, "%c]52;c;", 27
    mov r13, [r12 + BLK.text + BUF.ptr]
    mov r14, [r12 + BLK.text + BUF.len]
.group:
    test r14, r14
    jz .end
    xor eax, eax
    mov ecx, 3
    xor ebx, ebx                    ; bytes taken
.byte:
    shl eax, 8
    cmp rbx, r14
    jae .pad
    movzx edx, byte [r13 + rbx]
    or eax, edx
    inc rbx
.pad:
    dec ecx
    jnz .byte
    mov r12d, eax
    mov ecx, 18
.char:
    cmp ecx, 0
    jl .next_group
    mov eax, r12d
    shr eax, cl
    and eax, 63
    lea rdx, [base64]
    movzx esi, byte [rdx + rax]
    ; the sextets beyond the input are '='
    mov eax, 18
    sub eax, ecx
    xor edx, edx
    push rcx
    mov ecx, 6
    div ecx
    pop rcx
    cmp rax, rbx
    jbe .real
    mov esi, '='
.real:
    push rcx
    push rcx
    mov rdi, r15
    call buf_byte
    pop rcx
    pop rcx
    sub ecx, 6
    jmp .char
.next_group:
    add r13, rbx
    sub r14, rbx
    jmp .group
.end:
    mov rdi, r15
    mov esi, 7
    call buf_byte
    mov rdi, [work + BUF.ptr]
    mov rsi, [work + BUF.len]
    call tui_out
    LSTR rsi, rdx, "Copied the last agent message to the clipboard"
    jmp .say
.none:
    LSTR rsi, rdx, "No agent messages to copy yet."
.say:
    mov edi, BK_NOTICE
    call add_block
    LEAVE

PRIV cmd_thinking
    ENTER
    test rcx, rcx
    jz .show
    mov rdi, rdx
    mov rsi, rcx
    call agent_set_thinking
    test rax, rax
    js .failed
.show:
    call agent_thinking
    test rax, rax
    jle .failed
    mov rbx, rax
    mov r12, rdx
    mov qword [tui_status + BUF.len], 0
    lea r13, [tui_status]
    BFMT r13, "Thinking level: %s", rbx, r12
    LEAVE
.failed:
    mov rdi, rax
    LSTR rsi, rdx, "Changing the thinking level"
    call fail
    LEAVE

PRIV cmd_model
    ENTER 16
    mov rbx, rdx
    mov r12, rcx
    test rcx, rcx
    jz .list
    xor edi, edi
    xor esi, esi
    mov rdx, rbx
    mov rcx, r12
    call cfg_model_find
    test rax, rax
    jz .unknown
    js .failed
    mov rdi, rax
    call agent_set_model
    test rax, rax
    js .failed
    mov qword [tui_status + BUF.len], 0
    lea r13, [tui_status]
    BFMT r13, "Model: %s", rbx, r12
    LEAVE
.unknown:
    mov qword [tui_status + BUF.len], 0
    lea r13, [tui_status]
    BFMT r13, "No model matches %s", rbx, r12
    LEAVE
.list:
    lea rdi, [ev_arena]
    mov esi, 1
    call cfg_models
    test rax, rax
    jle .failed
    mov rdi, rax
    call json_first
    mov rbx, rax
    mov qword [work + BUF.len], 0
    lea r12, [work]
    BFMT r12, "Usable models (/model provider/id selects one):%c", 10
.row:
    test rbx, rbx
    jz .shown
    JSTR rbx, "provider"
    mov r13, rax
    mov r14, rdx
    JSTR rbx, "id"
    mov [L(0)], rax
    mov [L(8)], rdx
    BFMT r12, "  %s/%s%c", r13, r14, qword [L(0)], qword [L(8)], 10
    mov rbx, [rbx + JN.next]
    jmp .row
.shown:
    mov edi, BK_NOTICE
    mov rsi, [work + BUF.ptr]
    mov rdx, [work + BUF.len]
    call add_block
    lea rdi, [ev_arena]
    call arena_reset
    LEAVE
.failed:
    mov rdi, rax
    LSTR rsi, rdx, "Choosing a model"
    call fail
    LEAVE

PRIV cmd_tools
    ENTER
    mov rbx, rdx
    mov r12, rcx
    %macro MODE 2
        mov rdi, rbx
        mov rsi, r12
        LSTR rdx, rcx, %1
        call str_eq
        test eax, eax
        mov eax, %2
        jnz .set
    %endmacro
    MODE "compact", 0
    MODE "full", 1
    MODE "hidden", 2
    mov qword [tui_status + BUF.len], 0
    lea r13, [tui_status]
    BFMT r13, "Use /tools compact, full or hidden."
    LEAVE
.set:
    mov [tui_tool_mode], rax
    call stale_all
    mov qword [tui_status + BUF.len], 0
    lea r13, [tui_status]
    BFMT r13, "Tool output: %s", rbx, r12
    LEAVE

; stale_all: every entry is drawn again
PRIV stale_all
    ENTER
    xor ebx, ebx
.next:
    cmp rbx, [tui_blocks + BUF.len]
    jae .done
    mov rax, [tui_blocks + BUF.ptr]
    mov rdi, [rax + rbx]
    call tui_block_dirty
    add rbx, 8
    jmp .next
.done:
    LEAVE

; compacted: the compaction of /compact is over.  in rsi = result node or 0
PRIV compacted
    ENTER
    test rsi, rsi
    jnz .queued
    call ctx_error
    test rdx, rdx
    jz .queued
    mov edi, BK_ERROR
    mov rsi, rax
    call add_block
.queued:
    ; what was typed meanwhile
    mov qword [work + BUF.len], 0
    lea rdi, [work]
    call agent_take_queue
    cmp qword [work + BUF.len], 0
    je .done
    mov rdi, [work + BUF.ptr]
    mov rsi, [work + BUF.len]
    call send
.done:
    LEAVE

; compact_later: /compact was typed while the model worked
PRIV compact_later
    ENTER
    xor eax, eax
    xchg rax, [later]
    test rax, rax
    jz .done
    mov rdx, [later_text + BUF.ptr]
    mov rcx, [later_text + BUF.len]
    call cmd_compact
.done:
    LEAVE

; send: a prompt for the model.  in rdi, rsi = text      out rax = 0 / -E_MSG
PRIV send
    ENTER
    xor edx, edx
    call agent_prompt
    test rax, rax
    js .done
    mov edi, 1                      ; also while a hook or a compaction goes first
    call set_busy
    xor eax, eax
.done:
    LEAVE

PRIV cmd_compact
    ENTER
    mov r12, rdx
    mov r13, rcx
    call agent_busy
    test eax, eax
    jz .now
    mov qword [later], 1
    mov qword [later_text + BUF.len], 0
    lea rdi, [later_text]
    mov rsi, r12
    mov rdx, r13
    call buf_append
    mov qword [tui_status + BUF.len], 0
    lea rdi, [tui_status]
    LSTR rsi, rdx, "The conversation is compacted after this reply."
    call buf_append
    jmp .done
.now:
    mov rdi, r12
    mov rsi, r13
    lea rdx, [compacted]
    xor ecx, ecx
    call ctx_compact
    test rax, rax
    jns .done
    mov rdi, rax
    LSTR rsi, rdx, "/compact"
    call fail
.done:
    LEAVE

PRIV cmd_module
    ENTER 16
    mov rbx, rdi
    mov r12, rsi
    mov r15, r8
    mov qword [work + BUF.len], 0
    lea r8, [work]
    call r15
    test rax, rax
    js .failed
    cmp qword [work + BUF.len], 0
    je .done
    mov edi, BK_NOTICE
    mov rsi, [work + BUF.ptr]
    mov rdx, [work + BUF.len]
    call add_block
.done:
    LEAVE
.failed:
    mov r13, rax
    mov qword [work + BUF.len], 0
    lea r14, [work]
    BFMT r14, "/%s", rbx, r12
    mov rdi, r13
    mov rsi, [work + BUF.ptr]
    mov rdx, [work + BUF.len]
    call fail
    LEAVE

; ---- keys that are commands, used by tui.asm ----
API tui_toggle_tools, tui_toggle_thinking, tui_cycle_thinking, tui_copy, tui_models

FUNC tui_toggle_tools
    ENTER
    xor qword [tui_expanded], 1
    call stale_all
    call tui_dirty
    LEAVE

FUNC tui_toggle_thinking
    ENTER
    xor qword [hide_thinking], 1
    xor ebx, ebx
.next:
    cmp rbx, [tui_blocks + BUF.len]
    jae .done
    mov rax, [tui_blocks + BUF.ptr]
    mov rax, [rax + rbx]
    cmp qword [rax + BLK.kind], BK_THINK
    jne .skip
    and qword [rax + BLK.flags], ~BF_GONE
    cmp qword [hide_thinking], 0
    je .skip
    or qword [rax + BLK.flags], BF_GONE
.skip:
    add rbx, 8
    jmp .next
.done:
    call tui_dirty
    LEAVE

FUNC tui_cycle_thinking
    ENTER
    call agent_thinking
    test rax, rax
    jle .failed
    mov rbx, rax
    mov r12, rdx
    lea r13, [levels]
.find:
    mov r14, [r13]
    add r13, 16
    mov rdi, rbx
    mov rsi, r12
    mov rdx, r14
    mov rcx, [r13 - 8]
    call str_eq
    test eax, eax
    jnz .next_level
    lea rax, [levels_end]
    cmp r13, rax
    jb .find
    lea r13, [levels]
.next_level:
    lea rax, [levels_end]
    cmp r13, rax
    jb .set
    lea r13, [levels]
.set:
    xor ecx, ecx
    xor edx, edx
    mov rdx, [r13]
    mov rcx, [r13 + 8]
    call cmd_thinking
    call tui_dirty
    LEAVE
.failed:
    mov rdi, rax
    LSTR rsi, rdx, "Changing the thinking level"
    call fail
    LEAVE
section .rodata
NAMED l_off, "off"
NAMED l_minimal, "minimal"
NAMED l_low, "low"
NAMED l_medium, "medium"
NAMED l_high, "high"
NAMED l_xhigh, "xhigh"
align 8
levels: dq l_off, l_off_len, l_minimal, l_minimal_len, l_low, l_low_len
        dq l_medium, l_medium_len, l_high, l_high_len, l_xhigh, l_xhigh_len
levels_end:
section .text

FUNC tui_copy
    ENTER
    call cmd_copy
    LEAVE
FUNC tui_models
    ENTER
    xor edx, edx
    xor ecx, ecx
    call cmd_model
    LEAVE

; ---- the completion list ----

FUNC tui_complete_close
    mov qword [tui_complete_open], 0
    ret

; tui_complete_update: after the text changed, list the commands it may become.
FUNC tui_complete_update
    ENTER
    mov qword [tui_complete_open], 0
    call tui_ed_text
    mov rbx, rax
    mov r12, rdx
    ; the same text as last time keeps the choice and a closed list closed
    mov rdi, [query + BUF.ptr]
    mov rsi, [query + BUF.len]
    mov rdx, rbx
    mov rcx, r12
    call str_eq
    mov r15d, eax
    test eax, eax
    jnz .kept
    mov qword [selected], 0
    mov qword [dismissed], 0
    mov qword [query + BUF.len], 0
    lea rdi, [query]
    mov rsi, rbx
    mov rdx, r12
    call buf_append
.kept:
    cmp qword [dismissed], 0
    jne .done
    test r12, r12
    jz .done
    cmp byte [rbx], '/'
    jne .done
    xor ecx, ecx
.check:
    inc rcx
    cmp rcx, r12
    jae .ok
    cmp byte [rbx + rcx], ' '
    jbe .done
    cmp byte [rbx + rcx], '/'
    je .done
    jmp .check
.ok:
    mov qword [matches + BUF.len], 0
    xor r14d, r14d                  ; pass: 0 starts with, 1 contains, 2 letters in order
.pass:
    xor r13d, r13d
.command:
    mov rax, r13
    shl rax, 5
    lea rcx, [commands]
    add rax, rcx
    mov rdi, [rax]
    mov rsi, [rax + 8]
    lea rdx, [rbx + 1]
    lea rcx, [r12 - 1]
    call str_find
    cmp r14d, 2
    je .fuzzy
    test r14d, r14d
    jnz .contains
    test rax, rax
    jnz .skip
    jmp .take
.contains:
    cmp rax, 0
    jle .skip
    jmp .take
.fuzzy:
    cmp rax, -1                     ; found whole in an earlier pass
    jne .skip
    mov rax, r13
    shl rax, 5
    lea rcx, [commands]
    add rax, rcx
    mov rsi, [rax]                  ; name
    mov rdx, [rax + 8]
    add rdx, rsi
    lea rdi, [rbx + 1]              ; typed
    lea rcx, [rbx + r12]
.letter:
    cmp rdi, rcx
    jae .take
    cmp rsi, rdx
    jae .skip
    mov al, [rsi]
    inc rsi
    cmp al, [rdi]
    jne .letter
    inc rdi
    jmp .letter
.take:
    push r13
    push r13
    lea rdi, [matches]
    mov rsi, rsp
    mov edx, 8
    call buf_append
    add rsp, 16
.skip:
    inc r13
    cmp r13, COMMANDS
    jb .command
    inc r14d
    cmp r14d, 3
    jb .pass
    cmp qword [matches + BUF.len], 0
    setne al
    movzx eax, al
    mov [tui_complete_open], rax
.done:
    LEAVE

; match_row: in rax = position in [matches]  out rax = its row in [commands]
PRIV match_row
    mov rcx, [matches + BUF.ptr]
    mov rax, [rcx + rax * 8]
    shl rax, 5
    lea rcx, [commands]
    add rax, rcx
    ret

; accept: put "/name" and a suffix in the editor.  in edi = 1 to add a space
PRIV accept
    ENTER
    mov ebx, edi
    mov rax, [selected]
    call match_row
    mov r12, rax
    mov qword [work + BUF.len], 0
    lea r13, [work]
    BFMT r13, "/%s", qword [r12], qword [r12 + 8]
    test ebx, ebx
    jz .set
    mov rdi, r13
    mov esi, ' '
    call buf_byte
.set:
    mov rdi, [work + BUF.ptr]
    mov rsi, [work + BUF.len]
    call tui_ed_set
    LEAVE

; tui_complete_key: the keys of the open list.  in rdi = key  out eax = 1 when used
FUNC tui_complete_key
    ENTER
    cmp qword [tui_complete_open], 0
    je .unused
    mov rcx, [matches + BUF.len]
    shr rcx, 3
    cmp rdi, K_UP
    je .up
    cmp rdi, K_DOWN
    je .down
    cmp rdi, K_TAB
    je .tab
    cmp rdi, K_ENTER
    je .enter
    cmp rdi, K_ESC
    je .escape
.unused:
    xor eax, eax
    LEAVE
.up:
    mov rax, [selected]
    test rax, rax
    jnz .u
    mov rax, rcx
.u:
    dec rax
    mov [selected], rax
    jmp .used
.down:
    mov rax, [selected]
    inc rax
    cmp rax, rcx
    jb .d
    xor eax, eax
.d:
    mov [selected], rax
    jmp .used
.tab:
    mov edi, 1
    call accept
    mov qword [tui_complete_open], 0
.used:
    mov eax, 1
    LEAVE
.escape:
    mov qword [tui_complete_open], 0
    mov qword [dismissed], 1
    jmp .used
.enter:
    ; take the chosen command, then let Enter submit it
    xor edi, edi
    call accept
    mov qword [tui_complete_open], 0
    jmp .unused

; tui_complete_rows: the list under the editor.  in rdi = BUF*, rsi = columns
FUNC tui_complete_rows
    ENTER 48
    mov rbx, rdi
    mov r12, rsi
    cmp qword [tui_complete_open], 0
    je .done
    mov r13, [matches + BUF.len]
    shr r13, 3                      ; count
    mov r14, [selected]
    sub r14, LIST_ROWS / 2
    jns .s1
    xor r14d, r14d
.s1:
    mov rax, r13
    sub rax, LIST_ROWS
    jns .s2
    xor eax, eax
.s2:
    cmp r14, rax
    cmova r14, rax                  ; first shown
    ; the widest name shown
    xor ecx, ecx
    mov rdx, r14
.wide:
    lea rax, [r14 + LIST_ROWS]
    cmp rdx, rax
    jae .have
    cmp rdx, r13
    jae .have
    mov rax, rdx
    push rcx
    call match_row
    pop rcx
    cmp rcx, [rax + 8]
    cmovb rcx, [rax + 8]
    inc rdx
    jmp .wide
.have:
    mov [L(0)], rcx
    mov r15, r14
.row:
    lea rax, [r14 + LIST_ROWS]
    cmp r15, rax
    jae .count
    cmp r15, r13
    jae .count
    mov rax, r15
    call match_row
    mov [L(8)], rax
    cmp r15, [selected]
    jne .other
    BFMT rbx, " %c[38;5;86m%s ", 27, qword [p_arrow], 3
    jmp .named
.other:
    BFMT rbx, "   "
.named:
    mov rax, [L(8)]
    BFMT rbx, "%s", qword [rax], qword [rax + 8]
    mov rax, [L(8)]
    mov rdx, [L(0)]
    sub rdx, [rax + 8]
    add rdx, 2
    mov rdi, rbx
    mov esi, ' '
    call buf_fill
    cmp r15, [selected]
    je .desc
    BFMT rbx, "%c[38;5;243m", 27
.desc:
    ; the description, cut to the screen
    mov rcx, r12
    sub rcx, [L(0)]
    sub rcx, 6
    jle .eol
    mov rax, [L(8)]
    mov rdi, rbx
    mov rsi, [rax + 16]
    mov rdx, [rax + 24]
    call tui_trunc
.eol:
    BFMT rbx, "%c[0m%c", 27, 10
    inc r15
    jmp .row
.count:
    cmp r13, LIST_ROWS
    jbe .done
    mov rax, [selected]
    inc rax
    mov [L(24)], rax
    BFMT rbx, "   %c[38;5;243m(%u/%u)%c[0m%c", 27, qword [L(24)], r13, 27, 10
.done:
    LEAVE
section .rodata
arrow: db 0xe2, 0x86, 0x92
align 8
p_arrow: dq arrow
section .text
