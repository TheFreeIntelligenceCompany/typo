; The Anthropic Messages adapter: ../src/anthropic.rs (request and Response).
%include "inc/typo.inc"
%include "src/provider.inc"

section .text

%macro PUSHN 2
    mov rsi, %2
    mov rdi, %1
    call json_push
%endmacro

%macro TYPE_IS 2                    ; node, "text": ZF clear when node.type is it
    mov rdi, %1
    LSTR rsi, rdx, %2
    call pn_type_is
    test eax, eax
%endmacro

PRIV pn_type_is
    ENTER
    mov r12, rsi
    mov r13, rdx
    JGET rdi, "type"
    mov rdi, rax
    mov rsi, r12
    mov rdx, r13
    call json_is
    LEAVE

PRIV new_obj                        ; rbx = ARENA*
    sub rsp, 8
    mov rdi, rbx
    call json_new_obj
    add rsp, 8
    ret

PRIV new_arr                        ; rbx = ARENA*
    sub rsp, 8
    mov rdi, rbx
    call json_new_arr
    add rsp, 8
    ret

; blank: a string node that is absent or only whitespace.  in rdi = node   out eax
PRIV blank
    sub rsp, 8
    call json_str
    mov rdi, rax
    mov rsi, rdx
    call str_trim_js
    xor eax, eax
    test rdx, rdx
    sete al
    add rsp, 8
    ret

; image_block: {type:"image", source} of an inline image part
; in rbx = ARENA*, rdi = part     out rax = node, or -E_MSG
PRIV image_block
    ENTER 48
    JGET rdi, "image_url"
    JSTR rax, "url"
    mov r12, rax
    mov r13, rdx
    test rax, rax
    jz .bad
    mov rdi, rax
    mov rsi, rdx
    LSTR rdx, rcx, "data:"
    call str_starts
    test eax, eax
    jz .bad
    add r12, 5
    sub r13, 5
    mov rdi, r12
    mov rsi, r13
    LSTR rdx, rcx, ";base64,"
    call str_find
    test rax, rax
    js .bad
    mov r14, rax                    ; mime length
    call new_obj
    mov r15, rax
    JSETL rbx, r15, "type", "base64"
    JSETD rbx, r15, "media_type", r12, r14
    lea rax, [r12 + r14 + 8]
    mov [L(0)], rax
    mov rax, r13
    sub rax, r14
    sub rax, 8
    mov [L(8)], rax
    JSETD rbx, r15, "data", [L(0)], [L(8)]
    call new_obj
    mov r12, rax
    JSETL rbx, r12, "type", "image"
    JSETN rbx, r12, "source", r15
    mov rax, r12
    LEAVE
.bad:
    ERRF "Expected inline image"
    LEAVE

; content_blocks: append the blocks of a message's content to an array
; in rbx = ARENA*, rdi = content, rsi = array, rdx = 1 to drop blank texts
; out rax = 0 / -E_MSG
PRIV content_blocks
    ENTER 16
    mov r12, rdi
    mov r13, rsi
    mov [L(0)], rdx
    call json_str
    test rax, rax
    jz .parts
    test rdx, rdx
    jz .done
    cmp qword [L(0)], 0
    je .text
    mov rdi, r12
    call blank
    test eax, eax
    jnz .done
.text:
    call new_obj
    mov r14, rax
    JSETL rbx, r14, "type", "text"
    JSETC rbx, r14, "text", r12
    PUSHN r13, r14
    jmp .done
.parts:
    mov rdi, r12
    call json_first
    mov r12, rax
.part:
    test r12, r12
    jz .done
    TYPE_IS r12, "text"
    jz .image
    JGET r12, "text"
    mov r14, rax
    mov rdi, rax
    call pu_nonempty
    test rax, rax
    jz .next
    cmp qword [L(0)], 0
    je .keep
    mov rdi, r14
    call blank
    test eax, eax
    jnz .next
.keep:
    mov rdi, rbx
    mov rsi, r12
    call json_clone
    PUSHN r13, rax
    jmp .next
.image:
    TYPE_IS r12, "image_url"
    jz .next
    mov rdi, r12
    call image_block
    test rax, rax
    js .out
    PUSHN r13, rax
.next:
    mov r12, [r12 + JN.next]
    jmp .part
.done:
    xor eax, eax
.out:
    LEAVE

; result_content: the content of a tool_result.  in rbx = ARENA*, rdi = content
; out rax = node, or -E_MSG
PRIV result_content
    ENTER BUF_size + 16
    mov r12, rdi
    call json_type
    cmp eax, JT_STR
    jne .array
    mov rdi, rbx
    mov rsi, r12
    call json_clone
    LEAVE
.array:
    xor r14d, r14d                  ; images
    xor r15d, r15d                  ; texts
    mov rdi, r12
    call json_first
    mov r13, rax
.scan:
    test r13, r13
    jz .scanned
    TYPE_IS r13, "image_url"
    jz .scan_text
    mov r14d, 1
.scan_text:
    TYPE_IS r13, "text"
    jz .scan_next
    mov r15d, 1
.scan_next:
    mov r13, [r13 + JN.next]
    jmp .scan
.scanned:
    test r14d, r14d
    jnz .blocks
    lea rdi, [L(0)]
    mov esi, BUF_size
    call mem_zero
    mov rdi, r12
    call json_first
    mov r13, rax
    xor r14d, r14d
.join:
    test r13, r13
    jz .joined
    JSTR r13, "text"
    test rax, rax
    jz .join_next
    mov [L(BUF_size)], rax
    mov [L(BUF_size + 8)], rdx
    test r14d, r14d
    jz .first
    lea rdi, [L(0)]
    mov sil, 10
    call buf_byte
.first:
    mov r14d, 1
    lea rdi, [L(0)]
    mov rsi, [L(BUF_size)]
    mov rdx, [L(BUF_size + 8)]
    call buf_append
.join_next:
    mov r13, [r13 + JN.next]
    jmp .join
.joined:
    mov rdi, rbx
    mov rsi, [L(0) + BUF.ptr]
    mov rdx, [L(0) + BUF.len]
    call pu_text
    mov r12, rax
    lea rdi, [L(0)]
    call buf_free
    mov rax, r12
    LEAVE
.blocks:
    call new_arr
    mov r14, rax
    test r15d, r15d
    jnz .with_text
    call new_obj
    mov r13, rax
    JSETL rbx, r13, "type", "text"
    JSETL rbx, r13, "text", "(see attached image)"
    PUSHN r14, r13
.with_text:
    mov rdi, r12
    call json_first
    mov r13, rax
.part:
    test r13, r13
    jz .done
    TYPE_IS r13, "text"
    jz .image
    call new_obj
    mov r15, rax
    JSETL rbx, r15, "type", "text"
    JGET r13, "text"
    JSETC rbx, r15, "text", rax
    PUSHN r14, r15
    jmp .next
.image:
    TYPE_IS r13, "image_url"
    jz .next
    mov rdi, r13
    call image_block
    test rax, rax
    js .out
    PUSHN r14, rax
.next:
    mov r13, [r13 + JN.next]
    jmp .part
.done:
    mov rax, r14
.out:
    LEAVE

; assistant_blocks: in rbx = ARENA*, rdi = message, rsi = array, edx = same model,
; ecx = compat.allowEmptySignature       out rax = 0 / -E_MSG
PRIV assistant_blocks
    ENTER 64
    ; L(0) message, L(8) out, L(16) same, L(24) allow, L(32) block, L(40) signature
    mov [L(0)], rdi
    mov [L(8)], rsi
    mov [L(16)], rdx
    mov [L(24)], rcx
    JGET [L(0)], "_sourceBlocks"
    JGET rax, "blocks"
    mov r12, rax
    mov rdi, rax
    call json_type
    cmp eax, JT_ARR
    jne .plain
    mov r12, [r12 + JN.ptr]
.block:
    test r12, r12
    jz .done
    JGET r12, "thinkingSignature"
    mov [L(40)], rax
    TYPE_IS r12, "thinking"
    jz .call
    JGET r12, "redacted"
    mov rdi, rax
    xor esi, esi
    call json_bool
    test eax, eax
    jz .thinking
    cmp qword [L(16)], 0
    je .next
    call new_obj
    mov r13, rax
    JSETL rbx, r13, "type", "redacted_thinking"
    JSETC rbx, r13, "data", [L(40)]
    jmp .push
.thinking:
    cmp qword [L(16)], 0
    je .as_text
    cmp qword [L(24)], 0
    jne .signed
    mov rdi, [L(40)]
    call blank
    test eax, eax
    jnz .as_text
.signed:
    call new_obj
    mov r13, rax
    JSETL rbx, r13, "type", "thinking"
    JGET r12, "thinking"
    JSETC rbx, r13, "thinking", rax
    mov rdi, [L(40)]
    call json_str
    test rax, rax
    jnz .signature
    LSTR rax, rdx, ""
.signature:
    JSETD rbx, r13, "signature", rax, rdx
    jmp .push
.as_text:
    JGET r12, "thinking"
    mov r14, rax
    mov rdi, rax
    call blank
    test eax, eax
    jnz .next
    call new_obj
    mov r13, rax
    JSETL rbx, r13, "type", "text"
    JSETC rbx, r13, "text", r14
    jmp .push
.call:
    TYPE_IS r12, "toolCall"
    jz .text
    call new_obj
    mov r13, rax
    JSETL rbx, r13, "type", "tool_use"
    JGET r12, "id"
    JSETC rbx, r13, "id", rax
    JGET r12, "name"
    JSETC rbx, r13, "name", rax
    JGET r12, "arguments"
    JSETC rbx, r13, "input", rax
    jmp .push
.text:
    TYPE_IS r12, "text"
    jz .next
    JGET r12, "text"
    mov r14, rax
    mov rdi, rax
    call blank
    test eax, eax
    jnz .next
    call new_obj
    mov r13, rax
    JSETL rbx, r13, "type", "text"
    JSETC rbx, r13, "text", r14
.push:
    PUSHN [L(8)], r13
.next:
    mov r12, [r12 + JN.next]
    jmp .block
.plain:
    JGET [L(0)], "reasoning"
    mov rdi, rax
    call pu_nonempty
    test rax, rax
    jz .content
    mov r12, rax
    mov r14, rdx
    call new_obj
    mov r13, rax
    JSETL rbx, r13, "type", "text"
    JSETD rbx, r13, "text", r12, r14
    PUSHN [L(8)], r13
.content:
    JGET [L(0)], "content"
    mov rdi, rax
    mov rsi, [L(8)]
    xor edx, edx
    call content_blocks
    test rax, rax
    js .out
    JGET [L(0)], "tool_calls"
    mov rdi, rax
    call json_first
    mov r12, rax
.tool:
    test r12, r12
    jz .done
    call new_obj
    mov r13, rax
    JSETL rbx, r13, "type", "tool_use"
    JGET r12, "id"
    JSETC rbx, r13, "id", rax
    JGET r12, "function"
    mov r14, rax
    JGET r14, "name"
    JSETC rbx, r13, "name", rax
    JSTR r14, "arguments"
    test rax, rax
    jz .no_arguments
    mov rdi, rbx
    mov rsi, rax
    call json_parse_copy
    test rax, rax
    js .out
    JSETN rbx, r13, "input", rax
    PUSHN [L(8)], r13
    mov r12, [r12 + JN.next]
    jmp .tool
.no_arguments:
    ERRF "Missing tool arguments"
    LEAVE
.done:
    xor eax, eax
.out:
    LEAVE

; effort: the level name for adaptive thinking.  in r15 = PS*     out rax, rdx
PRIV effort
    ENTER 32
    mov rax, [r15 + PS.think + STR.ptr]
    mov [L(0)], rax
    mov rax, [r15 + PS.think + STR.len]
    mov [L(8)], rax
    JGET [r15 + PS.model], "compat"
    JGET rax, "forceAdaptiveThinking"
    mov rdi, rax
    xor esi, esi
    call json_bool
    test eax, eax
    jz .high
    STREQ [L(0)], [L(8)], "off"
    jnz .high
    JGET [r15 + PS.model], "thinkingLevelMap"
    mov rdi, rax
    mov rsi, [L(0)]
    mov rdx, [L(8)]
    call json_get
    mov rdi, rax
    call json_str
    test rax, rax
    jnz .out
    STREQ [L(0)], [L(8)], "minimal"
    jnz .low
    STREQ [L(0)], [L(8)], "low"
    jnz .low
    STREQ [L(0)], [L(8)], "medium"
    jz .high
    LSTR rax, rdx, "medium"
    LEAVE
.low:
    LSTR rax, rdx, "low"
    LEAVE
.high:
    LSTR rax, rdx, "high"
.out:
    LEAVE

; adaptive: {type:"adaptive", display:"summarized"[, block_binding]}.  rbx = ARENA*
; in edi = 1 with block_binding     out rax
PRIV adaptive
    push r12
    push r13
    push r14
    mov r14, rdi
    call new_obj
    mov r12, rax
    JSETL rbx, r12, "type", "adaptive"
    JSETL rbx, r12, "display", "summarized"
    test r14, r14
    jz .out
    call new_obj
    mov r13, rax
    JSETL rbx, r13, "prefix_mismatch_behavior", "drop_block"
    JSETN rbx, r12, "block_binding", r13
.out:
    mov rax, r12
    pop r14
    pop r13
    pop r12
    ret

; with_effort: {effort: text}.  rbx = ARENA*, in rdi, rsi = text    out rax
PRIV with_effort
    push r12
    push r13
    push r14
    mov r12, rdi
    mov r13, rsi
    call new_obj
    mov r14, rax
    JSETD rbx, r14, "effort", r12, r13
    mov rax, r14
    pop r14
    pop r13
    pop r12
    ret

; tools: in r15 = PS*, rbx = ARENA*     out rax = array, or -E_MSG
PRIV tools
    ENTER 64
    mov r13, [r15 + PS.model]
    JGET r13, "compat"
    mov r13, rax
    JGET r13, "supportsStrictTools"
    mov rdi, rax
    xor esi, esi
    call json_bool
    mov [L(0)], rax
    JGET r13, "supportsEagerToolInputStreaming"
    mov rdi, rax
    mov esi, 1
    call json_bool
    mov [L(8)], rax
    call new_arr
    mov r14, rax
    mov rax, [r15 + PS.req]
    mov rdi, [rax + PROVREQ.tools]
    call json_first
    mov r12, rax
.tool:
    test r12, r12
    jz .done
    mov rdi, rbx
    mov rsi, r12
    mov rdx, [L(0)]
    mov ecx, 1
    call pu_strict
    test rax, rax
    js .out
    mov [L(16)], rax                ; schema
    mov [L(24)], rdx                ; strict
    mov rdi, rax
    LSTR rsi, rdx, "properties"
    call json_remove
    mov [L(32)], rax
    mov rdi, [L(16)]
    LSTR rsi, rdx, "required"
    call json_remove
    mov [L(40)], rax
    cmp qword [L(24)], 0
    jne .schema
    call new_obj
    mov [L(16)], rax
    JSETL rbx, [L(16)], "type", "object"
.schema:
    cmp qword [L(32)], 0
    jne .properties
    call new_obj
    mov [L(32)], rax
.properties:
    JSETN rbx, [L(16)], "properties", [L(32)]
    cmp qword [L(40)], 0
    jne .required
    call new_arr
    mov [L(40)], rax
.required:
    JSETN rbx, [L(16)], "required", [L(40)]
    call new_obj
    mov r13, rax
    JGET r12, "name"
    JSETC rbx, r13, "name", rax
    JGET r12, "description"
    JSETC rbx, r13, "description", rax
    JSETN rbx, r13, "input_schema", [L(16)]
    cmp qword [L(24)], 0
    je .eager
    JSETB rbx, r13, "strict", 1
.eager:
    cmp qword [L(8)], 0
    je .push
    JSETB rbx, r13, "eager_input_streaming", 1
.push:
    PUSHN r14, r13
    mov r12, [r12 + JN.next]
    jmp .tool
.done:
    mov rax, r14
.out:
    LEAVE

; last: the last child of an array.  in rdi = node    out rax or 0
PRIV last
    sub rsp, 8
    call json_first
    test rax, rax
    jz .out
.next:
    cmp qword [rax + JN.next], 0
    je .out
    mov rax, [rax + JN.next]
    jmp .next
.out:
    add rsp, 8
    ret

; role_message: {role, content}.  rbx = ARENA*, rdi, rsi = role, rdx = content node
PRIV role_message
    ENTER
    mov r12, rdi
    mov r13, rsi
    mov r14, rdx
    call new_obj
    mov r15, rax
    JSETD rbx, r15, "role", r12, r13
    JSETN rbx, r15, "content", r14
    mov rax, r15
    LEAVE

; flush: move the held system messages.  in rdi = pending array, rsi = messages
PRIV flush
    ENTER
    mov r12, rsi
    mov r13, [rdi + JN.ptr]
    mov qword [rdi + JN.ptr], 0
    mov qword [rdi + JN.tail], 0
    mov qword [rdi + JN.len], 0
.next:
    test r13, r13
    jz .out
    mov r14, [r13 + JN.next]
    mov qword [r13 + JN.next], 0
    PUSHN r12, r13
    mov r13, r14
    jmp .next
.out:
    LEAVE

; managed_message: {role:"system", content:[], output_config:{effort}}
; rbx = ARENA*, rdi, rsi = effort       out rax
PRIV managed_message
    ENTER
    mov r12, rdi
    mov r13, rsi
    call new_obj
    mov r14, rax
    JSETL rbx, r14, "role", "system"
    call new_arr
    JSETN rbx, r14, "content", rax
    mov rdi, r12
    mov rsi, r13
    call with_effort
    JSETN rbx, r14, "output_config", rax
    mov rax, r14
    LEAVE

; pn_request: in rdi = PS*, rsi = history, rdx = header options   out rax = body / -E_MSG
FUNC pn_request
    ENTER 176
    ; L(0) header options, L(8) model, L(16) compat, L(24) system, L(32) messages
    ; L(40) pending, L(48) message, L(56) previous was a tool, L(64) first, L(72) vision
    ; L(80) managed, L(88) work, L(96) role, L(104) cache, L(112) body
    mov r15, rdi
    mov r14, rsi
    mov [L(0)], rdx
    lea rbx, [r15 + PS.priv]
    mov rax, [r15 + PS.model]
    mov [L(8)], rax
    JGET rax, "compat"
    mov [L(16)], rax
    JGET [L(16)], "supportsMidConvoEffort"
    mov rdi, rax
    xor esi, esi
    call json_bool
    mov [L(80)], rax
    mov qword [L(72)], 0
    JGET [L(8)], "input"
    mov rdi, rax
    call json_first
    mov r12, rax
.input:
    test r12, r12
    jz .inputs
    PEQ r12, "image"
    jz .input_next
    mov qword [L(72)], 1
.input_next:
    mov r12, [r12 + JN.next]
    jmp .input
.inputs:
    call new_arr
    mov [L(24)], rax
    call new_arr
    mov [L(32)], rax
    call new_arr
    mov [L(40)], rax
    mov rdi, r14
    call json_first
    mov [L(48)], rax
    mov qword [L(56)], 0
    mov qword [L(64)], 1
.message:
    mov r12, [L(48)]
    test r12, r12
    jz .history_done
    JGET r12, "role"
    mov r13, rax
    JGET r12, "content"
    mov r14, rax
    PEQ r13, "user"
    jz .blocks
    mov rdi, r14
    call json_type
    cmp eax, JT_STR
    jne .blocks
    mov rdi, r14
    call blank
    test eax, eax
    jnz .advance
    mov rdi, rbx
    mov rsi, r14
    call json_clone
    mov r14, rax
    LSTR rdi, rsi, "user"
    mov rdx, r14
    call role_message
    PUSHN [L(32)], rax
    jmp .advance
.blocks:
    call new_arr
    mov [L(88)], rax
    PEQ r13, "system"
    jz .assistant
    mov rdi, r14
    mov rsi, [L(88)]
    xor edx, edx
    call content_blocks
    test rax, rax
    js .out
    cmp qword [L(64)], 0
    je .later
    JGET r12, "_systemUpdate"
    mov rdi, rax
    xor esi, esi
    call json_bool
    test eax, eax
    jnz .later
    mov rax, [L(88)]
    mov r12, [rax + JN.ptr]
.system:
    test r12, r12
    jz .advance
    mov r13, [r12 + JN.next]
    mov qword [r12 + JN.next], 0
    PUSHN [L(24)], r12
    mov r12, r13
    jmp .system
.later:
    mov rax, [L(88)]
    cmp qword [rax + JN.len], 0
    je .advance
    LSTR rdi, rsi, "system"
    mov rdx, [L(88)]
    call role_message
    PUSHN [L(40)], rax
    jmp .advance
.assistant:
    PEQ r13, "assistant"
    jz .user
    mov rdi, [L(40)]
    mov rsi, [L(32)]
    call flush
    ; written by this model?
    mov qword [L(120)], 0
    JGET r12, "_sourceBlocks"
    mov [L(128)], rax
    JGET rax, "api"
    mov r14, rax
    JGET [L(8)], "api"
    mov rdi, rax
    mov rsi, r14
    call pu_eq
    test eax, eax
    jz .same
    JGET [L(128)], "provider"
    mov rdi, rax
    mov rsi, [r15 + PS.provider + STR.ptr]
    mov rdx, [r15 + PS.provider + STR.len]
    call json_is
    test eax, eax
    jz .same
    JGET [L(128)], "model"
    mov rdi, rax
    mov rsi, [r15 + PS.model_id + STR.ptr]
    mov rdx, [r15 + PS.model_id + STR.len]
    call json_is
    mov [L(120)], rax
.same:
    JGET [L(16)], "allowEmptySignature"
    mov rdi, rax
    xor esi, esi
    call json_bool
    mov rcx, rax
    mov rdi, r12
    mov rsi, [L(88)]
    mov rdx, [L(120)]
    call assistant_blocks
    test rax, rax
    js .out
    ; the effort that turn was made with
    cmp qword [L(80)], 0
    je .push
    mov rax, [L(88)]
    cmp qword [rax + JN.len], 0
    je .push
    JGET [L(128)], "api"
    mov r14, rax
    JGET [L(8)], "api"
    mov rdi, rax
    mov rsi, r14
    call pu_eq
    test eax, eax
    jz .push
    JGET [L(128)], "provider"
    mov r14, rax
    JGET [L(8)], "provider"
    mov rdi, rax
    mov rsi, r14
    call pu_eq
    test eax, eax
    jz .push
    JSTR [L(128)], "providerThinkingLevel"
    mov [L(136)], rax
    mov [L(144)], rdx
    test rax, rax
    jz .push
    STREQ [L(136)], [L(144)], "low"
    jnz .turn
    STREQ [L(136)], [L(144)], "medium"
    jnz .turn
    STREQ [L(136)], [L(144)], "high"
    jnz .turn
    STREQ [L(136)], [L(144)], "xhigh"
    jnz .turn
    STREQ [L(136)], [L(144)], "max"
    jz .push
.turn:
    mov rdi, [L(136)]
    mov rsi, [L(144)]
    call managed_message
    PUSHN [L(32)], rax
    jmp .push
.user:
    xor r14d, r14d                  ; a tool result
    PEQ r13, "tool"
    jz .not_tool
    mov r14d, 1
    jmp .filter
.not_tool:
    PEQ r13, "user"
    jz .advance
.filter:
    JGET r12, "content"
    mov rdi, rbx
    mov rsi, rax
    mov rdx, [L(72)]
    mov rcx, [r15 + PS.blocked]
    mov r8, r14
    call pw_images
    test r14d, r14d
    jz .user_blocks
    mov rdi, rax
    call result_content
    test rax, rax
    js .out
    mov r14, rax
    call new_obj
    mov r13, rax
    JSETL rbx, r13, "type", "tool_result"
    JGET r12, "tool_call_id"
    JSETC rbx, r13, "tool_use_id", rax
    JSETN rbx, r13, "content", r14
    JGET r12, "is_error"
    mov rdi, rax
    xor esi, esi
    call json_bool
    mov r14, rax
    JSETB rbx, r13, "is_error", r14
    ; results that follow each other share one message
    cmp qword [L(56)], 0
    je .first_result
    mov rdi, [L(32)]
    call last
    test rax, rax
    jz .first_result
    JGET rax, "content"
    PUSHN rax, r13
    jmp .advance
.first_result:
    PUSHN [L(88)], r13
    LSTR rdi, rsi, "user"
    mov rdx, [L(88)]
    call role_message
    PUSHN [L(32)], rax
    jmp .advance
.user_blocks:
    mov rdi, rax
    mov rsi, [L(88)]
    mov edx, 1
    call content_blocks
    test rax, rax
    js .out
.push:
    mov rax, [L(88)]
    cmp qword [rax + JN.len], 0
    je .advance
    mov r12, [L(48)]
    JSTR r12, "role"
    mov r13, rax
    mov r14, rdx
    STREQ r13, r14, "tool"
    jz .emit
    LSTR r13, r14, "user"
.emit:
    mov rdi, r13
    mov rsi, r14
    mov rdx, [L(88)]
    call role_message
    PUSHN [L(32)], rax
.advance:
    mov r12, [L(48)]
    JGET r12, "role"
    PEQ rax, "tool"
    setnz al
    movzx eax, al
    mov [L(56)], rax
    mov qword [L(64)], 0
    mov r12, [r12 + JN.next]
    mov [L(48)], r12
    jmp .message
.history_done:
    mov rdi, [L(40)]
    mov rsi, [L(32)]
    call flush
    ; cache markers
    mov qword [L(104)], 0
    cmp qword [r15 + PS.retention], CR_NONE
    je .managed
    call new_obj
    mov [L(104)], rax
    JSETL rbx, [L(104)], "type", "ephemeral"
    cmp qword [r15 + PS.retention], CR_LONG
    jne .mark
    JGET [L(16)], "supportsLongCacheRetention"
    mov rdi, rax
    mov esi, 1
    call json_bool
    test eax, eax
    jz .mark
    JSETL rbx, [L(104)], "ttl", "1h"
.mark:
    mov rdi, [L(24)]
    call last
    test rax, rax
    jz .mark_message
    mov r12, rax
    JSETC rbx, r12, "cache_control", [L(104)]
.mark_message:
    mov rdi, [L(32)]
    call last
    test rax, rax
    jz .managed
    mov r12, rax
    JGET r12, "role"
    mov r13, rax
    PEQ r13, "user"
    jnz .marking
    PEQ r13, "system"
    jz .managed
.marking:
    JGET r12, "content"
    mov r13, rax
    mov rdi, rax
    call json_str
    test rax, rax
    jz .last_block
    call new_obj
    mov r14, rax
    JSETL rbx, r14, "type", "text"
    JSETC rbx, r14, "text", r13
    JSETC rbx, r14, "cache_control", [L(104)]
    call new_arr
    mov r13, rax
    PUSHN r13, r14
    JSETN rbx, r12, "content", r13
    jmp .managed
.last_block:
    mov rdi, r13
    call last
    test rax, rax
    jz .managed
    mov r12, rax
    JSETC rbx, r12, "cache_control", [L(104)]
.managed:
    cmp qword [L(80)], 0
    je .body
    call effort
    mov rdi, rax
    mov rsi, rdx
    call managed_message
    PUSHN [L(32)], rax
.body:
    call new_obj
    mov r12, rax
    mov [L(112)], rax
    JSETD rbx, r12, "model", [r15 + PS.model_id + STR.ptr], [r15 + PS.model_id + STR.len]
    JSETN rbx, r12, "messages", [L(32)]
    JSETI rbx, r12, "max_tokens", [r15 + PS.limit]
    JSETB rbx, r12, "stream", 1
    cmp qword [r15 + PS.tier + STR.len], 0
    je .with_system
    mov rax, [r15 + PS.tier + STR.ptr]
    mov [L(136)], rax
    mov rax, [r15 + PS.tier + STR.len]
    mov [L(144)], rax
    STREQ [L(136)], [L(144)], "fast"
    jnz .fast
    STREQ [L(136)], [L(144)], "ultrafast"
    jnz .fast
    STREQ [L(136)], [L(144)], "priority"
    jz .with_system
.fast:
    JSETL rbx, r12, "speed", "fast"
.with_system:
    mov rax, [L(24)]
    cmp qword [rax + JN.len], 0
    je .with_tools
    JSETN rbx, r12, "system", [L(24)]
.with_tools:
    call tools
    test rax, rax
    js .out
    mov r13, rax
    cmp qword [rax + JN.len], 0
    je .thinking
    cmp qword [L(104)], 0
    je .set_tools
    JGET [L(16)], "supportsCacheControlOnTools"
    mov rdi, rax
    mov esi, 1
    call json_bool
    test eax, eax
    jz .set_tools
    mov rdi, r13
    call last
    mov r14, rax
    JSETC rbx, r14, "cache_control", [L(104)]
.set_tools:
    JSETN rbx, r12, "tools", r13
.thinking:
    cmp qword [L(80)], 0
    je .unmanaged
    mov edi, 1
    call adaptive
    JSETN rbx, r12, "thinking", rax
    LSTR rdi, rsi, "high"
    call with_effort
    JSETN rbx, r12, "output_config", rax
    jmp .temperature
.unmanaged:
    JGET [L(8)], "reasoning"
    mov rdi, rax
    xor esi, esi
    call json_bool
    test eax, eax
    jz .temperature
    mov rax, [r15 + PS.think + STR.ptr]
    mov [L(136)], rax
    mov rax, [r15 + PS.think + STR.len]
    mov [L(144)], rax
    STREQ [L(136)], [L(144)], "off"
    jnz .off
    JGET [L(16)], "forceAdaptiveThinking"
    mov rdi, rax
    xor esi, esi
    call json_bool
    test eax, eax
    jz .budget
    xor edi, edi
    call adaptive
    JSETN rbx, r12, "thinking", rax
    call effort
    mov rdi, rax
    mov rsi, rdx
    call with_effort
    JSETN rbx, r12, "output_config", rax
    jmp .temperature
.budget:
    STREQ [L(136)], [L(144)], "xhigh"
    jnz .as_high
    STREQ [L(136)], [L(144)], "max"
    jz .amount
.as_high:
    LSTR rax, rdx, "high"
    mov [L(136)], rax
    mov [L(144)], rdx
.amount:
    mov r14d, 1024
    STREQ [L(136)], [L(144)], "minimal"
    jnz .default
    mov r14d, 2048
    STREQ [L(136)], [L(144)], "low"
    jnz .default
    mov r14d, 8192
    STREQ [L(136)], [L(144)], "medium"
    jnz .default
    mov r14d, 16384
.default:
    mov rdi, [r15 + PS.budgets]
    mov rsi, [L(136)]
    mov rdx, [L(144)]
    call json_get
    mov rdi, rax
    call pu_u64
    test edx, edx
    cmovnz r14, rax
    mov rax, [r15 + PS.limit]
    sub rax, 1024
    jae .room
    xor eax, eax
.room:
    cmp r14, rax
    cmova r14, rax
    mov eax, 1024
    test r14, r14
    cmovz r14, rax
    call new_obj
    mov r13, rax
    JSETL rbx, r13, "type", "enabled"
    JSETI rbx, r13, "budget_tokens", r14
    JSETL rbx, r13, "display", "summarized"
    JSETN rbx, r12, "thinking", r13
    jmp .temperature
.off:
    JGET [L(8)], "thinkingLevelMap"
    JGET rax, "off"
    test rax, rax
    jz .disabled
    cmp byte [rax + JN.type], JT_NULL
    je .temperature
.disabled:
    call new_obj
    mov r13, rax
    JSETL rbx, r13, "type", "disabled"
    JSETN rbx, r12, "thinking", r13
.temperature:
    cmp qword [L(80)], 0
    jne .choice
    JGET [L(16)], "supportsTemperature"
    mov rdi, rax
    mov esi, 1
    call json_bool
    test eax, eax
    jz .choice
    JGET r12, "thinking"
    JGET rax, "type"
    mov r13, rax
    PEQ r13, "enabled"
    jnz .choice
    PEQ r13, "adaptive"
    jnz .choice
    JGET [L(8)], "samplingParams"
    JGET rax, "temperature"
    mov r13, rax
    mov rdi, rax
    call json_type
    cmp eax, JT_NUM
    jne .choice
    JSETC rbx, r12, "temperature", r13
.choice:
    mov r13, [r15 + PS.choice]
    test r13, r13
    jz .fallbacks
    movzx eax, byte [r13 + JN.type]
    cmp eax, JT_OBJ
    je .choose
    cmp eax, JT_STR
    jne .fallbacks
    cmp qword [r13 + JN.len], 0
    je .fallbacks
    call new_obj
    mov r14, rax
    JSETC rbx, r14, "type", r13
    JSETN rbx, r12, "tool_choice", r14
    jmp .fallbacks
.choose:
    JSETC rbx, r12, "tool_choice", r13
.fallbacks:
    call new_arr
    mov r13, rax
    JGET [L(16)], "allowedFallbackModels"
    mov rdi, rax
    call json_first
    mov r14, rax
.fallback:
    test r14, r14
    jz .fallbacks_done
    call new_obj
    mov [L(88)], rax
    JGET r14, "model"
    JSETC rbx, [L(88)], "model", rax
    PUSHN r13, [L(88)]
    mov r14, [r14 + JN.next]
    jmp .fallback
.fallbacks_done:
    cmp qword [r13 + JN.len], 0
    je .betas
    JSETN rbx, r12, "fallbacks", r13
.betas:
    mov rdi, r15
    mov rsi, r12
    mov rdx, [L(0)]
    call betas
    mov rax, r12
.out:
    LEAVE

; beta: append a beta name to an array.  rbx = ARENA*, rdi = array, rsi, rdx = text
PRIV beta
    ENTER
    mov r12, rdi
    mov rdi, rbx
    call pu_text
    PUSHN r12, rax
    LEAVE
%macro BETA 1
    mov rdi, r13
    LSTR rsi, rdx, %1
    call beta
%endmacro

; betas: body.betas = the anthropic-beta values.  in rdi = PS*, rsi = body, rdx = headers
PRIV betas
    ENTER 64
    mov r15, rdi
    mov r12, rsi
    lea rbx, [r15 + PS.priv]
    mov [L(0)], rdx
    call new_arr
    mov r13, rax
    ; a configured header wins
    mov qword [L(8)], 0
    mov rdi, [L(0)]
    call json_first
    mov r14, rax
.header:
    test r14, r14
    jz .headers_done
    mov rdi, [r14 + JN.key]
    mov rsi, [r14 + JN.klen]
    LSTR rdx, rcx, "anthropic-beta"
    call str_eq_ci
    test eax, eax
    jz .header_next
    mov [L(8)], r14
.header_next:
    mov r14, [r14 + JN.next]
    jmp .header
.headers_done:
    cmp qword [L(8)], 0
    je .computed
    mov rdi, [L(8)]
    call json_str
    mov [L(16)], rax
    mov [L(24)], rdx
    test rax, rax
    jz .set
.split:
    mov rdi, [L(16)]
    mov rsi, [L(24)]
    mov dl, ','
    call str_find_byte
    mov r14, rax
    test rax, rax
    jns .piece
    mov r14, [L(24)]
.piece:
    mov rdi, [L(16)]
    mov rsi, r14
    call str_trim
    mov [L(32)], rax
    mov [L(40)], rdx
    test rdx, rdx
    jz .split_next
    mov rdi, r13
    call json_first
    mov [L(48)], rax
.seen:
    mov rdi, [L(48)]
    test rdi, rdi
    jz .unseen
    mov rsi, [L(32)]
    mov rdx, [L(40)]
    call json_is
    test eax, eax
    jnz .split_next
    mov rax, [L(48)]
    mov rax, [rax + JN.next]
    mov [L(48)], rax
    jmp .seen
.unseen:
    mov rdi, r13
    mov rsi, [L(32)]
    mov rdx, [L(40)]
    call beta
.split_next:
    cmp r14, [L(24)]
    jae .set
    add [L(16)], r14
    inc qword [L(16)]
    sub [L(24)], r14
    dec qword [L(24)]
    jmp .split
.computed:
    JGET [r15 + PS.model], "compat"
    mov [L(16)], rax
    JGET r12, "tools"
    mov rdi, rax
    call json_len
    test rax, rax
    jz .interleaved
    JGET [L(16)], "supportsEagerToolInputStreaming"
    mov rdi, rax
    mov esi, 1
    call json_bool
    test eax, eax
    jnz .interleaved
    BETA "fine-grained-tool-streaming-2025-05-14"
.interleaved:
    JGET r12, "thinking"
    JGET rax, "type"
    PEQ rax, "enabled"
    jz .fallbacks
    BETA "interleaved-thinking-2025-05-14"
.fallbacks:
    JGET r12, "fallbacks"
    test rax, rax
    jz .managed
    BETA "server-side-fallback-2026-07-01"
.managed:
    JGET [L(16)], "supportsMidConvoEffort"
    mov rdi, rax
    xor esi, esi
    call json_bool
    test eax, eax
    jz .speed
    BETA "mid-conversation-output-config-2026-07-01"
    BETA "thinking-binding-controls-2026-08-01"
.speed:
    JGET r12, "speed"
    PEQ rax, "fast"
    jz .set
    BETA "fast-mode-2026-02-01"
.set:
    cmp qword [r13 + JN.len], 0
    je .out
    JSETN rbx, r12, "betas", r13
.out:
    LEAVE

; ---- the reply ----

; raw_usage: the usage object as received (kept in PS.details).  rbx = PS*   out rax
PRIV raw_usage
    sub rsp, 8
    mov rax, [rbx + PS.details]
    test rax, rax
    jz .new
    cmp byte [rax + JN.type], JT_OBJ
    je .out
.new:
    lea rdi, [rbx + PS.priv]
    call json_new_obj
    mov [rbx + PS.details], rax
.out:
    add rsp, 8
    ret

; count: out rax = the unsigned value of object[key], 0 otherwise
PRIV count
    sub rsp, 8
    call json_get
    mov rdi, rax
    call pu_u64
    add rsp, 8
    ret
%macro COUNT 2
    mov rdi, %1
    LSTR rsi, rdx, %2
    call count
%endmacro

; pn_usage: compute PS.usage from what was received.  in rdi = PS*
FUNC pn_usage
    ENTER 80
    mov rbx, rdi
    lea r15, [rbx + PS.priv]
    call raw_usage
    mov r12, rax
    COUNT r12, "cache_read_input_tokens"
    mov [L(0)], rax
    COUNT r12, "cache_creation_input_tokens"
    mov [L(8)], rax
    COUNT r12, "input_tokens"
    mov [L(16)], rax
    COUNT r12, "output_tokens"
    mov [L(24)], rax
    mov rax, [L(0)]
    add rax, [L(8)]
    add rax, [L(16)]
    add rax, [L(24)]
    mov [L(32)], rax
    mov rdi, r15
    call json_new_obj
    mov r14, rax
    JSETI r15, r14, "input", [L(16)]
    JSETI r15, r14, "output", [L(24)]
    JSETI r15, r14, "cacheRead", [L(0)]
    JSETI r15, r14, "cacheWrite", [L(8)]
    JSETI r15, r14, "totalTokens", [L(32)]
    JGET r12, "cache_creation"
    JGET rax, "ephemeral_1h_input_tokens"
    mov rdi, rax
    call pu_u64
    test edx, edx
    jnz .hour
    xor eax, eax
    test qword [rbx + PS.flags], PF_SAW_START
    jz .reasoning
.hour:
    mov [L(40)], rax
    JSETI r15, r14, "cacheWrite1h", [L(40)]
.reasoning:
    JGET r12, "output_tokens_details"
    JGET rax, "thinking_tokens"
    mov rdi, rax
    call pu_u64
    test edx, edx
    jz .rates
    mov [L(40)], rax
    JSETI r15, r14, "reasoning", [L(40)]
.rates:
    JGET [rbx + PS.model], "cost"
    mov r12, rax
    ; a fallback model has its own prices
    mov rdi, [rbx + PS.resp_model]
    call json_str
    test rax, rax
    jz .price
    mov rdi, [rbx + PS.resp_model]
    mov rsi, [rbx + PS.model_id + STR.ptr]
    mov rdx, [rbx + PS.model_id + STR.len]
    call json_is
    test eax, eax
    jnz .price
    JGET [rbx + PS.model], "compat"
    JGET rax, "allowedFallbackModels"
    mov rdi, rax
    call json_first
    mov r13, rax
.model:
    test r13, r13
    jz .price
    JGET r13, "provider"
    mov rdi, rax
    mov rsi, [rbx + PS.provider + STR.ptr]
    mov rdx, [rbx + PS.provider + STR.len]
    call json_is
    test eax, eax
    jz .model_next
    JGET r13, "model"
    mov rdi, rax
    mov rsi, [rbx + PS.resp_model]
    call pu_eq
    test eax, eax
    jz .model_next
    JGET r13, "cost"
    mov r12, rax
    jmp .price
.model_next:
    mov r13, [r13 + JN.next]
    jmp .model
.price:
    mov rdi, r15
    mov rsi, r14
    mov rdx, r12
    call pu_price
    mov [rbx + PS.usage], r14
    LEAVE

; open_block: the open block of an index.  in rbx = PS*, rsi = index    out rax or 0
PRIV open_block
    mov rax, [rbx + PS.blocks]
.next:
    test rax, rax
    jz .out
    cmp [rax + BLK.slot], rsi
    jne .step
    test qword [rax + BLK.flags], BF_OPEN
    jnz .out
.step:
    mov rax, [rax + BLK.next]
    jmp .next
.out:
    ret

; member_text: append object[key] (a string) to a BUF.  in rdi = BUF*, rsi = node
PRIV member_text
    ENTER
    mov rbx, rdi
    mov rdi, rsi
    call json_str
    test rax, rax
    jz .out
    mov rdi, rbx
    mov rsi, rax
    call buf_append
.out:
    LEAVE

; copy_str: keep a node's text in the priv arena.  in rbx = PS*, rdi = node, rsi = STR*
PRIV copy_str
    ENTER
    mov r12, rsi
    call json_str
    test rax, rax
    jz .out
    lea rdi, [rbx + PS.priv]
    mov rsi, rax
    call arena_dup
    mov [r12 + STR.ptr], rax
    mov [r12 + STR.len], rdx
.out:
    LEAVE

; block_start: rbx = PS*, rsi = packet, rdx = index
PRIV block_start
    ENTER 32
    mov r12, rsi
    mov r13, rdx
    JGET r12, "content_block"
    mov r14, rax
    TYPE_IS r14, "fallback"
    jz .kind
    cmp qword [rbx + PS.nblocks], 0
    je .ignore
    ERRF "Anthropic performed an unsupported mid-output model fallback"
    LEAVE
.kind:
    cmp r13, -1
    je .ignore
    mov r15d, BK_TEXT
    TYPE_IS r14, "text"
    jnz .new
    mov r15d, BK_THINKING
    TYPE_IS r14, "thinking"
    jnz .new
    TYPE_IS r14, "redacted_thinking"
    jnz .new
    mov r15d, BK_TOOL
    TYPE_IS r14, "tool_use"
    jnz .new
    jmp .ignore
.new:
    mov rax, [rbx + PS.blocks]
.unmap:
    test rax, rax
    jz .unmapped
    cmp [rax + BLK.slot], r13
    jne .unmap_next
    mov qword [rax + BLK.slot], -1
.unmap_next:
    mov rax, [rax + BLK.next]
    jmp .unmap
.unmapped:
    mov rdi, rbx
    mov rsi, r15
    call ps_block
    mov [L(0)], rax
    mov [rax + BLK.slot], r13
    cmp r15d, BK_TOOL
    je .tool
    cmp r15d, BK_THINKING
    je .thinking
    JGET r14, "text"
    mov r12, rax
    mov rax, [L(0)]
    lea rdi, [rax + BLK.buf]
    mov rsi, r12
    call member_text
    LSTR rsi, rdx, "text_start"
    jmp .started
.thinking:
    mov rax, [L(0)]
    or qword [rax + BLK.flags], BF_SIG
    TYPE_IS r14, "redacted_thinking"
    jz .plain_thinking
    mov rax, [L(0)]
    or qword [rax + BLK.flags], BF_REDACTED
    lea rdi, [rax + BLK.buf]
    LSTR rsi, rdx, "[Reasoning redacted]"
    call buf_append
    JGET r14, "data"
    mov r12, rax
    mov rax, [L(0)]
    lea rdi, [rax + BLK.sig]
    mov rsi, r12
    call member_text
    jmp .thinking_started
.plain_thinking:
    JGET r14, "thinking"
    mov r12, rax
    mov rax, [L(0)]
    lea rdi, [rax + BLK.buf]
    mov rsi, r12
    call member_text
    JGET r14, "signature"
    mov r12, rax
    mov rax, [L(0)]
    lea rdi, [rax + BLK.sig]
    mov rsi, r12
    call member_text
.thinking_started:
    LSTR rsi, rdx, "thinking_start"
.started:
    mov rax, [L(0)]
    mov rcx, [rax + BLK.index]
    mov rdi, rbx
    call ps_event
    mov rdi, rbx
    mov rsi, rax
    call ps_emit
    jmp .ignore
.tool:
    JGET r14, "id"
    mov rdi, rax
    mov rax, [L(0)]
    lea rsi, [rax + BLK.id]
    call copy_str
    JGET r14, "name"
    mov rdi, rax
    mov rax, [L(0)]
    lea rsi, [rax + BLK.name]
    call copy_str
    JGET r14, "input"
    test rax, rax
    jz .no_input
    cmp byte [rax + JN.type], JT_NULL
    je .no_input
    lea rdi, [rbx + PS.priv]
    mov rsi, rax
    call json_clone
    mov rcx, [L(0)]
    mov [rcx + BLK.extra], rax
.no_input:
    mov rdi, rbx
    mov rsi, [L(0)]
    call ps_tool_start
.ignore:
    xor eax, eax
    LEAVE

; finish_arguments: note arguments that break off.  rbx = PS*, rdi = tool BLK*
PRIV finish_arguments
    ENTER
    test qword [rdi + BLK.flags], BF_STARTED
    jz .out
    mov r12, rdi
    lea rdi, [rbx + PS.pkt]
    mov rsi, [r12 + BLK.buf + BUF.ptr]
    mov rdx, [r12 + BLK.buf + BUF.len]
    call pu_cut_off
    test eax, eax
    jz .out
    or qword [rbx + PS.flags], PF_CUTOFF
.out:
    LEAVE

; block_delta: rbx = PS*, rsi = packet, rdx = BLK*
PRIV block_delta
    ENTER 32
    mov r12, rsi
    mov r13, rdx
    JGET r12, "delta"
    mov r14, rax
    cmp qword [r13 + BLK.kind], BK_THINKING
    jne .text
    TYPE_IS r14, "signature_delta"
    jz .thinking
    JGET r14, "signature"
    lea rdi, [r13 + BLK.sig]
    mov rsi, rax
    call member_text
    jmp .out
.thinking:
    TYPE_IS r14, "thinking_delta"
    jz .out
    LSTR r15, rax, "thinking"
    mov [L(0)], rax
    LSTR rax, rdx, "thinking_delta"
    jmp .append
.text:
    cmp qword [r13 + BLK.kind], BK_TEXT
    jne .tool
    TYPE_IS r14, "text_delta"
    jz .out
    LSTR r15, rax, "text"
    mov [L(0)], rax
    LSTR rax, rdx, "text_delta"
    jmp .append
.tool:
    TYPE_IS r14, "input_json_delta"
    jz .out
    or qword [r13 + BLK.flags], BF_STARTED
    LSTR r15, rax, "partial_json"
    mov [L(0)], rax
    LSTR rax, rdx, "toolcall_delta"
.append:
    mov [L(8)], rax                 ; event type
    mov [L(16)], rdx
    mov rdi, r14
    mov rsi, r15
    mov rdx, [L(0)]
    call json_get_str
    test rax, rax
    jnz .have
    LSTR rax, rdx, ""
.have:
    mov r14, rax
    mov r15, rdx
    lea rdi, [r13 + BLK.buf]
    mov rsi, rax
    call ps_join
    mov rdi, rbx
    mov rsi, [L(8)]
    mov rdx, [L(16)]
    mov rcx, [r13 + BLK.index]
    mov r8, r14
    mov r9, r15
    call ps_delta
.out:
    LEAVE

; stop_delta: rbx = PS*, rsi = delta   out rax = 0 / -E_MSG
PRIV stop_delta
    ENTER BUF_size
    mov r12, rsi
    JGET r12, "stop_reason"
    mov rdi, rax
    call pu_nonempty
    mov r13, rax
    mov r14, rdx
    test rax, rax
    jz .out
    mov qword [rbx + PS.raw + BUF.len], 0
    lea rdi, [rbx + PS.raw]
    mov rsi, r13
    mov rdx, r14
    call buf_append
    mov r15d, ST_STOP
    STREQ r13, r14, "end_turn"
    jnz .set
    STREQ r13, r14, "pause_turn"
    jnz .set
    STREQ r13, r14, "stop_sequence"
    jnz .set
    mov r15d, ST_LENGTH
    STREQ r13, r14, "max_tokens"
    jnz .set
    mov r15d, ST_TOOLUSE
    STREQ r13, r14, "tool_use"
    jnz .set
    mov r15d, ST_ERROR
    STREQ r13, r14, "refusal"
    jnz .refusal
    STREQ r13, r14, "sensitive"
    jnz .sensitive
    mov qword [rbx + PS.stop], ST_ERROR
    mov qword [rbx + PS.amsg_err + BUF.len], 0
    lea rdi, [rbx + PS.amsg_err]
    BFMT rdi, "Unhandled stop reason: %s", r13, r14
    ERRF "Unhandled stop reason: %s", r13, r14
    LEAVE
.refusal:
    JGET r12, "stop_details"
    JGET rax, "explanation"
    mov rdi, rax
    call pu_nonempty
    test rax, rax
    jnz .message
    LSTR rax, rdx, "The model refused to complete the request"
    jmp .message
.sensitive:
    LSTR rax, rdx, "Provider stopped with: sensitive"
.message:
    mov r13, rax
    mov r14, rdx
    mov qword [rbx + PS.amsg_err + BUF.len], 0
    lea rdi, [rbx + PS.amsg_err]
    mov rsi, r13
    mov rdx, r14
    call buf_append
.set:
    mov [rbx + PS.stop], r15
.out:
    xor eax, eax
    LEAVE

; merge_count: usage[key] = incoming[key] when that is a count.  in rbx = PS*,
; rdi = target object, rsi = incoming object, rdx, rcx = key
PRIV merge_count
    ENTER
    mov r12, rdi
    mov r13, rdx
    mov r14, rcx
    mov rdi, rsi
    mov rsi, rdx
    mov rdx, rcx
    call json_get
    mov rdi, rax
    call pu_u64
    test edx, edx
    jz .out
    mov r15, rax
    lea rdi, [rbx + PS.priv]
    mov rsi, r12
    mov rdx, r13
    mov rcx, r14
    mov r8, r15
    call json_set_i64
.out:
    LEAVE
%macro MERGE 3                      ; target, incoming, "key"
    mov rdi, %1
    mov rsi, %2
    LSTR rdx, rcx, %3
    call merge_count
%endmacro

; merge_group: usage.group.field.  rbx = PS*, rdi = incoming, rsi, rdx = group,
; rcx, r8 = field
PRIV merge_group
    ENTER 64
    mov [L(0)], rsi
    mov [L(8)], rdx
    mov [L(16)], rcx
    mov [L(24)], r8
    call json_get
    mov rdi, rax
    mov rsi, [L(16)]
    mov rdx, [L(24)]
    call json_get
    mov rdi, rax
    call pu_u64
    test edx, edx
    jz .out
    mov [L(32)], rax
    call raw_usage
    mov r12, rax
    mov rdi, rax
    mov rsi, [L(0)]
    mov rdx, [L(8)]
    call json_get
    test rax, rax
    jz .new
    cmp byte [rax + JN.type], JT_OBJ
    je .set
.new:
    lea rdi, [rbx + PS.priv]
    call json_new_obj
    mov r13, rax
    lea rdi, [rbx + PS.priv]
    mov rsi, r12
    mov rdx, [L(0)]
    mov rcx, [L(8)]
    mov r8, r13
    call json_set
    mov rax, r13
.set:
    lea rdi, [rbx + PS.priv]
    mov rsi, rax
    mov rdx, [L(16)]
    mov rcx, [L(24)]
    mov r8, [L(32)]
    call json_set_i64
.out:
    LEAVE

; message_start: rbx = PS*, rsi = packet
PRIV message_start
    ENTER 32
    mov r12, rsi
    or qword [rbx + PS.flags], PF_SAW_START
    lea r15, [rbx + PS.priv]
    JGET r12, "message"
    mov r13, rax
    JGET r13, "input_transformations"
    mov rdi, r15
    mov rsi, rax
    call json_clone
    mov [rbx + PS.transforms], rax
    JGET r13, "id"
    mov rdi, r15
    mov rsi, rax
    call json_clone
    mov [rbx + PS.resp_id], rax
    JGET r13, "model"
    mov rdi, r15
    mov rsi, rax
    call json_clone
    mov [rbx + PS.resp_model], rax
    ; thinking tokens counted so far survive
    call raw_usage
    JGET rax, "output_tokens_details"
    JGET rax, "thinking_tokens"
    mov r14, rax
    JGET r13, "usage"
    mov rdi, r15
    mov rsi, rax
    call json_clone
    mov [rbx + PS.details], rax
    call raw_usage
    JGET rax, "output_tokens_details"
    mov r12, rax
    mov rdi, rax
    call json_type
    cmp eax, JT_OBJ
    jne .thinking
    mov rdi, r12
    LSTR rsi, rdx, "thinking_tokens"
    call json_remove
.thinking:
    test r14, r14
    jz .usage
    cmp byte [r14 + JN.type], JT_NULL
    je .usage
    call raw_usage
    mov r13, rax
    JGET rax, "output_tokens_details"
    mov r12, rax
    test rax, rax
    jnz .put
    mov rdi, r15
    call json_new_obj
    mov r12, rax
    JSETN r15, r13, "output_tokens_details", r12
.put:
    JSETN r15, r12, "thinking_tokens", r14
.usage:
    mov rdi, rbx
    call pn_usage
    LEAVE

; pn_event: one server-sent event.  in rdi = PS*, rsi = packet  out eax = 0 / negative
FUNC pn_event
    ENTER 32
    mov rbx, rdi
    mov r12, rsi
    JGET r12, "index"
    mov rdi, rax
    call pu_u64
    test edx, edx
    jnz .index
    mov rax, -1
.index:
    mov r13, rax
    JGET r12, "type"
    mov r14, rax
    PEQ r14, "message_start"
    jz .block_start
    mov rsi, r12
    call message_start
    jmp .ok
.block_start:
    PEQ r14, "content_block_start"
    jz .delta
    mov rsi, r12
    mov rdx, r13
    call block_start
    LEAVE
.delta:
    PEQ r14, "content_block_delta"
    jz .stop
    cmp r13, -1
    je .ok
    mov rsi, r13
    call open_block
    test rax, rax
    jz .ok
    mov rsi, r12
    mov rdx, rax
    call block_delta
    jmp .ok
.stop:
    PEQ r14, "content_block_stop"
    jz .message_delta
    cmp r13, -1
    je .ok
    mov rsi, r13
    call open_block
    test rax, rax
    jz .ok
    mov r15, rax
    cmp qword [rax + BLK.kind], BK_TOOL
    jne .end
    mov rdi, rax
    call finish_arguments
    ; without streamed input the arguments are empty
    mov qword [r15 + BLK.extra], 0
.end:
    mov rdi, rbx
    mov rsi, r15
    call ps_end
    jmp .ok
.message_delta:
    PEQ r14, "message_delta"
    jz .message_stop
    JGET r12, "input_transformations"
    mov r13, rax
    mov rdi, rax
    call json_type
    cmp eax, JT_ARR
    jne .reason
    lea rdi, [rbx + PS.priv]
    mov rsi, r13
    call json_clone
    mov [rbx + PS.transforms], rax
.reason:
    JGET r12, "delta"
    mov rsi, rax
    call stop_delta
    test rax, rax
    js .out
    JGET r12, "usage"
    mov r13, rax
    call raw_usage
    mov r14, rax
    MERGE r14, r13, "input_tokens"
    MERGE r14, r13, "output_tokens"
    MERGE r14, r13, "cache_read_input_tokens"
    MERGE r14, r13, "cache_creation_input_tokens"
    mov rdi, r13
    LSTR rsi, rdx, "cache_creation"
    LSTR rcx, r8, "ephemeral_1h_input_tokens"
    call merge_group
    mov rdi, r13
    LSTR rsi, rdx, "output_tokens_details"
    LSTR rcx, r8, "thinking_tokens"
    call merge_group
    mov rdi, rbx
    call pn_usage
    jmp .ok
.message_stop:
    PEQ r14, "message_stop"
    jz .ok
    or qword [rbx + PS.flags], PF_SAW_STOP
.ok:
    xor eax, eax
.out:
    LEAVE

; pn_close_open: blocks still open keep the arguments streamed so far.  in rdi = PS*
FUNC pn_close_open
    ENTER
    mov rbx, rdi
    mov r12, [rbx + PS.blocks]
.next:
    test r12, r12
    jz .out
    cmp qword [r12 + BLK.kind], BK_TOOL
    jne .step
    test qword [r12 + BLK.flags], BF_OPEN
    jz .step
    mov rdi, r12
    call finish_arguments
.step:
    mov r12, [r12 + BLK.next]
    jmp .next
.out:
    LEAVE

; pn_finish: in rdi = PS*     out rax = 0, or -E_MSG
FUNC pn_finish
    ENTER 64
    mov rbx, rdi
    test qword [rbx + PS.flags], PF_SAW_START
    jz .finish
    test qword [rbx + PS.flags], PF_SAW_STOP
    jnz .finish
    ERRF "Anthropic stream ended before message_stop"
    LEAVE
.finish:
    mov rdi, rbx
    call pn_close_open
    mov rax, [rbx + PS.stop]
    cmp rax, ST_PENDING
    je .pending
    cmp rax, ST_ERROR
    je .error
    LSTR r12, r13, "stop"
    cmp rax, ST_STOP
    je .success
    LSTR r12, r13, "length"
    cmp rax, ST_LENGTH
    je .success
    LSTR r12, r13, "tool_calls"
.success:
    mov [rbx + PS.success + STR.ptr], r12
    mov [rbx + PS.success + STR.len], r13
    mov r12, [rbx + PS.transforms]
    mov rdi, r12
    call json_type
    cmp eax, JT_ARR
    jne .good
    cmp qword [r12 + JN.len], 0
    je .good
    ; diagnostics: what the server changed in our input
    lea r15, [rbx + PS.priv]
    mov rdi, r15
    call json_new_arr
    mov r14, rax
    mov r13, [r12 + JN.ptr]
.change:
    test r13, r13
    jz .changes
    mov rdi, r15
    call json_new_obj
    mov [L(0)], rax
    lea r12, [change_keys]
.key:
    cmp byte [r12], 0
    je .pushed
    mov rdi, r12
    call str_len
    mov [L(8)], rax
    mov rdi, r13
    mov rsi, r12
    mov rdx, rax
    call json_get
    test rax, rax
    jz .key_next
    cmp byte [rax + JN.type], JT_NULL
    je .key_next
    mov rdi, r15
    mov rsi, rax
    call json_clone
    mov r8, rax
    mov rdi, r15
    mov rsi, [L(0)]
    mov rdx, r12
    mov rcx, [L(8)]
    call json_set
.key_next:
    add r12, [L(8)]
    inc r12
    jmp .key
.pushed:
    PUSHN r14, [L(0)]
    mov r13, [r13 + JN.next]
    jmp .change
.changes:
    mov rdi, r15
    call json_new_obj
    mov r12, rax
    JSETL r15, r12, "type", "anthropic_input_transformations"
    call time_now_ms
    mov [L(0)], rax
    JSETI r15, r12, "timestamp", [L(0)]
    mov rdi, r15
    call json_new_obj
    mov r13, rax
    JSETN r15, r13, "transformations", r14
    JSETN r15, r12, "details", r13
    mov rdi, r15
    call json_new_arr
    mov r13, rax
    PUSHN r13, r12
    mov [rbx + PS.diag], r13
.good:
    xor eax, eax
    LEAVE
.pending:
    ERRF "Anthropic stream ended without a stop reason"
    LEAVE
.error:
    cmp qword [rbx + PS.amsg_err + BUF.len], 0
    je .unknown
    ERRF "%s", qword [rbx + PS.amsg_err + BUF.ptr], qword [rbx + PS.amsg_err + BUF.len]
    LEAVE
.unknown:
    ERRF "An unknown error occurred"
    LEAVE

section .rodata
change_keys: db "type",0,"path",0,"reason",0,0
