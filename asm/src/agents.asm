; Module "agents": the tools, slash commands and RPC commands of subagents, bus,
; workflows, background shells and agent modes. Specification: subagent.rs, subagent/,
; bus.rs, workflows.rs, background_shells.rs, coordinator.rs in ../src.
; Built so far: background shells (agents_shells.asm) and saved workflows (agents_wf.asm).
; Nothing starts a subagent or joins a bus.
%include "src/agents.inc"
%include "src/agent.inc"
%include "src/agents_wf.inc"

section .bss
alignb 8
ag_has_bg:  resq 1                  ; offer background_shell
ag_has_wf:  resq 1                  ; offer workflow
ag_added:   resq 1                  ; the tool set is registered

section .rodata
align 8
agents_set: dq ag_list, ag_start, sh_cancel, 0
def_wf:     incbin "src/agents_wf.json"
def_wf_len  equ $ - def_wf
def_bg:     incbin "src/agents_bg.json"
def_bg_len  equ $ - def_bg
; tools that exist although a run may not declare them
known_names:
    db "background_shell", 0, "workflow", 0, 0
; asking for one of these by name turns delegation on
delegation_names:
    db "subagent", 0, "send_message", 0, "list_peers", 0, "wait_subagent", 0, "workflow", 0, 0

section .text

; in_rows: is the text one of the STR rows of a BUF?  in rdi = BUF*, rsi, rdx = text
; out eax = 1 / 0
PRIV in_rows
    ENTER
    mov r12, rdi
    mov r13, rsi
    mov r14, rdx
    xor ebx, ebx
.next:
    cmp rbx, [r12 + BUF.len]
    jae .no
    mov rax, [r12 + BUF.ptr]
    mov rdi, [rax + rbx]
    mov rsi, [rax + rbx + 8]
    mov rdx, r13
    mov rcx, r14
    call str_eq
    test eax, eax
    jnz .out
    add rbx, STR_size
    jmp .next
.no:
    xor eax, eax
.out:
    LEAVE

; in_names: is the text in a list of NUL-ended names?  in rdi, rsi = text, rdx = list
; out eax = 1 / 0
PRIV in_names
    ENTER
    mov r12, rdi
    mov r13, rsi
    mov r14, rdx
.next:
    cmp byte [r14], 0
    je .no
    mov rdi, r14
    call str_len
    mov r15, rax
    mov rdi, r12
    mov rsi, r13
    mov rdx, r14
    mov rcx, r15
    call str_eq
    test eax, eax
    jnz .out
    lea r14, [r14 + r15 + 1]
    jmp .next
.no:
    xor eax, eax
.out:
    LEAVE

; agents_known: in rdi, rsi = name     out eax = 1 for a tool of this module
FUNC agents_known
    lea rdx, [known_names]
    jmp in_names

; declared: does ag_defs hold a tool of this name?  in rdi, rsi     out eax
PRIV declared
    ENTER
    mov r12, rdi
    mov r13, rsi
    mov rdi, [ag_defs]
    test rdi, rdi
    jz .no
    call json_first
    mov rbx, rax
.next:
    test rbx, rbx
    jz .no
    JSTR rbx, "name"
    mov rdi, rax
    mov rsi, rdx
    mov rdx, r12
    mov rcx, r13
    call str_eq
    test eax, eax
    jnz .out
    mov rbx, [rbx + JN.next]
    jmp .next
.no:
    xor eax, eax
.out:
    LEAVE

; delegation: may this run delegate?  in r12 = ARGS*     out eax = 1 / 0
; (subagent_cfg in agent.rs; a child process is never started by this build)
PRIV delegation
    ENTER
    cmp byte [r12 + ARGS.no_subagents], 0
    jne .no
    cmp byte [r12 + ARGS.no_tools], 0
    jne .no
    cmp byte [r12 + ARGS.subagents], 0
    jne .yes
    cmp byte [r12 + ARGS.has_max_depth], 0
    jne .yes
    xor ebx, ebx
.tool:
    cmp rbx, [r12 + ARGS.tools + BUF.len]
    jae .setting
    mov rax, [r12 + ARGS.tools + BUF.ptr]
    mov rdi, [rax + rbx]
    mov rsi, [rax + rbx + 8]
    lea rdx, [delegation_names]
    call in_names
    test eax, eax
    jnz .yes
    add rbx, STR_size
    jmp .tool
.setting:
    call cfg_settings
    mov r13, rax
    JGET r13, "subagents"
    mov r14, rax
    mov rdi, rax
    mov esi, 0
    call json_bool
    test eax, eax
    jnz .yes
    ; the interactive default
    cmp byte [r12 + ARGS.no_builtin_tools], 0
    jne .no
    cmp byte [r12 + ARGS.tool_allowlist], 0
    jne .no
    mov rdi, r14                    ; "subagents": false
    mov esi, 1
    call json_bool
    test eax, eax
    jz .no
    JGET r13, "defaultTools"
    test rax, rax
    jz .interactive
    mov r14, rax
    mov rdi, rax
    call json_type
    cmp eax, JT_NULL
    je .interactive
    cmp eax, JT_ARR
    jne .no
    mov rbx, [r14 + JN.ptr]
    test rbx, rbx
    jz .no
.entry:
    test rbx, rbx
    jz .interactive
    mov rdi, rbx
    call json_str
    test rax, rax
    jz .no
    test rdx, rdx
    jz .no
    cmp byte [rax], '+'
    je .fine
    cmp byte [rax], '-'
    jne .no
    lea rdi, [rax + 1]
    lea rsi, [rdx - 1]
    lea rdx, [delegation_names]     ; "-workflow" keeps them, as it is not a subagent tool
    call in_names
    test eax, eax
    jnz .no
.fine:
    mov rbx, [rbx + JN.next]
    jmp .entry
.interactive:
    mov rdi, r12
    call args_interactive
    jmp .out
.yes:
    mov eax, 1
    jmp .out
.no:
    xor eax, eax
.out:
    LEAVE

; agents_init: decide which tools this run gets and hand them to the agent.
; out rax = 0 / error
FUNC agents_init
    ENTER
    mov r12, [ag_args]
    call delegation
    test eax, eax
    jz .out
    ; a child of another run has its own, smaller set
    LSTR rdi, rsi, "TYPO_SUBAGENT_DEPTH"
    call env_get
    test rax, rax
    jnz .out
    ; workflow waits behind load_tools unless it is asked for by name
    LSTR rsi, rdx, "workflow"
    lea rdi, [r12 + ARGS.tools]
    call in_rows
    mov ebx, eax
    lea rdi, [r12 + ARGS.exclude_tools]
    LSTR rsi, rdx, "workflow"
    call in_rows
    xor eax, 1
    and eax, ebx
    mov [ag_has_wf], rax
    ; background_shell goes with a shell tool
    LSTR rdi, rsi, "bash"
    call declared
    test eax, eax
    jz .add
    lea rdi, [r12 + ARGS.exclude_tools]
    LSTR rsi, rdx, "background_shell"
    call in_rows
    test eax, eax
    jnz .add
    cmp byte [r12 + ARGS.tool_allowlist], 0
    je .bg
    lea rdi, [r12 + ARGS.tools]
    LSTR rsi, rdx, "background_shell"
    call in_rows
    test eax, eax
    jz .add
.bg:
    mov qword [ag_has_bg], 1
.add:
    mov rax, [ag_has_bg]
    or rax, [ag_has_wf]
    jz .out
    call register
    jmp .done
.out:
    xor eax, eax
.done:
    LEAVE

PRIV register
    sub rsp, 8
    mov qword [ag_added], 1
    lea rdi, [agents_set]
    call agent_toolset_add
    add rsp, 8
    ret

; declare_control: a run without background_shell gets it with its first background
; command: the model could not read or stop that command otherwise (agent.rs).
PRIV declare_control
    ENTER
    cmp qword [ag_has_bg], 0
    jne .out
    mov r12, [ag_args]
    test r12, r12
    jz .out
    lea rdi, [r12 + ARGS.exclude_tools]
    LSTR rsi, rdx, "background_shell"
    call in_rows
    test eax, eax
    jnz .out
    mov qword [ag_has_bg], 1
    mov byte [ag_tools_dirty], 1
    cmp qword [ag_added], 0
    jne .push
    call register
    jmp .out
.push:
    lea rdi, [arena_perm]
    lea rsi, [def_bg]
    mov edx, def_bg_len
    call json_parse
    test rax, rax
    jle .out
    mov rsi, rax
    mov rdi, [ag_defs]
    test rdi, rdi
    jz .out
    call json_push
.out:
    LEAVE

; ag_json_const: parse one of the constants above.  in rdi = ARENA*, rsi, rdx = text
FUNC ag_json_const
    jmp json_parse

; TOOLSET.list: in rdi = ARENA*     out rax = array node
PRIV ag_list
    ENTER
    mov r12, rdi
    call json_new_arr
    mov r13, rax
    cmp qword [ag_has_wf], 0
    je .bg
    mov rdi, r12
    lea rsi, [def_wf]
    mov edx, def_wf_len
    call .push
.bg:
    cmp qword [ag_has_bg], 0
    je .out
    mov rdi, r12
    lea rsi, [def_bg]
    mov edx, def_bg_len
    call .push
.out:
    mov rax, r13
    LEAVE
.push:
    sub rsp, 8
    call ag_json_const
    test rax, rax
    js .bad
    mov rdi, r13
    mov rsi, rax
    call json_push
.bad:
    add rsp, 8
    ret

; TOOLSET.start: in rdi = TOOLCALL*     out rax as tool_start
PRIV ag_start
    mov rax, [rdi + TOOLCALL.name + STR.ptr]
    cmp byte [rax], 'w'
    je wf_tool
    jmp sh_tool

; agents_shell_bash: in rdi = TOOLCALL*, rsi = args     out rax = result node / -E_MSG
FUNC agents_shell_bash
    ENTER 16
    mov r12, rdi
    mov r13, rsi
    ; "timeout": seconds, optional
    xor r14d, r14d
    JGET r13, "timeout"
    test rax, rax
    jz .run
    mov rbx, rax
    mov rdi, rax
    call json_type
    cmp eax, JT_NUM
    jne .run
    mov rdi, rbx
    call json_f64
    xorpd xmm1, xmm1
    comisd xmm0, xmm1
    jbe .bad
    mov rax, __float64__(1000.0)
    movq xmm1, rax
    mulsd xmm0, xmm1
    mov rax, 0x7ff0000000000000
    movq xmm1, rax
    comisd xmm0, xmm1
    jae .bad
    mov rax, __float64__(2147483647.0)
    movq xmm1, rax
    comisd xmm0, xmm1
    ja .long
    ; round up to whole milliseconds, at least one
    roundsd xmm0, xmm0, 2
    cvttsd2si r14, xmm0
    mov eax, 1
    test r14, r14
    cmovz r14, rax
.run:
    JSTR r13, "label"
    mov rcx, rax
    mov r8, rdx
    mov [L(0)], rcx
    mov [L(8)], r8
    JSTR r13, "command"
    mov rsi, rax
    mov rdi, r12
    mov rcx, [L(0)]
    mov r8, [L(8)]
    mov r9, r14
    call sh_spawn
    test rax, rax
    js .out
    mov rbx, rax
    call declare_control
    mov rsi, rbx
    mov rdi, r12
    mov edx, 1
    call sh_started_result
    jmp .out
.bad:
    ERRF "Invalid timeout: must be a finite number of seconds"
    jmp .out
.long:
    ERRF "Invalid timeout: maximum is 2147483.647 seconds"
.out:
    LEAVE

; ag_result: {content: [{type: "text", text}], details: {}}
; in  rdi = ARENA*, rsi, rdx = text     out rax = the result, rdx = details
FUNC ag_result
    ENTER 16
    mov r12, rdi
    call tool_text_result
    mov r13, rax
    mov rdi, r12
    call json_new_obj
    mov r14, rax
    JSETN r12, r13, "details", r14
    mov rax, r13
    mov rdx, r14
    LEAVE

; ag_arg_str: a text argument, trimmed.  in rdi = object, rsi, rdx = key
; out rax, rdx = text; length 0 when absent
FUNC ag_arg_str
    sub rsp, 8
    call json_get_str
    test rax, rax
    jz .none
    mov rdi, rax
    mov rsi, rdx
    call str_trim
    add rsp, 8
    ret
.none:
    xor edx, edx
    add rsp, 8
    ret

; ag_arg_u64: a whole number argument.  in rdi = object, rsi, rdx = key, rcx = default
FUNC ag_arg_u64
    push rbx
    mov rbx, rcx
    call json_get
    mov rdi, rax
    call json_i64
    test edx, edx
    jz .default
    test rax, rax
    jns .out
.default:
    mov rax, rbx
.out:
    pop rbx
    ret

; agents_command: in rdi, rsi = name, rdx, rcx = arguments, r8 = BUF* for the answer
; out rax = 0 / negative
FUNC agents_command
    cmp esi, 6                      ; shells
    jne .other
    cmp dword [rdi], "shel"
    jne .other
    mov rdi, rdx
    mov rsi, rcx
    mov rdx, r8
    jmp sh_command
.other:
    cmp byte [rdi], 'w'             ; workflow, wf
    jne .none
    mov rdi, rdx
    mov rsi, rcx
    mov rdx, r8
    jmp wf_command
.none:
    mov rax, -E_NOTIMPL
    ret

; agents_rpc: the RPC commands of subagents and the bus. No subagent can have been
; started and no bus joined, so the lists are empty; what would need them is refused.
; in  rdi = ARENA*, rsi = command node      out rax = data node / negative
FUNC agents_rpc
    ENTER 16
    mov r12, rdi
    mov r13, rsi
    call json_new_obj
    mov r14, rax
    mov r15, [ag_args]
    call cfg_settings
    mov rbx, rax
    JGET rbx, "peerBus"
    mov rdi, rax
    xor esi, esi
    call json_bool
    or al, [r15 + ARGS.peer_bus]
    mov [L(0)], rax                 ; low byte: a peer bus is asked for
    JSTR r13, "type"
    mov [L(8)], rax
    cmp rdx, 10                     ; list_peers
    je .peers
    cmp rdx, 14                     ; list_subagents, abort_subagent, poll_bus_inbox
    jne .send
    cmp byte [rax], 'a'
    je .abort
    cmp byte [rax], 'p'
    je .inbox
    ; list_subagents
    mov rdi, r12
    call json_new_arr
    JSETN r12, r14, "subagents", rax
    mov rdi, r12
    call json_new_arr
    JSETN r12, r14, "messages", rax
    mov r13, 3
    JGET rbx, "maxSubagentDepth"
    mov rdi, rax
    call json_i64
    test edx, edx
    jz .flag
    test rax, rax
    cmovns r13, rax
.flag:
    cmp byte [r15 + ARGS.has_max_depth], 0
    je .depth
    mov r13, [r15 + ARGS.max_subagent_depth]
.depth:
    JSETI r12, r14, "maxDepth", r13
    jmp .enabled
.peers:
    cmp byte [L(0)], 0
    jne .no_bus
    mov rdi, r12
    call json_new_arr
    JSETN r12, r14, "peers", rax
.enabled:
    JSETB r12, r14, "peerBusEnabled", [L(0)]
    jmp .ok
.inbox:
    cmp byte [L(0)], 0
    jne .no_bus
    mov rdi, r12
    call json_new_arr
    JSETN r12, r14, "messages", rax
    jmp .ok
.abort:
    JSTR r13, "subagentId"
    test rax, rax
    jnz .target
    JSTR r13, "target"
    test rax, rax
    jnz .target
    JSTR r13, "handle"
    test rax, rax
    jnz .target
    JSTR r13, "id"
    test rax, rax
    jnz .target
    ERRF "Missing required field: subagentId, handle, or target"
    jmp .out
.target:
    mov r13, rax
    mov rbx, rdx
    JSETB r12, r14, "aborted", 0
    JSETS r12, r14, "target", r13, rbx
    jmp .ok
.send:
    JSTR r13, "to"
    test rdx, rdx
    jz .no_to
    JSTR r13, "message"
    test rdx, rdx
    jz .no_message
.no_bus:
    ERRF "The message bus is not implemented in the assembly build yet."
    jmp .out
.no_to:
    ERRF "send_bus_message requires `to`"
    jmp .out
.no_message:
    ERRF "send_bus_message requires `message`"
    jmp .out
.ok:
    mov rax, r14
.out:
    LEAVE
