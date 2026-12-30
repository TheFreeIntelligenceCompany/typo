; Module "agent": settings of the running agent, its events and its queues.
; Specification: agent.rs, events.rs, rpc.rs, thinking.rs, resources.rs in ../src.
; The turn loop is agent_loop.asm, the system prompt agent_prompt.asm, print and json mode
; agent_print.asm, RPC agent_rpc.asm and --describe agent_describe.asm.
%include "src/agent.inc"

MAX_SETS equ 8
MAX_SUBS equ 4
API mcp_init

section .bss
alignb 8
ag_args:        resq 1
ag_model:       resq 1              ; model node in arena_perm, or 0
ag_think:       resb STR_size
ag_defs:        resq 1              ; array node of {name, description, parameters}
ag_names:       resb BUF_size       ; STR rows: the selected tool names
ag_cwd:         resb STR_size
ag_ready:       resb 1
ag_settings:    resq 1
ag_sets:        resq MAX_SETS       ; TOOLSET*
ag_nsets:       resq 1
ag_subs:        resq MAX_SUBS * 2   ; callback, context
ag_nsubs:       resq 1
ag_depth:       resq 1
ag_steer:       resq 1              ; array nodes of {text, images} in a_q
ag_follow:      resq 1
ag_max_retries: resq 1
ag_model_error: resb STR_size       ; why there is no model
ag_busyq:       resq 1              ; 1 while a run is active
ag_idle:        resq 1              ; its opposite, for loop_run_until
a_run:          resb ARENA_size     ; one run: its new messages and tool calls
a_req:          resb ARENA_size     ; one model request
a_evt:          resb ARENA_size     ; event nodes, reset when the last emit returns
a_q:            resb ARENA_size
ag_all_steer:   resb 1
ag_all_follow:  resb 1
ag_auto_compact: resb 1
ag_auto_retry:  resb 1
alignb 8
ag_rules_note:  resb STR_size           ; what to tell the user about that, or 0
ag_refuse:      resb 1              ; a permission mode is asked for that cannot be enforced
ag_policy:      resb 1              ; policy_check exists and is to be asked
ag_tools_dirty: resb 1              ; the declarations changed since the last system message

section .rodata
%macro NAME 1
    [section .rodata.names]
%%s: db %1
%%e:
    __SECT__
    dq %%s, %%e - %%s
%endmacro
align 8
ag_level_names:
    NAME "off"
    NAME "minimal"
    NAME "low"
    NAME "medium"
    NAME "high"
    NAME "xhigh"
    NAME "max"
LEVELS equ 7
base_tools:
    NAME "read"
    NAME "bash"
    NAME "edit"
    NAME "write"

section .text

; ag_event: a new event object in a_evt.
; in  rdi, rsi = type       out rax = object node
FUNC ag_event
    ENTER 32
    mov r12, rdi
    mov r13, rsi
    lea rdi, [a_evt]
    call json_new_obj
    mov r14, rax
    lea rdi, [a_evt]
    JSETS rdi, r14, "type", r12, r13
    mov rax, r14
    LEAVE

; ag_clone: copy a node into a_evt, so that it can be put into an event.
; in  rdi = node or 0       out rax = the copy (null for 0)
FUNC ag_clone
    mov rsi, rdi
    lea rdi, [a_evt]
    jmp json_clone

; ag_emit: hand an event to every subscriber. The node is only valid during the call.
; in  rdi = event node
FUNC ag_emit
    ENTER
    mov r12, rdi
    inc qword [ag_depth]
    xor ebx, ebx
.next:
    cmp rbx, [ag_nsubs]
    jae .done
    mov rax, rbx
    shl rax, 4
    lea rcx, [ag_subs]
    mov rdi, [rcx + rax + 8]
    mov rsi, r12
    call [rcx + rax]
    inc rbx
    jmp .next
.done:
    dec qword [ag_depth]
    jnz .out
    lea rdi, [a_evt]
    call arena_reset
.out:
    LEAVE

; agent_subscribe: in rdi = callback(rdi = context, rsi = event node), rsi = context
FUNC agent_subscribe
    mov rax, [ag_nsubs]
    cmp rax, MAX_SUBS
    jae .full
    mov rcx, rax
    shl rcx, 4
    lea rdx, [ag_subs]
    mov [rdx + rcx], rdi
    mov [rdx + rcx + 8], rsi
    inc rax
    mov [ag_nsubs], rax
    xor eax, eax
    ret
.full:
    mov rax, -E_TOOBIG
    ret

; level_index: in rdi, rsi = level text    out rax = 0..6, or -1
PRIV level_index
    ENTER
    mov r12, rdi
    mov r13, rsi
    xor ebx, ebx
.next:
    mov rax, rbx
    shl rax, 4
    lea rcx, [ag_level_names]
    mov rdx, [rcx + rax]
    mov rcx, [rcx + rax + 8]
    mov rdi, r12
    mov rsi, r13
    call str_eq
    test eax, eax
    jnz .found
    inc ebx
    cmp ebx, LEVELS
    jb .next
    mov rax, -1
    LEAVE
.found:
    mov rax, rbx
    LEAVE

; level_ok: does this model offer a level?
; in  rdi = model node or 0, esi = level index     out eax = 1 / 0
PRIV level_ok
    ENTER
    mov r12, rdi
    mov r13d, esi
    mov eax, 1
    test r12, r12
    jz .out
    JGET r12, "reasoning"
    mov rdi, rax
    xor esi, esi
    call json_bool
    test eax, eax
    jnz .reasoning
    xor eax, eax
    test r13d, r13d
    sete al
    jmp .out
.reasoning:
    JGET r12, "thinkingLevelMap"
    mov rdi, rax
    mov eax, r13d
    shl rax, 4
    lea rcx, [ag_level_names]
    mov rsi, [rcx + rax]
    mov rdx, [rcx + rax + 8]
    call json_get
    test rax, rax
    jz .unlisted
    cmp byte [rax + JN.type], JT_NULL
    setne al
    movzx eax, al
    jmp .out
.unlisted:
    xor eax, eax
    cmp r13d, 5                     ; xhigh and max must be listed
    setb al
.out:
    LEAVE

; ag_clamp: the level a model gets when one is asked for (thinking.rs clamp).
; in  rdi = model or 0, rsi, rdx = requested     out rax, rdx = level name (constant)
FUNC ag_clamp
    ENTER
    mov r12, rdi
    mov rdi, rsi
    mov rsi, rdx
    call level_index
    xor r13d, r13d
    test rax, rax
    cmovns r13, rax
    mov rbx, r13
.up:
    cmp rbx, LEVELS
    jae .down_start
    mov rdi, r12
    mov esi, ebx
    call level_ok
    test eax, eax
    jnz .take
    inc rbx
    jmp .up
.down_start:
    mov rbx, r13
.down:
    dec rbx
    js .off
    mov rdi, r12
    mov esi, ebx
    call level_ok
    test eax, eax
    jnz .take
    jmp .down
.off:
    xor ebx, ebx
.take:
    mov rax, rbx
    shl rax, 4
    lea rcx, [ag_level_names]
    mov rdx, [rcx + rax + 8]
    mov rax, [rcx + rax]
    LEAVE

; ag_levels: the levels of a model.
; in  rdi = ARENA*, rsi = model or 0      out rax = array node of names
FUNC ag_levels
    ENTER
    mov r12, rdi
    mov r13, rsi
    call json_new_arr
    mov r14, rax
    xor ebx, ebx
.next:
    mov rdi, r13
    mov esi, ebx
    call level_ok
    test eax, eax
    jz .skip
    mov rax, rbx
    shl rax, 4
    lea rcx, [ag_level_names]
    mov rsi, [rcx + rax]
    mov rdx, [rcx + rax + 8]
    mov rdi, r12
    call json_new_str
    mov rdi, r14
    mov rsi, rax
    call json_push
.skip:
    inc ebx
    cmp ebx, LEVELS
    jb .next
    mov rax, r14
    LEAVE

; agent_model: out rax = current model node or 0
FUNC agent_model
    mov rax, [ag_model]
    ret

; agent_thinking: out rax, rdx = level
FUNC agent_thinking
    mov rax, [ag_think + STR.ptr]
    mov rdx, [ag_think + STR.len]
    test rax, rax
    jnz .out
    LSTR rax, rdx, "off"
.out:
    ret

; record_model / record_thinking: append the session entry of a change.  out rax < 0 = error
PRIV record_model
    ENTER
    xor eax, eax
    mov r12, [ag_model]
    test r12, r12
    jz .out
    EVENT "model_change"
    mov r13, rax
    JSTR r12, "provider"
    mov r14, rax
    mov r15, rdx
    lea rdi, [a_evt]
    JSETS rdi, r13, "provider", r14, r15
    JSTR r12, "id"
    mov r14, rax
    mov r15, rdx
    lea rdi, [a_evt]
    JSETS rdi, r13, "modelId", r14, r15
    mov rdi, r13
    call sess_append
.out:
    LEAVE

PRIV record_thinking
    ENTER
    EVENT "thinking_level_change"
    mov r13, rax
    lea rdi, [a_evt]
    JSETS rdi, r13, "thinkingLevel", [ag_think + STR.ptr], [ag_think + STR.len]
    mov rdi, r13
    call sess_append
    LEAVE

; emit_level: the thinking_level_changed event
PRIV emit_level
    ENTER
    EVENT "thinking_level_changed"
    mov r13, rax
    lea rdi, [a_evt]
    JSETS rdi, r13, "level", [ag_think + STR.ptr], [ag_think + STR.len]
    mov rdi, r13
    call ag_emit
    LEAVE

; agent_set_thinking: clamp to the model, keep, record and tell.
; in  rdi, rsi = level      out rax = 0 / error, nothing is changed then
FUNC agent_set_thinking
    ENTER
    mov rdx, rsi
    mov rsi, rdi
    mov rdi, [ag_model]
    call ag_clamp
    mov r12, rax
    mov r13, rdx
    mov rdi, [ag_think + STR.ptr]
    mov rsi, [ag_think + STR.len]
    mov rcx, rdx
    mov rdx, rax
    call str_eq
    test eax, eax
    jnz .out
    mov rbx, [ag_think + STR.ptr]
    mov r14, [ag_think + STR.len]
    mov [ag_think + STR.ptr], r12
    mov [ag_think + STR.len], r13
    call record_thinking
    test rax, rax
    js .failed
    call emit_level
.out:
    xor eax, eax
    LEAVE
.failed:
    mov [ag_think + STR.ptr], rbx
    mov [ag_think + STR.len], r14
    LEAVE

; agent_set_model: in rdi = model node      out rax = 0 / error
FUNC agent_set_model
    ENTER
    mov rsi, rdi
    lea rdi, [arena_perm]
    call json_clone
    mov rbx, [ag_model]
    mov [ag_model], rax
    call record_model
    test rax, rax
    js .failed
    xor eax, eax
    mov rdi, [ag_think + STR.ptr]
    mov rsi, [ag_think + STR.len]
    test rdi, rdi
    jz .out
    call agent_set_thinking
.out:
    LEAVE
.failed:
    mov [ag_model], rbx
    LEAVE

; agent_toolset_add: in rdi = TOOLSET*, which stays valid     out rax = 0 / -E_TOOBIG
FUNC agent_toolset_add
    ENTER
    mov r12, rdi
    mov rax, [ag_nsets]
    cmp rax, MAX_SETS
    jae .full
    lea rcx, [ag_sets]
    mov [rcx + rax * 8], r12
    inc qword [ag_nsets]
    lea rdi, [arena_perm]
    call [r12 + TOOLSET.list]
    test rax, rax
    js .out
    jz .out
    mov rbx, [rax + JN.ptr]
.next:
    test rbx, rbx
    jz .ok
    mov r13, [rbx + JN.next]
    mov qword [rbx + JN.next], 0
    mov rdi, [ag_defs]
    test rdi, rdi
    jz .ok
    mov rsi, rbx
    call json_push
    mov rbx, r13
    jmp .next
.ok:
    xor eax, eax
.out:
    LEAVE
.full:
    mov rax, -E_TOOBIG
    LEAVE

; ---- queues ----

; ag_queue_count: queued messages.  out rax
FUNC ag_queue_count
    mov rdi, [ag_steer]
    call json_len
    push rax
    mov rdi, [ag_follow]
    call json_len
    pop rcx
    add rax, rcx
    ret

; ag_queue_event: emit queue_update {steering, followUp, type}
FUNC ag_queue_event
    ENTER
    lea rdi, [a_evt]
    call json_new_obj
    mov r12, rax
    mov rbx, [ag_steer]
    LSTR r14, r15, "steering"
    call .texts
    mov rbx, [ag_follow]
    LSTR r14, r15, "followUp"
    call .texts
    lea rdi, [a_evt]
    KSTR rdi, r12, "type", "queue_update"
    mov rdi, r12
    call ag_emit
    LEAVE
.texts:                             ; rbx = queue, r14, r15 = key; rbp is the frame
    sub rsp, 8
    lea rdi, [a_evt]
    call json_new_arr
    mov r13, rax
    test rbx, rbx
    jz .put
    mov rbx, [rbx + JN.ptr]
.row:
    test rbx, rbx
    jz .put
    JSTR rbx, "text"
    mov rsi, rax
    lea rdi, [a_evt]
    call json_new_str_copy
    mov rdi, r13
    mov rsi, rax
    call json_push
    mov rbx, [rbx + JN.next]
    jmp .row
.put:
    lea rdi, [a_evt]
    mov rsi, r12
    mov rdx, r14
    mov rcx, r15
    mov r8, r13
    call json_set
    add rsp, 8
    ret

; ---- state ----

; agent_auto_compact: out eax = 1 when a full context is to be summarised
FUNC agent_auto_compact
    movzx eax, byte [ag_auto_compact]
    ret

; ag_context: the messages the model sees, or an empty array.
; in  rdi = ARENA*      out rax = array node
FUNC ag_context
    ENTER
    mov r12, rdi
    call sess_context
    test rax, rax
    jg .out
    mov rdi, r12
    call json_new_arr
.out:
    LEAVE

; agent_state: the object of RPC get_state.  in rdi = ARENA*  out rax = node
FUNC agent_state
    ENTER 32
    mov r12, rdi
    call json_new_obj
    mov r13, rax
    call sess_id
    mov r14, rax
    mov r15, rdx
    test rax, rax
    jg .id
    xor r14d, r14d
    xor r15d, r15d
.id:
    JSETS r12, r13, "sessionId", r14, r15
    call agent_thinking
    mov r14, rax
    mov r15, rdx
    JSETS r12, r13, "thinkingLevel", r14, r15
    JSETB r12, r13, "isCompacting", 0
    mov r14, [ag_busyq]
    JSETB r12, r13, "isStreaming", r14
    movzx r14d, byte [ag_auto_compact]
    JSETB r12, r13, "autoCompactionEnabled", r14
    mov rdi, r12
    mov rsi, [ag_model]
    call json_clone
    JSETN r12, r13, "model", rax
    call sess_file
    test rax, rax
    jle .no_file
    mov r14, rax
    mov r15, rdx
    JSETS r12, r13, "sessionFile", r14, r15
.no_file:
    call sess_name
    test rax, rax
    jle .no_name
    mov r14, rax
    mov r15, rdx
    JSETS r12, r13, "sessionName", r14, r15
.no_name:
    call ag_queue_count
    mov r14, rax
    JSETI r12, r13, "pendingMessageCount", r14
    lea rdi, [arena_tmp]
    call arena_mark
    mov [L(0)], rax
    mov [L(8)], rdx
    lea rdi, [arena_tmp]
    call ag_context
    mov rdi, rax
    xor r14d, r14d
    test rdi, rdi
    jz .counted
    mov rbx, [rdi + JN.ptr]
.message:
    test rbx, rbx
    jz .counted
    inc r14
    mov rbx, [rbx + JN.next]
    jmp .message
.counted:
    lea rdi, [arena_tmp]
    mov rsi, [L(0)]
    mov rdx, [L(8)]
    call arena_release
    JSETI r12, r13, "messageCount", r14
    LSTR r14, r15, "one-at-a-time"
    cmp byte [ag_all_steer], 0
    je .steer
    LSTR r14, r15, "all"
.steer:
    JSETS r12, r13, "steeringMode", r14, r15
    LSTR r14, r15, "one-at-a-time"
    cmp byte [ag_all_follow], 0
    je .follow
    LSTR r14, r15, "all"
.follow:
    JSETS r12, r13, "followUpMode", r14, r15
    mov rax, r13
    LEAVE

; agent_session_changed: the session was replaced: take its folder, settings, model and level.
FUNC agent_session_changed
    ENTER
    call ag_queue_clear
    call sess_cwd
    test rax, rax
    jle .same_folder
    mov r12, rax
    mov r13, rdx
    mov rdi, rax
    mov rsi, rdx
    mov rdx, [ag_cwd + STR.ptr]
    mov rcx, [ag_cwd + STR.len]
    call str_eq
    test eax, eax
    jnz .same_folder
    mov rdi, [ag_args]
    mov rsi, r12
    mov rdx, r13
    call cfg_load
    test rax, rax
    jns .reloaded
    mov rdi, rax
    call err_report
.reloaded:
    call load_session
    call permission                 ; its settings and rules are others
    LEAVE
.same_folder:
    call load_session
    LEAVE

; saved_thinking: what the session of a start or switch already holds.
; out rax, rdx = level of the last thinking_level_change on the branch, 0 = no level;
;     ecx = 1 when the branch has such an entry, r8d = 1 when it has messages
PRIV saved_thinking
    ENTER 32
    xor r12d, r12d
    xor r13d, r13d
    xor r14d, r14d
    lea rdi, [arena_tmp]
    call arena_mark
    mov [L(0)], rax
    mov [L(8)], rdx
    lea rdi, [arena_tmp]
    call sess_context
    cmp qword [rax + JN.len], 0
    setne r15b
    lea rdi, [arena_tmp]
    call sess_branch
    mov rbx, [rax + JN.ptr]
.next:
    test rbx, rbx
    jz .out
    JSTR rbx, "type"
    STREQ rax, rdx, "thinking_level_change"
    jz .skip
    mov r14d, 1
    JSTR rbx, "thinkingLevel"
    mov r12, rax
    mov r13, rdx
.skip:
    mov rbx, [rbx + JN.next]
    jmp .next
.out:
    test r12, r12
    jz .release
    lea rdi, [arena_perm]
    mov rsi, r12
    mov rdx, r13
    call arena_dup
    mov r12, rax
.release:
    lea rdi, [arena_tmp]
    mov rsi, [L(0)]
    mov rdx, [L(8)]
    call arena_release
    mov rax, r12
    mov rdx, r13
    mov ecx, r14d
    movzx r8d, r15b
    LEAVE

; ---- tool selection ----

; name_index: position of a name in ag_names.  in rdi, rsi = name  out rax = index or -1
PRIV name_index
    ENTER
    mov r12, rdi
    mov r13, rsi
    xor ebx, ebx
.next:
    mov rax, rbx
    shl rax, 4
    cmp rax, [ag_names + BUF.len]
    jae .no
    add rax, [ag_names + BUF.ptr]
    mov rdi, [rax + STR.ptr]
    mov rsi, [rax + STR.len]
    mov rdx, r12
    mov rcx, r13
    call str_eq
    test eax, eax
    jnz .yes
    inc rbx
    jmp .next
.yes:
    mov rax, rbx
    LEAVE
.no:
    mov rax, -1
    LEAVE

; name_add: in rdi, rsi = name (kept), unless it is there
PRIV name_add
    ENTER
    mov r12, rdi
    mov r13, rsi
    test rsi, rsi
    jz .out
    call name_index
    test rax, rax
    jns .out
    lea rdi, [ag_names]
    mov rsi, r12
    mov rdx, r13
    call buf_str
.out:
    LEAVE

; select_tools: resources.rs initial_tool_names, then --exclude-tools
PRIV select_tools
    ENTER 48
    mov r12, [ag_args]
    cmp byte [r12 + ARGS.tool_allowlist], 0
    jne .given
    cmp byte [r12 + ARGS.no_tools], 0
    jne .given
    cmp byte [r12 + ARGS.no_builtin_tools], 0
    jne .given
    JGET [ag_settings], "defaultTools"
    mov r13, rax                    ; setting or 0
    ; do the unsigned entries give the list?
    xor r14d, r14d                  ; plain names
    xor r15d, r15d                  ; entries
    mov rdi, r13
    call json_first
    mov rbx, rax
.plain:
    test rbx, rbx
    jz .plain_done
    mov rdi, rbx
    call json_str
    test rax, rax
    jz .plain_next
    inc r15
    test rdx, rdx
    jz .plain_add
    cmp byte [rax], '+'
    je .plain_next
    cmp byte [rax], '-'
    je .plain_next
.plain_add:
    mov rdi, rax
    mov rsi, rdx
    inc r14
    call name_add
.plain_next:
    mov rbx, [rbx + JN.next]
    jmp .plain
.plain_done:
    test r13, r13
    jz .base
    test r14, r14
    jnz .signed
    test r15, r15
    jz .signed
.base:
    xor ebx, ebx
.base_next:
    mov rax, rbx
    shl rax, 4
    lea rcx, [base_tools]
    mov rdi, [rcx + rax]
    mov rsi, [rcx + rax + 8]
    call name_add
    inc ebx
    cmp ebx, 4
    jb .base_next
.signed:
    mov rdi, r13
    call json_first
    mov rbx, rax
.sign:
    test rbx, rbx
    jz .exclude
    mov rdi, rbx
    call json_str
    test rax, rax
    jz .sign_next
    test rdx, rdx
    jz .sign_next
    cmp byte [rax], '+'
    je .plus
    cmp byte [rax], '-'
    jne .sign_next
    lea rdi, [rax + 1]
    lea rsi, [rdx - 1]
    call name_remove
    jmp .sign_next
.plus:
    lea rdi, [rax + 1]
    lea rsi, [rdx - 1]
    call name_add
.sign_next:
    mov rbx, [rbx + JN.next]
    jmp .sign
.given:
    xor ebx, ebx
.given_next:
    cmp rbx, [r12 + ARGS.tools + BUF.len]
    jae .exclude
    mov rax, [r12 + ARGS.tools + BUF.ptr]
    mov rdi, [rax + rbx + STR.ptr]
    mov rsi, [rax + rbx + STR.len]
    call name_add
    add rbx, STR_size
    jmp .given_next
.exclude:
    xor ebx, ebx
.ex_next:
    cmp rbx, [r12 + ARGS.exclude_tools + BUF.len]
    jae .out
    mov rax, [r12 + ARGS.exclude_tools + BUF.ptr]
    mov rdi, [rax + rbx + STR.ptr]
    mov rsi, [rax + rbx + STR.len]
    call name_remove
    add rbx, STR_size
    jmp .ex_next
.out:
    LEAVE

PRIV name_remove
    ENTER
    call name_index
    test rax, rax
    js .out
    shl rax, 4
    mov rdi, [ag_names + BUF.ptr]
    add rdi, rax
    lea rsi, [rdi + STR_size]
    mov rdx, [ag_names + BUF.len]
    sub rdx, rax
    sub rdx, STR_size
    sub qword [ag_names + BUF.len], STR_size
    call mem_move
.out:
    LEAVE

; warn_unknown: "Warning: --tools names no tool: a, b"
; in  rdi = BUF of STR from the command line, rsi, rdx = flag
PRIV warn_unknown
    ENTER 64
    mov r12, rdi
    mov r13, rsi
    mov r14, rdx
    xor eax, eax
    mov [L(0)], rax
    mov [L(8)], rax
    mov [L(16)], rax
    xor ebx, ebx
.next:
    cmp rbx, [r12 + BUF.len]
    jae .report
    mov rax, [r12 + BUF.ptr]
    mov r15, [rax + rbx + STR.ptr]
    mov rax, [rax + rbx + STR.len]
    mov [L(32)], rax
    add rbx, STR_size
    mov rdi, r15
    mov rsi, rax
    call tool_known
    cmp eax, 1
    je .next
    mov rdi, r15
    mov rsi, [L(32)]
    LSTR rdx, rcx, "mcp__"
    call str_starts
    test eax, eax
    jnz .next
    ; and the tools the MCP module adds itself
    mov rdi, r15
    mov rsi, [L(32)]
    call mcp_tool_name
    test eax, eax
    jnz .next
    cmp qword [L(8)], 0
    je .first
    lea rdi, [L(0)]
    LSTR rsi, rdx, ", "
    call buf_append
.first:
    lea rdi, [L(0)]
    mov rsi, r15
    mov rdx, [L(32)]
    call buf_append
    jmp .next
.report:
    cmp qword [L(8)], 0
    je .out
    ERRLN "Warning: %s names no tool: %s", r13, r14, qword [L(0)], qword [L(8)]
.out:
    lea rdi, [L(0)]
    call buf_free
    LEAVE

; load_tools: the definitions of the selected built-in tools
PRIV load_tools
    ENTER 48
    xor eax, eax
    mov [L(0)], rax
    mov [L(8)], rax
    mov [L(16)], rax
    xor ebx, ebx
.next:
    cmp rbx, [ag_names + BUF.len]
    jae .define
    mov rax, [ag_names + BUF.ptr]
    mov r12, [rax + rbx + STR.ptr]
    mov r13, [rax + rbx + STR.len]
    add rbx, STR_size
    mov rdi, r12
    mov rsi, r13
    call tool_known
    cmp eax, 1
    jne .next
    lea rdi, [L(0)]
    mov rsi, r12
    mov rdx, r13
    call buf_str
    jmp .next
.define:
    lea rdi, [arena_perm]
    mov rsi, [L(0)]
    mov rdx, [L(8)]
    shr rdx, 4
    call tool_definitions
    test rax, rax
    jg .keep
    lea rdi, [arena_perm]
    call json_new_arr
.keep:
    mov [ag_defs], rax
    lea rdi, [L(0)]
    call buf_free
    LEAVE

; setting_mode: is a queue mode "all"?  in rdi, rsi = key  out eax
PRIV setting_mode
    ENTER
    mov rdx, rsi
    mov rsi, rdi
    mov rdi, [ag_settings]
    call json_get_str
    STREQ rax, rdx, "all"
    LEAVE

; nested_bool: settings.<a>.enabled, 1 when unset.  in rdi, rsi = a
PRIV setting_enabled
    ENTER
    mov rdx, rsi
    mov rsi, rdi
    mov rdi, [ag_settings]
    call json_get
    mov rdi, rax
    LSTR rsi, rdx, "enabled"
    call json_get
    mov rdi, rax
    mov esi, 1
    call json_bool
    LEAVE

; rules_file: is there a permissions.json in a folder?
; in  rdi, rsi = folder, rdx, rcx = name      out eax = 1 when there is
PRIV rules_file
    ENTER
    mov r8, rcx
    mov rcx, rdx
    mov rdx, rsi
    mov rsi, rdi
    lea rdi, [arena_perm]
    call path_join
    mov rdi, rax
    mov rsi, rdx
    call file_kind
    test eax, eax
    setnz al
    movzx eax, al
    LEAVE

; permission: can what the user asked for to limit the tools be enforced?  A mode other than
; unrestricted, permissions.json and hooks need the policy module; without it no tool runs.
; ag_rules_note = what to tell the user about it, or 0.
PRIV permission
    ENTER
    mov byte [ag_refuse], 0
    mov byte [ag_policy], 0
    mov r12, [ag_args]
    mov r13, [r12 + ARGS.permission_mode + STR.ptr]
    mov r14, [r12 + ARGS.permission_mode + STR.len]
    test r13, r13
    jnz .have
    call cfg_mode_problem
    test rax, rax
    jnz .unknown
    JSTR [ag_settings], "permissionMode"
    test rdx, rdx
    jz .have                        ; "" is no choice
    mov r13, rax
    mov r14, rdx
    mov rdi, rax
    mov rsi, rdx
    call args_permission_mode
    test rax, rax
    jnz .have
    ERRF 'Warning: settings.json has an unknown "permissionMode" `%s`, so every tool is refused. Use unrestricted, ask, auto or read-only, then start Typo again.', r13, r14
.unknown:
    mov rdi, rax
    call err_text
    lea rdi, [arena_perm]
    mov rsi, rax
    call arena_dup
    mov rbx, [ag_rules_note + STR.ptr]
    mov [ag_rules_note + STR.ptr], rax
    mov [ag_rules_note + STR.len], rdx
    mov byte [ag_refuse], 1
    test rbx, rbx
    jnz .have                       ; said already
    mov rdi, r12
    call args_interactive
    test eax, eax
    jnz .have                       ; the terminal shows it
    ERRLN "%s", qword [ag_rules_note + STR.ptr], qword [ag_rules_note + STR.len]
.have:
    mov rdi, r12
    call policy_init
    mov r15, rax
    cmp rax, -E_NOTIMPL
    jne .exists
    call env_agent_dir
    test rax, rax
    js .project
    mov rdi, rax
    mov rsi, rdx
    LSTR rdx, rcx, "permissions.json"
    call rules_file
    test eax, eax
    jnz .refuse
.project:
    mov rdi, [ag_cwd + STR.ptr]
    mov rsi, [ag_cwd + STR.len]
    LSTR rdx, rcx, ".pi/permissions.json"
    call rules_file
    test eax, eax
    jnz .refuse
    JGET [ag_settings], "hooks"
    mov rdi, rax
    call json_len
    test rax, rax
    jnz .refuse
    test r13, r13
    jz .out
    mov rdi, r13
    mov rsi, r14
    call args_permission_mode
    test rax, rax
    jz .refuse
    STREQ rax, rdx, "unrestricted"
    jnz .out
.refuse:
    mov byte [ag_refuse], 1
    jmp .out
.exists:
    mov byte [ag_policy], 1
    test r15, r15
    jns .out
    mov byte [ag_refuse], 1
.out:
    LEAVE

; load_session: folder, settings, model and level of the open session.
; out rax = 0 / error
PRIV load_session
    ENTER 32
    %define .saved    L(0)
    %define .entry    L(16)
    %define .existing L(20)
    %define .flagged  L(24)         ; the command line gives the level
    ; the folder of the session, or ours
    call sess_header
    test rax, rax
    jle .cwd
    JSTR rax, "cwd"
    test rax, rax
    jz .cwd
    mov rsi, rax
    lea rdi, [arena_perm]
    call arena_dup
    jmp .cwd_set
.cwd:
    lea rdi, [arena_perm]
    call sys_cwd
    test rax, rax
    js .out
.cwd_set:
    mov [ag_cwd + STR.ptr], rax
    mov [ag_cwd + STR.len], rdx
    call cfg_settings
    test rax, rax
    jg .settings
    lea rdi, [arena_perm]
    call json_new_obj
.settings:
    mov [ag_settings], rax
    mov rdi, [ag_args]
    call cfg_model_pick
    test rax, rax
    jg .have_model
    mov rdi, rax
    call err_text
    mov rsi, rax
    lea rdi, [arena_perm]
    call arena_dup
    mov qword [ag_model], 0
    mov [ag_model_error + STR.ptr], rax
    mov [ag_model_error + STR.len], rdx
    jmp .level
.have_model:
    mov qword [ag_model_error + STR.ptr], 0
    mov rsi, rax
    lea rdi, [arena_perm]
    call json_clone
    mov [ag_model], rax
.level:
    ; --thinking, --model x:level, what the session holds, the setting, medium
    call saved_thinking
    mov [.saved + STR.ptr], rax
    mov [.saved + STR.len], rdx
    mov [.entry], ecx
    mov [.existing], r8d
    mov dword [.flagged], 0
    mov r12, [ag_args]
    mov r13, [r12 + ARGS.thinking + STR.ptr]
    mov r14, [r12 + ARGS.thinking + STR.len]
    test r13, r13
    jnz .flag
    cmp qword [ag_model], 0
    je .stored
    call cfg_model_level
    mov r13, rax
    mov r14, rdx
    test rax, rax
    jz .stored
    cmp qword [r12 + ARGS.model + STR.ptr], 0
    je .clamp
.flag:
    mov dword [.flagged], 1
    jmp .clamp
.stored:
    cmp dword [.existing], 0
    je .setting
    mov r13, [.saved + STR.ptr]
    mov r14, [.saved + STR.len]
    test r13, r13
    jnz .clamp
.setting:
    JSTR [ag_settings], "defaultThinkingLevel"
    mov r13, rax
    mov r14, rdx
    test rax, rax
    jnz .clamp
    LSTR r13, r14, "medium"
.clamp:
    LSTR rax, rdx, "off"
    cmp qword [ag_model], 0
    je .level_set
    mov rdi, [ag_model]
    mov rsi, r13
    mov rdx, r14
    call ag_clamp
.level_set:
    mov [ag_think + STR.ptr], rax
    mov [ag_think + STR.len], rdx
    ; a new session records its model and level; one that is continued only a level that
    ; the command line changes or that it never had
    cmp dword [.existing], 0
    jne .continued
    call record_model
    test rax, rax
    js .out
    jmp .record
.continued:
    cmp dword [.entry], 0
    je .record
    cmp dword [.flagged], 0
    je .loaded
    cmp qword [ag_model], 0
    je .loaded
    mov rdi, [ag_think + STR.ptr]
    mov rsi, [ag_think + STR.len]
    mov rdx, [.saved + STR.ptr]
    mov rcx, [.saved + STR.len]
    call str_eq
    test eax, eax
    jnz .loaded
.record:
    call record_thinking
    test rax, rax
    js .out
.loaded:
    xor eax, eax
.out:
    LEAVE
    %undef .saved
    %undef .entry
    %undef .existing
    %undef .flagged

; agent_init: after sess_open: settings, model, level, tools and optional parts. The
; session and the modes both call it: a second call does nothing.
; in  rdi = ARGS*       out rax = 0 / -E_MSG
FUNC agent_init
    ENTER 32
    xor eax, eax
    cmp byte [ag_ready], 0
    jne .out
    mov byte [ag_ready], 1
    mov [ag_args], rdi
    mov qword [ag_idle], 1
    call load_session
    test rax, rax
    js .out
    LSTR rdi, rsi, "steeringMode"
    call setting_mode
    mov [ag_all_steer], al
    LSTR rdi, rsi, "followUpMode"
    call setting_mode
    mov [ag_all_follow], al
    LSTR rdi, rsi, "compaction"
    call setting_enabled
    mov [ag_auto_compact], al
    LSTR rdi, rsi, "retry"
    call setting_enabled
    mov [ag_auto_retry], al
    mov qword [ag_max_retries], 3
    JGET [ag_settings], "retry"
    mov rdi, rax
    LSTR rsi, rdx, "maxRetries"
    call json_get
    mov rdi, rax
    call json_i64
    test edx, edx
    jz .tools
    test rax, rax
    js .tools
    mov [ag_max_retries], rax
.tools:
    call permission
    call select_tools
    mov r12, [ag_args]
    lea rdi, [r12 + ARGS.tools]
    LSTR rsi, rdx, "--tools"
    call warn_unknown
    lea rdi, [r12 + ARGS.exclude_tools]
    LSTR rsi, rdx, "--exclude-tools"
    call warn_unknown
    call load_tools
    ; optional parts: each answers -E_NOTIMPL until its wave
    call agents_init
    call ctx_init
    cmp byte [r12 + ARGS.no_tools], 0
    jne .done
    mov rdi, r12
    call ext_init
    call mcp_init
.done:
    xor eax, eax
.out:
    LEAVE

; agent_declare: add a tool declaration after agent_init (MCP servers that connected
; late, tools loaded by tool_search).  in rdi = {name, description, parameters}, copied
FUNC agent_declare
    ENTER
    mov rbx, rdi
    cmp qword [ag_defs], 0
    je .out
    lea rdi, [arena_perm]
    mov rsi, rbx
    call json_clone
    mov rdi, [ag_defs]
    mov rsi, rax
    call json_push
    mov byte [ag_tools_dirty], 1
.out:
    LEAVE

; agent_undeclare: remove a declaration by name.  in rdi, rsi = name
FUNC agent_undeclare
    ENTER
    mov r12, rdi
    mov r13, rsi
    cmp qword [ag_defs], 0
    je .out
    mov byte [ag_tools_dirty], 1
    lea rdi, [arena_perm]
    call json_new_arr
    mov r14, rax
    mov rdi, [ag_defs]
    call json_first
    mov rbx, rax
.next:
    test rbx, rbx
    jz .swap
    mov r15, [rbx + JN.next]
    JSTR rbx, "name"
    mov rdi, rax
    mov rsi, rdx
    mov rdx, r12
    mov rcx, r13
    call str_eq
    test eax, eax
    jnz .drop
    mov rdi, r14
    mov rsi, rbx
    call json_push
.drop:
    mov rbx, r15
    jmp .next
.swap:
    mov [ag_defs], r14
.out:
    LEAVE

; agent_permits: may a tool call that no run makes (typo mcp serve) be carried out, under
; the permission settings these arguments give? The agent's own state is left as it was.
; in  rdi = ARGS*, rsi = TOOLCALL*      out rax = 0 allowed, 1 it needs the user's
; approval, 2 this build cannot enforce what was asked for, negative = refused (error)
FUNC agent_permits
    ENTER 64
    mov r12, rsi
    mov rax, [ag_args]
    mov [L(0)], rax
    mov rax, [ag_cwd + STR.ptr]
    mov [L(8)], rax
    mov rax, [ag_cwd + STR.len]
    mov [L(16)], rax
    mov rax, [ag_settings]
    mov [L(24)], rax
    movzx eax, word [ag_refuse]     ; ag_refuse and ag_policy
    mov [L(32)], rax
    mov [ag_args], rdi
    mov rax, [r12 + TOOLCALL.cwd + STR.ptr]
    mov [ag_cwd + STR.ptr], rax
    mov rax, [r12 + TOOLCALL.cwd + STR.len]
    mov [ag_cwd + STR.len], rax
    call cfg_settings
    mov [ag_settings], rax
    call permission
    mov ebx, 2
    cmp byte [ag_refuse], 0
    jne .restore
    xor ebx, ebx
    cmp byte [ag_policy], 0
    je .restore
    mov rdi, r12
    call policy_check
    mov rbx, rax
.restore:
    mov rax, [L(0)]
    mov [ag_args], rax
    mov rax, [L(8)]
    mov [ag_cwd + STR.ptr], rax
    mov rax, [L(16)]
    mov [ag_cwd + STR.len], rax
    mov rax, [L(24)]
    mov [ag_settings], rax
    mov eax, [L(32)]
    mov [ag_refuse], ax
    mov rax, rbx
    LEAVE
