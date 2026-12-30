; Module "policy": the spending limit of a session (spend_limit.rs, agent/spend.rs).
; Checked before each model request; only models billed per token are held to it.
%include "src/policy.inc"

API pol_spend_check, pol_spend_reset, sess_entries, sess_id, args_spend_limit, cfg_settings
API ag_model, ag_args, args_interactive, pol_notify, env_agent_dir

section .rodata
million: dq 1000000.0
tiny:    dq 0.001

section .bss
alignb 16
text:      resb BUF_size
why:       resb BUF_size
told_for:  resq 1               ; "does not apply" was said
auth_arena: resb ARENA_size

section .text

; limit: the limit of this run.  out rax = 1 and xmm0 = dollars; 0 none; -E_MSG unreadable
PRIV limit
    ENTER 16
    mov rbx, [ag_args]
    mov rdi, [rbx + ARGS.spend_limit + STR.ptr]
    mov rsi, [rbx + ARGS.spend_limit + STR.len]
    test rdi, rdi
    jz .setting
    call args_spend_limit
    LEAVE
.setting:
    call cfg_settings
    JGET rax, "sessionSpendLimit"
    mov rbx, rax
    test rax, rax
    jz .none
    mov rdi, rax
    call json_type
    cmp eax, JT_NULL
    je .none
    cmp eax, JT_STR
    je .string
    cmp eax, JT_NUM
    jne .bad
    mov rdi, rbx
    call json_f64
    xorpd xmm1, xmm1
    ucomisd xmm0, xmm1
    jbe .bad
    mov eax, 1
    LEAVE
.string:
    mov rdi, [rbx + JN.ptr]
    mov rsi, [rbx + JN.len]
    call args_spend_limit
    test rax, rax
    js .bad
    LEAVE
.none:
    xor eax, eax
    LEAVE
.bad:
    mov qword [text + BUF.len], 0
    lea rdi, [text]
    cmp byte [rbx + JN.type], JT_STR
    jne .written
    mov rsi, [rbx + JN.ptr]
    mov rdx, [rbx + JN.len]
    call buf_append
    jmp .told
.written:
    mov rsi, rbx
    call json_write
.told:
    ERRF 'settings.json sessionSpendLimit: "%s" is not a spending limit. Use a number of dollars such as 5 or 0.50, or off.', qword [text + BUF.ptr], qword [text + BUF.len]
    LEAVE

; cost_of: usage.cost.total.  in rdi = usage node or 0     out xmm0
PRIV cost_of
    sub rsp, 8
    JGET rdi, "cost"
    JGET rax, "total"
    xorpd xmm0, xmm0
    test rax, rax
    jz .out
    cmp byte [rax + JN.type], JT_NUM
    jne .out
    mov rdi, rax
    call json_f64
.out:
    add rsp, 8
    ret

; spent: what the session's entries hold.  in rdi, rsi = provider or 0, rdx, rcx = model
; (to count only that model's replies)     out xmm0 = dollars
PRIV spent
    ENTER 48
    mov [L(0)], rdi
    mov [L(8)], rsi
    mov [L(16)], rdx
    mov [L(24)], rcx
    mov qword [L(32)], 0            ; total
    call sess_entries
    mov rdi, rax
    test rax, rax
    jz .out
    call json_first
    mov rbx, rax
.entry:
    test rbx, rbx
    jz .out
    JGET rbx, "message"
    mov r12, rax                    ; message
    JSTR rbx, "type"
    mov r13, rax
    mov r14, rdx
    STREQ r13, r14, "message"
    jz .other
    JSTR r12, "role"
    mov r13, rax
    mov r14, rdx
    STREQ r13, r14, "assistant"
    jnz .assistant
    STREQ r13, r14, "toolResult"
    jz .next
    JGET r12, "usage"
    jmp .add
.assistant:
    cmp qword [L(0)], 0
    je .counted
    JSTR r12, "provider"
    mov rdi, rax
    mov rsi, rdx
    mov rdx, [L(0)]
    mov rcx, [L(8)]
    call str_eq
    test eax, eax
    jz .next
    JSTR r12, "model"
    mov rdi, rax
    mov rsi, rdx
    mov rdx, [L(16)]
    mov rcx, [L(24)]
    call str_eq
    test eax, eax
    jz .next
.counted:
    JGET r12, "usage"
    jmp .add
.other:
    cmp qword [L(0)], 0
    jne .next
    STREQ r13, r14, "compaction"
    jnz .entry_usage
    STREQ r13, r14, "branch_summary"
    jnz .entry_usage
    STREQ r13, r14, "usage"
    jz .next
.entry_usage:
    JGET rbx, "usage"
.add:
    mov rdi, rax
    call cost_of
    addsd xmm0, [L(32)]
    movsd [L(32)], xmm0
.next:
    mov rbx, [rbx + JN.next]
    jmp .entry
.out:
    movsd xmm0, [L(32)]
    LEAVE

; subscription: is the provider used through a subscription?  in rdi, rsi = provider
; out eax
PRIV subscription
    ENTER
    mov r12, rdi
    mov r13, rsi
    ISWORD r12, r13, "kimi-coding|claude-code"
    jnz .yes
    call env_agent_dir
    test rax, rax
    js .no
    lea rdi, [auth_arena]
    mov rsi, rax
    LSTR rcx, r8, "auth.json"
    call path_join
    lea rdi, [auth_arena]
    mov rsi, rax
    call json_parse_file
    test rax, rax
    js .no
    mov rdi, rax
    mov rsi, r12
    mov rdx, r13
    call json_get
    JSTR rax, "type"
    STREQ rax, rdx, "oauth"
    jz .no
.yes:
    mov eax, 1
    jmp .out
.no:
    xor eax, eax
.out:
    mov ebx, eax
    lea rdi, [auth_arena]
    call arena_free
    mov eax, ebx
    LEAVE

; applies: is the current model billed per token?  out eax = 1; else why[] says why not
PRIV applies
    ENTER 48
    mov rbx, [ag_model]
    mov qword [why + BUF.len], 0
    test rbx, rbx
    jz .no
    JSTR rbx, "provider"
    mov r12, rax
    mov r13, rdx
    JSTR rbx, "id"
    mov r14, rax
    mov r15, rdx
    lea rax, [why]
    mov [L(0)], rax
    mov rdi, r12
    mov rsi, r13
    call subscription
    test eax, eax
    jz .priced
    mov rax, [L(0)]
    BFMT rax, "%s is used through a subscription", r14, r15
    jmp .no
.priced:
    JGET rbx, "cost"
    mov rbx, rax
    JGET rbx, "input"
    call .positive
    jnz .yes
    JGET rbx, "output"
    call .positive
    jnz .yes
    ; a router can report a charge for a model that lists no price
    mov rdi, r12
    mov rsi, r13
    mov rdx, r14
    mov rcx, r15
    call spent
    xorpd xmm1, xmm1
    ucomisd xmm0, xmm1
    ja .yes
    mov rax, [L(0)]
    BFMT rax, "%s costs nothing per token", r14, r15
.no:
    xor eax, eax
    LEAVE
.yes:
    mov eax, 1
    LEAVE
.positive:                          ; rax = node or 0: ZF clear when it is above 0
    test rax, rax
    jz .zero
    cmp byte [rax + JN.type], JT_NUM
    jne .zero
    sub rsp, 8
    mov rdi, rax
    call json_f64
    add rsp, 8
    xorpd xmm1, xmm1
    ucomisd xmm0, xmm1
    seta al
    test al, al
    ret
.zero:
    xor eax, eax
    ret

; dollars: append "$5.00": at least cents, up to six decimals when the amount needs them.
; in  rdi = BUF*, xmm0 = amount
PRIV dollars
    ENTER 16
    mov rbx, rdi
    mulsd xmm0, [million]
    cvtsd2si rax, xmm0              ; to the nearest millionth
    xor edx, edx
    mov ecx, 1000000
    div rcx
    mov r12, rax                    ; dollars
    mov rax, rdx                    ; millionths
    mov r13d, 6                     ; decimals
.trim:
    cmp r13d, 2
    jbe .print
    xor edx, edx
    mov ecx, 10
    mov r14, rax
    div rcx
    test rdx, rdx
    jnz .keep
    dec r13d
    jmp .trim
.keep:
    mov rax, r14
    jmp .shown
.print:
    ; two decimals left: the millionths are in ten-thousands
    cmp r13d, 2
    jne .shown
.shown:
    mov r14, rax
    BFMT rbx, "$%u.", r12
    ; r14 holds r13 decimals, with leading zeros
    mov ecx, r13d
    lea rdi, [L(0) + 8]
.digit:
    mov rax, r14
    xor edx, edx
    mov esi, 10
    div rsi
    mov r14, rax
    add dl, '0'
    dec rdi
    mov [rdi], dl
    dec ecx
    jnz .digit
    mov rsi, rdi
    mov rdi, rbx
    mov rdx, r13
    call buf_append
    LEAVE

; pol_spend_reset: the limit changed or another session: say again what there is to say
FUNC pol_spend_reset
    mov qword [told_for], 0
    ret

; pol_over_limit: is the limit reached, for requests that Typo starts on its own?  out eax = 1
; A limit that cannot be read counts as reached.
FUNC pol_over_limit
    ENTER 16
    call limit
    test rax, rax
    js .over
    jz .out
    movsd [L(0)], xmm0
    call applies
    test eax, eax
    jz .out
    xor edi, edi
    call spent
    xor eax, eax
    ucomisd xmm0, [L(0)]
    setae al
    LEAVE
.over:
    mov eax, 1
.out:
    LEAVE

; pol_spend_check: may another request be made?
; out rax = 0 go on; -E_MSG stopped, with the words to say
FUNC pol_spend_check
    ENTER 32
    call limit
    xor edx, edx
    test rax, rax
    js .done
    jz .go
    movsd [L(0)], xmm0
    call applies
    test eax, eax
    jz .gap
    xor edi, edi
    call spent
    movsd [L(8)], xmm0
    ucomisd xmm0, [L(0)]
    jb .go
    mov qword [text + BUF.len], 0
    lea rbx, [text]
    BFMT rbx, "Stopped at the spending limit: this session has spent "
    movsd xmm0, [L(8)]
    ucomisd xmm0, [tiny]
    jae .spent
    xorpd xmm1, xmm1
    ucomisd xmm0, xmm1
    ja .under
    BFMT rbx, "$0.000"
    jmp .limit
.under:
    BFMT rbx, "<$0.001"
    jmp .limit
.spent:
    mov rdi, rbx
    call dollars
.limit:
    BFMT rbx, " and the limit is "
    mov rdi, rbx
    movsd xmm0, [L(0)]
    call dollars
    mov rdi, [ag_args]
    call args_interactive
    test eax, eax
    jz .flag
    BFMT rbx, ". Change it in /settings under Spending limit per session."
    jmp .say
.flag:
    BFMT rbx, ". Change it with --spend-limit or sessionSpendLimit in settings.json."
.say:
    ERRF "%s", qword [text + BUF.ptr], qword [text + BUF.len]
    mov edx, 1                      ; the limit, not a value that cannot be read
    jmp .done
.gap:
    ; said once: the limit cannot apply to this model
    cmp qword [told_for], 0
    jne .go
    cmp qword [why + BUF.len], 0
    je .go
    mov qword [told_for], 1
    mov qword [text + BUF.len], 0
    lea rbx, [text]
    BFMT rbx, "The spending limit does not apply here: %s. It applies to models billed per token.", qword [why + BUF.ptr], qword [why + BUF.len]
    mov rdi, [text + BUF.ptr]
    mov rsi, [text + BUF.len]
    call pol_notify
.go:
    xor eax, eax
    xor edx, edx
.done:
    LEAVE
