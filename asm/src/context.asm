; When to compact and what the turn loop asks for (agent.rs check_threshold,
; check_pre_prompt_recovery, compact_before_next_turn, recover_overflow, omit_last_attempt),
; the budget of each request, /context, and the module's entry points.
%include "src/context.inc"
%include "src/agent.inc"
API pj_branch, sutil_is

section .bss
alignb 8
ca_attempted: resq 1                ; an overflow was already recovered from once
ca_cb:        resq 1
ca_cbctx:     resq 1
ca_fit_arena: resb ARENA_size
ca_line:      resb BUF_size

section .text

; ---- what the core asks ----

FUNC ctx_busy
    jmp cc_busy

; ctx_error: why the last compaction failed.  out rax, rdx (length 0: unknown)
FUNC ctx_error
    mov rax, [cc_error + BUF.ptr]
    mov rdx, [cc_error + BUF.len]
    ret

FUNC ctx_abort
    jmp cc_cancel

FUNC ctx_init
    sub rsp, 8
    call ct_register
    add rsp, 8
    ret

; ca_start: start a compaction for this module.  in edi = reason (0 manual, 1 threshold,
; 2 overflow), rsi = callback, rdx = context, ecx = will retry
PRIV start
    ENTER
    mov r12d, edi
    mov r13, rsi
    mov r14, rdx
    mov [cc_will], rcx
    test r12d, r12d
    jz .paid
    call pol_over_limit             ; the limit stops requests nobody asked for
    test eax, eax
    jz .paid
    mov rax, -E_MSG
    LEAVE
.paid:
    LSTR rdi, rsi, "manual"
    cmp r12d, 1
    jb .go
    LSTR rdi, rsi, "threshold"
    je .go
    LSTR rdi, rsi, "overflow"
.go:
    xor edx, edx
    xor ecx, ecx
    mov r8, r13
    mov r9, r14
    call cc_start
    LEAVE

; ctx_compact: in rdi, rsi = instructions or 0, rdx = callback(rdi = context, rsi = result
; node or 0), rcx = context     out rax = 0 / -E_MSG
FUNC ctx_compact
    ENTER
    mov r12, rdi
    mov r13, rsi
    mov r14, rdx
    mov r15, rcx
    mov qword [cc_will], 0
    LSTR rdi, rsi, "manual"
    mov rdx, r12
    mov rcx, r13
    mov r8, r14
    mov r9, r15
    call cc_start
    test rax, rax
    jns .out
    ERRF "Compaction in progress"
.out:
    LEAVE

; ctx_due: whether the context has outgrown the window less the reserve.
; out rax = 1 / 0
FUNC ctx_due
    ENTER
    cmp qword [ag_model], 0
    je .no
    mov rdi, [ag_model]
    call cb_resolve
    test rax, rax
    js .no
    mov r12, [cb_policy + POLICY.window]
    test r12, r12
    jz .no
    mov r13, [cb_policy + POLICY.reserve]
    call cc_project
    call cc_tokens
    add rax, r13
    cmp rax, r12
    jbe .no
    mov eax, 1
    LEAVE
.no:
    xor eax, eax
    LEAVE

%macro TYPE_IS 2
    mov rdi, %1
    LSTR rsi, rdx, "type"
    LSTR rcx, r8, %2
    call sutil_is
    test eax, eax
%endmacro

PRIV entry_at                       ; in rdi = index   out rax = entry
    mov rax, [pj_branch + BUF.ptr]
    mov rax, [rax + rdi * 8]
    ret

; last_of: the index of the last entry of a type, or -1.  in rdi, rsi = type
PRIV last_of
    ENTER
    mov r12, rdi
    mov r13, rsi
    mov rbx, [pj_branch + BUF.len]
    shr rbx, 3
.back:
    dec rbx
    js .none
    mov rdi, rbx
    call entry_at
    mov rdi, rax
    LSTR rsi, rdx, "type"
    mov rcx, r12
    mov r8, r13
    call sutil_is
    test eax, eax
    jz .back
.none:
    mov rax, rbx
    LEAVE

; last_reply: the index of the last assistant message entry, or -1
; out rax = index, rdx = message
PRIV last_reply
    ENTER
    mov rbx, [pj_branch + BUF.len]
    shr rbx, 3
    xor r12d, r12d
.back:
    dec rbx
    js .none
    mov rdi, rbx
    call entry_at
    JGET rax, "message"
    mov r12, rax
    mov rdi, rax
    LSTR rsi, rdx, "role"
    LSTR rcx, r8, "assistant"
    call sutil_is
    test eax, eax
    jz .back
.none:
    mov rax, rbx
    mov rdx, r12
    LEAVE

; edits_after: context edits after an entry.  in rdi = index, rsi = that entry's id node or 0
; out eax = 1 any edit, edx = 1 the latest edit of the id removes it
PRIV edits_after
    ENTER 32
    mov r12, rdi
    mov qword [L(0)], 0             ; any
    mov qword [L(8)], 0             ; removed
    mov r14, rsi
    mov r13, [pj_branch + BUF.len]
    shr r13, 3
.next:
    inc r12
    cmp r12, r13
    jae .out
    mov rdi, r12
    call entry_at
    mov rbx, rax
    TYPE_IS rbx, "context_edit"
    jz .next
    mov qword [L(0)], 1
    test r14, r14
    jz .next
    JGET rbx, "targetId"
    mov rdi, rax
    mov rsi, r14
    call json_eq
    test eax, eax
    jz .next
    mov qword [L(8)], 0
    JGET rbx, "replacement"
    test rax, rax
    jz .removes
    cmp byte [rax + JN.type], JT_NULL
    jne .next
.removes:
    mov qword [L(8)], 1
    jmp .next
.out:
    mov rax, [L(0)]
    mov rdx, [L(8)]
    LEAVE

; same_model: was the reply made by the model in use?  in rdi = message   out eax
PRIV same_model
    ENTER
    mov r12, rdi
    mov r13, [ag_model]
    test r13, r13
    jz .no
    JGET r12, "model"
    mov r14, rax
    JGET r13, "id"
    mov rdi, rax
    mov rsi, r14
    call json_eq
    test eax, eax
    jz .no
    JGET r12, "provider"
    mov r14, rax
    JGET r13, "provider"
    mov rdi, rax
    mov rsi, r14
    call json_eq
    jmp .out
.no:
    xor eax, eax
.out:
    LEAVE

PRIV stop_is                        ; in rdi = message, rsi, rdx = reason   out eax
    ENTER
    mov r12, rsi
    mov r13, rdx
    JSTR rdi, "stopReason"
    mov rdi, rax
    mov rsi, rdx
    mov rdx, r12
    mov rcx, r13
    call str_eq
    LEAVE

%macro STOP_IS 2
    mov rdi, %1
    LSTR rsi, rdx, %2
    call stop_is
    test eax, eax
%endmacro

; cut_short: a length stop that used less than the model may give.  in rdi = message
PRIV cut_short
    ENTER
    mov r12, rdi
    STOP_IS r12, "length"
    jz .no
    JGET [ag_model], "maxTokens"
    mov rdi, rax
    call json_i64
    test edx, edx
    jz .no
    test rax, rax
    jle .no
    mov r13, rax
    JGET r12, "usage"
    mov rdi, rax
    LSTR rsi, rdx, "output"
    call json_get
    mov rdi, rax
    call json_i64
    cmp rax, r13
    setl al
    movzx eax, al
    LEAVE
.no:
    xor eax, eax
    LEAVE

PRIV window                         ; out rax = contextWindow of the model, 0 unknown
    ENTER
    xor eax, eax
    cmp qword [ag_model], 0
    je .out
    JGET [ag_model], "contextWindow"
    mov rdi, rax
    call json_i64
    test edx, edx
    jnz .out
    xor eax, eax
.out:
    LEAVE

; ca_omit: take the last reply out of the context (the next request repeats without it)
; and say so.  cc_project first.
; ca_appended: tell about the entry just written: {type: "entry_appended", entry}
FUNC ca_appended
    ENTER
    call sess_entries
    mov r12, [rax + JN.tail]
    test r12, r12
    jz .out
    EV "entry_appended"
    mov r13, rax
    mov rdi, r12
    call ag_clone
    lea rdi, [a_evt]
    JSETN rdi, r13, "entry", rax
    mov rdi, r13
    call ag_emit
.out:
    LEAVE

PRIV omit
    ENTER
    call last_reply
    test rax, rax
    js .out
    mov rdi, rax
    call entry_at
    JSTR rax, "id"
    test rax, rax
    jz .out
    mov r12, rax
    mov r13, rdx
    lea rdi, [ca_fit_arena]
    call arena_reset
    lea rdi, [ca_fit_arena]
    call json_new_obj
    mov r14, rax
    lea rdi, [ca_fit_arena]
    KSTR rdi, r14, "type", "context_edit"
    lea rdi, [ca_fit_arena]
    JSETS rdi, r14, "targetId", r12, r13
    lea rdi, [ca_fit_arena]
    call json_new_null
    lea rdi, [ca_fit_arena]
    JSETN rdi, r14, "replacement", rax
    mov rdi, r14
    call sess_append
    test rax, rax
    js .out
    call ca_appended
.out:
    LEAVE

FUNC ctx_omit_failed
    sub rsp, 8
    call cc_project
    call omit
    add rsp, 8
    ret

; ctx_threshold: after a run (and before a prompt): compact when the last reply filled the
; window.  in rdi = callback(rdi = context, rsi = result or 0)    out rax = 1 when a
; compaction runs and the callback will come
FUNC ctx_threshold
    ENTER 32
    mov r15, rdi
    cmp byte [ag_auto_compact], 0
    je .no
    cmp qword [ag_model], 0
    je .no
    mov rdi, [ag_model]
    call cb_resolve
    test rax, rax
    js .no
    call cc_project
    LSTR rdi, rsi, "compaction"
    call last_of
    mov r14, rax
    call last_reply
    test rax, rax
    js .no
    cmp rax, r14
    jl .no                          ; nothing since the checkpoint
    mov rbx, rax                    ; its index
    mov r12, rdx                    ; the message
    mov rdi, r12
    call same_model
    test eax, eax
    jz .tokens
    STOP_IS r12, "stop"
    jz .tokens
    call window
    mov rsi, rax
    mov rdi, r12
    call cr_overflow_message
    test eax, eax
    jz .tokens
    mov rdi, rbx
    xor esi, esi
    call edits_after
    test eax, eax
    jnz .tokens
    mov edi, 2
    jmp .start
.tokens:
    mov rdi, r14
    xor esi, esi
    call edits_after
    mov r13, rax                    ; edited since the checkpoint
    test rax, rax
    jnz .estimate
    STOP_IS r12, "error"
    jnz .estimate
    JGET r12, "usage"
    mov rdi, rax
    LSTR rsi, rdx, "totalTokens"
    call json_get
    mov rdi, rax
    call json_i64
    test edx, edx
    jz .estimate
    test rax, rax
    jg .weigh
.estimate:
    call cc_tokens
    test rdx, 2
    jz .weigh
    test r13, r13
    jz .no
.weigh:
    cmp qword [cb_policy + POLICY.window], 0
    je .no
    add rax, [cb_policy + POLICY.reserve]
    cmp rax, [cb_policy + POLICY.window]
    jbe .no
    mov edi, 1
.start:
    mov rsi, r15
    xor edx, edx
    xor ecx, ecx
    call start
    test rax, rax
    js .no
    mov eax, 1
    LEAVE
.no:
    xor eax, eax
    LEAVE

; ctx_before_turn: between two turns of a run.  in rdi = callback    out rax as ctx_threshold
FUNC ctx_before_turn
    ENTER
    mov r15, rdi
    cmp byte [ag_auto_compact], 0
    je .no
    call ctx_due
    test eax, eax
    jz .no
    ; not for a reply from before the last checkpoint
    LSTR rdi, rsi, "compaction"
    call last_of
    mov r14, rax
    test rax, rax
    js .go
    call last_reply
    cmp rax, r14
    jl .no
.go:
    mov edi, 1
    mov rsi, r15
    xor edx, edx
    xor ecx, ecx
    call start
    test rax, rax
    js .no
    mov eax, 1
    LEAVE
.no:
    xor eax, eax
    LEAVE

; ctx_pre_prompt: before a new prompt: a last reply that overflowed or was cut off is taken
; out and the context compacted; else the threshold.
; in  rdi = callback      out rax as ctx_threshold
FUNC ctx_pre_prompt
    ENTER 32
    mov r15, rdi
    cmp byte [ag_auto_compact], 0
    je .no
    cmp qword [ag_model], 0
    je .no
    call cc_project
    call last_reply
    test rax, rax
    js .no
    mov rbx, rax
    mov r12, rdx
    STOP_IS r12, "stop"
    jnz .threshold
    LSTR rdi, rsi, "compaction"
    call last_of
    cmp rax, rbx
    jg .threshold
    mov rdi, rbx
    call entry_at
    JGET rax, "id"
    mov rsi, rax
    mov rdi, rbx
    call edits_after
    mov [L(0)], rax                 ; edited
    mov [L(8)], rdx                 ; omitted
    mov rdi, r12
    call same_model
    test eax, eax
    jz .threshold
    cmp qword [L(8)], 0
    jne .threshold
    STOP_IS r12, "error"
    jz .silent
    mov rdi, r12
    xor esi, esi
    call cr_overflow_message
    test eax, eax
    jnz .recover
.silent:
    cmp qword [L(0)], 0
    jne .cut
    call window
    mov rsi, rax
    mov rdi, r12
    call cr_overflow_message
    test eax, eax
    jnz .recover
.cut:
    mov rdi, r12
    call cut_short
    test eax, eax
    jz .threshold
.recover:
    STOP_IS r12, "stop"
    setz bl
    movzx ebx, bl
    call omit
    mov edi, 2
    mov rsi, r15
    xor edx, edx
    mov rcx, rbx
    call start
    test rax, rax
    js .no
    mov eax, 1
    LEAVE
.threshold:
    mov rdi, r15
    call ctx_threshold
    LEAVE
.no:
    xor eax, eax
    LEAVE

; ctx_overflowed: must this reply be compacted away and asked again?  A reply that went well
; also allows the next recovery.  in rdi = the reply     out rax = 1 overflow, 2 cut off
FUNC ctx_overflowed
    ENTER
    mov r12, rdi
    cmp qword [ag_model], 0
    je .no
    call window
    mov rsi, rax
    mov rdi, r12
    call cr_overflow_message
    test eax, eax
    jnz .overflow
    mov rdi, r12
    call cut_short
    test eax, eax
    jnz .cut
    STOP_IS r12, "error"
    jnz .no
    STOP_IS r12, "aborted"
    jnz .no
    STOP_IS r12, "length"
    jnz .no
    mov qword [ca_attempted], 0
.no:
    xor eax, eax
    LEAVE
.overflow:
    mov eax, 1
    LEAVE
.cut:
    mov eax, 2
    LEAVE

; ctx_recover: compact after an overflow, once.  in edi = what ctx_overflowed answered,
; rsi = callback(rdi = context, rsi = result or 0)    out rax = 1 when the callback will
; come; a result means: ask again
FUNC ctx_recover
    ENTER
    mov r12d, edi
    mov r13, rsi
    cmp byte [ag_auto_compact], 0
    je .no
    cmp qword [ca_attempted], 0
    je .first
    EV "compaction_end"
    mov r14, rax
    EVS r14, "reason", "overflow"
    lea rdi, [a_evt]
    JSETB rdi, r14, "aborted", 0
    lea rdi, [a_evt]
    JSETB rdi, r14, "willRetry", 0
    cmp r12d, 2
    je .truncated
    EVS r14, "errorMessage", "Context overflow recovery failed after one compact-and-retry attempt. Try reducing context or switching to a larger-context model."
    jmp .say
.truncated:
    EVS r14, "errorMessage", "Truncated response recovery failed after one compact-and-retry attempt."
.say:
    mov rdi, r14
    call ag_emit
    jmp .no
.first:
    mov qword [ca_attempted], 1
    call cc_project
    call omit
    mov rdi, [ag_model]
    call cb_resolve
    mov edi, 2
    mov rsi, r13
    xor edx, edx
    mov ecx, 1
    call start
    test rax, rax
    js .no
    mov eax, 1
    LEAVE
.no:
    xor eax, eax
    LEAVE

; ---- each request ----

; ctx_fit: fit a request to the context budget.  in rdi = PROVREQ*     out rax = 0 / -E_MSG
FUNC ctx_fit
    ENTER 48
    mov r12, rdi
    mov rdi, [r12 + PROVREQ.model]
    call cb_resolve
    test rax, rax
    js .out
    mov rdi, [r12 + PROVREQ.system + STR.ptr]
    mov rsi, [r12 + PROVREQ.system + STR.len]
    call cb_chars
    mov r13, rax                    ; system units
    add rax, 3
    shr rax, 2
    mov r14, rax                    ; running estimate
    mov rdi, [r12 + PROVREQ.tools]
    test rdi, rdi
    jz .observe
    call cb_dump_units
    add rax, 3
    shr rax, 2
    add r14, rax
.observe:
    mov rdi, [r12 + PROVREQ.messages]
    call json_first
    mov rbx, rax
    xor r15d, r15d                  ; newest time seen
.message:
    test rbx, rbx
    jz .fit
    JGET rbx, "timestamp"
    mov rdi, rax
    call json_i64
    test edx, edx
    jnz .stamped
    xor eax, eax
.stamped:
    mov [L(0)], rax
    JSTR rbx, "role"
    mov rdi, rax
    mov rsi, rdx
    STREQ rdi, rsi, "assistant"
    jz .add
    STOP_IS rbx, "aborted"
    jnz .add
    STOP_IS rbx, "error"
    jnz .add
    cmp [L(0)], r15
    jl .add
    JGET rbx, "usage"
    mov rdi, rax
    LSTR rsi, rdx, "totalTokens"
    call json_get
    mov rdi, rax
    call json_i64
    test edx, edx
    jz .add
    test rax, rax
    jle .add
    mov r14, rax                    ; the provider's own count
    jmp .stamp
.add:
    mov rdi, rbx
    call cb_msg_tokens
    add r14, rax
.stamp:
    mov rax, [L(0)]
    cmp rax, r15
    cmovg r15, rax
    mov rbx, [rbx + JN.next]
    jmp .message
.fit:
    mov rdi, [r12 + PROVREQ.arena]
    mov rsi, [r12 + PROVREQ.messages]
    mov rdx, r13
    mov rcx, [r12 + PROVREQ.tools]
    mov r8, r14
    call cb_fit_messages
    cmp rax, [cb_policy + POLICY.maxtok]
    jae .whole
    mov [r12 + PROVREQ.max_tokens], rax
.whole:
    xor eax, eax
.out:
    LEAVE

; ---- the system prompt of a checkpoint ----

; ca_system: the system messages of a context folded into one (current_system), or 0.
; in  rdi = ARENA*, rsi = context, rdx = timestamp      out rax = node
FUNC ca_system
    ENTER 48
    mov r12, rdi
    mov r13, rsi
    mov [L(0)], rdx
    mov rdi, rsi
    call json_first
    mov rbx, rax
.any:
    test rbx, rbx
    jz .none
    JSTR rbx, "role"
    STREQ rax, rdx, "system"
    jnz .fold
    mov rbx, [rbx + JN.next]
    jmp .any
.fold:
    mov qword [ag_sys_parts + BUF.len], 0
    mov rdi, r12
    mov rsi, r13
    call ag_current_system
    mov r13, rax                    ; sections
    mov r14, rdx                    ; tools by name
    mov rdi, r12
    call json_new_obj
    mov r15, rax
    KSTR r12, r15, "role", "system"
    mov rdi, r12
    lea rsi, [ag_sys_parts]
    call buf_dup
    mov rbx, rax
    mov [L(8)], rdx
    JSETS r12, r15, "content", rbx, qword [L(8)]
    JSETI r12, r15, "timestamp", [L(0)]
    cmp qword [r13 + JN.len], 0
    je .tools
    JSETN r12, r15, "sections", r13
.tools:
    cmp qword [r14 + JN.len], 0
    je .done
    mov rdi, r12
    call json_new_arr
    mov r13, rax
    mov rdi, r14
    call json_first
    mov rbx, rax
.tool:
    test rbx, rbx
    jz .put
    mov r14, [rbx + JN.next]
    mov qword [rbx + JN.next], 0
    mov qword [rbx + JN.key], 0
    mov dword [rbx + JN.klen], 0
    mov rdi, r13
    mov rsi, rbx
    call json_push
    mov rbx, r14
    jmp .tool
.put:
    JSETN r12, r15, "toolsAdded", r13
.done:
    mov rax, r15
    LEAVE
.none:
    xor eax, eax
    LEAVE

; ---- /context, /todo, /goal, /loop ----

; format_tokens: 1.5k, 200k, 1.2M.  in rdi = BUF*, rsi = count
PRIV format_tokens
    ENTER
    mov r12, rdi
    mov r13, rsi
    cmp r13, 1000
    jae .k
    BFMT r12, "%u", r13
    jmp .out
.k:
    mov r14d, 'k'
    mov ebx, 1000
    cmp r13, 10000
    jb .tenth
    cmp r13, 1000000
    jae .m
    lea rax, [r13 + 500]
    xor edx, edx
    div rbx
    BFMT r12, "%uk", rax
    jmp .out
.m:
    mov r14d, 'M'
    mov ebx, 1000000
    cmp r13, 10000000
    jb .tenth
    lea rax, [r13 + 500000]
    xor edx, edx
    div rbx
    BFMT r12, "%uM", rax
    jmp .out
.tenth:
    ; an exact quarter rounds up, as JavaScript does
    mov rax, r13
    xor edx, edx
    div rbx
    lea rcx, [rdx * 4]
    cmp rcx, rbx
    jne .general
    BFMT r12, "%u.3%c", rax, r14
    jmp .out
.general:
    cvtsi2sd xmm0, r13
    cvtsi2sd xmm1, rbx
    divsd xmm0, xmm1
    mov rdi, r12
    mov esi, 1
    call buf_f64_fixed
    mov rdi, r12
    mov esi, r14d
    call buf_byte
.out:
    LEAVE

; context_line: how full the conversation is.  in rdi = BUF*
PRIV context_line
    ENTER
    mov r12, rdi
    call window
    mov r13, rax
    test rax, rax
    jg .known
    mov rdi, r12
    LSTR rsi, rdx, "The size of this model's context is unknown. /compact still shortens the conversation."
    call buf_append
    jmp .out
.known:
    call cc_project
    call cc_tokens
    xor r14d, r14d
    test rdx, 1
    jnz .percent
    mov r14, rax
.percent:
    mov rdi, r12
    LSTR rsi, rdx, "Context: "
    call buf_append
    imul rax, r14, 100
    cvtsi2sd xmm0, rax
    cvtsi2sd xmm1, r13
    divsd xmm0, xmm1
    mov rdi, r12
    mov esi, 1
    call buf_f64_fixed
    mov rdi, r12
    LSTR rsi, rdx, "% of "
    call buf_append
    mov rdi, r12
    mov rsi, r13
    call format_tokens
    mov rdi, r12
    LSTR rsi, rdx, " used. /compact shortens the conversation."
    call buf_append
.out:
    LEAVE

; ctx_command: /todo /todos /goal /loop /context.  in rdi, rsi = name, rdx, rcx =
; arguments, r8 = BUF* for the answer     out rax = 0 / -E_MSG
section .bss
alignb 8
ca_args:    resb BUF_size
section .text

FUNC ctx_command
    ENTER
    mov r12, rdi
    mov r13, rsi
    mov r14, rdx
    mov r15, rcx
    mov rbx, r8
    cmp byte [r12], '/'
    jne .named
    inc r12
    dec r13
.named:
    STREQ r12, r13, "context"
    jz .todo
    mov rdi, rbx
    call context_line
    jmp .ok
.todo:
    ; the arguments may lie where the answer goes: work on a copy
    mov qword [ca_args + BUF.len], 0
    lea rdi, [ca_args]
    mov rsi, r14
    mov rdx, r15
    call buf_append
    mov rdi, [ca_args + BUF.ptr]
    mov rsi, [ca_args + BUF.len]
    call str_trim
    mov r14, rax
    mov r15, rdx
    STREQ r12, r13, "goal"
    jz .loop
    mov rdi, r14
    mov rsi, r15
    mov rdx, rbx
    call ct_goal_command
    jmp .out
.loop:
    STREQ r12, r13, "loop"
    jz .todos
    mov rdi, r14
    mov rsi, r15
    mov rdx, rbx
    call cj_command
    jmp .out
.todos:
    mov rdi, r14
    mov rsi, r15
    mov rdx, rbx
    call ct_todo_command
    jmp .out
.ok:
    xor eax, eax
.out:
    LEAVE
