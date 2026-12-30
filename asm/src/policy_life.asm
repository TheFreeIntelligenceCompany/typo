; Module "policy": the hooks of a session's life: SessionStart, UserPromptSubmit, Stop and
; SessionEnd. The agent waits for them on a nested loop (hooks run side by side on it).
%include "src/policy.inc"
%include "src/policy_hooks.inc"

API pol_session_start, pol_prompt_hooks, pol_stop_hooks, pol_stop_reset
API pol_hooks_has, pol_hooks_run, pol_notify, loop_run_until, loop_defer

MAX_STOPS equ 3

section .bss
alignb 16
done:      resq 1
blocked:   resq 1
block:     resb BUF_size
context:   resb BUF_size        ; of the last run
pending:   resb BUF_size        ; SessionStart's, for the next prompt
joined:    resb BUF_size
started:   resq 1
stops:     resq 1               ; times a Stop hook kept the run going
object_arena: resb ARENA_size

section .text

; collect: keep what a run decided, its memory goes away after this
PRIV collect
    ENTER
    mov r12, rsi
    mov rax, [r12 + HOOKRUN.blocked]
    mov [blocked], rax
    mov qword [block + BUF.len], 0
    mov qword [context + BUF.len], 0
    lea rdi, [block]
    mov rsi, [r12 + HOOKRUN.block + BUF.ptr]
    mov rdx, [r12 + HOOKRUN.block + BUF.len]
    call buf_append
    lea rdi, [context]
    mov rsi, [r12 + HOOKRUN.context + BUF.ptr]
    mov rdx, [r12 + HOOKRUN.context + BUF.len]
    call buf_append
    mov qword [done], 1
    ; this may run among the loop's deferred calls: one more keeps it from waiting for
    ; an event before loop_run_until sees that the hooks ended
    lea rdi, [nothing]
    xor esi, esi
    call loop_defer
    LEAVE

PRIV nothing
    ret

; wait_hooks: run the hooks of an event and wait for them.
; in  rdi = EV_*, rsi, rdx = target or 0, rcx = fields object
PRIV wait_hooks
    sub rsp, 8
    mov qword [done], 0
    mov qword [blocked], 0
    mov qword [block + BUF.len], 0
    mov qword [context + BUF.len], 0
    lea r8, [collect]
    xor r9d, r9d
    call pol_hooks_run
    test rax, rax
    jz .out
    lea rdi, [done]
    call loop_run_until
.out:
    add rsp, 8
    ret

; field: a new object with one text member.  in rdi, rsi = key, rdx, rcx = text
; out rax = object (in object_arena)
PRIV field
    ENTER
    mov r12, rdi
    mov r13, rsi
    mov r14, rdx
    mov r15, rcx
    lea rdi, [object_arena]
    call arena_reset
    lea rdi, [object_arena]
    call json_new_obj
    mov rbx, rax
    lea rdi, [object_arena]
    mov rsi, rbx
    mov rdx, r12
    mov rcx, r13
    mov r8, r14
    mov r9, r15
    call json_set_str
    mov rax, rbx
    LEAVE

; session_end: registered for the way out
PRIV session_end
    ENTER
    LSTR rdi, rsi, "reason"
    LSTR rdx, rcx, "quit"
    call field
    mov rcx, rax
    mov edi, EV_SESSION_END
    xor esi, esi
    xor edx, edx
    call wait_hooks
    LEAVE

; pol_session_start: once, when the first session is open
FUNC pol_session_start
    ENTER
    cmp qword [started], 0
    jne .out
    mov qword [started], 1
    mov edi, EV_SESSION_END
    call pol_hooks_has
    test eax, eax
    jz .start
    lea rdi, [session_end]
    call exit_add
.start:
    mov edi, EV_SESSION_START
    call pol_hooks_has
    test eax, eax
    jz .out
    LSTR rdi, rsi, "source"
    LSTR rdx, rcx, "startup"
    call field
    mov rcx, rax
    mov edi, EV_SESSION_START
    LSTR rsi, rdx, "startup"
    call wait_hooks
    lea rdi, [pending]
    mov rsi, [context + BUF.ptr]
    mov rdx, [context + BUF.len]
    call buf_append
.out:
    LEAVE

; pol_prompt_hooks: what the hooks say about a message from the user. Their context and
; SessionStart's are put after its text.
; in  rdi = the input object {text, images}, rsi = ARENA*
; out eax = 1 when a hook blocked the message (the user is told)
FUNC pol_prompt_hooks
    ENTER
    mov r12, rdi
    mov r13, rsi
    mov qword [context + BUF.len], 0
    mov edi, EV_PROMPT
    call pol_hooks_has
    test eax, eax
    jz .append
    JSTR r12, "text"
    mov rcx, rdx
    mov rdx, rax
    LSTR rdi, rsi, "prompt"
    call field
    mov rcx, rax
    mov edi, EV_PROMPT
    xor esi, esi
    xor edx, edx
    call wait_hooks
    cmp qword [blocked], 0
    je .append
    mov qword [joined + BUF.len], 0
    lea rbx, [joined]
    BFMT rbx, "Prompt blocked by a hook: %s", qword [block + BUF.ptr], qword [block + BUF.len]
    mov rdi, [joined + BUF.ptr]
    mov rsi, [joined + BUF.len]
    call pol_notify
    mov eax, 1
    LEAVE
.append:
    cmp qword [pending + BUF.len], 0
    jne .some
    cmp qword [context + BUF.len], 0
    je .none
.some:
    mov qword [joined + BUF.len], 0
    lea rbx, [joined]
    JSTR r12, "text"
    mov rdi, rbx
    mov rsi, rax
    call buf_append
    cmp qword [pending + BUF.len], 0
    je .own
    mov rdi, rbx
    LSTR rsi, rdx, 10, 10
    call buf_append
    mov rdi, rbx
    mov rsi, [pending + BUF.ptr]
    mov rdx, [pending + BUF.len]
    call buf_append
    mov qword [pending + BUF.len], 0
.own:
    cmp qword [context + BUF.len], 0
    je .put
    mov rdi, rbx
    LSTR rsi, rdx, 10, 10
    call buf_append
    mov rdi, rbx
    mov rsi, [context + BUF.ptr]
    mov rdx, [context + BUF.len]
    call buf_append
.put:
    mov rdi, r13
    mov rsi, [joined + BUF.ptr]
    mov rdx, [joined + BUF.len]
    call arena_dup
    mov r14, rax
    mov r15, rdx
    mov rdi, r13
    mov rsi, r12
    LSTR rdx, rcx, "text"
    mov r8, r14
    mov r9, r15
    call json_set_str
.none:
    xor eax, eax
    LEAVE

; pol_stop_reset: a new message from the user
FUNC pol_stop_reset
    mov qword [stops], 0
    ret

; pol_stop_hooks: a run is about to end. May a Stop hook keep it going?
; out rax, rdx = the message that goes on with it, or rax = 0
FUNC pol_stop_hooks
    ENTER 16
    cmp qword [stops], MAX_STOPS
    jae .no
    mov edi, EV_STOP
    call pol_hooks_has
    test eax, eax
    jz .no
    lea rdi, [object_arena]
    call arena_reset
    lea rdi, [object_arena]
    call json_new_obj
    mov rbx, rax
    lea rdi, [object_arena]
    mov rsi, rbx
    LSTR rdx, rcx, "stop_hook_active"
    xor r8d, r8d
    cmp qword [stops], 0
    setne r8b
    call json_set_bool
    mov rcx, rbx
    mov edi, EV_STOP
    xor esi, esi
    xor edx, edx
    call wait_hooks
    cmp qword [blocked], 0
    je .no
    inc qword [stops]
    mov qword [joined + BUF.len], 0
    lea rbx, [joined]
    BFMT rbx, "[Stop hook] %s", qword [block + BUF.ptr], qword [block + BUF.len]
    mov rax, [joined + BUF.ptr]
    mov rdx, [joined + BUF.len]
    LEAVE
.no:
    xor eax, eax
    LEAVE
