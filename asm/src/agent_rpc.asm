; --mode rpc: one JSON command per line on stdin, responses and events on stdout
; (the end of stdin stops the run and the shell commands)
; (rpc.rs in ../src). One thread: stdin, the run and shell commands share the event loop.
%include "src/agent.inc"
API ag_line, ag_retrying, ag_terminal_only, ag_on_start

LINE_MAX_BYTES equ 64 * 1024 * 1024
BASH_SLOTS equ 4
BASH_TAIL equ 50 * 1024             ; most bytes of output in a response
BASH_KEEP equ 16 * 1024 * 1024      ; most bytes kept while it runs

struc BASH
    .used   resq 1
    .pid    resq 1
    .fd     resq 1                  ; -1 once closed
    .exited resq 1
    .status resq 1
    .cancel resq 1
    .cmd    resq 1                  ; the command object, in .arena
    .arena  resb ARENA_size
    .out    resb BUF_size
    .total  resq 1
    .utf    resq 8                  ; bytes of a character cut by a read
    .nutf   resq 1
    .hold   resq 1                  ; keeps other Typos out of the session
endstruc

section .rodata
%macro CMD 2
    [section .rodata.names]
%%s: db %1
%%e:
    __SECT__
    dq %%s, %%e - %%s, %2
%endmacro
align 8
commands:
    CMD "get_state", cmd_get_state
    CMD "prompt", cmd_prompt
    CMD "steer", cmd_steer
    CMD "follow_up", cmd_follow_up
    CMD "abort", cmd_abort
    CMD "abort_retry", cmd_abort_retry
    CMD "abort_bash", cmd_abort_bash
    CMD "bash", cmd_bash
    CMD "get_messages", cmd_get_messages
    CMD "get_entries", cmd_get_entries
    CMD "get_tree", cmd_get_tree
    CMD "get_available_models", cmd_models
    CMD "set_model", cmd_set_model
    CMD "cycle_model", cmd_cycle_model
    CMD "get_available_thinking_levels", cmd_levels
    CMD "set_thinking_level", cmd_set_level
    CMD "cycle_thinking_level", cmd_cycle_level
    CMD "get_last_assistant_text", cmd_last_text
    CMD "get_session_stats", cmd_stats
    CMD "set_session_name", cmd_name
    CMD "get_fork_messages", cmd_fork_messages
    CMD "get_commands", cmd_commands
    CMD "set_steering_mode", cmd_steering_mode
    CMD "set_follow_up_mode", cmd_follow_mode
    CMD "clear_queue", cmd_clear_queue
    CMD "set_auto_compaction", cmd_auto_compaction
    CMD "set_auto_retry", cmd_auto_retry
    CMD "new_session", cmd_new_session
    CMD "switch_session", cmd_switch_session
    CMD "fork", cmd_fork
    CMD "clone", cmd_clone
    CMD "compact", cmd_compact
    CMD "export_html", cmd_export
    CMD "list_subagents", cmd_agents
    CMD "abort_subagent", cmd_agents
    CMD "list_peers", cmd_agents
    CMD "send_bus_message", cmd_agents
    CMD "poll_bus_inbox", cmd_agents
    dq 0

; a command of the terminal -> the RPC command that does it
%macro INSTEAD 2
    [section .rodata.names]
%%a: db %1
%%b: db %2
%%c:
    __SECT__
    dq %%a, %%b - %%a, %%b, %%c - %%b
%endmacro
instead:
    INSTEAD "new", "new_session"
    INSTEAD "clear", "new_session"
    INSTEAD "compact", "compact"
    INSTEAD "model", "set_model"
    INSTEAD "thinking", "set_thinking_level"
    INSTEAD "name", "set_session_name"
    INSTEAD "session", "get_session_stats"
    INSTEAD "status", "get_session_stats"
    INSTEAD "export", "export_html"
    INSTEAD "copy", "get_last_assistant_text"
    INSTEAD "resume", "switch_session"
    INSTEAD "fork", "fork"
    INSTEAD "clone", "clone"
    INSTEAD "tree", "get_tree"
    dq 0

section .bss
alignb 8
r_in:       resb BUF_size           ; bytes read and not yet handled
r_line:     resb BUF_size           ; the line, repaired to UTF-8
r_arena:    resb ARENA_size         ; one command and its response
r_cmd:      resq 1
r_eof:      resq 1
r_compact:  resq 1                  ; the compact command waiting for its result
r_compact_arena: resb ARENA_size
r_prompt:   resq 1                  ; the prompt command waiting for its run to start
r_prompt_arena: resb ARENA_size
r_bash:     resb BASH_size * BASH_SLOTS
r_chunk:    resb 65536
r_exit:     resq 1
r_signal:   resq 1                  ; the signal that ends us, or 0
r_gone:     resq 1                  ; the client stopped reading after a signal
r_pending:  resb BUF_size           ; results of shell commands that ended during a run, as lines
r_held:     resb BUF_size           ; session changes that wait for the run to end, as lines

section .text

; ---- output ----

CLIENT_STALL equ 3000               ; milliseconds a client may read nothing after a signal

; send: write a line, unless a signal ends us and nobody reads any more.  in rdi = node
PRIV send
    push rbx
    mov rbx, rdi
    mov rax, [r_signal]
    test rax, rax
    jz .write
    cmp eax, 15                     ; as Pi: SIGTERM drops what was not written
    je .out
    cmp qword [r_gone], 0
    jne .out
    mov edi, 1
    mov esi, 4                      ; POLLOUT
    mov edx, CLIENT_STALL
    call sys_poll1
    test rax, rax
    jg .write
    mov qword [r_gone], 1
    jmp .out
.write:
    mov rdi, rbx
    call ag_line
.out:
    pop rbx
    ret

; respond_to: write the response of a command.
; in  rdi = command node, rsi = data node or 0, rdx, rcx = error text or 0
PRIV respond_to
    ENTER 16
    mov r12, rdi
    mov r13, rsi
    mov r14, rdx
    mov r15, rcx
    lea rdi, [a_evt]
    call json_new_obj
    mov rbx, rax
    lea rdi, [a_evt]
    KSTR rdi, rbx, "type", "response"
    xor r8d, r8d
    test r14, r14
    sete r8b
    lea rdi, [a_evt]
    mov rsi, rbx
    LSTR rdx, rcx, "success"
    call json_set_bool
    JGET r12, "id"
    test rax, rax
    jz .command
    mov rdi, rax
    call ag_clone
    lea rdi, [a_evt]
    JSETN rdi, rbx, "id", rax
.command:
    JGET r12, "type"
    test rax, rax
    jz .body
    mov rdi, rax
    call ag_clone
    lea rdi, [a_evt]
    JSETN rdi, rbx, "command", rax
.body:
    test r14, r14
    jz .data
    lea rdi, [a_evt]
    mov rsi, r14
    mov rdx, r15
    call arena_dup
    mov r14, rax
    lea rdi, [a_evt]
    JSETS rdi, rbx, "error", r14, r15
    jmp .send
.data:
    test r13, r13
    jz .send
    mov rdi, r13
    call ag_clone
    lea rdi, [a_evt]
    JSETN rdi, rbx, "data", rax
.send:
    mov rdi, rbx
    call send
    lea rdi, [a_evt]
    call arena_reset
    LEAVE

; history: success with data, for the commands whose answer names the command before the id.
; in  rdi = data node
PRIV history
    ENTER
    mov r12, rdi
    lea rdi, [a_evt]
    call json_new_obj
    mov rbx, rax
    lea rdi, [a_evt]
    KSTR rdi, rbx, "type", "response"
    lea rdi, [a_evt]
    JSETB rdi, rbx, "success", 1
%macro ECHO 1                       ; a member of the command, when it is there
    JGET [r_cmd], %1
    test rax, rax
    jz %%none
    mov rdi, rax
    call ag_clone
    lea rdi, [a_evt]
    JSETN rdi, rbx, %1, rax
%%none:
%endmacro
    JGET [r_cmd], "type"
    mov rdi, rax
    call ag_clone
    lea rdi, [a_evt]
    JSETN rdi, rbx, "command", rax
    ECHO "id"
    lea rdi, [a_evt]
    JSETN rdi, rbx, "data", r12     ; not copied: a tree may be very deep
    mov rdi, rbx
    call send
    lea rdi, [a_evt]
    call arena_reset
    LEAVE

; ok: success, with data (rdi = node or 0) for the current command
PRIV ok
    mov rsi, rdi
    mov rdi, [r_cmd]
    xor edx, edx
    xor ecx, ecx
    jmp respond_to

; fail: in rdi, rsi = error text
PRIV fail
    mov rdx, rdi
    mov rcx, rsi
    mov rdi, [r_cmd]
    xor esi, esi
    jmp respond_to

%macro FAIL 1+
    LSTR rdi, rsi, %1
    call fail
%endmacro

; fail_code: the words of an error code.  in rdi = negative code
PRIV fail_code
    sub rsp, 8
    cmp rdi, -E_NOTIMPL
    jne .words
    FAIL "This command is not implemented in the assembly build yet"
    add rsp, 8
    ret
.words:
    call err_text
    mov rdi, rax
    mov rsi, rdx
    call fail
    add rsp, 8
    ret

; reply_result: success without data when rax >= 0, else the error.  in rax
PRIV reply_result
    sub rsp, 8
    test rax, rax
    js .error
    xor edi, edi
    call ok
    add rsp, 8
    ret
.error:
    mov rdi, rax
    call fail_code
    add rsp, 8
    ret

; obj / put: a data object in r_arena
PRIV new_obj
    lea rdi, [r_arena]
    jmp json_new_obj

PRIV on_event                       ; rdi = context, rsi = event
    ENTER
    mov rbx, rsi
    JSTR rbx, "type"
    STREQ rax, rdx, "agent_settled"
    jz .send
    cmp qword [ag_failure + STR.ptr], 0
    je .bash
    call prompt_failure
.bash:
    call save_pending
.send:
    mov rdi, rbx
    call send
    LEAVE

section .rodata
failure_template: db '{"role":"assistant","content":[],"api":null,"provider":null,"model":null,'
    db '"usage":{"input":0,"output":0,"cacheRead":0,"cacheWrite":0,"totalTokens":0,'
    db '"cost":{"input":0,"output":0,"cacheRead":0,"cacheWrite":0,"total":0}},'
    db '"stopReason":"error","errorMessage":"","timestamp":0}'
failure_template_len equ $ - failure_template
section .text

; prompt_failure: an accepted prompt that then failed. Pi's clients read that from an
; assistant message; it is not stored.
PRIV prompt_failure
    ENTER 16
    lea rdi, [a_evt]
    lea rsi, [failure_template]
    mov edx, failure_template_len
    call json_parse
    mov r12, rax
%macro FROM_MODEL 2
    JGET [ag_model], %2
    test rax, rax
    jz %%none
    mov rdi, rax
    call ag_clone
    lea rdi, [a_evt]
    JSETN rdi, r12, %1, rax
%%none:
%endmacro
    FROM_MODEL "api", "api"
    FROM_MODEL "provider", "provider"
    FROM_MODEL "model", "id"
    lea rdi, [a_evt]
    JSETS rdi, r12, "errorMessage", [ag_failure + STR.ptr], [ag_failure + STR.len]
    call time_now_ms
    mov rbx, rax
    lea rdi, [a_evt]
    JSETI rdi, r12, "timestamp", rbx
    EVENT "message_start"
    mov r13, rax
    mov rdi, r12
    call ag_clone
    lea rdi, [a_evt]
    JSETN rdi, r13, "message", rax
    mov rdi, r13
    call send
    EVENT "message_end"
    mov r13, rax
    lea rdi, [a_evt]
    JSETN rdi, r13, "message", r12
    mov rdi, r13
    call send
    ERRLN "%s", qword [ag_failure + STR.ptr], qword [ag_failure + STR.len]
    LEAVE

; save_pending: record the shell commands that ended during the run: the results of its tool
; calls had to follow the calls.
PRIV save_pending
    ENTER 24
    lea rdi, [arena_tmp]
    call arena_mark
    mov [L(0)], rax
    mov [L(8)], rdx
    xor ebx, ebx                    ; bytes done
.next:
    mov r12, [r_pending + BUF.ptr]
    add r12, rbx
    mov r13, [r_pending + BUF.len]
    sub r13, rbx
    jz .out
    mov rdi, r12
    mov rsi, r13
    mov dl, 10
    call str_find_byte
    mov r13, rax
    lea rbx, [rbx + rax + 1]
    lea rdi, [arena_tmp]
    mov rsi, r12
    mov rdx, r13
    call json_parse
    mov rdi, rax
    call sess_append_message
    test rax, rax
    jns .next
    mov rdi, rax
    call err_text
    ERRLN "Could not save bash result: %s", rax, rdx
    jmp .next
.out:
    mov qword [r_pending + BUF.len], 0
    lea rdi, [arena_tmp]
    mov rsi, [L(0)]
    mov rdx, [L(8)]
    call arena_release
    LEAVE

; ---- commands ----
; Each is called with rdi = command object and r_cmd set to it.

PRIV cmd_get_state
    sub rsp, 8
    lea rdi, [r_arena]
    call agent_state
    mov rdi, rax
    call ok
    add rsp, 8
    ret

; input: check message and images.  in rdi = command
; out rax, rdx = text, rcx = images array or 0; rax = 0 after answering with the error
PRIV input
    ENTER
    mov r12, rdi
    JGET r12, "images"
    mov r13, rax
    test rax, rax
    jz .message
    cmp byte [rax + JN.type], JT_NULL
    je .none
    cmp byte [rax + JN.type], JT_ARR
    je .message
    FAIL "Expected images to be an array"
    jmp .bad
.none:
    xor r13d, r13d
.message:
    JSTR r12, "message"
    test rax, rax
    jz .no_message
    mov r14, rax
    mov r15, rdx
    mov rdi, r13
    call json_first
    mov rbx, rax
.image:
    test rbx, rbx
    jz .fine
    JSTR rbx, "mimeType"
    test rax, rax
    jz .no_mime
    JSTR rbx, "data"
    test rax, rax
    jz .no_data
    lea rdi, [r_arena]
    KSTR rdi, rbx, "type", "image"
    mov rbx, [rbx + JN.next]
    jmp .image
.fine:
    ; the model would only guess at what a command of the terminal does
    mov rdi, r14
    mov rsi, r15
    call ag_terminal_only
    test rax, rax
    jz .ok
    mov r12, rax
    mov r13, rdx
    mov qword [r_line + BUF.len], 0
    lea rbx, [r_line]
    BFMT rbx, "/%s works only in the interactive terminal", r12, r13
    ; the command that does the same here, when there is one
    lea r14, [instead]
.instead:
    cmp qword [r14], 0
    je .said
    mov rdi, r12
    mov rsi, r13
    mov rdx, [r14]
    mov rcx, [r14 + 8]
    call str_eq
    test eax, eax
    jnz .suggest
    add r14, 32
    jmp .instead
.suggest:
    BFMT rbx, "; send the %s command instead", qword [r14 + 16], qword [r14 + 24]
.said:
    mov rdi, [r_line + BUF.ptr]
    mov rsi, [r_line + BUF.len]
    call fail
    jmp .bad
.ok:
    mov rax, r14
    mov rdx, r15
    mov rcx, r13
    LEAVE
.no_message:
    FAIL "Expected message text"
    jmp .bad
.no_mime:
    FAIL "Missing image MIME type"
    jmp .bad
.no_data:
    FAIL "Missing image data"
.bad:
    xor eax, eax
    LEAVE

; disposition: answer {disposition: rdi, rsi}
PRIV disposition
    ENTER
    mov r12, rdi
    mov r13, rsi
    call new_obj
    mov r14, rax
    lea rdi, [r_arena]
    JSETS rdi, r14, "disposition", r12, r13
    mov rdi, r14
    call ok
    LEAVE

; prompt_started: the run of the prompt begins: {disposition: "started"}
PRIV prompt_started
    ENTER
    call new_obj
    mov r14, rax
    lea rdi, [r_arena]
    LSTR r8, r9, "started"
    JSETS rdi, r14, "disposition", r8, r9
    mov rdi, [r_prompt]
    mov rsi, r14
    xor edx, edx
    xor ecx, ecx
    call respond_to
    LEAVE

; queue_input: in rdi = queue, rsi = command
PRIV queue_input
    ENTER
    mov r12, rdi
    mov rdi, rsi
    call input
    test rax, rax
    jz .out
    mov rdi, r12
    mov rsi, rax
    call ag_enqueue
    LSTR rdi, rsi, "queued"
    call disposition
.out:
    LEAVE

PRIV cmd_steer
    mov rsi, rdi
    lea rdi, [ag_steer]
    jmp queue_input
PRIV cmd_follow_up
    mov rsi, rdi
    lea rdi, [ag_follow]
    jmp queue_input

PRIV cmd_prompt
    ENTER
    mov r12, rdi
    cmp qword [ag_busyq], 0
    je .start
    JSTR r12, "streamingBehavior"
    mov r13, rax
    mov r14, rdx
    lea r15, [ag_steer]
    STREQ r13, r14, "steer"
    jnz .queue
    lea r15, [ag_follow]
    STREQ r13, r14, "followUp"
    jnz .queue
    mov rdi, r12
    call input
    test rax, rax
    jz .out
    FAIL "Agent is already processing. Specify streamingBehavior ('steer' or 'followUp') to queue the message."
    jmp .out
.queue:
    mov rdi, r15
    mov rsi, r12
    call queue_input
    jmp .out
.start:
    call ctx_busy
    test eax, eax
    jz .free
    FAIL "Cannot submit a prompt while compaction is in progress. Wait for compaction to finish and retry."
    jmp .out
.free:
    mov rdi, r12
    call input
    test rax, rax
    jz .out
    mov rdi, rax
    mov rsi, rdx
    mov rdx, rcx
    ; the answer waits until a compaction that goes first is over
    mov r13, rax
    mov r14, rsi
    mov r15, rdx
    lea rdi, [r_prompt_arena]
    call arena_reset
    lea rdi, [r_prompt_arena]
    mov rsi, r12
    call json_clone
    mov [r_prompt], rax
    lea rax, [prompt_started]
    mov [ag_on_start], rax
    mov rdi, r13
    mov rsi, r14
    mov rdx, r15
    call agent_prompt
    test rax, rax
    jns .out
    mov qword [ag_on_start], 0
    jmp .error
.error:
    mov rdi, rax
    call fail_code
.out:
    LEAVE

PRIV cmd_abort
    sub rsp, 8
    call agent_abort
    xor edi, edi
    call ok
    add rsp, 8
    ret

PRIV cmd_abort_retry
    sub rsp, 8
    call ag_retrying
    test eax, eax
    jz .answer
    call agent_abort
.answer:
    xor edi, edi
    call ok
    add rsp, 8
    ret

PRIV cmd_levels
    ENTER
    call new_obj
    mov r12, rax
    lea rdi, [r_arena]
    call agent_model
    mov rsi, rax
    lea rdi, [r_arena]
    call ag_levels
    lea rdi, [r_arena]
    JSETN rdi, r12, "levels", rax
    mov rdi, r12
    call ok
    LEAVE

PRIV cmd_set_level
    ENTER
    mov r12, rdi
    JSTR r12, "level"
    test rax, rax
    jnz .set
    LSTR rax, rdx, ""
.set:
    mov rdi, rax
    mov rsi, rdx
    call agent_set_thinking
    call reply_result
    LEAVE

PRIV cmd_cycle_level
    ENTER
    call agent_model
    mov r12, rax
    JGET r12, "reasoning"
    mov rdi, rax
    xor esi, esi
    call json_bool
    test eax, eax
    jz .none
    lea rdi, [r_arena]
    mov rsi, r12
    call ag_levels
    mov r12, rax
    call agent_thinking
    mov r13, rax
    mov r14, rdx
    mov rbx, [r12 + JN.ptr]
    test rbx, rbx
    jz .none
.find:
    test rbx, rbx
    jz .first
    mov rdi, rbx
    mov rsi, r13
    mov rdx, r14
    call json_is
    test eax, eax
    jnz .after
    mov rbx, [rbx + JN.next]
    jmp .find
.after:
    mov rbx, [rbx + JN.next]
    test rbx, rbx
    jnz .take
.first:
    mov rbx, [r12 + JN.ptr]
.take:
    mov rdi, rbx
    call json_str
    mov rdi, rax
    mov rsi, rdx
    call agent_set_thinking
    test rax, rax
    js .failed
    call new_obj
    mov r12, rax
    call agent_thinking
    mov r13, rax
    mov r14, rdx
    lea rdi, [r_arena]
    JSETS rdi, r12, "level", r13, r14
    mov rdi, r12
    call ok
    LEAVE
.failed:
    mov rdi, rax
    call fail_code
    LEAVE
.none:
    lea rdi, [r_arena]
    call json_new_null
    mov rdi, rax
    call ok
    LEAVE

; models: the usable models.  out rax = array node, or 0 after answering with the error
PRIV models
    sub rsp, 8
    lea rdi, [r_arena]
    mov esi, 1
    call cfg_models
    test rax, rax
    jg .out
    mov rdi, rax
    call fail_code
    xor eax, eax
.out:
    add rsp, 8
    ret

PRIV cmd_models
    ENTER
    call models
    test rax, rax
    jz .out
    mov r12, rax
    call new_obj
    mov r13, rax
    lea rdi, [r_arena]
    JSETN rdi, r13, "models", r12
    mov rdi, r13
    call ok
.out:
    LEAVE

; same_model: in rdi = model node, rsi = id node, rdx = provider node     out eax
PRIV same_model
    ENTER
    mov r12, rdi
    mov r13, rsi
    mov r14, rdx
    JGET r12, "id"
    mov rdi, rax
    mov rsi, r13
    call json_eq
    test eax, eax
    jz .out
    JGET r12, "provider"
    mov rdi, rax
    mov rsi, r14
    call json_eq
.out:
    LEAVE

PRIV cmd_set_model
    ENTER 32
    mov r12, rdi
    call models
    test rax, rax
    jz .out
    mov r13, rax
    JGET r12, "modelId"
    mov r14, rax
    JGET r12, "provider"
    mov r15, rax
    mov rbx, [r13 + JN.ptr]
.next:
    test rbx, rbx
    jz .missing
    test r14, r14
    jz .missing
    test r15, r15
    jz .missing
    mov rdi, rbx
    mov rsi, r14
    mov rdx, r15
    call same_model
    test eax, eax
    jnz .found
    mov rbx, [rbx + JN.next]
    jmp .next
.found:
    mov rdi, rbx
    call agent_set_model
    test rax, rax
    js .failed
    call agent_model
    mov rdi, rax
    call ok
    jmp .out
.failed:
    mov rdi, rax
    call fail_code
    jmp .out
.missing:
    mov qword [r_line + BUF.len], 0
    lea rbx, [r_line]
    BFMT rbx, "Model not found: "
    mov rdi, r15
    call field_text
    mov rdi, rbx
    mov esi, '/'
    call buf_byte
    mov rdi, r14
    call field_text
    mov rdi, [r_line + BUF.ptr]
    mov rsi, [r_line + BUF.len]
    call fail
.out:
    LEAVE

; field_text: a value as Rust's js_field prints it, appended to r_line.  in rdi = node
PRIV field_text
    ENTER
    mov r12, rdi
    test rdi, rdi
    jz .undefined
    call json_str
    test rax, rax
    jz .other
    lea rdi, [r_line]
    mov rsi, rax
    call buf_append
    LEAVE
.other:
    lea rdi, [r_line]
    mov rsi, r12
    call json_write
    LEAVE
.undefined:
    lea rdi, [r_line]
    LSTR rsi, rdx, "undefined"
    call buf_append
    LEAVE

PRIV cmd_cycle_model
    ENTER
    call models
    test rax, rax
    jz .out
    mov r12, rax
    cmp qword [r12 + JN.len], 2
    jb .none
    call agent_model
    mov r13, rax
    JGET r13, "id"
    mov r14, rax
    JGET r13, "provider"
    mov r15, rax
    mov rbx, [r12 + JN.ptr]
.find:
    test rbx, rbx
    jz .first
    mov rdi, rbx
    mov rsi, r14
    mov rdx, r15
    call same_model
    test eax, eax
    jnz .after
    mov rbx, [rbx + JN.next]
    jmp .find
.after:
    mov rbx, [rbx + JN.next]
    test rbx, rbx
    jnz .take
.first:
    mov rbx, [r12 + JN.ptr]
.take:
    mov rdi, rbx
    call agent_set_model
    test rax, rax
    js .failed
    call new_obj
    mov r12, rax
    lea rdi, [r_arena]
    mov rsi, [ag_model]
    call json_clone
    lea rdi, [r_arena]
    JSETN rdi, r12, "model", rax
    call agent_thinking
    mov r13, rax
    mov r14, rdx
    lea rdi, [r_arena]
    JSETS rdi, r12, "thinkingLevel", r13, r14
    lea rdi, [r_arena]
    JSETB rdi, r12, "isScoped", 0
    mov rdi, r12
    call ok
    jmp .out
.failed:
    mov rdi, rax
    call fail_code
    jmp .out
.none:
    lea rdi, [r_arena]
    call json_new_null
    mov rdi, rax
    call ok
.out:
    LEAVE

; last_assistant_text of rpc.rs: the text blocks of the last reply, joined and trimmed
PRIV cmd_last_text
    ENTER 48
    lea rdi, [r_arena]
    call ag_context
    mov rdi, rax
    call json_first
    mov rbx, rax
    xor r12d, r12d
.message:
    test rbx, rbx
    jz .found
    JSTR rbx, "role"
    STREQ rax, rdx, "assistant"
    jz .skip
    JSTR rbx, "stopReason"
    STREQ rax, rdx, "aborted"
    jz .take
    JGET rbx, "content"
    mov rdi, rax
    call json_len
    test rax, rax
    jz .skip
.take:
    mov r12, rbx
.skip:
    mov rbx, [rbx + JN.next]
    jmp .message
.found:
    mov qword [r_line + BUF.len], 0
    JGET r12, "content"
    mov rdi, rax
    call json_first
    mov rbx, rax
.block:
    test rbx, rbx
    jz .built
    JSTR rbx, "type"
    STREQ rax, rdx, "text"
    jz .block_next
    JSTR rbx, "text"
    test rax, rax
    jz .block_next
    lea rdi, [r_line]
    mov rsi, rax
    call buf_append
.block_next:
    mov rbx, [rbx + JN.next]
    jmp .block
.built:
    call new_obj
    mov r12, rax
    mov rdi, [r_line + BUF.ptr]
    mov rsi, [r_line + BUF.len]
    test rsi, rsi
    jz .send
    call str_trim_js
    test rdx, rdx
    jz .send
    mov r13, rax
    mov r14, rdx
    lea rdi, [r_arena]
    JSETS rdi, r12, "text", r13, r14
.send:
    mov rdi, r12
    call ok
    LEAVE

PRIV cmd_stats
    sub rsp, 8
    lea rdi, [r_arena]
    call sess_stats
    test rax, rax
    jg .ok
    mov rdi, rax
    call fail_code
    add rsp, 8
    ret
.ok:
    mov rdi, rax
    call ok
    add rsp, 8
    ret

; session_name_changed event, then the response
PRIV cmd_name
    ENTER
    mov r12, rdi
    JSTR r12, "name"
    test rax, rax
    jz .empty
    mov rdi, rax
    mov rsi, rdx
    call str_trim_js
    test rdx, rdx
    jz .empty
    ; line breaks become one space
    mov r13, rax
    mov r14, rdx
    mov qword [r_line + BUF.len], 0
    xor ebx, ebx
    xor r15d, r15d
.byte:
    cmp rbx, r14
    jae .set
    movzx esi, byte [r13 + rbx]
    inc rbx
    cmp esi, 10
    je .break
    cmp esi, 13
    je .break
    xor r15d, r15d
    lea rdi, [r_line]
    call buf_byte
    jmp .byte
.break:
    test r15d, r15d
    jnz .byte
    mov r15d, 1
    lea rdi, [r_line]
    mov esi, ' '
    call buf_byte
    jmp .byte
.set:
    lea rdi, [r_arena]
    lea rsi, [r_line]
    call buf_dup
    mov r13, rax
    mov r14, rdx
    mov rdi, rax
    mov rsi, rdx
    call sess_set_name
    test rax, rax
    js .error
    EVENT "session_info_changed"
    mov r12, rax
    lea rdi, [a_evt]
    JSETS rdi, r12, "name", r13, r14
    mov rdi, r12
    call ag_emit
    xor edi, edi
    call ok
    LEAVE
.error:
    mov rdi, rax
    call fail_code
    LEAVE
.empty:
    FAIL "Session name cannot be empty"
    LEAVE

; user_text: the text of a user message appended to r_line.  in rdi = message
PRIV user_text
    ENTER
    mov qword [r_line + BUF.len], 0
    JGET rdi, "content"
    mov r12, rax
    mov rdi, rax
    call json_str
    test rax, rax
    jz .blocks
    lea rdi, [r_line]
    mov rsi, rax
    call buf_append
    LEAVE
.blocks:
    mov rdi, r12
    call json_first
    mov rbx, rax
.next:
    test rbx, rbx
    jz .out
    JSTR rbx, "type"
    STREQ rax, rdx, "text"
    jz .skip
    JSTR rbx, "text"
    test rax, rax
    jz .skip
    lea rdi, [r_line]
    mov rsi, rax
    call buf_append
.skip:
    mov rbx, [rbx + JN.next]
    jmp .next
.out:
    LEAVE

PRIV cmd_fork_messages
    ENTER 16
    lea rdi, [r_arena]
    call json_new_arr
    mov r12, rax
    call sess_entries
    test rax, rax
    jle .send
    mov rbx, [rax + JN.ptr]
.next:
    test rbx, rbx
    jz .send
    JSTR rbx, "type"
    STREQ rax, rdx, "message"
    jz .skip
    JGET rbx, "message"
    mov r13, rax
    JSTR r13, "role"
    STREQ rax, rdx, "user"
    jz .skip
    mov rdi, r13
    call user_text
    cmp qword [r_line + BUF.len], 0
    je .skip
    JSTR rbx, "id"
    test rax, rax
    jz .skip
    mov r14, rax
    mov r15, rdx
    call new_obj
    mov r13, rax
    mov rdi, r12
    mov rsi, rax
    call json_push
    lea rdi, [r_arena]
    JSETS rdi, r13, "entryId", r14, r15
    lea rdi, [r_arena]
    lea rsi, [r_line]
    call buf_dup
    mov r14, rax
    mov r15, rdx
    lea rdi, [r_arena]
    JSETS rdi, r13, "text", r14, r15
.skip:
    mov rbx, [rbx + JN.next]
    jmp .next
.send:
    call new_obj
    mov r13, rax
    lea rdi, [r_arena]
    JSETN rdi, r13, "messages", r12
    mov rdi, r13
    call ok
    LEAVE

PRIV cmd_get_messages
    ENTER
    lea rdi, [r_arena]
    call ag_context
    mov r12, rax
    call new_obj
    mov r13, rax
    lea rdi, [r_arena]
    JSETN rdi, r13, "messages", r12
    mov rdi, r13
    call history
    LEAVE

; leaf_node: the id of the last entry of the current branch, or null.  out rax = node
PRIV leaf_node
    ENTER
    lea rdi, [r_arena]
    call sess_branch
    test rax, rax
    jle .null
    mov rbx, [rax + JN.tail]
    test rbx, rbx
    jz .null
    JGET rbx, "id"
    test rax, rax
    jz .null
    lea rdi, [r_arena]
    mov rsi, rax
    call json_clone
    LEAVE
.null:
    lea rdi, [r_arena]
    call json_new_null
    LEAVE

PRIV cmd_get_entries
    ENTER 16
    mov r12, rdi
    lea rdi, [r_arena]
    call json_new_arr
    mov r13, rax                    ; entries
    mov qword [L(0)], 1             ; taking
    JGET r12, "since"
    mov r14, rax
    test rax, rax
    jz .walk
    mov qword [L(0)], 0
.walk:
    call sess_entries
    test rax, rax
    jle .done
    mov rbx, [rax + JN.ptr]
.next:
    test rbx, rbx
    jz .done
    cmp qword [L(0)], 0
    je .match
    lea rdi, [r_arena]
    mov rsi, rbx
    call json_clone
    mov rdi, r13
    mov rsi, rax
    call json_push
    jmp .step
.match:
    JGET rbx, "id"
    mov rdi, rax
    mov rsi, r14
    call json_eq
    test eax, eax
    jz .step
    mov qword [L(0)], 1
.step:
    mov rbx, [rbx + JN.next]
    jmp .next
.done:
    cmp qword [L(0)], 0
    je .missing
    call new_obj
    mov r15, rax
    call leaf_node
    lea rdi, [r_arena]
    JSETN rdi, r15, "leafId", rax
    lea rdi, [r_arena]
    JSETN rdi, r15, "entries", r13
    mov rdi, r15
    call history
    LEAVE
.missing:
    mov qword [r_line + BUF.len], 0
    lea rbx, [r_line]
    BFMT rbx, "Entry not found: "
    mov rdi, r14
    call field_text
    mov rdi, [r_line + BUF.ptr]
    mov rsi, [r_line + BUF.len]
    call fail
    LEAVE

PRIV cmd_get_tree
    ENTER
    call new_obj
    mov r14, rax
    call leaf_node
    lea rdi, [r_arena]
    JSETN rdi, r14, "leafId", rax
    lea rdi, [r_arena]
    call sess_tree
    lea rdi, [r_arena]
    JSETN rdi, r14, "tree", rax
    mov rdi, r14
    call history
    LEAVE

; commands of prompt templates and skills
PRIV cmd_commands
    ENTER
    lea rdi, [r_arena]
    call json_new_arr
    mov r12, rax
    lea rdi, [r_arena]
    mov rsi, [ag_args]
    call pkg_prompts
    test rax, rax
    jle .skills
    LSTR r14, r15, "prompt"
    call .add
.skills:
    lea rdi, [r_arena]
    mov rsi, [ag_args]
    call pkg_skills
    test rax, rax
    jle .send
    LSTR r14, r15, "skill"
    call .add
.send:
    call new_obj
    mov r13, rax
    lea rdi, [r_arena]
    JSETN rdi, r13, "commands", r12
    mov rdi, r13
    call ok
    LEAVE
.add:                               ; rax = array, r14, r15 = source
    sub rsp, 8
    mov rbx, [rax + JN.ptr]
.row:
    test rbx, rbx
    jz .added
    mov r13, [rbx + JN.next]
    mov qword [rbx + JN.next], 0
    lea rdi, [r_arena]
    JSETS rdi, rbx, "source", r14, r15
    mov rdi, r12
    mov rsi, rbx
    call json_push
    mov rbx, r13
    jmp .row
.added:
    add rsp, 8
    ret

; queue_mode: in rdi = command, rsi = flag byte, rdx, rcx = settings key
PRIV queue_mode
    ENTER 16
    mov r12, rdi
    mov r13, rsi
    mov r14, rdx
    mov r15, rcx
    JSTR r12, "mode"
    mov rbx, rax
    mov [L(0)], rdx
    STREQ rbx, [L(0)], "all"
    jnz .all
    STREQ rbx, [L(0)], "one-at-a-time"
    jnz .one
    FAIL "Invalid queue mode"
    LEAVE
.all:
    mov ebx, 1
    jmp .save
.one:
    xor ebx, ebx
.save:
    JGET r12, "mode"
    mov rdx, rax
    mov rdi, r14
    mov rsi, r15
    call cfg_save
    test rax, rax
    js .answer
    mov [r13], bl
.answer:
    call reply_result
    LEAVE

PRIV cmd_steering_mode
    lea rsi, [ag_all_steer]
    LSTR rdx, rcx, "steeringMode"
    jmp queue_mode
PRIV cmd_follow_mode
    lea rsi, [ag_all_follow]
    LSTR rdx, rcx, "followUpMode"
    jmp queue_mode

PRIV cmd_clear_queue
    ENTER
    call new_obj
    mov r12, rax
    mov rbx, [ag_steer]
    LSTR r13, r14, "steering"
    call .texts
    mov rbx, [ag_follow]
    LSTR r13, r14, "followUp"
    call .texts
    call ag_queue_clear
    call ag_queue_event
    mov rdi, r12
    call ok
    LEAVE
.texts:                             ; rbx = queue, r13, r14 = key
    sub rsp, 8
    lea rdi, [r_arena]
    call json_new_arr
    mov r15, rax
    mov rdi, rbx
    call json_first
    mov rbx, rax
.row:
    test rbx, rbx
    jz .put
    JSTR rbx, "text"
    lea rdi, [r_arena]
    mov rsi, rax
    call json_new_str_copy
    mov rdi, r15
    mov rsi, rax
    call json_push
    mov rbx, [rbx + JN.next]
    jmp .row
.put:
    lea rdi, [r_arena]
    mov rsi, r12
    mov rdx, r13
    mov rcx, r14
    mov r8, r15
    call json_set
    add rsp, 8
    ret

; enabled: set_auto_compaction / set_auto_retry.
; in  rdi = command, rsi = flag byte, rdx, rcx = settings key
PRIV enabled
    ENTER 16
    mov r12, rdi
    mov r13, rsi
    mov r14, rdx
    mov r15, rcx
    JGET r12, "enabled"
    test rax, rax
    jz .bad
    cmp byte [rax + JN.type], JT_BOOL
    jne .bad
    movzx ebx, byte [rax + JN.flag]
    mov rdi, [ag_settings]
    mov rsi, r14
    mov rdx, r15
    call json_get
    test rax, rax
    jz .fresh
    cmp byte [rax + JN.type], JT_OBJ
    jne .fresh
    lea rdi, [r_arena]
    mov rsi, rax
    call json_clone
    jmp .have
.fresh:
    call new_obj
.have:
    mov r12, rax
    lea rdi, [r_arena]
    JSETB rdi, r12, "enabled", rbx
    mov rdi, r14
    mov rsi, r15
    mov rdx, r12
    call cfg_save
    test rax, rax
    js .answer
    mov [r13], bl
.answer:
    call reply_result
    LEAVE
.bad:
    FAIL "Expected enabled to be a boolean"
    LEAVE

PRIV cmd_auto_compaction
    lea rsi, [ag_auto_compact]
    LSTR rdx, rcx, "compaction"
    jmp enabled
PRIV cmd_auto_retry
    lea rsi, [ag_auto_retry]
    LSTR rdx, rcx, "retry"
    jmp enabled

; ---- session changes ----

; after_run: a session change stops the run and the shell commands and is carried out once
; their results are recorded.
PRIV after_run
    sub rsp, 8
    call kill_bash
    call hold_command
    add rsp, 8
    ret

; hold_command: stop the run and keep the current command until it has ended
PRIV hold_command
    sub rsp, 8
    lea rdi, [r_held]
    mov rsi, [r_cmd]
    call json_write
    lea rdi, [r_held]
    mov esi, 10
    call buf_byte
    call agent_abort
    add rsp, 8
    ret

%macro IDLE_ONLY 0
    call any_bash
    or rax, [ag_busyq]
    jz %%idle
    call after_run
    LEAVE
%%idle:
%endmacro

; switched: answer {cancelled: false} after a session change.  in rax = its result
PRIV switched
    ENTER
    test rax, rax
    js .error
    call agent_session_changed
    call new_obj
    mov r12, rax
    lea rdi, [r_arena]
    JSETB rdi, r12, "cancelled", 0
    mov rdi, r12
    call ok
    LEAVE
.error:
    mov rdi, rax
    call fail_code
    LEAVE

PRIV cmd_new_session
    ENTER
    IDLE_ONLY
    xor edi, edi
    xor esi, esi
    JSTR [r_cmd], "parentSession"
    mov rdi, rax
    mov rsi, rdx
    call sess_new
    call switched
    LEAVE

PRIV cmd_switch_session
    ENTER
    mov r12, rdi
    IDLE_ONLY
    JSTR r12, "sessionPath"
    test rax, rax
    jz .missing
    mov rdi, rax
    mov rsi, rdx
    call sess_switch
    call switched
    LEAVE
.missing:
    FAIL "Expected sessionPath"
    LEAVE

PRIV cmd_fork
    ENTER 32
    mov r12, rdi
    JSTR r12, "entryId"
    test rax, rax
    jz .bad
    mov r13, rax
    mov r14, rdx
    JGET r12, "position"
    mov rdi, rax
    call json_str
    test rax, rax
    jz .before
    mov rbx, rax
    mov [L(0)], rdx
    STREQ rbx, [L(0)], "at"
    jnz .at
    STREQ rbx, [L(0)], "before"
    jz .position
.before:
    ; the text of the forked message goes back to the client
    call sess_entries
    test rax, rax
    jle .bad
    mov rbx, [rax + JN.ptr]
.find:
    test rbx, rbx
    jz .bad
    JGET rbx, "id"
    mov rdi, rax
    mov rsi, r13
    mov rdx, r14
    call json_is
    test eax, eax
    jnz .found
    mov rbx, [rbx + JN.next]
    jmp .find
.found:
    JGET rbx, "message"
    mov r15, rax
    JSTR r15, "role"
    STREQ rax, rdx, "user"
    jz .bad
    IDLE_ONLY
    mov rdi, r15
    call user_text
    lea rdi, [r_arena]
    lea rsi, [r_line]
    call buf_dup
    mov r15, rax
    mov rbx, rdx
    mov rdi, r13
    mov rsi, r14
    call sess_fork
    test rax, rax
    js .error
    call agent_session_changed
    call new_obj
    mov r12, rax
    lea rdi, [r_arena]
    JSETB rdi, r12, "cancelled", 0
    lea rdi, [r_arena]
    JSETS rdi, r12, "text", r15, rbx
    mov rdi, r12
    call ok
    LEAVE
.error:
    mov rdi, rax
    call fail_code
    LEAVE
.at:                                ; a copy that ends with the entry
    IDLE_ONLY
    call sess_leaf
    lea rdi, [r_arena]
    mov rsi, rax
    call json_clone                 ; null when there is none
    mov r15, rax
    mov rdi, r13
    mov rsi, r14
    call sess_navigate
    test rax, rax
    js .no_entry
    call sess_clone
    mov rbx, rax
    test rax, rax
    jns .copied
    mov rdi, r15                    ; the session stays as it was
    call json_str
    mov rdi, rax
    mov rsi, rdx
    call sess_navigate
.copied:
    mov rax, rbx
    call switched
    LEAVE
.no_entry:
    mov qword [r_line + BUF.len], 0
    lea rbx, [r_line]
    BFMT rbx, "Entry %s not found", r13, r14
    mov rdi, [r_line + BUF.ptr]
    mov rsi, [r_line + BUF.len]
    call fail
    LEAVE
.position:
    FAIL 'fork position must be "before" or "at"'
    LEAVE
.bad:
    FAIL "Invalid entry ID for forking"
    LEAVE

PRIV cmd_clone
    ENTER
    IDLE_ONLY
    call sess_clone
    call switched
    LEAVE

PRIV compact_done                   ; rdi = context, rsi = result node or 0
    ENTER
    mov r12, rsi
    mov r13, [r_compact]
    mov qword [r_compact], 0
    test r13, r13
    jz .out
    test r12, r12
    jz .failed
    mov rdi, r13
    mov rsi, r12
    xor edx, edx
    xor ecx, ecx
    call respond_to
    LEAVE
.failed:
    mov rdi, r13
    xor esi, esi
    call ctx_error
    mov rcx, rdx
    mov rdx, rax
    test rcx, rcx
    jnz .why
    LSTR rdx, rcx, "Compaction failed"
.why:
    mov rdi, r13
    xor esi, esi
    call respond_to
.out:
    LEAVE

PRIV cmd_compact
    ENTER
    mov r12, rdi
    cmp qword [ag_busyq], 0
    je .idle
    call hold_command
    LEAVE
.idle:
    lea rdi, [r_compact_arena]
    call arena_reset
    lea rdi, [r_compact_arena]
    mov rsi, r12
    call json_clone
    mov [r_compact], rax
    JSTR r12, "customInstructions"
    mov rdi, rax
    mov rsi, rdx
    lea rdx, [compact_done]
    xor ecx, ecx
    call ctx_compact
    test rax, rax
    jns .out
    mov qword [r_compact], 0
    mov rdi, rax
    call fail_code
.out:
    LEAVE

PRIV cmd_export
    ENTER
    JSTR rdi, "outputPath"
    mov rcx, rdx
    mov rdx, rax
    xor edi, edi
    xor esi, esi
    call hist_export
    test rax, rax
    jle .error
    mov r12, rax
    mov r13, rdx
    call new_obj
    mov r14, rax
    lea rdi, [r_arena]
    JSETS rdi, r14, "path", r12, r13
    mov rdi, r14
    call ok
    LEAVE
.error:
    mov rdi, rax
    call fail_code
    LEAVE

PRIV cmd_agents
    ENTER
    mov rsi, rdi
    lea rdi, [r_arena]
    call agents_rpc
    test rax, rax
    jle .error
    mov rdi, rax
    call ok
    LEAVE
.error:
    mov rdi, rax
    call fail_code
    LEAVE

; ---- bash ----

; bash_data: the response data of an ended command.  in rdi = BASH*   out rax = node
PRIV bash_data
    ENTER 80
    mov r12, rdi
    mov r13, [r12 + BASH.out + BUF.ptr]
    mov r14, [r12 + BASH.out + BUF.len]
    xor r15d, r15d                  ; truncated
    mov qword [L(0)], 0             ; path of the full output
    cmp r14, BASH_TAIL
    jbe .text
    mov r15d, 1
    ; the whole output goes to a private file, the tail to the client
    lea rdi, [r_arena]
    LSTR rsi, rdx, "typo-bash-"
    mov rcx, r13
    mov r8, r14
    call file_temp
    test rax, rax
    js .tail
    mov [L(0)], rdx
    mov edi, eax
    call sys_close
.tail:
    mov rax, r14
    sub rax, BASH_TAIL
    add r13, rax
    mov r14, BASH_TAIL
.boundary:
    test r14, r14
    jz .text
    movzx eax, byte [r13]
    and eax, 0xc0
    cmp eax, 0x80
    jne .text
    inc r13
    dec r14
    jmp .boundary
.text:
    mov qword [r_line + BUF.len], 0
    lea rdi, [r_line]
    mov rsi, r13
    mov rdx, r14
    call utf8_lossy
    call new_obj
    mov rbx, rax
    lea rdi, [r_arena]
    lea rsi, [r_line]
    call buf_dup
    mov r13, rax
    mov r14, rdx
    lea rdi, [r_arena]
    JSETS rdi, rbx, "output", r13, r14
    lea rdi, [r_arena]
    JSETB rdi, rbx, "truncated", r15
    lea rdi, [r_arena]
    JSETB rdi, rbx, "cancelled", [r12 + BASH.cancel]
    cmp qword [r12 + BASH.cancel], 0
    jne .path
    mov edi, [r12 + BASH.status]
    call proc_exit_code
    mov r13d, eax
    lea rdi, [r_arena]
    JSETI rdi, rbx, "exitCode", r13
.path:
    cmp qword [L(0)], 0
    je .out
    mov rdi, [L(0)]
    call str_len
    mov r14, rax
    lea rdi, [r_arena]
    JSETS rdi, rbx, "fullOutputPath", [L(0)], r14
.out:
    mov rax, rbx
    LEAVE

; bash_finish: when a command has ended and its output is read: record and answer.
; in  rdi = BASH*
PRIV bash_finish
    ENTER 16
    mov r12, rdi
    cmp qword [r12 + BASH.used], 0
    je .out
    cmp qword [r12 + BASH.exited], 0
    je .out
    cmp qword [r12 + BASH.fd], -1
    jne .out
    call bash_data
    mov r13, rax
    ; the message of the transcript: role, command, timestamp, then the data
    call new_obj
    mov r14, rax
    lea rdi, [r_arena]
    KSTR rdi, r14, "role", "bashExecution"
    JSTR [r12 + BASH.cmd], "command"
    mov r15, rax
    mov rbx, rdx
    lea rdi, [r_arena]
    JSETS rdi, r14, "command", r15, rbx
    call time_now_ms
    mov r15, rax
    lea rdi, [r_arena]
    JSETI rdi, r14, "timestamp", r15
    %macro COPY 1
        JGET r13, %1
        test rax, rax
        jz %%skip
        lea rdi, [r_arena]
        mov rsi, rax
        call json_clone
        lea rdi, [r_arena]
        JSETN rdi, r14, %1, rax
    %%skip:
    %endmacro
    COPY "output"
    COPY "exitCode"
    COPY "cancelled"
    COPY "truncated"
    COPY "fullOutputPath"
    JGET [r12 + BASH.cmd], "excludeFromContext"
    test rax, rax
    jz .record
    lea rdi, [r_arena]
    mov rsi, rax
    call json_clone
    lea rdi, [r_arena]
    JSETN rdi, r14, "excludeFromContext", rax
.record:
    xor eax, eax
    cmp qword [ag_busyq], 0
    je .now
    lea rdi, [r_pending]
    mov rsi, r14
    call json_write
    lea rdi, [r_pending]
    mov esi, 10
    call buf_byte
    jmp .recorded
.now:
    mov rdi, r14
    call sess_append_message
.recorded:
    xor edx, edx
    xor ecx, ecx
    test rax, rax
    jns .respond
    mov rdi, rax
    call err_text
    mov rcx, rdx
    mov rdx, rax
.respond:
    mov rdi, [r12 + BASH.cmd]
    mov rsi, r13
    call respond_to
    lea rdi, [r12 + BASH.hold]
    call sess_unhold
    mov qword [r12 + BASH.used], 0
    lea rdi, [r12 + BASH.out]
    call buf_free
    lea rdi, [r12 + BASH.arena]
    call arena_free
    ; as end_run does: let the caller see that nothing runs any more
    lea rdi, [nothing]
    xor esi, esi
    call loop_defer
.out:
    LEAVE

; bash_update: send what arrived as bash_execution_update.
; in  rdi = BASH*, rsi, rdx = bytes
PRIV bash_update
    ENTER 16
    mov r12, rdi
    mov r13, rsi
    mov r14, rdx
    mov qword [r_line + BUF.len], 0
    lea rdi, [r_line]
    mov rsi, r13
    mov rdx, r14
    call utf8_lossy
    EVENT "bash_execution_update"
    mov rbx, rax
    lea rdi, [a_evt]
    lea rsi, [r_line]
    call buf_dup
    mov r13, rax
    mov r14, rdx
    lea rdi, [a_evt]
    JSETS rdi, rbx, "delta", r13, r14
    JGET [r12 + BASH.cmd], "id"
    test rax, rax
    jz .send
    mov rdi, rax
    call ag_clone
    lea rdi, [a_evt]
    JSETN rdi, rbx, "id", rax
.send:
    mov rdi, rbx
    call ag_emit
    LEAVE

; bash_read: one read of the pipe.  in rdi = BASH*      out rax = bytes, <= 0 at the end
PRIV bash_read
    ENTER
    mov r12, rdi
    mov edi, [r12 + BASH.fd]
    lea rsi, [r_chunk]
    mov edx, 65536
    call sys_read
    mov r13, rax
    test rax, rax
    jle .out
    cmp qword [r12 + BASH.out + BUF.len], BASH_KEEP
    jae .update
    lea rdi, [r12 + BASH.out]
    lea rsi, [r_chunk]
    mov rdx, r13
    call buf_append
.update:
    mov rdi, r12
    lea rsi, [r_chunk]
    mov rdx, r13
    call bash_update
.out:
    mov rax, r13
    LEAVE

PRIV bash_close                     ; rdi = BASH*
    ENTER
    mov r12, rdi
    cmp qword [r12 + BASH.fd], -1
    je .out
    mov edi, [r12 + BASH.fd]
    call loop_fd_del
    mov edi, [r12 + BASH.fd]
    call sys_close
    mov qword [r12 + BASH.fd], -1
.out:
    LEAVE

PRIV bash_ready                     ; rdi = BASH*, esi = events, edx = fd
    ENTER
    mov r12, rdi
    call bash_read
    cmp rax, -EAGAIN
    je .out
    test rax, rax
    jg .out
    mov rdi, r12
    call bash_close
    mov rdi, r12
    call bash_finish
.out:
    LEAVE

PRIV bash_exited                    ; rdi = BASH*, esi = status
    ENTER
    mov r12, rdi
    mov [r12 + BASH.status], rsi
    mov qword [r12 + BASH.exited], 1
    ; take what is left without waiting for a background process that holds the pipe
.drain:
    cmp qword [r12 + BASH.fd], -1
    je .done
    mov rdi, r12
    call bash_read
    test rax, rax
    jg .drain
    mov rdi, r12
    call bash_close
.done:
    mov rdi, r12
    call bash_finish
    LEAVE

PRIV cmd_bash
    ENTER 208
    mov r12, rdi
    JSTR r12, "command"
    test rax, rax
    jz .no_command
    mov r13, rax
    mov r14, rdx
    mov rdi, rax
    mov rsi, rdx
    xor edx, edx
    call str_find_byte
    test rax, rax
    jns .nul
    lea r15, [r_bash]
    mov ebx, BASH_SLOTS
.slot:
    cmp qword [r15 + BASH.used], 0
    je .found
    add r15, BASH_size
    dec ebx
    jnz .slot
    FAIL "Too many shell commands are running: wait for one to end or send abort_bash"
    LEAVE
.found:
    mov rdi, r15
    mov esi, BASH_size
    call mem_zero
    mov qword [r15 + BASH.fd], -1
    call sess_hold
    test rax, rax
    js .refused
    mov [r15 + BASH.hold], rax
    lea rdi, [r15 + BASH.arena]
    mov rsi, r12
    call json_clone
    mov [r15 + BASH.cmd], rax
    lea rdi, [r15 + BASH.arena]
    mov rsi, r13
    mov rdx, r14
    call arena_dup
    ; argv = bash -c command, past the SPAWN at L(0)
    ZSTR rcx, "bash"
    mov [L(160)], rcx
    ZSTR rcx, "-c"
    mov [L(168)], rcx
    mov [L(176)], rax
    mov qword [L(184)], 0
    lea rdi, [L(0)]
    mov esi, SPAWN_size
    call mem_zero
    lea rax, [L(160)]
    mov [L(0) + SPAWN.argv], rax
    mov rax, [ag_cwd + STR.ptr]
    mov [L(0) + SPAWN.cwd], rax
    mov qword [L(0) + SPAWN.flags], SP_PIPE_OUT | SP_MERGE_ERR | SP_NULL_IN | SP_GROUP | SP_LISTED | SP_NONBLOCK
    lea rdi, [L(0)]
    call proc_spawn
    test rax, rax
    js .spawn_failed
    mov [r15 + BASH.pid], rax
    mov qword [r15 + BASH.used], 1
    mov rax, [L(0) + SPAWN.out_fd]
    mov [r15 + BASH.fd], rax
    mov edi, eax
    mov esi, 1
    lea rdx, [bash_ready]
    mov rcx, r15
    call loop_fd_add
    mov edi, [r15 + BASH.pid]
    lea rsi, [bash_exited]
    mov rdx, r15
    call loop_child_add
    LEAVE
.spawn_failed:
    mov rbx, rax
    lea rdi, [r15 + BASH.arena]
    call arena_free
    lea rdi, [r15 + BASH.hold]
    call sess_unhold
    mov rax, rbx
.refused:
    mov rdi, rax
    call fail_code
    LEAVE
.nul:
    FAIL "nul byte found in provided data"
    LEAVE
.no_command:
    FAIL "Expected shell command"
    LEAVE

; kill_bash: end every shell command; each answers as cancelled
PRIV kill_bash
    ENTER
    lea r12, [r_bash]
    mov ebx, BASH_SLOTS
.next:
    cmp qword [r12 + BASH.used], 0
    je .skip
    mov qword [r12 + BASH.cancel], 1
    mov edi, [r12 + BASH.pid]
    mov esi, 9
    call proc_kill_group
.skip:
    add r12, BASH_size
    dec ebx
    jnz .next
    LEAVE

PRIV cmd_abort_bash
    sub rsp, 8
    call kill_bash
    xor edi, edi
    call ok
    add rsp, 8
    ret

; ---- input ----

; command: handle one line.  in rdi, rsi = valid UTF-8
PRIV command
    ENTER 16
    mov r12, rdi
    mov r13, rsi
    lea rdi, [r_arena]
    call arena_reset
    lea rdi, [r_arena]
    mov rsi, r12
    mov rdx, r13
    call json_parse_copy
    test rax, rax
    js .parse
    mov [r_cmd], rax
    mov r12, rax
    JSTR r12, "type"
    test rax, rax
    jz .unknown
    mov r13, rax
    mov r14, rdx
    lea rbx, [commands]
.find:
    cmp qword [rbx], 0
    je .unknown
    mov rdi, r13
    mov rsi, r14
    mov rdx, [rbx]
    mov rcx, [rbx + 8]
    call str_eq
    test eax, eax
    jnz .run
    add rbx, 24
    jmp .find
.run:
    mov rdi, r12
    call [rbx + 16]
    jmp .out
.unknown:
    JSTR r12, "type"
    test rax, rax
    jz .typeless
    STREQ rax, rdx, "extension_ui_response"
    jnz .out
.typeless:
    mov qword [r_line + BUF.len], 0
    lea rbx, [r_line]
    BFMT rbx, "Unknown command: "
    JGET r12, "type"
    mov rdi, rax
    call field_text
    mov rdi, [r_line + BUF.ptr]
    mov rsi, [r_line + BUF.len]
    call fail
    jmp .out
.parse:
    mov rdi, rax
    call err_text
    mov r12, rax
    mov r13, rdx
    mov qword [r_line + BUF.len], 0
    lea rbx, [r_line]
    BFMT rbx, "Failed to parse command: %s", r12, r13
    call new_obj
    mov [r_cmd], rax
    mov r12, rax
    lea rdi, [r_arena]
    KSTR rdi, r12, "type", "parse"
    mov rdi, [r_line + BUF.ptr]
    mov rsi, [r_line + BUF.len]
    call fail
.out:
    LEAVE

; line: one raw line: drop a carriage return, repair UTF-8, handle.  in rdi, rsi
PRIV line
    ENTER 32
    mov r12, rdi
    mov r13, rsi
    test r13, r13
    jz .repair
    cmp byte [r12 + r13 - 1], 13
    jne .repair
    dec r13
.repair:
    xor eax, eax
    mov [L(0)], rax
    mov [L(8)], rax
    mov [L(16)], rax
    lea rdi, [L(0)]
    mov rsi, r12
    mov rdx, r13
    call utf8_lossy
    mov rdi, [L(0)]
    mov rsi, [L(8)]
    test rdi, rdi
    jnz .run
    mov rdi, r12
.run:
    call command
    lea rdi, [L(0)]
    call buf_free
    LEAVE

; lines: handle every complete line of r_in; at the end also an unfinished one.
; in  edi = 1 at the end of input
PRIV lines
    ENTER
    mov r15d, edi
.next:
    mov rdi, [r_in + BUF.ptr]
    mov rsi, [r_in + BUF.len]
    test rsi, rsi
    jz .out
    mov dl, 10
    call str_find_byte
    test rax, rax
    js .partial
    mov rbx, rax
    mov rdi, [r_in + BUF.ptr]
    mov rsi, rbx
    call line
    lea rdi, [r_in]
    lea rsi, [rbx + 1]
    call buf_consume
    jmp .next
.partial:
    test r15d, r15d
    jz .out
    mov rdi, [r_in + BUF.ptr]
    mov rsi, [r_in + BUF.len]
    call line
    mov qword [r_in + BUF.len], 0
.out:
    LEAVE

; stopping_bash: out eax != 0 while a shell command that was told to stop still runs
PRIV stopping_bash
    lea rcx, [r_bash]
    mov edx, BASH_SLOTS
    xor eax, eax
.next:
    mov r8, [rcx + BASH.used]
    and r8, [rcx + BASH.cancel]
    or rax, r8
    add rcx, BASH_size
    dec edx
    jnz .next
    ret

; any_bash: out eax != 0 while a shell command runs
PRIV any_bash
    lea rcx, [r_bash]
    mov edx, BASH_SLOTS
    xor eax, eax
.next:
    or rax, [rcx + BASH.used]
    add rcx, BASH_size
    dec edx
    jnz .next
    ret

PRIV on_stdin                       ; rdi = context, esi = events, edx = fd
    ENTER
    lea rdi, [r_in]
    mov esi, 65536
    call buf_reserve
    mov rsi, rax
    xor edi, edi
    mov edx, 65536
    call sys_read
    cmp rax, -EAGAIN
    je .out
    test rax, rax
    jle .end
    add [r_in + BUF.len], rax
    xor edi, edi
    call lines
    cmp qword [r_in + BUF.len], LINE_MAX_BYTES
    jbe .out
    ERRLN "Error: an RPC command line is longer than 64 MiB"
    mov qword [r_exit], 1
    jmp .out
.end:
    mov edi, 1
    call lines
    call leave
.out:
    LEAVE

; leave: no more commands: stop the run and the shell commands, then end once both have
PRIV leave
    sub rsp, 8
    cmp qword [r_eof], 0
    jne .stop
    mov qword [r_eof], 1
    xor edi, edi
    call loop_fd_del
.stop:
    call kill_bash
    call agent_abort
    add rsp, 8
    ret

PRIV nothing
    ret

PRIV on_signal                      ; rdi = context, esi = signal
    cmp qword [r_signal], 0
    jne .again
    mov eax, esi
    mov [r_signal], rax
    jmp leave                       ; what was cut off is recorded before we end
.again:
    sub rsp, 8
    lea edi, [rsi + 128]
    call sys_exit

section .rodata
end_signals: db 1, 2, 3, 15, 0      ; SIGHUP, SIGINT, SIGQUIT, SIGTERM
section .text

; held_command: carry out the first session change that waited.  out eax = 1 when there was one
PRIV held_command
    push rbx
    mov rdi, [r_held + BUF.ptr]
    mov rsi, [r_held + BUF.len]
    test rsi, rsi
    jz .none
    mov edx, 10
    call str_find_byte
    mov rbx, rax
    mov rdi, [r_held + BUF.ptr]
    mov rsi, rbx
    call command                    ; copies the line first; the run is over, so none is added
    lea rdi, [r_held]
    lea rsi, [rbx + 1]
    call buf_consume
    mov eax, 1
    pop rbx
    ret
.none:
    xor eax, eax
    pop rbx
    ret

; own_folder: a folder for sessions that the user named has to exist before the first command.
; in  rdi = ARGS*       out rax = 0 / error
PRIV own_folder
    sub rsp, 8
    xor eax, eax
    cmp qword [rdi + ARGS.session_dir + STR.len], 0
    je .out
    call sess_file
    test rax, rax
    jz .out
    mov rdi, rax
    mov rsi, rdx
    call path_dir
    mov rdi, rax
    mov rsi, rdx
    mov edx, 0o777
    call dir_make_all
.out:
    add rsp, 8
    ret

; agent_run_rpc: serve until stdin ends and nothing is running.
; in  rdi = ARGS*       out eax = exit code
FUNC agent_run_rpc
    ENTER
    mov r12, rdi
    call agent_init
    test rax, rax
    js .report
    lea rdi, [on_event]
    xor esi, esi
    call agent_subscribe
    mov rdi, r12
    call own_folder
    JERR .report
    lea rbx, [end_signals]
.signal:
    movzx edi, byte [rbx]
    lea rsi, [on_signal]
    xor edx, edx
    call loop_signal_add
    inc rbx
    cmp byte [rbx], 0
    jne .signal
    xor edi, edi
    mov esi, 1
    lea rdx, [on_stdin]
    xor ecx, ecx
    call loop_fd_add
    test rax, rax
    js .report
.serve:
    cmp qword [r_exit], 0
    jne .served
    cmp qword [ag_idle], 0
    je .wait
    call stopping_bash
    test eax, eax
    jnz .wait
    call held_command
    test eax, eax
    jnz .serve
    cmp qword [r_eof], 0
    je .wait
    cmp qword [ag_idle], 0
    je .wait
    call any_bash
    test eax, eax
    jz .served
.wait:
    mov rdi, -1
    call loop_once
    jmp .serve
.served:
    mov eax, [r_exit]
    mov ecx, [r_signal]
    test ecx, ecx
    jz .out
    lea eax, [rcx + 128]
.out:
    LEAVE
.report:
    mov rdi, rax
    call err_report
    LEAVE
