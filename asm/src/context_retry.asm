; Which failed requests are tried again and when (retry.rs), and which errors say that the
; context is too large (compaction.rs overflow_error, is_context_overflow).
%include "src/context.inc"

CROWD_RETRIES equ 8

section .rodata
; A pattern language small enough to match without a regex library, matched anywhere in the
; text, ignoring ASCII case (patterns are written in lower case):
;   .  any character          #  one or more digits      $  one or more digits or commas
;   *  any run of characters  ~  "_" or " "              @  any run of white space
;   <  no digit before here   >  no digit here           ^  start of the text (first only)
;   x? x may be absent        {abc} abc may be absent (no nesting)
; Each list ends with an empty pattern.
p_permanent:
    db "gousagelimiterror", 0, "freeusagelimiterror", 0, "monthly usage limit reached", 0
    db "available balance", 0, "insufficient_quota", 0, "out of budget", 0, "quota exceeded", 0
    db "billing", 0, "subscription_sharing_usage_limit_exceeded", 0, "context length", 0
    db "context window", 0, "too many input tokens", 0, "prompt is too long", 0, 0
p_slow_down:
    db "rate.?limit", 0, "too many requests", 0, "<429>", 0, 0
p_transient:
    db "overloaded", 0, "currently experiencing high demand", 0, "rate.?limit", 0
    db "too many requests", 0, "<429>", 0, "<500>", 0, "<502>", 0, "<503>", 0, "<504>", 0
    db "<520>", 0, "<524>", 0, "service.?unavailable", 0, "server.?error", 0
    db "internal.?error", 0, "provider.?returned.?error", 0
    db "exceeded request buffer limit while retrying upstream", 0, "network.?error", 0
    db "connection.?error", 0, "connection.?refused", 0, "connection.?lost", 0
    db "curl: (5)", 0, "curl: (6)", 0, "curl: (7)", 0, "curl: (16)", 0, "curl: (18)", 0
    db "curl: (28)", 0, "curl: (35)", 0, "curl: (52)", 0, "curl: (55)", 0, "curl: (56)", 0
    db "curl: (92)", 0, "other side closed", 0, "fetch failed", 0, "getaddrinfo", 0
    db "enotfound", 0, "eai_again", 0, "upstream.?connect", 0, "reset before headers", 0
    db "socket hang up", 0, "socket connection was closed", 0, "timed? out", 0, "timeout", 0
    db "terminated", 0, "websocket.?closed", 0, "websocket.?error", 0, "ended without", 0
    db "stream ended before message_stop", 0
    db "stream ended before a terminal response event", 0
    db "http2 request did not get a response", 0, "retry delay", 0
    db "you can retry your request", 0, "try your request again", 0
    db "please retry your request", 0, "resourceexhausted", 0
    db "subscription_sharing_usage_unavailable", 0
    db "subscription_sharing_user_unavailable", 0, 0
p_throttle:
    db "^throttling error:", 0, "^service unavailable:", 0, "rate limit", 0
    db "too many requests", 0, 0
p_cerebras:
    db "^400@{status code}@(no body)", 0, "^413@{status code}@(no body)", 0, 0
p_overflow:
    db "prompt {is }too long", 0, "prompt exceeds max length", 0, "request_too_large", 0
    db "input is too long for requested model", 0, "exceeds the context window", 0
    db "exceeds {the }{model'?s }maximum context length of $ token", 0
    db "exceeds {the }{model'?s }maximum context length@($)", 0
    db "input token count*exceeds the maximum", 0, "maximum prompt length is #", 0
    db "reduce the length of the messages", 0, "maximum context length is # tokens", 0
    db "exceeds {the }maximum allowed input length of $ token", 0
    db "input (# tokens) is longer than the model'?s context length (# tokens)", 0
    db "exceeds the limit of #", 0, "exceeds the available context size", 0
    db "exceed_context_size_error", 0, "greater than the context length", 0
    db "context window exceeds limit", 0, "exceeded model token limit", 0
    db "too large for model with # maximum context length", 0
    db "prompt has $ tokens?, but the configured context size is $ token", 0
    db "model_context_window_exceeded", 0, "prompt too long; exceeded {max }context length", 0
    db "range of input length should be", 0, "context~length~exceeded", 0
    db "too many tokens", 0, "token limit exceeded", 0, 0

s_env_depth: db "TYPO_SUBAGENT_DEPTH"
s_env_depth_len equ $ - s_env_depth

section .text

; class: does the byte fit a one-character atom?  in dil = pattern, sil = text byte (lower)
; out eax = 1 / 0. Clobbers only rax.
PRIV class
    mov eax, 1
    cmp dil, '.'
    je .yes
    cmp dil, '#'
    je .digit
    cmp dil, '$'
    je .number
    cmp dil, '~'
    je .gap
    cmp dil, sil
    jne .no
    ret
.gap:
    cmp sil, '_'
    je .yes
    cmp sil, ' '
    je .yes
.no:
    xor eax, eax
.yes:
    ret
.number:
    cmp sil, ','
    je .yes
.digit:
    cmp sil, '0'
    jb .no
    cmp sil, '9'
    ja .no
    ret

; lower: in eax = byte  out eax
%macro LOWER 0
    cmp al, 'A'
    jb %%done
    cmp al, 'Z'
    ja %%done
    or al, 32
%%done:
%endmacro

; here: does the pattern match at this place?
; in  r12 = text start, r13 = text end, rdi = pattern, rsi = place     out eax = 1 / 0
; Recursion is bounded by the pattern's length. Keeps r12, r13.
PRIV here
    push rbx
    push r14
    push r15
    mov rbx, rdi                    ; pattern
    mov r14, rsi                    ; place
.next:
    movzx edi, byte [rbx]
    test edi, edi
    jz .yes
    cmp edi, '}'
    je .skip_one
    cmp edi, '<'
    jne .not_before
    cmp r14, r12
    jbe .skip_one
    movzx eax, byte [r14 - 1]
    sub eax, '0'
    cmp eax, 9
    ja .skip_one
    jmp .no
.not_before:
    cmp edi, '>'
    jne .not_after
    cmp r14, r13
    jae .skip_one
    movzx eax, byte [r14]
    sub eax, '0'
    cmp eax, 9
    ja .skip_one
    jmp .no
.not_after:
    cmp edi, '{'
    jne .not_group
    lea rdi, [rbx + 1]              ; with the group
    mov rsi, r14
    call here
    test eax, eax
    jnz .out
.close:
    inc rbx                         ; without it
    cmp byte [rbx], '}'
    jne .close
    jmp .skip_one
.not_group:
    cmp edi, '*'
    je .any
    cmp edi, '@'
    je .spaces
    cmp byte [rbx + 1], '?'
    je .optional
    cmp edi, '#'
    je .run
    cmp edi, '$'
    je .run
    cmp r14, r13
    jae .no
    movzx eax, byte [r14]
    LOWER
    mov esi, eax
    call class
    test eax, eax
    jz .no
    inc r14
.skip_one:
    inc rbx
    jmp .next
.optional:
    cmp r14, r13
    jae .without
    movzx eax, byte [r14]
    LOWER
    mov esi, eax
    call class
    test eax, eax
    jz .without
    lea rdi, [rbx + 2]
    lea rsi, [r14 + 1]
    call here
    test eax, eax
    jnz .out
.without:
    add rbx, 2
    jmp .next
.run:                               ; greedy: as many as fit, then give back one by one
    mov r15, r14
.more:
    cmp r15, r13
    jae .back
    movzx esi, byte [r15]
    movzx edi, byte [rbx]
    call class
    test eax, eax
    jz .back
    inc r15
    jmp .more
.back:
    cmp r15, r14
    jbe .no
    lea rdi, [rbx + 1]
    mov rsi, r15
    call here
    test eax, eax
    jnz .out
    dec r15
    jmp .back
.spaces:
    cmp r14, r13
    jae .skip_one
    movzx eax, byte [r14]
    cmp al, ' '
    je .space
    sub al, 9
    cmp al, 4
    ja .skip_one
.space:
    inc r14
    jmp .spaces
.any:
    lea rdi, [rbx + 1]
    mov rsi, r14
    call here
    test eax, eax
    jnz .out
    cmp r14, r13
    jae .no
    cmp byte [r14], 10
    je .no
    inc r14
    jmp .any
.yes:
    mov eax, 1
    jmp .out
.no:
    xor eax, eax
.out:
    pop r15
    pop r14
    pop rbx
    ret

; cr_match: does one of a list of patterns occur in a text?
; in  rdi, rsi = text, rdx = pattern list     out eax = 1 / 0
FUNC cr_match
    ENTER
    mov r12, rdi
    lea r13, [rdi + rsi]
    mov rbx, rdx
.pattern:
    cmp byte [rbx], 0
    je .no
    mov r14, r12
    cmp byte [rbx], '^'
    jne .place
    lea rdi, [rbx + 1]
    mov rsi, r14
    call here
    test eax, eax
    jnz .yes
    jmp .next
.place:
    mov rdi, rbx
    mov rsi, r14
    call here
    test eax, eax
    jnz .yes
    inc r14
    cmp r14, r13
    jbe .place
.next:
    inc rbx
    cmp byte [rbx - 1], 0
    jne .next
    jmp .pattern
.yes:
    mov eax, 1
    LEAVE
.no:
    xor eax, eax
    LEAVE

; cr_overflow: does an error say that the context is too large?
; in  rdi, rsi = error, rdx, rcx = provider     out eax = 1 / 0
FUNC cr_overflow
    ENTER
    mov r12, rdi
    mov r13, rsi
    mov r14, rdx
    mov r15, rcx
    lea rdx, [p_throttle]
    call cr_match
    test eax, eax
    jnz .no
    mov rdi, r12
    mov rsi, r13
    lea rdx, [p_overflow]
    call cr_match
    test eax, eax
    jnz .out
    test r14, r14
    jz .no
    STREQ r14, r15, "cerebras"
    jz .no
    mov rdi, r12
    mov rsi, r13
    lea rdx, [p_cerebras]
    call cr_match
    jmp .out
.no:
    xor eax, eax
.out:
    LEAVE

; cr_overflow_message: is_context_overflow: an overflow error, a successful reply larger than
; the window, or a length stop with a full window and no output.
; in  rdi = assistant message, rsi = window (0 = unknown)     out eax = 1 / 0
FUNC cr_overflow_message
    ENTER 16
    mov r12, rdi
    mov r13, rsi
    JSTR r12, "stopReason"
    mov r14, rax
    mov r15, rdx
    test rax, rax
    jz .usage
    STREQ r14, r15, "error"
    jz .usage
    JSTR r12, "provider"
    mov [L(0)], rax
    mov [L(8)], rdx
    JSTR r12, "errorMessage"
    test rax, rax
    jz .usage
    mov rdi, rax
    mov rsi, rdx
    mov rdx, [L(0)]
    mov rcx, [L(8)]
    call cr_overflow
    test eax, eax
    jnz .out
.usage:
    test r13, r13
    jz .no
    JGET r12, "usage"
    mov rbx, rax
    JGET rbx, "input"
    mov rdi, rax
    call json_i64
    mov [L(0)], rax
    JGET rbx, "cacheRead"
    mov rdi, rax
    call json_i64
    add [L(0)], rax
    test r14, r14
    jz .no
    STREQ r14, r15, "stop"
    jz .length
    cmp [L(0)], r13
    seta al
    movzx eax, al
    jmp .out
.length:
    STREQ r14, r15, "length"
    jz .no
    JGET rbx, "output"
    mov rdi, rax
    call json_i64
    test edx, edx
    jz .no
    test rax, rax
    jnz .no
    imul rax, [L(0)], 100
    imul rcx, r13, 99
    cmp rax, rcx
    setae al
    movzx eax, al
    jmp .out
.no:
    xor eax, eax
.out:
    LEAVE

; setting: a member of settings.retry as a whole number, else the default.
; in  rdi, rsi = key, rdx = default     out rax
PRIV setting
    ENTER
    mov r12, rdi
    mov r13, rsi
    mov r14, rdx
    JGET [ag_settings], "retry"
    mov rdi, rax
    mov rsi, r12
    mov rdx, r13
    call json_get
    mov rdi, rax
    call json_i64
    test edx, edx
    jz .default
    test rax, rax
    jns .out
.default:
    mov rax, r14
.out:
    LEAVE

; ctx_retry: how long to wait before a failed request is sent again.
; in  rdi = failed message node, esi = attempt from 1
; out rax = milliseconds, or negative: do not retry; rdx = how many tries this error gets
FUNC ctx_retry
    ENTER 48
    mov r12, rdi
    mov r13d, esi
    dec r13                         ; completed
    JSTR r12, "errorMessage"
    test rax, rax
    jnz .said
    LSTR rax, rdx, ""
.said:
    mov r14, rax
    mov r15, rdx
    LSTR rdi, rsi, "maxRetries"
    mov edx, 3
    call setting
    mov rbx, rax                    ; tries
    mov qword [L(8)], 0             ; crowded
    ; a subagent is slowed down with the others of its account
    lea rdi, [s_env_depth]
    mov esi, s_env_depth_len
    call env_get
    test rax, rax
    jz .tries
    mov rdi, r14
    mov rsi, r15
    lea rdx, [p_slow_down]
    call cr_match
    test eax, eax
    jz .tries
    test rbx, rbx
    jz .tries
    mov qword [L(8)], 1
    LSTR rdi, rsi, "maxRetries"
    mov edx, CROWD_RETRIES
    call setting
    mov rbx, rax
.tries:
    cmp r13, rbx
    jae .no
    mov rdi, r14
    mov rsi, r15
    lea rdx, [p_permanent]
    call cr_match
    test eax, eax
    jnz .no
    mov rdi, r14
    mov rsi, r15
    lea rdx, [p_transient]
    call cr_match
    test eax, eax
    jz .no
    LSTR rdi, rsi, "baseDelayMs"
    mov edx, 2000
    call setting
    mov r12, rax
    LSTR rdi, rsi, "maxAgentDelayMs"
    mov edx, 60000
    call setting
    ; base doubled `completed` times, at most the cap, without overflow
    test r12, r12
    jz .delay
    mov rcx, r13
.double:
    test rcx, rcx
    jz .delay
    bt r12, 62
    jc .capped
    add r12, r12
    cmp r12, rax
    jae .capped
    dec rcx
    jmp .double
.capped:
    mov r12, rax
.delay:
    cmp r12, rax
    cmova r12, rax
    cmp qword [L(8)], 0
    je .done
    ; spread over half to one and a half times the delay
    lea rdi, [L(0)]
    mov esi, 2
    call sys_random
    movzx eax, word [L(0)]
    mul r12
    mov ecx, 0xffff
    div rcx
    shr r12, 1
    add r12, rax
.done:
    mov rax, r12
    mov rdx, rbx
    LEAVE
.no:
    mov rax, -1
    mov rdx, rbx
    LEAVE
