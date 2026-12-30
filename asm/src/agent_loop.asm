; The turn loop: agent.rs run_turns and parallel_tool_batch, events.rs and the queues of
; rpc.rs in ../src. One run is a state machine on the event loop: a request streams its
; events, the reply is kept, its tool calls run side by side, and the next request follows
; until nothing is left to send. Nothing here blocks.
%include "src/agent.inc"
API pol_spend_check, pol_prompt_hooks, pol_stop_hooks, pol_stop_reset
API cb_resolve
API ag_on_start
API ag_retrying, ag_wire, ag_current_system, ag_sys_parts

MAX_CALLS equ 256                   ; tool calls taken from one reply
MAX_TRUNCATED equ 3

struc CALL
    .tc      resb TOOLCALL_size
    .arena   resb ARENA_size
    .res     resq 1                 ; result node, a copy in a_run
    .err     resq 1
    .state   resq 1                 ; 0 waiting, 1 running, 2 done
    .handle  resq 1
    .set     resq 1                 ; TOOLSET* that runs it, or 0 for a built-in tool
    .path    resb STR_size          ; the file an edit or write changes
endstruc

section .rodata
reply_template: db '{"role":"assistant","content":[],"api":"","provider":"","model":"","stopReason":"error",'
    db '"timestamp":0,"usage":{"input":0,"output":0,"cacheRead":0,"cacheWrite":0,"totalTokens":0,'
    db '"cost":{"input":0,"output":0,"cacheRead":0,"cacheWrite":0,"total":0}}}'
reply_template_len equ $ - reply_template

section .bss
alignb 8
l_input:    resq 1                  ; {text, images} of the prompt about to start (a_run)
l_msgs:     resq 1                  ; new messages of the run
l_handle:   resq 1                  ; provider handle while streaming
l_started:  resq 1                  ; message_start was sent for the reply
l_final:    resq 1                  ; the finished reply (a_run)
l_t0:       resq 1
l_attempts: resq 1
l_cut:      resq 1                  ; replies in a row whose calls were cut off
l_timer:    resq 1                  ; retry timer
l_calls:    resq 1
l_ncalls:   resq 1
l_left:     resq 1
l_aborted:  resq 1
l_compacting: resq 1
l_req:      resb PROVREQ_size
l_auth:     resb AUTH_size
l_note:     resb BUF_size
l_tells:    resb 1
l_told:     resb 1                  ; a refused tool was reported on stderr
ag_spent:   resq 1                  ; the spending limit stopped a run
ag_failure: resb STR_size           ; why the last run could not go on: nothing of it was saved
l_hold:     resq 1                  ; the session is held for the run
ag_on_start: resq 1                 ; called once as the run starts, then cleared
l_over:     resq 1                  ; the reply overflowed (1) or was cut off (2)
l_nudge:    resq 1                  ; a goal's follow-up message for the next turn (a_run)

section .text

; ---- queues ----

; ag_enqueue: add a message to a queue and tell the subscribers.
; in  rdi = &ag_steer or &ag_follow, rsi, rdx = text, rcx = images or 0
FUNC ag_enqueue
    ENTER 16
    mov r12, rdi
    mov r13, rsi
    mov r14, rdx
    mov r15, rcx
    lea rdi, [a_q]
    mov rsi, r13
    mov rdx, r14
    call arena_dup
    mov r13, rax
    lea rdi, [a_q]
    call json_new_obj
    mov rbx, rax
    lea rdi, [a_q]
    JSETS rdi, rbx, "text", r13, r14
    test r15, r15
    jz .push
    lea rdi, [a_q]
    mov rsi, r15
    call json_clone
    lea rdi, [a_q]
    JSETN rdi, rbx, "images", rax
.push:
    cmp qword [r12], 0
    jne .has
    lea rdi, [a_q]
    call json_new_arr
    mov [r12], rax
.has:
    mov rdi, [r12]
    mov rsi, rbx
    call json_push
    call ag_queue_event
    xor eax, eax
    LEAVE

; agent_steer / agent_follow_up: in rdi, rsi = text, rdx = images or 0    out rax = 0
FUNC agent_steer
    mov rcx, rdx
    mov rdx, rsi
    mov rsi, rdi
    lea rdi, [ag_steer]
    jmp ag_enqueue
FUNC agent_follow_up
    mov rcx, rdx
    mov rdx, rsi
    mov rsi, rdi
    lea rdi, [ag_follow]
    jmp ag_enqueue

; ag_queue_clear: forget all queued messages
FUNC ag_queue_clear
    sub rsp, 8
    mov qword [ag_steer], 0
    mov qword [ag_follow], 0
    lea rdi, [a_q]
    call arena_reset
    add rsp, 8
    ret

; agent_take_queue: append the queued texts to a buffer, a blank line between them, and
; forget them.  in rdi = BUF*
FUNC agent_take_queue
    ENTER
    mov r12, rdi
    call ag_queue_count
    test rax, rax
    jz .out
    mov rdi, [ag_steer]
    call .texts
    mov rdi, [ag_follow]
    call .texts
    call ag_queue_clear
    call ag_queue_event
.out:
    LEAVE
.texts:
    sub rsp, 8
    call json_first                 ; 0 gives 0
    mov rbx, rax
.text:
    test rbx, rbx
    jz .listed
    JSTR rbx, "text"
    mov r13, rax
    mov r14, rdx
    cmp qword [r12 + BUF.len], 0
    je .first
    mov rdi, r12
    LSTR rsi, rdx, {10, 10}
    call buf_append
.first:
    mov rdi, r12
    mov rsi, r13
    mov rdx, r14
    call buf_append
    mov rbx, [rbx + JN.next]
    jmp .text
.listed:
    add rsp, 8
    ret

; ag_dequeue: take what goes into the next turn: steering first, else (when asked)
; follow-ups; one, or all in "all" mode.
; in  edi = 1 to take follow-ups       out rax = array node of {text, images} in a_run
FUNC ag_dequeue
    ENTER
    mov r12d, edi
    lea rdi, [a_run]
    call json_new_arr
    mov r13, rax
    mov rbx, [ag_steer]
    mov r14b, [ag_all_steer]
    test rbx, rbx
    jz .follow
    cmp qword [rbx + JN.len], 0
    jne .take
.follow:
    test r12d, r12d
    jz .out
    mov rbx, [ag_follow]
    mov r14b, [ag_all_follow]
    test rbx, rbx
    jz .out
    cmp qword [rbx + JN.len], 0
    je .out
.take:
    mov r15, [rbx + JN.ptr]
    mov rax, [r15 + JN.next]
    mov [rbx + JN.ptr], rax
    dec qword [rbx + JN.len]
    jnz .copy
    mov qword [rbx + JN.tail], 0
.copy:
    lea rdi, [a_run]
    mov rsi, r15
    mov qword [r15 + JN.next], 0
    call json_clone
    mov rdi, r13
    mov rsi, rax
    call json_push
    test r14b, r14b
    jz .taken
    cmp qword [rbx + JN.len], 0
    jne .take
.taken:
    call ag_queue_event
    call ag_queue_count
    test rax, rax
    jnz .out
    call ag_queue_clear
.out:
    mov rax, r13
    LEAVE

; ---- messages ----

; emit_message: an event {type, message}.  in rdi, rsi = type, rdx = message node
PRIV emit_message
    ENTER
    mov r12, rdx
    call ag_event
    mov r13, rax
    mov rdi, r12
    call ag_clone
    lea rdi, [a_evt]
    JSETN rdi, r13, "message", rax
    mov rdi, r13
    call ag_emit
    LEAVE

%macro MSG_EVENT 2
    LSTR rdi, rsi, %1
    mov rdx, %2
    call emit_message
%endmacro

; keep: append a finished message to the session and to the run.  in rdi = node (a_run)
; out rax < 0 when it could not be saved: the run must end, as nobody could continue from it
PRIV keep
    ENTER
    mov r12, rdi
    call sess_append_message
    JERR .out
    lea rdi, [a_run]
    mov rsi, r12
    call json_clone
    mov rdi, [l_msgs]
    mov rsi, rax
    call json_push
.out:
    LEAVE

; whole_message: announce and keep a message that did not stream.
; in  rdi = node            out as keep
PRIV whole_message
    ENTER
    mov r12, rdi
    MSG_EVENT "message_start", r12
    MSG_EVENT "message_end", r12
    mov rdi, r12
    call keep
    LEAVE

; user_message: {role: "user", content: [text, images...], timestamp}
; in  rdi = {text, images} node     out as keep
PRIV user_message
    ENTER
    mov r12, rdi
    lea rdi, [a_run]
    call json_new_obj
    mov r13, rax
    lea rdi, [a_run]
    KSTR rdi, r13, "role", "user"
    lea rdi, [a_run]
    call json_new_arr
    mov r14, rax
    lea rdi, [a_run]
    JSETN rdi, r13, "content", r14
    lea rdi, [a_run]
    call json_new_obj
    mov r15, rax
    mov rdi, r14
    mov rsi, rax
    call json_push
    lea rdi, [a_run]
    KSTR rdi, r15, "type", "text"
    JSTR r12, "text"
    mov rbx, rax
    mov r15, rdx
    mov rdi, r14
    call json_first
    mov rdi, rax
    lea rax, [a_run]
    mov rsi, rdi
    mov rdi, rax
    LSTR rdx, rcx, "text"
    mov r8, rbx
    mov r9, r15
    call json_set_str
    JGET r12, "images"
    mov rdi, rax
    call json_first
    mov rbx, rax
.image:
    test rbx, rbx
    jz .stamp
    lea rdi, [a_run]
    mov rsi, rbx
    call json_clone
    mov rdi, r14
    mov rsi, rax
    call json_push
    mov rbx, [rbx + JN.next]
    jmp .image
.stamp:
    call time_now_ms
    mov r15, rax
    lea rdi, [a_run]
    JSETI rdi, r13, "timestamp", r15
    mov rdi, r13
    call whole_message
    LEAVE

; current_system: fold the system messages of a context (session_message.rs).
; in  rdi = ARENA*, rsi = context array
; out rax = sections object, rdx = tools object keyed by name, rcx = content parts BUF*
FUNC ag_current_system
    ENTER 64
    mov r12, rdi
    mov r13, rsi
    call json_new_obj
    mov r14, rax
    mov rdi, r12
    call json_new_obj
    mov r15, rax
    mov rdi, r13
    call json_first
    mov rbx, rax
.message:
    test rbx, rbx
    jz .done
    JSTR rbx, "role"
    STREQ rax, rdx, "system"
    jz .next
    JSTR rbx, "content"
    test rax, rax
    jz .sections
    test rdx, rdx
    jz .sections
    mov [L(0)], rax
    mov [L(8)], rdx
    cmp qword [ag_sys_parts + BUF.len], 0
    je .first
    lea rdi, [ag_sys_parts]
    LSTR rsi, rdx, 10, 10
    call buf_append
.first:
    lea rdi, [ag_sys_parts]
    mov rsi, [L(0)]
    mov rdx, [L(8)]
    call buf_append
.sections:
    JGET rbx, "sections"
    mov rdi, rax
    call json_first
    mov [L(16)], rax
.section:
    mov r13, [L(16)]
    test r13, r13
    jz .removed
    mov rax, [r13 + JN.next]
    mov [L(16)], rax
    cmp byte [r13 + JN.type], JT_NULL
    jne .set
    mov rdi, r14
    mov rsi, [r13 + JN.key]
    mov rdx, [r13 + JN.klen]
    call json_remove
    jmp .section
.set:
    mov rdi, r12
    mov rsi, r13
    call json_clone
    mov r8, rax
    mov rdi, r12
    mov rsi, r14
    mov rdx, [r13 + JN.key]
    mov rcx, [r13 + JN.klen]
    call json_set
    jmp .section
.removed:
    JGET rbx, "toolsRemoved"
    mov rdi, rax
    call json_first
    mov r13, rax
.remove:
    test r13, r13
    jz .added
    JSTR r13, "name"
    mov rdi, r15
    mov rsi, rax
    call json_remove
    mov r13, [r13 + JN.next]
    jmp .remove
.added:
    JGET rbx, "toolsAdded"
    mov rdi, rax
    call json_first
    mov r13, rax
.add:
    test r13, r13
    jz .next
    JSTR r13, "name"
    test rax, rax
    jz .add_next
    mov [L(0)], rax
    mov [L(8)], rdx
    mov rdi, r12
    mov rsi, r13
    call json_clone
    mov r8, rax
    mov rdi, r12
    mov rsi, r15
    mov rdx, [L(0)]
    mov rcx, [L(8)]
    call json_set
.add_next:
    mov r13, [r13 + JN.next]
    jmp .add
.next:
    mov rbx, [rbx + JN.next]
    jmp .message
.done:
    mov rax, r14
    mov rdx, r15
    LEAVE

section .bss
alignb 8
ag_sys_parts:  resb BUF_size
section .text

; system_update: the system message of a run: what changed since the session's last one.
; out as keep
PRIV system_update
    ENTER 64
    lea rdi, [a_run]
    call ag_context
    mov qword [ag_sys_parts + BUF.len], 0
    lea rdi, [a_run]
    mov rsi, rax
    call ag_current_system
    mov [L(0)], rax                 ; current sections
    mov [L(8)], rdx                 ; current tools
    lea rdi, [a_run]
    call ag_sections
    mov [L(16)], rax
    lea rdi, [a_run]
    call json_new_obj
    mov r14, rax                    ; changed sections
    mov rdi, [L(16)]
    call json_first
    mov rbx, rax
.new:
    test rbx, rbx
    jz .gone
    mov rdi, [L(0)]
    mov rsi, [rbx + JN.key]
    mov rdx, [rbx + JN.klen]
    call json_get
    mov rdi, rax
    mov rsi, rbx
    call json_eq
    test eax, eax
    jnz .new_next
    lea rdi, [a_run]
    mov rsi, rbx
    call json_clone
    mov r8, rax
    lea rdi, [a_run]
    mov rsi, r14
    mov rdx, [rbx + JN.key]
    mov rcx, [rbx + JN.klen]
    call json_set
.new_next:
    mov rbx, [rbx + JN.next]
    jmp .new
.gone:
    mov rdi, [L(0)]
    call json_first
    mov rbx, rax
.old:
    test rbx, rbx
    jz .tools
    mov rdi, [L(16)]
    mov rsi, [rbx + JN.key]
    mov rdx, [rbx + JN.klen]
    call json_get
    test rax, rax
    jnz .old_next
    lea rdi, [a_run]
    call json_new_null
    mov r8, rax
    lea rdi, [a_run]
    mov rsi, r14
    mov rdx, [rbx + JN.key]
    mov rcx, [rbx + JN.klen]
    call json_set
.old_next:
    mov rbx, [rbx + JN.next]
    jmp .old
.tools:
    lea rdi, [a_run]
    call json_new_arr
    mov r15, rax                    ; added
    mov rdi, [ag_defs]
    call json_first
    mov rbx, rax
.def:
    test rbx, rbx
    jz .removed
    JSTR rbx, "name"
    mov rdi, [L(8)]
    mov rsi, rax
    call json_get
    test rax, rax
    jz .add
    mov rdi, rax
    mov rsi, rbx
    call json_eq
    test eax, eax
    jnz .def_next
.add:
    lea rdi, [a_run]
    mov rsi, rbx
    call json_clone
    mov rdi, r15
    mov rsi, rax
    call json_push
.def_next:
    mov rbx, [rbx + JN.next]
    jmp .def
.removed:
    lea rdi, [a_run]
    call json_new_arr
    mov r12, rax
    mov rdi, [L(8)]
    call json_first
    mov rbx, rax
.have:
    test rbx, rbx
    jz .build
    mov rdi, [ag_defs]
    call json_first
    mov r13, rax
.search:
    test r13, r13
    jz .missing
    JSTR r13, "name"
    mov rdi, rax
    mov rsi, rdx
    mov rdx, [rbx + JN.key]
    mov rcx, [rbx + JN.klen]
    call str_eq
    test eax, eax
    jnz .have_next
    mov r13, [r13 + JN.next]
    jmp .search
.missing:
    lea rdi, [a_run]
    call json_new_obj
    mov r13, rax
    mov rdi, r12
    mov rsi, rax
    call json_push
    lea rdi, [a_run]
    JSETS rdi, r13, "name", [rbx + JN.key], [rbx + JN.klen]
.have_next:
    mov rbx, [rbx + JN.next]
    jmp .have
.build:
    mov rax, [r14 + JN.len]
    or rax, [r15 + JN.len]
    or rax, [r12 + JN.len]
    jz .out
    lea rdi, [a_run]
    call json_new_obj
    mov r13, rax
    lea rdi, [a_run]
    KSTR rdi, r13, "role", "system"
    lea rdi, [a_run]
    KSTR rdi, r13, "content", ""
    call time_now_ms
    mov rbx, rax
    lea rdi, [a_run]
    JSETI rdi, r13, "timestamp", rbx
    cmp qword [r14 + JN.len], 0
    je .no_sections
    lea rdi, [a_run]
    JSETN rdi, r13, "sections", r14
.no_sections:
    cmp qword [r15 + JN.len], 0
    je .no_added
    lea rdi, [a_run]
    JSETN rdi, r13, "toolsAdded", r15
.no_added:
    cmp qword [r12 + JN.len], 0
    je .send
    lea rdi, [a_run]
    JSETN rdi, r13, "toolsRemoved", r12
.send:
    mov rdi, r13
    call whole_message
.out:
    LEAVE

; ---- the request ----

; wire_text: a user message with one text block, made in a_req.
; in  rdi, rsi = text       out rax = node
PRIV wire_text
    ENTER
    mov r12, rdi
    mov r13, rsi
    lea rdi, [a_req]
    call json_new_obj
    mov r14, rax
    lea rdi, [a_req]
    KSTR rdi, r14, "role", "user"
    lea rdi, [a_req]
    call json_new_arr
    mov r15, rax
    lea rdi, [a_req]
    JSETN rdi, r14, "content", r15
    lea rdi, [a_req]
    call json_new_obj
    mov rbx, rax
    mov rdi, r15
    mov rsi, rax
    call json_push
    lea rdi, [a_req]
    KSTR rdi, rbx, "type", "text"
    lea rdi, [a_req]
    JSETS rdi, rbx, "text", r12, r13
    mov rax, r14
    LEAVE

; wire: the user, assistant and toolResult messages a provider gets, from a context.
; Other roles become user messages, as session_message.rs decode does.
; in  rdi = context array   out rax = array node in a_req
FUNC ag_wire
    ENTER 64
    mov r12, rdi
    lea rdi, [a_req]
    call json_new_arr
    mov r13, rax
    mov rdi, r12
    call json_first
    mov rbx, rax
.next:
    test rbx, rbx
    jz .done
    mov r12, [rbx + JN.next]
    JSTR rbx, "role"
    mov r14, rax
    mov r15, rdx
    STREQ r14, r15, "system"
    jnz .skip
    STREQ r14, r15, "user"
    jnz .move
    STREQ r14, r15, "toolResult"
    jnz .move
    STREQ r14, r15, "assistant"
    jz .other
    ; a failed reply that said nothing is not repeated to the model
    JSTR rbx, "stopReason"
    mov r14, rax
    mov r15, rdx
    STREQ r14, r15, "error"
    jnz .failed
    STREQ r14, r15, "aborted"
    jz .move
.failed:
    JGET rbx, "content"
    mov rdi, rax
    call json_len
    test rax, rax
    jz .skip
.move:
    mov qword [rbx + JN.next], 0
    mov rdi, r13
    mov rsi, rbx
    call json_push
    jmp .skip
.other:
    lea rdi, [L(0)]
    xor eax, eax
    mov [rdi], rax
    mov [rdi + 8], rax
    mov [rdi + 16], rax
    STREQ r14, r15, "custom"
    jnz .custom
    STREQ r14, r15, "bashExecution"
    jnz .bash
    STREQ r14, r15, "compactionSummary"
    jnz .compaction
    STREQ r14, r15, "branchSummary"
    jnz .branch
    jmp .skip
.custom:
    JGET rbx, "content"
    mov r14, rax
    mov rdi, rax
    call json_str
    test rax, rax
    jz .blocks
    mov rdi, rax
    mov rsi, rdx
    call wire_text
    jmp .push
.blocks:
    test r14, r14
    jz .skip
    lea rdi, [a_req]
    call json_new_obj
    mov r15, rax
    lea rdi, [a_req]
    KSTR rdi, r15, "role", "user"
    lea rdi, [a_req]
    mov rsi, r14
    call json_clone
    lea rdi, [a_req]
    JSETN rdi, r15, "content", rax
    mov rax, r15
    jmp .push
.compaction:
    lea rdi, [L(0)]
    LSTR rsi, rdx, "The conversation history before this point was compacted into the following summary:", 10, 10, "<summary>", 10
    call buf_append
    JSTR rbx, "summary"
    lea rdi, [L(0)]
    mov rsi, rax
    call buf_append
    lea rdi, [L(0)]
    LSTR rsi, rdx, 10, "</summary>"
    call buf_append
    jmp .buffered
.branch:
    lea rdi, [L(0)]
    LSTR rsi, rdx, "The following is a summary of a branch that this conversation came back from:", 10, 10, "<summary>", 10
    call buf_append
    JSTR rbx, "summary"
    lea rdi, [L(0)]
    mov rsi, rax
    call buf_append
    lea rdi, [L(0)]
    LSTR rsi, rdx, "</summary>"
    call buf_append
    jmp .buffered
.bash:
    JGET rbx, "excludeFromContext"
    mov rdi, rax
    xor esi, esi
    call json_bool
    test eax, eax
    jnz .skip
    JSTR rbx, "command"
    mov r14, rax
    mov r15, rdx
    lea rax, [L(0)]
    mov [L(24)], rax
    BFMT rax, "Ran `%s`%c", r14, r15, 10
    JSTR rbx, "output"
    mov r14, rax
    mov r15, rdx
    test rdx, rdx
    jnz .output
    lea rdi, [L(0)]
    LSTR rsi, rdx, "(no output)"
    call buf_append
    jmp .status
.output:
    mov rax, [L(24)]
    BFMT rax, "```%c%s%c```", 10, r14, r15, 10
.status:
    JGET rbx, "cancelled"
    mov rdi, rax
    xor esi, esi
    call json_bool
    test eax, eax
    jz .code
    lea rdi, [L(0)]
    LSTR rsi, rdx, 10, 10, "(command cancelled)"
    call buf_append
    jmp .truncated
.code:
    JGET rbx, "exitCode"
    mov rdi, rax
    call json_i64
    test edx, edx
    jz .truncated
    test rax, rax
    jz .truncated
    mov r14, rax
    mov rax, [L(24)]
    BFMT rax, "%c%cCommand exited with code %d", 10, 10, r14
.truncated:
    JGET rbx, "truncated"
    mov rdi, rax
    xor esi, esi
    call json_bool
    test eax, eax
    jz .buffered
    JSTR rbx, "fullOutputPath"
    test rax, rax
    jz .buffered
    mov r14, rax
    mov r15, rdx
    mov rax, [L(24)]
    BFMT rax, "%c%c[Output truncated. Full output: %s]", 10, 10, r14, r15
.buffered:
    lea rdi, [a_req]
    lea rsi, [L(0)]
    call buf_dup
    mov rdi, rax
    mov rsi, rdx
    call wire_text
    mov r15, rax
    lea rdi, [L(0)]
    call buf_free
    mov rax, r15
.push:
    mov rdi, r13
    mov rsi, rax
    call json_push
.skip:
    mov rbx, r12
    jmp .next
.done:
    mov rax, r13
    LEAVE

; request: build the request and start it. A failure to start is a failed reply.
PRIV request
    ENTER 64
    cmp qword [l_aborted], 0
    jne .aborted
    ; no more money is spent once the limit is reached
    call pol_spend_check
    test rax, rax
    js .over
    lea rdi, [a_req]
    call arena_reset
    mov qword [l_started], 0
    mov qword [l_handle], 0
    call time_now_ms
    mov [l_t0], rax
    lea rdi, [l_req]
    mov esi, PROVREQ_size
    call mem_zero
    lea rdi, [l_auth]
    mov esi, AUTH_size
    call mem_zero
    ; the system prompt from the session, else as it would be built now
    lea rdi, [a_req]
    call ag_context
    mov r12, rax
    mov qword [ag_sys_parts + BUF.len], 0
    lea rdi, [a_req]
    mov rsi, r12
    call ag_current_system
    mov r13, rax
    cmp qword [r13 + JN.len], 0
    jne .have_sections
    cmp qword [ag_sys_parts + BUF.len], 0
    jne .have_sections
    lea rdi, [a_req]
    call ag_sections
    mov r13, rax
.have_sections:
    mov rdi, r13
    call json_first
    mov rbx, rax
.section:
    test rbx, rbx
    jz .system
    mov rdi, rbx
    call json_str
    test rax, rax
    jz .section_next
    test rdx, rdx
    jz .section_next
    mov r14, rax
    mov r15, rdx
    cmp qword [ag_sys_parts + BUF.len], 0
    je .first
    lea rdi, [ag_sys_parts]
    LSTR rsi, rdx, 10, 10
    call buf_append
.first:
    lea rdi, [ag_sys_parts]
    mov rsi, r14
    mov rdx, r15
    call buf_append
.section_next:
    mov rbx, [rbx + JN.next]
    jmp .section
.system:
    lea rdi, [a_req]
    lea rsi, [ag_sys_parts]
    call buf_dup
    mov [l_req + PROVREQ.system + STR.ptr], rax
    mov [l_req + PROVREQ.system + STR.len], rdx
    mov rdi, r12
    call ag_wire
    mov [l_req + PROVREQ.messages], rax
    lea rax, [a_req]
    mov [l_req + PROVREQ.arena], rax
    mov rax, [ag_model]
    mov [l_req + PROVREQ.model], rax
    lea rax, [l_auth]
    mov [l_req + PROVREQ.auth], rax
    mov rax, [ag_defs]
    cmp qword [rax + JN.len], 0
    je .no_tools
    mov [l_req + PROVREQ.tools], rax
.no_tools:
    call agent_thinking
    mov [l_req + PROVREQ.thinking + STR.ptr], rax
    mov [l_req + PROVREQ.thinking + STR.len], rdx
    mov r12, [ag_args]
    mov rax, [r12 + ARGS.service_tier + STR.ptr]
    mov [l_req + PROVREQ.service_tier + STR.ptr], rax
    mov rax, [r12 + ARGS.service_tier + STR.len]
    mov [l_req + PROVREQ.service_tier + STR.len], rax
    call sess_id
    test rax, rax
    jle .no_id
    mov [l_req + PROVREQ.session_id + STR.ptr], rax
    mov [l_req + PROVREQ.session_id + STR.len], rdx
.no_id:
    lea rax, [on_event]
    mov [l_req + PROVREQ.cb], rax
    mov rdi, [ag_model]
    lea rsi, [l_auth]
    lea rdx, [a_req]
    call cfg_auth
    test rax, rax
    js .fail
    lea rdi, [l_req]
    call ctx_fit
    test rax, rax
    js .fail
    lea rdi, [l_req]
    call cw_start
    lea rdi, [l_req]
    call prov_start
    test rax, rax
    jle .fail
    mov [l_handle], rax
    LEAVE
.fail:
    mov rdi, rax
    call err_text
    mov rdi, rax
    mov rsi, rdx
    LSTR rdx, rcx, "error"
    call failed_reply
    LEAVE
.over:
    mov [ag_spent], rdx             ; exit code 3 for the limit itself
    mov qword [l_started], 0
    call time_now_ms
    mov [l_t0], rax
    mov rdi, -E_MSG
    call err_text
    mov rbx, rax
    mov r12, rdx
    mov rdi, [ag_args]
    call args_interactive
    test eax, eax
    jnz .told
    cmp qword [ag_spent], 0         ; else print mode says it
    je .told
    ERRLN "%s", rbx, r12
.told:
    mov rdi, rbx
    mov rsi, r12
    LSTR rdx, rcx, "error"
    call failed_reply
    LEAVE
.aborted:
    mov qword [l_started], 0
    call time_now_ms
    mov [l_t0], rax
    LSTR rdi, rsi, "Request aborted"
    LSTR rdx, rcx, "aborted"
    call failed_reply
    LEAVE

; failed_reply: make the assistant message of a request that never streamed, then go on.
; in  rdi, rsi = error text, rdx, rcx = stopReason (constant)
PRIV failed_reply
    ENTER 48
    mov [L(0)], rdx
    mov [L(8)], rcx
    mov rdx, rsi
    mov rsi, rdi
    lea rdi, [a_run]
    call arena_dup
    mov r14, rax
    mov r15, rdx
    lea rdi, [a_run]
    lea rsi, [reply_template]
    mov edx, reply_template_len
    call json_parse
    mov r12, rax
    mov rbx, [ag_model]
    JSTR rbx, "api"
    test rax, rax
    jz .provider
    mov r13, rax
    mov [L(16)], rdx
    lea rdi, [a_run]
    JSETS rdi, r12, "api", r13, [L(16)]
.provider:
    JSTR rbx, "provider"
    test rax, rax
    jz .model
    mov r13, rax
    mov [L(16)], rdx
    lea rdi, [a_run]
    JSETS rdi, r12, "provider", r13, [L(16)]
.model:
    JSTR rbx, "id"
    test rax, rax
    jz .reason
    mov r13, rax
    mov [L(16)], rdx
    lea rdi, [a_run]
    JSETS rdi, r12, "model", r13, [L(16)]
.reason:
    lea rdi, [a_run]
    JSETS rdi, r12, "stopReason", [L(0)], [L(8)]
    lea rdi, [a_run]
    JSETI rdi, r12, "timestamp", [l_t0]
    lea rdi, [a_run]
    JSETI rdi, r12, "durationMs", 0
    call time_now_ms
    mov rbx, rax
    lea rdi, [a_run]
    JSETI rdi, r12, "finishedAt", rbx
    lea rdi, [a_run]
    JSETS rdi, r12, "errorMessage", r14, r15
    call agent_thinking
    mov r14, rax
    mov r15, rdx
    lea rdi, [a_run]
    JSETS rdi, r12, "thinkingLevel", r14, r15
    mov [l_final], r12
    lea rdi, [after_reply]
    xor esi, esi
    call loop_defer
    LEAVE

; update: emit message_update for one provider event.  in rdi = event node
PRIV update
    ENTER
    mov r12, rdi
    mov rdi, [l_handle]
    call prov_message
    mov r13, rax
    cmp qword [l_started], 0
    jne .started
    test r13, r13
    jle .started
    mov qword [l_started], 1
    MSG_EVENT "message_start", r13
    JSTR r12, "type"
    STREQ rax, rdx, "start"
    jnz .out
.started:
    JSTR r12, "type"
    STREQ rax, rdx, "start"
    jnz .out
    EVENT "message_update"
    mov r14, rax
    test r13, r13
    jle .event
    JGET r13, "usage"
    test rax, rax
    jz .event
    mov rdi, rax
    call ag_clone
    lea rdi, [a_evt]
    JSETN rdi, r14, "usage", rax
.event:
    mov rdi, r12
    call ag_clone
    mov r15, rax
    mov rdi, rax
    LSTR rsi, rdx, "partial"
    call json_remove
    lea rdi, [a_evt]
    JSETN rdi, r14, "assistantMessageEvent", r15
    mov rdi, r14
    call ag_emit
.out:
    LEAVE

; on_event: the provider's callback.  in rdi = context, rsi = event node
PRIV on_event
    ENTER 48
    mov r12, rsi
    cmp qword [l_handle], 0
    jne .live
    ; an event from inside prov_start would be out of contract; ignore stray ones
    jmp .out
.live:
    JSTR r12, "type"
    mov r13, rax
    mov r14, rdx
    STREQ r13, r14, "done"
    jnz .final
    STREQ r13, r14, "error"
    jnz .final
    mov rdi, r12
    call update
    jmp .out
.final:
    JGET r12, "message"
    mov r15, rax
    mov rdi, rax
    call json_type
    cmp eax, JT_OBJ
    je .copy
    mov rdi, [l_handle]
    call prov_message
    mov r15, rax
    test rax, rax
    jg .copy
    xor r15d, r15d
.copy:
    mov qword [l_handle], 0
    test r15, r15
    jz .none
    lea rdi, [a_run]
    mov rsi, r15
    call json_clone
    mov rbx, rax
    ; what the provider may leave to us
    JSTR rbx, "stopReason"
    test rax, rax
    jnz .has_reason
    JSTR r12, "reason"
    mov r13, rax
    mov r14, rdx
    test rax, rax
    jz .has_reason
    lea rdi, [a_run]
    mov rsi, r13
    mov rdx, r14
    call arena_dup
    mov r13, rax
    lea rdi, [a_run]
    JSETS rdi, rbx, "stopReason", r13, r14
.has_reason:
    JGET rbx, "durationMs"
    test rax, rax
    jnz .timed
    call time_now_ms
    mov r13, rax
    mov r14, rax
    sub r14, [l_t0]
    lea rdi, [a_run]
    JSETI rdi, rbx, "durationMs", r14
    lea rdi, [a_run]
    JSETI rdi, rbx, "finishedAt", r13
.timed:
    ; Pi writes the error after the times
    mov rdi, rbx
    LSTR rsi, rdx, "errorMessage"
    call json_remove
    test rax, rax
    jz .placed
    lea rdi, [a_run]
    JSETN rdi, rbx, "errorMessage", rax
.placed:
    JGET rbx, "thinkingLevel"
    test rax, rax
    jnz .done
    call agent_thinking
    mov r13, rax
    mov r14, rdx
    lea rdi, [a_run]
    JSETS rdi, rbx, "thinkingLevel", r13, r14
.done:
    mov [l_final], rbx
    lea rdi, [after_reply]
    xor esi, esi
    call loop_defer
    jmp .out
.none:
    LSTR rdi, rsi, "The provider returned no message"
    LSTR rdx, rcx, "error"
    call failed_reply
.out:
    LEAVE

; ---- after a reply ----

; turn_end: {type, message, toolResults}.  in rdi = results array
PRIV turn_end
    ENTER
    mov r12, rdi
    EVENT "turn_end"
    mov r13, rax
    mov rdi, [l_final]
    call ag_clone
    lea rdi, [a_evt]
    JSETN rdi, r13, "message", rax
    mov rdi, r12
    call ag_clone
    lea rdi, [a_evt]
    JSETN rdi, r13, "toolResults", rax
    mov rdi, r13
    call ag_emit
    LEAVE

PRIV turn_start
    ENTER
    EVENT "turn_start"
    mov rdi, rax
    call ag_emit
    LEAVE

; end_event: agent_end.  in edi = 1 when a retry follows
PRIV end_event
    ENTER
    mov r13d, edi
    EVENT "agent_end"
    mov r12, rax
    mov rdi, [l_msgs]
    call ag_clone
    lea rdi, [a_evt]
    JSETN rdi, r12, "messages", rax
    lea rdi, [a_evt]
    JSETB rdi, r12, "willRetry", r13
    mov qword [ag_busyq], 0
    mov rdi, r12
    call ag_emit
    LEAVE

; run_over: nothing is left to do for the run
PRIV run_over
    ENTER
    lea rdi, [l_hold]
    call sess_unhold
    mov qword [ag_busyq], 0
    call cw_settled
    call settled
    cmp qword [ag_busyq], 0
    jne .out
    call ci_arm
.out:
    LEAVE

PRIV end_run
    ENTER
    xor edi, edi
    call end_event
    call run_over
    LEAVE

; finish_run: agent_end, then a compaction when the window is full, then settled
PRIV finish_run
    ENTER
    xor edi, edi
    call end_event
    cmp qword [ag_busyq], 0
    jne .out                        ; a subscriber has started the next run
    cmp qword [l_aborted], 0
    jne .over
    mov qword [ag_busyq], 1
    lea rdi, [after_compaction]
    call ctx_threshold
    test rax, rax
    jnz .out
.over:
    call conclude
.out:
    LEAVE

PRIV after_compaction
    jmp conclude

; conclude: a Stop hook may send the model on, unless the run was stopped or failed; else
; the run is over
PRIV conclude
    ENTER
    mov rax, [l_aborted]
    or rax, [ag_spent]
    jnz .settle
    mov rax, [l_final]
    test rax, rax
    jz .settle
    JSTR rax, "stopReason"
    STREQ rax, rdx, "error"
    jnz .settle
    mov qword [ag_busyq], 1         ; the hook takes time: no other run starts meanwhile
    call pol_stop_hooks
    test rax, rax
    jz .settle
    cmp qword [l_aborted], 0        ; stopped while the hook ran
    jne .settle
    mov r14, rdx
    lea rdi, [a_run]
    mov rsi, rax
    call arena_dup
    mov r13, rax
    lea rdi, [a_run]
    call json_new_obj
    mov [l_input], rax
    lea rdi, [a_run]
    JSETS rdi, [l_input], "text", r13, r14
    lea rdi, [start_run]
    xor esi, esi
    call loop_defer
    LEAVE
.settle:
    call run_over
    LEAVE

; recovered: the context was compacted after an overflow.  in rsi = result or 0
PRIV recovered
    ENTER
    test rsi, rsi
    jz .over
    cmp qword [l_aborted], 0
    jne .over
    lea rdi, [a_run]
    call json_new_arr
    mov [l_msgs], rax
    EVENT "agent_start"
    mov rdi, rax
    call ag_emit
    call turn_start
    xor edi, edi
    call ag_dequeue
    mov rdi, rax
    call next_turn
    LEAVE
.over:
    call ctx_goal_stopped
    call run_over
    LEAVE

; fail_run: end a run whose session could not be written.  in rdi = error code
PRIV fail_run
    ENTER
    call err_text
    lea rdi, [a_run]
    mov rsi, rax
    call arena_dup
    mov [ag_failure + STR.ptr], rax
    mov [ag_failure + STR.len], rdx
    lea rdi, [l_hold]
    call sess_unhold
    mov qword [l_attempts], 0
    mov qword [ag_busyq], 0
    call settled
    LEAVE

PRIV settled
    ENTER
    EVENT "agent_settled"
    mov rdi, rax
    call ag_emit
    ; a subscriber may have started the next run
    cmp qword [ag_busyq], 0
    jne .out
    mov qword [ag_idle], 1
    ; this may run inside the loop's round: a deferred call keeps it from waiting for
    ; an event before its caller can see that the run ended
    lea rdi, [nothing]
    xor esi, esi
    call loop_defer
.out:
    LEAVE

PRIV nothing
    ret

; retry_end: in edi = success, rsi = final error node or 0
PRIV retry_end
    ENTER
    mov r12d, edi
    mov r13, rsi
    EVENT "auto_retry_end"
    mov r14, rax
    lea rdi, [a_evt]
    JSETB rdi, r14, "success", r12
    lea rdi, [a_evt]
    JSETI rdi, r14, "attempt", [l_attempts]
    test r13, r13
    jz .send
    mov rdi, r13
    call ag_clone
    lea rdi, [a_evt]
    JSETN rdi, r14, "finalError", rax
.send:
    mov rdi, r14
    call ag_emit
    LEAVE

; next_turn: append the queued messages and ask again.  in rdi = array of {text, images}
PRIV next_turn
    ENTER
    mov r12, rdi
    mov rdi, r12
    call json_first
    mov rbx, rax
.input:
    test rbx, rbx
    jz .ask
    mov rdi, rbx
    call user_message
    JERR .failed
    mov rbx, [rbx + JN.next]
    jmp .input
.ask:
    cmp byte [ag_tools_dirty], 0     ; a tool was loaded or withdrawn during the run
    je .cancelled
    mov byte [ag_tools_dirty], 0
    call system_update
    JERR .failed
.cancelled:
    call ct_cancel_notice
    test rax, rax
    jz .nudge
    call .inject
    js .failed
.nudge:
    mov rax, [l_nudge]
    test rax, rax
    jz .send
    mov qword [l_nudge], 0
    ; `/goal clear` may have landed during a compaction: drop the stale follow-up
    mov rbx, rax
    call ctx_goal_on
    test eax, eax
    jz .send
    mov rax, rbx
    call .inject
    js .failed
.send:
    call request
    LEAVE
.inject:                            ; rax = custom message node
    sub rsp, 8
    mov r14, rax
    mov rdi, rax
    call ct_inject
    test rax, rax
    js .injected
    lea rdi, [a_run]
    mov rsi, r14
    call json_clone
    mov rdi, [l_msgs]
    mov rsi, rax
    call json_push
    xor eax, eax
.injected:
    add rsp, 8
    test rax, rax
    ret
.failed:
    mov rdi, rax
    call fail_run
    LEAVE

; continue: a turn follows. Compaction goes first when it is due.
; in  rdi = queued messages
PRIV continue
    ENTER
    mov r12, rdi
    cmp qword [l_aborted], 0
    jne .go
    mov [l_compacting], r12
    lea rdi, [compacted]
    call ctx_before_turn
    test rax, rax
    jnz .out
    mov qword [l_compacting], 0
.go:
    call turn_start
    mov rdi, r12
    call next_turn
.out:
    LEAVE

PRIV compacted
    ENTER
    mov r12, [l_compacting]
    mov qword [l_compacting], 0
    test r12, r12
    jz .out
    call turn_start
    mov rdi, r12
    call next_turn
.out:
    LEAVE

PRIV retry_now
    ENTER
    mov qword [l_timer], 0
    call rpc_mode
    test eax, eax
    jz .turn
    lea rdi, [a_run]
    call json_new_arr
    mov [l_msgs], rax
    EVENT "agent_start"
    mov rdi, rax
    call ag_emit
.turn:
    call turn_start
    call request
    LEAVE

PRIV rpc_mode                       ; out eax = 1 for --mode rpc
    mov rax, [ag_args]
    mov rdi, [rax + ARGS.mode + STR.ptr]
    mov rsi, [rax + ARGS.mode + STR.len]
    LSTR rdx, rcx, "rpc"
    jmp str_eq

; after_reply: keep the reply, then retry, run its tools, continue or stop. Deferred, so
; that the provider has left its callback.
PRIV after_reply
    ENTER 64
    mov r12, [l_final]
    cmp qword [l_started], 0
    jne .started
    MSG_EVENT "message_start", r12
.started:
    MSG_EVENT "message_end", r12
    mov rdi, r12
    call keep
    test rax, rax
    js .unsaved
    JSTR r12, "stopReason"
    mov r13, rax
    mov r14, rdx
    mov qword [l_over], 0
    cmp qword [l_aborted], 0
    jne .checked
    mov rdi, [l_final]
    call ctx_overflowed
    mov [l_over], rax
.checked:
    STREQ r13, r14, "aborted"
    jnz .failed
    STREQ r13, r14, "error"
    jnz .failed
    cmp qword [l_attempts], 0
    je .no_retry
    mov edi, 1
    xor esi, esi
    call retry_end
    mov qword [l_attempts], 0
.no_retry:
    ; a call of a reply that stopped at the output limit is never run
    STREQ r13, r14, "length"
    jnz .cut
    mov qword [l_cut], 0
    jmp .calls
.cut:
    call count_calls
    test rax, rax
    jz .calls
    inc qword [l_cut]
    cmp qword [l_cut], MAX_TRUNCATED
    jb .calls
    lea rdi, [a_run]
    KSTR rdi, r12, "stopReason", "error"
    lea rdi, [a_run]
    KSTR rdi, r12, "errorMessage", "The model did not finish writing a tool call three times in a row, so nothing was run. Its arguments were cut off at the output limit or were not valid JSON. Try a smaller task, or a lower thinking level if the replies are long."
    jmp .failed
.calls:
    cmp qword [ag_spent], 0
    jne .stop
    call count_calls
    test rax, rax
    jz .plain
    call start_tools
    jmp .out
.plain:
    lea rdi, [a_run]
    call json_new_arr
    mov rdi, rax
    call turn_end
    cmp qword [l_aborted], 0
    jne .settle
    cmp qword [l_over], 0
    jne .recover
    mov edi, 1
    call ag_dequeue
    cmp qword [rax + JN.len], 0
    je .goal
    mov rdi, rax
    call continue
    jmp .out
.goal:
    call ctx_before_settle
    test rax, rax
    jz .settle
    lea rdi, [a_run]
    mov rsi, rax
    call json_clone
    mov [l_nudge], rax
    lea rdi, [a_run]
    call json_new_arr
    mov rdi, rax
    call continue
    jmp .out
.recover:
    ; the run ends; after the compaction it goes on in a new one
    xor edi, edi
    call end_event
    mov qword [ag_busyq], 1
    mov rdi, [l_over]
    lea rsi, [recovered]
    call ctx_recover
    test rax, rax
    jnz .out
    call ctx_goal_stopped
    call run_over
    jmp .out
.stop:
    lea rdi, [a_run]
    call json_new_arr
    mov rdi, rax
    call turn_end
.settle:
    cmp qword [l_aborted], 0
    je .finish
    call ctx_goal_stopped
.finish:
    call finish_run
    jmp .out
.failed:
    lea rdi, [a_run]
    call json_new_arr
    mov rdi, rax
    call turn_end
    STREQ r13, r14, "error"
    jz .give_up
    cmp qword [l_aborted], 0
    jne .give_up
    cmp qword [l_over], 0
    jne .recover
    cmp byte [ag_auto_retry], 0
    je .give_up
    mov rdi, [l_final]
    mov rsi, [l_attempts]
    inc rsi
    call ctx_retry
    test rax, rax
    js .give_up
    mov r15, rax                    ; delay
    mov [L(0)], rdx                 ; tries
    call rpc_mode
    test eax, eax
    jz .counted
    mov edi, 1
    call end_event
    mov qword [ag_busyq], 1
.counted:
    inc qword [l_attempts]
    EVENT "auto_retry_start"
    mov rbx, rax
    lea rdi, [a_evt]
    JSETI rdi, rbx, "attempt", [l_attempts]
    lea rdi, [a_evt]
    mov rax, [L(0)]
    cmp rax, [l_attempts]
    cmovb rax, [l_attempts]
    mov [L(0)], rax
    lea rdi, [a_evt]
    JSETI rdi, rbx, "maxAttempts", [L(0)]
    lea rdi, [a_evt]
    JSETI rdi, rbx, "delayMs", r15
    JGET [l_final], "errorMessage"
    mov rdi, rax
    call ag_clone
    lea rdi, [a_evt]
    JSETN rdi, rbx, "errorMessage", rax
    mov rdi, rbx
    call ag_emit
    call ctx_omit_failed
    mov rdi, r15
    lea rsi, [retry_now]
    xor edx, edx
    call loop_timer_add
    mov [l_timer], rax
    jmp .out
.give_up:
    call ctx_goal_stopped
    cmp qword [l_attempts], 0
    je .finish_failed
    xor edi, edi
    call end_event
    JGET [l_final], "errorMessage"
    mov rsi, rax
    xor edi, edi
    call retry_end
    mov qword [l_attempts], 0
    cmp qword [l_aborted], 0
    jne .over
    mov qword [ag_busyq], 1
    lea rdi, [after_compaction]
    call ctx_threshold
    test rax, rax
    jnz .out
.over:
    call run_over
    jmp .out
.finish_failed:
    call finish_run
.out:
    LEAVE
.unsaved:
    mov rdi, rax
    call fail_run
    LEAVE

; ---- tools ----

; count_calls: tool calls in the reply.  out rax
PRIV count_calls
    ENTER
    xor r12d, r12d
    JGET [l_final], "content"
    mov rdi, rax
    call json_first
    mov rbx, rax
.next:
    test rbx, rbx
    jz .out
    JSTR rbx, "type"
    STREQ rax, rdx, "toolCall"
    jz .skip
    inc r12
.skip:
    mov rbx, [rbx + JN.next]
    jmp .next
.out:
    mov rax, r12
    cmp rax, MAX_CALLS
    jbe .ok
    mov eax, MAX_CALLS
.ok:
    LEAVE

; tool_event: a new event {type, toolCallId, toolName} in one of the two key orders.
; in  rdi, rsi = type, rdx = CALL*, ecx = 1 to put the name first     out rax = node
PRIV tool_event
    ENTER
    mov r12, rdx
    mov r13d, ecx
    call ag_event
    mov r14, rax
    test r13d, r13d
    jz .id_first
    call .name
    call .id
    jmp .out
.id_first:
    call .id
    call .name
.out:
    mov rax, r14
    LEAVE
.id:
    sub rsp, 8
    lea rdi, [a_evt]
    JSETS rdi, r14, "toolCallId", [r12 + CALL.tc + TOOLCALL.id + STR.ptr], [r12 + CALL.tc + TOOLCALL.id + STR.len]
    add rsp, 8
    ret
.name:
    sub rsp, 8
    lea rdi, [a_evt]
    JSETS rdi, r14, "toolName", [r12 + CALL.tc + TOOLCALL.name + STR.ptr], [r12 + CALL.tc + TOOLCALL.name + STR.len]
    add rsp, 8
    ret

; on_update: a tool's partial result.  in rdi = CALL*, rsi = node
PRIV on_update
    ENTER
    mov r12, rdi
    mov r13, rsi
    cmp qword [l_aborted], 0
    jne .out
    LSTR rdi, rsi, "tool_execution_update"
    mov rdx, r12
    xor ecx, ecx
    call tool_event
    mov r14, rax
    mov rdi, [r12 + CALL.tc + TOOLCALL.args]
    call ag_clone
    lea rdi, [a_evt]
    JSETN rdi, r14, "args", rax
    mov rdi, r13
    call ag_clone
    lea rdi, [a_evt]
    JSETN rdi, r14, "partialResult", rax
    mov rdi, r14
    call ag_emit
.out:
    LEAVE

; on_done: a tool ended.  in rdi = CALL*, rsi = result node, edx = 1 for an error
PRIV on_done
    ENTER
    mov r12, rdi
    mov r13, rsi
    mov r14d, edx
    cmp qword [r12 + CALL.state], 2
    je .out
    mov qword [r12 + CALL.state], 2
    mov [r12 + CALL.err], r14
    lea rdi, [a_run]
    mov rsi, r13
    call json_clone
    mov [r12 + CALL.res], rax
    ; an error always has details, if only empty ones
    test r14d, r14d
    jz .detailed
    mov rbx, rax
    JGET rbx, "details"
    test rax, rax
    jnz .detailed
    lea rdi, [a_run]
    call json_new_obj
    lea rdi, [a_run]
    JSETN rdi, rbx, "details", rax
.detailed:
    LSTR rdi, rsi, "tool_execution_end"
    mov rdx, r12
    mov ecx, 1
    call tool_event
    mov r15, rax
    mov rdi, [r12 + CALL.res]
    call ag_clone
    lea rdi, [a_evt]
    JSETN rdi, r15, "result", rax
    lea rdi, [a_evt]
    JSETB rdi, r15, "isError", r14
    mov rdi, r15
    call ag_emit
    dec qword [l_left]
    lea rdi, [schedule]
    xor esi, esi
    call loop_defer
.out:
    LEAVE

; fail_call: end a call with an error result.  in rdi = CALL*, rsi, rdx = message
PRIV fail_call
    ENTER
    mov r12, rdi
    mov r13, rsi
    mov r14, rdx
    lea rdi, [a_run]
    mov rsi, r13
    mov rdx, r14
    call arena_dup
    mov r13, rax
    lea rdi, [a_run]
    call json_new_obj
    mov r15, rax
    lea rdi, [a_run]
    call json_new_arr
    mov rbx, rax
    lea rdi, [a_run]
    JSETN rdi, r15, "content", rbx
    mov rdi, rbx
    lea rbx, [a_run]
    push rdi
    push rdi
    mov rdi, rbx
    call json_new_obj
    mov rbx, rax
    mov rdi, [rsp]
    mov rsi, rax
    call json_push
    add rsp, 16
    lea rdi, [a_run]
    KSTR rdi, rbx, "type", "text"
    lea rdi, [a_run]
    JSETS rdi, rbx, "text", r13, r14
    lea rdi, [a_run]
    call json_new_obj
    lea rdi, [a_run]
    JSETN rdi, r15, "details", rax
    mov rdi, r12
    mov rsi, r15
    mov edx, 1
    call on_done
    LEAVE

; find_tool: is a tool declared, and which set runs it?
; in  rdi, rsi = name     out rax = 1 declared, rdx = TOOLSET* or 0
PRIV find_tool
    ENTER 32
    mov r12, rdi
    mov r13, rsi
    mov rdi, [ag_defs]
    call json_first
    mov rbx, rax
.declared:
    test rbx, rbx
    jz .no
    JSTR rbx, "name"
    mov rdi, rax
    mov rsi, rdx
    mov rdx, r12
    mov rcx, r13
    call str_eq
    test eax, eax
    jnz .yes
    mov rbx, [rbx + JN.next]
    jmp .declared
.yes:
    xor r14d, r14d
.set:
    cmp r14, [ag_nsets]
    jae .builtin
    lea rax, [ag_sets]
    mov r15, [rax + r14 * 8]
    lea rdi, [a_req]
    call [r15 + TOOLSET.list]
    test rax, rax
    jle .set_next
    mov rbx, [rax + JN.ptr]
.listed:
    test rbx, rbx
    jz .set_next
    JSTR rbx, "name"
    mov rdi, rax
    mov rsi, rdx
    mov rdx, r12
    mov rcx, r13
    call str_eq
    test eax, eax
    jnz .in_set
    mov rbx, [rbx + JN.next]
    jmp .listed
.set_next:
    inc r14
    jmp .set
.in_set:
    mov eax, 1
    mov rdx, r15
    LEAVE
.builtin:
    mov eax, 1
    xor edx, edx
    LEAVE
.no:
    xor eax, eax
    xor edx, edx
    LEAVE

; start_tools: announce every call of the reply, then run them.
PRIV start_tools
    ENTER 96
    call count_calls
    mov [l_ncalls], rax
    mov [l_left], rax
    imul rsi, rax, CALL_size
    lea rdi, [a_run]
    call arena_zalloc
    mov [l_calls], rax
    mov r12, rax                    ; CALL*
    JGET [l_final], "content"
    mov rdi, rax
    call json_first
    mov rbx, rax
    mov r13, [l_ncalls]
.block:
    test rbx, rbx
    jz .announced
    test r13, r13
    jz .announced
    JSTR rbx, "type"
    STREQ rax, rdx, "toolCall"
    jz .block_next
    JSTR rbx, "id"
    mov [r12 + CALL.tc + TOOLCALL.id + STR.ptr], rax
    mov [r12 + CALL.tc + TOOLCALL.id + STR.len], rdx
    JSTR rbx, "name"
    mov [r12 + CALL.tc + TOOLCALL.name + STR.ptr], rax
    mov [r12 + CALL.tc + TOOLCALL.name + STR.len], rdx
    JGET rbx, "arguments"
    mov r14, rax
    mov rdi, rax
    call json_type
    cmp eax, JT_OBJ
    je .args
    lea rdi, [a_run]
    call json_new_obj
    mov r14, rax
.args:
    mov [r12 + CALL.tc + TOOLCALL.args], r14
    lea rax, [r12 + CALL.arena]
    mov [r12 + CALL.tc + TOOLCALL.arena], rax
    mov rax, [ag_cwd + STR.ptr]
    mov [r12 + CALL.tc + TOOLCALL.cwd + STR.ptr], rax
    mov rax, [ag_cwd + STR.len]
    mov [r12 + CALL.tc + TOOLCALL.cwd + STR.len], rax
    mov rax, [ag_model]
    mov [r12 + CALL.tc + TOOLCALL.model], rax
    lea rax, [on_update]
    mov [r12 + CALL.tc + TOOLCALL.update], rax
    lea rax, [on_done]
    mov [r12 + CALL.tc + TOOLCALL.done], rax
    mov [r12 + CALL.tc + TOOLCALL.ctx], r12
    ; which file it changes
    STREQ [r12 + CALL.tc + TOOLCALL.name + STR.ptr], [r12 + CALL.tc + TOOLCALL.name + STR.len], "edit"
    jnz .changes
    STREQ [r12 + CALL.tc + TOOLCALL.name + STR.ptr], [r12 + CALL.tc + TOOLCALL.name + STR.len], "write"
    jz .announce
.changes:
    JSTR r14, "path"
    test rax, rax
    jz .announce
    mov rcx, rdx
    mov r8, rdx
    mov rcx, rax
    lea rdi, [a_run]
    mov rsi, [ag_cwd + STR.ptr]
    mov rdx, [ag_cwd + STR.len]
    call path_resolve
    mov [r12 + CALL.path + STR.ptr], rax
    mov [r12 + CALL.path + STR.len], rdx
.announce:
    LSTR rdi, rsi, "tool_execution_start"
    mov rdx, r12
    mov ecx, 1
    call tool_event
    mov r15, rax
    mov rdi, r14
    call ag_clone
    lea rdi, [a_evt]
    JSETN rdi, r15, "args", rax
    mov rdi, r15
    call ag_emit
    add r12, CALL_size
    dec r13
.block_next:
    mov rbx, [rbx + JN.next]
    jmp .block
.announced:
    call schedule
    LEAVE

; shell_start: a shell command is announced with an empty update before its output, as in Pi.
; in  r12 = CALL* of a built-in tool
PRIV shell_start
    push rbx
    STREQ [r12 + CALL.tc + TOOLCALL.name + STR.ptr], [r12 + CALL.tc + TOOLCALL.name + STR.len], "bash"
    jz .out
    mov rbx, [r12 + CALL.tc + TOOLCALL.args]
    JSTR rbx, "command"
    test rax, rax
    jz .out
    JGET rbx, "background"
    mov rdi, rax
    xor esi, esi
    call json_bool
    test eax, eax
    jnz .out
    lea rdi, [a_run]
    call json_new_obj
    mov rbx, rax
    lea rdi, [a_run]
    call json_new_arr
    lea rdi, [a_run]
    JSETN rdi, rbx, "content", rax
    mov rdi, r12
    mov rsi, rbx
    call on_update
.out:
    pop rbx
    ret

; begin_call: start the tool of a call.  in rdi = TOOLCALL*      out as tool_start
PRIV begin_call
    ENTER
    lea r12, [rdi - CALL.tc]
    mov rax, [r12 + CALL.set]
    test rax, rax
    jz .builtin
    call [rax + TOOLSET.start]
    LEAVE
.builtin:
    call shell_start
    lea rdi, [r12 + CALL.tc]
    call tool_start
    LEAVE

; cancel_call: stop it.  in rdi = handle, rsi = TOOLCALL*
PRIV cancel_call
    mov rax, [rsi - CALL.tc + CALL.set]
    test rax, rax
    jz tool_cancel
    jmp [rax + TOOLSET.cancel]

; launch: run one call.  in rdi = CALL*
PRIV launch
    ENTER 64
    mov r12, rdi
    mov qword [r12 + CALL.state], 1
    cmp qword [l_aborted], 0
    jne .aborted
    JSTR [l_final], "stopReason"
    STREQ rax, rdx, "length"
    jnz .length
    mov rdi, [r12 + CALL.tc + TOOLCALL.name + STR.ptr]
    mov rsi, [r12 + CALL.tc + TOOLCALL.name + STR.len]
    call find_tool
    test rax, rax
    jz .unknown
    mov [r12 + CALL.set], rdx
    cmp byte [ag_refuse], 0
    jne .refused
    cmp byte [ag_policy], 0
    je .go
    ; hooks, rules, mode and the user's answer come first
    xor ecx, ecx
    cmp qword [r12 + CALL.set], 0
    sete cl
    lea rdi, [r12 + CALL.tc]
    lea rsi, [begin_call]
    lea rdx, [cancel_call]
    call policy_start
    jmp .started
.go:
    lea rdi, [r12 + CALL.tc]
    call begin_call
.started:
    test rax, rax
    js .denied
    mov [r12 + CALL.handle], rax
    LEAVE
.denied:
    mov rdi, rax
    call err_text
    mov rsi, rax
    jmp .error
.aborted:
    LSTR rsi, rdx, "Request aborted"
    jmp .error
.refused:
    cmp byte [l_told], 0
    jne .refusal
    mov byte [l_told], 1
    mov rdi, [ag_args]
    call args_interactive
    test eax, eax
    jnz .refusal                    ; the terminal shows the result
    ERRLN "Typo did not run `%s`: the assembly build cannot enforce a permission mode, permissions.json or hooks yet. To allow it, use --permission-mode unrestricted without them.", qword [r12 + CALL.tc + TOOLCALL.name + STR.ptr], qword [r12 + CALL.tc + TOOLCALL.name + STR.len]
.refusal:
    LSTR rsi, rdx, "Tools are disabled: the assembly build cannot enforce a permission mode, permissions.json or hooks yet. Without them, --permission-mode unrestricted allows tools."
    jmp .error
.unknown:
    mov r13, [r12 + CALL.tc + TOOLCALL.name + STR.ptr]
    mov r14, [r12 + CALL.tc + TOOLCALL.name + STR.len]
    lea rbx, [L(0)]
    xor eax, eax
    mov [L(0)], rax
    mov [L(8)], rax
    mov [L(16)], rax
    BFMT rbx, "Tool %s not found", r13, r14
    mov rdi, r12
    mov rsi, [L(0)]
    mov rdx, [L(8)]
    call fail_call
    lea rdi, [L(0)]
    call buf_free
    LEAVE
.length:
    mov r13, [r12 + CALL.tc + TOOLCALL.name + STR.ptr]
    mov r14, [r12 + CALL.tc + TOOLCALL.name + STR.len]
    lea rbx, [L(0)]
    xor eax, eax
    mov [L(0)], rax
    mov [L(8)], rax
    mov [L(16)], rax
    BFMT rbx, 'Tool call "%s" was not executed: its arguments were cut off by the output token limit or were not valid JSON. Nothing in this reply was run. Send the call again with complete, correctly escaped arguments; write a large file in several smaller steps.', r13, r14
    mov rdi, r12
    mov rsi, [L(0)]
    mov rdx, [L(8)]
    call fail_call
    lea rdi, [L(0)]
    call buf_free
    LEAVE
.error:
    mov rdi, r12
    call fail_call
    LEAVE

; blocked: must a call wait for an earlier change of the same file?
; in  rdi = index           out eax
PRIV blocked
    ENTER
    imul r12, rdi, CALL_size
    add r12, [l_calls]
    cmp qword [r12 + CALL.path + STR.ptr], 0
    je .no
    mov rbx, [l_calls]
.next:
    cmp rbx, r12
    jae .no
    cmp qword [rbx + CALL.state], 2
    je .skip
    cmp qword [rbx + CALL.path + STR.ptr], 0
    je .skip
    mov rdi, [rbx + CALL.path + STR.ptr]
    mov rsi, [rbx + CALL.path + STR.len]
    mov rdx, [r12 + CALL.path + STR.ptr]
    mov rcx, [r12 + CALL.path + STR.len]
    call str_eq
    test eax, eax
    jnz .yes
.skip:
    add rbx, CALL_size
    jmp .next
.yes:
    mov eax, 1
    LEAVE
.no:
    xor eax, eax
    LEAVE

; schedule: start every call that may run; when all have ended, go on.
PRIV schedule
    ENTER
    cmp qword [l_calls], 0
    je .out
    xor ebx, ebx
.next:
    cmp rbx, [l_ncalls]
    jae .check
    imul r12, rbx, CALL_size
    add r12, [l_calls]
    cmp qword [r12 + CALL.state], 0
    jne .skip
    mov rdi, rbx
    call blocked
    test eax, eax
    jnz .skip
    mov rdi, r12
    call launch
.skip:
    inc rbx
    jmp .next
.check:
    cmp qword [l_left], 0
    jne .out
    call collect
.out:
    LEAVE

; collect: the results become toolResult messages, in the order of the calls.
PRIV collect
    ENTER 48
    mov r12, [l_calls]
    mov qword [l_calls], 0
    lea rdi, [a_run]
    call json_new_arr
    mov r13, rax                    ; results
    mov qword [L(0)], 1             ; every result asks to stop
    mov rbx, [l_ncalls]
.next:
    test rbx, rbx
    jz .done
    lea rdi, [a_run]
    mov rsi, [r12 + CALL.res]
    call json_clone
    mov r14, rax
    cmp byte [r14 + JN.type], JT_OBJ
    je .object
    lea rdi, [a_run]
    call json_new_obj
    mov r14, rax
.object:
    JGET r14, "terminate"
    mov rdi, rax
    xor esi, esi
    call json_bool
    test eax, eax
    jnz .terminates
    mov qword [L(0)], 0
.terminates:
    mov rdi, r14
    LSTR rsi, rdx, "terminate"
    call json_remove
    mov rdi, r14
    LSTR rsi, rdx, "structuredContent"
    call json_remove
    lea rdi, [a_run]
    KSTR rdi, r14, "role", "toolResult"
    lea rdi, [a_run]
    JSETS rdi, r14, "toolName", [r12 + CALL.tc + TOOLCALL.name + STR.ptr], [r12 + CALL.tc + TOOLCALL.name + STR.len]
    lea rdi, [a_run]
    JSETS rdi, r14, "toolCallId", [r12 + CALL.tc + TOOLCALL.id + STR.ptr], [r12 + CALL.tc + TOOLCALL.id + STR.len]
    call time_now_ms
    mov r15, rax
    lea rdi, [a_run]
    JSETI rdi, r14, "timestamp", r15
    lea rdi, [a_run]
    JSETB rdi, r14, "isError", [r12 + CALL.err]
    mov rdi, r14
    call whole_message
    test rax, rax
    js .unsaved
    lea rdi, [a_run]
    mov rsi, r14
    call json_clone
    mov rdi, r13
    mov rsi, rax
    call json_push
    lea rdi, [r12 + CALL.arena]
    call arena_free
    add r12, CALL_size
    dec rbx
    jmp .next
.done:
    mov rdi, r13
    call turn_end
    cmp qword [ag_spent], 0
    jne .end
    cmp qword [l_aborted], 0
    jne .stopped
    mov edi, [L(0)]
    call ag_dequeue
    mov r14, rax
    cmp qword [r14 + JN.len], 0
    jne .on
    cmp qword [L(0)], 0
    jne .end
.on:
    mov rdi, r14
    call continue
    LEAVE
.stopped:
    ; as the Rust version: the next request is the one that reports the abort
    call turn_start
    call request
    LEAVE
.end:
    call end_run
    LEAVE
.unsaved:
    mov r15, rax
.free:
    lea rdi, [r12 + CALL.arena]
    call arena_free
    add r12, CALL_size
    dec rbx
    jnz .free
    mov rdi, r15
    call fail_run
    LEAVE

; ---- entry points ----

; agent_tell_cut_off: the terminal's runs tell the model of a stopped or lost reply.
FUNC agent_tell_cut_off
    mov byte [l_tells], 1
    ret

; cut_off_note: the hidden note that goes before a message when the last request was stopped,
; or its reply was lost to an error: neither attempt is replayed to the model.  Only the
; terminal says so; the transcripts of the other modes stay as Pi writes them.
; out as keep
PRIV cut_off_note
    ENTER
    cmp byte [l_tells], 0
    je .out
    lea rdi, [a_run]
    call sess_branch
    test rax, rax
    jle .out
    ; the attempts since the last question: r12 = the newest, r13, r14 = the last text said
    xor r12d, r12d
    xor r13d, r13d
    mov rdi, rax
    call json_first
    mov rbx, rax
.entry:
    test rbx, rbx
    jz .judge
    JGET rbx, "message"
    mov r15, rax
    test rax, rax
    jz .next
    JSTR r15, "role"
    test rax, rax
    jz .next
    STREQ rax, rdx, "assistant"
    jnz .attempt
    JSTR r15, "role"
    STREQ rax, rdx, "system"
    jnz .next
    xor r12d, r12d                  ; asked anew, or a tool answered
    xor r13d, r13d
    jmp .next
.attempt:
    mov r12, r15
    JSTR r15, "stopReason"
    STREQ rax, rdx, "aborted"
    jnz .part
    JSTR r15, "stopReason"
    STREQ rax, rdx, "error"
    jnz .part
    xor r13d, r13d
    jmp .next
.part:
    JGET r15, "content"
    mov rdi, rax
    call json_first
    mov r15, rax
.block:
    test r15, r15
    jz .next
    JSTR r15, "text"
    test rdx, rdx
    jz .block_next
    mov r13, rax
    mov r14, rdx
.block_next:
    mov r15, [r15 + JN.next]
    jmp .block
.next:
    mov rbx, [rbx + JN.next]
    jmp .entry
.judge:
    test r12, r12
    jz .out
    mov qword [l_note + BUF.len], 0
    lea rbx, [l_note]
    JSTR r12, "stopReason"
    mov r15, rax
    mov r12, rdx
    test rax, rax
    jz .out
    STREQ r15, r12, "aborted"
    jz .lost
    mov rdi, rbx
    LSTR rsi, rdx, "Note from Typo: the user stopped the previous request before it finished. Do not continue it unless asked."
    call buf_append
    jmp .add
.lost:
    STREQ r15, r12, "error"
    jz .out
    test r13, r13
    jz .out
    BFMT rbx, "Note from Typo, not written by the user: an error cut off your previous reply. This is as much of your reply as the user saw:%c%c%s", 10, 10, r13, r14
.add:
    lea rdi, [a_run]
    call json_new_obj
    mov r12, rax
    lea rdi, [a_run]
    KSTR rdi, r12, "customType", "cut-off-reply"
    mov r13, [l_note + BUF.ptr]
    mov r14, [l_note + BUF.len]
    lea rdi, [a_run]
    JSETS rdi, r12, "content", r13, r14
    lea rdi, [a_run]
    KSTR rdi, r12, "timestamp", ""  ; keeps the place that Rust gives it; sess_append sets it
    lea rdi, [a_run]
    JSETB rdi, r12, "display", 0
    lea rdi, [a_run]
    KSTR rdi, r12, "type", "custom_message"
    mov rdi, r12
    call sess_append
    LEAVE
.out:
    xor eax, eax
    LEAVE

; ag_start: the deferred beginning of a run, so that agent_prompt returns first.
PRIV start
    ENTER
    ; hooks may refuse the message or add to it
    mov rdi, [l_input]
    lea rsi, [a_run]
    call pol_prompt_hooks
    test eax, eax
    jnz .blocked
    lea rdi, [after_pre_prompt]
    call ctx_pre_prompt
    test rax, rax
    jnz .out
    call start_run
.out:
    LEAVE
.blocked:
    call prompt_begun
    call run_over
    LEAVE

PRIV after_pre_prompt
    jmp start_run

PRIV start_run
    ENTER
    call prompt_begun
    lea rdi, [a_run]
    call json_new_arr
    mov [l_msgs], rax
    EVENT "agent_start"
    mov rdi, rax
    call ag_emit
    call turn_start
    mov byte [ag_tools_dirty], 0
    call system_update
    JERR .failed
    call cut_off_note
    JERR .failed
    mov rdi, [l_input]
    call user_message
    JERR .failed
    mov edi, 1
    call ag_dequeue
    mov rdi, rax
    call next_turn
    LEAVE
.failed:
    mov rdi, rax
    call fail_run
    LEAVE

; prompt_begun: tell who asked for the prompt that it was taken
PRIV prompt_begun
    xor eax, eax
    xchg rax, [ag_on_start]
    test rax, rax
    jnz .call
    ret
.call:
    jmp rax

; agent_prompt: start a run with a message.
; in  rdi, rsi = text, rdx = images or 0     out rax = 0 / -E_MSG
FUNC agent_prompt
    ENTER
    mov r12, rdi
    mov r13, rsi
    mov r14, rdx
    cmp qword [ag_busyq], 0
    jne .busy
    cmp qword [ag_model], 0
    je .no_model
    mov rdi, [ag_model]
    call cb_resolve                 ; bad budget settings refuse the prompt
    test rax, rax
    js .out
    call sess_hold
    test rax, rax
    js .out
    mov [l_hold], rax
    ; the images may lie in the arena about to be reset
    lea rdi, [arena_tmp]
    call arena_mark
    mov r15, rax
    mov rbx, rdx
    xor eax, eax
    test r14, r14
    jz .reset
    lea rdi, [arena_tmp]
    mov rsi, r14
    call json_clone
    mov r14, rax
.reset:
    lea rdi, [a_run]
    mov rsi, r12
    mov rdx, r13
    lea rdi, [arena_tmp]
    call arena_dup
    mov r12, rax
    lea rdi, [a_run]
    call arena_reset
    lea rdi, [a_run]
    mov rsi, r12
    mov rdx, r13
    call arena_dup
    mov r12, rax
    lea rdi, [a_run]
    call json_new_obj
    mov [l_input], rax
    lea rdi, [a_run]
    JSETS rdi, [l_input], "text", r12, r13
    test r14, r14
    jz .go
    lea rdi, [a_run]
    mov rsi, r14
    call json_clone
    lea rdi, [a_run]
    JSETN rdi, [l_input], "images", rax
.go:
    lea rdi, [arena_tmp]
    mov rsi, r15
    mov rdx, rbx
    call arena_release
    mov qword [l_aborted], 0
    mov qword [l_attempts], 0
    mov qword [l_cut], 0
    mov qword [ag_spent], 0
    mov qword [ag_busyq], 1
    mov qword [ag_idle], 0
    mov qword [ag_failure + STR.ptr], 0
    call pol_stop_reset
    lea rdi, [start]
    xor esi, esi
    call loop_defer
    xor eax, eax
.out:
    LEAVE
.busy:
    ERRF "Agent is already processing a prompt. Use steer() or followUp() to queue messages, or wait for completion."
    LEAVE
.no_model:
    ERRF "%s", qword [ag_model_error + STR.ptr], qword [ag_model_error + STR.len]
    LEAVE

; ag_retrying: out eax = 1 while a retry is waiting
FUNC ag_retrying
    xor eax, eax
    cmp qword [l_timer], 0
    setne al
    ret

; agent_busy: out eax = 1 while a run is active
FUNC agent_busy
    mov eax, [ag_busyq]
    ret

; agent_abort: stop the run; agent_end still follows.
FUNC agent_abort
    ENTER
    call ctx_abort
    cmp qword [ag_busyq], 0
    je .out
    cmp qword [l_aborted], 0
    jne .out
    mov qword [l_aborted], 1
    cmp qword [l_handle], 0
    je .timer
    mov rdi, [l_handle]
    call prov_cancel
    jmp .out
.timer:
    cmp qword [l_timer], 0
    je .tools
    mov rdi, [l_timer]
    call loop_timer_del
    mov qword [l_timer], 0
    call end_run
    EVENT "auto_retry_end"
    mov r12, rax
    lea rdi, [a_evt]
    JSETB rdi, r12, "success", 0
    lea rdi, [a_evt]
    JSETI rdi, r12, "attempt", [l_attempts]
    lea rdi, [a_evt]
    KSTR rdi, r12, "finalError", "Retry cancelled"
    mov rdi, r12
    call ag_emit
    mov qword [l_attempts], 0
    jmp .out
.tools:
    cmp qword [l_calls], 0
    je .out
    xor ebx, ebx
.cancel:
    cmp rbx, [l_ncalls]
    jae .kick
    cmp qword [l_calls], 0
    je .out
    imul r12, rbx, CALL_size
    add r12, [l_calls]
    inc rbx
    cmp qword [r12 + CALL.state], 1
    jne .cancel
    mov rdi, [r12 + CALL.handle]
    call policy_cancel
    test eax, eax
    jnz .cancel
    mov rdi, [r12 + CALL.handle]
    lea rsi, [r12 + CALL.tc]
    call cancel_call
    jmp .cancel
.kick:
    lea rdi, [schedule]
    xor esi, esi
    call loop_defer
.out:
    LEAVE
