; Cache warming (cache_warmer.rs): replay the last request shortly before the provider's
; cache of its prompt would expire, when that is expected to pay off.
%include "src/context.inc"
%include "src/agent.inc"
API sutil_is

IDLE_LIMIT equ 1800000
RUN_LIMIT  equ 3600000

section .rodata
million:        dq 1000000.0
idle_chance:    dq 0.15
one:            dq 1.0
threshold:      dq 0.05

section .bss
alignb 8
w_arena:    resb ARENA_size         ; the request being replayed
w_reply:    resb ARENA_size         ; the reply of one replay
w_req:      resb PROVREQ_size
w_auth:     resb AUTH_size
w_timer:    resq 1
w_handle:   resq 1                  ; a replay in flight
w_started:  resq 1
w_next:     resq 1
w_deadline: resq 1
w_wait:     resq 1
w_ttl:      resq 1
w_idle:     resq 1
w_tokens:   resq 1
w_active:   resq 1

section .text

; cw_cancel: drop the planned replay
FUNC cw_cancel
    ENTER
    mov qword [w_active], 0
    cmp qword [w_timer], 0
    je .flight
    mov rdi, [w_timer]
    call loop_timer_del
    mov qword [w_timer], 0
.flight:
    cmp qword [w_handle], 0
    je .out
    mov rdi, [w_handle]
    mov qword [w_handle], 0
    call prov_cancel
.out:
    LEAVE

; setting: the cacheWarming mode.  out eax = 0 off, 1 idle, 2 streaming
PRIV setting
    ENTER
    JSTR qword [ag_settings], "cacheWarming"
    mov r12, rax
    mov r13, rdx
    mov eax, 2
    test r12, r12
    jz .out
    STREQ r12, r13, "off"
    jz .idle
    xor eax, eax
    jmp .out
.idle:
    STREQ r12, r13, "idle"
    mov eax, 2
    jz .out
    mov eax, 1
.out:
    LEAVE

; cw_settled: a run is over. Only the "idle" mode goes on warming, in a session that stays.
FUNC cw_settled
    ENTER
    cmp qword [w_active], 0
    je .out
    call setting
    cmp eax, 1
    jne .stop
    mov rdi, [ag_args]
    call args_interactive
    test eax, eax
    jnz .idle
    mov rax, [ag_args]
    mov rdi, [rax + ARGS.mode + STR.ptr]
    mov rsi, [rax + ARGS.mode + STR.len]
    STREQ rdi, rsi, "rpc"
    jz .stop
.idle:
    mov qword [w_idle], 1
    jmp .out
.stop:
    call cw_cancel
.out:
    LEAVE

; price: a price of the model per token.  in rdi = cost node, rsi, rdx = key    out xmm0
PRIV price
    sub rsp, 8
    call json_get
    mov rdi, rax
    call json_f64
    divsd xmm0, [million]
    add rsp, 8
    ret

; worth: does the replay pay off?  out eax = 1
PRIV worth
    ENTER 48
    JGET qword [w_req + PROVREQ.model], "cost"
    mov r12, rax
%macro PRICE 2
    mov rdi, r12
    LSTR rsi, rdx, %1
    call price
    movsd [L(%2)], xmm0
%endmacro
    PRICE "cacheRead", 0
    PRICE "cacheWrite", 8
    PRICE "input", 16
    PRICE "output", 24
    cvtsi2sd xmm2, qword [w_tokens]
    movsd xmm0, [L(0)]
    mulsd xmm0, xmm2                ; read
    movsd xmm1, [L(8)]
    xorpd xmm3, xmm3
    comisd xmm1, xmm3
    ja .write
    movsd xmm1, [L(16)]
.write:
    mulsd xmm1, xmm2                ; miss
    cmp qword [w_tokens], 0
    je .no
    xorpd xmm3, xmm3
    comisd xmm0, xmm3
    ja .known
    comisd xmm1, xmm3
    jbe .no
.known:
    subsd xmm1, xmm0
    maxsd xmm1, xmm3                ; cost of a miss
    addsd xmm0, [L(24)]             ; cost of warming
    movsd xmm2, [one]
    cmp qword [w_idle], 0
    je .chance
    movsd xmm2, [idle_chance]
.chance:
    mulsd xmm1, xmm2
    subsd xmm1, xmm0
    comisd xmm1, [threshold]
    jb .no
    mov eax, 1
    LEAVE
.no:
    xor eax, eax
    LEAVE

; schedule: the next decision, unless it lies past the safety limit
PRIV schedule
    ENTER
    call time_now_ms
    mov r12, rax
    add rax, [w_wait]
    mov [w_next], rax
    mov rcx, [w_ttl]
    sub rcx, [w_wait]
    shr rcx, 1
    add rcx, rax
    mov [w_deadline], rcx
    mov rdx, [w_started]
    mov ecx, RUN_LIMIT
    cmp qword [w_idle], 0
    je .limit
    mov ecx, IDLE_LIMIT
.limit:
    add rdx, rcx
    cmp rax, rdx
    ja .stop
    mov rdi, [w_wait]
    lea rsi, [fire]
    xor edx, edx
    call loop_timer_add
    test rax, rax
    js .stop
    mov [w_timer], rax
    LEAVE
.stop:
    mov qword [w_active], 0
    LEAVE

PRIV fire
    ENTER
    mov qword [w_timer], 0
    cmp qword [w_active], 0
    je .out
    call time_now_ms
    cmp rax, [w_deadline]
    ja .stop
    call worth
    test eax, eax
    jz .stop
    lea rdi, [w_reply]
    call arena_reset
    lea rdi, [w_req]
    call prov_start
    test rax, rax
    jle .stop
    mov [w_handle], rax
    LEAVE
.stop:
    mov qword [w_active], 0
.out:
    LEAVE

; on_event: only the last event matters
PRIV on_event
    ENTER
    mov r12, rsi
    cmp qword [w_handle], 0
    je .out
    JSTR r12, "type"
    mov r13, rax
    mov r14, rdx
    STREQ r13, r14, "done"
    jnz .done
    STREQ r13, r14, "error"
    jz .out
    mov qword [w_handle], 0
    jmp .again
.done:
    mov qword [w_handle], 0
    JGET r12, "message"
    mov r12, rax
    ; {type: "usage", kind: "cache_warm", provider, model, usage}
    lea rdi, [w_reply]
    call json_new_obj
    mov r13, rax
    lea rdi, [w_reply]
    KSTR rdi, r13, "type", "usage"
    lea rdi, [w_reply]
    KSTR rdi, r13, "kind", "cache_warm"
%macro MOVE 2                       ; from, to
    JGET r12, %1
    test rax, rax
    jz %%none
    mov rsi, rax
    lea rdi, [w_reply]
    call json_clone
    lea rdi, [w_reply]
    JSETN rdi, r13, %2, rax
%%none:
%endmacro
    MOVE "provider", "provider"
    MOVE "model", "model"
    MOVE "responseModel", "model"
    MOVE "usage", "usage"
    mov rdi, r13
    call sess_append
    test rax, rax
    js .again
    call ca_appended
.again:
    cmp qword [w_active], 0
    je .out
    call schedule
.out:
    LEAVE

; lifetime: how long the cache of a model lives, in ms.  in rdi = model     out rax
PRIV lifetime
    ENTER
    mov r12, rdi
    xor r13d, r13d                  ; long
    LSTR rdi, rsi, "PI_CACHE_RETENTION"
    call env_get
    test rax, rax
    jz .field
    mov rdi, rax
    mov rsi, rdx
    STREQ rdi, rsi, "long"
    jz .field
    JGET r12, "compat"
    mov rdi, rax
    LSTR rsi, rdx, "supportsLongCacheRetention"
    call json_get
    mov rdi, rax
    mov esi, 1
    call json_bool
    mov r13d, eax
.field:
    JGET r12, "promptCache"
    mov rbx, rax
    LSTR r14, r15, "short"
    test r13d, r13d
    jz .read
    LSTR r14, r15, "long"
.read:
    mov rdi, rbx
    mov rsi, r14
    mov rdx, r15
    call json_get
    mov rdi, rax
    call json_f64
    mulsd xmm0, [million]
    divsd xmm0, [thousand]
    cvttsd2si rax, xmm0
    test rax, rax
    jns .out
    xor eax, eax
.out:
    LEAVE

section .rodata
thousand:   dq 1000.0
section .text

; own: copy a STR of the request into the replay's arena.  in rdi = STR*
PRIV own
    ENTER
    mov r12, rdi
    cmp qword [r12 + STR.ptr], 0
    je .out
    lea rdi, [w_arena]
    mov rsi, [r12 + STR.ptr]
    mov rdx, [r12 + STR.len]
    call arena_dup
    mov [r12 + STR.ptr], rax
.out:
    LEAVE

PRIV copy_node                      ; in rdi = qword holding a node or 0: replace by a copy
    ENTER
    mov r12, rdi
    mov rsi, [r12]
    test rsi, rsi
    jz .out
    lea rdi, [w_arena]
    call json_clone
    mov [r12], rax
.out:
    LEAVE

; prompt_tokens: what the last reply of the session says the prompt held.  out rax
PRIV prompt_tokens
    ENTER
    xor r15d, r15d
    call sess_entries
    test rax, rax
    jz .out
    mov rbx, [rax + JN.ptr]         ; the last reply in the file is the last one of the run
.entry:
    test rbx, rbx
    jz .out
    JGET rbx, "message"
    test rax, rax
    jz .next
    mov r12, rax
    JSTR r12, "role"
    mov rdi, rax
    mov rsi, rdx
    STREQ rdi, rsi, "assistant"
    jz .next
    JGET r12, "usage"
    mov r13, rax
    xor r15d, r15d
%macro ADDN 1
    JGET r13, %1
    mov rdi, rax
    call json_i64
    test edx, edx
    jz %%none
    add r15, rax
%%none:
%endmacro
    ADDN "input"
    ADDN "cacheRead"
    ADDN "cacheWrite"
.next:
    mov rbx, [rbx + JN.next]
    jmp .entry
.out:
    mov rax, r15
    LEAVE

; cw_start: a request is about to be sent; plan its replay.  in rdi = PROVREQ*
FUNC cw_start
    ENTER 16
    mov r12, rdi
    call cw_cancel
    call setting
    test eax, eax
    jz .out
    mov r13, [r12 + PROVREQ.model]
    JGET r13, "provider"
    mov rdi, rax
    call json_str
    test rax, rax
    jz .api
    ; a replay on FreePi would be an extra inference call
    mov rdi, rax
    mov rsi, rdx
    LSTR rdx, rcx, "freepi"
    call str_starts
    test eax, eax
    jnz .out
.api:
    cmp qword [r12 + PROVREQ.thinking + STR.len], 0
    je .ttl
    mov rdi, [r12 + PROVREQ.thinking + STR.ptr]
    mov rsi, [r12 + PROVREQ.thinking + STR.len]
    STREQ rdi, rsi, "off"
    jnz .ttl
    JSTR r13, "api"
    mov rdi, rax
    mov rsi, rdx
    STREQ rdi, rsi, "anthropic-messages"
    jz .ttl
    JGET r13, "compat"
    mov rdi, rax
    LSTR rsi, rdx, "forceAdaptiveThinking"
    call json_get
    mov rdi, rax
    xor esi, esi
    call json_bool
    test eax, eax
    jz .out                         ; the request cannot be replayed safely
.ttl:
    mov rdi, r13
    call lifetime
    cmp rax, 10000
    jbe .out
    mov [w_ttl], rax
    ; due after nine tenths of the lifetime, and ten seconds before its end at the latest
    mov r14, rax
    imul rax, rax, 9
    xor edx, edx
    mov ecx, 10
    div rcx
    sub r14, 10000
    cmp rax, r14
    cmova rax, r14
    mov ecx, 1
    test rax, rax
    cmovz rax, rcx
    mov [w_wait], rax
    lea rdi, [w_arena]
    call arena_reset
    lea rdi, [w_req]
    mov rsi, r12
    mov edx, PROVREQ_size
    call mem_copy
    mov rsi, [r12 + PROVREQ.auth]
    lea rdi, [w_auth]
    mov edx, AUTH_size
    call mem_copy
    lea rdi, [w_req + PROVREQ.model]
    call copy_node
    lea rdi, [w_req + PROVREQ.messages]
    call copy_node
    lea rdi, [w_req + PROVREQ.tools]
    call copy_node
    lea rdi, [w_req + PROVREQ.options]
    call copy_node
    lea rdi, [w_auth + AUTH.headers]
    call copy_node
    lea rdi, [w_auth + AUTH.key]
    call own
    lea rdi, [w_auth + AUTH.base_url]
    call own
    lea rdi, [w_req + PROVREQ.system]
    call own
    lea rdi, [w_req + PROVREQ.thinking]
    call own
    lea rdi, [w_req + PROVREQ.service_tier]
    call own
    lea rdi, [w_req + PROVREQ.session_id]
    call own
    lea rax, [w_reply]
    mov [w_req + PROVREQ.arena], rax
    lea rax, [w_auth]
    mov [w_req + PROVREQ.auth], rax
    mov qword [w_req + PROVREQ.max_tokens], 1
    lea rax, [on_event]
    mov [w_req + PROVREQ.cb], rax
    mov qword [w_req + PROVREQ.ctx], 0
    call prompt_tokens
    mov [w_tokens], rax
    call time_now_ms
    mov [w_started], rax
    mov qword [w_idle], 0
    mov qword [w_active], 1
    call schedule
.out:
    LEAVE
