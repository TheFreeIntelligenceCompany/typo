; The OpenAI Chat Completions adapter: openai_request, wire_messages and chat_tools of
; ../src/provider.rs, ../src/chat_reasoning.rs, ../src/thinking.rs and the chat half of
; ../src/stream.rs.
%include "inc/typo.inc"
%include "src/provider.inc"

section .text

%macro PUSHN 2
    mov rsi, %2
    mov rdi, %1
    call json_push
%endmacro

; has_any: does the text contain one of the NUL-separated strings of a table?
; in rdi, rsi = text, rdx = table ending with an empty string    out eax
PRIV has_any
    ENTER
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
.next:
    cmp byte [r13], 0
    je .no
    mov rdi, r13
    call str_len
    mov r14, rax
    mov rdi, rbx
    mov rsi, r12
    mov rdx, r13
    mov rcx, r14
    call pu_contains
    test eax, eax
    jnz .out
    lea r13, [r13 + r14 + 1]
    jmp .next
.no:
    xor eax, eax
.out:
    LEAVE

; one_of: is the text one of the strings of a table?  arguments as has_any
PRIV one_of
    ENTER
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
.next:
    cmp byte [r13], 0
    je .no
    mov rdi, r13
    call str_len
    mov r14, rax
    mov rdi, rbx
    mov rsi, r12
    mov rdx, r13
    mov rcx, r14
    call str_eq
    test eax, eax
    jnz .out
    lea r13, [r13 + r14 + 1]
    jmp .next
.no:
    xor eax, eax
.out:
    LEAVE

; ---- thinking.configure ----

; configure: in rdi = PS*, rsi = request, rdx = compat
PRIV configure
    ENTER 144
    ; L(0) compat, L(8) map, L(16) enabled, L(24) budget, L(32) mapped, L(40) mapped len,
    ; L(48) effort, L(56) effort len, L(64) format, L(72) format len, L(80) send,
    ; L(88) level, L(96) level len, L(104..) work
    mov r15, rdi
    mov r12, rsi
    mov [L(0)], rdx
    lea rbx, [r15 + PS.priv]
    mov r13, [r15 + PS.model]
    JGET r13, "reasoning"
    mov rdi, rax
    xor esi, esi
    call json_bool
    test eax, eax
    jz .out
    mov rax, [r15 + PS.think + STR.ptr]
    mov [L(88)], rax
    mov rdx, [r15 + PS.think + STR.len]
    mov [L(96)], rdx
    STREQ [L(88)], [L(96)], "off"
    sete al                         ; ZF set means "not off"
    movzx eax, al
    mov [L(16)], rax
    JGET r13, "thinkingLevelMap"
    mov [L(8)], rax
    ; budget
    mov rax, [L(88)]
    mov rdx, [L(96)]
    mov [L(104)], rax
    mov [L(112)], rdx
    STREQ [L(88)], [L(96)], "xhigh"
    jnz .high
    STREQ [L(88)], [L(96)], "max"
    jz .level
.high:
    LSTR rax, rdx, "high"
    mov [L(104)], rax
    mov [L(112)], rdx
.level:
    mov r14d, 1024
    STREQ [L(104)], [L(112)], "minimal"
    jnz .default
    mov r14d, 2048
    STREQ [L(104)], [L(112)], "low"
    jnz .default
    mov r14d, 8192
    STREQ [L(104)], [L(112)], "medium"
    jnz .default
    mov r14d, 16384
    STREQ [L(104)], [L(112)], "high"
    jnz .default
    xor r14d, r14d
.default:
    mov rdi, [r15 + PS.budgets]
    mov rsi, [L(104)]
    mov rdx, [L(112)]
    call json_get
    mov rdi, rax
    call pu_u64
    test edx, edx
    cmovnz r14, rax
    ; room for the answer
    JGET r12, "max_tokens"
    mov rdi, rax
    call pu_u64
    test edx, edx
    jnz .ceiling
    JGET r12, "max_completion_tokens"
    mov rdi, rax
    call pu_u64
    test edx, edx
    jnz .ceiling
    JGET r13, "maxTokens"
    mov rdi, rax
    call pu_u64
.ceiling:
    sub rax, 1024
    jae .room
    xor eax, eax
.room:
    cmp r14, rax
    cmova r14, rax
    cmp qword [L(16)], 0
    jne .budgeted
    xor r14d, r14d
.budgeted:
    mov [L(24)], r14
    ; thinking budget field
    JGET [L(0)], "thinkingTokenBudgetField"
    mov rdi, rax
    call json_str
    test rax, rax
    jnz .field
    JGET [L(0)], "supportsThinkingTokenBudget"
    mov rdi, rax
    xor esi, esi
    call json_bool
    test eax, eax
    jz .mapped
    LSTR rax, rdx, "thinking_token_budget"
.field:
    test r14, r14
    jz .mapped
    mov [L(104)], rax
    mov [L(112)], rdx
    mov rdi, rbx
    mov rsi, [L(104)]
    mov rdx, [L(112)]
    call arena_dup
    mov [L(104)], rax
    mov rdi, rbx
    mov rsi, r12
    mov rdx, [L(104)]
    mov rcx, [L(112)]
    mov r8, r14
    call json_set_i64
.mapped:
    mov rdi, [L(8)]
    mov rsi, [L(88)]
    mov rdx, [L(96)]
    call json_get
    mov rdi, rax
    call json_str
    mov [L(32)], rax
    mov [L(40)], rdx
    test rax, rax
    jnz .effort
    mov rax, [L(88)]
    mov rdx, [L(96)]
.effort:
    mov [L(48)], rax
    mov [L(56)], rdx
    ; format: compat.thinkingFormat or the provider
    JGET [L(0)], "thinkingFormat"
    mov rdi, rax
    call json_str
    test rax, rax
    jnz .format
    mov rax, [r15 + PS.provider + STR.ptr]
    mov rdx, [r15 + PS.provider + STR.len]
    test rax, rax
    jnz .format
    LSTR rax, rdx, ""
.format:
    mov [L(64)], rax
    mov [L(72)], rdx
    mov qword [L(80)], 0
    ; was "off" given in the map?
    mov rdi, [L(8)]
    LSTR rsi, rdx, "off"
    call json_get
    mov [L(120)], rax
    STREQ [L(64)], [L(72)], "openrouter"
    jnz .openrouter
    STREQ [L(64)], [L(72)], "string-thinking"
    jnz .openrouter
    STREQ [L(64)], [L(72)], "deepseek"
    jnz .deepseek
    STREQ [L(64)], [L(72)], "zai"
    jnz .deepseek
    STREQ [L(64)], [L(72)], "qwen"
    jnz .qwen
    STREQ [L(64)], [L(72)], "qwen-chat-template"
    jnz .qwen_template
    STREQ [L(64)], [L(72)], "together"
    jnz .together
    STREQ [L(64)], [L(72)], "ant-ling"
    jnz .ant
    STREQ [L(64)], [L(72)], "baseten"
    jnz .baseten
    STREQ [L(64)], [L(72)], "chat-template"
    jnz .template
    mov rax, [L(16)]
    or rax, [L(32)]
    mov [L(80)], rax
    jmp .send
.openrouter:
    cmp qword [L(16)], 0
    jne .or_value
    cmp qword [L(120)], 0
    je .or_value
    cmp qword [L(32)], 0
    je .send
.or_value:
    mov r13, [L(48)]
    mov r14, [L(56)]
    cmp qword [L(16)], 0
    jne .or_have
    mov r13, [L(32)]
    mov r14, [L(40)]
    test r13, r13
    jnz .or_have
    LSTR r13, r14, "none"
.or_have:
    STREQ [L(64)], [L(72)], "openrouter"
    jz .string
    mov rdi, rbx
    call json_new_obj
    mov [L(104)], rax
    JSETD rbx, [L(104)], "effort", r13, r14
    JSETN rbx, r12, "reasoning", [L(104)]
    jmp .send
.string:
    JSETD rbx, r12, "thinking", r13, r14
    jmp .send
.deepseek:
    mov rax, [L(16)]
    mov [L(80)], rax
    test rax, rax
    jnz .ds_set
    STREQ [L(64)], [L(72)], "zai"
    jnz .ds_set
    cmp qword [L(120)], 0
    je .ds_set
    cmp qword [L(32)], 0
    je .send
.ds_set:
    mov rdi, rbx
    call json_new_obj
    mov r14, rax
    cmp qword [L(16)], 0
    je .ds_off
    JSETL rbx, r14, "type", "enabled"
    STREQ [L(64)], [L(72)], "zai"
    jz .ds_done
    JSETB rbx, r14, "clear_thinking", 0
    jmp .ds_done
.ds_off:
    JSETL rbx, r14, "type", "disabled"
.ds_done:
    JSETN rbx, r12, "thinking", r14
    jmp .send
.qwen:
    mov rax, [L(16)]
    mov [L(80)], rax
    JSETB rbx, r12, "enable_thinking", [L(16)]
    jmp .send
.qwen_template:
    mov rdi, rbx
    call json_new_obj
    mov r14, rax
    JSETB rbx, r14, "enable_thinking", [L(16)]
    JSETB rbx, r14, "preserve_thinking", 1
    JSETN rbx, r12, "chat_template_kwargs", r14
    jmp .send
.together:
    mov rax, [L(16)]
    mov [L(80)], rax
    mov rdi, rbx
    call json_new_obj
    mov r14, rax
    JSETB rbx, r14, "enabled", [L(16)]
    JSETN rbx, r12, "reasoning", r14
    jmp .send
.ant:
    cmp qword [L(16)], 0
    je .send
    cmp qword [L(32)], 0
    je .send
    mov rdi, rbx
    call json_new_obj
    mov r14, rax
    JSETD rbx, r14, "effort", [L(32)], [L(40)]
    JSETN rbx, r12, "reasoning", r14
    jmp .send
.baseten:
    mov rax, [L(16)]
    or rax, [L(32)]
    mov [L(80)], rax
    JGET [L(0)], "chatTemplateArgs"
    mov [L(104)], rax
    LSTR rax, rdx, "chat_template_args"
    jmp .entries
.template:
    JGET [L(0)], "chatTemplateKwargs"
    mov [L(104)], rax
    LSTR rax, rdx, "chat_template_kwargs"
.entries:
    mov [L(128)], rax
    mov [L(136)], rdx
    mov rdi, [L(104)]
    call json_first
    mov r13, rax
.entry:
    test r13, r13
    jz .send
    cmp byte [r13 + JN.type], JT_OBJ
    je .variable
    mov rdi, rbx
    mov rsi, r13
    call json_clone
    mov r14, rax
    jmp .put
.variable:
    cmp qword [L(16)], 0
    jne .var
    JGET r13, "omitWhenOff"
    mov rdi, rax
    xor esi, esi
    call json_bool
    test eax, eax
    jnz .skip
.var:
    JGET r13, "$var"
    mov r14, rax
    PEQ r14, "thinking.enabled"
    jz .not_enabled
    mov rdi, rbx
    mov rsi, [L(16)]
    call json_new_bool
    mov r14, rax
    jmp .put
.not_enabled:
    PEQ r14, "thinking.budget"
    jz .not_budget
    cmp qword [L(24)], 0
    je .skip
    mov rdi, rbx
    mov rsi, [L(24)]
    call json_new_i64
    mov r14, rax
    jmp .put
.not_budget:
    PEQ r14, "thinking.effort"
    jz .skip
    mov rax, [L(16)]
    or rax, [L(32)]
    jz .skip
    mov rdi, rbx
    mov rsi, [L(48)]
    mov rdx, [L(56)]
    call pu_text
    mov r14, rax
.put:
    ; request[target][key] = value
    mov rdi, r12
    mov rsi, [L(128)]
    mov rdx, [L(136)]
    call json_get
    test rax, rax
    jnz .target
    mov rdi, rbx
    call json_new_obj
    mov r8, rax
    mov rdi, rbx
    mov rsi, r12
    mov rdx, [L(128)]
    mov rcx, [L(136)]
    call json_set
.target:
    mov [L(104)], rax
    mov rdi, rbx
    mov rsi, [r13 + JN.key]
    mov rdx, [r13 + JN.klen]
    call arena_dup
    mov rdi, rbx
    mov rsi, [L(104)]
    mov rcx, rdx
    mov rdx, rax
    mov r8, r14
    call json_set
.skip:
    mov r13, [r13 + JN.next]
    jmp .entry
.send:
    cmp qword [L(80)], 0
    je .out
    ; does the provider take reasoning_effort?
    mov rdi, [r15 + PS.provider + STR.ptr]
    mov rsi, [r15 + PS.provider + STR.len]
    lea rdx, [no_effort]
    call one_of
    xor eax, 1
    mov r14d, eax
    JGET [L(0)], "supportsReasoningEffort"
    mov rdi, rax
    mov esi, r14d
    call json_bool
    test eax, eax
    jz .out
    JSETD rbx, r12, "reasoning_effort", [L(48)], [L(56)]
.out:
    LEAVE

; ---- messages ----

; valid_detail: in rdi = detail     out eax
PRIV valid_detail
    ENTER
    mov rbx, rdi
    JGET rbx, "id"
    test rax, rax
    jz .format
    cmp byte [rax + JN.type], JT_NULL
    je .format
    cmp byte [rax + JN.type], JT_STR
    jne .no
.format:
    JGET rbx, "format"
    test rax, rax
    jz .index
    cmp byte [rax + JN.type], JT_STR
    jne .no
.index:
    JGET rbx, "index"
    test rax, rax
    jz .type
    cmp byte [rax + JN.type], JT_NUM
    jne .no
.type:
    JGET rbx, "type"
    mov r12, rax
    PEQ r12, "reasoning.summary"
    jz .encrypted
    JGET rbx, "summary"
    jmp .string
.encrypted:
    PEQ r12, "reasoning.encrypted"
    jz .textual
    JGET rbx, "data"
    jmp .string
.textual:
    PEQ r12, "reasoning.text"
    jz .no
    JGET rbx, "signature"
    test rax, rax
    jz .text
    cmp byte [rax + JN.type], JT_NULL
    je .text
    cmp byte [rax + JN.type], JT_STR
    jne .no
.text:
    JGET rbx, "text"
.string:
    mov rdi, rax
    call json_type
    cmp eax, JT_STR
    sete al
    movzx eax, al
    LEAVE
.no:
    xor eax, eax
    LEAVE

; blank: is a string node absent or only whitespace?  in rdi = node   out eax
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

; assistant_content: replay of an assistant message's reasoning.
; in rdi = PS*, rsi = wire message, rdx = _sourceBlocks or 0
PRIV assistant_content
    ENTER 128
    ; L(0) wire, L(8) source, L(16) same, L(24) texts (array), L(32) thoughts (array)
    ; L(40) signature node, L(48) details, L(56) legacy, L(64..) BUF
    mov r15, rdi
    mov [L(0)], rsi
    mov [L(8)], rdx
    lea rbx, [r15 + PS.priv]
    mov r13, [r15 + PS.model]
    mov qword [L(16)], 0
    mov qword [L(40)], 0
    mov qword [L(48)], 0
    JGET rdx, "provider"
    mov r12, rax
    JGET r13, "provider"
    mov rdi, rax
    mov rsi, r12
    call pu_eq
    test eax, eax
    jz .gather
    JGET [L(8)], "api"
    mov r12, rax
    JGET r13, "api"
    mov rdi, rax
    mov rsi, r12
    call pu_eq
    test eax, eax
    jz .gather
    JGET [L(8)], "model"
    mov r12, rax
    JGET r13, "id"
    mov rdi, rax
    mov rsi, r12
    call pu_eq
    mov [L(16)], rax
.gather:
    mov rdi, rbx
    call json_new_arr
    mov [L(24)], rax
    mov rdi, rbx
    call json_new_arr
    mov [L(32)], rax
    mov rdi, rbx
    call json_new_arr
    mov [L(56)], rax
    JGET [L(8)], "blocks"
    mov r14, rax
    mov rdi, rax
    call pu_nonempty
    test rax, rax
    jz .blocks
    mov rdi, r14
    call blank
    test eax, eax
    jnz .blocks
    mov rdi, rbx
    mov rsi, r14
    call json_clone
    PUSHN [L(24)], rax
.blocks:
    mov rdi, r14
    call json_type
    cmp eax, JT_ARR
    jne .built
    mov r14, [r14 + JN.ptr]
.block:
    test r14, r14
    jz .built
    mov r13, [r14 + JN.next]
    JGET r14, "type"
    mov r12, rax
    PEQ r12, "text"
    jz .thinking
    JGET r14, "text"
    mov r12, rax
    mov rdi, rax
    call blank
    test eax, eax
    jnz .next
    mov rdi, rbx
    mov rsi, r12
    call json_clone
    PUSHN [L(24)], rax
    jmp .next
.thinking:
    PEQ r12, "thinking"
    jz .call
    cmp qword [L(16)], 0
    je .spoken
    cmp qword [L(48)], 0
    jne .spoken
    JSTR r14, "thinkingSignature"
    test rax, rax
    jz .spoken
    mov rdi, rbx
    mov rsi, rax
    call json_parse_copy
    test rax, rax
    js .spoken
    cmp byte [rax + JN.type], JT_ARR
    jne .spoken
    cmp qword [rax + JN.len], 0
    je .spoken
    mov r12, rax
    mov rax, [rax + JN.ptr]
.check:
    test rax, rax
    jz .valid
    mov [L(64)], rax
    mov rdi, rax
    call valid_detail
    test eax, eax
    jz .spoken
    mov rax, [L(64)]
    mov rax, [rax + JN.next]
    jmp .check
.valid:
    mov [L(48)], r12
.spoken:
    JGET r14, "thinking"
    mov r12, rax
    mov rdi, rax
    call blank
    test eax, eax
    jnz .next
    cmp qword [L(16)], 0
    je .foreign
    mov rax, [L(32)]
    cmp qword [rax + JN.len], 0
    jne .thought
    JGET r14, "thinkingSignature"
    mov [L(40)], rax
.thought:
    mov rdi, rbx
    mov rsi, r12
    call json_clone
    PUSHN [L(32)], rax
    jmp .next
.foreign:
    JGET r14, "redacted"
    mov rdi, rax
    xor esi, esi
    call json_bool
    test eax, eax
    jnz .next
    mov rdi, rbx
    mov rsi, r12
    call json_clone
    PUSHN [L(24)], rax
    jmp .next
.call:
    PEQ r12, "toolCall"
    jz .next
    cmp qword [L(16)], 0
    je .next
    JSTR r14, "thoughtSignature"
    test rax, rax
    jz .next
    mov rdi, rbx
    mov rsi, rax
    call json_parse_copy
    test rax, rax
    js .next
    mov r12, rax
    mov rdi, rax
    call valid_detail
    test eax, eax
    jz .next
    JGET r12, "type"
    PEQ rax, "reasoning.encrypted"
    jz .next
    JGET r12, "data"
    mov rdi, rax
    call pu_nonempty
    test rax, rax
    jz .next
    JGET r12, "id"
    mov rdi, rax
    call pu_nonempty
    test rax, rax
    jz .next
    PUSHN [L(56)], r12
.next:
    mov r14, r13
    jmp .block
.built:
    cmp qword [L(48)], 0
    jne .content
    mov rax, [L(56)]
    cmp qword [rax + JN.len], 0
    je .content
    mov [L(48)], rax
.content:
    mov r13, [r15 + PS.model]
    JGET r13, "compat"
    mov r13, rax
    ; all text joined
    lea rdi, [L(64)]
    mov esi, BUF_size
    call mem_zero
    mov rax, [L(24)]
    mov r14, [rax + JN.ptr]
.join:
    test r14, r14
    jz .joined
    lea rdi, [L(64)]
    mov rsi, [r14 + JN.ptr]
    mov rdx, [r14 + JN.len]
    call ps_join
    mov r14, [r14 + JN.next]
    jmp .join
.joined:
    mov rax, [L(24)]
    cmp qword [rax + JN.len], 0
    jne .text
    JGET r13, "requiresAssistantAfterToolResult"
    mov rdi, rax
    xor esi, esi
    call json_bool
    test eax, eax
    jnz .text
    mov rdi, rbx
    call json_new_null
    mov r12, rax
    JSETN rbx, [L(0)], "content", r12
    jmp .thoughts
.text:
    JSETD rbx, [L(0)], "content", [L(64) + BUF.ptr], [L(64) + BUF.len]
.thoughts:
    lea rdi, [L(64)]
    call buf_free
    mov rax, [L(32)]
    cmp qword [rax + JN.len], 0
    je .details
    JGET r13, "requiresThinkingAsText"
    mov rdi, rax
    xor esi, esi
    call json_bool
    test eax, eax
    jz .as_field
    ; [thoughts, text...]
    mov r12d, 2
    call joined_thoughts
    mov rdi, rbx
    call json_new_arr
    mov r14, rax
    mov rax, [L(64) + BUF.ptr]
    mov rdx, [L(64) + BUF.len]
    call text_part
    PUSHN r14, rax
    mov rax, [L(24)]
    mov r12, [rax + JN.ptr]
.part:
    test r12, r12
    jz .parts
    mov r13, [r12 + JN.next]
    mov rax, [r12 + JN.ptr]
    mov rdx, [r12 + JN.len]
    call text_part
    PUSHN r14, rax
    mov r12, r13
    jmp .part
.parts:
    JSETN rbx, [L(0)], "content", r14
    lea rdi, [L(64)]
    call buf_free
    jmp .details
.as_field:
    cmp qword [L(48)], 0
    jne .details
    mov rdi, [L(40)]
    call json_str
    mov r14, rax
    mov r12, rdx
    test rax, rax
    jz .details
    STREQ r14, r12, "reasoning"
    jnz .renamed
    STREQ r14, r12, "reasoning_text"
    jnz .field
    STREQ r14, r12, "reasoning_content"
    jnz .field
    jmp .details
.renamed:
    mov rax, [r15 + PS.provider + STR.ptr]
    mov rdx, [r15 + PS.provider + STR.len]
    STREQ rax, rdx, "opencode-go"
    jz .field
    LSTR r14, r12, "reasoning_content"
.field:
    mov [L(96)], r14
    mov [L(104)], r12
    mov r12d, 1
    call joined_thoughts
    mov rdi, rbx
    mov rsi, [L(96)]
    mov rdx, [L(104)]
    call arena_dup
    mov [L(96)], rax
    mov rdi, rbx
    mov rsi, [L(64) + BUF.ptr]
    mov rdx, [L(64) + BUF.len]
    call pu_text
    mov r8, rax
    mov rdi, rbx
    mov rsi, [L(0)]
    mov rdx, [L(96)]
    mov rcx, [L(104)]
    call json_set
    lea rdi, [L(64)]
    call buf_free
.details:
    cmp qword [L(48)], 0
    je .out
    JSETN rbx, [L(0)], "reasoning_details", [L(48)]
.out:
    LEAVE

; (in assistant_content's frame) thoughts joined by r12 newlines into L(64)
joined_thoughts:
    %push
    push r13
    push r14
    sub rsp, 8
    lea rdi, [L(64)]
    mov esi, BUF_size
    call mem_zero
    mov rax, [L(32)]
    mov r13, [rax + JN.ptr]
    xor r14d, r14d
.next:
    test r13, r13
    jz .done
    test r14d, r14d
    jz .first
    lea rdi, [L(64)]
    mov sil, 10
    call buf_byte
    cmp r12d, 2
    jne .first
    lea rdi, [L(64)]
    mov sil, 10
    call buf_byte
.first:
    mov r14d, 1
    lea rdi, [L(64)]
    mov rsi, [r13 + JN.ptr]
    mov rdx, [r13 + JN.len]
    call buf_append
    mov r13, [r13 + JN.next]
    jmp .next
.done:
    add rsp, 8
    pop r14
    pop r13
    ret
    %pop

; text_part: {type:"text", text}.  in rbx = ARENA*, rax, rdx = text (copied)   out rax
PRIV text_part
    push r12
    push r13
    push r14
    mov r12, rax
    mov r13, rdx
    mov rdi, rbx
    call json_new_obj
    mov r14, rax
    JSETL rbx, r14, "type", "text"
    JSETD rbx, r14, "text", r12, r13
    mov rax, r14
    pop r14
    pop r13
    pop r12
    ret

; wire_messages: in rdi = PS*, rsi = history array, edx = developer role
; out rax = the messages of the request
PRIV wire_messages
    ENTER 112
    ; L(0) out, L(8) compat, L(16) vision, L(24) developer, L(32) current, L(40) next,
    ; L(48) images, L(56..) work
    mov r15, rdi
    mov r14, rsi
    mov [L(24)], rdx
    lea rbx, [r15 + PS.priv]
    mov r13, [r15 + PS.model]
    JGET r13, "compat"
    mov [L(8)], rax
    mov qword [L(16)], 0
    JGET r13, "input"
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
    mov [L(32)], rax
.message:
    mov r12, [L(32)]
    test r12, r12
    jz .done
    mov rax, [r12 + JN.next]
    mov [L(40)], rax
    JGET r12, "role"
    mov r14, rax
    PEQ r14, "tool"
    jnz .tools
    ; _sourceBlocks and helpers do not travel
    mov rdi, r12
    LSTR rsi, rdx, "_sourceBlocks"
    call json_remove
    mov [L(56)], rax
    PEQ r14, "assistant"
    jz .not_assistant
    mov rdi, r12
    LSTR rsi, rdx, "reasoning"
    call json_remove
    mov rdi, r15
    mov rsi, r12
    mov rdx, [L(56)]
    call assistant_content
    JGET r12, "content"
    mov rdi, rax
    call pu_empty
    test eax, eax
    jz .reasoning
    JGET r12, "tool_calls"
    mov rdi, rax
    call pu_empty
    test eax, eax
    jnz .advance
.reasoning:
    ; DeepSeek wants reasoning_content on every assistant message
    mov r13, [r15 + PS.model]
    xor r14d, r14d
    mov rax, [r15 + PS.provider + STR.ptr]
    mov rdx, [r15 + PS.provider + STR.len]
    STREQ rax, rdx, "deepseek"
    jnz .deepseek
    JSTR r13, "baseUrl"
    mov qword [L(64)], 0
    mov qword [L(72)], 0
    mov qword [L(80)], 0
    mov [L(88)], rax
    mov [L(96)], rdx
    lea rdi, [L(64)]
    mov rsi, [L(88)]
    mov rdx, [L(96)]
    call str_lower
    mov rdi, [L(64) + BUF.ptr]
    mov rsi, [L(64) + BUF.len]
    LSTR rdx, rcx, "deepseek.com"
    call pu_contains
    mov r14d, eax
    lea rdi, [L(64)]
    call buf_free
    jmp .judged
.deepseek:
    mov r14d, 1
.judged:
    JGET r13, "reasoning"
    mov rdi, rax
    xor esi, esi
    call json_bool
    test eax, eax
    jz .push
    JGET [L(8)], "requiresReasoningContentOnAssistantMessages"
    mov rdi, rax
    mov esi, r14d
    call json_bool
    test eax, eax
    jz .push
    JGET r12, "reasoning_content"
    test rax, rax
    jnz .push
    JSETL rbx, r12, "reasoning_content", ""
    jmp .push
.not_assistant:
    PEQ r14, "system"
    jz .user
    cmp qword [L(24)], 0
    je .push
    JSETL rbx, r12, "role", "developer"
    jmp .push
.user:
    PEQ r14, "user"
    jz .push
    JGET r12, "content"
    mov r13, rax
    mov rdi, rax
    call json_type
    cmp eax, JT_ARR
    jne .push
    mov rdi, rbx
    mov rsi, r13
    mov rdx, [L(16)]
    mov rcx, [r15 + PS.blocked]
    xor r8d, r8d
    call pw_images
    mov r13, rax
    ; empty texts are left out
    mov rdi, rbx
    call json_new_arr
    mov r14, rax
    mov r13, [r13 + JN.ptr]
.part:
    test r13, r13
    jz .parts
    mov rax, [r13 + JN.next]
    mov [L(56)], rax
    JGET r13, "type"
    PEQ rax, "text"
    jz .keep_part
    JGET r13, "text"
    mov rdi, rax
    LSTR rsi, rdx, ""
    call json_is
    test eax, eax
    jnz .part_next
.keep_part:
    mov rdi, rbx
    mov rsi, r13
    call json_clone
    PUSHN r14, rax
.part_next:
    mov r13, [L(56)]
    jmp .part
.parts:
    cmp qword [r14 + JN.len], 0
    je .advance
    JSETN rbx, r12, "content", r14
    ; some local servers fail on a list of parts
    JGET [L(8)], "requiresStringContent"
    mov rdi, rax
    xor esi, esi
    call json_bool
    test eax, eax
    jz .push
    mov r13, [r14 + JN.ptr]
.plain:
    test r13, r13
    jz .plain_ok
    cmp qword [r13 + JN.len], 2
    jne .push
    JGET r13, "type"
    PEQ rax, "text"
    jz .push
    JGET r13, "text"
    mov rdi, rax
    call json_type
    cmp eax, JT_STR
    jne .push
    mov r13, [r13 + JN.next]
    jmp .plain
.plain_ok:
    mov rdi, rbx
    mov rsi, r14
    call join_texts
    JSETN rbx, r12, "content", rax
.push:
    mov qword [r12 + JN.next], 0
    PUSHN [L(0)], r12
.advance:
    mov rax, [L(40)]
    mov [L(32)], rax
    jmp .message
.tools:
    mov rdi, rbx
    call json_new_arr
    mov [L(48)], rax
.tool:
    mov r12, [L(32)]
    JGET r12, "content"
    mov rdi, rbx
    mov rsi, rax
    mov rdx, [L(16)]
    mov rcx, [r15 + PS.blocked]
    mov r8d, 1
    call pw_images
    mov r13, rax                    ; content
    mov rdi, rax
    call json_str
    test rax, rax
    jnz .tool_text
    mov rdi, rbx
    mov rsi, r13
    call join_texts
    mov rdi, rax
    call json_str
.tool_text:
    mov [L(56)], rax
    mov [L(64)], rdx
    mov qword [L(72)], 0            ; has images
    mov rdi, r13
    call json_type
    cmp eax, JT_ARR
    jne .entry
    mov r14, [r13 + JN.ptr]
.image:
    test r14, r14
    jz .entry
    mov rax, [r14 + JN.next]
    mov [L(80)], rax
    JGET r14, "type"
    PEQ rax, "image_url"
    jz .image_next
    mov qword [L(72)], 1
    cmp qword [L(16)], 0
    je .image_next
    cmp qword [r15 + PS.blocked], 0
    jne .image_next
    mov rdi, rbx
    mov rsi, r14
    call json_clone
    PUSHN [L(48)], rax
.image_next:
    mov r14, [L(80)]
    jmp .image
.entry:
    cmp qword [L(64)], 0
    jne .entry_new
    LSTR rax, rdx, "(see attached image)"
    cmp qword [L(72)], 0
    jne .placeholder
    LSTR rax, rdx, "(no tool output)"
.placeholder:
    mov [L(56)], rax
    mov [L(64)], rdx
.entry_new:
    mov rdi, rbx
    call json_new_obj
    mov r14, rax
    JSETL rbx, r14, "role", "tool"
    JGET r12, "tool_call_id"
    JSETC rbx, r14, "tool_call_id", rax
    JSETD rbx, r14, "content", [L(56)], [L(64)]
    JGET [L(8)], "requiresToolResultName"
    mov rdi, rax
    xor esi, esi
    call json_bool
    test eax, eax
    jz .entry_push
    JGET r12, "name"
    mov r13, rax
    mov rdi, rax
    call json_type
    cmp eax, JT_STR
    jne .entry_push
    JSETC rbx, r14, "name", r13
.entry_push:
    PUSHN [L(0)], r14
    mov rax, [L(40)]
    mov [L(32)], rax
    test rax, rax
    jz .group_end
    mov r12, rax
    mov rax, [r12 + JN.next]
    mov [L(40)], rax
    JGET r12, "role"
    PEQ rax, "tool"
    jnz .tool
    mov rax, [r12 + JN.next]
    mov [L(40)], rax
.group_end:
    JGET [L(8)], "requiresAssistantAfterToolResult"
    mov rdi, rax
    xor esi, esi
    call json_bool
    test eax, eax
    jz .images
    mov rax, [L(48)]
    cmp qword [rax + JN.len], 0
    jne .bridge
    mov r12, [L(32)]
    test r12, r12
    jz .images
    JGET r12, "role"
    PEQ rax, "user"
    jz .images
.bridge:
    mov rdi, rbx
    call json_new_obj
    mov r14, rax
    JSETL rbx, r14, "role", "assistant"
    JSETL rbx, r14, "content", "I have processed the tool results."
    PUSHN [L(0)], r14
.images:
    mov rax, [L(48)]
    cmp qword [rax + JN.len], 0
    je .message
    mov rdi, rbx
    call json_new_arr
    mov r14, rax
    LSTR rax, rdx, "Attached image(s) from tool result:"
    call text_part
    PUSHN r14, rax
    mov rax, [L(48)]
    mov r12, [rax + JN.ptr]
.attach:
    test r12, r12
    jz .attached
    mov r13, [r12 + JN.next]
    mov qword [r12 + JN.next], 0
    PUSHN r14, r12
    mov r12, r13
    jmp .attach
.attached:
    mov rdi, rbx
    call json_new_obj
    mov r12, rax
    JSETL rbx, r12, "role", "user"
    JSETN rbx, r12, "content", r14
    PUSHN [L(0)], r12
    jmp .message
.done:
    mov rax, [L(0)]
    LEAVE

; join_texts: the "text" strings of the parts, one per line, as a string node
; in rdi = ARENA*, rsi = parts     out rax = node
PRIV join_texts
    ENTER BUF_size
    mov rbx, rdi
    mov r12, rsi
    lea rdi, [L(0)]
    mov esi, BUF_size
    call mem_zero
    mov rdi, r12
    call json_first
    mov r12, rax
    xor r13d, r13d
.next:
    test r12, r12
    jz .done
    JSTR r12, "text"
    test rax, rax
    jz .skip
    mov r14, rax
    mov r15, rdx
    test r13d, r13d
    jz .first
    lea rdi, [L(0)]
    mov sil, 10
    call buf_byte
.first:
    mov r13d, 1
    lea rdi, [L(0)]
    mov rsi, r14
    mov rdx, r15
    call buf_append
.skip:
    mov r12, [r12 + JN.next]
    jmp .next
.done:
    mov rdi, rbx
    mov rsi, [L(0) + BUF.ptr]
    mov rdx, [L(0) + BUF.len]
    call pu_text
    mov r12, rax
    lea rdi, [L(0)]
    call buf_free
    mov rax, r12
    LEAVE

; ---- tools ----

; tools: chat_tools.  in rdi = PS*     out rax = array, or -E_MSG
PRIV tools
    ENTER 32
    mov r15, rdi
    lea rbx, [r15 + PS.priv]
    mov r13, [r15 + PS.model]
    JGET r13, "compat"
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
    mov rdi, rbx
    mov rsi, r12
    call json_clone
    mov r13, rax
    mov rdi, rax
    LSTR rsi, rdx, "constrainedSampling"
    call json_remove
    JSETN rbx, r13, "parameters", [L(8)]
    cmp qword [L(0)], 0
    je .wrap
    JSETB rbx, r13, "strict", [L(16)]
.wrap:
    mov rdi, rbx
    call json_new_obj
    mov [L(8)], rax
    JSETL rbx, [L(8)], "type", "function"
    JSETN rbx, [L(8)], "function", r13
    PUSHN r14, [L(8)]
    mov r12, [r12 + JN.next]
    jmp .tool
.done:
    mov rax, r14
.out:
    LEAVE

; ---- cache markers ----

; mark_text: mark the last text of a message for Anthropic's cache.
; in rbx = ARENA*, rdi = message, rsi = control     out eax = 1 marked
PRIV mark_text
    ENTER 16
    mov r12, rdi
    mov [L(0)], rsi
    JGET r12, "content"
    mov r13, rax
    mov rdi, rax
    call json_str
    test rax, rax
    jz .parts
    test rdx, rdx
    jz .no
    call text_part
    mov r14, rax
    mov rdi, rbx
    mov rsi, [L(0)]
    call json_clone
    JSETN rbx, r14, "cache_control", rax
    mov rdi, rbx
    call json_new_arr
    mov r13, rax
    PUSHN r13, r14
    JSETN rbx, r12, "content", r13
    jmp .yes
.parts:
    mov rdi, r13
    call json_type
    cmp eax, JT_ARR
    jne .no
    mov r13, [r13 + JN.ptr]
    xor r14d, r14d
.part:
    test r13, r13
    jz .last
    JGET r13, "type"
    PEQ rax, "text"
    jz .next
    mov r14, r13
.next:
    mov r13, [r13 + JN.next]
    jmp .part
.last:
    test r14, r14
    jz .no
    mov rdi, rbx
    mov rsi, [L(0)]
    call json_clone
    JSETN rbx, r14, "cache_control", rax
.yes:
    mov eax, 1
    LEAVE
.no:
    xor eax, eax
    LEAVE

; mark_prompt: in rdi = ARENA*, rsi = request, rdx = control
PRIV mark_prompt
    ENTER 32
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    JGET r12, "messages"
    mov r14, rax
    mov r15, [rax + JN.ptr]
.system:
    test r15, r15
    jz .last
    JGET r15, "role"
    mov [L(0)], rax
    PEQ rax, "system"
    jnz .found
    mov rax, [L(0)]
    PEQ rax, "developer"
    jnz .found
    mov r15, [r15 + JN.next]
    jmp .system
.found:
    mov rdi, r15
    mov rsi, r13
    call mark_text
.last:
    ; from the back: the list is linked forwards, so take one position at a time
    mov rax, [r14 + JN.len]
    mov [L(8)], rax
.back:
    cmp qword [L(8)], 0
    je .tool
    dec qword [L(8)]
    mov r15, [r14 + JN.ptr]
    mov rcx, [L(8)]
.seek:
    test rcx, rcx
    jz .here
    mov r15, [r15 + JN.next]
    dec rcx
    jmp .seek
.here:
    JGET r15, "role"
    mov [L(0)], rax
    PEQ rax, "assistant"
    jnz .try
    mov rax, [L(0)]
    PEQ rax, "user"
    jnz .try
    mov rax, [L(0)]
    PEQ rax, "tool"
    jz .back
.try:
    mov rdi, r15
    mov rsi, r13
    call mark_text
    test eax, eax
    jz .back
.tool:
    JGET r12, "tools"
    test rax, rax
    jz .out
    mov rdi, rax
    call json_first
    test rax, rax
    jz .out
.to_last:
    cmp qword [rax + JN.next], 0
    je .mark_tool
    mov rax, [rax + JN.next]
    jmp .to_last
.mark_tool:
    mov r15, rax
    mov rdi, rbx
    mov rsi, r13
    call json_clone
    JSETN rbx, r15, "cache_control", rax
.out:
    LEAVE

; ---- the request ----

; pc_request: openai_request.  in rdi = PS*, rsi = history, rdx = header options
; out rax = body, or -E_MSG
FUNC pc_request
    ENTER 176
    ; L(0) history, L(8) compat, L(16) url, L(24) url len, L(32) legacy, L(40) nonstandard
    ; L(48) openrouter, L(56) developer, L(64) request, L(72) work, L(80) long cache
    ; L(88) supports long, L(96) provider, L(104) provider len
    mov r15, rdi
    mov [L(0)], rsi
    lea rbx, [r15 + PS.priv]
    mov r13, [r15 + PS.model]
    JGET r13, "compat"
    mov [L(8)], rax
    mov rax, [r15 + PS.url + BUF.ptr]
    mov [L(16)], rax
    mov rax, [r15 + PS.url + BUF.len]
    mov [L(24)], rax
    mov rax, [r15 + PS.provider + STR.ptr]
    mov [L(96)], rax
    mov rax, [r15 + PS.provider + STR.len]
    mov [L(104)], rax
    ; legacy and nonstandard servers
    mov rdi, [L(96)]
    mov rsi, [L(104)]
    lea rdx, [legacy_providers]
    call one_of
    mov r12d, eax
    mov rdi, [L(16)]
    mov rsi, [L(24)]
    lea rdx, [legacy_hosts]
    call has_any
    or r12d, eax
    ; deepseek.com in any case
    lea rdi, [L(112)]
    mov esi, BUF_size
    call mem_zero
    lea rdi, [L(112)]
    mov rsi, [L(16)]
    mov rdx, [L(24)]
    call str_lower
    mov rdi, [L(112) + BUF.ptr]
    mov rsi, [L(112) + BUF.len]
    LSTR rdx, rcx, "deepseek.com"
    call pu_contains
    or r12d, eax
    lea rdi, [L(112)]
    call buf_free
    mov [L(32)], r12
    mov rdi, [L(96)]
    mov rsi, [L(104)]
    lea rdx, [other_providers]
    call one_of
    or r12d, eax
    mov rdi, [L(16)]
    mov rsi, [L(24)]
    lea rdx, [other_hosts]
    call has_any
    or r12d, eax
    mov [L(40)], r12
    STREQ [L(96)], [L(104)], "openrouter"
    mov r12d, 1
    jnz .openrouter
    mov rdi, [L(16)]
    mov rsi, [L(24)]
    LSTR rdx, rcx, "openrouter.ai"
    call pu_contains
    mov r12d, eax
.openrouter:
    mov [L(48)], r12
    ; developer role
    mov qword [L(56)], 0
    JGET r13, "reasoning"
    mov rdi, rax
    xor esi, esi
    call json_bool
    test eax, eax
    jz .request
    mov r14, [L(40)]
    xor r14d, 1
    cmp qword [L(48)], 0
    je .role
    mov rdi, [r15 + PS.model_id + STR.ptr]
    mov rsi, [r15 + PS.model_id + STR.len]
    LSTR rdx, rcx, "anthropic/"
    call str_starts
    mov r14d, eax
    mov rdi, [r15 + PS.model_id + STR.ptr]
    mov rsi, [r15 + PS.model_id + STR.len]
    LSTR rdx, rcx, "openai/"
    call str_starts
    or r14d, eax
.role:
    JGET [L(8)], "supportsDeveloperRole"
    mov rdi, rax
    mov esi, r14d
    call json_bool
    mov [L(56)], rax
.request:
    mov rdi, rbx
    call json_new_obj
    mov r12, rax
    mov [L(64)], rax
    JSETD rbx, r12, "model", [r15 + PS.model_id + STR.ptr], [r15 + PS.model_id + STR.len]
    ; is there a tool call or result in the history?
    mov qword [L(72)], 0
    mov rdi, [L(0)]
    call json_first
    mov r13, rax
.history:
    test r13, r13
    jz .messages
    JGET r13, "role"
    PEQ rax, "tool"
    jnz .has_tools
    JGET r13, "tool_calls"
    mov rdi, rax
    call pu_empty
    test eax, eax
    jz .has_tools
    mov r13, [r13 + JN.next]
    jmp .history
.has_tools:
    mov qword [L(72)], 1
.messages:
    mov rdi, r15
    mov rsi, [L(0)]
    mov rdx, [L(56)]
    call wire_messages
    JSETN rbx, r12, "messages", rax
    JSETB rbx, r12, "stream", 1
    JGET [L(8)], "supportsUsageInStreaming"
    mov rdi, rax
    mov esi, 1
    call json_bool
    test eax, eax
    jz .store
    mov rdi, rbx
    call json_new_obj
    mov r13, rax
    JSETB rbx, r13, "include_usage", 1
    JSETN rbx, r12, "stream_options", r13
.store:
    mov r14, [L(40)]
    xor r14d, 1
    JGET [L(8)], "supportsStore"
    mov rdi, rax
    mov esi, r14d
    call json_bool
    test eax, eax
    jz .field
    JSETB rbx, r12, "store", 0
.field:
    JGET [L(8)], "maxTokensField"
    mov r13, rax
    PEQ r13, "max_tokens"
    jnz .max_tokens
    mov rdi, r13
    call json_str
    test rax, rax
    jnz .completion
    cmp qword [L(32)], 0
    je .completion
.max_tokens:
    JSETI rbx, r12, "max_tokens", [r15 + PS.limit]
    jmp .defs
.completion:
    JSETI rbx, r12, "max_completion_tokens", [r15 + PS.limit]
.defs:
    mov rax, [r15 + PS.req]
    mov rdi, [rax + PROVREQ.tools]
    call json_len
    mov r13, rax
    or rax, [L(72)]
    jz .priority
    mov rdi, r15
    call tools
    test rax, rax
    js .out
    JSETN rbx, r12, "tools", rax
    test r13, r13
    jz .priority
    JGET [L(8)], "zaiToolStream"
    mov rdi, rax
    xor esi, esi
    call json_bool
    test eax, eax
    jz .priority
    JSETB rbx, r12, "tool_stream", 1
.priority:
    JGET [L(8)], "vllmPriority"
    mov r13, rax
    mov rdi, rax
    call json_type
    cmp eax, JT_NUM
    jne .choice
    JSETC rbx, r12, "priority", r13
.choice:
    mov r13, [r15 + PS.choice]
    test r13, r13
    jz .supports
    cmp byte [r13 + JN.type], JT_OBJ
    je .choose
    mov rdi, r13
    call pu_nonempty
    test rax, rax
    jz .supports
.choose:
    JSETC rbx, r12, "tool_choice", r13
.supports:
    mov rdi, [L(96)]
    mov rsi, [L(104)]
    lea rdx, [short_providers]
    call one_of
    mov r14d, eax
    mov rdi, [L(16)]
    mov rsi, [L(24)]
    lea rdx, [short_hosts]
    call has_any
    or r14d, eax
    xor r14d, 1
    JGET [L(8)], "supportsLongCacheRetention"
    mov rdi, rax
    mov esi, r14d
    call json_bool
    mov [L(88)], rax
    xor ecx, ecx
    cmp qword [r15 + PS.retention], CR_LONG
    jne .long
    mov ecx, eax
.long:
    mov [L(80)], rcx
    cmp qword [r15 + PS.cache_session + STR.ptr], 0
    je .retention
    mov rdi, [L(16)]
    mov rsi, [L(24)]
    LSTR rdx, rcx, "api.openai.com"
    call pu_contains
    or rax, [L(80)]
    jz .retention
    mov rdi, r15
    call session_key
    JSETD rbx, r12, "prompt_cache_key", rax, rdx
.retention:
    cmp qword [L(80)], 0
    je .anthropic
    JSETL rbx, r12, "prompt_cache_retention", "24h"
.anthropic:
    JGET [L(8)], "cacheControlFormat"
    mov r13, rax
    mov rdi, rax
    call json_str
    test rax, rax
    jz .by_model
    PEQ r13, "anthropic"
    jz .configure
    jmp .mark
.by_model:
    STREQ [L(96)], [L(104)], "openrouter"
    jz .configure
    mov rdi, [r15 + PS.model_id + STR.ptr]
    mov rsi, [r15 + PS.model_id + STR.len]
    LSTR rdx, rcx, "anthropic/"
    call str_starts
    test eax, eax
    jz .configure
.mark:
    cmp qword [r15 + PS.retention], CR_NONE
    je .configure
    mov rdi, rbx
    call json_new_obj
    mov r13, rax
    JSETL rbx, r13, "type", "ephemeral"
    cmp qword [L(80)], 0
    je .marked
    JSETL rbx, r13, "ttl", "1h"
.marked:
    mov rdi, rbx
    mov rsi, r12
    mov rdx, r13
    call mark_prompt
.configure:
    mov rdi, r15
    mov rsi, r12
    mov rdx, [L(8)]
    call configure
    JGET [L(8)], "openRouterRouting"
    mov r13, rax
    mov rdi, rax
    call json_type
    cmp eax, JT_OBJ
    jne .gateway
    JSETC rbx, r12, "provider", r13
.gateway:
    mov rdi, rbx
    call json_new_obj
    mov r14, rax
    JGET [L(8)], "vercelGatewayRouting"
    mov [L(72)], rax
    JGET rax, "only"
    mov r13, rax
    mov rdi, rax
    call json_type
    cmp eax, JT_ARR
    jne .order
    JSETC rbx, r14, "only", r13
.order:
    JGET [L(72)], "order"
    mov r13, rax
    mov rdi, rax
    call json_type
    cmp eax, JT_ARR
    jne .options
    JSETC rbx, r14, "order", r13
.options:
    cmp qword [r14 + JN.len], 0
    je .sampling
    mov rdi, rbx
    call json_new_obj
    mov r13, rax
    JSETN rbx, r13, "gateway", r14
    JSETN rbx, r12, "providerOptions", r13
.sampling:
    mov rdi, r15
    mov rsi, r12
    call pc_sampling
    mov rax, r12
.out:
    LEAVE

; session_key: the first 64 characters of the session id.  in rdi = PS*  out rax, rdx
PRIV session_key
    mov rax, [rdi + PS.cache_session + STR.ptr]
    mov rcx, [rdi + PS.cache_session + STR.len]
    xor edx, edx
    xor esi, esi                    ; characters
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

; pc_sampling: model.samplingParams override members of the request
; in rdi = PS*, rsi = request
FUNC pc_sampling
    ENTER
    mov r15, rdi
    mov r12, rsi
    lea rbx, [r15 + PS.priv]
    JGET [r15 + PS.model], "samplingParams"
    mov rdi, rax
    call json_type
    cmp eax, JT_OBJ
    jne .out
    JGET [r15 + PS.model], "samplingParams"
    mov r13, [rax + JN.ptr]
.next:
    test r13, r13
    jz .out
    mov rdi, rbx
    mov rsi, r13
    call json_clone
    mov r8, rax
    mov rdi, rbx
    mov rsi, r12
    mov rdx, [r13 + JN.key]
    mov rcx, [r13 + JN.klen]
    call json_set
    mov r13, [r13 + JN.next]
    jmp .next
.out:
    LEAVE

; ---- the reply ----

; find_block: the first block of a kind.  in rdi = PS*, rsi = BK_*   out rax or 0
PRIV find_block
    mov rax, [rdi + PS.blocks]
.next:
    test rax, rax
    jz .out
    cmp [rax + BLK.kind], rsi
    je .out
    mov rax, [rax + BLK.next]
    jmp .next
.out:
    ret

; delta_event: {type, contentIndex, delta} for a block.  rbx = PS*, rsi, rdx = type,
; rcx = BLK*, r8, r9 = delta
PRIV delta_event
    sub rsp, 8
    mov rcx, [rcx + BLK.index]
    mov rdi, rbx
    call ps_delta
    add rsp, 8
    ret

; start_event: {type, contentIndex}.  rbx = PS*, rsi, rdx = type, rcx = BLK*
PRIV start_block
    sub rsp, 8
    mov rcx, [rcx + BLK.index]
    mov rdi, rbx
    call ps_event
    mov rdi, rbx
    mov rsi, rax
    call ps_emit
    add rsp, 8
    ret

; thinking: the thinking block, started if there is none.
; rbx = PS*, rsi, rdx = the field it came in (its signature)     out rax = BLK*
PRIV thinking
    ENTER
    mov r12, rsi
    mov r13, rdx
    mov rdi, rbx
    mov esi, BK_THINKING
    call find_block
    test rax, rax
    jnz .out
    mov rdi, rbx
    mov esi, BK_THINKING
    call ps_block
    mov r14, rax
    or qword [rax + BLK.flags], BF_SIG
    lea rdi, [rax + BLK.sig]
    mov rsi, r12
    mov rdx, r13
    call buf_append
    LSTR rsi, rdx, "thinking_start"
    mov rcx, r14
    call start_block
    mov rax, r14
.out:
    LEAVE

; pc_event: one chunk.  in rdi = PS*, rsi = packet    out eax = 0
FUNC pc_event
    ENTER 80
    ; L(0) choice, L(8) delta, L(16) part
    mov rbx, rdi
    mov r12, rsi
    lea r15, [rbx + PS.priv]
    cmp qword [rbx + PS.resp_id], 0
    jne .model
    JGET r12, "id"
    mov r13, rax
    mov rdi, rax
    call pu_nonempty
    test rax, rax
    jz .model
    mov rdi, r15
    mov rsi, r13
    call json_clone
    mov [rbx + PS.resp_id], rax
.model:
    cmp qword [rbx + PS.resp_model], 0
    jne .choice
    JGET r12, "model"
    mov r13, rax
    mov rdi, rax
    call pu_nonempty
    test rax, rax
    jz .choice
    mov rdi, [rbx + PS.model]
    mov r14, rax
    push rdx
    push rdx
    LSTR rsi, rdx, "id"
    call json_get
    pop rdx
    pop rdx
    mov rdi, rax
    mov rsi, r14
    call json_is
    test eax, eax
    jnz .choice
    mov rdi, r15
    mov rsi, r13
    call json_clone
    mov [rbx + PS.resp_model], rax
.choice:
    JGET r12, "choices"
    mov rdi, rax
    call json_first
    mov [L(0)], rax
    JGET r12, "usage"
    test rax, rax
    jz .choice_usage
    cmp byte [rax + JN.type], JT_NULL
    jne .usage
.choice_usage:
    JGET [L(0)], "usage"
.usage:
    mov r13, rax
    mov rdi, rax
    call json_type
    cmp eax, JT_OBJ
    jne .reason
    mov rdi, r15
    mov rsi, r13
    mov rdx, [rbx + PS.model]
    call pu_usage_chat
    mov [rbx + PS.usage], rax
.reason:
    JGET [L(0)], "finish_reason"
    mov rdi, rax
    call pu_nonempty
    test rax, rax
    jz .delta
    mov r13, rax
    mov r14, rdx
    mov qword [rbx + PS.raw + BUF.len], 0
    lea rdi, [rbx + PS.raw]
    mov rsi, r13
    mov rdx, r14
    call buf_append
    mov rdi, r13
    mov rsi, r14
    lea rdx, [good_reasons]
    call one_of
    test eax, eax
    jnz .delta
    mov qword [rbx + PS.failreason + BUF.len], 0
    lea rdi, [rbx + PS.failreason]
    mov rsi, r13
    mov rdx, r14
    call buf_append
.delta:
    JGET [L(0)], "delta"
    mov [L(8)], rax
    JGET rax, "content"
    mov rdi, rax
    call pu_nonempty
    test rax, rax
    jz .reasoning
    mov r13, rax
    mov r14, rdx
    mov rdi, rbx
    mov esi, BK_TEXT
    call find_block
    test rax, rax
    jnz .text
    mov rdi, rbx
    mov esi, BK_TEXT
    call ps_block
    mov r12, rax
    LSTR rsi, rdx, "text_start"
    mov rcx, rax
    call start_block
    mov rax, r12
.text:
    mov r12, rax
    lea rdi, [rax + BLK.buf]
    mov rsi, r13
    mov rdx, r14
    call ps_join
    LSTR rsi, rdx, "text_delta"
    mov rcx, r12
    mov r8, r13
    mov r9, r14
    call delta_event
.reasoning:
    lea r12, [reasoning_fields]
.field:
    cmp byte [r12], 0
    je .calls
    mov rdi, r12
    call str_len
    mov r14, rax
    mov rdi, [L(8)]
    mov rsi, r12
    mov rdx, rax
    call json_get
    mov rdi, rax
    call pu_nonempty
    test rax, rax
    jnz .thought
    lea r12, [r12 + r14 + 1]
    jmp .field
.thought:
    mov [L(16)], rax
    mov [L(24)], rdx
    mov rsi, r12
    mov rdx, r14
    ; OpenCode Go takes "reasoning" back as "reasoning_content"
    mov [L(32)], rsi
    mov [L(40)], rdx
    STREQ [L(32)], [L(40)], "reasoning"
    jz .signed
    mov rax, [rbx + PS.provider + STR.ptr]
    mov rdx, [rbx + PS.provider + STR.len]
    STREQ rax, rdx, "opencode-go"
    jz .signed
    LSTR rax, rdx, "reasoning_content"
    mov [L(32)], rax
    mov [L(40)], rdx
.signed:
    mov rsi, [L(32)]
    mov rdx, [L(40)]
    call thinking
    mov r12, rax
    lea rdi, [rax + BLK.buf]
    mov rsi, [L(16)]
    mov rdx, [L(24)]
    call ps_join
    LSTR rsi, rdx, "thinking_delta"
    mov rcx, r12
    mov r8, [L(16)]
    mov r9, [L(24)]
    call delta_event
.calls:
    JGET [L(8)], "tool_calls"
    mov rdi, rax
    call json_first
    mov [L(16)], rax
.call:
    mov rsi, [L(16)]
    test rsi, rsi
    jz .details
    call tool_delta
    mov rax, [L(16)]
    mov rax, [rax + JN.next]
    mov [L(16)], rax
    jmp .call
.details:
    JGET [L(8)], "reasoning_details"
    mov rdi, rax
    call json_type
    cmp eax, JT_ARR
    jne .out
    JGET [L(8)], "reasoning_details"
    mov r12, [rax + JN.ptr]
.detail:
    test r12, r12
    jz .out
    mov rdi, r12
    call valid_detail
    test eax, eax
    jz .detail_next
    LSTR rsi, rdx, ""
    call thinking
    mov rsi, r12
    call add_detail
.detail_next:
    mov r12, [r12 + JN.next]
    jmp .detail
.out:
    xor eax, eax
    LEAVE

; tool_delta: rbx = PS*, rsi = one element of delta.tool_calls
PRIV tool_delta
    ENTER 80
    ; L(0) index, L(8) has index, L(16) id, L(24) id len, L(32) name, L(40) name len
    ; L(48) args, L(56) args len, L(64) is new
    mov r12, rsi
    lea r15, [rbx + PS.priv]
    JGET r12, "index"
    mov rdi, rax
    call pu_u64
    mov [L(0)], rax
    mov [L(8)], rdx
    JGET r12, "id"
    mov rdi, rax
    call pu_nonempty
    mov [L(16)], rax
    mov [L(24)], rdx
    JGET r12, "function"
    mov r13, rax
    JSTR r13, "name"
    mov [L(32)], rax
    mov [L(40)], rdx
    JSTR r13, "arguments"
    mov [L(48)], rax
    mov [L(56)], rdx
    ; the call it belongs to: by index, then by id, else a new one
    cmp qword [L(8)], 0
    je .by_id
    mov r14, [rbx + PS.blocks]
    mov rax, [L(0)]
.index:
    test r14, r14
    jz .by_id
    cmp qword [r14 + BLK.kind], BK_TOOL
    jne .index_next
    cmp [r14 + BLK.stream], rax
    je .found
.index_next:
    mov r14, [r14 + BLK.next]
    jmp .index
.by_id:
    cmp qword [L(24)], 0
    je .new
    mov r14, [rbx + PS.blocks]
.id:
    test r14, r14
    jz .new
    cmp qword [r14 + BLK.kind], BK_TOOL
    jne .id_next
    mov rdi, [r14 + BLK.id + STR.ptr]
    mov rsi, [r14 + BLK.id + STR.len]
    mov rdx, [L(16)]
    mov rcx, [L(24)]
    call str_eq
    test eax, eax
    jnz .found
.id_next:
    mov r14, [r14 + BLK.next]
    jmp .id
.new:
    mov rdi, rbx
    mov esi, BK_TOOL
    call ps_block
    mov r14, rax
    mov qword [L(64)], 1
    jmp .fill
.found:
    mov qword [L(64)], 0
.fill:
    cmp qword [L(8)], 0
    je .fill_id
    cmp qword [r14 + BLK.stream], -1
    jne .fill_id
    mov rax, [L(0)]
    mov [r14 + BLK.stream], rax
.fill_id:
    cmp qword [r14 + BLK.id + STR.len], 0
    jne .fill_name
    cmp qword [L(24)], 0
    je .fill_name
    mov rdi, r15
    mov rsi, [L(16)]
    mov rdx, [L(24)]
    call arena_dup
    mov [r14 + BLK.id + STR.ptr], rax
    mov [r14 + BLK.id + STR.len], rdx
.fill_name:
    cmp qword [r14 + BLK.name + STR.len], 0
    jne .start
    cmp qword [L(40)], 0
    je .start
    mov rdi, r15
    mov rsi, [L(32)]
    mov rdx, [L(40)]
    call arena_dup
    mov [r14 + BLK.name + STR.ptr], rax
    mov [r14 + BLK.name + STR.len], rdx
.start:
    cmp qword [L(64)], 0
    je .args
    mov rdi, rbx
    mov rsi, r14
    call ps_tool_start
.args:
    cmp qword [L(56)], 0
    je .none
    lea rdi, [r14 + BLK.buf]
    mov rsi, [L(48)]
    mov rdx, [L(56)]
    call ps_join
    jmp .emit
.none:
    LSTR rax, rdx, ""
    mov [L(48)], rax
.emit:
    LSTR rsi, rdx, "toolcall_delta"
    mov rcx, r14
    mov r8, [L(48)]
    mov r9, [L(56)]
    call delta_event
    LEAVE

; detail_field: the text a detail grows by.  in rdi = detail    out rax, rdx = key, or 0
PRIV detail_field
    push rbx
    JGET rdi, "type"
    mov rbx, rax
    PEQ rbx, "reasoning.summary"
    jz .text
    LSTR rax, rdx, "summary"
    jmp .out
.text:
    PEQ rbx, "reasoning.text"
    jz .none
    LSTR rax, rdx, "text"
    jmp .out
.none:
    xor eax, eax
    xor edx, edx
.out:
    pop rbx
    ret

; last_detail: in rbx = PS*     out rax = the last element or 0
PRIV last_detail
    mov rax, [rbx + PS.details]
    test rax, rax
    jz .out
    mov rax, [rax + JN.ptr]
    test rax, rax
    jz .out
.next:
    cmp qword [rax + JN.next], 0
    je .out
    mov rax, [rax + JN.next]
    jmp .next
.out:
    ret

; pc_sync: put the merged reasoning details into the thinking block.  in rdi = PS*
FUNC pc_sync
    ENTER 32
    mov rbx, rdi
    cmp qword [rbx + PS.details], 0
    je .out
    call last_detail
    test rax, rax
    jz .out
    mov r12, rax
    mov rdi, rax
    call detail_field
    test rax, rax
    jz .dump
    mov r13, rax
    mov r14, rdx
    lea rdi, [rbx + PS.priv]
    mov rsi, r12
    mov rdx, r13
    mov rcx, r14
    mov r8, [rbx + PS.dtext + BUF.ptr]
    mov r9, [rbx + PS.dtext + BUF.len]
    call json_set_str
.dump:
    mov rdi, rbx
    mov esi, BK_THINKING
    call find_block
    test rax, rax
    jz .out
    mov r12, rax
    mov qword [rax + BLK.sig + BUF.len], 0
    lea rdi, [rax + BLK.sig]
    mov rsi, [rbx + PS.details]
    call json_write
.out:
    LEAVE

; add_detail: chat_reasoning::append.  rbx = PS*, rsi = a valid detail
PRIV add_detail
    ENTER 48
    mov r12, rsi
    lea r15, [rbx + PS.priv]
    cmp qword [rbx + PS.details], 0
    jne .have
    mov rdi, r15
    call json_new_arr
    mov [rbx + PS.details], rax
.have:
    call last_detail
    mov r13, rax
    test rax, rax
    jz .push
    mov rdi, r12
    call detail_field
    mov [L(0)], rax
    mov [L(8)], rdx
    test rax, rax
    jz .flush
    JGET r13, "type"
    mov r14, rax
    JGET r12, "type"
    mov rdi, rax
    mov rsi, r14
    call pu_eq
    test eax, eax
    jz .flush
    ; merge
    mov rdi, r12
    mov rsi, [L(0)]
    mov rdx, [L(8)]
    call json_get_str
    lea rdi, [rbx + PS.dtext]
    mov rsi, rax
    call ps_join
    lea r14, [merge_keys]
.key:
    cmp byte [r14], 0
    je .out
    mov rdi, r14
    call str_len
    mov [L(16)], rax
    mov rdi, r13
    mov rsi, r14
    mov rdx, rax
    call json_get
    mov [L(24)], rax
    ; "format" and "signature" are missing when empty, the others when null
    cmp byte [r14], 'f'
    je .by_text
    cmp byte [r14], 's'
    je .by_text
    mov rdi, rax
    call json_type
    cmp eax, JT_NULL
    jne .key_next
    jmp .missing
.by_text:
    mov rdi, rax
    call pu_nonempty
    test rax, rax
    jnz .key_next
.missing:
    mov rdi, r12
    mov rsi, r14
    mov rdx, [L(16)]
    call json_get
    test rax, rax
    jz .key_next
    cmp byte [r14], 's'
    jne .copy
    mov rax, [L(0)]
    cmp byte [rax], 't'
    jne .key_next
    mov rdi, r12
    mov rsi, r14
    mov rdx, [L(16)]
    call json_get
.copy:
    mov rdi, r15
    mov rsi, rax
    call json_clone
    mov r8, rax
    mov rdi, r15
    mov rsi, r13
    mov rdx, r14
    mov rcx, [L(16)]
    call json_set
.key_next:
    add r14, [L(16)]
    inc r14
    jmp .key
.flush:
    ; the text gathered for the previous detail goes into it
    mov rdi, r13
    call detail_field
    test rax, rax
    jz .push
    mov [L(16)], rax
    mov [L(24)], rdx
    mov rdi, r15
    mov rsi, [rbx + PS.dtext + BUF.ptr]
    mov rdx, [rbx + PS.dtext + BUF.len]
    call pu_text
    mov r8, rax
    mov rdi, r15
    mov rsi, r13
    mov rdx, [L(16)]
    mov rcx, [L(24)]
    call json_set
.push:
    mov rdi, r15
    mov rsi, r12
    call json_clone
    mov r14, rax
    PUSHN [rbx + PS.details], r14
    mov qword [rbx + PS.dtext + BUF.len], 0
    mov rdi, r14
    call detail_field
    test rax, rax
    jz .out
    mov rdi, r14
    mov rsi, rax
    call json_get_str
    lea rdi, [rbx + PS.dtext]
    mov rsi, rax
    call ps_join
.out:
    LEAVE

; pc_finish: close the blocks and say how the reply ended.  in rdi = PS*
; out rax = 0, or -E_MSG
FUNC pc_finish
    ENTER
    mov rbx, rdi
    call pc_sync
    mov r12, [rbx + PS.blocks]
    xor r13d, r13d                  ; tool calls
.end:
    test r12, r12
    jz .reason
    mov rdi, rbx
    mov rsi, r12
    call ps_end
    cmp qword [r12 + BLK.kind], BK_TOOL
    jne .next
    mov r13d, 1
    lea rdi, [rbx + PS.ev]
    mov rsi, [r12 + BLK.buf + BUF.ptr]
    mov rdx, [r12 + BLK.buf + BUF.len]
    call pu_cut_off
    test eax, eax
    jz .next
    or qword [rbx + PS.flags], PF_CUTOFF
.next:
    mov r12, [r12 + BLK.next]
    jmp .end
.reason:
    cmp qword [rbx + PS.raw + BUF.len], 0
    je .none
    mov rdi, [rbx + PS.raw + BUF.ptr]
    mov rsi, [rbx + PS.raw + BUF.len]
    mov rdx, [rbx + PS.failreason + BUF.ptr]
    mov rcx, [rbx + PS.failreason + BUF.len]
    call str_eq
    test eax, eax
    jnz .bad
    mov rax, [rbx + PS.raw + BUF.ptr]
    mov [rbx + PS.success + STR.ptr], rax
    mov rax, [rbx + PS.raw + BUF.len]
    mov [rbx + PS.success + STR.len], rax
    jmp .good
.bad:
    ERRF "Provider finish_reason: %s", qword [rbx + PS.raw + BUF.ptr], qword [rbx + PS.raw + BUF.len]
    LEAVE
.none:
    JGET [rbx + PS.model], "compat"
    JGET rax, "supportsFinishReason"
    mov rdi, rax
    mov esi, 1
    call json_bool
    test eax, eax
    jz .assume
    ERRF "Stream ended without finish_reason"
    LEAVE
.assume:
    LSTR rax, rdx, "stop"
    test r13d, r13d
    jz .assumed
    LSTR rax, rdx, "tool_calls"
.assumed:
    mov [rbx + PS.success + STR.ptr], rax
    mov [rbx + PS.success + STR.len], rdx
.good:
    xor eax, eax
    LEAVE

section .rodata
legacy_providers: db "deepseek",0,"moonshotai",0,"moonshotai-cn",0,"cloudflare-ai-gateway",0,"together",0,"nvidia",0,"ant-ling",0,"zai",0,"zai-coding-cn",0,0
legacy_hosts: db "chutes.ai",0,"api.moonshot.",0,"gateway.ai.cloudflare.com",0,"api.together.ai",0,"api.together.xyz",0,"integrate.api.nvidia.com",0,"api.ant-ling.com",0,"api.z.ai",0,"open.bigmodel.cn",0,0
other_providers: db "xai",0,"cerebras",0,"opencode",0,"cloudflare-workers-ai",0,0
other_hosts: db "api.x.ai",0,"cerebras.ai",0,"opencode.ai",0,"api.cloudflare.com",0,0
short_providers: db "together",0,"cloudflare-workers-ai",0,"cloudflare-ai-gateway",0,"nvidia",0,"ant-ling",0,0
short_hosts: db "api.together.ai",0,"api.together.xyz",0,"api.cloudflare.com",0,"gateway.ai.cloudflare.com",0,"integrate.api.nvidia.com",0,"api.ant-ling.com",0,0
no_effort: db "moonshotai",0,"moonshotai-cn",0,"nvidia",0,"together",0,"zai",0,"xai",0,0
good_reasons: db "stop",0,"end",0,"length",0,"function_call",0,"tool_calls",0,0
reasoning_fields: db "reasoning_content",0,"reasoning",0,"reasoning_text",0,0
merge_keys: db "id",0,"index",0,"format",0,"signature",0,0
