; Module "policy": what stands between the model's tool call and the tool. In order:
; PreToolUse hooks, rules and mode, the user's answer, the tool, redaction of vault secrets
; and PostToolUse hooks (agent.rs prepare_tool_call, finalize_tool_call).
%include "src/policy.inc"
%include "src/policy_hooks.inc"

API policy_start, policy_cancel, pol_notify, pol_gate_answer
API pol_hooks_has, pol_hooks_run, pol_hooks_cancel, pol_redact
API pol_dialog_add, pol_dialog_drop
API ag_args, ag_emit, args_interactive, tui_notice

GATE_ID equ 1 << 62

%macro KSTR 4                   ; arena, object, "key", "value"
    mov rdi, %1
    mov rsi, %2
    LSTR rdx, rcx, %3
    LSTR r8, r9, %4
    call json_set_str
%endmacro

GS_PRE  equ 1                   ; hooks before the call
GS_ASK  equ 2                   ; waiting for the user
GS_RUN  equ 3                   ; the tool runs
GS_POST equ 4                   ; hooks after it

struc GATE
    .next     resq 1
    .id       resq 1
    .tc       resq 1
    .begin    resq 1            ; begin(rdi = TOOLCALL*) -> as tool_start
    .cancel   resq 1            ; cancel(rdi = handle, rsi = TOOLCALL*)
    .done     resq 1            ; the caller's own callbacks
    .update   resq 1
    .ctx      resq 1
    .own      resq 1            ; 1: a tool of Typo's own
    .state    resq 1
    .inner    resq 1
    .run      resq 1
    .force    resq 1            ; a hook asked for the user's approval
    .allowed  resq 1            ; a hook approved
    .result   resq 1
    .err      resq 1
    .reason   resb STR_size     ; why the user is asked
endstruc

section .bss
gates:     resq 1
next_id:   resq 1
told:      resq 1               ; the refusal of a run nobody watches was said once

section .rodata
no_classifier: db "No classifier/decision model is currently authenticated. Configure `TYPESAFE_API_KEY` (TypeSafe `typesafe/jev`), `CLOUDFLARE_API_KEY`, or a local `llama-cpp` classifier, or set `defaultClassifierModel` in settings.json."
no_classifier_len equ $ - no_classifier
hook_asked: db "a hook asked for approval"
hook_asked_len equ $ - hook_asked

section .text

; find: in rdi = id     out rax = GATE* or 0
PRIV find
    mov rax, [gates]
.next:
    test rax, rax
    jz .out
    cmp [rax + GATE.id], rdi
    je .out
    mov rax, [rax + GATE.next]
    jmp .next
.out:
    ret

PRIV unlink
    lea rax, [gates - GATE.next]
.next:
    mov rcx, [rax + GATE.next]
    test rcx, rcx
    jz .out
    cmp rcx, rdi
    je .found
    mov rax, rcx
    jmp .next
.found:
    mov rcx, [rcx + GATE.next]
    mov [rax + GATE.next], rcx
.out:
    ret

; policy_start: run a tool call under hooks, rules and mode.
; in  rdi = TOOLCALL*, rsi = begin, rdx = cancel, ecx = 1 for a tool of Typo's own
; out rax = handle (> 0) while it goes on, 0 when .done was already called
FUNC policy_start
    ENTER 32
    mov r12, rdi
    mov r13, rsi
    mov r14, rdx
    mov r15, rcx
    mov rdi, [r12 + TOOLCALL.arena]
    mov esi, GATE_size
    call arena_zalloc
    mov rbx, rax
    inc qword [next_id]
    mov rax, GATE_ID
    add rax, [next_id]
    mov [rbx + GATE.id], rax
    mov [rbx + GATE.tc], r12
    mov [rbx + GATE.begin], r13
    mov [rbx + GATE.cancel], r14
    mov [rbx + GATE.own], r15
    mov rax, [r12 + TOOLCALL.done]
    mov [rbx + GATE.done], rax
    mov rax, [r12 + TOOLCALL.update]
    mov [rbx + GATE.update], rax
    mov rax, [r12 + TOOLCALL.ctx]
    mov [rbx + GATE.ctx], rax
    lea rax, [gate_done]
    mov [r12 + TOOLCALL.done], rax
    cmp qword [rbx + GATE.update], 0
    je .linked
    lea rax, [gate_update]
    mov [r12 + TOOLCALL.update], rax
.linked:
    mov [r12 + TOOLCALL.ctx], rbx
    mov rax, [gates]
    mov [rbx + GATE.next], rax
    mov [gates], rbx
    mov r15, [rbx + GATE.id]
    mov edi, EV_PRE_TOOL
    call pol_hooks_has
    test eax, eax
    jz .decide
    mov rdi, rbx
    call call_fields
    mov rcx, rax
    mov edi, EV_PRE_TOOL
    mov rsi, [r12 + TOOLCALL.name + STR.ptr]
    mov rdx, [r12 + TOOLCALL.name + STR.len]
    lea r8, [pre_done]
    mov r9, rbx
    call pol_hooks_run
    test rax, rax
    jz .decide
    mov [rbx + GATE.run], rax
    mov qword [rbx + GATE.state], GS_PRE
    jmp .out
.decide:
    mov rdi, rbx
    call decide
.out:
    mov rdi, r15
    call find
    test rax, rax
    jz .done
    mov rax, r15
    LEAVE
.done:
    xor eax, eax
    LEAVE

; hook_input: the arguments as hooks see them: `path` is also offered as `file_path`.
; in  rdi = TOOLCALL*       out rax = node
PRIV hook_input
    ENTER 16
    mov r12, rdi
    mov rbx, [r12 + TOOLCALL.arena]
    mov rdi, rbx
    mov rsi, [r12 + TOOLCALL.args]
    call json_clone
    mov r13, rax
    mov rdi, rax
    call json_type
    cmp eax, JT_OBJ
    jne .out
    JGET r13, "file_path"
    test rax, rax
    jnz .out
    JGET r13, "path"
    test rax, rax
    jz .out
    mov rdi, rbx
    mov rsi, rax
    call json_clone
    mov rdi, rbx
    mov rsi, r13
    LSTR rdx, rcx, "file_path"
    mov r8, rax
    call json_set
.out:
    mov rax, r13
    LEAVE

; call_fields: {tool_name, tool_input, tool_use_id}.  in rdi = GATE*      out rax = node
PRIV call_fields
    ENTER
    mov r12, [rdi + GATE.tc]
    mov rbx, [r12 + TOOLCALL.arena]
    mov rdi, rbx
    call json_new_obj
    mov r13, rax
    mov rdi, rbx
    JSETS rdi, r13, "tool_name", [r12 + TOOLCALL.name + STR.ptr], [r12 + TOOLCALL.name + STR.len]
    mov rdi, r12
    call hook_input
    mov rdi, rbx
    JSETN rdi, r13, "tool_input", rax
    mov rdi, rbx
    JSETS rdi, r13, "tool_use_id", [r12 + TOOLCALL.id + STR.ptr], [r12 + TOOLCALL.id + STR.len]
    mov rax, r13
    LEAVE

; pre_done: the PreToolUse hooks ended.  in rdi = GATE*, rsi = HOOKRUN*
PRIV pre_done
    ENTER
    mov rbx, rdi
    mov r12, rsi
    mov qword [rbx + GATE.run], 0
    mov r13, [rbx + GATE.tc]
    cmp qword [r12 + HOOKRUN.blocked], 0
    je .passed
    mov rdi, rbx
    mov rsi, [r12 + HOOKRUN.block + BUF.ptr]
    mov rdx, [r12 + HOOKRUN.block + BUF.len]
    call refuse
    LEAVE
.passed:
    mov rax, [r12 + HOOKRUN.updated]
    test rax, rax
    jz .same
    mov rdi, [r13 + TOOLCALL.arena]
    mov rsi, rax
    call json_clone
    mov [r13 + TOOLCALL.args], rax
.same:
    cmp qword [r12 + HOOKRUN.perm], HP_ASK
    jne .allow
    mov qword [rbx + GATE.force], 1
.allow:
    cmp qword [r12 + HOOKRUN.perm], HP_ALLOW
    jne .go
    mov qword [rbx + GATE.allowed], 1
.go:
    mov rdi, rbx
    call decide
    LEAVE

; decide: rules and mode, then run, refuse or ask.  in rdi = GATE*
PRIV decide
    ENTER 32
    mov rbx, rdi
    mov r12, [rbx + GATE.tc]
    lea rdi, [arena_tmp]
    call arena_mark
    mov r14, rax
    mov r15, rdx
    lea rdi, [pol_tmp]
    call arena_reset
    mov rdi, [r12 + TOOLCALL.name + STR.ptr]
    mov rsi, [r12 + TOOLCALL.name + STR.len]
    mov rdx, [r12 + TOOLCALL.args]
    mov rcx, [rbx + GATE.own]
    call pol_evaluate
    mov r13d, eax
    ; the reason outlives the scratch arenas
    mov rdi, [r12 + TOOLCALL.arena]
    mov rsi, [pol_said + STR.ptr]
    mov rdx, [pol_said + STR.len]
    call arena_dup
    mov [rbx + GATE.reason + STR.ptr], rax
    mov [rbx + GATE.reason + STR.len], rdx
    lea rdi, [arena_tmp]
    mov rsi, r14
    mov rdx, r15
    call arena_release
    ; a hook never gets past the hard safety floor or a configured deny
    cmp r13d, V_DENY
    je .deny
    cmp qword [rbx + GATE.force], 0
    je .hooked
    lea rax, [hook_asked]
    mov [rbx + GATE.reason + STR.ptr], rax
    mov qword [rbx + GATE.reason + STR.len], hook_asked_len
    jmp .ask
.hooked:
    cmp qword [rbx + GATE.allowed], 0
    jne .run
    cmp r13d, V_ALLOW
    je .run
    cmp r13d, V_ASK
    je .ask
    ; no classifier can be called in this build: ask, as when none is signed in
    lea rax, [no_classifier]
    mov [rbx + GATE.reason + STR.ptr], rax
    mov qword [rbx + GATE.reason + STR.len], no_classifier_len
.ask:
    mov rdi, rbx
    call ask
    LEAVE
.deny:
    mov rdi, rbx
    mov rsi, [rbx + GATE.reason + STR.ptr]
    mov rdx, [rbx + GATE.reason + STR.len]
    call refuse
    LEAVE
.run:
    mov rdi, rbx
    call run
    LEAVE

; run: start the tool.  in rdi = GATE*
PRIV run
    ENTER
    mov rbx, rdi
    mov r12, [rbx + GATE.id]
    mov qword [rbx + GATE.state], GS_RUN
    mov rdi, [rbx + GATE.tc]
    call [rbx + GATE.begin]
    mov r13, rax
    test rax, rax
    js .failed
    jz .out                         ; .done was called
    mov rdi, r12
    call find
    test rax, rax
    jz .out
    mov [rax + GATE.inner], r13
.out:
    LEAVE
.failed:
    mov rdi, rax
    call err_text
    mov rsi, rax
    mov rdi, rbx
    call refuse
    LEAVE

; error_result: {content: [{type: text, text}], details: {}}.
; in  rdi = ARENA*, rsi, rdx = text     out rax = node
PRIV error_result
    ENTER 16
%define TEXT L(0)
%define TLEN L(8)
    mov rbx, rdi
    call arena_dup
    mov [TEXT], rax
    mov [TLEN], rdx
    mov rdi, rbx
    call json_new_obj
    mov r14, rax
    mov rdi, rbx
    call json_new_arr
    mov r15, rax
    mov rdi, rbx
    JSETN rdi, r14, "content", r15
    mov rdi, rbx
    call json_new_obj
    mov r12, rax
    mov rdi, rbx
    KSTR rdi, r12, "type", "text"
    mov rdi, rbx
    JSETS rdi, r12, "text", [TEXT], [TLEN]
    mov rdi, r15
    mov rsi, r12
    call json_push
    mov rdi, rbx
    call json_new_obj
    mov rdi, rbx
    JSETN rdi, r14, "details", rax
    mov rax, r14
    LEAVE
%undef TEXT
%undef TLEN

; refuse: end the call without running it.  in rdi = GATE*, rsi, rdx = the result's text
PRIV refuse
    ENTER
    mov rbx, rdi
    mov rax, [rbx + GATE.tc]
    mov rdi, [rax + TOOLCALL.arena]
    call error_result
    mov rdi, rbx
    mov rsi, rax
    mov edx, 1
    call finish
    LEAVE

; finish: hand the result to the caller. The gate is gone after this.
; in  rdi = GATE*, rsi = result node, edx = 1 for an error
PRIV finish
    ENTER
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    call unlink
    mov rdi, [rbx + GATE.ctx]
    mov rsi, r12
    mov rdx, r13
    mov rax, [rbx + GATE.done]
    call rax
    LEAVE

PRIV gate_update
    mov rax, [rdi + GATE.update]
    mov rdi, [rdi + GATE.ctx]
    jmp rax

; redact_member: replace vault secrets in the text member `key` of an object.
; in  rdi = ARENA*, rsi = object, rdx, rcx = key
PRIV redact_member
    ENTER
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    mov r14, rcx
    mov rdi, rsi
    mov rsi, rdx
    mov rdx, rcx
    call json_get
    mov r15, rax
    mov rdi, rax
    call json_type
    cmp eax, JT_STR
    jne .out
    mov rdi, rbx
    mov rsi, [r15 + JN.ptr]
    mov rdx, [r15 + JN.len]
    call pol_redact
    test rax, rax
    jz .out
    mov [r15 + JN.ptr], rax
    mov [r15 + JN.len], rdx
.out:
    LEAVE

; redact: whatever a tool printed, a vault secret in it is replaced before the model sees it.
; in  rdi = ARENA*, rsi = result node
PRIV redact
    ENTER
    mov rbx, rdi
    mov r12, rsi
    mov rdi, rsi
    call json_type
    cmp eax, JT_OBJ
    jne .out
    mov rdi, rbx
    mov rsi, r12
    LSTR rdx, rcx, "content"
    call redact_member              ; content given as one text
    JGET r12, "content"
    mov r13, rax
    mov rdi, rax
    call json_type
    cmp eax, JT_ARR
    jne .out
    mov rdi, r13
    call json_first
    mov r13, rax
.block:
    test r13, r13
    jz .out
    JSTR r13, "type"
    STREQ rax, rdx, "text"
    jz .next
    mov rdi, rbx
    mov rsi, r13
    LSTR rdx, rcx, "text"
    call redact_member
.next:
    mov r13, [r13 + JN.next]
    jmp .block
.out:
    LEAVE

; all_text: the text blocks of a result, lines apart.  in rdi = result, rsi = BUF*
PRIV all_text
    ENTER
    mov r12, rsi
    JGET rdi, "content"
    mov r13, rax
    mov rdi, rax
    call json_type
    cmp eax, JT_STR
    jne .blocks
    mov rdi, r12
    mov rsi, [r13 + JN.ptr]
    mov rdx, [r13 + JN.len]
    call buf_append
    LEAVE
.blocks:
    cmp eax, JT_ARR
    jne .out
    mov rdi, r13
    call json_first
    mov r13, rax
    xor r14d, r14d
.block:
    test r13, r13
    jz .out
    JSTR r13, "type"
    STREQ rax, rdx, "text"
    jz .next
    JSTR r13, "text"
    test rax, rax
    jz .next
    mov rbx, rax
    mov r15, rdx
    test r14d, r14d
    jz .first
    mov rdi, r12
    mov esi, 10
    call buf_byte
.first:
    mov r14d, 1
    mov rdi, r12
    mov rsi, rbx
    mov rdx, r15
    call buf_append
.next:
    mov r13, [r13 + JN.next]
    jmp .block
.out:
    LEAVE

; gate_done: the tool ended.  in rdi = GATE*, rsi = result node, edx = 1 for an error
PRIV gate_done
    ENTER 32
    mov rbx, rdi
    mov r13, rdx
    mov rax, [rbx + GATE.tc]
    mov r14, [rax + TOOLCALL.arena]
    mov rdi, r14
    call json_clone
    mov r12, rax
    mov rdi, r14
    mov rsi, rax
    call redact
    mov [rbx + GATE.result], r12
    mov [rbx + GATE.err], r13
    mov edi, EV_POST_TOOL
    call pol_hooks_has
    test eax, eax
    jz .finish
    mov rdi, rbx
    call call_fields
    mov r15, rax
    mov rdi, r14
    call json_new_obj
    mov [L(0)], rax
    mov rdi, r14
    JSETB rdi, [L(0)], "is_error", r13
    xor eax, eax
    mov [L(8)], rax
    mov [L(16)], rax
    mov [L(24)], rax
    mov rdi, r12
    lea rsi, [L(8)]
    call all_text
    mov rdi, r14
    lea rsi, [L(8)]
    call buf_dup
    mov rdi, r14
    JSETS rdi, [L(0)], "content", rax, rdx
    lea rdi, [L(8)]
    call buf_free
    ; {tool_name, tool_input, tool_response, tool_use_id}, in Rust's order
    JGET r15, "tool_use_id"
    mov [L(8)], rax
    mov rdi, r15
    LSTR rsi, rdx, "tool_use_id"
    call json_remove
    mov rdi, r14
    JSETN rdi, r15, "tool_response", [L(0)]
    mov rdi, r14
    JSETN rdi, r15, "tool_use_id", [L(8)]
    mov qword [rbx + GATE.state], GS_POST
    mov rax, [rbx + GATE.tc]
    mov edi, EV_POST_TOOL
    mov rsi, [rax + TOOLCALL.name + STR.ptr]
    mov rdx, [rax + TOOLCALL.name + STR.len]
    mov rcx, r15
    lea r8, [post_done]
    mov r9, rbx
    call pol_hooks_run
    test rax, rax
    jz .finish
    mov [rbx + GATE.run], rax
    LEAVE
.finish:
    mov rdi, rbx
    mov rsi, r12
    mov rdx, r13
    call finish
    LEAVE

; post_done: what the hooks say about a result is appended to it.  in rdi = GATE*, rsi = run
PRIV post_done
    ENTER 32
    mov rbx, rdi
    mov r12, rsi
    mov qword [rbx + GATE.run], 0
    mov rax, [rbx + GATE.tc]
    mov r14, [rax + TOOLCALL.arena]
    cmp qword [r12 + HOOKRUN.blocked], 0
    jne .say
    cmp qword [r12 + HOOKRUN.context + BUF.len], 0
    je .finish
.say:
    xor eax, eax
    mov [L(0)], rax
    mov [L(8)], rax
    mov [L(16)], rax
    lea r13, [L(0)]
    BFMT r13, `[PostToolUse hook]\n`
    cmp qword [r12 + HOOKRUN.blocked], 0
    je .context
    mov rdi, r13
    mov rsi, [r12 + HOOKRUN.block + BUF.ptr]
    mov rdx, [r12 + HOOKRUN.block + BUF.len]
    call buf_append
    cmp qword [r12 + HOOKRUN.context + BUF.len], 0
    je .note
    mov rdi, r13
    mov esi, 10
    call buf_byte
.context:
    mov rdi, r13
    mov rsi, [r12 + HOOKRUN.context + BUF.ptr]
    mov rdx, [r12 + HOOKRUN.context + BUF.len]
    call buf_append
.note:
    mov r15, [rbx + GATE.result]
    JGET r15, "content"
    mov r12, rax
    mov rdi, rax
    call json_type
    cmp eax, JT_STR
    je .string
    cmp eax, JT_ARR
    jne .freed
    mov rdi, r14
    mov rsi, [r13 + BUF.ptr]
    mov rdx, [r13 + BUF.len]
    call error_result               ; for its one text block
    JGET rax, "content"
    mov rdi, rax
    call json_first
    mov rdi, r12
    mov rsi, rax
    call json_push
    jmp .freed
.string:
    ; "text\n\nnote"
    xor eax, eax
    push rax
    push rax
    push rax
    push rax
    mov rdi, rsp
    mov rsi, [r12 + JN.ptr]
    mov rdx, [r12 + JN.len]
    call buf_append
    mov rdi, rsp
    LSTR rsi, rdx, 10, 10
    call buf_append
    mov rdi, rsp
    mov rsi, [r13 + BUF.ptr]
    mov rdx, [r13 + BUF.len]
    call buf_append
    mov rdi, r14
    mov rsi, rsp
    call buf_dup
    mov [r12 + JN.ptr], rax
    mov [r12 + JN.len], rdx
    mov rdi, rsp
    call buf_free
    add rsp, 32
.freed:
    mov rdi, r13
    call buf_free
.finish:
    mov rdi, rbx
    mov rsi, [rbx + GATE.result]
    mov rdx, [rbx + GATE.err]
    call finish
    LEAVE

; ---- asking ----

PRIV ignore
    ret

; notify_hooks: Notification hooks hear that the user's permission is wanted.  in rdi = GATE*
PRIV notify_hooks
    ENTER 32
    mov rbx, rdi
    mov edi, EV_NOTIFY
    call pol_hooks_has
    test eax, eax
    jz .out
    mov r12, [rbx + GATE.tc]
    mov r14, [r12 + TOOLCALL.arena]
    xor eax, eax
    mov [L(0)], rax
    mov [L(8)], rax
    mov [L(16)], rax
    lea r13, [L(0)]
    BFMT r13, "Typo needs your permission to use %s: %s", qword [r12 + TOOLCALL.name + STR.ptr], qword [r12 + TOOLCALL.name + STR.len], qword [rbx + GATE.reason + STR.ptr], qword [rbx + GATE.reason + STR.len]
    mov rdi, r14
    call json_new_obj
    mov r15, rax
    mov rdi, r14
    mov rsi, r13
    call buf_dup
    mov rdi, r14
    JSETS rdi, r15, "message", rax, rdx
    mov rdi, r14
    KSTR rdi, r15, "notification_type", "permission_prompt"
    mov rdi, r13
    call buf_free
    mov edi, EV_NOTIFY
    LSTR rsi, rdx, "permission_prompt"
    mov rcx, r15
    lea r8, [ignore]
    xor r9d, r9d
    call pol_hooks_run
.out:
    LEAVE

; ask: the user decides; nobody can in a run without the terminal interface.
; in  rdi = GATE*
PRIV ask
    ENTER 32
    mov rbx, rdi
    mov qword [rbx + GATE.state], GS_ASK
    call notify_hooks
    mov rdi, [ag_args]
    call args_interactive
    test eax, eax
    jz .nobody
    mov rdi, [rbx + GATE.id]
    mov rsi, [rbx + GATE.tc]
    mov rdx, [rbx + GATE.reason + STR.ptr]
    mov rcx, [rbx + GATE.reason + STR.len]
    call pol_dialog_add
    LEAVE
.nobody:
    mov r12, [rbx + GATE.tc]
    mov r13, [rbx + GATE.reason + STR.ptr]
    mov r14, [rbx + GATE.reason + STR.len]
.strip:
    test r14, r14
    jz .stripped
    cmp byte [r13 + r14 - 1], '.'
    jne .stripped
    dec r14
    jmp .strip
.stripped:
    cmp qword [told], 0
    jne .result
    mov qword [told], 1
    ERRLN "Typo did not run `%s`: %s. Nobody can answer in this run. To allow it, use --permission-mode unrestricted or add a rule to permissions.json.", qword [r12 + TOOLCALL.name + STR.ptr], qword [r12 + TOOLCALL.name + STR.len], r13, r14
.result:
    xor eax, eax
    mov [L(0)], rax
    mov [L(8)], rax
    mov [L(16)], rax
    lea r15, [L(0)]
    BFMT r15, "Tool `%s` blocked in non-interactive mode: %s. Nobody can approve it in this run, so do not ask for permission or guess how a rule is written. Say that it did not run, and that `--permission-mode unrestricted` or a rule in `~/.typo/agent/permissions.json` allows it.", qword [r12 + TOOLCALL.name + STR.ptr], qword [r12 + TOOLCALL.name + STR.len], r13, r14
    mov rdi, rbx
    mov rsi, [L(0)]
    mov rdx, [L(8)]
    call refuse
    lea rdi, [L(0)]
    call buf_free
    LEAVE

; pol_gate_answer: what the user chose.  in rdi = id, esi = 0 deny, 1 once, 2 for this run
FUNC pol_gate_answer
    ENTER 32
    mov r12, rsi
    call find
    test rax, rax
    jz .out
    mov rbx, rax
    cmp qword [rbx + GATE.state], GS_ASK
    jne .out
    mov r13, [rbx + GATE.tc]
    test r12, r12
    jz .deny
    cmp r12, 2
    jne .run
    mov rdi, [r13 + TOOLCALL.name + STR.ptr]
    mov rsi, [r13 + TOOLCALL.name + STR.len]
    call pol_session_add
.run:
    mov rdi, rbx
    call run
    LEAVE
.deny:
    mov edi, 1
    call ctx_goal_hold
    xor eax, eax
    mov [L(0)], rax
    mov [L(8)], rax
    mov [L(16)], rax
    lea r15, [L(0)]
    BFMT r15, "The user denied this `%s` call, so it did not run. Do not retry it or work around it with another command or tool; stop and ask the user how to proceed. This is only about this call: if the user asks for it again, make the call, and they will be asked again.", qword [r13 + TOOLCALL.name + STR.ptr], qword [r13 + TOOLCALL.name + STR.len]
    mov rdi, rbx
    mov rsi, [L(0)]
    mov rdx, [L(8)]
    call refuse
    lea rdi, [L(0)]
    call buf_free
.out:
    LEAVE

; policy_cancel: stop a call that policy_start runs.
; in  rdi = handle      out eax = 1 when it was one of ours, 0 to be cancelled otherwise
FUNC policy_cancel
    ENTER
    mov r12, rdi
    call find
    test rax, rax
    jz .theirs
    mov rbx, rax
    mov rax, [rbx + GATE.state]
    cmp rax, GS_RUN
    je .tool
    cmp rax, GS_ASK
    je .asking
    mov rdi, [rbx + GATE.run]
    test rdi, rdi
    jz .ours
    call pol_hooks_cancel
    jmp .ours
.tool:
    mov rdi, [rbx + GATE.inner]
    mov rsi, [rbx + GATE.tc]
    call [rbx + GATE.cancel]
    jmp .ours
.asking:
    mov rdi, r12
    call pol_dialog_drop
    mov rdi, rbx
    LSTR rsi, rdx, "Request aborted"
    call refuse
.ours:
    mov eax, 1
    LEAVE
.theirs:
    ; a handle of ours that is already gone is not anyone else's
    mov rax, GATE_ID
    xor ecx, ecx
    cmp r12, rax
    setae cl
    mov eax, ecx
    LEAVE

; pol_notify: a warning for the user that is not part of the conversation.
; in  rdi, rsi = text
FUNC pol_notify
    ENTER 64
    mov r12, rdi
    mov r13, rsi
    mov rbx, [ag_args]
    test rbx, rbx
    jz .stderr
    STREQ [rbx + ARGS.mode + STR.ptr], [rbx + ARGS.mode + STR.len], "rpc"
    jnz .rpc
    mov rdi, rbx
    call args_interactive
    test eax, eax
    jz .stderr
    mov rdi, r12
    mov rsi, r13
    call tui_notice
    LEAVE
.rpc:
    lea rdi, [L(0)]
    call uuid_v4
    lea rdi, [arena_tmp]
    call arena_mark
    mov r14, rax
    mov r15, rdx
    lea rdi, [arena_tmp]
    call json_new_obj
    mov rbx, rax
    lea rdi, [arena_tmp]
    KSTR rdi, rbx, "type", "extension_ui_request"
    lea rax, [L(0)]
    lea rdi, [arena_tmp]
    JSETS rdi, rbx, "id", rax, 36
    lea rdi, [arena_tmp]
    KSTR rdi, rbx, "method", "notify"
    lea rdi, [arena_tmp]
    JSETS rdi, rbx, "message", r12, r13
    lea rdi, [arena_tmp]
    KSTR rdi, rbx, "notifyType", "warning"
    mov rdi, rbx
    call ag_emit
    lea rdi, [arena_tmp]
    mov rsi, r14
    mov rdx, r15
    call arena_release
    LEAVE
.stderr:
    ERRLN "%s", r12, r13
    LEAVE

; pol_serve_check: the verdict on a call of an MCP client, whom nobody can ask.
; in  rdi = TOOLCALL*      out rax = 0 allowed / -E_MSG refused
FUNC pol_serve_check
    ENTER
    mov r12, rdi
    lea rdi, [arena_tmp]
    call arena_mark
    mov r14, rax
    mov r15, rdx
    lea rdi, [pol_tmp]
    call arena_reset
    mov rdi, [r12 + TOOLCALL.name + STR.ptr]
    mov rsi, [r12 + TOOLCALL.name + STR.len]
    mov rdx, [r12 + TOOLCALL.args]
    mov ecx, 1
    call pol_evaluate
    xor ebx, ebx
    cmp eax, V_ALLOW
    je .out
    cmp eax, V_DENY
    jne .ask
    ERRF "%s", qword [pol_said + STR.ptr], qword [pol_said + STR.len]
    jmp .refused
.ask:
    cmp eax, V_ASK
    jne .classify
    ERRF "Tool `%s` blocked in headless MCP mode: %s", qword [r12 + TOOLCALL.name + STR.ptr], qword [r12 + TOOLCALL.name + STR.len], qword [pol_said + STR.ptr], qword [pol_said + STR.len]
    jmp .refused
.classify:
    lea r13, [no_classifier]
    mov ebx, no_classifier_len
    ERRF "Tool `%s` blocked in headless MCP mode (fail-closed): No System-1 classifier available (%s)", qword [r12 + TOOLCALL.name + STR.ptr], qword [r12 + TOOLCALL.name + STR.len], r13, rbx
.refused:
    mov rbx, rax
.out:
    lea rdi, [arena_tmp]
    mov rsi, r14
    mov rdx, r15
    call arena_release
    mov rax, rbx
    LEAVE
