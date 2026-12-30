; Private to the provider module: its state, shared helpers and entry points between
; the provider_*.asm files.
%ifndef PROVIDER_INC
%define PROVIDER_INC

PA_CHAT      equ 1
PA_RESPONSES equ 2
PA_ANTHROPIC equ 3

; one content block of the reply
struc BLK
    .next    resq 1
    .kind    resq 1             ; BK_*
    .index   resq 1             ; contentIndex
    .stream  resq 1             ; the provider's own index, -1 none
    .flags   resq 1             ; BF_*
    .buf     resb BUF_size      ; text, thinking or argument JSON
    .sig     resb BUF_size      ; thinkingSignature or textSignature
    .id      resb STR_size
    .name    resb STR_size
    .extra   resq 1             ; namespace (Responses) or initial input (Anthropic)
    .slot    resq 1             ; chat: the index of the call in the stream, -1 none
    .ns         resq 1          ; responses: the namespace node of a tool call, or 0
endstruc
BK_TEXT     equ 1
BK_THINKING equ 2
BK_TOOL     equ 3
BF_OPEN     equ 1               ; deltas may still come
BF_REDACTED equ 2
BF_SIG      equ 4               ; has a signature member
BF_STARTED  equ 8               ; input_json_delta seen

; server-sent events
struc SSE
    .line    resb BUF_size
    .data    resb BUF_size
    .event   resb BUF_size
    .unframed resb BUF_size
    .flags   resq 1             ; SF_*
    .cb      resq 1             ; (rdi = context, rsi = SSE*, edx = 1 at end of stream)
                                ; out eax = 0 go on, 1 stop, negative: error
    .ctx     resq 1
    .anthropic resq 1           ; filter event names
    .sdk     resq 1             ; OpenAI SDK rules
endstruc
SF_SAW_DATA equ 1
SF_AFTER_CR equ 2
SF_NOT_FIRST equ 4
SF_FRAMED   equ 8               ; a data line came

struc PS
    .msg_fn     resq 1          ; the two qwords every handle begins with
    .cancel_fn  resq 1
    .arena      resq 1          ; PROVREQ.arena
    .priv       resb ARENA_size ; lives until the end event
    .ev         resb ARENA_size ; one event
    .snap       resb ARENA_size ; prov_message while running
    .cb         resq 1
    .ctx        resq 1
    .model      resq 1
    .api        resq 1          ; PA_*
    .flags      resq 1          ; PF_*
    .ts         resq 1
    .asked      resq 1          ; output limit sent
    .tier       resb STR_size
    .provider   resb STR_size
    .model_id   resb STR_size
    .api_name   resb STR_size
    .effort     resq 1          ; node: providerThinkingLevel, or 0
    ; the request
    .url        resb BUF_size
    .hdrtext    resb BUF_size
    .hdrs       resb BUF_size   ; STR rows
    .body       resb BUF_size
    .key        resb STR_size
    .hint       resq 1          ; 1: the key looks like a variable name
    .curl       resq 1
    .status     resq 1
    .headers    resq 1          ; response headers
    .reason     resb STR_size
    .errbody    resb BUF_size
    .err        resb BUF_size   ; the error of the end event
    .idle_ms    resq 1
    .headers_ms resq 1
    .attempt    resq 1
    .retries    resq 1
    .max_delay  resq 1
    .timer      resq 1
    .sse        resb SSE_size
    ; the reply
    .blocks     resq 1
    .tail       resq 1
    .nblocks    resq 1
    .usage      resq 1          ; node, or 0
    .resp_id    resq 1          ; node
    .resp_model resq 1          ; node
    .raw        resb BUF_size   ; rawStopReason
    .failreason resb BUF_size   ; chat: the finish_reason that is an error
    .details    resq 1          ; chat: reasoning_details array
    .status_n   resq 1          ; responses: status of the response
    .incomplete resb BUF_size
    .end_turn   resq 1          ; node
    .amsg_err   resb BUF_size   ; anthropic: errorMessage
    .stop       resq 1          ; anthropic: ST_*
    .transforms resq 1
    .diag       resq 1
    .final      resq 1          ; the message after the end event
    .success    resb STR_size   ; stop reason of a finished reply ("stop", "tool_calls", ...)
    ; what the adapters build a request from
    .req        resq 1
    .pkt        resb ARENA_size ; one received packet
    .think      resb STR_size   ; the level after clamping
    .limit      resq 1          ; output tokens
    .retention  resq 1          ; CR_*
    .session    resb STR_size
    .cache_session resb STR_size ; .ptr 0 when retention is "none"
    .blocked    resq 1          ; images must not be sent
    .choice     resq 1          ; tool choice node, or 0
    .budgets    resq 1          ; settings.thinkingBudgets, or 0
    .dtext      resb BUF_size   ; chat: text of the last reasoning detail
endstruc
CR_NONE  equ 0
CR_SHORT equ 1
CR_LONG  equ 2

PF_STARTED  equ 1               ; "start" was sent
PF_DONE     equ 2
PF_ABORTED  equ 4
PF_HEAD     equ 8               ; response headers came
PF_ACCEPTED equ 16              ; 2xx
PF_CUTOFF   equ 32              ; a tool call's arguments break off
PF_STOPPED  equ 64              ; a terminal event ended the stream
PF_SAW_START equ 128            ; anthropic message_start / responses terminal
PF_SAW_STOP equ 256             ; anthropic message_stop
PF_FINAL_ANSWER equ 512
PF_FAILED   equ 1024            ; .err is set
PF_HOST     equ 2048            ; no network (tests)

ST_PENDING equ 0
ST_STOP    equ 1
ST_LENGTH  equ 2
ST_TOOLUSE equ 3
ST_ERROR   equ 4

; provider_util.asm
API pu_eq, pu_nonempty, pu_u64, pu_setd, pu_setc, pu_text, pu_empty, pu_contains
API pu_sanitize, pu_partial, pu_repaired, pu_cut_off, pu_hash, pu_u16len, pu_u16take
API pu_price, pu_usage_chat, pu_usage_empty, pu_strict
API pu_dump
; provider_wire.asm
API pw_images, pw_tool_name
; provider_chat.asm, provider_responses.asm, provider_anthropic.asm
API pc_request, pc_event, pc_finish, pc_sync, pc_sampling
API pr_request, pr_event, pr_finish
API pn_request, pn_event, pn_finish, pn_usage, pn_close_open
; provider_sse.asm
API sse_feed, sse_eof, sse_free
; provider.asm
API ps_new, ps_emit, ps_event, ps_block, ps_fail, ps_feed, ps_close, ps_join
API ps_end_stream                 ; in rdi = PS*: the bytes are over (tests)
API ps_present
API ps_delta, ps_end, ps_tool_start, ps_tool_block

; JSON shorthands. a, o are registers that are not argument registers.
%macro JSETL 4                  ; arena, obj, "key", "literal"
    [section .rodata]
%%v: db %4
%%e:
    __SECT__
    lea r8, [%%v]
    mov r9d, %%e - %%v
    mov rdi, %1
    mov rsi, %2
    LSTR rdx, rcx, %3
    call json_set_str
%endmacro
%macro JSETD 5                  ; arena, obj, "key", ptr, len: the text is copied
    mov r8, %4
    mov r9, %5
    mov rdi, %1
    mov rsi, %2
    LSTR rdx, rcx, %3
    call pu_setd
%endmacro
%macro JSETC 4                  ; arena, obj, "key", node: a copy of the node (null for 0)
    mov r8, %4
    mov rdi, %1
    mov rsi, %2
    LSTR rdx, rcx, %3
    call pu_setc
%endmacro
%macro PEQ 2+                   ; node, "text": ZF clear when the node is that string
    JIS %1, %2
    test eax, eax
%endmacro

%endif
