; The OpenAI Responses adapter: ../src/responses.rs (replay_input, request, Response).
%include "inc/typo.inc"
%include "src/provider.inc"

section .text

%macro PUSHN 2
    mov rsi, %2
    mov rdi, %1
    call json_push
%endmacro

; new_obj: in rbx = ARENA*    out rax
PRIV new_obj
    sub rsp, 8
    mov rdi, rbx
    call json_new_obj
    add rsp, 8
    ret

; is_type: is node["type"] this text?  in rdi = node, rsi, rdx = text   out eax
PRIV is_type
    ENTER
    mov r12, rsi
    mov r13, rdx
    JGET rdi, "type"
    mov rdi, rax
    mov rsi, r12
    mov rdx, r13
    call json_is
    LEAVE

%macro TYPE_IS 2                    ; node, "text": ZF clear when node.type is it
    mov rdi, %1
    LSTR rsi, rdx, %2
    call is_type
    test eax, eax
%endmacro

; input_parts: chat-style parts as Responses input parts.
; in rbx = ARENA*, rdi = content      out rax = array
PRIV input_parts
    ENTER 16
    mov r12, rdi
    mov rdi, rbx
    call json_new_arr
    mov r13, rax
    mov rdi, r12
    call json_str
    test rax, rax
    jz .parts
    mov r14, rax
    mov r15, rdx
    call new_obj
    mov r12, rax
    JSETL rbx, r12, "type", "input_text"
    JSETD rbx, r12, "text", r14, r15
    PUSHN r13, r12
    jmp .out
.parts:
    mov rdi, r12
    call json_first
    mov r12, rax
.part:
    test r12, r12
    jz .out
    TYPE_IS r12, "text"
    jz .image
    call new_obj
    mov r14, rax
    JSETL rbx, r14, "type", "input_text"
    JGET r12, "text"
    JSETC rbx, r14, "text", rax
    PUSHN r13, r14
    jmp .next
.image:
    TYPE_IS r12, "image_url"
    jz .next
    call new_obj
    mov r14, rax
    JSETL rbx, r14, "type", "input_image"
    JGET r12, "image_url"
    JGET rax, "url"
    JSETC rbx, r14, "image_url", rax
    JSETL rbx, r14, "detail", "auto"
    PUSHN r13, r14
.next:
    mov r12, [r12 + JN.next]
    jmp .part
.out:
    mov rax, r13
    LEAVE

; replay_text: an assistant message item.
; in rbx = ARENA*, rdi = text node, rsi = textSignature ptr or 0, rdx = its length,
;    rcx = message index, r8 = text block index     out rax = node
PRIV replay_text
    ENTER 128
    ; L(0) text, L(8) sig, L(16) len, L(24) index, L(32) n, L(40) parsed, L(48) id node
    ; L(56) id ptr, L(64) id len, L(72) BUF
    mov [L(0)], rdi
    mov [L(8)], rsi
    mov [L(16)], rdx
    mov [L(24)], rcx
    mov [L(32)], r8
    mov qword [L(40)], 0
    lea rdi, [L(72)]
    mov esi, BUF_size
    call mem_zero
    mov rax, [L(8)]
    mov [L(56)], rax
    mov rcx, [L(16)]
    mov [L(64)], rcx
    test rax, rax
    jz .choose
    test rcx, rcx
    jz .choose
    cmp byte [rax], '{'
    jne .choose
    mov rdi, rbx
    mov rsi, rax
    mov rdx, rcx
    call json_parse_copy
    test rax, rax
    js .choose
    mov r12, rax
    JGET r12, "v"
    mov rdi, rax
    call pu_u64
    cmp rax, 1
    jne .choose
    JGET r12, "id"
    mov rdi, rax
    call json_str
    test rax, rax
    jz .choose
    mov [L(40)], r12
    mov [L(56)], rax
    mov [L(64)], rdx
.choose:
    cmp qword [L(56)], 0
    je .generated
    cmp qword [L(64)], 0
    je .generated
    mov rdi, [L(56)]
    mov rsi, [L(64)]
    call pu_u16len
    cmp rax, 64
    jbe .have
    lea rdi, [L(72)]
    LSTR rsi, rdx, "msg_"
    call buf_append
    mov rdi, [L(56)]
    mov rsi, [L(64)]
    lea rdx, [L(72)]
    call pu_hash
    jmp .built
.generated:
    lea rdi, [L(72)]
    BFMT rdi, "msg_pi_%u", qword [L(24)]
    cmp qword [L(32)], 0
    je .built
    lea rdi, [L(72)]
    BFMT rdi, "_%u", qword [L(32)]
.built:
    mov rax, [L(72) + BUF.ptr]
    mov [L(56)], rax
    mov rax, [L(72) + BUF.len]
    mov [L(64)], rax
.have:
    call new_obj
    mov r12, rax
    JSETL rbx, r12, "type", "message"
    JSETL rbx, r12, "role", "assistant"
    JSETL rbx, r12, "status", "completed"
    JSETD rbx, r12, "id", [L(56)], [L(64)]
    call new_obj
    mov r13, rax
    JSETL rbx, r13, "type", "output_text"
    JSETC rbx, r13, "text", [L(0)]
    mov rdi, rbx
    call json_new_arr
    JSETN rbx, r13, "annotations", rax
    mov rdi, rbx
    call json_new_arr
    mov r14, rax
    PUSHN r14, r13
    JSETN rbx, r12, "content", r14
    JGET [L(40)], "phase"
    mov r13, rax
    PEQ r13, "commentary"
    jnz .phase
    PEQ r13, "final_answer"
    jz .free
.phase:
    JSETC rbx, r12, "phase", r13
.free:
    lea rdi, [L(72)]
    call buf_free
    mov rax, r12
    LEAVE

; fallback_blocks: blocks of an assistant message without _sourceBlocks
; in rbx = ARENA*, rdi = message      out rax = array
PRIV fallback_blocks
    ENTER 16
    mov r12, rdi
    mov rdi, rbx
    call json_new_arr
    mov r13, rax
    JGET r12, "content"
    mov rdi, rax
    call pu_nonempty
    test rax, rax
    jz .calls
    mov r14, rax
    mov r15, rdx
    call new_obj
    mov [L(0)], rax
    JSETL rbx, [L(0)], "type", "text"
    JSETD rbx, [L(0)], "text", r14, r15
    PUSHN r13, [L(0)]
.calls:
    JGET r12, "tool_calls"
    mov rdi, rax
    call json_first
    mov r12, rax
.call:
    test r12, r12
    jz .out
    call new_obj
    mov r14, rax
    JSETL rbx, r14, "type", "toolCall"
    JGET r12, "id"
    JSETC rbx, r14, "id", rax
    JGET r12, "function"
    mov r15, rax
    JGET r15, "name"
    JSETC rbx, r14, "name", rax
    JSTR r15, "arguments"
    test rax, rax
    jnz .parse
    LSTR rax, rdx, "{}"
.parse:
    mov rdi, rbx
    mov rsi, rax
    call json_parse_copy
    test rax, rax
    jns .args
    mov rdi, rbx
    call json_new_null
.args:
    JSETN rbx, r14, "arguments", rax
    PUSHN r13, r14
    mov r12, [r12 + JN.next]
    jmp .call
.out:
    mov rax, r13
    LEAVE

; replay_input: in rdi = PS*, rsi = history      out rax = input array
PRIV replay_input
    ENTER 224
    ; L(0) input, L(8) model, L(16) vision, L(24) message, L(32) index, L(40) source
    ; L(48) same, L(56) block, L(64) text index, L(72) message position, L(80) system first
    ; L(88..) work
    mov r15, rdi
    mov r14, rsi
    lea rbx, [r15 + PS.priv]
    mov rax, [r15 + PS.model]
    mov [L(8)], rax
    mov qword [L(16)], 0
    JGET rax, "input"
    mov rdi, rax
    call json_first
    mov r12, rax
.input:
    test r12, r12
    jz .inputs
    PEQ r12, "image"
    jz .input_next
    mov qword [L(16)], 1
.input_next:
    mov r12, [r12 + JN.next]
    jmp .input
.inputs:
    mov rdi, rbx
    call json_new_arr
    mov [L(0)], rax
    mov rdi, r14
    call json_first
    mov [L(24)], rax
    mov qword [L(72)], 0
    mov qword [L(80)], 0
    test rax, rax
    jz .done
    JGET rax, "role"
    PEQ rax, "system"
    jz .message
    mov qword [L(80)], 1
.message:
    mov r12, [L(24)]
    test r12, r12
    jz .done
    mov rax, [L(72)]
    sub rax, [L(80)]
    jae .indexed
    xor eax, eax
.indexed:
    mov [L(32)], rax
    JGET r12, "content"
    mov r13, rax
    JGET r12, "role"
    mov r14, rax
    PEQ r14, "system"
    jz .not_system
    mov rdi, r13
    call pu_empty
    test eax, eax
    jnz .advance
    call new_obj
    mov [L(88)], rax
    ; developer for a reasoning model that takes it
    JGET [L(8)], "reasoning"
    mov rdi, rax
    xor esi, esi
    call json_bool
    test eax, eax
    jz .system
    JGET [L(8)], "compat"
    JGET rax, "supportsDeveloperRole"
    mov rdi, rax
    mov esi, 1
    call json_bool
    test eax, eax
    jz .system
    JSETL rbx, [L(88)], "role", "developer"
    jmp .system_content
.system:
    JSETL rbx, [L(88)], "role", "system"
.system_content:
    JSETC rbx, [L(88)], "content", r13
    PUSHN [L(0)], [L(88)]
    jmp .advance
.not_system:
    PEQ r14, "user"
    jnz .user
    PEQ r14, "tool"
    jnz .user
    PEQ r14, "assistant"
    jnz .assistant
    jmp .advance
.user:
    xor r8d, r8d
    PEQ r14, "tool"
    setnz r8b
    movzx r8d, r8b
    mov [L(96)], r8
    mov rdi, rbx
    mov rsi, r13
    mov rdx, [L(16)]
    mov rcx, [r15 + PS.blocked]
    call pw_images
    mov rdi, rax
    call input_parts
    mov r13, rax
    cmp qword [L(96)], 0
    je .plain_user
    call new_obj
    mov [L(88)], rax
    JSETL rbx, [L(88)], "type", "function_call_output"
    ; the call id without the item half
    JSTR r12, "tool_call_id"
    mov r14, rax
    mov r12, rdx
    test rax, rax
    jnz .cut
    LSTR r14, r12, ""
.cut:
    mov rdi, r14
    mov rsi, r12
    mov dl, '|'
    call str_find_byte
    test rax, rax
    js .call_id
    mov r12, rax
.call_id:
    JSETD rbx, [L(88)], "call_id", r14, r12
    mov r14, [r13 + JN.ptr]
.find_image:
    test r14, r14
    jz .textual
    TYPE_IS r14, "input_image"
    jnz .parts_output
    mov r14, [r14 + JN.next]
    jmp .find_image
.parts_output:
    JSETN rbx, [L(88)], "output", r13
    jmp .output_done
.textual:
    lea rdi, [L(104)]
    mov esi, BUF_size
    call mem_zero
    mov r14, [r13 + JN.ptr]
    xor r12d, r12d
.text:
    test r14, r14
    jz .texts
    JSTR r14, "text"
    test rax, rax
    jz .text_next
    mov [L(128)], rax
    mov [L(136)], rdx
    test r12d, r12d
    jz .text_first
    lea rdi, [L(104)]
    mov sil, 10
    call buf_byte
.text_first:
    mov r12d, 1
    lea rdi, [L(104)]
    mov rsi, [L(128)]
    mov rdx, [L(136)]
    call buf_append
.text_next:
    mov r14, [r14 + JN.next]
    jmp .text
.texts:
    cmp qword [L(104) + BUF.len], 0
    jne .joined
    JSETL rbx, [L(88)], "output", "(no tool output)"
    jmp .output_free
.joined:
    JSETD rbx, [L(88)], "output", [L(104) + BUF.ptr], [L(104) + BUF.len]
.output_free:
    lea rdi, [L(104)]
    call buf_free
.output_done:
    PUSHN [L(0)], [L(88)]
    jmp .advance
.plain_user:
    cmp qword [r13 + JN.len], 0
    je .advance
    call new_obj
    mov [L(88)], rax
    JSETL rbx, [L(88)], "role", "user"
    JSETN rbx, [L(88)], "content", r13
    PUSHN [L(0)], [L(88)]
    jmp .advance
.assistant:
    JGET r12, "_sourceBlocks"
    mov [L(40)], rax
    mov qword [L(48)], 0
    test rax, rax
    jz .blocks
    JGET [L(40)], "api"
    mov r14, rax
    JGET [L(8)], "api"
    mov rdi, rax
    mov rsi, r14
    call pu_eq
    test eax, eax
    jz .blocks
    JGET [L(40)], "provider"
    mov r14, rax
    JGET [L(8)], "provider"
    mov rdi, rax
    mov rsi, r14
    call pu_eq
    test eax, eax
    jz .blocks
    JGET [L(40)], "model"
    mov r14, rax
    JGET [L(8)], "id"
    mov rdi, rax
    mov rsi, r14
    call pu_eq
    mov [L(48)], rax
.blocks:
    JGET [L(40)], "blocks"
    mov r14, rax
    mov rdi, rax
    call json_type
    cmp eax, JT_ARR
    jne .fallback
    cmp qword [r14 + JN.len], 0
    jne .walk
.fallback:
    mov rdi, r12
    call fallback_blocks
    mov r14, rax
.walk:
    mov qword [L(64)], 0
    mov r14, [r14 + JN.ptr]
.block:
    test r14, r14
    jz .advance
    mov rax, [r14 + JN.next]
    mov [L(56)], rax
    TYPE_IS r14, "thinking"
    jz .not_thinking
    cmp qword [L(48)], 0
    je .foreign_thinking
    JSTR r14, "thinkingSignature"
    test rax, rax
    jz .block_next
    mov rdi, rbx
    mov rsi, rax
    call json_parse_copy
    test rax, rax
    js .block_next
    mov r12, rax
    TYPE_IS r12, "reasoning"
    jz .block_next
    PUSHN [L(0)], r12
    jmp .block_next
.foreign_thinking:
    JGET r14, "redacted"
    mov rdi, rax
    xor esi, esi
    call json_bool
    test eax, eax
    jnz .block_next
    JGET r14, "thinking"
    mov r12, rax
    mov rdi, rax
    call json_str
    test rax, rax
    jz .block_next
    mov rdi, rax
    mov rsi, rdx
    call str_trim_js
    test rdx, rdx
    jz .block_next
    mov rdi, r12
    xor esi, esi
    xor edx, edx
    jmp .replay
.not_thinking:
    TYPE_IS r14, "text"
    jz .not_text
    xor r12d, r12d
    xor r13d, r13d
    cmp qword [L(48)], 0
    je .unsigned
    JSTR r14, "textSignature"
    mov r12, rax
    mov r13, rdx
.unsigned:
    JGET r14, "text"
    mov rdi, rax
    mov rsi, r12
    mov rdx, r13
.replay:
    mov rcx, [L(32)]
    mov r8, [L(64)]
    call replay_text
    PUSHN [L(0)], rax
    inc qword [L(64)]
    jmp .block_next
.not_text:
    TYPE_IS r14, "toolCall"
    jz .block_next
    JSTR r14, "id"
    mov r12, rax
    mov r13, rdx
    test rax, rax
    jnz .split
    LSTR r12, r13, ""
.split:
    mov [L(144)], r13               ; call length
    mov qword [L(152)], 0           ; item
    mov qword [L(160)], 0
    mov rdi, r12
    mov rsi, r13
    mov dl, '|'
    call str_find_byte
    test rax, rax
    js .call
    mov [L(144)], rax
    lea rcx, [r12 + rax + 1]
    mov [L(152)], rcx
    mov rcx, r13
    sub rcx, rax
    dec rcx
    mov [L(160)], rcx
.call:
    call new_obj
    mov [L(88)], rax
    JSETL rbx, [L(88)], "type", "function_call"
    JSETD rbx, [L(88)], "call_id", r12, [L(144)]
    JGET r14, "name"
    JSETC rbx, [L(88)], "name", rax
    JGET r14, "arguments"
    mov rdi, rbx
    mov rsi, rax
    call pu_dump
    JSETD rbx, [L(88)], "arguments", rax, rdx
    cmp qword [L(48)], 0
    je .push_call
    JGET r14, "namespace"
    mov r12, rax
    mov rdi, rax
    call json_type
    cmp eax, JT_STR
    jne .item
    JSETC rbx, [L(88)], "namespace", r12
.item:
    cmp qword [L(152)], 0
    je .push_call
    mov rdi, [L(152)]
    mov rsi, [L(160)]
    LSTR rdx, rcx, "fc_"
    call str_starts
    test eax, eax
    jz .push_call
    JSETD rbx, [L(88)], "id", [L(152)], [L(160)]
.push_call:
    PUSHN [L(0)], [L(88)]
.block_next:
    mov r14, [L(56)]
    jmp .block
.advance:
    mov rax, [L(24)]
    mov rax, [rax + JN.next]
    mov [L(24)], rax
    inc qword [L(72)]
    jmp .message
.done:
    mov rax, [L(0)]
    LEAVE

; tools: wire_tools.  in rdi = PS*     out rax = array or -E_MSG
PRIV tools
    ENTER 48
    mov r15, rdi
    lea rbx, [r15 + PS.priv]
    JGET [r15 + PS.model], "compat"
    JGET rax, "supportsStrictMode"
    mov rdi, rax
    xor esi, esi
    call json_bool
    mov [L(0)], rax
    mov rdi, rbx
    call json_new_arr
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
    xor ecx, ecx
    call pu_strict
    test rax, rax
    js .out
    mov [L(8)], rax
    mov [L(16)], rdx
    call new_obj
    mov r13, rax
    JSETL rbx, r13, "type", "function"
    JGET r12, "name"
    JSETC rbx, r13, "name", rax
    JGET r12, "description"
    JSETC rbx, r13, "description", rax
    JSETN rbx, r13, "parameters", [L(8)]
    cmp qword [L(0)], 0
    je .push
    JSETB rbx, r13, "strict", [L(16)]
.push:
    PUSHN r14, r13
    mov r12, [r12 + JN.next]
    jmp .tool
.done:
    mov rax, r14
.out:
    LEAVE

; pr_request: in rdi = PS*, rsi = history, rdx = header options   out rax = body / -E_MSG
FUNC pr_request
    ENTER 80
    ; L(0) history, L(8) compat, L(16) direct chatgpt, L(24) work, L(32) long, L(40) map
    mov r15, rdi
    mov [L(0)], rsi
    lea rbx, [r15 + PS.priv]
    mov r14, [r15 + PS.model]
    JGET r14, "compat"
    mov [L(8)], rax
    ; a ChatGPT sign-in on the OpenAI endpoint takes fewer fields
    mov qword [L(16)], 0
    mov rax, [r15 + PS.provider + STR.ptr]
    mov rdx, [r15 + PS.provider + STR.len]
    STREQ rax, rdx, "openai"
    jz .body
    JGET r14, "baseUrl"
    mov rdi, rax
    LSTR rsi, rdx, "https://api.openai.com/v1"
    call json_is
    test eax, eax
    jz .body
    mov rdi, [r15 + PS.key + STR.ptr]
    mov rsi, [r15 + PS.key + STR.len]
    LSTR rdx, rcx, "sk-"
    call str_starts
    xor eax, 1
    mov [L(16)], rax
.body:
    call new_obj
    mov r12, rax
    JSETD rbx, r12, "model", [r15 + PS.model_id + STR.ptr], [r15 + PS.model_id + STR.len]
    mov rdi, r15
    mov rsi, [L(0)]
    call replay_input
    JSETN rbx, r12, "input", rax
    JSETB rbx, r12, "stream", 1
    JSETB rbx, r12, "store", 0
    cmp qword [L(16)], 0
    jne .key
    JGET [L(8)], "supportsMaxOutputTokens"
    mov rdi, rax
    mov esi, 1
    call json_bool
    test eax, eax
    jz .key
    mov rax, [r15 + PS.limit]
    mov ecx, 16
    cmp rax, rcx
    cmovb rax, rcx
    mov [L(24)], rax
    JSETI rbx, r12, "max_output_tokens", [L(24)]
.key:
    cmp qword [r15 + PS.cache_session + STR.ptr], 0
    je .cache
    mov rdi, r15
    call session_key
    JSETD rbx, r12, "prompt_cache_key", rax, rdx
.cache:
    mov qword [L(32)], 0
    cmp qword [r15 + PS.retention], CR_LONG
    jne .options
    JGET [L(8)], "supportsLongCacheRetention"
    mov rdi, rax
    mov esi, 1
    call json_bool
    mov [L(32)], rax
.options:
    cmp qword [L(16)], 0
    jne .tools
    JGET [L(8)], "supportsExplicitPromptCacheMode"
    mov rdi, rax
    xor esi, esi
    call json_bool
    test eax, eax
    jz .plain_cache
    cmp qword [r15 + PS.retention], CR_NONE
    jne .ttl
    call new_obj
    mov r13, rax
    JSETL rbx, r13, "mode", "explicit"
    JSETN rbx, r12, "prompt_cache_options", r13
    jmp .tools
.ttl:
    cmp qword [L(32)], 0
    je .tools
    call new_obj
    mov r13, rax
    JSETL rbx, r13, "ttl", "30m"
    JSETN rbx, r12, "prompt_cache_options", r13
    jmp .tools
.plain_cache:
    cmp qword [L(32)], 0
    je .tools
    JSETL rbx, r12, "prompt_cache_retention", "24h"
.tools:
    mov rax, [r15 + PS.req]
    mov rdi, [rax + PROVREQ.tools]
    call json_len
    test rax, rax
    jz .choice
    mov rdi, r15
    call tools
    test rax, rax
    js .out
    JSETN rbx, r12, "tools", rax
.choice:
    mov r13, [r15 + PS.choice]
    test r13, r13
    jz .tier
    JSETC rbx, r12, "tool_choice", r13
.tier:
    cmp qword [r15 + PS.tier + STR.len], 0
    je .reasoning
    JSETD rbx, r12, "service_tier", [r15 + PS.tier + STR.ptr], [r15 + PS.tier + STR.len]
.reasoning:
    JGET r14, "reasoning"
    mov rdi, rax
    xor esi, esi
    call json_bool
    test eax, eax
    jz .sampling
    JGET r14, "thinkingLevelMap"
    mov [L(40)], rax
    mov rax, [r15 + PS.think + STR.ptr]
    mov rdx, [r15 + PS.think + STR.len]
    STREQ rax, rdx, "off"
    jnz .off
    mov rdi, [L(40)]
    mov rsi, [r15 + PS.think + STR.ptr]
    mov rdx, [r15 + PS.think + STR.len]
    call json_get
    mov rdi, rax
    call json_str
    test rax, rax
    jnz .effort
    mov rax, [r15 + PS.think + STR.ptr]
    mov rdx, [r15 + PS.think + STR.len]
.effort:
    mov [L(24)], rax
    mov [L(48)], rdx
    call new_obj
    mov r13, rax
    JSETD rbx, r13, "effort", [L(24)], [L(48)]
    JSETL rbx, r13, "summary", "auto"
    JSETN rbx, r12, "reasoning", r13
    call include
    jmp .xai
.off:
    mov rax, [r15 + PS.provider + STR.ptr]
    mov rdx, [r15 + PS.provider + STR.len]
    STREQ rax, rdx, "github-copilot"
    jnz .xai
    mov rdi, [L(40)]
    LSTR rsi, rdx, "off"
    call json_get
    mov r13, rax
    test rax, rax
    jz .none
    cmp byte [rax + JN.type], JT_NULL
    je .xai
.none:
    mov rdi, r13
    call json_str
    test rax, rax
    jnz .off_effort
    LSTR rax, rdx, "none"
.off_effort:
    mov [L(24)], rax
    mov [L(48)], rdx
    call new_obj
    mov r13, rax
    JSETD rbx, r13, "effort", [L(24)], [L(48)]
    JSETN rbx, r12, "reasoning", r13
.xai:
    mov rax, [r15 + PS.provider + STR.ptr]
    mov rdx, [r15 + PS.provider + STR.len]
    STREQ rax, rdx, "xai"
    jz .sampling
    call include
.sampling:
    mov rdi, r15
    mov rsi, r12
    call pc_sampling
    mov rax, r12
.out:
    LEAVE

; include: ask for encrypted reasoning.  rbx = ARENA*, r12 = body
PRIV include
    push r13
    push r14
    sub rsp, 8
    mov rdi, rbx
    call json_new_arr
    mov r13, rax
    mov rdi, rbx
    LSTR rsi, rdx, "reasoning.encrypted_content"
    call json_new_str
    PUSHN r13, rax
    JSETN rbx, r12, "include", r13
    add rsp, 8
    pop r14
    pop r13
    ret

PRIV session_key                    ; (as in provider_chat.asm)
    mov rax, [rdi + PS.cache_session + STR.ptr]
    mov rcx, [rdi + PS.cache_session + STR.len]
    xor edx, edx
    xor esi, esi
.next:
    cmp rdx, rcx
    jae .done
    mov r8b, [rax + rdx]
    and r8b, 0xc0
    cmp r8b, 0x80
    je .step
    cmp esi, 64
    je .done
    inc esi
.step:
    inc rdx
    jmp .next
.done:
    ret

; ---- the reply ----

; slot_key: out rax = the key of packet.output_index (-2 when there is none)
; in rdi = packet
PRIV slot_key
    sub rsp, 8
    JGET rdi, "output_index"
    mov rdi, rax
    call pu_u64
    test edx, edx
    jnz .out
    mov rax, -2
.out:
    add rsp, 8
    ret

; by_slot: the open block of an output index.  in rbx = PS*, rsi = key   out rax or 0
PRIV by_slot
    mov rax, [rbx + PS.blocks]
.next:
    test rax, rax
    jz .out
    cmp [rax + BLK.slot], rsi
    je .out
    mov rax, [rax + BLK.next]
    jmp .next
.out:
    ret

; keep: copy a node's text into the priv arena.  in rbx = PS*, rdi = node
; out rax, rdx: text, "null" when the node is absent (as Display prints it)
PRIV keep
    ENTER BUF_size
    mov r12, rdi
    lea rdi, [L(0)]
    mov esi, BUF_size
    call mem_zero
    mov rdi, r12
    call json_str
    test rax, rax
    jz .write
    mov rsi, rax
    jmp .append
.write:
    lea rdi, [L(0)]
    mov rsi, r12
    call json_write
    jmp .dup
.append:
    lea rdi, [L(0)]
    call buf_append
.dup:
    lea rdi, [rbx + PS.priv]
    lea rsi, [L(0)]
    call buf_dup
    mov r12, rax
    mov r13, rdx
    lea rdi, [L(0)]
    call buf_free
    mov rax, r12
    mov rdx, r13
    LEAVE

; start: a new output item.  rbx = PS*, rsi = item, rdx = slot key
; out rax = the block, or 0 for an item without one
PRIV start
    ENTER 48
    mov r12, rsi
    mov r13, rdx
    mov r15d, BK_TEXT
    TYPE_IS r12, "message"
    jnz .new
    mov r15d, BK_THINKING
    TYPE_IS r12, "reasoning"
    jnz .new
    mov r15d, BK_TOOL
    TYPE_IS r12, "function_call"
    jnz .new
    xor eax, eax
    LEAVE
.new:
    ; the index maps to this block from now on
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
    mov r14, rax
    mov [rax + BLK.slot], r13
    cmp r15d, BK_TOOL
    je .tool
    LSTR rsi, rdx, "text_start"
    cmp r15d, BK_TEXT
    je .started
    LSTR rsi, rdx, "thinking_start"
.started:
    mov rcx, [r14 + BLK.index]
    mov rdi, rbx
    call ps_event
    mov rdi, rbx
    mov rsi, rax
    call ps_emit
    jmp .done
.tool:
    ; "call|item"
    JGET r12, "call_id"
    mov rdi, rax
    call keep
    mov [L(0)], rax
    mov [L(8)], rdx
    JGET r12, "id"
    mov rdi, rax
    call keep
    mov [L(16)], rax
    mov [L(24)], rdx
    lea rdi, [rbx + PS.priv]
    mov rsi, [L(8)]
    add rsi, [L(24)]
    add rsi, 2
    call arena_alloc
    mov [L(32)], rax
    mov [r14 + BLK.id + STR.ptr], rax
    mov rdi, rax
    mov rsi, [L(0)]
    mov rdx, [L(8)]
    call mem_copy
    mov rdi, [L(32)]
    add rdi, [L(8)]
    mov byte [rdi], '|'
    inc rdi
    mov rsi, [L(16)]
    mov rdx, [L(24)]
    call mem_copy
    mov rax, [L(8)]
    add rax, [L(24)]
    inc rax
    mov [r14 + BLK.id + STR.len], rax
    mov rcx, [L(32)]
    mov byte [rcx + rax], 0
    JSTR r12, "name"
    test rax, rax
    jz .arguments
    lea rdi, [rbx + PS.priv]
    mov rsi, rax
    call arena_dup
    mov [r14 + BLK.name + STR.ptr], rax
    mov [r14 + BLK.name + STR.len], rdx
.arguments:
    JSTR r12, "arguments"
    test rax, rax
    jz .namespace
    lea rdi, [r14 + BLK.buf]
    mov rsi, rax
    call buf_append
.namespace:
    mov rdi, r14
    mov rsi, r12
    call namespace
    mov rdi, rbx
    mov rsi, r14
    call ps_tool_start
.done:
    mov rax, r14
    LEAVE

; namespace: keep item.namespace on the block.  rbx = PS*, rdi = BLK*, rsi = item
PRIV namespace
    ENTER
    mov r12, rdi
    JGET rsi, "namespace"
    test rax, rax
    jz .out
    lea rdi, [rbx + PS.priv]
    mov rsi, rax
    call json_clone
    mov [r12 + BLK.ns], rax
.out:
    LEAVE

; grow: add text to a block and publish it.  rbx = PS*, rdi = BLK*, rsi, rdx = text
PRIV grow
    ENTER
    mov r12, rdi
    mov r13, rsi
    mov r14, rdx
    lea rdi, [r12 + BLK.buf]
    call ps_join
    LSTR rsi, rdx, "text_delta"
    cmp qword [r12 + BLK.kind], BK_TEXT
    je .send
    LSTR rsi, rdx, "thinking_delta"
    cmp qword [r12 + BLK.kind], BK_THINKING
    je .send
    LSTR rsi, rdx, "toolcall_delta"
.send:
    mov rdi, rbx
    mov rcx, [r12 + BLK.index]
    mov r8, r13
    mov r9, r14
    call ps_delta
    LEAVE

; concat: the "text" strings of an array, joined by sep newlines, into a BUF
; in rdi = BUF*, rsi = array, rdx = newlines between
PRIV concat
    ENTER 16
    mov r12, rdi
    mov [L(0)], rdx
    mov rdi, rsi
    call json_first
    mov r13, rax
    xor r14d, r14d
.next:
    test r13, r13
    jz .out
    JSTR r13, "text"
    test rax, rax
    jz .skip
    mov r15, rax
    mov [L(8)], rdx
    test r14d, r14d
    jz .first
    mov rdi, r12
    mov sil, 10
    mov rdx, [L(0)]
    call buf_fill
.first:
    mov r14d, 1
    mov rdi, r12
    mov rsi, r15
    mov rdx, [L(8)]
    call buf_append
.skip:
    mov r13, [r13 + JN.next]
    jmp .next
.out:
    LEAVE

; item_done: rbx = PS*, rsi = item, rdx = slot key
PRIV item_done
    ENTER 64
    mov r12, rsi
    mov r13, rdx
    mov rsi, rdx
    call by_slot
    test rax, rax
    jnz .have
    mov rsi, r12
    mov rdx, r13
    call start
    test rax, rax
    jz .out
.have:
    mov r14, rax
    TYPE_IS r12, "reasoning"
    jz .message
    cmp qword [r14 + BLK.kind], BK_THINKING
    jne .out
    or qword [r14 + BLK.flags], BF_SIG
    mov qword [r14 + BLK.sig + BUF.len], 0
    lea rdi, [r14 + BLK.sig]
    mov rsi, r12
    call json_write
    JSTR r12, "id"
    test rax, rax
    jz .summary
    lea rdi, [rbx + PS.priv]
    mov rsi, rax
    call arena_dup
    mov [r14 + BLK.id + STR.ptr], rax
    mov [r14 + BLK.id + STR.len], rdx
.summary:
    lea rdi, [L(0)]
    mov esi, BUF_size
    call mem_zero
    JGET r12, "summary"
    lea rdi, [L(0)]
    mov rsi, rax
    mov edx, 2
    call concat
    cmp qword [L(0) + BUF.len], 0
    jne .replace
    JGET r12, "content"
    lea rdi, [L(0)]
    mov rsi, rax
    mov edx, 2
    call concat
    cmp qword [L(0) + BUF.len], 0
    je .end
.replace:
    mov qword [r14 + BLK.buf + BUF.len], 0
    lea rdi, [r14 + BLK.buf]
    mov rsi, [L(0) + BUF.ptr]
    mov rdx, [L(0) + BUF.len]
    call buf_append
.end:
    lea rdi, [L(0)]
    call buf_free
    jmp .close
.message:
    TYPE_IS r12, "message"
    jz .call
    cmp qword [r14 + BLK.kind], BK_TEXT
    jne .out
    lea rdi, [rbx + PS.pkt]
    call json_new_obj
    mov r15, rax
    lea rdi, [rbx + PS.pkt]
    mov [L(32)], rdi
    JSETI [L(32)], r15, "v", 1
    JGET r12, "id"
    JSETC [L(32)], r15, "id", rax
    JGET r12, "phase"
    mov [L(40)], rax
    mov rdi, rax
    call json_type
    cmp eax, JT_STR
    jne .signature
    JSETC [L(32)], r15, "phase", [L(40)]
.signature:
    or qword [r14 + BLK.flags], BF_SIG
    mov qword [r14 + BLK.sig + BUF.len], 0
    lea rdi, [r14 + BLK.sig]
    mov rsi, r15
    call json_write
    ; the text is what the finished item holds
    mov qword [r14 + BLK.buf + BUF.len], 0
    JGET r12, "content"
    mov rdi, rax
    call json_first
    mov r15, rax
.content:
    test r15, r15
    jz .close
    LSTR r12, r13, "refusal"
    TYPE_IS r15, "output_text"
    jz .field
    LSTR r12, r13, "text"
.field:
    mov rdi, r15
    mov rsi, r12
    mov rdx, r13
    call json_get_str
    test rax, rax
    jz .content_next
    lea rdi, [r14 + BLK.buf]
    mov rsi, rax
    call ps_join
.content_next:
    mov r15, [r15 + JN.next]
    jmp .content
.close:
    mov qword [r14 + BLK.slot], -1
    mov rdi, rbx
    mov rsi, r14
    call ps_end
    jmp .out
.call:
    TYPE_IS r12, "function_call"
    jz .out
    cmp qword [r14 + BLK.kind], BK_TOOL
    jne .out
    JSTR r12, "arguments"
    test rdx, rdx
    jz .checked
    mov r13, rax
    mov r15, rdx
    mov qword [r14 + BLK.buf + BUF.len], 0
    lea rdi, [r14 + BLK.buf]
    mov rsi, r13
    mov rdx, r15
    call buf_append
.checked:
    lea rdi, [rbx + PS.pkt]
    mov rsi, [r14 + BLK.buf + BUF.ptr]
    mov rdx, [r14 + BLK.buf + BUF.len]
    call pu_cut_off
    test eax, eax
    jz .ns
    or qword [rbx + PS.flags], PF_CUTOFF
.ns:
    mov rdi, r14
    mov rsi, r12
    call namespace
    jmp .close
.out:
    LEAVE

; u64_member: in rdi = object, rsi, rdx = key     out rax = value or 0
PRIV u64_member
    sub rsp, 8
    call json_get
    mov rdi, rax
    call pu_u64
    add rsp, 8
    ret
%macro U64 2                        ; object, "key"
    mov rdi, %1
    LSTR rsi, rdx, %2
    call u64_member
%endmacro

; usage: rbx = PS*, rsi = response.usage, rdx = response
PRIV usage
    ENTER 64
    mov r12, rsi
    mov r13, rdx
    lea r15, [rbx + PS.priv]
    U64 r12, "input_tokens"
    mov [L(0)], rax
    JGET r12, "input_tokens_details"
    mov [L(40)], rax
    U64 [L(40)], "cached_tokens"
    mov [L(8)], rax
    U64 [L(40)], "cache_write_tokens"
    mov [L(16)], rax
    mov rax, [L(0)]
    sub rax, [L(8)]
    jae .first
    xor eax, eax
.first:
    sub rax, [L(16)]
    jae .second
    xor eax, eax
.second:
    mov [L(0)], rax
    mov rdi, r15
    call json_new_obj
    mov r14, rax
    JSETI r15, r14, "input", [L(0)]
    U64 r12, "output_tokens"
    mov [L(24)], rax
    JSETI r15, r14, "output", [L(24)]
    JSETI r15, r14, "cacheRead", [L(8)]
    JSETI r15, r14, "cacheWrite", [L(16)]
    JGET r12, "output_tokens_details"
    mov [L(40)], rax
    U64 [L(40)], "reasoning_tokens"
    mov [L(24)], rax
    JSETI r15, r14, "reasoning", [L(24)]
    U64 r12, "total_tokens"
    mov [L(24)], rax
    JSETI r15, r14, "totalTokens", [L(24)]
    JGET [rbx + PS.model], "cost"
    mov rdi, r15
    mov rsi, r14
    mov rdx, rax
    call pu_price
    mov [rbx + PS.usage], r14
    ; the service tier changes the price
    cmp qword [rbx + PS.api], PA_RESPONSES
    jne .out
    JSTR r13, "service_tier"
    test rax, rax
    jnz .tier
    mov rax, [rbx + PS.tier + STR.ptr]
    mov rdx, [rbx + PS.tier + STR.len]
    test rdx, rdx
    jz .out
.tier:
    mov [L(0)], rax
    mov [L(8)], rdx
    movsd xmm0, [half]
    movsd [L(16)], xmm0
    STREQ [L(0)], [L(8)], "flex"
    jnz .apply
    movsd xmm0, [two_and_half]
    movsd [L(16)], xmm0
    STREQ [L(0)], [L(8)], "ultrafast"
    jnz .apply
    STREQ [L(0)], [L(8)], "priority"
    jnz .priority
    STREQ [L(0)], [L(8)], "fast"
    jz .out
.priority:
    mov rax, [rbx + PS.model_id + STR.ptr]
    mov rdx, [rbx + PS.model_id + STR.len]
    STREQ rax, rdx, "gpt-5.5"
    jnz .apply
    movsd xmm0, [two]
    movsd [L(16)], xmm0
.apply:
    JGET r14, "cost"
    mov r13, rax
    mov r12, [rax + JN.ptr]
.member:
    test r12, r12
    jz .out
    mov rax, [r12 + JN.next]
    mov [L(24)], rax
    mov rdi, r12
    call json_f64
    mulsd xmm0, [L(16)]
    mov rdi, r15
    mov rsi, r13
    mov rdx, [r12 + JN.key]
    mov rcx, [r12 + JN.klen]
    call json_set_f64
    mov r12, [L(24)]
    jmp .member
.out:
    LEAVE

; status_known: terminal_status.  in rbx = PS*
; out rax = 0 complete, 1 incomplete, 2 failed, or -E_MSG (unhandled)
PRIV status_known
    ENTER BUF_size
    mov r12, [rbx + PS.status_n]
    mov rdi, r12
    call ps_present
    test eax, eax
    jz .complete
    mov rdi, r12
    call json_str
    mov r13, rax
    mov r14, rdx
    test rax, rax
    jz .unhandled
    STREQ r13, r14, "completed"
    jnz .complete
    STREQ r13, r14, "in_progress"
    jnz .complete
    STREQ r13, r14, "queued"
    jnz .complete
    STREQ r13, r14, "incomplete"
    jnz .incomplete
    STREQ r13, r14, "failed"
    jnz .failed
    STREQ r13, r14, "cancelled"
    jnz .failed
.unhandled:
    lea rdi, [L(0)]
    mov esi, BUF_size
    call mem_zero
    lea rdi, [L(0)]
    mov rsi, r12
    call ps_close
    mov rdi, rbx
    lea rsi, [L(0)]
    call usage_hint_of
    ERRF "Unhandled stop reason: %s", qword [L(0) + BUF.ptr], qword [L(0) + BUF.len]
    mov r12, rax
    lea rdi, [L(0)]
    call buf_free
    mov rax, r12
    LEAVE
.complete:
    xor eax, eax
    LEAVE
.incomplete:
    mov eax, 1
    LEAVE
.failed:
    mov eax, 2
    LEAVE

; usage_hint_of: append the ChatGPT usage hint where the message asks for it
; in rdi = PS*, rsi = BUF*
PRIV usage_hint_of
    ENTER
    cmp qword [rdi + PS.api], PA_RESPONSES
    jne .out
    mov rbx, rsi
    mov rdi, [rsi + BUF.ptr]
    mov rsi, [rsi + BUF.len]
    LSTR rdx, rcx, "subscription_sharing_usage_limit_exceeded"
    call pu_contains
    test eax, eax
    jz .out
    mov rdi, rbx
    LSTR rsi, rdx, 10, "Check your ChatGPT usage: https://chatgpt.com/settings/usage"
    call buf_append
.out:
    LEAVE

; completed: response.completed / response.incomplete.  rbx = PS*, rsi = packet
PRIV completed
    ENTER 48
    mov r12, rsi
    or qword [rbx + PS.flags], PF_SAW_START
    JGET r12, "response"
    mov r13, rax
    test rax, rax
    jz .undefined
    cmp byte [rax + JN.type], JT_NULL
    jne .response
    ERRF "null is not an object (evaluating 'response.output')"
    LEAVE
.undefined:
    ERRF "undefined is not an object (evaluating 'response.output')"
    LEAVE
.response:
    lea r15, [rbx + PS.priv]
    JGET r13, "id"
    mov r14, rax
    mov rdi, rax
    call ps_present
    test eax, eax
    jz .status
    mov rdi, r15
    mov rsi, r14
    call json_clone
    mov [rbx + PS.resp_id], rax
.status:
    mov qword [rbx + PS.status_n], 0
    JGET r13, "status"
    test rax, rax
    jz .reason
    mov rdi, r15
    mov rsi, rax
    call json_clone
    mov [rbx + PS.status_n], rax
.reason:
    mov qword [rbx + PS.incomplete + BUF.len], 0
    JGET r13, "incomplete_details"
    JGET rax, "reason"
    mov rdi, rax
    call pu_nonempty
    test rax, rax
    jz .output
    lea rdi, [rbx + PS.incomplete]
    mov rsi, rax
    call buf_append
.output:
    ; encrypted reasoning that only the final response carries
    JGET r13, "output"
    mov rdi, rax
    call json_first
    mov r14, rax
.item:
    test r14, r14
    jz .usage
    TYPE_IS r14, "reasoning"
    jz .item_next
    JGET r14, "encrypted_content"
    mov [L(0)], rax
    mov rdi, rax
    call ps_present
    test eax, eax
    jz .item_next
    JSTR r14, "id"
    test rax, rax
    jz .item_next
    mov [L(8)], rax
    mov [L(16)], rdx
    mov r12, [rbx + PS.blocks]
.block:
    test r12, r12
    jz .item_next
    cmp qword [r12 + BLK.kind], BK_THINKING
    jne .block_next
    test qword [r12 + BLK.flags], BF_SIG
    jz .block_next
    mov rdi, [r12 + BLK.id + STR.ptr]
    test rdi, rdi
    jz .block_next
    mov rsi, [r12 + BLK.id + STR.len]
    mov rdx, [L(8)]
    mov rcx, [L(16)]
    call str_eq
    test eax, eax
    jz .block_next
    lea rdi, [rbx + PS.pkt]
    mov rsi, [r12 + BLK.sig + BUF.ptr]
    mov rdx, [r12 + BLK.sig + BUF.len]
    call json_parse_copy
    test rax, rax
    js .item_next
    mov [L(24)], rax
    JGET rax, "encrypted_content"
    mov rdi, rax
    call ps_present
    test eax, eax
    jnz .item_next
    lea rdi, [rbx + PS.pkt]
    mov rsi, [L(0)]
    call json_clone
    mov r8, rax
    lea rdi, [rbx + PS.pkt]
    mov rsi, [L(24)]
    LSTR rdx, rcx, "encrypted_content"
    call json_set
    mov qword [r12 + BLK.sig + BUF.len], 0
    lea rdi, [r12 + BLK.sig]
    mov rsi, [L(24)]
    call json_write
    jmp .item_next
.block_next:
    mov r12, [r12 + BLK.next]
    jmp .block
.item_next:
    mov r14, [r14 + JN.next]
    jmp .item
.usage:
    JGET r13, "usage"
    mov r14, rax
    mov rdi, rax
    call json_type
    cmp eax, JT_OBJ
    jne .check
    mov rsi, r14
    mov rdx, r13
    call usage
.check:
    call status_known
    test rax, rax
    js .out
    xor eax, eax
.out:
    LEAVE

; failed: response.failed.  rbx = PS*, rsi = packet     out rax = -E_MSG
PRIV failed
    ENTER 2 * BUF_size
    mov r12, rsi
    JGET r12, "response"
    mov r13, rax
    mov qword [rbx + PS.status_n], 0
    JGET r13, "status"
    test rax, rax
    jz .status
    lea rdi, [rbx + PS.priv]
    mov rsi, rax
    call json_clone
    mov [rbx + PS.status_n], rax
.status:
    mov qword [rbx + PS.incomplete + BUF.len], 0
    lea rdi, [L(0)]
    mov esi, 2 * BUF_size
    call mem_zero
    JGET r13, "error"
    mov r14, rax
    mov rdi, rax
    call ps_present
    test eax, eax
    jz .details
    JGET r14, "code"
    mov r15, rax
    mov rdi, rax
    call ps_present
    test eax, eax
    jz .no_code
    lea rdi, [L(0)]
    mov rsi, r15
    call ps_close
    jmp .message
.no_code:
    lea rdi, [L(0)]
    LSTR rsi, rdx, "unknown"
    call buf_append
.message:
    lea rdi, [L(0)]
    LSTR rsi, rdx, ": "
    call buf_append
    JGET r14, "message"
    mov r15, rax
    mov rdi, rax
    call ps_present
    test eax, eax
    jz .no_message
    lea rdi, [L(0)]
    mov rsi, r15
    call ps_close
    jmp .fail
.no_message:
    lea rdi, [L(0)]
    LSTR rsi, rdx, "no message"
    call buf_append
    jmp .fail
.details:
    JGET r13, "incomplete_details"
    JGET rax, "reason"
    mov r14, rax
    mov rdi, rax
    call ps_present
    test eax, eax
    jz .unknown
    lea rdi, [L(0)]
    LSTR rsi, rdx, "incomplete: "
    call buf_append
    lea rdi, [L(0)]
    mov rsi, r14
    call ps_close
    jmp .fail
.unknown:
    lea rdi, [L(0)]
    LSTR rsi, rdx, "Unknown error (no error details in response)"
    call buf_append
.fail:
    mov rdi, rbx
    lea rsi, [L(0)]
    call usage_hint_of
    mov rdi, rbx
    mov rsi, [L(0) + BUF.ptr]
    mov rdx, [L(0) + BUF.len]
    call ps_fail
    lea rdi, [L(0)]
    call buf_free
    ERRF "Provider stream error"
    LEAVE

; pr_event: one server-sent event.  in rdi = PS*, rsi = packet   out eax = 0 / negative
FUNC pr_event
    ENTER 48
    mov rbx, rdi
    mov r12, rsi
    JSTR r12, "type"
    mov r13, rax
    mov r14, rdx
    test rax, rax
    jz .ignore
    mov rdi, r12
    call slot_key
    mov r15, rax
    STREQ r13, r14, "response.created"
    jz .final
    JGET r12, "response"
    JGET rax, "id"
    mov qword [rbx + PS.resp_id], 0
    test rax, rax
    jz .ignore
    lea rdi, [rbx + PS.priv]
    mov rsi, rax
    call json_clone
    mov [rbx + PS.resp_id], rax
    jmp .ignore
.final:
    STREQ r13, r14, "response.output_item.added"
    jnz .item_event
    STREQ r13, r14, "response.output_item.done"
    jz .kind
.item_event:
    JGET r12, "item"
    mov [L(0)], rax
    TYPE_IS [L(0)], "message"
    jz .kind
    JGET [L(0)], "phase"
    mov rdi, rax
    LSTR rsi, rdx, "final_answer"
    call json_is
    test eax, eax
    jz .kind
    or qword [rbx + PS.flags], PF_FINAL_ANSWER
.kind:
    STREQ r13, r14, "response.output_item.added"
    jz .delta_kinds
    JGET r12, "item"
    mov rsi, rax
    mov rdx, r15
    call start
    jmp .ignore
.delta_kinds:
    mov qword [L(8)], BK_TEXT
    STREQ r13, r14, "response.output_text.delta"
    jnz .delta
    STREQ r13, r14, "response.refusal.delta"
    jnz .delta
    mov qword [L(8)], BK_THINKING
    STREQ r13, r14, "response.reasoning_text.delta"
    jnz .delta
    STREQ r13, r14, "response.reasoning_summary_text.delta"
    jnz .delta
    mov qword [L(8)], BK_TOOL
    STREQ r13, r14, "response.function_call_arguments.delta"
    jnz .delta
    STREQ r13, r14, "response.function_call_arguments.done"
    jnz .arguments_done
    STREQ r13, r14, "response.reasoning_summary_part.done"
    jnz .part_done
    STREQ r13, r14, "response.output_item.done"
    jnz .item_done
    STREQ r13, r14, "response.completed"
    jnz .completed
    STREQ r13, r14, "response.incomplete"
    jnz .completed
    STREQ r13, r14, "error"
    jnz .error
    STREQ r13, r14, "response.failed"
    jnz .failed
    jmp .ignore
.delta:
    mov rsi, r15
    call by_slot
    test rax, rax
    jz .ignore
    mov rcx, [L(8)]
    cmp [rax + BLK.kind], rcx
    jne .ignore
    mov r13, rax
    JSTR r12, "delta"
    test rax, rax
    jnz .grow
    LSTR rax, rdx, ""
.grow:
    mov rdi, r13
    mov rsi, rax
    call grow
    jmp .ignore
.arguments_done:
    mov rsi, r15
    call by_slot
    test rax, rax
    jz .ignore
    cmp qword [rax + BLK.kind], BK_TOOL
    jne .ignore
    mov r13, rax
    JSTR r12, "arguments"
    test rax, rax
    jz .ignore
    mov r14, rax
    mov r15, rdx
    ; a longer final text publishes its end as one more delta
    mov rdi, rax
    mov rsi, rdx
    mov rdx, [r13 + BLK.buf + BUF.ptr]
    mov rcx, [r13 + BLK.buf + BUF.len]
    call str_starts
    test eax, eax
    jz .replace
    mov rax, [r13 + BLK.buf + BUF.len]
    cmp rax, r15
    jae .replace
    add r14, rax
    sub r15, rax
    mov rdi, r13
    mov rsi, r14
    mov rdx, r15
    call grow
    jmp .ignore
.replace:
    mov qword [r13 + BLK.buf + BUF.len], 0
    lea rdi, [r13 + BLK.buf]
    mov rsi, r14
    mov rdx, r15
    call buf_append
    jmp .ignore
.part_done:
    mov rsi, r15
    call by_slot
    test rax, rax
    jz .ignore
    cmp qword [rax + BLK.kind], BK_THINKING
    jne .ignore
    mov rdi, rax
    LSTR rsi, rdx, 10, 10
    call grow
    jmp .ignore
.item_done:
    JGET r12, "item"
    mov rsi, rax
    mov rdx, r15
    call item_done
    jmp .ignore
.completed:
    mov rsi, r12
    call completed
    LEAVE
.error:
    lea rdi, [L(16)]
    mov esi, BUF_size
    call mem_zero
    lea rdi, [L(16)]
    LSTR rsi, rdx, "Error Code "
    call buf_append
    JGET r12, "code"
    lea rdi, [L(16)]
    mov rsi, rax
    call ps_close
    lea rdi, [L(16)]
    LSTR rsi, rdx, ": "
    call buf_append
    JGET r12, "message"
    lea rdi, [L(16)]
    mov rsi, rax
    call ps_close
    mov rdi, rbx
    lea rsi, [L(16)]
    call usage_hint_of
    mov rdi, rbx
    mov rsi, [L(16) + BUF.ptr]
    mov rdx, [L(16) + BUF.len]
    call ps_fail
    lea rdi, [L(16)]
    call buf_free
    ERRF "Provider stream error"
    LEAVE
.failed:
    mov rsi, r12
    call failed
    LEAVE
.ignore:
    xor eax, eax
    LEAVE

; pr_finish: in rdi = PS*     out rax = 0, or -E_MSG
FUNC pr_finish
    ENTER BUF_size
    mov rbx, rdi
    test qword [rbx + PS.flags], PF_SAW_START
    jnz .terminal
    ERRF "OpenAI Responses stream ended before a terminal response event"
    LEAVE
.terminal:
    call status_known
    test rax, rax
    js .out
    cmp eax, 2
    je .failed
    cmp eax, 1
    je .incomplete
    ; any call makes it "tool_calls"; an unfinished one is an error
    LSTR r13, r14, "stop"
    mov r12, [rbx + PS.blocks]
.scan:
    test r12, r12
    jz .reason
    cmp qword [r12 + BLK.kind], BK_TOOL
    jne .scan_next
    LSTR r13, r14, "tool_calls"
.scan_next:
    mov r12, [r12 + BLK.next]
    jmp .scan
.reason:
    STREQ r13, r14, "tool_calls"
    jz .success
    mov r12, [rbx + PS.blocks]
.unfinished:
    test r12, r12
    jz .success
    cmp qword [r12 + BLK.kind], BK_TOOL
    jne .unfinished_next
    test qword [r12 + BLK.flags], BF_OPEN
    jz .unfinished_next
    ERRF "OpenAI Responses stream completed with an unfinished tool call: %s (%s)", qword [r12 + BLK.name + STR.ptr], qword [r12 + BLK.name + STR.len], qword [r12 + BLK.id + STR.ptr], qword [r12 + BLK.id + STR.len]
    LEAVE
.unfinished_next:
    mov r12, [r12 + BLK.next]
    jmp .unfinished
.incomplete:
    mov r12, [rbx + PS.incomplete + BUF.ptr]
    mov r13, [rbx + PS.incomplete + BUF.len]
    test r13, r13
    jz .no_reason
    STREQ r12, r13, "max_output_tokens"
    jz .other
    LSTR r13, r14, "length"
    jmp .success
.other:
    lea rdi, [L(0)]
    mov esi, BUF_size
    call mem_zero
    lea rdi, [L(0)]
    BFMT rdi, "Response incomplete: %s", r12, r13
    mov rdi, rbx
    lea rsi, [L(0)]
    call usage_hint_of
    ERRF "%s", qword [L(0) + BUF.ptr], qword [L(0) + BUF.len]
    mov r12, rax
    lea rdi, [L(0)]
    call buf_free
    mov rax, r12
    LEAVE
.no_reason:
    ERRF "Response incomplete without a provider reason"
    LEAVE
.failed:
    ERRF "An unknown error occurred"
    LEAVE
.success:
    mov [rbx + PS.success + STR.ptr], r13
    mov [rbx + PS.success + STR.len], r14
    xor eax, eax
.out:
    LEAVE

section .rodata
align 8
half: dq 0.5
two: dq 2.0
two_and_half: dq 2.5
