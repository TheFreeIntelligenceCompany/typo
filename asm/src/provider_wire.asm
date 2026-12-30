; The history a request is built from: session_message::decode, then tool_history.rs
; (repair and prepare), over Pi messages.
%include "inc/typo.inc"
%include "src/provider.inc"

section .text

%macro PUSHN 2                      ; array, node (both not rsi/rdi)
    mov rsi, %2
    mov rdi, %1
    call json_push
%endmacro

; decode: one Pi message. rbx = ARENA*, rsi = message   out rax = wire message, or 0
PRIV decode
    ENTER 80
    ; L(0) parts, L(8) calls, L(16) message
    mov r12, rsi
    mov [L(16)], rsi
    JGET r12, "role"
    mov r13, rax                    ; role
    PEQ r13, "assistant"
    jz .blocks
    JGET r12, "stopReason"
    mov r14, rax
    PEQ r14, "aborted"
    jnz .skip
    PEQ r14, "error"
    jnz .skip
.blocks:
    mov rdi, rbx
    call json_new_arr
    mov [L(0)], rax
    mov rdi, rbx
    call json_new_arr
    mov [L(8)], rax
    ; text and reasoning gathered in buffers
    lea rdi, [L(24)]
    mov esi, 48
    call mem_zero                   ; L(24) text BUF, L(48) reasoning BUF
    JGET r12, "content"
    mov r14, rax
    mov rdi, rax
    call json_str
    test rax, rax
    jz .children
    lea rdi, [L(24)]
    mov rsi, rax
    call buf_append
.children:
    mov rdi, r14
    call json_first
    mov r15, rax
.block:
    test r15, r15
    jz .build
    JGET r15, "type"
    mov r14, rax
    PEQ r14, "thinking"
    jz .not_thinking
    JSTR r15, "thinking"
    lea rdi, [L(48)]
    mov rsi, rax
    call buf_append
    jmp .block_next
.not_thinking:
    PEQ r14, "text"
    jz .not_text
    JSTR r15, "text"
    lea rdi, [L(24)]
    mov rsi, rax
    call buf_append
    mov rdi, rbx
    mov rsi, r15
    call json_clone
    mov r14, rax
    PUSHN [L(0)], r14
    jmp .block_next
.not_text:
    PEQ r14, "image"
    jz .not_image
    ; "data:<mime>;base64,<data>"
    JSTR r15, "mimeType"
    mov r13, rax
    mov r14, rdx
    JSTR r15, "data"
    mov rcx, rax
    mov r8, rdx
    mov rdi, rbx
    mov rsi, r13
    mov rdx, r14
    call data_url
    mov r13, rax
    mov r14, rdx
    mov rdi, rbx
    call json_new_obj
    mov [L(72)], rax
    JSETS rbx, [L(72)], "url", r13, r14
    mov rdi, rbx
    call json_new_obj
    mov r14, rax
    JSETL rbx, r14, "type", "image_url"
    JSETN rbx, r14, "image_url", [L(72)]
    PUSHN [L(0)], r14
    ; the role again
    JGET r12, "role"
    mov r13, rax
    jmp .block_next
.not_image:
    PEQ r14, "toolCall"
    jz .block_next
    mov rdi, rbx
    call json_new_obj
    mov r14, rax                    ; function
    JGET r15, "name"
    JSETC rbx, r14, "name", rax
    JGET r15, "arguments"
    mov rdi, rbx
    mov rsi, rax
    call pu_dump
    JSETS rbx, r14, "arguments", rax, rdx
    mov [L(72)], r14
    mov rdi, rbx
    call json_new_obj
    mov r14, rax
    JSETL rbx, r14, "type", "function"
    JGET r15, "id"
    JSETC rbx, r14, "id", rax
    JSETN rbx, r14, "function", [L(72)]
    PUSHN [L(8)], r14
.block_next:
    mov r15, [r15 + JN.next]
    jmp .block
.build:
    mov rdi, rbx
    call json_new_obj
    mov r14, rax                    ; the wire message
    PEQ r13, "user"
    jnz .user
    PEQ r13, "custom"
    jnz .user
    PEQ r13, "branchSummary"
    jnz .summary
    PEQ r13, "compactionSummary"
    jnz .summary
    PEQ r13, "bashExecution"
    jnz .bash
    PEQ r13, "system"
    jnz .system
    PEQ r13, "assistant"
    jnz .assistant
    PEQ r13, "toolResult"
    jnz .result
    jmp .free_skip
.user:
    JSETL rbx, r14, "role", "user"
    JGET r12, "content"
    mov rdi, rax
    call json_type
    cmp eax, JT_ARR
    jne .user_text
    JSETN rbx, r14, "content", [L(0)]
    jmp .done
.user_text:
    PEQ r13, "custom"
    jnz .text_block
    JSETD rbx, r14, "content", [L(24) + BUF.ptr], [L(24) + BUF.len]
    jmp .done
.text_block:
    mov rsi, [L(24) + BUF.ptr]
    mov rdx, [L(24) + BUF.len]
    mov rdi, rbx
    call one_text_block
    JSETN rbx, r14, "content", rax
    jmp .done
.summary:
    JSETL rbx, r14, "role", "user"
    mov qword [L(24) + BUF.len], 0
    PEQ r13, "branchSummary"
    jz .compaction
    lea rdi, [L(24)]
    LSTR rsi, rdx, "The following is a summary of a branch that this conversation came back from:", 10, 10, "<summary>", 10
    call buf_append
    JSTR r12, "summary"
    lea rdi, [L(24)]
    mov rsi, rax
    call buf_append
    lea rdi, [L(24)]
    LSTR rsi, rdx, "</summary>"
    call buf_append
    jmp .text_block
.compaction:
    lea rdi, [L(24)]
    LSTR rsi, rdx, "The conversation history before this point was compacted into the following summary:", 10, 10, "<summary>", 10
    call buf_append
    JSTR r12, "summary"
    lea rdi, [L(24)]
    mov rsi, rax
    call buf_append
    lea rdi, [L(24)]
    LSTR rsi, rdx, 10, "</summary>"
    call buf_append
    jmp .text_block
.bash:
    JGET r12, "excludeFromContext"
    mov rdi, rax
    xor esi, esi
    call json_bool
    test eax, eax
    jnz .free_skip
    JSETL rbx, r14, "role", "user"
    mov qword [L(24) + BUF.len], 0
    JSTR r12, "command"
    mov r13, rax
    mov r15, rdx
    lea rdi, [L(24)]
    BFMT rdi, "Ran `%s`", r13, r15
    lea rdi, [L(24)]
    mov sil, 10
    call buf_byte
    JSTR r12, "output"
    mov r13, rax
    mov r15, rdx
    test rdx, rdx
    jnz .output
    lea rdi, [L(24)]
    LSTR rsi, rdx, "(no output)"
    call buf_append
    jmp .cancelled
.output:
    lea rdi, [L(24)]
    LSTR rsi, rdx, "```", 10
    call buf_append
    lea rdi, [L(24)]
    mov rsi, r13
    mov rdx, r15
    call buf_append
    lea rdi, [L(24)]
    LSTR rsi, rdx, 10, "```"
    call buf_append
.cancelled:
    JGET r12, "cancelled"
    mov rdi, rax
    xor esi, esi
    call json_bool
    test eax, eax
    jz .code
    lea rdi, [L(24)]
    LSTR rsi, rdx, 10, 10, "(command cancelled)"
    call buf_append
    jmp .truncated
.code:
    JGET r12, "exitCode"
    mov rdi, rax
    call json_i64
    test edx, edx
    jz .truncated
    test rax, rax
    jz .truncated
    mov r13, rax
    lea rdi, [L(24)]
    LSTR rsi, rdx, 10, 10, "Command exited with code "
    call buf_append
    lea rdi, [L(24)]
    mov rsi, r13
    call buf_i64
.truncated:
    JGET r12, "truncated"
    mov rdi, rax
    xor esi, esi
    call json_bool
    test eax, eax
    jz .text_block
    JSTR r12, "fullOutputPath"
    test rax, rax
    jz .text_block
    mov r13, rax
    mov r15, rdx
    lea rdi, [L(24)]
    mov sil, 10
    call buf_byte
    lea rdi, [L(24)]
    mov sil, 10
    call buf_byte
    lea rdi, [L(24)]
    BFMT rdi, "[Output truncated. Full output: %s]", r13, r15
    jmp .text_block
.system:
    JSETL rbx, r14, "role", "system"
    mov qword [L(24) + BUF.len], 0
    lea rdi, [L(24)]
    mov rsi, r12
    call system_text
    ; the sections follow the content
    JGET r12, "sections"
    mov rdi, rax
    call json_first
    mov r15, rax
.section:
    test r15, r15
    jz .system_done
    mov rdi, r15
    call pu_nonempty
    test rax, rax
    jz .section_next
    mov r13, rax
    mov [L(72)], rdx
    cmp qword [L(24) + BUF.len], 0
    je .first_section
    lea rdi, [L(24)]
    LSTR rsi, rdx, 10, 10
    call buf_append
.first_section:
    lea rdi, [L(24)]
    mov rsi, r13
    mov rdx, [L(72)]
    call buf_append
.section_next:
    mov r15, [r15 + JN.next]
    jmp .section
.system_done:
    JSETD rbx, r14, "content", [L(24) + BUF.ptr], [L(24) + BUF.len]
    jmp .done
.assistant:
    JSETL rbx, r14, "role", "assistant"
    JSETD rbx, r14, "content", [L(24) + BUF.ptr], [L(24) + BUF.len]
    JGET r12, "endTurn"
    test rax, rax
    jz .source
    cmp byte [rax + JN.type], JT_NULL
    je .source
    JSETC rbx, r14, "endTurn", rax
.source:
    mov rdi, rbx
    call json_new_obj
    mov r15, rax
    JGET r12, "api"
    JSETC rbx, r15, "api", rax
    JGET r12, "provider"
    JSETC rbx, r15, "provider", rax
    JGET r12, "model"
    JSETC rbx, r15, "model", rax
    JGET r12, "content"
    JSETC rbx, r15, "blocks", rax
    JGET r12, "providerThinkingLevel"
    mov r13, rax
    mov rdi, rax
    call json_str
    test rax, rax
    jz .sourced
    JSETC rbx, r15, "providerThinkingLevel", r13
.sourced:
    JSETN rbx, r14, "_sourceBlocks", r15
    cmp qword [L(48) + BUF.len], 0
    je .calls
    JSETD rbx, r14, "reasoning", [L(48) + BUF.ptr], [L(48) + BUF.len]
.calls:
    mov rax, [L(8)]
    cmp qword [rax + JN.len], 0
    je .done
    JSETN rbx, r14, "tool_calls", [L(8)]
    jmp .done
.result:
    JSETL rbx, r14, "role", "tool"
    JGET r12, "isError"
    JSETC rbx, r14, "is_error", rax
    JGET r12, "toolCallId"
    JSETC rbx, r14, "tool_call_id", rax
    JGET r12, "toolName"
    JSETC rbx, r14, "name", rax
    JGET r12, "content"
    mov rdi, rax
    call json_type
    cmp eax, JT_ARR
    jne .result_text
    JSETN rbx, r14, "content", [L(0)]
    jmp .done
.result_text:
    JSETD rbx, r14, "content", [L(24) + BUF.ptr], [L(24) + BUF.len]
.done:
    lea rdi, [L(24)]
    call buf_free
    lea rdi, [L(48)]
    call buf_free
    mov rax, r14
    LEAVE
.free_skip:
    lea rdi, [L(24)]
    call buf_free
    lea rdi, [L(48)]
    call buf_free
.skip:
    xor eax, eax
    LEAVE

; data_url: in rdi = ARENA*, rsi, rdx = mime, rcx, r8 = data   out rax, rdx = data: URL
PRIV data_url
    ENTER BUF_size
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    mov r14, rcx
    mov r15, r8
    lea rdi, [L(0)]
    mov esi, BUF_size
    call mem_zero
    lea rdi, [L(0)]
    BFMT rdi, "data:%s;base64,%s", r12, r13, r14, r15
    mov rdi, rbx
    lea rsi, [L(0)]
    call buf_dup
    mov r12, rax
    mov r13, rdx
    lea rdi, [L(0)]
    call buf_free
    mov rax, r12
    mov rdx, r13
    LEAVE

; one_text_block: [{type:"text", text}].  in rdi = ARENA*, rsi, rdx = text (copied)
PRIV one_text_block
    ENTER
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    mov rdi, rbx
    call json_new_obj
    mov r14, rax
    JSETL rbx, r14, "type", "text"
    JSETD rbx, r14, "text", r12, r13
    mov rdi, rbx
    call json_new_arr
    mov r12, rax
    PUSHN r12, r14
    mov rax, r12
    LEAVE

; system_text: append the content of a system message: its text, or its text parts.
; in rdi = BUF*, rsi = message
PRIV system_text
    ENTER
    mov rbx, rdi
    JGET rsi, "content"
    mov r12, rax
    mov rdi, rax
    call json_str
    test rax, rax
    jz .parts
    mov rdi, rbx
    mov rsi, rax
    call buf_append
    LEAVE
.parts:
    mov rdi, r12
    call json_first
    mov r12, rax
    xor r13d, r13d
.part:
    test r12, r12
    jz .out
    JGET r12, "type"
    PEQ rax, "text"
    jz .next
    JSTR r12, "text"
    test rax, rax
    jz .next
    mov r14, rax
    mov r15, rdx
    test r13d, r13d
    jz .first
    mov rdi, rbx
    mov sil, 10
    call buf_byte
.first:
    mov r13d, 1
    mov rdi, rbx
    mov rsi, r14
    mov rdx, r15
    call buf_append
.next:
    mov r12, [r12 + JN.next]
    jmp .part
.out:
    LEAVE

; pw_images: filter_images: images replaced by a note where the model cannot take them.
; in rdi = ARENA*, rsi = content, edx = vision, ecx = images blocked, r8d = a tool result
; out rax = content (the same node when nothing changes)
FUNC pw_images
    ENTER 32
    mov rbx, rdi
    mov r12, rsi
    test ecx, ecx
    jnz .look
    test edx, edx
    jnz .same
.look:
    mov [L(0)], rcx
    mov [L(8)], r8
    mov rdi, r12
    call json_first
    mov r13, rax
.scan:
    test r13, r13
    jz .same
    mov rdi, r13
    call is_image
    test eax, eax
    jnz .filter
    mov r13, [r13 + JN.next]
    jmp .scan
.same:
    mov rax, r12
    LEAVE
.filter:
    lea r14, [n_blocked]
    mov r15d, n_blocked_len
    cmp qword [L(0)], 0
    jne .noted
    lea r14, [n_tool]
    mov r15d, n_tool_len
    cmp qword [L(8)], 0
    jne .noted
    lea r14, [n_user]
    mov r15d, n_user_len
.noted:
    mov rdi, rbx
    call json_new_arr
    mov [L(16)], rax
    mov qword [L(24)], 0            ; the last was the note
    mov rdi, r12
    call json_first
    mov r13, rax
.part:
    test r13, r13
    jz .done
    mov rdi, r13
    call is_image
    test eax, eax
    jz .other
    cmp qword [L(24)], 0
    jne .image_done
    mov rdi, rbx
    call json_new_obj
    mov r12, rax
    JSETL rbx, r12, "type", "text"
    JSETS rbx, r12, "text", r14, r15
    PUSHN [L(16)], r12
.image_done:
    mov qword [L(24)], 1
    jmp .next
.other:
    JGET r13, "text"
    mov rdi, rax
    mov rsi, r14
    mov rdx, r15
    call json_is
    mov [L(24)], rax
    mov rdi, rbx
    mov rsi, r13
    call json_clone
    PUSHN [L(16)], rax
.next:
    mov r13, [r13 + JN.next]
    jmp .part
.done:
    mov rax, [L(16)]
    LEAVE

; is_image: in rdi = part   out eax
PRIV is_image
    push rbx
    JGET rdi, "type"
    mov rbx, rax
    PEQ rbx, "image_url"
    jnz .out
    PEQ rbx, "image"
.out:
    pop rbx
    ret

; append_safe: id characters a provider accepts, one '_' per other UTF-16 unit.
; in rdi = BUF*, rsi, rdx = text, ecx = most units, r8d = 1: also '.' and ':',
;    r9d = 1: one '_' per character instead of per unit
PRIV append_safe
    ENTER 32
    mov rbx, rdi
    mov r12, rsi
    lea r13, [rsi + rdx]
    mov r14d, ecx
    mov [L(0)], r8
    mov [L(8)], r9
.next:
    cmp r12, r13
    jae .out
    test r14, r14
    jz .out
    movzx eax, byte [r12]
    mov r15d, 1                     ; bytes
    cmp eax, 0x80
    jae .wide
    mov ecx, eax
    or ecx, 32
    sub ecx, 'a'
    cmp ecx, 26
    jb .keep
    mov ecx, eax
    sub ecx, '0'
    cmp ecx, 10
    jb .keep
    cmp eax, '_'
    je .keep
    cmp eax, '-'
    je .keep
    cmp qword [L(0)], 0
    je .other
    cmp eax, '.'
    je .keep
    cmp eax, ':'
    je .keep
    jmp .other
.wide:
    mov r15d, 2
    cmp eax, 0xe0
    jb .other
    mov r15d, 3
    cmp eax, 0xf0
    jb .other
    mov r15d, 4
    cmp qword [L(8)], 0
    jne .other
    mov rdi, rbx
    mov sil, '_'
    call buf_byte
    dec r14
    jz .out
.other:
    mov eax, '_'
.keep:
    mov rdi, rbx
    mov esi, eax
    call buf_byte
    add r12, r15
    dec r14
    jmp .next
.out:
    LEAVE

; pw_tool_name: a tool name every API takes. in rdi = ARENA*, rsi = name node,
; edx = 1 for Google   out rax, rdx
FUNC pw_tool_name
    ENTER BUF_size
    mov rbx, rdi
    mov r14d, edx
    mov r12, rsi
    lea rdi, [L(0)]
    mov esi, BUF_size
    call mem_zero
    mov rdi, r12
    call json_str
    mov rsi, rax
    lea rdi, [L(0)]
    mov ecx, 64
    mov eax, 128
    test r14d, r14d
    cmovnz ecx, eax
    mov r8d, r14d
    mov r9d, 1
    call append_safe
    cmp qword [L(0) + BUF.len], 0
    jne .dup
    lea rdi, [L(0)]
    LSTR rsi, rdx, "invalid_tool"
    call buf_append
.dup:
    mov rdi, rbx
    lea rsi, [L(0)]
    call buf_dup
    mov r12, rax
    mov r13, rdx
    lea rdi, [L(0)]
    call buf_free
    mov rax, r12
    mov rdx, r13
    LEAVE

; hash8: append "_" and the first 8 characters of the hash of the whole id
; in rdi = BUF* out, rsi, rdx = id, rcx = BUF* scratch
PRIV hash8
    ENTER
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    mov r14, rcx
    mov qword [r14 + BUF.len], 0
    mov rdi, r12
    mov rsi, r13
    mov rdx, r14
    call pu_hash
    mov rdi, rbx
    mov sil, '_'
    call buf_byte
    mov rdx, [r14 + BUF.len]
    mov eax, 8
    cmp rdx, 8
    cmova rdx, rax
    mov rdi, rbx
    mov rsi, [r14 + BUF.ptr]
    call buf_append
    LEAVE

; fit_part: append fit(safe_chars(s), 64, s), with trailing '_' dropped when r8d = 1.
; in rdi = BUF* out, rsi, rdx = s, rcx = BUF* scratch
PRIV fit_part
    ENTER 16
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    mov r14, rcx
    mov [L(0)], r8
    mov r15, [rbx + BUF.len]        ; where this part starts
    mov rdi, rbx
    mov rsi, r12
    mov rdx, r13
    mov rcx, -1
    xor r8d, r8d
    xor r9d, r9d
    call append_safe
    mov rax, [rbx + BUF.len]
    sub rax, r15
    cmp rax, 64
    jbe .trim
    lea rax, [r15 + 64 - 9]
    mov [rbx + BUF.len], rax
    mov rdi, rbx
    mov rsi, r12
    mov rdx, r13
    mov rcx, r14
    call hash8
.trim:
    cmp qword [L(0)], 0
    je .out
.strip:
    mov rax, [rbx + BUF.len]
    cmp rax, r15
    jbe .out
    mov rcx, [rbx + BUF.ptr]
    cmp byte [rcx + rax - 1], '_'
    jne .out
    dec qword [rbx + BUF.len]
    jmp .strip
.out:
    LEAVE

%macro IS 2                         ; node, "text"
    PEQ %1, %2
%endmacro

; normalize: the id as the target model accepts it.
; in rdi = ARENA*, rsi = id node, rdx = model, rcx = source (_sourceBlocks)
; out rax, rdx = new id
PRIV normalize
    ENTER 144
    ; L(0) out BUF, L(24) scratch BUF, L(48) model, L(56) source, L(64) id, L(72) len
    ; L(80) api, L(88) pipe, L(96) provider
    mov rbx, rdi
    mov [L(48)], rdx
    mov [L(56)], rcx
    mov r12, rsi
    lea rdi, [L(0)]
    mov esi, 48
    call mem_zero
    mov rdi, r12
    call json_str
    mov [L(64)], rax
    mov [L(72)], rdx
    mov r12, rax
    mov r13, rdx
    mov rdi, rax
    mov rsi, rdx
    mov dl, '|'
    call str_find_byte
    mov [L(88)], rax
    mov rax, [L(48)]
    JGET rax, "api"
    mov [L(80)], rax
    mov rax, [L(48)]
    JGET rax, "provider"
    mov [L(96)], rax
    mov r14, [L(80)]
    IS r14, "openai-responses"
    jnz .responses
    IS r14, "openai-codex-responses"
    jnz .responses
    IS r14, "azure-openai-responses"
    jnz .responses
    IS r14, "anthropic-messages"
    jnz .simple
    IS r14, "bedrock-converse-stream"
    jnz .simple
    IS r14, "google-generative-ai"
    jnz .google
    IS r14, "google-vertex"
    jnz .google
    cmp qword [L(88)], 0
    jge .piped
    mov r14, [L(96)]
    IS r14, "openai"
    jz .same
    ; fit(id, 40, id)
    mov rdi, r12
    mov rsi, r13
    call pu_u16len
    cmp rax, 40
    jbe .same
    mov rdi, r12
    mov rsi, r13
    mov edx, 40 - 9
    call pu_u16take
    lea rdi, [L(0)]
    mov rsi, r12
    mov rdx, rax
    call buf_append
    lea rdi, [L(0)]
    mov rsi, r12
    mov rdx, r13
    lea rcx, [L(24)]
    call hash8
    jmp .built
.google:
    ; only some Google models want ids at all
    mov rax, [L(48)]
    JSTR rax, "id"
    mov r14, rax
    mov r15, rdx
    mov rdi, rax
    mov rsi, rdx
    LSTR rdx, rcx, "claude-"
    call str_starts
    test eax, eax
    jnz .simple
    mov rdi, r14
    mov rsi, r15
    LSTR rdx, rcx, "gpt-oss-"
    call str_starts
    test eax, eax
    jz .same
.simple:
    lea rdi, [L(0)]
    mov rsi, r12
    mov rdx, r13
    lea rcx, [L(24)]
    xor r8d, r8d
    call fit_part
    jmp .built
.responses:
    mov r14, [L(96)]
    cmp qword [L(88)], 0
    jl .whole_part
    IS r14, "openai"
    jnz .pair
    IS r14, "openai-codex"
    jnz .pair
    IS r14, "opencode"
    jnz .pair
    IS r14, "azure-openai-responses"
    jnz .pair
.whole_part:
    lea rdi, [L(0)]
    mov rsi, r12
    mov rdx, r13
    lea rcx, [L(24)]
    mov r8d, 1
    call fit_part
    jmp .built
.pair:
    ; call|item
    lea rdi, [L(0)]
    mov rsi, r12
    mov rdx, [L(88)]
    lea rcx, [L(24)]
    mov r8d, 1
    call fit_part
    lea rdi, [L(0)]
    mov sil, '|'
    call buf_byte
    mov rax, [L(88)]
    lea r14, [r12 + rax + 1]        ; item
    mov r15, r13
    sub r15, rax
    dec r15
    mov rax, [L(56)]
    JGET rax, "api"
    mov rdi, rax
    mov rsi, [L(80)]
    call pu_eq
    test eax, eax
    jz .foreign
    mov rax, [L(56)]
    JGET rax, "provider"
    mov rdi, rax
    mov rsi, [L(96)]
    call pu_eq
    test eax, eax
    jz .foreign
    mov rdi, r14
    mov rsi, r15
    LSTR rdx, rcx, "fc_"
    call str_starts
    test eax, eax
    jz .prefixed
    lea rdi, [L(0)]
    mov rsi, r14
    mov rdx, r15
    lea rcx, [L(24)]
    mov r8d, 1
    call fit_part
    jmp .built
.foreign:
    lea rdi, [L(0)]
    LSTR rsi, rdx, "fc_"
    call buf_append
    mov rdi, r14
    mov rsi, r15
    lea rdx, [L(0)]
    call pu_hash
    jmp .built
.prefixed:
    mov rdi, rbx
    mov rsi, r15
    add rsi, 4
    call arena_alloc
    mov word [rax], "fc"
    mov byte [rax + 2], '_'
    mov [L(104)], rax
    lea rdi, [rax + 3]
    mov rsi, r14
    mov rdx, r15
    call mem_copy
    lea rdi, [L(0)]
    mov rsi, [L(104)]
    lea rdx, [r15 + 3]
    lea rcx, [L(24)]
    mov r8d, 1
    call fit_part
    jmp .built
.piped:
    ; call and item, 41 safe characters each; more than 40 together: hashed
    lea rdi, [L(0)]
    mov rsi, r12
    mov rdx, [L(88)]
    mov ecx, 41
    xor r8d, r8d
    xor r9d, r9d
    call append_safe
    mov r14, [L(0) + BUF.len]       ; length of the call part
    mov rax, [L(88)]
    inc rax
    cmp rax, r13
    jae .combined
    lea rdi, [L(0)]
    mov sil, '_'
    call buf_byte
    mov rax, [L(88)]
    lea rsi, [r12 + rax + 1]
    mov rdx, r13
    sub rdx, rax
    dec rdx
    lea rdi, [L(0)]
    mov ecx, 41
    xor r8d, r8d
    xor r9d, r9d
    call append_safe
.combined:
    cmp qword [L(0) + BUF.len], 40
    jbe .built
    mov eax, 39 - 8
    cmp r14, rax
    cmova r14, rax
    mov [L(0) + BUF.len], r14
    lea rdi, [L(0)]
    mov rsi, r12
    mov rdx, r13
    lea rcx, [L(24)]
    call hash8
.built:
    mov rdi, rbx
    lea rsi, [L(0)]
    call buf_dup
    mov r12, rax
    mov r13, rdx
    jmp .free
.same:
    mov r12, [L(64)]
    mov r13, [L(72)]
.free:
    lea rdi, [L(0)]
    call buf_free
    lea rdi, [L(24)]
    call buf_free
    mov rax, r12
    mov rdx, r13
    LEAVE

; calls of the last assistant message that wait for their results
struc OPEN
    .rec    resq 2              ; the id as recorded
    .id     resq 2              ; the id that is sent
    .name   resq 2
    .used   resq 1
endstruc

; differs: is member key of obj anything but this text?
; in rdi = obj, rsi, rdx = key, rcx, r8 = text   out eax
PRIV differs
    ENTER
    mov r12, rcx
    mov r13, r8
    call json_get
    mov rdi, rax
    mov rsi, r12
    mov rdx, r13
    call json_is
    xor eax, 1
    LEAVE

; repair: in rbx = ARENA*, r12 = wire array (changed in place), r13 = model,
; r14 = 1 when the model uses the Responses API
PRIV repair
    ENTER 160
    ; L(0) seen (object), L(8) open array, L(16) open count, L(24) previous message
    ; L(32) call, L(40) index, L(48..) work
    mov rdi, rbx
    call json_new_obj
    mov [L(0)], rax
    mov qword [L(8)], 0
    mov qword [L(16)], 0
    mov qword [L(24)], 0
    mov r15, [r12 + JN.ptr]
.message:
    test r15, r15
    jz .out
    JGET r15, "role"
    mov [L(48)], rax
    PEQ rax, "assistant"
    jnz .assistant
    mov rax, [L(48)]
    PEQ rax, "tool"
    jnz .tool
    mov rax, [L(48)]
    PEQ rax, "user"
    jz .keep
    mov qword [L(16)], 0
    jmp .keep
.assistant:
    mov qword [L(16)], 0
    JGET r15, "tool_calls"
    mov [L(56)], rax
    test rax, rax
    jz .keep
    mov rdi, rax
    call json_len
    test rax, rax
    jz .keep
    imul rsi, rax, OPEN_size
    mov rdi, rbx
    call arena_alloc
    mov [L(8)], rax
    mov rax, [L(56)]
    mov rax, [rax + JN.ptr]
    mov [L(32)], rax
.call:
    mov rax, [L(32)]
    test rax, rax
    jz .source
    JSTR rax, "id"
    mov [L(64)], rax                ; recorded
    mov [L(72)], rdx
    mov [L(80)], rdx                ; head length
    test r14, r14
    jz .headed
    mov rdi, rax
    mov rsi, rdx
    mov dl, '|'
    call str_find_byte
    test rax, rax
    js .headed
    mov [L(80)], rax
.headed:
    mov rax, [L(64)]
    mov [L(88)], rax                ; base
    mov rax, [L(80)]
    mov [L(96)], rax
    test rax, rax
    jnz .unique
    lea rax, [s_repair]
    mov [L(88)], rax
    mov qword [L(96)], s_repair_len
.unique:
    mov rdi, rbx
    mov rsi, [L(88)]
    mov rdx, [L(96)]
    call arena_dup
    mov [L(104)], rax               ; unique
    mov [L(112)], rdx
    mov qword [L(120)], 1           ; copy
.seen:
    mov rdi, [L(0)]
    mov rsi, [L(104)]
    mov rdx, [L(112)]
    call json_get
    test rax, rax
    jz .fresh
    inc qword [L(120)]
    ; base_copy
    mov rdi, rbx
    mov rsi, [L(96)]
    add rsi, 32
    call arena_alloc
    mov [L(104)], rax
    mov rdi, rax
    mov rsi, [L(88)]
    mov rdx, [L(96)]
    call mem_copy
    lea rdi, [L(128)]
    mov rsi, [L(120)]
    call u64_text
    mov [L(128) + 24], rdx
    mov rdi, [L(104)]
    add rdi, [L(96)]
    mov byte [rdi], '_'
    inc rdi
    mov rsi, rax
    call mem_copy
    mov rax, [L(96)]
    add rax, [L(128) + 24]
    inc rax
    mov [L(112)], rax
    jmp .seen
.fresh:
    mov rdi, rbx
    call json_new_null
    mov r8, rax
    mov rdi, rbx
    mov rsi, [L(0)]
    mov rdx, [L(104)]
    mov rcx, [L(112)]
    call json_set
    ; id = unique + the item half
    mov rax, [L(112)]
    add rax, [L(72)]
    sub rax, [L(80)]
    mov [L(128)], rax               ; id length
    mov rdi, rbx
    lea rsi, [rax + 1]
    call arena_alloc
    mov [L(136)], rax
    mov rdi, rax
    mov rsi, [L(104)]
    mov rdx, [L(112)]
    call mem_copy
    mov rdi, [L(136)]
    add rdi, [L(112)]
    mov rsi, [L(64)]
    add rsi, [L(80)]
    mov rdx, [L(72)]
    sub rdx, [L(80)]
    call mem_copy
    ; the entry
    mov rax, [L(16)]
    imul rax, rax, OPEN_size
    add rax, [L(8)]
    mov [L(144)], rax
    mov rcx, [L(64)]
    mov [rax + OPEN.rec], rcx
    mov rcx, [L(72)]
    mov [rax + OPEN.rec + 8], rcx
    mov rcx, [L(136)]
    mov [rax + OPEN.id], rcx
    mov rcx, [L(128)]
    mov [rax + OPEN.id + 8], rcx
    mov qword [rax + OPEN.used], 0
    mov rax, [L(32)]
    JGET rax, "function"
    mov [L(152)], rax
    JGET rax, "name"
    mov rsi, rax
    mov rdi, rbx
    xor edx, edx                    ; Google keeps '.' and ':'
    push rsi
    push rsi
    JSTR r13, "api"
    mov rdi, rax
    mov rsi, rdx
    LSTR rdx, rcx, "google-"
    call str_starts
    pop rsi
    pop rsi
    mov edx, eax
    mov rdi, rbx
    call pw_tool_name
    mov rcx, [L(144)]
    mov [rcx + OPEN.name], rax
    mov [rcx + OPEN.name + 8], rdx
    inc qword [L(16)]
    ; id
    mov rdi, [L(32)]
    LSTR rsi, rdx, "id"
    mov rax, [L(144)]
    mov rcx, [rax + OPEN.id]
    mov r8, [rax + OPEN.id + 8]
    call differs
    test eax, eax
    jz .name
    mov rax, [L(144)]
    mov r8, [rax + OPEN.id]
    mov r9, [rax + OPEN.id + 8]
    mov rdi, rbx
    mov rsi, [L(32)]
    LSTR rdx, rcx, "id"
    call json_set_str
.name:
    mov rdi, [L(152)]
    LSTR rsi, rdx, "name"
    mov rax, [L(144)]
    mov rcx, [rax + OPEN.name]
    mov r8, [rax + OPEN.name + 8]
    call differs
    test eax, eax
    jz .args
    cmp qword [L(152)], 0
    je .args
    mov rax, [L(144)]
    mov r8, [rax + OPEN.name]
    mov r9, [rax + OPEN.name + 8]
    mov rdi, rbx
    mov rsi, [L(152)]
    LSTR rdx, rcx, "name"
    call json_set_str
.args:
    cmp qword [L(152)], 0
    je .next_call
    mov rax, [L(152)]
    JSTR rax, "arguments"
    test rax, rax
    jz .empty_args
    mov rsi, rax
    mov rdi, rbx
    call json_parse
    test rax, rax
    js .empty_args
    cmp byte [rax + JN.type], JT_OBJ
    je .next_call
.empty_args:
    mov rax, [L(152)]
    mov [L(64)], rax
    JSETL rbx, [L(64)], "arguments", "{}"
.next_call:
    mov rax, [L(32)]
    mov rax, [rax + JN.next]
    mov [L(32)], rax
    jmp .call
.source:
    ; the same ids in the source blocks, in order
    JGET r15, "_sourceBlocks"
    JGET rax, "blocks"
    mov [L(32)], rax
    mov rdi, rax
    call json_type
    cmp eax, JT_ARR
    jne .keep
    mov rax, [L(32)]
    mov rax, [rax + JN.ptr]
    mov [L(32)], rax
    mov qword [L(40)], 0
.block:
    mov rax, [L(32)]
    test rax, rax
    jz .keep
    JGET rax, "type"
    PEQ rax, "toolCall"
    jz .next_block
    mov rax, [L(40)]
    cmp rax, [L(16)]
    jae .keep
    imul rax, rax, OPEN_size
    add rax, [L(8)]
    mov [L(144)], rax
    inc qword [L(40)]
    mov rdi, [L(32)]
    LSTR rsi, rdx, "id"
    mov rax, [L(144)]
    mov rcx, [rax + OPEN.id]
    mov r8, [rax + OPEN.id + 8]
    call differs
    test eax, eax
    jnz .rename
    mov rdi, [L(32)]
    LSTR rsi, rdx, "name"
    mov rax, [L(144)]
    mov rcx, [rax + OPEN.name]
    mov r8, [rax + OPEN.name + 8]
    call differs
    test eax, eax
    jz .block_args
.rename:
    mov rax, [L(144)]
    mov r8, [rax + OPEN.id]
    mov r9, [rax + OPEN.id + 8]
    mov rdi, rbx
    mov rsi, [L(32)]
    LSTR rdx, rcx, "id"
    call json_set_str
    mov rax, [L(144)]
    mov r8, [rax + OPEN.name]
    mov r9, [rax + OPEN.name + 8]
    mov rdi, rbx
    mov rsi, [L(32)]
    LSTR rdx, rcx, "name"
    call json_set_str
.block_args:
    mov rax, [L(32)]
    JGET rax, "arguments"
    mov rdi, rax
    call json_type
    cmp eax, JT_OBJ
    je .next_block
    mov rdi, rbx
    call json_new_obj
    mov r8, rax
    mov rdi, rbx
    mov rsi, [L(32)]
    LSTR rdx, rcx, "arguments"
    call json_set
.next_block:
    mov rax, [L(32)]
    mov rax, [rax + JN.next]
    mov [L(32)], rax
    jmp .block
.tool:
    JSTR r15, "tool_call_id"
    mov [L(64)], rax
    mov [L(72)], rdx
    mov qword [L(40)], 0
.find:
    mov rax, [L(40)]
    cmp rax, [L(16)]
    jae .orphan
    imul rax, rax, OPEN_size
    add rax, [L(8)]
    mov [L(144)], rax
    inc qword [L(40)]
    cmp qword [rax + OPEN.used], 0
    jne .find
    cmp qword [L(72)], 0
    je .found
    mov rdi, [rax + OPEN.rec]
    mov rsi, [rax + OPEN.rec + 8]
    mov rdx, [L(64)]
    mov rcx, [L(72)]
    call str_eq
    test eax, eax
    jz .find
.found:
    mov rax, [L(144)]
    mov qword [rax + OPEN.used], 1
    mov rdi, r15
    LSTR rsi, rdx, "tool_call_id"
    mov rcx, [rax + OPEN.id]
    mov r8, [rax + OPEN.id + 8]
    call differs
    test eax, eax
    jz .result_name
    mov rax, [L(144)]
    mov r8, [rax + OPEN.id]
    mov r9, [rax + OPEN.id + 8]
    mov rdi, rbx
    mov rsi, r15
    LSTR rdx, rcx, "tool_call_id"
    call json_set_str
.result_name:
    JGET r15, "name"
    test rax, rax
    jz .keep
    mov rdi, r15
    LSTR rsi, rdx, "name"
    mov rax, [L(144)]
    mov rcx, [rax + OPEN.name]
    mov r8, [rax + OPEN.name + 8]
    call differs
    test eax, eax
    jz .keep
    mov rax, [L(144)]
    mov r8, [rax + OPEN.name]
    mov r9, [rax + OPEN.name + 8]
    mov rdi, rbx
    mov rsi, r15
    LSTR rdx, rcx, "name"
    call json_set_str
    jmp .keep
.orphan:
    ; a result without its call is rejected by every provider: unlink it
    mov rax, [r15 + JN.next]
    mov rcx, [L(24)]
    test rcx, rcx
    jz .first
    mov [rcx + JN.next], rax
    jmp .unlinked
.first:
    mov [r12 + JN.ptr], rax
.unlinked:
    test rax, rax
    jnz .not_tail
    mov [r12 + JN.tail], rcx
.not_tail:
    dec qword [r12 + JN.len]
    mov r15, rax
    jmp .message
.keep:
    mov [L(24)], r15
    mov r15, [r15 + JN.next]
    jmp .message
.out:
    LEAVE

struc PEND
    .id     resq 2
    .name   resq 1              ; node
    .next   resq 1
endstruc

; prov_history: see src/hooks.inc.  in rdi = ARENA*, rsi = messages, rdx = model
FUNC prov_history
    ENTER 176
    ; L(0) wire array, L(8) output, L(16) mapped, L(24) pending head, L(32) pending tail
    ; L(40) active, L(48) held, L(56) source, L(64) same
    mov rbx, rdi
    mov r13, rdx
    mov r15, rsi
    call json_new_arr
    mov [L(0)], rax
    mov r12, rax
    mov rdi, r15
    call json_first
    mov r15, rax
.decode:
    test r15, r15
    jz .decoded
    mov rsi, r15
    call decode
    test rax, rax
    jz .decode_next
    PUSHN r12, rax
.decode_next:
    mov r15, [r15 + JN.next]
    jmp .decode
.decoded:
    JGET r13, "api"
    mov r15, rax
    xor r14d, r14d
    PEQ r15, "openai-responses"
    jnz .responses
    PEQ r15, "openai-codex-responses"
    jnz .responses
    PEQ r15, "azure-openai-responses"
    jz .repair
.responses:
    mov r14d, 1
.repair:
    call repair
    ; anything to convert?
    mov r15, [r12 + JN.ptr]
.scan:
    test r15, r15
    jz .unchanged
    JGET r15, "tool_calls"
    mov rdi, rax
    call json_len
    test rax, rax
    jnz .convert
    mov r15, [r15 + JN.next]
    jmp .scan
.unchanged:
    mov rax, r12
    LEAVE
.convert:
    mov rdi, rbx
    call json_new_arr
    mov [L(8)], rax
    mov rdi, rbx
    call json_new_obj
    mov [L(16)], rax
    mov rdi, rbx
    call json_new_arr
    mov [L(48)], rax
    mov qword [L(24)], 0
    mov qword [L(32)], 0
    mov qword [L(40)], 0
    mov r15, [r12 + JN.ptr]
.message:
    test r15, r15
    jz .last
    mov rax, [r15 + JN.next]
    mov [L(72)], rax                ; pushing relinks the node
    mov qword [r15 + JN.next], 0
    JGET r15, "role"
    mov [L(80)], rax
    PEQ rax, "assistant"
    jnz .assistant
    mov rax, [L(80)]
    PEQ rax, "tool"
    jnz .tool
    mov rax, [L(80)]
    PEQ rax, "system"
    jz .not_system
    cmp qword [L(40)], 0
    je .push
    PUSHN [L(48)], r15
    jmp .advance
.not_system:
    mov rax, [L(80)]
    PEQ rax, "user"
    jz .push
    call close
    jmp .push
.assistant:
    call close
    JGET r15, "tool_calls"
    mov [L(88)], rax
    mov rdi, rax
    call json_len
    mov [L(40)], rax
    JGET r15, "_sourceBlocks"
    mov [L(56)], rax
    ; same model?
    mov qword [L(64)], 0
    mov r14, rax
    JGET r14, "provider"
    mov [L(96)], rax
    JGET r13, "provider"
    mov rdi, rax
    mov rsi, [L(96)]
    call pu_eq
    test eax, eax
    jz .calls
    JGET r14, "model"
    mov [L(96)], rax
    JGET r13, "id"
    mov rdi, rax
    mov rsi, [L(96)]
    call pu_eq
    test eax, eax
    jz .calls
    JGET r14, "api"
    mov [L(96)], rax
    JGET r13, "api"
    mov rdi, rax
    mov rsi, [L(96)]
    call pu_eq
    mov [L(64)], rax
.calls:
    mov rdi, [L(88)]
    call json_first
    mov r14, rax
.call:
    test r14, r14
    jz .blocks
    JGET r14, "id"
    mov [L(96)], rax
    mov rdi, rax
    call json_str
    test rax, rax
    jz .call_next
    mov [L(104)], rax               ; old
    mov [L(112)], rdx
    mov [L(120)], rax               ; new
    mov [L(128)], rdx
    cmp qword [L(64)], 0
    jne .pend
    mov rdi, rbx
    mov rsi, [L(96)]
    mov rdx, r13
    mov rcx, [L(56)]
    call normalize
    mov [L(120)], rax
    mov [L(128)], rdx
    mov rdi, rax
    mov rsi, rdx
    mov rdx, [L(104)]
    mov rcx, [L(112)]
    call str_eq
    test eax, eax
    jnz .pend
    mov rdi, rbx
    mov rsi, r14
    LSTR rdx, rcx, "id"
    mov r8, [L(120)]
    mov r9, [L(128)]
    call json_set_str
    mov rdi, rbx
    mov rsi, [L(16)]
    mov rdx, [L(104)]
    mov rcx, [L(112)]
    mov r8, [L(120)]
    mov r9, [L(128)]
    call json_set_str
.pend:
    mov rdi, rbx
    mov esi, PEND_size
    call arena_zalloc
    mov [L(136)], rax
    mov rcx, [L(120)]
    mov [rax + PEND.id], rcx
    mov rcx, [L(128)]
    mov [rax + PEND.id + 8], rcx
    JGET r14, "function"
    JGET rax, "name"
    mov rcx, [L(136)]
    mov [rcx + PEND.name], rax
    mov rax, [L(32)]
    test rax, rax
    jz .first_pend
    mov [rax + PEND.next], rcx
    jmp .pended
.first_pend:
    mov [L(24)], rcx
.pended:
    mov [L(32)], rcx
.call_next:
    mov r14, [r14 + JN.next]
    jmp .call
.blocks:
    cmp qword [L(64)], 0
    jne .push
    mov rax, [L(56)]
    JGET rax, "blocks"
    mov [L(96)], rax
    mov rdi, rax
    call json_type
    cmp eax, JT_ARR
    jne .push
    mov rax, [L(96)]
    mov r14, [rax + JN.ptr]
.block:
    test r14, r14
    jz .push
    JGET r14, "type"
    PEQ rax, "toolCall"
    jz .block_next
    JSTR r14, "id"
    test rax, rax
    jz .block_next
    mov rdi, [L(16)]
    mov rsi, rax
    call json_get
    test rax, rax
    jz .block_next
    JSETC rbx, r14, "id", rax
.block_next:
    mov r14, [r14 + JN.next]
    jmp .block
.tool:
    JSTR r15, "tool_call_id"
    test rax, rax
    jz .retain
    mov rdi, [L(16)]
    mov rsi, rax
    call json_get
    test rax, rax
    jz .retain
    JSETC rbx, r15, "tool_call_id", rax
.retain:
    ; forget the calls this result answers
    lea r14, [L(24)]                ; link that points at the entry
    mov qword [L(32)], 0
.entry:
    mov rax, [r14]
    test rax, rax
    jz .push
    mov [L(96)], rax
    JGET r15, "tool_call_id"
    mov rdi, rax
    mov rax, [L(96)]
    mov rsi, [rax + PEND.id]
    mov rdx, [rax + PEND.id + 8]
    call json_is
    mov rcx, [L(96)]
    test eax, eax
    jz .stays
    mov rax, [rcx + PEND.next]
    mov [r14], rax
    jmp .entry
.stays:
    mov [L(32)], rcx
    lea r14, [rcx + PEND.next]
    jmp .entry
.push:
    PUSHN [L(8)], r15
.advance:
    mov r15, [L(72)]
    jmp .message
.last:
    call close
    mov rax, [L(8)]
    LEAVE

; close: give every pending call a result and release held system messages.
; Uses the frame of prov_history: rbx = arena, rbp = its frame.
close:
    %push
    push r14
    push r15
    sub rsp, 8
    mov r14, [L(24)]
.next:
    test r14, r14
    jz .held
    mov rdi, rbx
    call json_new_obj
    mov r15, rax
    JSETL rbx, r15, "role", "tool"
    JSETS rbx, r15, "tool_call_id", [r14 + PEND.id], [r14 + PEND.id + 8]
    JSETC rbx, r15, "name", [r14 + PEND.name]
    JSETL rbx, r15, "content", "No result provided"
    JSETB rbx, r15, "is_error", 1
    PUSHN [L(8)], r15
    mov r14, [r14 + PEND.next]
    jmp .next
.held:
    mov qword [L(24)], 0
    mov qword [L(32)], 0
    mov qword [L(40)], 0
    mov rax, [L(48)]
    mov r14, [rax + JN.ptr]
    mov qword [rax + JN.ptr], 0
    mov qword [rax + JN.tail], 0
    mov qword [rax + JN.len], 0
.hold:
    test r14, r14
    jz .done
    mov r15, [r14 + JN.next]
    mov qword [r14 + JN.next], 0
    PUSHN [L(8)], r14
    mov r14, r15
    jmp .hold
.done:
    add rsp, 8
    pop r15
    pop r14
    ret
    %pop

section .rodata
STRDEF n_blocked, "Image reading is disabled."
STRDEF n_tool, "(tool image omitted: model does not support images)"
STRDEF n_user, "(image omitted: model does not support images)"
STRDEF s_repair, "call_repair"
