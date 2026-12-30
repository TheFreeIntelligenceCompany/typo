; Model requests (the provider module): prov_start and what follows from it. Follows
; complete_inner in ../src/provider.rs, the parts of connection.rs that build a request,
; and `read` in stream.rs. The adapters are provider_chat.asm, provider_responses.asm
; and provider_anthropic.asm.
%include "inc/typo.inc"
%include "src/provider.inc"

ERRBODY_MAX equ 1 << 20

section .text

; ---- events ----

; ps_event: a new event node.  in rdi = PS*, rsi, rdx = type (static), rcx = contentIndex
; or -1     out rax = node, valid until ps_emit
FUNC ps_event
    ENTER
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    mov r14, rcx
    lea rdi, [rbx + PS.ev]
    call json_new_obj
    mov r15, rax
    lea rax, [rbx + PS.ev]
    JSETS rax, r15, "type", r12, r13
    cmp r14, -1
    je .out
    lea r12, [rbx + PS.ev]
    JSETI r12, r15, "contentIndex", r14
.out:
    mov rax, r15
    LEAVE

; ps_emit: hand an event to the caller.  in rdi = PS*, rsi = node
FUNC ps_emit
    push rbx
    mov rbx, rdi
    mov rax, [rbx + PS.cb]
    test rax, rax
    jz .out
    mov rdi, [rbx + PS.ctx]
    call rax
.out:
    lea rdi, [rbx + PS.ev]
    call arena_reset
    pop rbx
    ret

; start_event: "start", once
PRIV start_event
    push rbx
    mov rbx, rdi
    test qword [rbx + PS.flags], PF_STARTED
    jnz .out
    or qword [rbx + PS.flags], PF_STARTED
    LSTR rsi, rdx, "start"
    mov rcx, -1
    call ps_event
    mov rdi, rbx
    mov rsi, rax
    call ps_emit
.out:
    pop rbx
    ret

; ps_block: append a content block.  in rdi = PS*, rsi = BK_*   out rax = BLK*
FUNC ps_block
    ENTER
    mov rbx, rdi
    mov r12, rsi
    lea rdi, [rbx + PS.priv]
    mov esi, BLK_size
    call arena_zalloc
    mov [rax + BLK.kind], r12
    mov rcx, [rbx + PS.nblocks]
    mov [rax + BLK.index], rcx
    inc qword [rbx + PS.nblocks]
    mov qword [rax + BLK.stream], -1
    mov qword [rax + BLK.slot], -1
    mov qword [rax + BLK.flags], BF_OPEN
    mov rcx, [rbx + PS.tail]
    test rcx, rcx
    jz .first
    mov [rcx + BLK.next], rax
    jmp .linked
.first:
    mov [rbx + PS.blocks], rax
.linked:
    mov [rbx + PS.tail], rax
    LEAVE

; ps_join: append streamed text to a BUF, joining a surrogate pair split across deltas
; in rdi = BUF*, rsi, rdx = text
FUNC ps_join
    ENTER
    mov rbx, rdi
    mov r12, [rbx + BUF.len]
    call buf_append
    ; a lone high mark right before a lone low mark becomes the character
    sub r12, 8
    jns .from
    xor r12d, r12d
.from:
    mov r13, [rbx + BUF.ptr]
.scan:
    mov rax, [rbx + BUF.len]
    sub rax, 16
    js .out
    cmp r12, rax
    ja .out
    lea r14, [r13 + r12]
    cmp word [r14], 0xb7ef
    jne .step
    cmp byte [r14 + 2], 0x90
    jne .step
    cmp byte [r14 + 3], 'h'
    jne .step
    cmp word [r14 + 8], 0xb7ef
    jne .step
    cmp byte [r14 + 10], 0x90
    jne .step
    cmp byte [r14 + 11], 'l'
    jne .step
    lea rdi, [r14 + 4]
    call hex_word
    mov r15d, eax
    lea rdi, [r14 + 12]
    call hex_word
    sub r15d, 0xd800
    shl r15d, 10
    lea edi, [r15 + rax + 0x10000 - 0xdc00]
    mov rsi, r14
    call utf8_encode
    ; close the gap
    lea rdi, [r14 + 4]
    lea rsi, [r14 + 16]
    mov rdx, [rbx + BUF.len]
    sub rdx, r12
    sub rdx, 16
    call mem_move
    sub qword [rbx + BUF.len], 12
.step:
    inc r12
    jmp .scan
.out:
    LEAVE

; hex_word: in rdi = 4 hex digits   out eax
PRIV hex_word
    push rbx
    push r12
    push r13
    mov r12, rdi
    xor ebx, ebx
    xor r13d, r13d
.next:
    movzx edi, byte [r12 + r13]
    call hex_value
    shl ebx, 4
    or ebx, eax
    inc r13d
    cmp r13d, 4
    jb .next
    mov eax, ebx
    pop r13
    pop r12
    pop rbx
    ret

; ps_delta: a {type, contentIndex, delta} event.
; in rdi = PS*, rsi, rdx = type, rcx = index, r8, r9 = delta
FUNC ps_delta
    ENTER
    mov rbx, rdi
    mov r12, r8
    mov r13, r9
    call ps_event
    mov r14, rax
    lea r15, [rbx + PS.ev]
    JSETS r15, r14, "delta", r12, r13
    mov rdi, rbx
    mov rsi, r14
    call ps_emit
    LEAVE

; ps_tool_block: the toolCall node of a block with its arguments parsed
; in rdi = ARENA*, rsi = BLK*     out rax = node, copies only
FUNC ps_tool_block
    ENTER
    mov rbx, rdi
    mov r12, rsi
    call json_new_obj
    mov r13, rax
    JSETL rbx, r13, "type", "toolCall"
    JSETD rbx, r13, "id", [r12 + BLK.id + STR.ptr], [r12 + BLK.id + STR.len]
    JSETD rbx, r13, "name", [r12 + BLK.name + STR.ptr], [r12 + BLK.name + STR.len]
    cmp qword [r12 + BLK.buf + BUF.len], 0
    jne .parse
    cmp qword [r12 + BLK.extra], 0
    je .parse
    test qword [r12 + BLK.flags], BF_STARTED
    jnz .parse
    ; the arguments that came with the call
    mov rdi, rbx
    mov rsi, [r12 + BLK.extra]
    call json_clone
    jmp .args
.parse:
    mov rdi, rbx
    mov rsi, [r12 + BLK.buf + BUF.ptr]
    mov rdx, [r12 + BLK.buf + BUF.len]
    call arena_dup
    mov rsi, rax
    mov rdi, rbx
    call pu_partial
.args:
    JSETN rbx, r13, "arguments", rax
    cmp qword [r12 + BLK.ns], 0
    je .done
    JSETC rbx, r13, "namespace", [r12 + BLK.ns]
.done:
    mov rax, r13
    LEAVE

; block_node: the message form of a block.  in rdi = ARENA*, rsi = BLK*   out rax
PRIV block_node
    ENTER
    mov rbx, rdi
    mov r12, rsi
    cmp qword [r12 + BLK.kind], BK_TOOL
    jne .text
    call ps_tool_block
    LEAVE
.text:
    call json_new_obj
    mov r13, rax
    cmp qword [r12 + BLK.kind], BK_THINKING
    je .thinking
    JSETL rbx, r13, "type", "text"
    JSETD rbx, r13, "text", [r12 + BLK.buf + BUF.ptr], [r12 + BLK.buf + BUF.len]
    test qword [r12 + BLK.flags], BF_SIG
    jz .out
    JSETD rbx, r13, "textSignature", [r12 + BLK.sig + BUF.ptr], [r12 + BLK.sig + BUF.len]
    jmp .out
.thinking:
    JSETL rbx, r13, "type", "thinking"
    JSETD rbx, r13, "thinking", [r12 + BLK.buf + BUF.ptr], [r12 + BLK.buf + BUF.len]
    test qword [r12 + BLK.flags], BF_SIG
    jz .redacted
    JSETD rbx, r13, "thinkingSignature", [r12 + BLK.sig + BUF.ptr], [r12 + BLK.sig + BUF.len]
.redacted:
    test qword [r12 + BLK.flags], BF_REDACTED
    jz .out
    JSETB rbx, r13, "redacted", 1
.out:
    mov rax, r13
    LEAVE

; ps_tool_start: toolcall_start with id and name.  in rdi = PS*, rsi = BLK*
FUNC ps_tool_start
    ENTER
    mov rbx, rdi
    mov r12, rsi
    LSTR rsi, rdx, "toolcall_start"
    mov rcx, [r12 + BLK.index]
    call ps_event
    mov r13, rax
    lea r14, [rbx + PS.ev]
    JSETD r14, r13, "id", [r12 + BLK.id + STR.ptr], [r12 + BLK.id + STR.len]
    JSETD r14, r13, "toolName", [r12 + BLK.name + STR.ptr], [r12 + BLK.name + STR.len]
    mov rdi, rbx
    mov rsi, r13
    call ps_emit
    LEAVE

; ps_end: the *_end event of a block.  in rdi = PS*, rsi = BLK*
FUNC ps_end
    ENTER
    mov rbx, rdi
    mov r12, rsi
    and qword [r12 + BLK.flags], ~BF_OPEN
    cmp qword [r12 + BLK.kind], BK_TOOL
    je .tool
    LSTR rsi, rdx, "text_end"
    cmp qword [r12 + BLK.kind], BK_TEXT
    je .kind
    LSTR rsi, rdx, "thinking_end"
.kind:
    mov rcx, [r12 + BLK.index]
    call ps_event
    mov r13, rax
    lea r14, [rbx + PS.ev]
    JSETD r14, r13, "content", [r12 + BLK.buf + BUF.ptr], [r12 + BLK.buf + BUF.len]
    jmp .emit
.tool:
    LSTR rsi, rdx, "toolcall_end"
    mov rcx, [r12 + BLK.index]
    call ps_event
    mov r13, rax
    lea r14, [rbx + PS.ev]
    mov rdi, r14
    mov rsi, r12
    call ps_tool_block
    JSETN r14, r13, "toolCall", rax
.emit:
    mov rdi, rbx
    mov rsi, r13
    call ps_emit
    LEAVE

; ps_fail: record the error that ends this request; the first one stays.
; in rdi = PS*, rsi, rdx = message
FUNC ps_fail
    sub rsp, 8
    test qword [rdi + PS.flags], PF_FAILED
    jnz .out
    or qword [rdi + PS.flags], PF_FAILED
    add rdi, PS.err
    call buf_append
.out:
    add rsp, 8
    ret

; fail_code: ps_fail with the words of an error code.  in rdi = PS*, rsi = code
PRIV fail_code
    push rbx
    mov rbx, rdi
    mov rdi, rsi
    call err_text
    mov rdi, rbx
    mov rsi, rax
    call ps_fail
    pop rbx
    ret

; ---- the message ----

; build: the assistant message of the reply so far.
; in rdi = PS*, rsi = ARENA*, rdx = stopReason ptr, rcx = len     out rax = node
PRIV build
    ENTER 48
    mov r15, rdi
    mov rbx, rsi
    mov [L(0)], rdx
    mov [L(8)], rcx
    cmp qword [r15 + PS.api], PA_CHAT
    jne .synced
    mov rdi, r15
    call pc_sync
.synced:
    mov rdi, rbx
    call json_new_obj
    mov r12, rax
    mov rdi, rbx
    call json_new_arr
    mov r13, rax
    mov r14, [r15 + PS.blocks]
.block:
    test r14, r14
    jz .blocks_done
    mov rdi, rbx
    mov rsi, r14
    call block_node
    mov rdi, r13
    mov rsi, rax
    call json_push
    mov r14, [r14 + BLK.next]
    jmp .block
.blocks_done:
    JSETL rbx, r12, "role", "assistant"
    JSETN rbx, r12, "content", r13
    JSETD rbx, r12, "api", [r15 + PS.api_name + STR.ptr], [r15 + PS.api_name + STR.len]
    JSETD rbx, r12, "provider", [r15 + PS.provider + STR.ptr], [r15 + PS.provider + STR.len]
    JSETD rbx, r12, "model", [r15 + PS.model_id + STR.ptr], [r15 + PS.model_id + STR.len]
    JSETD rbx, r12, "stopReason", [L(0)], [L(8)]
    JSETI rbx, r12, "timestamp", [r15 + PS.ts]
    mov r13, [r15 + PS.usage]
    test r13, r13
    jz .no_usage
    mov rdi, rbx
    mov rsi, r13
    call json_clone
    jmp .usage
.no_usage:
    mov rdi, rbx
    call pu_usage_empty
.usage:
    JSETN rbx, r12, "usage", rax
    cmp qword [r15 + PS.effort], 0
    je .extras
    JSETC rbx, r12, "providerThinkingLevel", [r15 + PS.effort]
.extras:
    cmp qword [r15 + PS.api], PA_ANTHROPIC
    je .anthropic
    cmp qword [r15 + PS.api], PA_RESPONSES
    je .responses
    ; chat: rawStopReason, errorMessage, responseId, responseModel
    cmp qword [r15 + PS.raw + BUF.len], 0
    je .chat_error
    JSETD rbx, r12, "rawStopReason", [r15 + PS.raw + BUF.ptr], [r15 + PS.raw + BUF.len]
.chat_error:
    cmp qword [r15 + PS.failreason + BUF.len], 0
    je .chat_id
    call failreason_text
    JSETD rbx, r12, "errorMessage", rax, rdx
.chat_id:
    cmp qword [r15 + PS.resp_id], 0
    je .chat_model
    JSETC rbx, r12, "responseId", [r15 + PS.resp_id]
.chat_model:
    cmp qword [r15 + PS.resp_model], 0
    je .out
    JSETC rbx, r12, "responseModel", [r15 + PS.resp_model]
    jmp .out
.anthropic:
    cmp qword [r15 + PS.diag], 0
    je .an_id
    mov rdi, rbx
    mov rsi, [r15 + PS.diag]
    call json_clone
    JSETN rbx, r12, "diagnostics", rax
.an_id:
    mov rdi, [r15 + PS.resp_id]
    call json_str
    test rax, rax
    jz .an_model
    JSETC rbx, r12, "responseId", [r15 + PS.resp_id]
.an_model:
    mov rdi, [r15 + PS.resp_model]
    call json_str
    test rax, rax
    jz .an_reason
    mov rcx, rax
    mov r8, rdx
    mov rdi, [r15 + PS.resp_model]
    mov rsi, [r15 + PS.model_id + STR.ptr]
    mov rdx, [r15 + PS.model_id + STR.len]
    call json_is
    test eax, eax
    jnz .an_reason
    JSETC rbx, r12, "responseModel", [r15 + PS.resp_model]
.an_reason:
    cmp qword [r15 + PS.raw + BUF.len], 0
    je .an_error
    JSETD rbx, r12, "rawStopReason", [r15 + PS.raw + BUF.ptr], [r15 + PS.raw + BUF.len]
.an_error:
    cmp qword [r15 + PS.amsg_err + BUF.len], 0
    je .out
    JSETD rbx, r12, "errorMessage", [r15 + PS.amsg_err + BUF.ptr], [r15 + PS.amsg_err + BUF.len]
    jmp .out
.responses:
    cmp qword [r15 + PS.end_turn], 0
    je .rs_reason
    JSETC rbx, r12, "endTurn", [r15 + PS.end_turn]
.rs_reason:
    cmp qword [r15 + PS.incomplete + BUF.len], 0
    je .rs_status
    lea rdi, [r15 + PS.hdrtext]
    mov qword [rdi + BUF.len], 0
    mov rsi, [r15 + PS.status_n]
    call js_text
    lea rdi, [r15 + PS.hdrtext]
    mov sil, '.'
    call buf_byte
    lea rdi, [r15 + PS.hdrtext]
    mov rsi, [r15 + PS.incomplete + BUF.ptr]
    mov rdx, [r15 + PS.incomplete + BUF.len]
    call buf_append
    JSETD rbx, r12, "rawStopReason", [r15 + PS.hdrtext + BUF.ptr], [r15 + PS.hdrtext + BUF.len]
    jmp .rs_id
.rs_status:
    cmp qword [r15 + PS.status_n], 0
    je .rs_id
    JSETC rbx, r12, "rawStopReason", [r15 + PS.status_n]
.rs_id:
    cmp qword [r15 + PS.resp_id], 0
    je .out
    JSETC rbx, r12, "responseId", [r15 + PS.resp_id]
.out:
    mov rax, r12
    LEAVE

; js_text: append a value as JavaScript prints it in a message (event_field_text).
; in rdi = BUF*, rsi = node or 0 (undefined)
PRIV js_text
    ENTER
    mov rbx, rdi
    mov r12, rsi
    test rsi, rsi
    jz .undefined
    movzx eax, byte [rsi + JN.type]
    cmp eax, JT_OBJ
    je .object
    cmp eax, JT_ARR
    je .array
    cmp eax, JT_STR
    jne .json
    mov rsi, [r12 + JN.ptr]
    mov rdx, [r12 + JN.len]
    call buf_append
    LEAVE
.json:
    call json_write
    LEAVE
.object:
    LSTR rsi, rdx, "[object Object]"
    call buf_append
    LEAVE
.undefined:
    LSTR rsi, rdx, "undefined"
    call buf_append
    LEAVE
.array:
    mov r13, [r12 + JN.ptr]
    xor r14d, r14d
.element:
    test r13, r13
    jz .out
    test r14d, r14d
    jz .first
    mov rdi, rbx
    mov sil, ','
    call buf_byte
.first:
    mov r14d, 1
    cmp byte [r13 + JN.type], JT_NULL
    je .next
    mov rdi, rbx
    mov rsi, r13
    call js_text
.next:
    mov r13, [r13 + JN.next]
    jmp .element
.out:
    LEAVE

; ps_close appends a value as js_text does, for the adapters
FUNC ps_close
    jmp js_text

; failreason_text: r15 = PS*  out rax, rdx = "Provider finish_reason: X"
PRIV failreason_text
    sub rsp, 8
    mov qword [r15 + PS.hdrtext + BUF.len], 0
    lea rdi, [r15 + PS.hdrtext]
    BFMT rdi, "Provider finish_reason: %s", qword [r15 + PS.failreason + BUF.ptr], qword [r15 + PS.failreason + BUF.len]
    mov rax, [r15 + PS.hdrtext + BUF.ptr]
    mov rdx, [r15 + PS.hdrtext + BUF.len]
    add rsp, 8
    ret

; ---- the end ----

; stop_of: the message's stopReason for a finished reply.  in r15 = PS*
; out rax, rdx = it; rcx = 1 when it is an error with PS.err filled
PRIV stop_of
    ENTER 16
    mov r12, [r15 + PS.success + STR.ptr]
    mov r13, [r15 + PS.success + STR.len]
    ; some providers say the reply is whole although a call breaks off
    xor r14d, r14d
    STREQ r12, r13, "stop"
    jnz .stop_whole
    STREQ r12, r13, "end"
    jnz .stop_whole
    STREQ r12, r13, "length"
    jnz .length
    STREQ r12, r13, "function_call"
    jnz .tools
    STREQ r12, r13, "tool_calls"
    jnz .tools
    lea rdi, [r15 + PS.err]
    mov qword [rdi + BUF.len], 0
    BFMT rdi, "Provider finish_reason: %s", r12, r13
    LSTR rax, rdx, "error"
    mov ecx, 1
    LEAVE
.stop_whole:
    test qword [r15 + PS.flags], PF_CUTOFF
    jnz .length
    LSTR rax, rdx, "stop"
    xor ecx, ecx
    LEAVE
.tools:
    test qword [r15 + PS.flags], PF_CUTOFF
    jnz .length
    ; a reply of exactly the size asked for ran into the limit
    cmp qword [r15 + PS.asked], 0
    je .tooluse
    JGET [r15 + PS.usage], "output"
    mov rdi, rax
    call pu_u64
    test edx, edx
    jz .tooluse
    cmp rax, [r15 + PS.asked]
    je .length
.tooluse:
    LSTR rax, rdx, "toolUse"
    xor ecx, ecx
    LEAVE
.length:
    LSTR rax, rdx, "length"
    xor ecx, ecx
    LEAVE

; finalize: build the final message, send the end event and free what is not needed.
; in rdi = PS*
PRIV finalize
    ENTER 32
    mov r15, rdi
    test qword [r15 + PS.flags], PF_DONE
    jnz .out
    or qword [r15 + PS.flags], PF_DONE
    mov qword [L(16)], 0            ; 1 = error
    test qword [r15 + PS.flags], PF_ABORTED
    jnz .aborted
    test qword [r15 + PS.flags], PF_FAILED
    jnz .error
    call stop_of
    mov [L(0)], rax
    mov [L(8)], rdx
    mov [L(16)], rcx
    jmp .built
.aborted:
    mov qword [r15 + PS.err + BUF.len], 0
    lea rdi, [r15 + PS.err]
    LSTR rsi, rdx, "Request aborted"
    call buf_append
    LSTR rax, rdx, "aborted"
    mov [L(0)], rax
    mov [L(8)], rdx
    mov qword [L(16)], 1
    jmp .built
.error:
    LSTR rax, rdx, "error"
    mov [L(0)], rax
    mov [L(8)], rdx
    mov qword [L(16)], 1
.built:
    mov rdi, r15
    mov rsi, [r15 + PS.arena]
    mov rdx, [L(0)]
    mov rcx, [L(8)]
    call build
    mov r12, rax
    mov [r15 + PS.final], rax
    cmp qword [L(16)], 0
    je .send
    mov rbx, [r15 + PS.arena]
    JSETD rbx, r12, "errorMessage", [r15 + PS.err + BUF.ptr], [r15 + PS.err + BUF.len]
.send:
    LSTR rsi, rdx, "done"
    cmp qword [L(16)], 0
    je .type
    LSTR rsi, rdx, "error"
.type:
    mov rdi, r15
    mov rcx, -1
    call ps_event
    mov r13, rax
    lea rbx, [r15 + PS.ev]
    JSETS rbx, r13, "reason", [L(0)], [L(8)]
    JSETN rbx, r13, "message", r12
    mov rdi, r15
    mov rsi, r13
    call ps_emit
    mov rdi, r15
    call release
.out:
    LEAVE

; release: free everything but the handle and the final message.  in rdi = PS*
PRIV release
    ENTER
    mov rbx, rdi
    mov r12, [rbx + PS.blocks]
.block:
    test r12, r12
    jz .blocks_done
    lea rdi, [r12 + BLK.buf]
    call buf_free
    lea rdi, [r12 + BLK.sig]
    call buf_free
    mov r12, [r12 + BLK.next]
    jmp .block
.blocks_done:
    mov qword [rbx + PS.blocks], 0
    mov qword [rbx + PS.tail], 0
    lea rdi, [rbx + PS.url]
    call buf_free
    lea rdi, [rbx + PS.hdrtext]
    call buf_free
    lea rdi, [rbx + PS.hdrs]
    call buf_free
    lea rdi, [rbx + PS.body]
    call buf_free
    lea rdi, [rbx + PS.errbody]
    call buf_free
    lea rdi, [rbx + PS.err]
    call buf_free
    lea rdi, [rbx + PS.raw]
    call buf_free
    lea rdi, [rbx + PS.failreason]
    call buf_free
    lea rdi, [rbx + PS.amsg_err]
    call buf_free
    lea rdi, [rbx + PS.incomplete]
    call buf_free
    lea rdi, [rbx + PS.dtext]
    call buf_free
    lea rdi, [rbx + PS.sse]
    call sse_free
    lea rdi, [rbx + PS.priv]
    call arena_free
    lea rdi, [rbx + PS.ev]
    call arena_free
    lea rdi, [rbx + PS.pkt]
    call arena_free
    lea rdi, [rbx + PS.snap]
    call arena_free
    mov qword [rbx + PS.usage], 0
    mov qword [rbx + PS.details], 0
    LEAVE

; ---- public ----

; prov_message: in rdi = handle   out rax = assistant message node
FUNC prov_message
    ENTER
    mov r15, rdi
    lea rax, [prov_message]
    cmp [rdi + PS.msg_fn], rax
    je .mine
    call [rdi + PS.msg_fn]
    LEAVE
.mine:
    mov rax, [r15 + PS.final]
    test rax, rax
    jnz .out
    lea rdi, [r15 + PS.snap]
    call arena_reset
    mov rdi, r15
    lea rsi, [r15 + PS.snap]
    LSTR rdx, rcx, "pending"
    call build
.out:
    LEAVE

; prov_usage: in rdi = handle     out rax = the usage node so far
FUNC prov_usage
    ENTER
    mov r15, rdi
    lea rax, [prov_message]
    cmp [rdi + PS.msg_fn], rax
    je .mine
    call [rdi + PS.msg_fn]
    JGET rax, "usage"
    LEAVE
.mine:
    cmp qword [r15 + PS.final], 0
    je .live
    JGET [r15 + PS.final], "usage"
    LEAVE
.live:
    mov rax, [r15 + PS.usage]
    test rax, rax
    jnz .out
    lea rdi, [r15 + PS.priv]
    call pu_usage_empty
    mov [r15 + PS.usage], rax
.out:
    LEAVE

; prov_cancel: in rdi = handle
FUNC prov_cancel
    ENTER
    mov rbx, rdi
    lea rax, [prov_cancel]
    cmp [rdi + PS.cancel_fn], rax
    je .mine
    call [rdi + PS.cancel_fn]
    LEAVE
.mine:
    test qword [rbx + PS.flags], PF_DONE | PF_ABORTED
    jnz .out
    or qword [rbx + PS.flags], PF_ABORTED
    mov rdi, [rbx + PS.timer]
    test rdi, rdi
    jz .running
    ; waiting to try again
    call loop_timer_del
    mov qword [rbx + PS.timer], 0
    lea rdi, [finalize]
    mov rsi, rbx
    call loop_defer
    jmp .out
.running:
    mov rdi, [rbx + PS.curl]
    test rdi, rdi
    jz .out                         ; a deferred end is on its way
    call prov_curl_cancel
.out:
    LEAVE

; prov_start: see src/hooks.inc.  in rdi = PROVREQ*   out rax = handle
FUNC prov_start
    ENTER
    mov r12, rdi
    mov rbx, [rdi + PROVREQ.model]
    JSTR rbx, "api"
    mov r13, rax
    mov r14, rdx
    test rax, rax
    jnz .named
    LSTR r13, r14, "openai-completions"
.named:
    mov r15d, PA_CHAT
    STREQ r13, r14, "openai-completions"
    jnz .new
    mov r15d, PA_RESPONSES
    STREQ r13, r14, "openai-responses"
    jnz .new
    mov r15d, PA_ANTHROPIC
    STREQ r13, r14, "anthropic-messages"
    jnz .new
    mov rdi, r12
    call prov2_start
    cmp rax, -E_NOTIMPL
    jne .out
    xor r15d, r15d
.new:
    mov rdi, r12
    mov rsi, r15
    mov rdx, r13
    mov rcx, r14
    call ps_new
    mov rbx, rax
    test r15d, r15d
    jnz .prepare
    mov qword [rbx + PS.err + BUF.len], 0
    lea rdi, [rbx + PS.err]
    BFMT rdi, "The %s API is not implemented in the assembly build yet", r13, r14
    or qword [rbx + PS.flags], PF_FAILED
    jmp .fail
.prepare:
    mov rdi, rbx
    call prepare
    test rax, rax
    js .error
    mov rdi, rbx
    call send
    jmp .handle
.error:
    mov rdi, rbx
    mov rsi, rax
    call fail_code
.fail:
    lea rdi, [finalize]
    mov rsi, rbx
    call loop_defer
.handle:
    mov rax, rbx
.out:
    LEAVE

; ps_new: the state of a request.  in rdi = PROVREQ*, rsi = PA_*, rdx, rcx = api name
; out rax = PS*
FUNC ps_new
    ENTER 32
    mov r12, rdi
    mov [L(0)], rsi
    mov [L(8)], rdx
    mov [L(16)], rcx
    mov rdi, [r12 + PROVREQ.arena]
    mov esi, PS_size
    call arena_zalloc
    mov rbx, rax
    lea rax, [prov_message]
    mov [rbx + PS.msg_fn], rax
    lea rax, [prov_cancel]
    mov [rbx + PS.cancel_fn], rax
    mov [rbx + PS.req], r12
    mov rax, [r12 + PROVREQ.arena]
    mov [rbx + PS.arena], rax
    mov rax, [r12 + PROVREQ.cb]
    mov [rbx + PS.cb], rax
    mov rax, [r12 + PROVREQ.ctx]
    mov [rbx + PS.ctx], rax
    mov rax, [L(0)]
    mov [rbx + PS.api], rax
    call time_now_ms
    mov [rbx + PS.ts], rax
    lea rdi, [rbx + PS.priv]
    mov rsi, [r12 + PROVREQ.model]
    call json_clone
    mov [rbx + PS.model], rax
    mov r13, rax
    lea rdi, [rbx + PS.priv]
    mov rsi, [L(8)]
    mov rdx, [L(16)]
    call arena_dup
    mov [rbx + PS.api_name + STR.ptr], rax
    mov [rbx + PS.api_name + STR.len], rdx
    JSTR r13, "provider"
    mov [rbx + PS.provider + STR.ptr], rax
    mov [rbx + PS.provider + STR.len], rdx
    JSTR r13, "id"
    mov [rbx + PS.model_id + STR.ptr], rax
    mov [rbx + PS.model_id + STR.len], rdx
    lea rax, [rbx + PS.sse]
    lea rcx, [on_event]
    mov [rax + SSE.cb], rcx
    mov [rax + SSE.ctx], rbx
    xor ecx, ecx
    cmp qword [rbx + PS.api], PA_ANTHROPIC
    sete cl
    mov [rax + SSE.anthropic], rcx
    xor ecx, ecx
    cmp qword [rbx + PS.api], PA_ANTHROPIC
    setne cl
    mov [rax + SSE.sdk], rcx
    mov rax, rbx
    LEAVE

; settings: out rax = the merged settings, or 0 while there is no settings module
PRIV settings
    sub rsp, 8
    call cfg_settings
    test rax, rax
    jns .out
    xor eax, eax
.out:
    add rsp, 8
    ret

; timeout_value: httpIdleTimeoutMs: a number, a numeric string or "disabled"
; in rdi = node   out rax = ms, or -1 when it cannot be used
PRIV timeout_value
    ENTER
    mov rbx, rdi
    call json_str
    test rax, rax
    jz .number
    mov rdi, rax
    mov rsi, rdx
    call str_trim
    mov r12, rax
    mov r13, rdx
    mov rdi, rax
    mov rsi, rdx
    LSTR rdx, rcx, "disabled"
    call str_eq_ci
    test eax, eax
    jnz .zero
    mov rdi, r12
    mov rsi, r13
    call str_to_f64
    test eax, eax
    jz .bad
    jmp .have
.number:
    mov rdi, rbx
    call json_f64
    test eax, eax
    jz .bad
.have:
    pxor xmm1, xmm1
    comisd xmm0, xmm1
    jb .bad
    jp .bad
    cvttsd2si rax, xmm0
    test rax, rax
    js .bad
    LEAVE
.zero:
    xor eax, eax
    LEAVE
.bad:
    mov rax, -1
    LEAVE

; load_limits: timeouts, retries and budgets from the settings and the request's options.
; in rdi = PS*     out rax = 0 / -E_MSG
PRIV load_limits
    ENTER 32
    mov rbx, rdi
    mov qword [rbx + PS.idle_ms], 300000
    mov qword [rbx + PS.max_delay], 60000
    mov qword [L(0)], -1            ; retry.provider.timeoutMs
    call settings
    mov r12, rax
    JGET r12, "httpIdleTimeoutMs"
    test rax, rax
    jz .retry
    mov r13, rax
    mov rdi, rax
    call timeout_value
    cmp rax, -1
    jne .idle
    lea rdi, [rbx + PS.priv]
    mov rsi, r13
    call pu_dump
    ERRF "Invalid httpIdleTimeoutMs setting: %s", rax, rdx
    LEAVE
.idle:
    mov [rbx + PS.idle_ms], rax
.retry:
    JGET r12, "retry"
    JGET rax, "provider"
    mov r13, rax
    JGET r13, "maxRetries"
    mov rdi, rax
    call pu_u64
    test edx, edx
    jz .delay
    mov [rbx + PS.retries], rax
.delay:
    JGET r13, "maxRetryDelayMs"
    mov rdi, rax
    call pu_u64
    test edx, edx
    jz .timeout
    mov [rbx + PS.max_delay], rax
.timeout:
    JGET r13, "timeoutMs"
    mov rdi, rax
    call pu_u64
    test edx, edx
    jz .budgets
    mov [L(0)], rax
.budgets:
    JGET r12, "thinkingBudgets"
    mov rsi, rax
    test rax, rax
    jz .options
    lea rdi, [rbx + PS.priv]
    call json_clone
    mov [rbx + PS.budgets], rax
.options:
    mov r14, [rbx + PS.req]
    mov r14, [r14 + PROVREQ.options]
    JGET r14, "maxRetries"
    mov rdi, rax
    call pu_u64
    test edx, edx
    jz .odelay
    mov [rbx + PS.retries], rax
.odelay:
    JGET r14, "maxRetryDelayMs"
    mov rdi, rax
    call pu_u64
    test edx, edx
    jz .headers
    mov [rbx + PS.max_delay], rax
.headers:
    ; the limit on the wait for headers: retry.provider.timeoutMs, else the idle limit
    mov rax, [L(0)]
    cmp rax, -1
    jne .set
    mov rax, [rbx + PS.idle_ms]
.set:
    mov [rbx + PS.headers_ms], rax
    xor eax, eax
    LEAVE

; level_supported: in rbx = model, r12 = level index   out eax
PRIV level_supported
    ENTER
    JGET rbx, "reasoning"
    mov rdi, rax
    xor esi, esi
    call json_bool
    test eax, eax
    jnz .reasoning
    xor eax, eax
    test r12, r12
    sete al
    LEAVE
.reasoning:
    lea rax, [levels]
    mov rcx, r12
    shl rcx, 4
    mov r13, [rax + rcx]
    mov r14, [rax + rcx + 8]
    JGET rbx, "thinkingLevelMap"
    mov rdi, rax
    mov rsi, r13
    mov rdx, r14
    call json_get
    test rax, rax
    jz .default
    xor ecx, ecx
    cmp byte [rax + JN.type], JT_NULL
    setne cl
    mov eax, ecx
    LEAVE
.default:
    xor eax, eax
    cmp r12, 5                      ; xhigh and max only where mapped
    setb al
    LEAVE

; clamp: the level the model takes.  in rdi = model, rsi, rdx = wanted
; out rax, rdx = level
PRIV clamp
    ENTER 16
    mov rbx, rdi
    mov r13, rsi
    mov r14, rdx
    xor r15d, r15d                  ; start
    xor r12d, r12d
.find:
    lea rax, [levels]
    mov rcx, r12
    shl rcx, 4
    mov rdi, [rax + rcx]
    mov rsi, [rax + rcx + 8]
    mov rdx, r13
    mov rcx, r14
    call str_eq
    test eax, eax
    jz .not
    mov r15, r12
    jmp .up
.not:
    inc r12
    cmp r12, 7
    jb .find
.up:
    mov r12, r15
.upward:
    cmp r12, 7
    jae .down
    call level_supported
    test eax, eax
    jnz .found
    inc r12
    jmp .upward
.down:
    mov r12, r15
.downward:
    dec r12
    js .off
    call level_supported
    test eax, eax
    jnz .found
    jmp .downward
.off:
    xor r12d, r12d
.found:
    lea rax, [levels]
    shl r12, 4
    mov rdx, [rax + r12 + 8]
    mov rax, [rax + r12]
    LEAVE

; header_named: does a header object have this name, ignoring case?
; in rdi = object or 0, rsi, rdx = name    out rax = member or 0
PRIV header_named
    ENTER
    mov r12, rsi
    mov r13, rdx
    call json_first
    mov rbx, rax
.next:
    test rbx, rbx
    jz .out
    mov rdi, [rbx + JN.key]
    mov rsi, [rbx + JN.klen]
    mov rdx, r12
    mov rcx, r13
    call str_eq_ci
    test eax, eax
    jnz .out
    mov rbx, [rbx + JN.next]
    jmp .next
.out:
    mov rax, rbx
    LEAVE

; merge_headers: copy the members of an object into another, names compared without case
; in rdi = ARENA*, rsi = target, rdx = source or 0
PRIV merge_headers
    ENTER
    mov rbx, rdi
    mov r12, rsi
    mov rdi, rdx
    call json_first
    mov r13, rax
.next:
    test r13, r13
    jz .out
    mov rdi, r12
    mov rsi, [r13 + JN.key]
    mov rdx, [r13 + JN.klen]
    call header_named
    test rax, rax
    jz .add
    ; the same spelling keeps its place
    mov r14, rax
    mov rdi, [rax + JN.key]
    mov rsi, [rax + JN.klen]
    mov rdx, [r13 + JN.key]
    mov rcx, [r13 + JN.klen]
    call str_eq
    test eax, eax
    jnz .add
    mov rdi, r12
    mov rsi, [r14 + JN.key]
    mov rdx, [r14 + JN.klen]
    call json_remove
.add:
    mov rdi, rbx
    mov rsi, [r13 + JN.key]
    mov rdx, [r13 + JN.klen]
    call arena_dup
    mov r14, rax
    mov r15, rdx
    mov rdi, rbx
    mov rsi, r13
    call json_clone
    mov r8, rax
    mov rdi, rbx
    mov rsi, r12
    mov rdx, r14
    mov rcx, r15
    call json_set
    mov r13, [r13 + JN.next]
    jmp .next
.out:
    LEAVE

; sorted_headers: the model's own headers, in the order of their lower-cased names
; in rdi = ARENA*, rsi = empty target, rdx = source or 0
PRIV sorted_headers
    ENTER 32
    mov rbx, rdi
    mov r12, rsi
    mov [L(0)], rdx
.next:
    xor r13d, r13d                  ; the smallest name not taken yet
    mov rdi, [L(0)]
    call json_first
    mov r14, rax
.scan:
    test r14, r14
    jz .scanned
    mov rdi, r12
    mov rsi, [r14 + JN.key]
    mov rdx, [r14 + JN.klen]
    call header_named
    test rax, rax
    jnz .step
    test r13, r13
    jz .better
    mov rdi, r14
    mov rsi, r13
    call name_before
    test eax, eax
    jz .step
.better:
    mov r13, r14
.step:
    mov r14, [r14 + JN.next]
    jmp .scan
.scanned:
    test r13, r13
    jz .out
    mov rdi, rbx
    mov rsi, [r13 + JN.key]
    mov rdx, [r13 + JN.klen]
    call arena_dup
    mov r14, rax
    mov r15, rdx
    mov rdi, rbx
    mov rsi, r13
    call json_clone
    mov r8, rax
    mov rdi, rbx
    mov rsi, r12
    mov rdx, r14
    mov rcx, r15
    call json_set
    jmp .next
.out:
    LEAVE

; name_before: is the key of member rdi before the key of rsi, ignoring case?  out eax
PRIV name_before
    mov r8, [rdi + JN.key]
    mov r9, [rdi + JN.klen]
    mov r10, [rsi + JN.key]
    mov r11, [rsi + JN.klen]
    xor ecx, ecx
.next:
    cmp rcx, r11
    jae .no
    cmp rcx, r9
    jae .yes
    movzx eax, byte [r8 + rcx]
    lea edx, [rax - 'A']
    cmp edx, 26
    jae .first
    or eax, 32
.first:
    movzx esi, byte [r10 + rcx]
    lea edx, [rsi - 'A']
    cmp edx, 26
    jae .second
    or esi, 32
.second:
    inc rcx
    cmp eax, esi
    je .next
    jb .yes
.no:
    xor eax, eax
    ret
.yes:
    mov eax, 1
    ret

; prepare: everything about the request.  in rdi = PS*   out rax = 0 / negative
PRIV prepare
    ENTER 128
    ; L(0) header options, L(8) base, L(16) base len, L(24) body node, L(32) wire
    mov r15, rdi
    mov r14, [r15 + PS.req]         ; PROVREQ
    mov rbx, [r14 + PROVREQ.auth]
    mov r13, [r15 + PS.model]
    call load_limits
    test rax, rax
    js .out
    ; key and headers
    xor eax, eax
    xor edx, edx
    test rbx, rbx
    jz .nokey
    mov rax, [rbx + AUTH.key + STR.ptr]
    mov rdx, [rbx + AUTH.key + STR.len]
.nokey:
    lea rdi, [r15 + PS.priv]
    mov rsi, rax
    call arena_dup
    mov [r15 + PS.key + STR.ptr], rax
    mov [r15 + PS.key + STR.len], rdx
    lea rdi, [r15 + PS.priv]
    call json_new_obj
    mov [L(0)], rax
    JGET r13, "headers"
    mov rdx, rax
    lea rdi, [r15 + PS.priv]
    mov rsi, [L(0)]
    call sorted_headers
    test rbx, rbx
    jz .url
    lea rdi, [r15 + PS.priv]
    mov rsi, [L(0)]
    mov rdx, [rbx + AUTH.headers]
    call merge_headers
.url:
    xor eax, eax
    xor edx, edx
    test rbx, rbx
    jz .model_base
    mov rax, [rbx + AUTH.base_url + STR.ptr]
    mov rdx, [rbx + AUTH.base_url + STR.len]
.model_base:
    test rdx, rdx
    jnz .base
    JSTR r13, "baseUrl"
    test rax, rax
    jnz .base
    ERRF "Provider baseUrl is required"
    jmp .out
.base:
    mov [L(8)], rax
    mov [L(16)], rdx
    mov rdi, rax
    mov rsi, rdx
    LSTR rdx, rcx, "https://"
    call str_starts
    test eax, eax
    jnz .http
    mov rdi, [L(8)]
    mov rsi, [L(16)]
    LSTR rdx, rcx, "http://"
    call str_starts
    test eax, eax
    jnz .http
    ERRF "Expected an HTTP(S) provider URL"
    jmp .out
.http:
    ; join_endpoint: a base that already ends in the route is not doubled
    mov rax, [L(8)]
    mov rdx, [L(16)]
.slashes:
    test rdx, rdx
    jz .trimmed
    cmp byte [rax + rdx - 1], '/'
    jne .trimmed
    dec rdx
    jmp .slashes
.trimmed:
    mov [L(16)], rdx
    cmp qword [r15 + PS.api], PA_RESPONSES
    je .ep_responses
    cmp qword [r15 + PS.api], PA_ANTHROPIC
    je .ep_anthropic
    LSTR r12, rbx, "/chat/completions"
    mov [L(40)], rbx
    jmp .route
.ep_responses:
    LSTR r12, rbx, "/responses"
    mov [L(40)], rbx
    jmp .route
.ep_anthropic:
    LSTR r12, rbx, "/v1/messages?beta=true"
    mov qword [L(40)], 12           ; "/v1/messages"
.route:
    mov [L(48)], rbx                ; whole endpoint length
    mov rdi, [L(8)]
    mov rsi, [L(16)]
    mov rdx, r12
    mov rcx, [L(40)]
    call str_ends
    test eax, eax
    jz .version
    mov rax, [L(40)]
    sub [L(16)], rax
.version:
    cmp qword [r15 + PS.api], PA_ANTHROPIC
    jne .join
    mov rdi, [L(8)]
    mov rsi, [L(16)]
    LSTR rdx, rcx, "/v1"
    call str_ends
    test eax, eax
    jz .join
    sub qword [L(16)], 3
.join:
    lea rdi, [r15 + PS.url]
    mov rsi, [L(8)]
    mov rdx, [L(16)]
    call buf_append
    lea rdi, [r15 + PS.url]
    mov rsi, r12
    mov rdx, [L(48)]
    call buf_append
    mov rbx, [r14 + PROVREQ.auth]
    ; a key or a header that signs in
    cmp qword [r15 + PS.key + STR.len], 0
    jne .signed
    mov rdi, [L(0)]
    LSTR rsi, rdx, "authorization"
    call header_named
    test rax, rax
    jnz .signed
    mov rdi, [L(0)]
    LSTR rsi, rdx, "x-api-key"
    call header_named
    test rax, rax
    jnz .signed
    mov rcx, [r15 + PS.provider + STR.ptr]
    mov r8, [r15 + PS.provider + STR.len]
    STREQ rcx, r8, "unknown"
    jz .named
    LSTR rax, rdx, "the selected model"
    jmp .missing
.named:
    mov rax, [r15 + PS.provider + STR.ptr]
    mov rdx, [r15 + PS.provider + STR.len]
.missing:
    ERRF "No API key found for %s.", rax, rdx
    mov r12, rax
    lea rdi, [g_err]
    LSTR rsi, rdx, 10, 10, "Use /login or /provider (or /setup) to add a provider, API key, or custom model."
    call buf_append
    mov rax, r12
    jmp .out
.signed:
    ; a Claude subscription token is never sent
    mov rdi, [r15 + PS.key + STR.ptr]
    mov rsi, [r15 + PS.key + STR.len]
    LSTR rdx, rcx, "sk-ant-oat"
    call pu_contains
    test eax, eax
    jnz .claude
    mov rdi, [L(0)]
    call json_first
    mov r12, rax
.scan:
    test r12, r12
    jz .level
    mov rdi, r12
    call json_str
    test rax, rax
    jz .scan_next
    mov rdi, rax
    mov rsi, rdx
    LSTR rdx, rcx, "sk-ant-oat"
    call pu_contains
    test eax, eax
    jnz .claude
.scan_next:
    mov r12, [r12 + JN.next]
    jmp .scan
.claude:
    ERRF "Claude subscriptions work through Claude Code. Install it, run `claude auth login` in a terminal, then choose a Claude Code model with /model. For an Anthropic API key, use /login anthropic."
    jmp .out
.level:
    mov rax, [r14 + PROVREQ.thinking + STR.ptr]
    mov rdx, [r14 + PROVREQ.thinking + STR.len]
    test rax, rax
    jnz .wanted
    LSTR rax, rdx, "medium"
.wanted:
    mov rdi, r13
    mov rsi, rax
    call clamp
    mov [r15 + PS.think + STR.ptr], rax
    mov [r15 + PS.think + STR.len], rdx
    ; output limit
    mov rax, [r14 + PROVREQ.max_tokens]
    test rax, rax
    jnz .limited
    JGET r13, "maxTokens"
    mov rdi, rax
    call pu_u64
    test rax, rax
    jnz .limited
    mov eax, 16384
.limited:
    mov [r15 + PS.limit], rax
    ; cache retention, session, tier, tool choice, images
    mov r12, [r14 + PROVREQ.options]
    JSTR r12, "cacheRetention"
    test rax, rax
    jnz .retention
    lea rdi, [s_env_retention]
    mov esi, s_env_retention_len
    call env_get
    test rax, rax
    jz .short
.retention:
    mov [L(56)], rax
    mov [L(64)], rdx
    STREQ [L(56)], [L(64)], "none"
    jz .not_none
    mov qword [r15 + PS.retention], CR_NONE
    jmp .session
.not_none:
    STREQ [L(56)], [L(64)], "long"
    jz .short
    mov qword [r15 + PS.retention], CR_LONG
    jmp .session
.short:
    mov qword [r15 + PS.retention], CR_SHORT
.session:
    mov rsi, [r14 + PROVREQ.session_id + STR.ptr]
    test rsi, rsi
    jz .no_session
    mov rdx, [r14 + PROVREQ.session_id + STR.len]
    lea rdi, [r15 + PS.priv]
    call arena_dup
    mov [r15 + PS.session + STR.ptr], rax
    mov [r15 + PS.session + STR.len], rdx
    cmp qword [r15 + PS.retention], CR_NONE
    je .no_session
    mov [r15 + PS.cache_session + STR.ptr], rax
    mov [r15 + PS.cache_session + STR.len], rdx
.no_session:
    mov rax, [r14 + PROVREQ.service_tier + STR.ptr]
    mov rdx, [r14 + PROVREQ.service_tier + STR.len]
    test rdx, rdx
    jz .tiered
    mov [L(56)], rax
    mov [L(64)], rdx
    STREQ [L(56)], [L(64)], "off"
    jnz .tiered
    STREQ [L(56)], [L(64)], "standard"
    jnz .tiered
    STREQ [L(56)], [L(64)], "auto"
    jnz .tiered
    STREQ [L(56)], [L(64)], "default"
    jnz .tiered
    lea rdi, [r15 + PS.priv]
    mov rsi, [L(56)]
    mov rdx, [L(64)]
    call arena_dup
    mov [r15 + PS.tier + STR.ptr], rax
    mov [r15 + PS.tier + STR.len], rdx
.tiered:
    JGET r12, "toolChoice"
    test rax, rax
    jz .choice_done
    lea rdi, [r15 + PS.priv]
    mov rsi, rax
    call json_clone
    mov [r15 + PS.choice], rax
.choice_done:
    JGET r12, "blockImages"
    mov rdi, rax
    xor esi, esi
    call json_bool
    mov [r15 + PS.blocked], rax
    ; the history
    lea rdi, [r15 + PS.priv]
    mov rsi, [r14 + PROVREQ.messages]
    mov rdx, r13
    call prov_history
    mov [L(32)], rax
    ; the system prompt leads the history
    cmp qword [r14 + PROVREQ.system + STR.len], 0
    je .led
    lea rdi, [r15 + PS.priv]
    call json_new_obj
    mov [L(40)], rax
    lea rbx, [r15 + PS.priv]
    JSETL rbx, [L(40)], "role", "system"
    JSETD rbx, [L(40)], "content", [r14 + PROVREQ.system + STR.ptr], [r14 + PROVREQ.system + STR.len]
    mov rax, [L(32)]
    mov rcx, [L(40)]
    mov rdx, [rax + JN.ptr]
    mov [rcx + JN.next], rdx
    mov [rax + JN.ptr], rcx
    test rdx, rdx
    jnz .tailed
    mov [rax + JN.tail], rcx
.tailed:
    inc qword [rax + JN.len]
.led:
    ; the body
    mov rdi, r15
    mov rsi, [L(32)]
    mov rdx, [L(0)]
    cmp qword [r15 + PS.api], PA_RESPONSES
    je .body_responses
    cmp qword [r15 + PS.api], PA_ANTHROPIC
    je .body_anthropic
    call pc_request
    jmp .body
.body_responses:
    call pr_request
    jmp .body
.body_anthropic:
    call pn_request
.body:
    test rax, rax
    js .out
    mov [L(24)], rax
    mov rax, [r15 + PS.limit]
    mov [r15 + PS.asked], rax
    lea rdi, [r15 + PS.priv]
    mov rsi, [L(24)]
    call pu_sanitize
    ; headers
    mov rdi, r15
    mov rsi, [L(0)]
    mov rdx, [L(24)]
    call headers
    test rax, rax
    js .out
    ; anthropic's betas travel as a header
    cmp qword [r15 + PS.api], PA_ANTHROPIC
    jne .write
    mov rdi, [L(24)]
    LSTR rsi, rdx, "betas"
    call json_remove
.write:
    lea rdi, [r15 + PS.body]
    mov rsi, [L(24)]
    call json_write
.out:
    LEAVE

; hdr: append one header line built in PS.hdrtext.  r15 = PS*, rbx = the header object
; The text is kept in the priv arena and its row added to PS.hdrs.
PRIV hdr_row
    ; rsi, rdx = text
    sub rsp, 8
    lea rdi, [r15 + PS.priv]
    call arena_dup
    lea rdi, [r15 + PS.hdrs]
    mov rsi, rax
    call buf_str
    add rsp, 8
    ret

; add: header "name: value" unless the caller's headers replace it
; in r15 = PS*, rbx = header options, rsi, rdx = name, rcx, r8 = value
PRIV add
    ENTER 32
    mov r12, rsi
    mov r13, rdx
    mov r14, rcx
    mov [L(0)], r8
    mov rdi, rbx
    call header_named
    test rax, rax
    jnz .out
    lea rdi, [r15 + PS.hdrtext]
    mov qword [rdi + BUF.len], 0
    BFMT rdi, "%s: %s", r12, r13, r14, qword [L(0)]
    mov rsi, [r15 + PS.hdrtext + BUF.ptr]
    mov rdx, [r15 + PS.hdrtext + BUF.len]
    call hdr_row
.out:
    LEAVE

%macro ADD 2                        ; "name", "literal value"
    LSTR rsi, rdx, %1
    LSTR rcx, r8, %2
    call add
%endmacro
%macro ADDV 3                       ; "name", ptr, len
    mov rcx, %2
    mov r8, %3
    LSTR rsi, rdx, %1
    call add
%endmacro

; bearer: "Bearer <key>" in the priv arena.  in r15 = PS*   out rax, rdx
PRIV bearer
    sub rsp, 8
    lea rdi, [r15 + PS.hdrtext]
    mov qword [rdi + BUF.len], 0
    BFMT rdi, "Bearer %s", qword [r15 + PS.key + STR.ptr], qword [r15 + PS.key + STR.len]
    lea rdi, [r15 + PS.priv]
    mov rsi, [r15 + PS.hdrtext + BUF.ptr]
    mov rdx, [r15 + PS.hdrtext + BUF.len]
    call arena_dup
    add rsp, 8
    ret

; headers: finish_headers.  in rdi = PS*, rsi = header options, rdx = body node
; out rax = 0 / -E_MSG
PRIV headers
    ENTER 80
    ; L(0) body, L(8) compat, L(16) openrouter, L(24) format, L(32) format len
    mov r15, rdi
    mov rbx, rsi
    mov [L(0)], rdx
    mov r12, [r15 + PS.req]
    mov r12, [r12 + PROVREQ.auth]
    ; copilot
    mov rax, [r15 + PS.provider + STR.ptr]
    mov rdx, [r15 + PS.provider + STR.len]
    STREQ rax, rdx, "github-copilot"
    jz .auth
    call copilot
.auth:
    ; the header that signs in. Kimi's subscription token is a Bearer header.
    cmp qword [r15 + PS.key + STR.len], 0
    je .fixed
    mov rax, [r15 + PS.provider + STR.ptr]
    mov rdx, [r15 + PS.provider + STR.len]
    STREQ rax, rdx, "cloudflare-ai-gateway"
    jz .not_gateway
    call bearer
    ADDV "cf-aig-authorization", rax, rdx
    jmp .fixed
.not_gateway:
    cmp qword [r15 + PS.api], PA_ANTHROPIC
    jne .bearer
    mov rax, [r15 + PS.provider + STR.ptr]
    mov rdx, [r15 + PS.provider + STR.len]
    STREQ rax, rdx, "github-copilot"
    jnz .bearer
    test r12, r12
    jz .api_key
    cmp qword [r12 + AUTH.kind], 1
    jne .api_key
    mov rax, [r15 + PS.provider + STR.ptr]
    mov rdx, [r15 + PS.provider + STR.len]
    STREQ rax, rdx, "kimi-coding"
    jnz .bearer
.api_key:
    ADDV "x-api-key", [r15 + PS.key + STR.ptr], [r15 + PS.key + STR.len]
    jmp .fixed
.bearer:
    call bearer
    ADDV "Authorization", rax, rdx
.fixed:
    cmp qword [r15 + PS.api], PA_ANTHROPIC
    jne .affinity
    ADD "anthropic-version", "2023-06-01"
    ADD "accept", "application/json"
    ADD "anthropic-dangerous-direct-browser-access", "true"
.affinity:
    cmp qword [r15 + PS.session + STR.len], 0
    je .content_type
    cmp qword [r15 + PS.cache_session + STR.len], 0
    je .content_type
    mov r13, [r15 + PS.model]
    JGET r13, "compat"
    mov [L(8)], rax
    ; openrouter?
    xor r14d, r14d
    mov rax, [r15 + PS.provider + STR.ptr]
    mov rdx, [r15 + PS.provider + STR.len]
    STREQ rax, rdx, "openrouter"
    jnz .openrouter
    mov rdi, [r15 + PS.url + BUF.ptr]
    mov rsi, [r15 + PS.url + BUF.len]
    LSTR rdx, rcx, "openrouter.ai"
    call pu_contains
    test eax, eax
    jz .send
.openrouter:
    mov r14d, 1
.send:
    mov [L(16)], r14
    mov esi, r14d
    cmp qword [r15 + PS.api], PA_RESPONSES
    jne .default
    mov esi, 1
.default:
    mov [L(40)], rsi
    JGET [L(8)], "sendSessionAffinityHeaders"
    mov rdi, rax
    mov rsi, [L(40)]
    call json_bool
    test eax, eax
    jz .content_type
    JSTR [L(8)], "sessionAffinityFormat"
    test rax, rax
    jnz .format
    LSTR rax, rdx, "openrouter"
    cmp qword [L(16)], 0
    jne .format
    xor edx, edx
    cmp qword [r15 + PS.api], PA_ANTHROPIC
    je .format
    LSTR rax, rdx, "openai"
.format:
    mov [L(24)], rax
    mov [L(32)], rdx
    mov r13, [r15 + PS.cache_session + STR.ptr]
    mov r14, [r15 + PS.cache_session + STR.len]
    STREQ [L(24)], [L(32)], "openrouter"
    jz .other_format
    ADDV "x-session-id", r13, r14
    jmp .content_type
.other_format:
    cmp qword [r15 + PS.api], PA_ANTHROPIC
    je .affinity_header
    STREQ [L(24)], [L(32)], "openai"
    jz .request_id
    ADDV "session_id", r13, r14
.request_id:
    ADDV "x-client-request-id", r13, r14
.affinity_header:
    cmp qword [r15 + PS.api], PA_RESPONSES
    je .content_type
    ADDV "x-session-affinity", r13, r14
.content_type:
    ADD "Content-Type", "application/json"
    ; the caller's headers
    mov rdi, rbx
    call json_first
    mov r12, rax
.option:
    test r12, r12
    jz .betas
    mov r13, [r12 + JN.key]
    mov r14, [r12 + JN.klen]
    test r14, r14
    jz .bad_name
    xor ecx, ecx
.char:
    cmp rcx, r14
    jae .name_ok
    movzx eax, byte [r13 + rcx]
    inc rcx
    mov edx, eax
    or edx, 32
    sub edx, 'a'
    cmp edx, 26
    jb .char
    mov edx, eax
    sub edx, '0'
    cmp edx, 10
    jb .char
    mov [L(40)], rcx
    lea rdi, [token_marks]
    mov esi, token_marks_len
    mov dl, al
    call str_find_byte
    mov rcx, [L(40)]
    test rax, rax
    jns .char
.bad_name:
    ERRF "Invalid provider header name"
    LEAVE
.name_ok:
    ; a beta header from the request replaces the caller's
    cmp qword [r15 + PS.api], PA_ANTHROPIC
    jne .value
    mov rdi, r13
    mov rsi, r14
    LSTR rdx, rcx, "anthropic-beta"
    call str_eq_ci
    test eax, eax
    jz .value
    JGET [L(0)], "betas"
    test rax, rax
    jnz .option_next
.value:
    lea rdi, [r15 + PS.hdrtext]
    mov qword [rdi + BUF.len], 0
    cmp byte [r12 + JN.type], JT_NULL
    je .removed
    cmp byte [r12 + JN.type], JT_STR
    jne .bad_value
    cmp qword [r12 + JN.len], 0
    je .empty
    lea rdi, [r15 + PS.hdrtext]
    BFMT rdi, "%s: %s", r13, r14, qword [r12 + JN.ptr], qword [r12 + JN.len]
    jmp .row
.removed:
    BFMT rdi, "%s:", r13, r14
    jmp .row
.empty:
    BFMT rdi, "%s;", r13, r14
    jmp .row
.bad_value:
    ERRF "Invalid provider header value"
    LEAVE
.row:
    mov rsi, [r15 + PS.hdrtext + BUF.ptr]
    mov rdx, [r15 + PS.hdrtext + BUF.len]
    call hdr_row
.option_next:
    mov r12, [r12 + JN.next]
    jmp .option
.betas:
    cmp qword [r15 + PS.api], PA_ANTHROPIC
    jne .check
    JGET [L(0)], "betas"
    mov r12, rax
    mov rdi, rax
    call json_len
    test rax, rax
    jz .check
    lea rdi, [r15 + PS.hdrtext]
    mov qword [rdi + BUF.len], 0
    LSTR rsi, rdx, "anthropic-beta: "
    call buf_append
    mov r12, [r12 + JN.ptr]
    xor r13d, r13d
.beta:
    test r12, r12
    jz .beta_done
    test r13d, r13d
    jz .beta_first
    lea rdi, [r15 + PS.hdrtext]
    mov sil, ','
    call buf_byte
.beta_first:
    mov r13d, 1
    lea rdi, [r15 + PS.hdrtext]
    mov rsi, [r12 + JN.ptr]
    mov rdx, [r12 + JN.len]
    call buf_append
    mov r12, [r12 + JN.next]
    jmp .beta
.beta_done:
    mov rsi, [r15 + PS.hdrtext + BUF.ptr]
    mov rdx, [r15 + PS.hdrtext + BUF.len]
    call hdr_row
.check:
    ; no control characters in any header
    mov r12, [r15 + PS.hdrs + BUF.ptr]
    mov r13, [r15 + PS.hdrs + BUF.len]
    add r13, r12
.row_check:
    cmp r12, r13
    jae .ok
    mov rsi, [r12 + STR.ptr]
    mov rcx, [r12 + STR.len]
    add rcx, rsi
.byte:
    cmp rsi, rcx
    jae .row_next
    movzx eax, byte [rsi]
    cmp eax, 0x20
    jb .bad_value
    cmp eax, 0x7f
    je .bad_value
    cmp eax, 0xc2
    jne .byte_next
    cmp byte [rsi + 1], 0xa0
    jb .bad_value
.byte_next:
    inc rsi
    jmp .byte
.row_next:
    add r12, STR_size
    jmp .row_check
.ok:
    xor eax, eax
    LEAVE

; copilot: the headers GitHub Copilot wants.  r15 = PS*, rbx = header options
PRIV copilot
    ENTER 16
    mov r12, [r15 + PS.req]
    mov rdi, [r12 + PROVREQ.messages]
    call json_first
    mov r13, rax
    xor r14d, r14d                  ; last role is not the user's
    mov qword [L(0)], 0             ; images
.message:
    test r13, r13
    jz .done
    JGET r13, "role"
    mov r12, rax
    xor r14d, r14d
    PEQ r12, "user"
    jnz .user
    mov r14d, 1
    PEQ r12, "toolResult"
    jz .next
.user:
    JGET r13, "content"
    mov rdi, rax
    call json_first
    mov r12, rax
.part:
    test r12, r12
    jz .next
    JGET r12, "type"
    PEQ rax, "image"
    jz .part_next
    mov qword [L(0)], 1
.part_next:
    mov r12, [r12 + JN.next]
    jmp .part
.next:
    mov r13, [r13 + JN.next]
    jmp .message
.done:
    test r14d, r14d
    jz .user_initiator
    ADD "X-Initiator", "agent"
    jmp .intent
.user_initiator:
    ADD "X-Initiator", "user"
.intent:
    ADD "Openai-Intent", "conversation-edits"
    cmp qword [L(0)], 0
    je .out
    ADD "Copilot-Vision-Request", "true"
.out:
    LEAVE

; ---- the transfer ----

; send: start (or start again) the request.  in rdi = PS*
PRIV send
    ENTER CURL_size
    mov rbx, rdi
    mov qword [rbx + PS.status], 0
    mov qword [rbx + PS.headers], 0
    mov qword [rbx + PS.errbody + BUF.len], 0
    and qword [rbx + PS.flags], ~(PF_HEAD | PF_ACCEPTED)
    lea rdi, [L(0)]
    mov esi, CURL_size
    call mem_zero
    lea rax, [rbx + PS.priv]
    mov [L(CURL.arena)], rax
    mov rax, [rbx + PS.url + BUF.ptr]
    mov [L(CURL.url + STR.ptr)], rax
    mov rax, [rbx + PS.url + BUF.len]
    mov [L(CURL.url + STR.len)], rax
    lea rax, [rbx + PS.hdrs]
    mov [L(CURL.headers)], rax
    mov rax, [rbx + PS.body + BUF.ptr]
    mov [L(CURL.body + STR.ptr)], rax
    mov rax, [rbx + PS.body + BUF.len]
    mov [L(CURL.body + STR.len)], rax
    mov rax, [rbx + PS.idle_ms]
    mov [L(CURL.idle_ms)], rax
    mov rax, [rbx + PS.headers_ms]
    mov [L(CURL.headers_ms)], rax
    lea rax, [on_head]
    mov [L(CURL.on_head)], rax
    lea rax, [on_data]
    mov [L(CURL.on_data)], rax
    lea rax, [on_done]
    mov [L(CURL.on_done)], rax
    mov [L(CURL.ctx)], rbx
    lea rdi, [L(0)]
    call prov_curl
    mov [rbx + PS.curl], rax
    LEAVE

PRIV retry_now                      ; (rdi = PS*)
    sub rsp, 8
    mov qword [rdi + PS.timer], 0
    call send
    add rsp, 8
    ret

PRIV on_head                        ; (rdi = PS*, esi = status, rdx = headers, rcx, r8)
    ENTER
    mov rbx, rdi
    mov r12d, esi
    mov [rbx + PS.status], r12
    mov [rbx + PS.headers], rdx
    mov [rbx + PS.reason + STR.ptr], rcx
    mov [rbx + PS.reason + STR.len], r8
    or qword [rbx + PS.flags], PF_HEAD
    lea eax, [r12 - 200]
    cmp eax, 100
    jae .out
    or qword [rbx + PS.flags], PF_ACCEPTED
    mov rdi, rbx
    call start_event
.out:
    LEAVE

PRIV on_data                        ; (rdi = PS*, rsi, rdx)  out eax = 1 to stop
    ENTER
    mov rbx, rdi
    test qword [rbx + PS.flags], PF_HEAD
    jz .stream
    test qword [rbx + PS.flags], PF_ACCEPTED
    jnz .stream
    cmp qword [rbx + PS.errbody + BUF.len], ERRBODY_MAX
    jae .go
    lea rdi, [rbx + PS.errbody]
    call buf_append
.go:
    xor eax, eax
    LEAVE
.stream:
    call ps_feed_bytes
    LEAVE

; ps_feed_bytes: rbx = PS*, rsi, rdx = stream bytes   out eax = 1 to stop
PRIV ps_feed_bytes
    sub rsp, 8
    lea rdi, [rbx + PS.sse]
    call sse_feed
    test rax, rax
    jz .out
    jns .stop
    test qword [rbx + PS.flags], PF_STOPPED
    jnz .stop
    mov rdi, rbx
    mov rsi, rax
    call fail_code
.stop:
    mov eax, 1
.out:
    add rsp, 8
    ret

; ps_feed: feed stream bytes without a transfer (tests).  in rdi = PS*, rsi, rdx
; out eax = 1 when the stream is over
FUNC ps_feed
    ENTER
    mov rbx, rdi
    call ps_feed_bytes
    LEAVE

; on_event: one server-sent event.  (rdi = PS*, rsi = SSE*, edx = 1 at end of stream)
; out eax = 0 go on, 1 stop, negative error
PRIV on_event
    ENTER 64
    mov rbx, rdi
    mov r12, rsi
    mov r13d, edx
    test qword [rbx + PS.flags], PF_ABORTED
    jnz .stop
    mov rdi, [r12 + SSE.data + BUF.ptr]
    mov rsi, [r12 + SSE.data + BUF.len]
    call str_trim
    STREQ rax, rdx, "[DONE]"
    jz .parse
    or qword [rbx + PS.flags], PF_STOPPED
.stop:
    mov eax, 1
    LEAVE
.parse:
    lea rdi, [rbx + PS.pkt]
    call arena_reset
    lea rdi, [rbx + PS.pkt]
    mov rsi, [r12 + SSE.data + BUF.ptr]
    mov rdx, [r12 + SSE.data + BUF.len]
    test rsi, rsi
    jnz .have
    lea rsi, [empty]
.have:
    cmp qword [rbx + PS.api], PA_ANTHROPIC
    je .repaired
    call json_parse
    jmp .parsed
.repaired:
    call pu_repaired
.parsed:
    test rax, rax
    jns .packet
    test r13d, r13d
    jz .malformed
    ERRF "The connection closed in the middle of an event: the stream ended without the rest."
    LEAVE
.malformed:
    cmp qword [rbx + PS.api], PA_ANTHROPIC
    je .out                         ; the parser's words
    ERRF "Error reading response: malformed server-sent event JSON."
    LEAVE
.packet:
    mov r14, rax
    cmp qword [rbx + PS.api], PA_ANTHROPIC
    je .headerless
    JGET r14, "error"
    mov r15, rax
    mov rax, [r12 + SSE.event + BUF.ptr]
    mov rdx, [r12 + SSE.event + BUF.len]
    STREQ rax, rdx, "error"
    jnz .failed
    mov rdi, r15
    call ps_present
    test eax, eax
    jz .headerless
.failed:
    test r15, r15
    jz .whole
    cmp byte [r15 + JN.type], JT_NULL
    jne .payload
.whole:
    mov r15, r14
.payload:
    mov rdi, rbx
    mov rsi, r15
    call stream_error
    mov rax, -E_MSG
    LEAVE
.headerless:
    ; a reply that came without headers starts with its first packet
    test qword [rbx + PS.flags], PF_STARTED
    jnz .dispatch
    JGET r14, "error"
    test rax, rax
    jz .type
    cmp byte [rax + JN.type], JT_NULL
    jne .dispatch
.type:
    JGET r14, "type"
    mov r15, rax
    PEQ r15, "error"
    jnz .dispatch
    PEQ r15, "response.failed"
    jnz .dispatch
    mov rdi, rbx
    call start_event
.dispatch:
    mov rdi, rbx
    mov rsi, r14
    cmp qword [rbx + PS.api], PA_RESPONSES
    je .responses
    cmp qword [rbx + PS.api], PA_ANTHROPIC
    je .anthropic
    call pc_event
    jmp .out
.responses:
    call pr_event
    jmp .out
.anthropic:
    call pn_event
.out:
    LEAVE

; ps_present: error_value_present.  in rdi = node or 0   out eax
FUNC ps_present
    xor eax, eax
    test rdi, rdi
    jz .out
    movzx ecx, byte [rdi + JN.type]
    cmp ecx, JT_NULL
    je .out
    cmp ecx, JT_BOOL
    je .bool
    cmp ecx, JT_STR
    je .string
    cmp ecx, JT_NUM
    je .number
.yes:
    mov eax, 1
.out:
    ret
.bool:
    movzx eax, byte [rdi + JN.flag]
    ret
.string:
    cmp qword [rdi + JN.len], 0
    jne .yes
    ret
.number:
    sub rsp, 8
    call json_f64
    add rsp, 8
    pxor xmm1, xmm1
    xor eax, eax
    ucomisd xmm0, xmm1
    setne al
    ret

; payload_text: sdk_error_payload: the message of an error value, else the value as JSON
; in rdi = BUF*, rsi = node
PRIV payload_text
    ENTER
    mov rbx, rdi
    mov r12, rsi
    mov rdi, rsi
    call ps_present
    test eax, eax
    jz .out
    JGET r12, "message"
    mov r13, rax
    mov rdi, rax
    call ps_present
    test eax, eax
    jnz .message
    mov r13, r12
    jmp .json
.message:
    mov rdi, r13
    call json_str
    test rax, rax
    jz .json
    mov rdi, rbx
    mov rsi, rax
    call buf_append
    LEAVE
.json:
    mov rdi, rbx
    mov rsi, r13
    call json_write
.out:
    LEAVE

; usage_suffix: the ChatGPT usage hint.  rbx = PS*, r12 = BUF*
PRIV usage_suffix
    sub rsp, 8
    cmp qword [rbx + PS.api], PA_RESPONSES
    jne .out
    mov rdi, [r12 + BUF.ptr]
    mov rsi, [r12 + BUF.len]
    LSTR rdx, rcx, "subscription_sharing_usage_limit_exceeded"
    call pu_contains
    test eax, eax
    jz .out
    mov rdi, r12
    LSTR rsi, rdx, 10, "Check your ChatGPT usage: https://chatgpt.com/settings/usage"
    call buf_append
.out:
    add rsp, 8
    ret

; stream_error: an error event inside the stream.  in rdi = PS*, rsi = payload
PRIV stream_error
    ENTER BUF_size
    mov rbx, rdi
    mov r13, rsi
    lea r12, [L(0)]
    mov rdi, r12
    mov esi, BUF_size
    call mem_zero
    mov rdi, r12
    mov rsi, r13
    call payload_text
    cmp qword [r12 + BUF.len], 0
    jne .raw
    mov rdi, r12
    LSTR rsi, rdx, "(no status code or body)"
    call buf_append
.raw:
    cmp qword [rbx + PS.api], PA_CHAT
    jne .suffix
    JGET r13, "metadata"
    JGET rax, "raw"
    mov rdi, rax
    call append_missing
.suffix:
    call usage_suffix
    mov rdi, rbx
    mov rsi, [r12 + BUF.ptr]
    mov rdx, [r12 + BUF.len]
    call ps_fail
    mov rdi, r12
    call buf_free
    LEAVE

; append_missing: add a new line with the raw text unless the message has it
; in rdi = node, r12 = BUF*
PRIV append_missing
    ENTER
    call pu_nonempty
    test rax, rax
    jz .out
    mov r13, rax
    mov r14, rdx
    mov rdi, [r12 + BUF.ptr]
    mov rsi, [r12 + BUF.len]
    mov rdx, r13
    mov rcx, r14
    call pu_contains
    test eax, eax
    jnz .out
    mov rdi, r12
    mov sil, 10
    call buf_byte
    mov rdi, r12
    mov rsi, r13
    mov rdx, r14
    call cut_page
.out:
    LEAVE

; truncated: append at most 4000 UTF-16 units of a body and say how much is missing
; in rdi = BUF*, rsi, rdx = text
PRIV truncated
    ENTER
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    mov rdi, rsi
    mov rsi, rdx
    call pu_u16len
    mov r14, rax
    cmp rax, 4000
    ja .cut
    mov rdi, rbx
    mov rsi, r12
    mov rdx, r13
    call buf_append
    LEAVE
.cut:
    mov rdi, r12
    mov rsi, r13
    mov edx, 4000
    call pu_u16take
    mov rdi, rbx
    mov rsi, r12
    mov rdx, rax
    call buf_append
    sub r14, 4000
    BFMT rbx, "... [truncated %u chars]", r14
    LEAVE

; cut_page: a body is kept whole unless it is far longer than any error message
; in rdi = BUF*, rsi, rdx = text
PRIV cut_page
    sub rsp, 8
    cmp rdx, 16000
    ja .cut
    call buf_append
    add rsp, 8
    ret
.cut:
    call truncated
    add rsp, 8
    ret

; http_message: the words for a refused request (native_http_error).
; in rdi = PS*, rsi = BUF* to fill, rdx, rcx = body
PRIV http_message
    ENTER 2 * BUF_size + 48
    ; L(0) sdk message BUF, L(24) normalized body BUF
    mov rbx, rdi
    mov r12, rsi                    ; out
    mov r13, rdx
    mov r14, rcx
    lea rdi, [L(0)]
    mov esi, 2 * BUF_size
    call mem_zero
    lea rdi, [rbx + PS.pkt]
    mov rsi, r13
    mov rdx, r14
    call json_parse
    test rax, rax
    jns .parsed
    xor eax, eax
.parsed:
    mov r15, rax                    ; response or 0
    mov [L(48)], rax                ; payload
    cmp qword [rbx + PS.api], PA_ANTHROPIC
    je .sdk
    test rax, rax
    jz .sdk
    JGET r15, "error"
    test rax, rax
    jz .sdk
    cmp byte [rax + JN.type], JT_NULL
    je .sdk
    mov [L(48)], rax
.sdk:
    ; "{status} {payload or body}"
    cmp qword [L(48)], 0
    je .from_body
    lea rdi, [L(0)]
    mov rsi, [L(48)]
    call payload_text
    mov r13, [L(0) + BUF.ptr]
    mov r14, [L(0) + BUF.len]
    jmp .have_text
.from_body:
.have_text:
    ; cut into the other buffer, then prefix the status
    mov qword [L(24) + BUF.len], 0
    test r14, r14
    jz .no_body
    lea rdi, [L(24)]
    mov rsi, r13
    mov rdx, r14
    call cut_page
.no_body:
    mov qword [L(0) + BUF.len], 0
    lea rdi, [L(0)]
    cmp qword [L(24) + BUF.len], 0
    jne .with_body
    BFMT rdi, "%u status code (no body)", qword [rbx + PS.status]
    jmp .sdk_done
.with_body:
    BFMT rdi, "%u %s", qword [rbx + PS.status], qword [L(24) + BUF.ptr], qword [L(24) + BUF.len]
.sdk_done:
    cmp qword [rbx + PS.api], PA_ANTHROPIC
    jne .openai
    mov rdi, r12
    mov rsi, [L(0) + BUF.ptr]
    mov rdx, [L(0) + BUF.len]
    call buf_append
    jmp .free
.openai:
    ; the body as JSON when the payload is an object with members
    xor r13d, r13d                  ; separate body present
    mov qword [L(24) + BUF.len], 0
    mov rax, [L(48)]
    test rax, rax
    jz .separate
    cmp byte [rax + JN.type], JT_OBJ
    jne .separate
    cmp qword [rax + JN.len], 0
    je .separate
    lea rdi, [rbx + PS.pkt]
    mov rsi, rax
    call pu_dump
    lea rdi, [L(24)]
    mov rsi, rax
    call truncated
    mov rdi, [L(0) + BUF.ptr]
    mov rsi, [L(0) + BUF.len]
    mov rdx, [L(24) + BUF.ptr]
    mov rcx, [L(24) + BUF.len]
    call pu_contains
    test eax, eax
    jnz .separate
    mov r13d, 1
.separate:
    cmp qword [rbx + PS.api], PA_RESPONSES
    jne .chat
    mov rax, [rbx + PS.provider + STR.ptr]
    mov rdx, [rbx + PS.provider + STR.len]
    STREQ rax, rdx, "openai"
    jz .other_provider
    LSTR rax, rdx, "OpenAI"
    jmp .provider
.other_provider:
    mov rax, [rbx + PS.provider + STR.ptr]
    mov rdx, [rbx + PS.provider + STR.len]
.provider:
    mov rcx, [L(0) + BUF.ptr]
    mov r8, [L(0) + BUF.len]
    test r13d, r13d
    jz .message
    mov rcx, [L(24) + BUF.ptr]
    mov r8, [L(24) + BUF.len]
.message:
    BFMT r12, "%s API error (%u): %s", rax, rdx, qword [rbx + PS.status], rcx, r8
    call usage_suffix
    jmp .free
.chat:
    test r13d, r13d
    jz .plain
    BFMT r12, "%u: %s", qword [rbx + PS.status], qword [L(24) + BUF.ptr], qword [L(24) + BUF.len]
    jmp .metadata
.plain:
    mov rdi, r12
    mov rsi, [L(0) + BUF.ptr]
    mov rdx, [L(0) + BUF.len]
    call buf_append
.metadata:
    JGET [L(48)], "metadata"
    JGET rax, "raw"
    mov rdi, rax
    call append_missing
.free:
    lea rdi, [L(0)]
    call buf_free
    lea rdi, [L(24)]
    call buf_free
    LEAVE

; server_delay: retry-after-ms, or retry-after in seconds.  in rdi = headers
; out rax = ms, or -1
PRIV server_delay
    ENTER
    mov rbx, rdi
    JSTR rbx, "retry-after-ms"
    test rax, rax
    jz .seconds
    mov rdi, rax
    mov rsi, rdx
    call str_to_f64
    test eax, eax
    jnz .have
.seconds:
    JSTR rbx, "retry-after"
    test rax, rax
    jz .none
    mov rdi, rax
    mov rsi, rdx
    call str_to_f64
    test eax, eax
    jz .none
    mulsd xmm0, [thousand]
.have:
    cvttsd2si rax, xmm0
    test rax, rax
    jns .out
    xor eax, eax                    ; also infinity and huge values
    ucomisd xmm0, [thousand]
    jbe .out
    mov rax, 0x7fffffffffff
.out:
    LEAVE
.none:
    mov rax, -1
    LEAVE

; refused: the server answered with an error status. Try again, or record the error.
; in rdi = PS*     out eax = 1 when another attempt is on its way
PRIV refused
    ENTER 2 * BUF_size + 16
    ; L(0) message BUF, L(24) body BUF
    mov rbx, rdi
    lea rdi, [L(0)]
    mov esi, 2 * BUF_size
    call mem_zero
    lea rdi, [L(24)]
    mov rsi, [rbx + PS.errbody + BUF.ptr]
    mov rdx, [rbx + PS.errbody + BUF.len]
    call utf8_lossy
    ; a body that repeats the key is shown without it
    lea rdi, [L(24)]
    call hide_key
    mov r12, -1                     ; server delay
    mov rax, [rbx + PS.attempt]
    cmp rax, [rbx + PS.retries]
    jae .final
    JGET [rbx + PS.headers], "x-should-retry"
    mov r13, rax
    PEQ r13, "true"
    jnz .retry
    PEQ r13, "false"
    jnz .final
    mov rax, [rbx + PS.status]
    cmp rax, 408
    je .retry
    cmp rax, 409
    je .retry
    cmp rax, 429
    je .retry
    cmp rax, 500
    jb .final
.retry:
    mov rdi, [rbx + PS.headers]
    call server_delay
    mov r12, rax
    cmp r12, -1
    je .backoff
    cmp qword [rbx + PS.max_delay], 0
    je .wait
    cmp r12, [rbx + PS.max_delay]
    jbe .wait
    ; the server asks for too long a wait
    lea rdi, [L(0)]
    mov rax, r12
    add rax, 999
    xor edx, edx
    mov ecx, 1000
    div rcx
    mov r13, rax
    mov rax, [rbx + PS.max_delay]
    add rax, 999
    xor edx, edx
    div rcx
    mov r14, rax
    BFMT rdi, "Server requested %us retry delay (max: %us). ", r13, r14
    mov rdi, rbx
    lea rsi, [L(0)]
    mov rdx, [L(24) + BUF.ptr]
    mov rcx, [L(24) + BUF.len]
    call http_message
    jmp .record
.backoff:
    ; 500 ms doubled up to four times, less up to a quarter
    mov rcx, [rbx + PS.attempt]
    mov eax, 4
    cmp rcx, rax
    cmova rcx, rax
    mov r12d, 500
    shl r12, cl
    mov qword [rsp], 0
    lea rdi, [rsp]
    mov esi, 1
    call sys_random
    movzx eax, byte [rsp]
    mov ecx, 1020
    sub ecx, eax
    imul rax, r12, 1
    imul rax, rcx
    xor edx, edx
    mov ecx, 1020
    div rcx
    mov r12, rax
.wait:
    inc qword [rbx + PS.attempt]
    mov rdi, r12
    lea rsi, [retry_now]
    mov rdx, rbx
    call loop_timer_add
    mov [rbx + PS.timer], rax
    mov qword [rbx + PS.curl], 0
    mov r12d, 1
    jmp .free
.final:
    mov rdi, rbx
    lea rsi, [L(0)]
    mov rdx, [L(24) + BUF.ptr]
    mov rcx, [L(24) + BUF.len]
    call http_message
    lea rdi, [L(0)]
    call hide_key
    ; a key that is a variable's name with its $ forgotten
    mov rax, [rbx + PS.status]
    cmp rax, 401
    je .hint
    cmp rax, 403
    jne .record
.hint:
    lea rdi, [L(0)]
    call dollar_hint
.record:
    mov rdi, rbx
    mov rsi, [L(0) + BUF.ptr]
    mov rdx, [L(0) + BUF.len]
    call ps_fail
    xor r12d, r12d
.free:
    lea rdi, [L(0)]
    call buf_free
    lea rdi, [L(24)]
    call buf_free
    mov rax, r12
    LEAVE

; hide_key: replace the key in a BUF when it is long enough to be a secret
; in rbx = PS*, rdi = BUF*
PRIV hide_key
    ENTER
    mov r12, rdi
    mov r13, [rbx + PS.key + STR.len]
    cmp r13, 16
    jb .out
    xor r14d, r14d                  ; from
.find:
    mov rdi, [r12 + BUF.ptr]
    add rdi, r14
    mov rsi, [r12 + BUF.len]
    sub rsi, r14
    jbe .out
    mov rdx, [rbx + PS.key + STR.ptr]
    mov rcx, r13
    call str_find
    test rax, rax
    js .out
    add r14, rax
    ; "[key hidden]" is 12 bytes and the key at least 16: shrink in place
    mov rdi, [r12 + BUF.ptr]
    add rdi, r14
    lea rsi, [s_hidden]
    mov edx, 12
    call mem_copy
    mov rdi, [r12 + BUF.ptr]
    add rdi, r14
    lea rsi, [rdi + r13]
    add rdi, 12
    mov rdx, [r12 + BUF.len]
    sub rdx, r14
    sub rdx, r13
    call mem_move
    mov rax, r13
    sub rax, 12
    sub [r12 + BUF.len], rax
    add r14, 12
    jmp .find
.out:
    LEAVE

; dollar_hint: in rbx = PS*, rdi = BUF* to add the hint to
PRIV dollar_hint
    ENTER
    mov r15, rdi
    mov r12, [rbx + PS.key + STR.ptr]
    mov r13, [rbx + PS.key + STR.len]
    test r13, r13
    jz .out
    xor r14d, r14d                  ; has '_'
    xor ecx, ecx
.char:
    cmp rcx, r13
    jae .chars
    movzx eax, byte [r12 + rcx]
    mov edx, eax
    sub edx, 'A'
    cmp edx, 26
    jb .next
    test rcx, rcx
    jz .out
    cmp eax, '_'
    jne .digit
    mov r14d, 1
    jmp .next
.digit:
    sub eax, '0'
    cmp eax, 10
    jae .out
.next:
    inc rcx
    jmp .char
.chars:
    test r14d, r14d
    jz .out
    mov rdi, r12
    mov rsi, r13
    LSTR rdx, rcx, "_KEY"
    call str_ends
    test eax, eax
    jnz .known
    mov rdi, r12
    mov rsi, r13
    LSTR rdx, rcx, "_TOKEN"
    call str_ends
    test eax, eax
    jnz .known
    mov rdi, r12
    mov rsi, r13
    LSTR rdx, rcx, "_SECRET"
    call str_ends
    test eax, eax
    jnz .known
    mov rdi, r12
    mov rsi, r13
    call env_get
    test rax, rax
    jz .out
.known:
    BFMT r15, "%cThe API key looks like a variable name. Did you mean $%s?", 10, r12, r13
.out:
    LEAVE

PRIV on_done                        ; (rdi = PS*, rsi = CURLRES*)
    ENTER 32
    mov rbx, rdi
    mov r12, rsi
    mov qword [rbx + PS.curl], 0
    test qword [rbx + PS.flags], PF_ABORTED
    jnz .end
    cmp qword [r12 + CURLRES.result], -E_CANCELLED
    jne .not_cancelled
    or qword [rbx + PS.flags], PF_ABORTED
    jmp .end
.not_cancelled:
    cmp qword [r12 + CURLRES.result], 0
    je .ran
    mov rdi, rbx
    mov rsi, [r12 + CURLRES.msg + STR.ptr]
    mov rdx, [r12 + CURLRES.msg + STR.len]
    call ps_fail
    jmp .end
.ran:
    test qword [rbx + PS.flags], PF_FAILED
    jnz .end
    cmp qword [r12 + CURLRES.received], 0
    jne .received
    mov rax, [r12 + CURLRES.exit]
    test rax, rax
    jz .received
    cmp rax, 22
    je .received
    ; curl failed before the server sent anything: its own words
    mov rsi, [r12 + CURLRES.stderr + STR.ptr]
    mov rdx, [r12 + CURLRES.stderr + STR.len]
    test rdx, rdx
    jz .exit_status
    mov rdi, rbx
    call ps_fail
    jmp .end
.exit_status:
    mov rdi, rbx
    mov rsi, [r12 + CURLRES.exit]
    call fail_exit
    jmp .end
.received:
    test qword [rbx + PS.flags], PF_HEAD
    jz .stream
    test qword [rbx + PS.flags], PF_ACCEPTED
    jnz .stream
    mov rdi, rbx
    call refused
    test eax, eax
    jnz .out                        ; another attempt
    jmp .end
.stream:
    mov rdi, rbx
    call ps_finish_stream
    ; the transfer must have ended well unless a terminal event closed the stream
    test qword [rbx + PS.flags], PF_FAILED
    jnz .end
    cmp qword [r12 + CURLRES.stopped], 0
    je .exit
    cmp qword [rbx + PS.api], PA_ANTHROPIC
    jne .end
.exit:
    mov rax, [r12 + CURLRES.exit]
    test rax, rax
    jz .end
    mov rdi, rbx
    mov rsi, rax
    call fail_exit
.end:
    mov rdi, rbx
    call finalize
.out:
    LEAVE

PRIV fail_exit                      ; in rdi = PS*, rsi = exit code
    push rbx
    push r12
    sub rsp, 8
    mov rbx, rdi
    mov r12, rsi
    mov qword [rbx + PS.hdrtext + BUF.len], 0
    lea rdi, [rbx + PS.hdrtext]
    BFMT rdi, "Provider request failed (exit status: %u)", r12
    mov rdi, rbx
    mov rsi, [rbx + PS.hdrtext + BUF.ptr]
    mov rdx, [rbx + PS.hdrtext + BUF.len]
    call ps_fail
    add rsp, 8
    pop r12
    pop rbx
    ret

; ps_finish_stream: the stream ended: flush the last event and close the reply.
; in rdi = PS*
PRIV ps_finish_stream
    ENTER
    mov rbx, rdi
    test qword [rbx + PS.flags], PF_STOPPED
    jnz .finish
    lea rdi, [rbx + PS.sse]
    call sse_eof
    test rax, rax
    jns .finish
    test qword [rbx + PS.flags], PF_STOPPED
    jnz .finish
    mov rdi, rbx
    mov rsi, rax
    call fail_code
    LEAVE
.finish:
    test qword [rbx + PS.flags], PF_FAILED | PF_ABORTED
    jnz .out
    ; an error sent with a success status instead of a stream
    mov rdi, rbx
    call unframed_error
    test eax, eax
    jnz .out
    mov rdi, rbx
    cmp qword [rbx + PS.api], PA_RESPONSES
    je .responses
    cmp qword [rbx + PS.api], PA_ANTHROPIC
    je .anthropic
    call pc_finish
    jmp .result
.responses:
    call pr_finish
    jmp .result
.anthropic:
    call pn_finish
.result:
    test rax, rax
    jns .out
    mov rdi, rbx
    mov rsi, rax
    call fail_code
.out:
    LEAVE

; ps_finish_test is used by tests/provider.asm
FUNC ps_end_stream
    ENTER
    mov rbx, rdi
    call ps_finish_stream
    mov rdi, rbx
    call finalize
    LEAVE

; unframed_error: in rdi = PS*   out eax = 1 when the body was a JSON error
PRIV unframed_error
    ENTER BUF_size
    mov rbx, rdi
    test qword [rbx + PS.sse + SSE.flags], SF_FRAMED
    jnz .no
    mov rdx, [rbx + PS.sse + SSE.unframed + BUF.len]
    test rdx, rdx
    jz .no
    lea rdi, [rbx + PS.pkt]
    mov rsi, [rbx + PS.sse + SSE.unframed + BUF.ptr]
    call json_parse
    test rax, rax
    js .no
    mov r12, rax
    ; error.message, error or message
    JGET r12, "error"
    mov r13, rax
    test rax, rax
    jz .no
    cmp byte [rax + JN.type], JT_NULL
    je .no
    JGET r13, "message"
    mov rdi, rax
    call pu_nonempty
    test rax, rax
    jnz .said
    mov rdi, r13
    call pu_nonempty
    test rax, rax
    jnz .said
    JGET r12, "message"
    mov rdi, rax
    call pu_nonempty
    test rax, rax
    jz .no
.said:
    mov r14, rax
    mov r15, rdx
    lea rdi, [L(0)]
    mov esi, BUF_size
    call mem_zero
    lea rdi, [L(0)]
    mov rsi, r14
    mov rdx, r15
    call truncated
    ; a numeric code tells whether trying again can help
    JGET r13, "code"
    call .number
    jnz .code
    JGET r13, "status"
    call .number
    jnz .code
    JGET r12, "code"
    call .number
    jnz .code
    JGET r12, "status"
    call .number
    jz .plain
.code:
    mov r14, rax
    mov qword [rbx + PS.hdrtext + BUF.len], 0
    lea rdi, [rbx + PS.hdrtext]
    mov rsi, r14
    call buf_u64
    mov rdi, [L(0) + BUF.ptr]
    mov rsi, [L(0) + BUF.len]
    mov rdx, [rbx + PS.hdrtext + BUF.ptr]
    mov rcx, [rbx + PS.hdrtext + BUF.len]
    call pu_contains
    test eax, eax
    jnz .plain
    mov qword [rbx + PS.hdrtext + BUF.len], 0
    lea rdi, [rbx + PS.hdrtext]
    BFMT rdi, "%u: %s", r14, qword [L(0) + BUF.ptr], qword [L(0) + BUF.len]
    mov rsi, [rbx + PS.hdrtext + BUF.ptr]
    mov rdx, [rbx + PS.hdrtext + BUF.len]
    jmp .fail
.plain:
    mov rsi, [L(0) + BUF.ptr]
    mov rdx, [L(0) + BUF.len]
.fail:
    mov rdi, rbx
    call ps_fail
    lea rdi, [L(0)]
    call buf_free
    mov eax, 1
    LEAVE
.no:
    xor eax, eax
    LEAVE
; .number: rax = node; out rax = value, ZF clear when it is a u32
.number:
    sub rsp, 8
    mov rdi, rax
    call pu_u64
    add rsp, 8
    mov rcx, rax
    shr rcx, 32
    jnz .not_number
    test edx, edx
    ret
.not_number:
    xor edx, edx
    ret

section .rodata
%macro LEVEL 1
    [section .rodata.level]
%%s: db %1
%%e:
    __SECT__
    dq %%s, %%e - %%s
%endmacro
align 8
thousand: dq 1000.0
levels:
    LEVEL "off"
    LEVEL "minimal"
    LEVEL "low"
    LEVEL "medium"
    LEVEL "high"
    LEVEL "xhigh"
    LEVEL "max"
empty: db 0
STRDEF token_marks, "!#$%&'*+-.^_`|~"
STRDEF s_env_retention, "PI_CACHE_RETENTION"
s_hidden: db "[key hidden]"
