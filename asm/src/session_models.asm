; Models: the bundled catalog, models.json (catalog.rs, model_config.rs), the choice of
; the model for a run, and the sign-in of a request (connection.rs key_spec).
%include "inc/typo.inc"
API signin_refresh, sg_supported
%include "src/session.inc"

EMBED catalog_data, "../data/chat-models.jsonl"
EMBED schema_data, "../data/model-config-schema.json"

section .bss
alignb 16
arena_cat:      resb ARENA_size     ; the bundled catalog, parsed once
arena_mod:      resb ARENA_size     ; models.json, auth.json and resolved models
arena_env:      resb ARENA_size     ; resolved values handed to callers
m_catalog:      resq 1              ; object: provider -> object: id -> model
m_config:       resq 1              ; models.json, an object; 0 = not read
m_config_err:   resb STR_size       ; why models.json was not used
m_auth:         resq 1
m_args:         resq 1              ; ARGS* of the run, for --api-key

section .rodata
%macro PAIR 2
    [section .rodata.own]
%%a: db %1
%%b:
%%c: db %2
%%d:
    __SECT__
    dq %%a, %%b - %%a, %%c, %%d - %%c
%endmacro
align 8
default_models:
    PAIR "amazon-bedrock", "us.anthropic.claude-opus-4-6-v1"
    PAIR "ant-ling", "Ring-2.6-1T"
    PAIR "anthropic", "claude-opus-4-8"
    PAIR "openai", "gpt-5.5"
    PAIR "azure-openai-responses", "gpt-5.4"
    PAIR "openai-codex", "gpt-6.1-sol"
    PAIR "radius", "balanced"
    PAIR "nvidia", "nvidia/nemotron-3-super-120b-a12b"
    PAIR "deepseek", "deepseek-v4-pro"
    PAIR "google", "gemini-3.1-pro-preview"
    PAIR "google-vertex", "gemini-3.1-pro-preview"
    PAIR "github-copilot", "gpt-5.4"
    PAIR "openrouter", "moonshotai/kimi-k2.6"
    PAIR "vercel-ai-gateway", "zai/glm-5.1"
    PAIR "xai", "grok-4.7"
    PAIR "groq", "openai/gpt-oss-120b"
    PAIR "cerebras", "gpt-oss-120b"
    PAIR "zai", "glm-5.3"
    PAIR "zai-coding-cn", "glm-5.3"
    PAIR "mistral", "devstral-medium-latest"
    PAIR "minimax", "MiniMax-M2.7"
    PAIR "minimax-cn", "MiniMax-M2.7"
    PAIR "moonshotai", "kimi-k2.6"
    PAIR "moonshotai-cn", "kimi-k2.6"
    PAIR "huggingface", "moonshotai/Kimi-K2.6"
    PAIR "fireworks", "accounts/fireworks/models/kimi-k3"
    PAIR "together", "moonshotai/Kimi-K3"
    PAIR "baseten", "zai-org/GLM-5.2"
    PAIR "opencode", "kimi-k2.6"
    PAIR "opencode-go", "kimi-k3"
    PAIR "kimi-coding", "kimi-for-coding"
    PAIR "meta", "muse-spark-1.3"
    PAIR "cloudflare-workers-ai", "@cf/moonshotai/kimi-k2.6"
    PAIR "cloudflare-ai-gateway", "workers-ai/@cf/moonshotai/kimi-k2.6"
    PAIR "qwen-token-plan", "qwen3.7-max"
    PAIR "qwen-token-plan-cn", "qwen3.7-max"
    PAIR "qwen-token-plan-individual", "qwen3.8-max"
    PAIR "xiaomi", "mimo-v2.5-pro"
    PAIR "xiaomi-token-plan-cn", "mimo-v2.5-pro"
    PAIR "xiaomi-token-plan-ams", "mimo-v2.5-pro"
    PAIR "xiaomi-token-plan-sgp", "mimo-v2.5-pro"
    dq 0

; providers whose key variable is not the upper-case name followed by _API_KEY
env_names:
    PAIR "github-copilot", "COPILOT_GITHUB_TOKEN"
    PAIR "amazon-bedrock", "AWS_BEARER_TOKEN_BEDROCK"
    PAIR "azure-openai-responses", "AZURE_OPENAI_API_KEY"
    PAIR "opencode-go", "OPENCODE_API_KEY"
    PAIR "vercel-ai-gateway", "AI_GATEWAY_API_KEY"
    PAIR "kimi-coding", "KIMI_API_KEY"
    PAIR "qwen-token-plan-individual", "QWEN_TOKEN_PLAN_API_KEY"
    PAIR "cloudflare-workers-ai", "CLOUDFLARE_API_KEY"
    PAIR "cloudflare-ai-gateway", "CLOUDFLARE_API_KEY"
    PAIR "google", "GEMINI_API_KEY"
    PAIR "google-vertex", "GOOGLE_CLOUD_API_KEY"
    PAIR "huggingface", "HF_TOKEN"
    PAIR "moonshotai", "MOONSHOT_API_KEY"
    PAIR "moonshotai-cn", "MOONSHOT_API_KEY"
    dq 0

%macro WORD_ 1
    [section .rodata.own]
%%a: db %1
%%b:
    __SECT__
    dq %%a, %%b - %%a
%endmacro
apis:
    WORD_ "openai-responses"
    WORD_ "openai-codex-responses"
    WORD_ "azure-openai-responses"
    WORD_ "openai-completions"
    WORD_ "pi-messages"
    WORD_ "anthropic-messages"
    WORD_ "bedrock-converse-stream"
    WORD_ "mistral-conversations"
    WORD_ "google-generative-ai"
    WORD_ "google-vertex"
    dq 0
override_fields:
    WORD_ "name"
    WORD_ "reasoning"
    WORD_ "thinkingLevelMap"
    WORD_ "input"
    WORD_ "inputLimits"
    WORD_ "cost"
    WORD_ "promptCache"
    WORD_ "contextWindow"
    WORD_ "maxTokens"
    WORD_ "samplingParams"
    WORD_ "compat"
    dq 0
levels:
    WORD_ "off"
    WORD_ "minimal"
    WORD_ "low"
    WORD_ "medium"
    WORD_ "high"
    WORD_ "xhigh"
    WORD_ "max"
    dq 0
bedrock_ambient:
    WORD_ "AWS_BEARER_TOKEN_BEDROCK"
    WORD_ "AWS_PROFILE"
    WORD_ "AWS_CONTAINER_CREDENTIALS_RELATIVE_URI"
    WORD_ "AWS_CONTAINER_CREDENTIALS_FULL_URI"
    WORD_ "AWS_WEB_IDENTITY_TOKEN_FILE"
    dq 0
; ASCII punctuation and symbols in the order the Unicode root collation gives them
punct_order: db 9, 10, 11, 12, 13, " _-,;:!?.'", '"', "()[]{}@*/\&#%`^+<=>|~$0"

section .text

; in_table: is a text one of a table of words?  in rdi = table, rsi, rdx = text
; out eax = index + 1, or 0
PRIV in_table
    push rbx
    push r12
    push r13
    push r14
    sub rsp, 8
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    xor r14d, r14d
.next:
    cmp qword [rbx], 0
    je .none
    inc r14d
    mov rdi, r12
    mov rsi, r13
    mov rdx, [rbx]
    mov rcx, [rbx + 8]
    call str_eq
    add rbx, 16
    test eax, eax
    jz .next
    mov eax, r14d
    jmp .out
.none:
    xor eax, eax
.out:
    add rsp, 8
    pop r14
    pop r13
    pop r12
    pop rbx
    ret

; pair_of: the second text of a table of pairs.  in rdi = table, rsi, rdx = first
; out rax, rdx; rax = 0 when absent
PRIV pair_of
    push rbx
    push r12
    push r13
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
.next:
    cmp qword [rbx], 0
    je .none
    mov rdi, r12
    mov rsi, r13
    mov rdx, [rbx]
    mov rcx, [rbx + 8]
    call str_eq
    test eax, eax
    jnz .found
    add rbx, 32
    jmp .next
.found:
    mov rax, [rbx + 16]
    mov rdx, [rbx + 24]
    jmp .out
.none:
    xor eax, eax
    xor edx, edx
.out:
    pop r13
    pop r12
    pop rbx
    ret

; object_at: object[key] as an object, made when missing.
; in  rdi = ARENA*, rsi = object, rdx, rcx = key     out rax
PRIV object_at
    ENTER
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    mov r14, rcx
    mov rdi, rsi
    mov rsi, rdx
    mov rdx, rcx
    call json_get
    test rax, rax
    jnz .out
    mov rdi, rbx
    call json_new_obj
    mov r15, rax
    mov r8, rax
    mov rdi, rbx
    mov rsi, r12
    mov rdx, r13
    mov rcx, r14
    call json_set
    mov rax, r15
.out:
    LEAVE

; ---- the bundled catalog ----

; The catalog has one model on each line, those of a provider together. The Makefile writes
; where each provider starts to build/catalog.inc, so that only the providers in use are parsed.
struc CATROW
    .name   resb STR_size
    .at     resq 1                  ; offset of its first line
endstruc
%macro PROVIDER 2                   ; name, offset
    [section .rodata.names]
%%name: db %1
%%len equ $ - %%name
    __SECT__
    dq %%name, %%len, %2
%endmacro
section .rodata
align 8
cat_rows:
%include "build/catalog.inc"
cat_rows_len equ $ - cat_rows
    dq 0, 0, catalog_data_len
section .text

; catalog: out rax = object of providers in bundle order, each an object; bundled fills them
PRIV catalog
    ENTER
    mov rax, [m_catalog]
    test rax, rax
    jnz .out
    lea rdi, [arena_cat]
    call json_new_obj
    mov rbx, rax
    lea r12, [cat_rows]
.row:
    lea rdi, [arena_cat]
    mov rsi, rbx
    mov rdx, [r12 + CATROW.name + STR.ptr]
    mov rcx, [r12 + CATROW.name + STR.len]
    call object_at
    add r12, CATROW_size
    lea rax, [cat_rows + cat_rows_len]
    cmp r12, rax
    jb .row
    mov [m_catalog], rbx
    mov rax, rbx
.out:
    LEAVE

; shipped: is a provider in the catalog?  in rdi, rsi = provider  out eax = 1 when it is
PRIV shipped
    ENTER
    mov rbx, rdi
    mov r12, rsi
    call catalog
    mov rdi, rax
    mov rsi, rbx
    mov rdx, r12
    call json_get
    test rax, rax
    setnz al
    movzx eax, al
    LEAVE

; bundled: the bundled models of a provider.  in rdi, rsi = provider  out rax = object or 0
PRIV bundled
    ENTER
    mov rbx, rdi
    mov r12, rsi
    call catalog
    mov rdi, rax
    mov rsi, rbx
    mov rdx, r12
    call json_get
    test rax, rax
    jz .out
    mov r15, rax
    cmp qword [r15 + JN.len], 0
    jne .out                        ; parsed before
    lea r14, [cat_rows]
.find:
    mov rdi, rbx
    mov rsi, r12
    mov rdx, [r14 + CATROW.name + STR.ptr]
    mov rcx, [r14 + CATROW.name + STR.len]
    call str_eq
    test eax, eax
    jnz .found
    add r14, CATROW_size
    jmp .find                       ; it is there: the object has its name from this table
.found:
    lea r12, [catalog_data]
    mov r13, r12
    add r12, [r14 + CATROW.at]
    add r13, [r14 + CATROW_size + CATROW.at]
.line:
    cmp r12, r13
    jae .done
    mov rdi, r12
    mov rsi, r13
    sub rsi, r12
    mov edx, 10
    call str_find_byte
    test rax, rax
    jns .length
    mov rax, r13
    sub rax, r12
.length:
    lea rdi, [arena_cat]
    mov rsi, r12
    mov rdx, rax
    lea r12, [r12 + rax + 1]
    call json_parse
    test rax, rax
    js .line
    mov rbx, rax
    JSTR rbx, "id"
    test rax, rax
    jz .line
    lea rdi, [arena_cat]
    mov rsi, r15
    mov rcx, rdx
    mov rdx, rax
    mov r8, rbx
    call json_set
    jmp .line
.done:
    mov rax, r15
.out:
    LEAVE

; ---- models.json ----

; smod_reset: forget what was read; cfg_load calls it.
FUNC smod_reset
    mov qword [m_config], 0
    mov qword [m_config_err], 0
    mov qword [m_auth], 0
    lea rdi, [arena_mod]
    jmp arena_reset

; strip_comments: "//" comments and trailing commas removed.
; in  rdi = text to change in place, rsi = length     out rax = new length
PRIV strip_comments
    xor ecx, ecx                    ; read
    xor edx, edx                    ; write
    xor r8d, r8d                    ; quoted
    xor r9d, r9d                    ; escaped
    mov r10, -1                     ; position of a comma still pending
.next:
    cmp rcx, rsi
    jae .done
    movzx eax, byte [rdi + rcx]
    inc rcx
    test r8d, r8d
    jz .outside
    test r9d, r9d
    jz .quoted
    xor r9d, r9d
    jmp .put
.quoted:
    cmp al, '\'
    jne .quote
    mov r9d, 1
    jmp .put
.quote:
    cmp al, '"'
    jne .put
    xor r8d, r8d
    jmp .put
.outside:
    cmp al, '/'
    jne .code
    cmp rcx, rsi
    jae .code
    cmp byte [rdi + rcx], '/'
    jne .code
.comment:
    cmp rcx, rsi
    jae .next
    cmp byte [rdi + rcx], 10
    je .next
    inc rcx
    jmp .comment
.code:
    cmp al, ' '
    je .put
    cmp al, 9
    je .put
    cmp al, 10
    je .put
    cmp al, 12
    je .put
    cmp al, 13
    je .put
    cmp al, ']'
    je .close
    cmp al, '}'
    jne .comma
.close:
    test r10, r10
    js .comma
    mov byte [rdi + r10], ' '
.comma:
    mov r10, -1
    cmp al, ','
    jne .flag
    mov r10, rdx
.flag:
    cmp al, '"'
    jne .put
    mov r8d, 1
.put:
    mov [rdi + rdx], al
    inc rdx
    jmp .next
.done:
    mov rax, rdx
    ret

; problem: add "  - <where>: <what>" to the error list.
; in  rbx = BUF* errors, rdi, rsi = where, rdx, rcx = what
PRIV problem
    ENTER 16
    mov r12, rdi
    mov r13, rsi
    mov r14, rdx
    mov r15, rcx
    test r13, r13
    jnz .where
    LSTR r12, r13, "root"
.where:
    cmp qword [rbx + BUF.len], 0
    je .first
    mov rdi, rbx
    mov esi, 10
    call buf_byte
.first:
    mov rdi, rbx
    LSTR rsi, rdx, "  - "
    call buf_append
    mov rdi, rbx
    mov rsi, r12
    mov rdx, r13
    call buf_append
    mov rdi, rbx
    LSTR rsi, rdx, ": "
    call buf_append
    mov rdi, rbx
    mov rsi, r14
    mov rdx, r15
    call buf_append
    LEAVE

; child: "<parent>.<key>".  in rdi, rsi = parent, rdx, rcx = key  out rax, rdx
PRIV child_path
    ENTER 16
    mov r12, rdi
    mov r13, rsi
    mov r14, rdx
    mov r15, rcx
    test r13, r13
    jz .bare
    lea rdi, [arena_mod]
    mov rsi, r12
    mov rdx, r13
    LSTR rcx, r8, "."
    call sutil_concat
    mov rsi, rax
    lea rdi, [arena_mod]
    mov rcx, r14
    mov r8, r15
    call sutil_concat
    LEAVE
.bare:
    mov rax, r14
    mov rdx, r15
    LEAVE

; validate: check a value against the part of JSON Schema the model schema uses.
; in  rbx = BUF* errors, rdi = value, rsi = schema, rdx = $defs, rcx, r8 = path
PRIV validate
    ENTER 80
    %define .value  L(0)
    %define .schema L(8)
    %define .defs   L(16)
    %define .path   L(24)
    %define .plen   L(32)
    %define .kind   L(40)
    %define .klen   L(48)
    %define .len    L(56)
    %define .num    L(64)
.again:
    mov [.value], rdi
    mov [.schema], rsi
    mov [.defs], rdx
    mov [.path], rcx
    mov [.plen], r8
    JSTR qword [.schema], "$ref"
    test rax, rax
    jz .any
    lea rsi, [rax + 8]              ; past "#/$defs/"
    sub rdx, 8
    jb .out
    mov rdi, [.defs]
    call json_get
    mov rsi, rax
    mov rdi, [.value]
    mov rdx, [.defs]
    mov rcx, [.path]
    mov r8, [.plen]
    jmp .again
.any:
    JGET qword [.schema], "anyOf"
    test rax, rax
    jz .const
    mov rdi, rax
    call json_first
    mov r12, rax
    mov r13, [rbx + BUF.len]
.branch:
    test r12, r12
    jz .no_branch
    mov rdi, [.value]
    mov rsi, r12
    mov rdx, [.defs]
    mov rcx, [.path]
    mov r8, [.plen]
    call validate
    cmp r13, [rbx + BUF.len]
    je .out
    mov [rbx + BUF.len], r13
    mov r12, [r12 + JN.next]
    jmp .branch
.no_branch:
    mov rdi, [.path]
    mov rsi, [.plen]
    LSTR rdx, rcx, "must match an allowed schema"
    call problem
    jmp .out
.const:
    JGET qword [.schema], "const"
    test rax, rax
    jz .type
    mov r12, rax
    mov rdi, rax
    mov rsi, [.value]
    call json_eq
    test eax, eax
    jnz .type
    lea rdi, [arena_mod]
    mov rsi, r12
    call sutil_dump
    lea rdi, [arena_mod]
    mov rcx, rax
    mov r8, rdx
    LSTR rsi, rdx, "expected "
    call sutil_concat
    mov rcx, rdx
    mov rdx, rax
    mov rdi, [.path]
    mov rsi, [.plen]
    call problem
    jmp .out
.type:
    JSTR qword [.schema], "type"
    test rax, rax
    jz .out
    mov [.kind], rax
    mov [.klen], rdx
    mov r12, [.value]
    movzx r13d, byte [r12 + JN.type]
%macro KIND 2
    mov rdi, [.kind]
    mov rsi, [.klen]
    LSTR rdx, rcx, %1
    call str_eq
    test eax, eax
    jnz %2
%endmacro
    KIND "object", .object
    KIND "array", .array
    KIND "string", .string
    KIND "number", .number
    KIND "integer", .number
    KIND "boolean", .boolean
    KIND "null", .null
    jmp .wrong
.boolean:
    cmp r13d, JT_BOOL
    je .out
    jmp .wrong
.null:
    cmp r13d, JT_NULL
    je .out
    jmp .wrong
.object:
    cmp r13d, JT_OBJ
    jne .wrong
    JGET qword [.schema], "required"
    mov rdi, rax
    test rax, rax
    jz .properties
    call json_first
    mov r14, rax
.required:
    test r14, r14
    jz .properties
    mov rdi, r12
    mov rsi, [r14 + JN.ptr]
    mov rdx, [r14 + JN.len]
    call json_get
    test rax, rax
    jnz .present
    mov rdi, [.path]
    mov rsi, [.plen]
    mov rdx, [r14 + JN.ptr]
    mov rcx, [r14 + JN.len]
    call child_path
    mov rdi, rax
    mov rsi, rdx
    LSTR rdx, rcx, "required property missing"
    call problem
.present:
    mov r14, [r14 + JN.next]
    jmp .required
.properties:
    mov rdi, r12
    call json_first
    mov r14, rax
.property:
    test r14, r14
    jz .out
    JGET qword [.schema], "properties"
    mov rdi, rax
    mov rsi, [r14 + JN.key]
    mov rdx, [r14 + JN.klen]
    call json_get
    test rax, rax
    jnz .field
    JGET qword [.schema], "additionalProperties"
.field:
    test rax, rax
    jz .next_property
    cmp byte [rax + JN.type], JT_OBJ
    jne .next_property
    mov r15, rax
    mov rdi, [.path]
    mov rsi, [.plen]
    mov rdx, [r14 + JN.key]
    mov rcx, [r14 + JN.klen]
    call child_path
    mov rcx, rax
    mov r8, rdx
    mov rdi, r14
    mov rsi, r15
    mov rdx, [.defs]
    call validate
.next_property:
    mov r14, [r14 + JN.next]
    jmp .property
.array:
    cmp r13d, JT_ARR
    jne .wrong
    mov rdi, r12
    call json_first
    mov r14, rax
    xor r15d, r15d                  ; index
.item:
    test r14, r14
    jz .max_items
    sub rsp, 32
    mov rdi, rsp
    mov rsi, r15
    call u64_text
    mov rdi, [.path]
    mov rsi, [.plen]
    mov rcx, rdx
    mov rdx, rax
    call child_path
    add rsp, 32
    mov r13, rax
    push rdx
    push rdx
    JGET qword [.schema], "items"
    mov rsi, rax
    mov rdi, r14
    mov rdx, [.defs]
    mov rcx, r13
    mov r8, [rsp]
    add rsp, 16
    test rsi, rsi
    jz .next_item
    call validate
.next_item:
    inc r15
    mov r14, [r14 + JN.next]
    jmp .item
.max_items:
    LSTR r13, r14, "maxItems"
    mov rdi, [r12 + JN.len]
    mov [.len], rdi
    mov rdi, [.schema]
    mov rsi, r13
    mov rdx, r14
    call json_get
    mov rdi, rax
    call json_i64
    test edx, edx
    jz .out
    cmp [.len], rax
    jbe .out
    mov r13, rax
    mov qword [.num], 0
    LSTR r14, r15, "must have at most %u items"
    jmp .counted
.string:
    cmp r13d, JT_STR
    jne .wrong
    mov rdi, [r12 + JN.ptr]
    mov rsi, [r12 + JN.len]
    call utf8_count
    mov [.len], rax
    JGET qword [.schema], "minLength"
    mov rdi, rax
    call json_i64
    test edx, edx
    jz .out
    cmp [.len], rax
    jae .out
    mov r13, rax
    LSTR r14, r15, "must have at least %u characters"
.counted:
    mov qword [.num], 0
    mov qword [.num + 0], 0
    sub rsp, BUF_size + 8
    mov qword [rsp], 0
    mov qword [rsp + 8], 0
    mov qword [rsp + 16], 0
    mov rdi, rsp
    mov rsi, r14
    mov rdx, r15
    mov rcx, r13
    call count_words
    mov rdi, [.path]
    mov rsi, [.plen]
    mov rdx, [rsp]
    mov rcx, [rsp + 8]
    call problem
    mov rdi, rsp
    call buf_free
    add rsp, BUF_size + 8
    jmp .out
.number:
    cmp r13d, JT_NUM
    jne .wrong
    mov rdi, r12
    call json_f64
    movsd [.num], xmm0
%macro LIMIT 3                      ; keyword, message, jump that means "fine"
    JGET qword [.schema], %1
    mov rdi, rax
    call json_f64
    test eax, eax
    jz %%ok
    movsd xmm1, [.num]
    ucomisd xmm1, xmm0
    %3 %%ok
    LSTR rsi, rdx, %2
    call .bound
%%ok:
%endmacro
    LIMIT "minimum", "must be at least ", jae
    LIMIT "maximum", "must be at most ", jbe
    LIMIT "exclusiveMinimum", "must be greater than ", ja
    mov rdi, [.kind]
    mov rsi, [.klen]
    LSTR rdx, rcx, "integer"
    call str_eq
    test eax, eax
    jz .out
    movsd xmm0, [.num]
    cvttsd2si rax, xmm0
    cvtsi2sd xmm1, rax
    ucomisd xmm0, xmm1
    je .out
.wrong:
    lea rdi, [arena_mod]
    mov rcx, [.kind]
    mov r8, [.klen]
    LSTR rsi, rdx, "expected "
    call sutil_concat
    mov rcx, rdx
    mov rdx, rax
    mov rdi, [.path]
    mov rsi, [.plen]
    call problem
.out:
    LEAVE

.bound:                             ; rsi, rdx = words, xmm0 = the limit
    push r12
    sub rsp, BUF_size
    movsd [rsp], xmm0
    mov r12, [rsp]
    mov qword [rsp], 0
    mov qword [rsp + 8], 0
    mov qword [rsp + 16], 0
    mov rdi, rsp
    call buf_append
    mov rdi, rsp
    movq xmm0, r12
    call buf_f64
    mov rdi, [.path]
    mov rsi, [.plen]
    mov rdx, [rsp]
    mov rcx, [rsp + 8]
    call problem
    mov rdi, rsp
    call buf_free
    add rsp, BUF_size
    pop r12
    ret
%undef .value
%undef .schema
%undef .defs
%undef .path
%undef .plen
%undef .kind
%undef .klen
%undef .len
%undef .num

; count_words: a message with one "%u" filled in.  in rdi = BUF*, rsi, rdx = text, rcx = n
PRIV count_words
    push rbx
    push r12
    push r13
    push r14
    push r15
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    mov r14, rcx
    mov rdi, rsi
    mov rsi, rdx
    mov edx, '%'
    call str_find_byte
    mov r15, rax
    mov rdi, rbx
    mov rsi, r12
    mov rdx, r15
    call buf_append
    mov rdi, rbx
    mov rsi, r14
    call buf_u64
    mov rdi, rbx
    lea rsi, [r12 + r15 + 2]
    mov rdx, r13
    sub rdx, r15
    sub rdx, 2
    call buf_append
    pop r15
    pop r14
    pop r13
    pop r12
    pop rbx
    ret

; whole_limit: contextWindow and maxTokens written as 1e6 or 2000.0 become whole numbers.
; in  rdi = model object or 0
PRIV whole_limits
    ENTER 16
    mov rbx, rdi
    test rdi, rdi
    jz .out
%macro WHOLE 1
    JGET rbx, %1
    test rax, rax
    jz %%skip
    cmp byte [rax + JN.type], JT_NUM
    jne %%skip
    mov rdi, rax
    call json_f64
    cvttsd2si r12, xmm0
    test r12, r12
    js %%skip
    cvtsi2sd xmm1, r12
    ucomisd xmm0, xmm1
    jne %%skip
    mov r8, r12
    lea rdi, [arena_mod]
    mov rsi, rbx
    LSTR rdx, rcx, %1
    call json_set_i64
%%skip:
%endmacro
    WHOLE "contextWindow"
    WHOLE "maxTokens"
.out:
    LEAVE

; load_config: models.json as an object; a missing file is {}; an unusable one is {} and
; its error is kept.      out rax = object
PRIV load_config
    ENTER 64
    mov rax, [m_config]
    test rax, rax
    jnz .out
    call env_agent_dir
    JERR .empty
    ; <agent>/models.json
    mov rdi, rax
    mov rsi, rdx
    LSTR rdx, rcx, "models.json"
    call sutil_join
    mov r12, rax
    mov r13, rdx
    lea rdi, [arena_mod]
    mov rsi, rax
    mov rcx, 64 << 20
    call file_read
    test rax, rax
    jns .read
    cmp rax, -ENOENT
    je .empty
    cmp rax, -ENOTDIR
    je .empty
    mov rdi, rax
    call err_text
    ERRF "Failed to load models.json: %s%c%cFile: %s", rax, rdx, 10, 10, r12, r13
    jmp .broken
.read:
    mov r14, rax
    mov r15, rdx
    cmp r15, 3
    jb .utf8
    cmp word [r14], 0xbbef
    jne .utf8
    cmp byte [r14 + 2], 0xbf
    jne .utf8
    add r14, 3
    sub r15, 3
.utf8:
    mov rdi, r14
    mov rsi, r15
    call utf8_check
    cmp rax, r15
    je .parse
    sub rsp, BUF_size + 8
    mov qword [rsp], 0
    mov qword [rsp + 8], 0
    mov qword [rsp + 16], 0
    mov rdi, rsp
    mov rsi, r14
    mov rdx, r15
    call utf8_lossy
    lea rdi, [arena_mod]
    mov rsi, rsp
    call buf_dup
    mov r14, rax
    mov r15, rdx
    mov rdi, rsp
    call buf_free
    add rsp, BUF_size + 8
.parse:
    lea rdi, [arena_mod]
    mov rsi, r14
    mov rdx, r15
    call json_parse_copy
    test rax, rax
    jns .parsed
    mov rdi, r14
    mov rsi, r15
    call strip_comments
    mov r15, rax
    lea rdi, [arena_mod]
    mov rsi, r14
    mov rdx, r15
    call json_parse_copy
    test rax, rax
    jns .parsed
    mov rdi, rax
    call err_text
    ERRF "Failed to parse models.json: %s%c%cFile: %s", rax, rdx, 10, 10, r12, r13
    jmp .broken
.parsed:
    mov [L(0)], rax
    lea rdi, [arena_mod]
    lea rsi, [schema_data]
    mov edx, schema_data_len
    call json_parse
    JERR .empty
    mov r14, rax
    xor eax, eax
    mov [L(8)], rax
    mov [L(16)], rax
    mov [L(24)], rax
    JGET r14, "$defs"
    mov rdx, rax
    mov rdi, [L(0)]
    mov rsi, r14
    lea rcx, [L(0)]
    xor r8d, r8d
    lea rbx, [L(8)]
    call validate
    cmp qword [L(8) + BUF.len], 0
    je .valid
    ERRF "Invalid models.json schema:%c%s%c%cFile: %s", 10, qword [L(8) + BUF.ptr], qword [L(8) + BUF.len], 10, 10, r12, r13
    mov r12, rax
    lea rdi, [L(8)]
    call buf_free
    mov rax, r12
    jmp .broken
.valid:
    ; whole limits, and "type": "chat" dropped from definitions
    JGET qword [L(0)], "providers"
    mov rdi, rax
    test rax, rax
    jz .keep
    call json_first
    mov r14, rax
.provider:
    test r14, r14
    jz .keep
    JGET r14, "models"
    mov rdi, rax
    test rax, rax
    jz .overrides
    call json_first
    mov r15, rax
.model:
    test r15, r15
    jz .overrides
    mov rdi, r15
    call whole_limits
    mov r15, [r15 + JN.next]
    jmp .model
.overrides:
    JGET r14, "modelOverrides"
    mov rdi, rax
    test rax, rax
    jz .next_provider
    call json_first
    mov r15, rax
.override:
    test r15, r15
    jz .next_provider
    mov rdi, r15
    call whole_limits
    mov r15, [r15 + JN.next]
    jmp .override
.next_provider:
    mov r14, [r14 + JN.next]
    jmp .provider
.keep:
    mov rax, [L(0)]
    cmp byte [rax + JN.type], JT_OBJ
    jne .empty
    mov [m_config], rax
    jmp .out
.broken:
    mov rdi, rax
    call err_text
    lea rdi, [arena_mod]
    mov rsi, rax
    call arena_dup
    mov [m_config_err], rax
    mov [m_config_err + 8], rdx
.empty:
    lea rdi, [arena_mod]
    call json_new_obj
    mov [m_config], rax
.out:
    LEAVE

; provider_config: models.json's entry of a provider.  in rdi, rsi  out rax = node or 0
FUNC provider_config
    ENTER
    mov rbx, rdi
    mov r12, rsi
    call load_config
    JGET rax, "providers"
    mov rdi, rax
    mov rsi, rbx
    mov rdx, r12
    call json_get
    LEAVE

; ---- resolving one model ----

; is_chat_def: is this models.json entry a chat model with that id?
; in  rdi = entry, rsi, rdx = id (rsi = 0: any id)    out eax
PRIV is_chat_def
    push rbx
    push r12
    push r13
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    JGET rbx, "type"
    test rax, rax
    jz .typed
    cmp byte [rax + JN.type], JT_STR
    jne .typed
    mov rdi, rax
    LSTR rsi, rdx, "chat"
    call json_is
    test eax, eax
    jz .out
.typed:
    JSTR rbx, "id"
    test rax, rax
    jz .no
    test r12, r12
    jz .yes
    mov rdi, rax
    mov rsi, rdx
    mov rdx, r12
    mov rcx, r13
    call str_eq
    jmp .out
.yes:
    mov eax, 1
    jmp .out
.no:
    xor eax, eax
.out:
    pop r13
    pop r12
    pop rbx
    ret

; definition: the last chat definition of an id.  in rdi = provider config or 0, rsi, rdx
; out rax = entry or 0 (rsi = 0: the first chat definition of any id)
PRIV definition
    ENTER
    mov r12, rsi
    mov r13, rdx
    xor r14d, r14d
    JGET rdi, "models"
    mov rdi, rax
    test rax, rax
    jz .done
    call json_first
    mov rbx, rax
.next:
    test rbx, rbx
    jz .done
    mov rdi, rbx
    mov rsi, r12
    mov rdx, r13
    call is_chat_def
    test eax, eax
    jz .step
    mov r14, rbx
    test r12, r12
    jz .done
.step:
    mov rbx, [rbx + JN.next]
    jmp .next
.done:
    mov rax, r14
    LEAVE

; overlay: deep merge of objects.  in rdi = ARENA*, rsi = target object, rdx = source
PRIV overlay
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
    call json_get
    mov r14, rax
    test rax, rax
    jz .replace
    cmp byte [rax + JN.type], JT_OBJ
    jne .replace
    cmp byte [r13 + JN.type], JT_OBJ
    jne .replace
    mov rdi, rbx
    mov rsi, r14
    mov rdx, r13
    call overlay
    jmp .step
.replace:
    mov rdi, rbx
    mov rsi, r13
    call json_clone
    mov r8, rax
    mov rdi, rbx
    mov rsi, r12
    mov rdx, [r13 + JN.key]
    mov rcx, [r13 + JN.klen]
    call json_set
.step:
    mov r13, [r13 + JN.next]
    jmp .next
.out:
    LEAVE

; apply_override: the fields a modelOverrides entry may change.
; in  rdi = model, rsi = override or 0
PRIV apply_override
    ENTER
    mov rbx, rdi
    mov r12, rsi
    test r12, r12
    jz .out
    lea r13, [override_fields]
.field:
    cmp qword [r13], 0
    je .out
    mov rdi, r12
    mov rsi, [r13]
    mov rdx, [r13 + 8]
    call json_get
    test rax, rax
    jz .step
    cmp byte [rax + JN.type], JT_NULL
    je .step
    mov r14, rax
    mov rdi, rbx
    mov rsi, [r13]
    mov rdx, [r13 + 8]
    call json_get
    test rax, rax
    jz .set
    cmp byte [rax + JN.type], JT_OBJ
    jne .set
    cmp byte [r14 + JN.type], JT_OBJ
    jne .set
    mov rsi, rax
    lea rdi, [arena_mod]
    mov rdx, r14
    call overlay
    jmp .step
.set:
    lea rdi, [arena_mod]
    mov rsi, r14
    call json_clone
    mov r8, rax
    lea rdi, [arena_mod]
    mov rsi, rbx
    mov rdx, [r13]
    mov rcx, [r13 + 8]
    call json_set
.step:
    add r13, 16
    jmp .field
.out:
    LEAVE

; override_of: provider config modelOverrides[id].  in rdi = config, rsi, rdx = id
PRIV override_of
    ENTER
    mov r12, rsi
    mov r13, rdx
    JGET rdi, "modelOverrides"
    mov rdi, rax
    mov rsi, r12
    mov rdx, r13
    call json_get
    LEAVE

; default_of: the preferred model of a provider.  in rdi, rsi  out rax, rdx or 0
PRIV default_of
    mov rdx, rsi
    mov rsi, rdi
    lea rdi, [default_models]
    jmp pair_of

; set_base: the provider's baseUrl for a model (catalog.rs set_provider_base).
; in  rdi = model, rsi = provider config or 0
PRIV set_base
    ENTER 32
    mov rbx, rdi
    mov r12, rsi
    JSTR r12, "baseUrl"
    test rax, rax
    jz .out
    mov r13, rax
    mov r14, rdx
    xor r15d, r15d                  ; 1: a provider added by setup
    JGET r12, "typoSetup"
    test rax, rax
    jz .base
    cmp byte [rax + JN.type], JT_BOOL
    jne .base
    movzx r15d, byte [rax + JN.flag]
.base:
    test r15d, r15d
    jz .set
    mov rdi, rbx
    LSTR rsi, rdx, "api"
    LSTR rcx, r8, "anthropic-messages"
    call sutil_is
    test eax, eax
    jnz .messages
    ; a chat route's /v1 stays when only the protocol of the provider differs
    mov rdi, r12
    LSTR rsi, rdx, "api"
    LSTR rcx, r8, "anthropic-messages"
    call sutil_is
    test eax, eax
    jz .set
    mov rdi, rbx
    LSTR rsi, rdx, "api"
    LSTR rcx, r8, "openai-completions"
    call sutil_is
    test eax, eax
    jz .set
    JSTR rbx, "baseUrl"
    test rax, rax
    jz .set
    cmp rdx, 3
    jb .set
    cmp word [rax + rdx - 3], "/v"
    jne .set
    cmp byte [rax + rdx - 1], '1'
    jne .set
    mov [L(0)], rax
    lea rcx, [rdx - 3]
    mov [L(8)], rcx
    mov rdi, r13
    mov rsi, r14
    call trim_slashes
    mov rsi, rax
    mov rdi, r13
    mov rdx, [L(0)]
    mov rcx, [L(8)]
    call str_eq
    test eax, eax
    jnz .out
    jmp .set
.messages:
    mov rdi, r13
    mov rsi, r14
    call trim_slashes
    mov rsi, rax
    cmp rsi, 3
    jb .set
    cmp word [r13 + rsi - 3], "/v"
    jne .set
    cmp byte [r13 + rsi - 1], '1'
    jne .set
    lea r14, [rsi - 3]
.set:
    mov rdi, r13
    mov rsi, r14
    lea rdi, [arena_mod]
    mov rsi, r13
    mov rdx, r14
    call arena_dup
    mov r8, rax
    mov r9, r14
    lea rdi, [arena_mod]
    mov rsi, rbx
    LSTR rdx, rcx, "baseUrl"
    call json_set_str
.out:
    LEAVE

; trim_slashes: length without trailing slashes.  in rdi, rsi = text  out rax
PRIV trim_slashes
    mov rax, rsi
.next:
    test rax, rax
    jz .out
    cmp byte [rdi + rax - 1], '/'
    jne .out
    dec rax
    jmp .next
.out:
    ret

; resolve: the description of one model of a provider (catalog.rs resolve).
; in  rdi, rsi = provider (lasting text), rdx, rcx = id (lasting text)
; out rax = model node in arena_mod
PRIV resolve
    ENTER 112
    %define .p      L(0)
    %define .plen   L(8)
    %define .id     L(16)
    %define .ilen   L(24)
    %define .cfg    L(32)
    %define .base   L(40)
    %define .def    L(48)
    %define .builtin L(56)
    %define .api    L(64)
    %define .alen   L(72)
    %define .defaults L(80)
    %define .model  L(88)
    mov [.p], rdi
    mov [.plen], rsi
    mov [.id], rdx
    mov [.ilen], rcx
    call bundled
    mov [.base], rax
    mov rdi, [.p]
    mov rsi, [.plen]
    call provider_config
    mov [.cfg], rax
    mov rdi, [.base]
    mov rsi, [.id]
    mov rdx, [.ilen]
    call json_get
    mov [.builtin], rax
    mov rdi, [.cfg]
    mov rsi, [.id]
    mov rdx, [.ilen]
    call definition
    mov [.def], rax
    or rax, [.builtin]
    jnz .registered
    ; an id nobody knows takes the shape of the provider's usual model
    mov rdi, [.p]
    mov rsi, [.plen]
    call default_of
    test rax, rax
    jz .first
    mov r12, rax
    mov r13, rdx
    mov rdi, [.base]
    mov rsi, rax
    call json_get
    test rax, rax
    jnz .template
    mov rdi, [.cfg]
    mov rsi, r12
    mov rdx, r13
    call definition
    test rax, rax
    jnz .template
.first:
    ; the bundled id that sorts first, else the first definition
    xor r12d, r12d
    mov rdi, [.base]
    test rdi, rdi
    jz .first_def
    call json_first
    mov rbx, rax
.smallest:
    test rbx, rbx
    jz .smallest_done
    test r12, r12
    jz .smaller
    mov rdi, [rbx + JN.key]
    mov rsi, [rbx + JN.klen]
    mov rdx, r12
    mov rcx, r13
    call str_cmp
    test eax, eax
    jns .next_small
.smaller:
    mov r12, [rbx + JN.key]
    mov r13, [rbx + JN.klen]
.next_small:
    mov rbx, [rbx + JN.next]
    jmp .smallest
.smallest_done:
    test r12, r12
    jnz .template
.first_def:
    mov rdi, [.cfg]
    xor esi, esi
    xor edx, edx
    call definition
    test rax, rax
    jz .registered
    JSTR rax, "id"
    mov r12, rax
    mov r13, rdx
.template:
    mov rdi, [.p]
    mov rsi, [.plen]
    mov rdx, r12
    mov rcx, r13
    call resolve
    mov r14, rax
%macro SETID 1                      ; key, from .id
    lea rdi, [arena_mod]
    mov rsi, r14
    mov r8, [.id]
    mov r9, [.ilen]
    LSTR rdx, rcx, %1
    call json_set_str
%endmacro
    SETID "name"
    SETID "id"
    mov rdi, [.cfg]
    mov rsi, [.id]
    mov rdx, [.ilen]
    call override_of
    mov rsi, rax
    mov rdi, r14
    call apply_override
    mov rax, r14
    jmp .out
.registered:
    cmp qword [.def], 0
    jne .make
    cmp qword [.builtin], 0
    je .make
    lea rdi, [arena_mod]
    mov rsi, [.builtin]
    call json_clone
    mov [.model], rax
    jmp .have
.make:
    ; the api the user asked for, and a bundled model to copy the address from
    mov qword [.api], 0
    mov qword [.alen], 0
    JSTR qword [.def], "api"
    test rax, rax
    jnz .requested
    JSTR qword [.cfg], "api"
.requested:
    mov [.api], rax
    mov [.alen], rdx
    mov rax, [.builtin]
    mov [.defaults], rax
    test rax, rax
    jnz .defaults_done
    mov rdi, [.base]
    test rdi, rdi
    jz .defaults_done
    cmp qword [.api], 0
    je .by_completions
    mov rsi, [.api]
    mov rdx, [.alen]
    call first_with_api
    mov [.defaults], rax
    test rax, rax
    jnz .defaults_done
.by_completions:
    mov rdi, [.base]
    LSTR rsi, rdx, "openai-completions"
    call first_with_api
    mov [.defaults], rax
    test rax, rax
    jnz .defaults_done
    mov rdi, [.base]
    call json_first
    mov [.defaults], rax
.defaults_done:
    cmp qword [.api], 0
    jne .have_api
    JSTR qword [.defaults], "api"
    test rax, rax
    jnz .api_default
    LSTR rax, rdx, "openai-completions"
.api_default:
    mov [.api], rax
    mov [.alen], rdx
.have_api:
    lea rdi, [arena_mod]
    call json_new_obj
    mov r14, rax
    mov [.model], rax
    SETID "name"
    lea rdi, [arena_mod]
    mov rsi, r14
    mov r8, [.api]
    mov r9, [.alen]
    LSTR rdx, rcx, "api"
    call json_set_str
    lea rdi, [arena_mod]
    mov rsi, r14
    xor r8d, r8d
    LSTR rdx, rcx, "reasoning"
    call json_set_bool
    lea rdi, [arena_mod]
    call json_new_arr
    mov r12, rax
    lea rdi, [arena_mod]
    LSTR rsi, rdx, "text"
    call json_new_str
    mov rsi, rax
    mov rdi, r12
    call json_push
    lea rdi, [arena_mod]
    mov rsi, r14
    mov r8, r12
    LSTR rdx, rcx, "input"
    call json_set
    lea rdi, [arena_mod]
    call json_new_obj
    mov r12, rax
%macro ZERO 1
    lea rdi, [arena_mod]
    mov rsi, r12
    xor r8d, r8d
    LSTR rdx, rcx, %1
    call json_set_i64
%endmacro
    ZERO "input"
    ZERO "output"
    ZERO "cacheRead"
    ZERO "cacheWrite"
    lea rdi, [arena_mod]
    mov rsi, r14
    mov r8, r12
    LSTR rdx, rcx, "cost"
    call json_set
    lea rdi, [arena_mod]
    mov rsi, r14
    mov r8d, 128000
    LSTR rdx, rcx, "contextWindow"
    call json_set_i64
    lea rdi, [arena_mod]
    mov rsi, r14
    mov r8d, 16384
    LSTR rdx, rcx, "maxTokens"
    call json_set_i64
    JSTR qword [.defaults], "baseUrl"
    test rax, rax
    jz .have
    mov r8, rax
    mov r9, rdx
    lea rdi, [arena_mod]
    mov rsi, r14
    LSTR rdx, rcx, "baseUrl"
    call json_set_str
.have:
    mov r14, [.model]
    mov rdi, r14
    mov rsi, [.cfg]
    call set_base
    JGET qword [.cfg], "compat"
    test rax, rax
    jz .definition
    cmp byte [rax + JN.type], JT_OBJ
    jne .definition
    mov r12, rax
    lea rdi, [arena_mod]
    mov rsi, r14
    LSTR rdx, rcx, "compat"
    call object_at
    mov rsi, rax
    lea rdi, [arena_mod]
    mov rdx, r12
    call overlay
.definition:
    cmp qword [.def], 0
    je .override
    lea rdi, [arena_mod]
    mov rsi, r14
    mov rdx, [.def]
    call overlay
    mov rdi, r14
    LSTR rsi, rdx, "headers"
    call json_remove
.override:
    mov rdi, [.cfg]
    mov rsi, [.id]
    mov rdx, [.ilen]
    call override_of
    mov rsi, rax
    mov rdi, r14
    call apply_override
    JGET r14, "api"
    test rax, rax
    jnz .named
    lea rdi, [arena_mod]
    mov rsi, r14
    LSTR r8, r9, "openai-completions"
    LSTR rdx, rcx, "api"
    call json_set_str
.named:
    lea rdi, [arena_mod]
    mov rsi, r14
    mov r8, [.p]
    mov r9, [.plen]
    LSTR rdx, rcx, "provider"
    call json_set_str
    SETID "id"
    mov rax, r14
.out:
    LEAVE
%undef .p
%undef .plen
%undef .id
%undef .ilen
%undef .cfg
%undef .base
%undef .def
%undef .builtin
%undef .api
%undef .alen
%undef .defaults
%undef .model

; first_with_api: the first model of a group with that api.  in rdi = object, rsi, rdx
PRIV first_with_api
    ENTER
    mov r12, rsi
    mov r13, rdx
    call json_first
    mov rbx, rax
.next:
    test rbx, rbx
    jz .done
    JGET rbx, "api"
    mov rdi, rax
    mov rsi, r12
    mov rdx, r13
    call json_is
    test eax, eax
    jnz .done
    mov rbx, [rbx + JN.next]
    jmp .next
.done:
    mov rax, rbx
    LEAVE

; ---- environment and commands ----

; smod_env_value: a credential variable: the record's env first, then the environment.
; in  rdi = env object or 0, rsi, rdx = name     out rax, rdx; rax = 0 when unset
FUNC smod_env_value
    ENTER
    mov r12, rsi
    mov r13, rdx
    call json_get
    mov rbx, rax
    mov rdi, rax
    call sutil_truthy
    test eax, eax
    jz .process
    cmp byte [rbx + JN.type], JT_STR
    jne .number
    mov rax, [rbx + JN.ptr]
    mov rdx, [rbx + JN.len]
    jmp .done
.number:
    lea rdi, [arena_env]
    mov rsi, rbx
    call sutil_dump
    jmp .done
.process:
    mov rdi, r12
    mov rsi, r13
    call env_get
    test rax, rax
    jz .vault
    test rdx, rdx
    jnz .done
.vault:
    ; `typo secret` is the fallback, so ${NAME} works without exporting it
    lea rdi, [arena_env]
    mov rsi, r12
    mov rdx, r13
    call pol_secret_lookup
.done:
    LEAVE

; name_byte: may this byte be in a variable name?  in edi  out eax (2 = also first)
PRIV name_byte
    mov eax, 2
    cmp edi, '_'
    je .out
    mov ecx, edi
    or ecx, 32
    sub ecx, 'a'
    cmp ecx, 26
    jb .out
    mov eax, 1
    sub edi, '0'
    cmp edi, 10
    jb .out
    xor eax, eax
.out:
    ret

; smod_expand: replace $NAME and ${NAME}; "$$" and "$!" stand for the second byte.
; in  rdi = BUF* out, rsi, rdx = text, rcx = env object or 0, r8 = BUF* for missing names
;     or 0       out rax = 0 / -E_MSG (the first missing name)
FUNC smod_expand
    ENTER 64
    %define .out    L(0)
    %define .vars   L(8)
    %define .names  L(16)
    %define .end    L(24)
    %define .miss   L(32)
    %define .mlen   L(40)
    mov [.out], rdi
    mov r12, rsi
    lea rax, [rsi + rdx]
    mov [.end], rax
    mov [.vars], rcx
    mov [.names], r8
    mov qword [.miss], 0
.next:
    mov r13, [.end]
    sub r13, r12                    ; rest
    jz .done
    mov rdi, r12
    mov rsi, r13
    mov edx, '$'
    call str_find_byte
    test rax, rax
    js .tail
    mov r14, rax
    mov rdi, [.out]
    mov rsi, r12
    mov rdx, r14
    call buf_append
    lea r12, [r12 + r14 + 1]        ; after the '$'
    cmp r12, [.end]
    jae .dollar
    movzx eax, byte [r12]
    cmp al, '$'
    je .literal
    cmp al, '!'
    je .literal
    cmp al, '{'
    je .braced
    movzx edi, al
    call name_byte
    cmp eax, 2
    jne .dollar
    mov r14, r12
.simple:
    inc r14
    cmp r14, [.end]
    jae .simple_done
    movzx edi, byte [r14]
    call name_byte
    test eax, eax
    jnz .simple
.simple_done:
    mov r15, r14
    sub r15, r12                    ; length of the name
    mov rbx, r12
    mov r12, r14
    jmp .lookup
.braced:
    mov rdi, r12
    mov rsi, [.end]
    sub rsi, r12
    mov edx, '}'
    call str_find_byte
    test rax, rax
    js .dollar
    lea rbx, [r12 + 1]
    lea r15, [rax - 1]
    lea r14, [r12 + rax + 1]
    ; a name, or the text stays as written
    test r15, r15
    jz .as_written
    movzx edi, byte [rbx]
    call name_byte
    cmp eax, 2
    jne .as_written
    xor r13d, r13d
.check:
    cmp r13, r15
    jae .braced_name
    movzx edi, byte [rbx + r13]
    call name_byte
    test eax, eax
    jz .as_written
    inc r13
    jmp .check
.braced_name:
    mov r12, r14
    jmp .lookup
.as_written:
    mov rdi, [.out]
    mov esi, '$'
    call buf_byte
    mov rdi, [.out]
    mov rsi, r12
    mov rdx, r14
    sub rdx, r12
    call buf_append
    mov r12, r14
    jmp .next
.lookup:
    mov rdi, [.vars]
    mov rsi, rbx
    mov rdx, r15
    call smod_env_value
    test rax, rax
    jz .missing
    mov rsi, rax
    mov rdi, [.out]
    call buf_append
    jmp .next
.missing:
    cmp qword [.miss], 0
    jne .record
    mov [.miss], rbx
    mov [.mlen], r15
.record:
    cmp qword [.names], 0
    je .next
    mov r13, [.names]
    cmp qword [r13 + BUF.len], 0
    je .add
    mov rdi, r13
    LSTR rsi, rdx, ", "
    call buf_append
.add:
    mov rdi, r13
    mov rsi, rbx
    mov rdx, r15
    call buf_append
    jmp .next
.literal:
    movzx esi, byte [r12]
    mov rdi, [.out]
    call buf_byte
    inc r12
    jmp .next
.dollar:
    mov rdi, [.out]
    mov esi, '$'
    call buf_byte
    jmp .next
.tail:
    mov rdi, [.out]
    mov rsi, r12
    mov rdx, r13
    call buf_append
.done:
    cmp qword [.miss], 0
    jne .fail
    xor eax, eax
    jmp .out_of
.fail:
    ERRF "Missing environment variable %s", qword [.miss], qword [.mlen]
.out_of:
    LEAVE
%undef .out
%undef .vars
%undef .names
%undef .end
%undef .miss
%undef .mlen

; command_value: the trimmed output of /bin/sh -c, at most 1 MiB within 10 seconds.
; in  rdi, rsi = script      out rax, rdx (in arena_env); rax = -E_MSG
PRIV command_value
    ENTER CAPTURE_size + BUF_size + 64
    %define .cap    L(0)
    %define .outb   L(CAPTURE_size)
    %define .argv   L(CAPTURE_size + BUF_size)
    mov r12, rdi
    mov r13, rsi
    lea rdi, [arena_env]
    mov rsi, r12
    mov rdx, r13
    call arena_dup
    mov r12, rax
    lea rdi, [.cap]
    mov esi, CAPTURE_size + BUF_size + 64
    xor eax, eax
    mov ecx, (CAPTURE_size + BUF_size) / 8
    rep stosq
    mov rdi, r12
    mov rsi, r13
    call tool_nul                   ; the shell would run the part before it
    test rax, rax
    js .failed
    lea rax, [sh_path]
    mov [.argv], rax
    lea rax, [sh_flag]
    mov [.argv + 8], rax
    mov [.argv + 16], r12
    mov qword [.argv + 24], 0
    lea rax, [.argv]
    mov [.cap + CAPTURE.argv], rax
    lea rax, [.outb]
    mov [.cap + CAPTURE.out], rax
    mov qword [.cap + CAPTURE.max], 1 << 20
    mov qword [.cap + CAPTURE.timeout], 10000
    lea rdi, [.cap]
    call proc_capture
    cmp rax, -E_TIMEOUT
    je .timeout
    test rax, rax
    js .failed
    cmp qword [.cap + CAPTURE.status], 0
    jne .failed
    cmp qword [.cap + CAPTURE.over], 0
    jne .failed
    mov rdi, [.outb + BUF.ptr]
    mov rsi, [.outb + BUF.len]
    call str_trim_js
    test rdx, rdx
    jz .failed
    lea rdi, [arena_env]
    mov rsi, rax
    call arena_dup
    mov r12, rax
    mov r13, rdx
    jmp .done
.timeout:
    ERRF "Provider credential command timed out"
    mov r12, rax
    jmp .done
.failed:
    ERRF "Provider credential command failed"
    mov r12, rax
.done:
    lea rdi, [.outb]
    call buf_free
    mov rax, r12
    mov rdx, r13
    LEAVE
%undef .cap
%undef .outb
%undef .argv

section .rodata
sh_path: db "/bin/sh", 0
sh_flag: db "-c", 0
section .text

; resolve_value: a configured credential: "!command", or text with variables.
; in  rdi, rsi = text, rdx = env object or 0     out rax, rdx; rax = -E_MSG
FUNC resolve_value
    ENTER BUF_size + 8
    mov r12, rdi
    mov r13, rsi
    mov r14, rdx
    test r13, r13
    jz .expand
    cmp byte [r12], '!'
    jne .expand
    lea rdi, [r12 + 1]
    lea rsi, [r13 - 1]
    call command_value
    LEAVE
.expand:
    xor eax, eax
    mov [L(0)], rax
    mov [L(8)], rax
    mov [L(16)], rax
    lea rdi, [L(0)]
    mov rsi, r12
    mov rdx, r13
    mov rcx, r14
    xor r8d, r8d
    call smod_expand
    JERR .fail
    lea rdi, [arena_env]
    lea rsi, [L(0)]
    call buf_dup
    mov r12, rax
    mov r13, rdx
    lea rdi, [L(0)]
    call buf_free
    mov rax, r12
    mov rdx, r13
    LEAVE
.fail:
    mov r12, rax
    lea rdi, [L(0)]
    call buf_free
    mov rax, r12
    LEAVE

; configured: would the value resolve?  A command is taken on trust.
; in  rdi, rsi = text, rdx = env or 0      out eax
PRIV configured
    ENTER BUF_size + 8
    mov r12, rdi
    mov r13, rsi
    mov r14, rdx
    test r13, r13
    jz .expand
    cmp byte [r12], '!'
    je .yes
.expand:
    xor eax, eax
    mov [L(0)], rax
    mov [L(8)], rax
    mov [L(16)], rax
    lea rdi, [L(0)]
    mov rsi, r12
    mov rdx, r13
    mov rcx, r14
    xor r8d, r8d
    call smod_expand
    mov r12, rax
    lea rdi, [L(0)]
    call buf_free
    xor eax, eax
    test r12, r12
    setz al
    LEAVE
.yes:
    mov eax, 1
    LEAVE

; ---- who is signed in ----

; load_auth: auth.json for this run, without a retired Claude sign-in.
; out rax = node; -E_MSG
PRIV load_auth
    ENTER
    mov rax, [m_auth]
    test rax, rax
    jnz .out
    lea rdi, [arena_mod]
    call scfg_auth_json
    JERR .out
    mov rbx, rax
    JGET rbx, "anthropic"
    mov rdi, rax
    call is_retired
    test eax, eax
    jz .keep
    mov rdi, rbx
    LSTR rsi, rdx, "anthropic"
    call json_remove
.keep:
    mov [m_auth], rbx
    mov rax, rbx
.out:
    LEAVE

; is_retired: a Claude subscription sign-in saved earlier.  in rdi = record or 0  out eax
FUNC is_retired
    push rbx
    mov rbx, rdi
    LSTR rsi, rdx, "oauth"
    call sutil_type_is
    test eax, eax
    jz .out
    JSTR rbx, "access"
    test rax, rax
    jz .no
    mov rdi, rax
    mov rsi, rdx
    call is_subscription_token
    jmp .out
.no:
    xor eax, eax
.out:
    pop rbx
    ret

; is_subscription_token: in rdi, rsi = text     out eax
PRIV is_subscription_token
    sub rsp, 8
    LSTR rdx, rcx, "sk-ant-oat"
    call str_find
    not rax
    shr rax, 63
    add rsp, 8
    ret

; stored_kind: in rdi = record or 0     out eax = 0 absent, 1 api_key, 2 oauth, 3 unusable
FUNC stored_kind
    push rbx
    mov rbx, rdi
    call sutil_truthy
    test eax, eax
    jz .out
    mov rdi, rbx
    call is_retired
    test eax, eax
    jnz .absent
    JGET rbx, "freepiIssuer"
    test rax, rax
    jnz .unusable
    mov rdi, rbx
    LSTR rsi, rdx, "api_key"
    call sutil_type_is
    test eax, eax
    mov eax, 1
    jnz .out
    mov rdi, rbx
    LSTR rsi, rdx, "oauth"
    call sutil_type_is
    test eax, eax
    mov eax, 2
    jnz .out
.unusable:
    mov eax, 3
    jmp .out
.absent:
    xor eax, eax
.out:
    pop rbx
    ret

; env_name: the variable that holds a provider's key.  in rdi, rsi = provider (lasting)
; out rax, rdx; rax = 0 for a provider Typo does not ship
FUNC env_name
    ENTER
    mov r12, rdi
    mov r13, rsi
    lea rdi, [env_names]
    mov rsi, r12
    mov rdx, r13
    call pair_of
    test rax, rax
    jnz .out
    mov rdi, r12
    mov rsi, r13
    call shipped
    test rax, rax
    jz .none
    lea rdi, [arena_env]
    lea rsi, [r13 + 9]
    call arena_alloc
    mov r14, rax
    xor ecx, ecx
.upper:
    cmp rcx, r13
    jae .suffix
    mov al, [r12 + rcx]
    cmp al, '-'
    jne .letter
    mov al, '_'
.letter:
    cmp al, 'a'
    jb .store
    cmp al, 'z'
    ja .store
    sub al, 32
.store:
    mov [r14 + rcx], al
    inc rcx
    jmp .upper
.suffix:
    lea rdi, [r14 + r13]
    LSTR rsi, rdx, "_API_KEY"
    call mem_copy
    mov rax, r14
    lea rdx, [r13 + 8]
    mov byte [r14 + rdx], 0
    LEAVE
.none:
    xor eax, eax
    xor edx, edx
.out:
    LEAVE

; ambient_key: the provider's key from the environment.  in rdi, rsi = provider
; out rax, rdx; rax = 0 when there is none
PRIV ambient_key
    sub rsp, 8
    call env_name
    test rax, rax
    jz .out
    mov rsi, rdx
    mov rdi, rax
    call env_get
    test rax, rax
    jz .out
    test rdx, rdx
    jnz .out
    xor eax, eax
.out:
    add rsp, 8
    ret

; aws_configured: any sign that AWS credentials exist.  in rdi = env object or 0  out eax
PRIV aws_configured
    ENTER
    mov rbx, rdi
    LSTR rsi, rdx, "AWS_BEDROCK_SKIP_AUTH"
    call smod_env_value
    test rax, rax
    jz .vars
    cmp rdx, 1
    jne .vars
    cmp byte [rax], '1'
    je .yes
.vars:
    lea r12, [bedrock_ambient]
.var:
    cmp qword [r12], 0
    je .keys
    mov rdi, rbx
    mov rsi, [r12]
    mov rdx, [r12 + 8]
    call smod_env_value
    test rax, rax
    jnz .yes
    add r12, 16
    jmp .var
.keys:
    mov rdi, rbx
    LSTR rsi, rdx, "AWS_ACCESS_KEY_ID"
    call smod_env_value
    test rax, rax
    jz .files
    mov rdi, rbx
    LSTR rsi, rdx, "AWS_SECRET_ACCESS_KEY"
    call smod_env_value
    test rax, rax
    jnz .yes
.files:
    ; a profile in the usual places
    call env_home
    test rax, rax
    jz .no
    mov r12, rax
    mov r13, rdx
    mov rdi, rax
    mov rsi, rdx
    LSTR rdx, rcx, ".aws/credentials"
    call sutil_join
    mov rdi, rax
    mov rsi, rdx
    call file_exists
    test eax, eax
    jnz .yes
.no:
    xor eax, eax
    LEAVE
.yes:
    mov eax, 1
    LEAVE

; cloudflare_ready: does a Cloudflare provider have its account (and gateway)?
; in  rdi, rsi = provider, rdx = env object or 0     out eax = 1; or 0 and rsi, rdx name
;     the missing variable
PRIV cloudflare_ready
    ENTER
    mov r12, rdi
    mov r13, rsi
    mov rbx, rdx
    LSTR rdx, rcx, "cloudflare-workers-ai"
    call str_eq
    mov r14d, eax
    mov rdi, r12
    mov rsi, r13
    LSTR rdx, rcx, "cloudflare-ai-gateway"
    call str_eq
    mov r15d, eax
    or eax, r14d
    jz .yes
    mov rdi, rbx
    LSTR r12, r13, "CLOUDFLARE_ACCOUNT_ID"
    mov rsi, r12
    mov rdx, r13
    call smod_env_value
    test rax, rax
    jz .no
    test r15d, r15d
    jz .yes
    mov rdi, rbx
    LSTR r12, r13, "CLOUDFLARE_GATEWAY_ID"
    mov rsi, r12
    mov rdx, r13
    call smod_env_value
    test rax, rax
    jz .no
.yes:
    mov eax, 1
    LEAVE
.no:
    xor eax, eax
    mov rsi, r12
    mov rdx, r13
    LEAVE

; has_credentials: can requests to this provider be signed?
; in  rdi, rsi = provider (lasting), rdx = auth.json node     out eax
FUNC has_credentials
    ENTER 64
    %define .p      L(0)
    %define .plen   L(8)
    %define .rec    L(16)
    %define .cfg    L(24)
    %define .env    L(32)
    %define .has    L(40)
    %define .kind   L(48)
    mov [.p], rdi
    mov [.plen], rsi
    mov rdi, rdx
    mov rsi, [.p]
    mov rdx, [.plen]
    call json_get
    mov [.rec], rax
    JGET rax, "env"
    mov [.env], rax
    mov rdi, [.p]
    mov rsi, [.plen]
    call provider_config
    mov [.cfg], rax
    mov rdi, [.rec]
    call stored_kind
    mov [.kind], rax
    cmp eax, 3
    je .no
    mov qword [.has], 0
    cmp eax, 1
    jne .not_key
    JGET qword [.rec], "key"
    test rax, rax
    jz .ambient
    cmp byte [rax + JN.type], JT_STR
    jne .checked
    mov r12, [rax + JN.ptr]
    mov r13, [rax + JN.len]
    test r13, r13
    jz .ambient
    mov rdi, r12
    mov rsi, r13
    call str_trim_js
    test rdx, rdx
    jz .checked                     ; only spaces: that is what would be sent
    mov rdi, r12
    mov rsi, r13
    mov rdx, [.env]
    call configured
    test eax, eax
    jnz .have
    jmp .ambient
.not_key:
    JSTR qword [.cfg], "apiKey"
    test rax, rax
    jz .ambient
    mov rdi, rax
    mov rsi, rdx
    xor edx, edx
    call configured
    mov [.has], rax
    jmp .checked
.ambient:
    mov rdi, [.p]
    mov rsi, [.plen]
    call ambient_key
    test rax, rax
    jz .checked
.have:
    mov qword [.has], 1
.checked:
    cmp qword [.has], 0
    jne .cloudflare
    cmp qword [.kind], 2
    jne .bedrock
    mov rdi, [.p]
    mov rsi, [.plen]
    call sg_supported
    test eax, eax
    jnz .cloudflare
.bedrock:
    mov rdi, [.p]
    mov rsi, [.plen]
    LSTR rdx, rcx, "amazon-bedrock"
    call str_eq
    test eax, eax
    jnz .aws
    mov rdi, [.cfg]
    LSTR rsi, rdx, "api"
    LSTR rcx, r8, "bedrock-converse-stream"
    call sutil_is
    test eax, eax
    jz .anthropic
.aws:
    mov rdi, [.env]
    call aws_configured
    test eax, eax
    jnz .cloudflare
.anthropic:
    mov rdi, [.p]
    mov rsi, [.plen]
    LSTR rdx, rcx, "anthropic"
    call str_eq
    test eax, eax
    jz .vertex
    mov rdi, [.env]
    LSTR rsi, rdx, "ANTHROPIC_AUTH_TOKEN"
    call smod_env_value
    test rax, rax
    jnz .cloudflare
.vertex:
    mov rdi, [.p]
    mov rsi, [.plen]
    LSTR rdx, rcx, "google-vertex"
    call str_eq
    test eax, eax
    jz .no
    mov rdi, [.env]
    call vertex_configured
    test eax, eax
    jz .no
.cloudflare:
    mov rdi, [.p]
    mov rsi, [.plen]
    mov rdx, [.env]
    call cloudflare_ready
    jmp .out
.no:
    xor eax, eax
.out:
    LEAVE
%undef .p
%undef .plen
%undef .rec
%undef .cfg
%undef .env
%undef .has
%undef .kind

; list_auth: the rule of --list-models (catalog/availability.rs provider_auth): a stored
; key is resolved, running its command.
; in  rdi, rsi = provider (lasting), rdx = auth.json node     out eax
PRIV list_auth
    ENTER 64
    %define .p      L(0)
    %define .plen   L(8)
    %define .rec    L(16)
    %define .cfg    L(24)
    %define .env    L(32)
    %define .has    L(40)
    %define .kind   L(48)
    mov [.p], rdi
    mov [.plen], rsi
    mov rdi, rdx
    mov rsi, [.p]
    mov rdx, [.plen]
    call json_get
    mov [.rec], rax
    JGET rax, "env"
    mov [.env], rax
    mov rdi, [.p]
    mov rsi, [.plen]
    call provider_config
    mov [.cfg], rax
    mov rdi, [.rec]
    call stored_kind
    mov [.kind], rax
    cmp eax, 3
    je .no
    cmp eax, 2
    jne .not_oauth
    mov rdi, [.p]
    mov rsi, [.plen]
    call sg_supported
    jmp .out
.not_oauth:
    mov rdi, [.p]
    mov rsi, [.plen]
    call bundled
    mov r12, rax                    ; builtin
    or rax, [.cfg]
    jz .no
    JGET qword [.cfg], "apiKey"
    test rax, rax
    jz .api_auth
    cmp byte [rax + JN.type], JT_STR
    je .stored
.api_auth:
    mov rdi, [.p]
    mov rsi, [.plen]
    LSTR rdx, rcx, "openai-codex"
    call str_eq
    test eax, eax
    jnz .no
    test r12, r12
    jnz .stored
    JGET qword [.cfg], "oauth"
    test rax, rax
    jz .stored
    cmp byte [rax + JN.type], JT_OBJ
    je .no
.stored:
    mov qword [.has], 0
    cmp qword [.kind], 1
    jne .checked
    JSTR qword [.rec], "key"
    test rax, rax
    jz .checked
    mov rdi, rax
    mov rsi, rdx
    mov rdx, [.env]
    call resolve_value
    test rax, rax
    js .checked
    test rdx, rdx
    setnz byte [.has]
.checked:
    cmp qword [.cfg], 0
    je .no_config
    cmp qword [.has], 0
    jne .yes
    cmp qword [.kind], 0
    jne .no_config
    JSTR qword [.cfg], "apiKey"
    test rax, rax
    jz .no_config
    mov rdi, rax
    mov rsi, rdx
    xor edx, edx
    call configured
    jmp .out
.no_config:
    cmp qword [.has], 0
    jne .cloudflare
    mov rdi, [.p]
    mov rsi, [.plen]
    call ambient_key
    test rax, rax
    jz .special
    mov rdi, rax
    mov rsi, rdx
    call is_subscription_token
    test eax, eax
    jz .cloudflare
.special:
    mov rdi, [.p]
    mov rsi, [.plen]
    LSTR rdx, rcx, "amazon-bedrock"
    call str_eq
    test eax, eax
    jz .vertex
%macro PRESENT 2                    ; name, jump when it is not set
    LSTR rdi, rsi, %1
    call env_get
    test rax, rax
    jz %2
    test rdx, rdx
    jz %2
%endmacro
    mov rdi, [.env]
    JGET rdi, "AWS_PROFILE"
    test rax, rax
    jz .aws_env
    cmp byte [rax + JN.type], JT_STR
    jne .aws_env
    cmp qword [rax + JN.len], 0
    jne .yes
.aws_env:
    PRESENT "AWS_PROFILE", .a1
    jmp .yes
.a1:
    PRESENT "AWS_CONTAINER_CREDENTIALS_RELATIVE_URI", .a2
    jmp .yes
.a2:
    PRESENT "AWS_CONTAINER_CREDENTIALS_FULL_URI", .a3
    jmp .yes
.a3:
    PRESENT "AWS_WEB_IDENTITY_TOKEN_FILE", .a4
    jmp .yes
.a4:
    PRESENT "AWS_ACCESS_KEY_ID", .no
    PRESENT "AWS_SECRET_ACCESS_KEY", .no
    jmp .yes
.vertex:
    mov rdi, [.p]
    mov rsi, [.plen]
    LSTR rdx, rcx, "google-vertex"
    call str_eq
    test eax, eax
    jz .anthropic
    mov rdi, [.env]
    call vertex_configured
    jmp .out
.anthropic:
    mov rdi, [.p]
    mov rsi, [.plen]
    LSTR rdx, rcx, "anthropic"
    call str_eq
    test eax, eax
    jz .no
    PRESENT "ANTHROPIC_AUTH_TOKEN", .b1
    jmp .yes
.b1:
    PRESENT "ANTHROPIC_OAUTH_TOKEN", .b2
    jmp .yes
.b2:
    PRESENT "ANTHROPIC_FEDERATION_RULE_ID", .no
    PRESENT "ANTHROPIC_ORGANIZATION_ID", .no
    PRESENT "ANTHROPIC_IDENTITY_TOKEN_FILE", .no
.yes:
    mov eax, 1
    jmp .out
.cloudflare:
    mov rdi, [.p]
    mov rsi, [.plen]
    mov rdx, [.env]
    call cloudflare_ready
    jmp .out
.no:
    xor eax, eax
.out:
    LEAVE
%undef .p
%undef .plen
%undef .rec
%undef .cfg
%undef .env
%undef .has
%undef .kind

; vertex_configured: application default credentials for Google Vertex.  in rdi = env
PRIV vertex_configured
    ENTER
    mov rbx, rdi
    LSTR rsi, rdx, "GOOGLE_CLOUD_PROJECT"
    call smod_env_value
    test rax, rax
    jnz .location
    mov rdi, rbx
    LSTR rsi, rdx, "GCLOUD_PROJECT"
    call smod_env_value
    test rax, rax
    jz .no
.location:
    mov rdi, rbx
    LSTR rsi, rdx, "GOOGLE_CLOUD_LOCATION"
    call smod_env_value
    test rax, rax
    jz .no
    mov rdi, rbx
    LSTR rsi, rdx, "GOOGLE_APPLICATION_CREDENTIALS"
    call smod_env_value
    test rax, rax
    jz .default
    lea rdi, [arena_env]
    mov rsi, rax
    call path_from_input
    JERR .no
    jmp .file
.default:
    call env_home
    test rax, rax
    jz .no
    mov rdi, rax
    mov rsi, rdx
    LSTR rdx, rcx, ".config/gcloud/application_default_credentials.json"
    call sutil_join
.file:
    mov rdi, rax
    mov rsi, rdx
    call file_kind
    cmp eax, S_IFREG
    sete al
    movzx eax, al
    LEAVE
.no:
    xor eax, eax
    LEAVE

; ---- listing ----

; add_models: the models of one provider.
; in  rdi = array, rsi, rdx = provider (lasting)
PRIV add_models
    ENTER 80
    %define .array  L(0)
    %define .p      L(8)
    %define .plen   L(16)
    %define .seen   L(24)
    %define .cfg    L(32)
    %define .id     L(40)
    %define .ilen   L(48)
    mov [.array], rdi
    mov [.p], rsi
    mov [.plen], rdx
    lea rdi, [arena_mod]
    call json_new_obj
    mov [.seen], rax
    mov rdi, [.p]
    mov rsi, [.plen]
    call provider_config
    mov [.cfg], rax
    mov rdi, [.p]
    mov rsi, [.plen]
    call bundled
    xor ebx, ebx
    test rax, rax
    jz .configured
    mov rdi, rax
    call json_first
    mov rbx, rax
.native:
    test rbx, rbx
    jz .configured
    mov rax, [rbx + JN.key]
    mov [.id], rax
    mov rax, [rbx + JN.klen]
    mov [.ilen], rax
    call .model
    mov rbx, [rbx + JN.next]
    jmp .native
.configured:
    JGET qword [.cfg], "models"
    mov rdi, rax
    test rax, rax
    jz .out
    call json_first
    mov rbx, rax
.definition:
    test rbx, rbx
    jz .out
    mov rdi, rbx
    xor esi, esi
    xor edx, edx
    call is_chat_def
    test eax, eax
    jz .skip
    JSTR rbx, "id"
    mov [.id], rax
    mov [.ilen], rdx
    call .model
.skip:
    mov rbx, [rbx + JN.next]
    jmp .definition
.out:
    LEAVE

.model:                             ; resolve .id and keep it once
    sub rsp, 8
    mov rdi, [.seen]
    mov rsi, [.id]
    mov rdx, [.ilen]
    call json_get
    test rax, rax
    jnz .done
    lea rdi, [arena_mod]
    call json_new_null
    mov r8, rax
    lea rdi, [arena_mod]
    mov rsi, [.seen]
    mov rdx, [.id]
    mov rcx, [.ilen]
    call json_set
    mov rdi, [.p]
    mov rsi, [.plen]
    mov rdx, [.id]
    mov rcx, [.ilen]
    call resolve
    mov r12, rax
    ; only models whose protocol Typo speaks
    mov rdi, rax
    LSTR rsi, rdx, "api"
    call sutil_get_str
    mov rsi, rax
    lea rdi, [apis]
    call in_table
    test eax, eax
    jz .done
    mov rdi, r12
    LSTR rsi, rdx, "headers"
    call json_remove
    mov rdi, r12
    LSTR rsi, rdx, "apiKey"
    call json_remove
    mov rdi, [.array]
    mov rsi, r12
    call json_push
.done:
    add rsp, 8
    ret
%undef .array
%undef .p
%undef .plen
%undef .seen
%undef .cfg
%undef .id
%undef .ilen

; enumerate: the models in provider order: the bundled providers by name, then those of
; models.json.     in  rdi = 1 for usable ones only
; out rax = array node in arena_mod; -E_MSG
PRIV enumerate
    ENTER 96
    %define .usable L(0)
    %define .auth   L(8)
    %define .array  L(16)
    %define .names  L(24)           ; BUF of STR
    %define .i      L(48)
    mov [.usable], rdi
    xor eax, eax
    mov [.names], rax
    mov [.names + 8], rax
    mov [.names + 16], rax
    mov qword [.auth], 0
    cmp qword [.usable], 0
    je .names_of
    call load_auth
    JERR .out
    mov [.auth], rax
    mov rdi, rax
    call json_first
    mov rbx, rax
.check:
    test rbx, rbx
    jz .names_of
    cmp byte [rbx + JN.type], JT_NULL
    je .bad_auth
    mov rbx, [rbx + JN.next]
    jmp .check
.bad_auth:
    ERRF "Invalid auth.json credential: expected an object"
    jmp .out
.names_of:
    call catalog
    mov rdi, rax
    call json_first
    mov rbx, rax
.bundled_name:
    test rbx, rbx
    jz .sorted
    lea rdi, [.names]
    mov rsi, [rbx + JN.key]
    mov rdx, [rbx + JN.klen]
    call buf_str
    mov rbx, [rbx + JN.next]
    jmp .bundled_name
.sorted:
    mov rdi, [.names + BUF.ptr]
    mov rsi, [.names + BUF.len]
    shr rsi, 4
    mov edx, STR_size
    lea rcx, [str_order]
    xor r8d, r8d
    call mem_sort
    call load_config
    JGET rax, "providers"
    mov rdi, rax
    test rax, rax
    jz .list
    call json_first
    mov rbx, rax
.config_name:
    test rbx, rbx
    jz .list
    mov rdi, [rbx + JN.key]
    mov rsi, [rbx + JN.klen]
    call shipped
    test rax, rax
    jnz .next_name
    lea rdi, [.names]
    mov rsi, [rbx + JN.key]
    mov rdx, [rbx + JN.klen]
    call buf_str
.next_name:
    mov rbx, [rbx + JN.next]
    jmp .config_name
.list:
    lea rdi, [arena_mod]
    call json_new_arr
    mov [.array], rax
    mov qword [.i], 0
.provider:
    mov rax, [.i]
    cmp rax, [.names + BUF.len]
    jae .done
    add qword [.i], STR_size
    mov rcx, [.names + BUF.ptr]
    mov r12, [rcx + rax + STR.ptr]
    mov r13, [rcx + rax + STR.len]
    cmp qword [.usable], 0
    je .add
    mov rdi, r12
    mov rsi, r13
    mov rdx, [.auth]
    lea rax, [has_credentials]
    cmp qword [.usable], 2
    jne .rule
    lea rax, [list_auth]
.rule:
    call rax
    test eax, eax
    jz .provider
.add:
    mov rdi, [.array]
    mov rsi, r12
    mov rdx, r13
    call add_models
    jmp .provider
.done:
    mov rax, [.array]
.out:
    mov rbx, rax
    lea rdi, [.names]
    call buf_free
    mov rax, rbx
    LEAVE
%undef .usable
%undef .auth
%undef .array
%undef .names
%undef .i

; cfg_models: in rdi = ARENA* for the result, esi = 1 for usable ones only
; out rax = array of model nodes; -E_MSG
FUNC cfg_models
    ENTER
    mov rbx, rdi
    mov edi, esi
    call enumerate
    JERR .out
    mov rdi, rbx
    mov rsi, rax
    call json_clone
.out:
    LEAVE

; ---- collation and search ----

; weights: in edi = byte   out eax = primary weight, edx = 1 for a capital
PRIV weights
    xor edx, edx
    mov eax, edi
    cmp edi, 0x80
    jae .high
    mov ecx, edi
    sub ecx, '0'
    cmp ecx, 10
    jb .digit
    mov ecx, edi
    or ecx, 32
    sub ecx, 'a'
    cmp ecx, 26
    jb .letter
    xor ecx, ecx
    lea r8, [punct_order]
.find:
    cmp byte [r8 + rcx], '0'
    je .control
    cmp byte [r8 + rcx], dil
    je .punct
    inc ecx
    jmp .find
.control:
    xor eax, eax
    ret
.punct:
    lea eax, [rcx + 1]
    ret
.digit:
    lea eax, [rcx + 100]
    ret
.letter:
    lea eax, [rcx + 200]
    cmp edi, 'Z'
    setbe dl
    ret
.high:
    add eax, 256
    ret

; collate: compare two names as the root collation does for ASCII.
; in  rdi, rsi = a, rdx, rcx = b       out eax <0, 0, >0
PRIV collate
    push rbx
    push r12
    push r13
    push r14
    push r15
    sub rsp, 16
    mov r12, rdi
    mov r13, rsi
    mov r14, rdx
    mov r15, rcx
    mov qword [rsp], 0              ; first difference in case
    xor ebx, ebx
.next:
    cmp rbx, r13
    jae .a_end
    cmp rbx, r15
    jae .more
    movzx edi, byte [r12 + rbx]
    call weights
    mov r9d, eax
    mov r10d, edx
    movzx edi, byte [r14 + rbx]
    call weights
    inc rbx
    sub r9d, eax
    jnz .primary
    cmp qword [rsp], 0
    jne .next
    sub r10d, edx
    movsxd rax, r10d
    mov [rsp], rax
    jmp .next
.primary:
    mov eax, r9d
    jmp .out
.a_end:
    cmp rbx, r15
    jb .less
    mov rax, [rsp]
    test rax, rax
    jnz .out
    mov rdi, r12
    mov rsi, r13
    mov rdx, r14
    mov rcx, r15
    call str_cmp
    jmp .out
.less:
    mov eax, -1
    jmp .out
.more:
    mov eax, 1
.out:
    add rsp, 16
    pop r15
    pop r14
    pop r13
    pop r12
    pop rbx
    ret

; by_name: order of the list.  rdi, rsi = rows {node, rank, ...}
PRIV by_name
    ENTER 16
    mov r12, [rdi]
    mov r13, [rsi]
%macro BY 1
    mov rdi, r12
    LSTR rsi, rdx, %1
    call sutil_get_str
    mov r14, rax
    mov r15, rdx
    mov rdi, r13
    LSTR rsi, rdx, %1
    call sutil_get_str
    mov rcx, rdx
    mov rdx, rax
    mov rdi, r14
    mov rsi, r15
    call collate
    test eax, eax
    jnz .out
%endmacro
    BY "provider"
    BY "id"
.out:
    LEAVE

; by_rank: the score first (mem_sort is stable).  rows {node, rank}
PRIV by_rank
    mov rax, [rdi + 8]
    cmp rax, [rsi + 8]
    jl .less
    jg .more
    xor eax, eax
    ret
.less:
    mov eax, -1
    ret
.more:
    mov eax, 1
    ret

; score_plain: Pi's fuzzy score of one word in a text; lower is better.
; in  rdi, rsi = text, rdx, rcx = word      out rax = score, edx = 1 when it matches
PRIV score_plain
    ENTER 48
    mov [L(0)], rdi
    mov [L(8)], rsi
    mov [L(16)], rdx
    mov [L(24)], rcx
    xor r8d, r8d                    ; position in the text
    mov r9, -1                      ; previous match
    mov r10d, 1                     ; at a boundary
    xor r11d, r11d                  ; run
    xor ebx, ebx                    ; total
    xor r12d, r12d                  ; position in the word
.needle:
    cmp r12, [L(24)]
    jae .matched
    mov rax, [L(16)]
    movzx r13d, byte [rax + r12]
.scan:
    cmp r8, [L(8)]
    jae .none
    mov rax, [L(0)]
    movzx r14d, byte [rax + r8]
    mov r15d, r10d                  ; boundary before this byte
    xor r10d, r10d
    cmp r14d, ' '
    je .mark
    cmp r14d, '-'
    je .mark
    cmp r14d, '_'
    je .mark
    cmp r14d, '.'
    je .mark
    cmp r14d, '/'
    je .mark
    cmp r14d, ':'
    je .mark
    mov eax, r14d
    sub eax, 9
    cmp eax, 5
    jae .compare
.mark:
    mov r10d, 1
.compare:
    cmp r14d, r13d
    je .hit
    inc r8
    jmp .scan
.hit:
    lea rax, [r9 + 1]
    cmp r8, rax
    jne .gap
    inc r11
    imul rax, r11, 50
    sub rbx, rax
    jmp .boundary
.gap:
    xor r11d, r11d
    test r9, r9
    js .boundary
    mov rax, r8
    sub rax, r9
    dec rax
    imul rax, rax, 20
    add rbx, rax
.boundary:
    test r15d, r15d
    jz .position
    sub rbx, 100
.position:
    add rbx, r8
    mov r9, r8
    inc r8
    inc r12
    jmp .needle
.matched:
    mov rdi, [L(0)]
    mov rsi, [L(8)]
    mov rdx, [L(16)]
    mov rcx, [L(24)]
    call str_eq
    test eax, eax
    jz .total
    sub rbx, 1000
.total:
    mov rax, rbx
    mov edx, 1
    LEAVE
.none:
    xor eax, eax
    xor edx, edx
    LEAVE

; score_word: score_plain, or with letters and digits of the word swapped.
PRIV score_word
    ENTER 64
    mov r12, rdi
    mov r13, rsi
    mov r14, rdx
    mov r15, rcx
    test rcx, rcx
    jz .empty
    call score_plain
    test edx, edx
    jnz .out
    ; where the run of letters turns into digits or back
    mov al, [r14]
    sub al, '0'
    cmp al, 10
    setb bl
    xor ecx, ecx
.split:
    cmp rcx, r15
    jae .none
    mov al, [r14 + rcx]
    sub al, '0'
    cmp al, 10
    setb al
    cmp al, bl
    jne .at
    inc rcx
    jmp .split
.at:
    mov [L(0)], rcx
    ; the rest must be all of the other kind
    mov r8, rcx
.other:
    cmp r8, r15
    jae .checked
    movzx eax, byte [r14 + r8]
    test bl, bl
    jnz .want_letter
    sub eax, '0'
    cmp eax, 10
    jae .none
    jmp .next_other
.want_letter:
    or eax, 32
    sub eax, 'a'
    cmp eax, 26
    jae .none
.next_other:
    inc r8
    jmp .other
.checked:
    ; and the first part all of one kind
    xor r8d, r8d
.first:
    cmp r8, [L(0)]
    jae .swap
    movzx eax, byte [r14 + r8]
    test bl, bl
    jnz .first_digit
    or eax, 32
    sub eax, 'a'
    cmp eax, 26
    jae .none
    jmp .next_first
.first_digit:
    sub eax, '0'
    cmp eax, 10
    jae .none
.next_first:
    inc r8
    jmp .first
.swap:
    lea rdi, [arena_env]
    mov rsi, [L(0)]
    lea rsi, [r14 + rsi]
    mov rdx, r15
    sub rdx, [L(0)]
    mov rcx, r14
    mov r8, [L(0)]
    call sutil_concat
    mov rcx, rdx
    mov rdx, rax
    mov rdi, r12
    mov rsi, r13
    call score_plain
    test edx, edx
    jz .none
    add rax, 50
    jmp .out
.empty:
    xor eax, eax
    mov edx, 1
    jmp .out
.none:
    xor edx, edx
.out:
    LEAVE

; search_name: "provider id id" lowered.  in rdi = BUF*, rsi = model
PRIV search_name
    ENTER BUF_size + 8
    mov rbx, rdi
    mov r12, rsi
    xor eax, eax
    mov [L(0)], rax
    mov [L(8)], rax
    mov [L(16)], rax
%macro PART 1
    mov rdi, r12
    LSTR rsi, rdx, %1
    call sutil_get_str
    mov rsi, rax
    lea rdi, [L(0)]
    call buf_append
%endmacro
    PART "provider"
    lea rdi, [L(0)]
    mov esi, ' '
    call buf_byte
    PART "id"
    lea rdi, [L(0)]
    mov esi, ' '
    call buf_byte
    PART "id"
    mov qword [rbx + BUF.len], 0
    mov rdi, rbx
    mov rsi, [L(BUF.ptr)]
    mov rdx, [L(BUF.len)]
    call str_lower
    lea rdi, [L(0)]
    call buf_free
    LEAVE

; words: the lowered words of a query, split at white space and '/'.
; in  rdi = BUF* of STR, rsi, rdx = query (lowered in arena_env)
PRIV words
    ENTER
    mov rbx, rdi
    mov r12, rsi
    lea r13, [rsi + rdx]
.next:
    cmp r12, r13
    jae .out
    movzx eax, byte [r12]
    cmp al, '/'
    je .skip
    cmp al, ' '
    je .skip
    sub eax, 9
    cmp eax, 5
    jb .skip
    mov r14, r12
.word:
    inc r14
    cmp r14, r13
    jae .end
    movzx eax, byte [r14]
    cmp al, '/'
    je .end
    cmp al, ' '
    je .end
    sub eax, 9
    cmp eax, 5
    jae .word
.end:
    mov rdi, rbx
    mov rsi, r12
    mov rdx, r14
    sub rdx, r12
    call buf_str
    mov r12, r14
    jmp .next
.skip:
    inc r12
    jmp .next
.out:
    LEAVE

; lowered: a lowered copy.  in rdi, rsi = text     out rax, rdx (arena_env)
PRIV lowered
    ENTER BUF_size + 8
    mov r12, rdi
    mov r13, rsi
    xor eax, eax
    mov [L(0)], rax
    mov [L(8)], rax
    mov [L(16)], rax
    lea rdi, [L(0)]
    mov rsi, r12
    mov rdx, r13
    call str_lower
    lea rdi, [arena_env]
    lea rsi, [L(0)]
    call buf_dup
    mov r12, rax
    mov r13, rdx
    lea rdi, [L(0)]
    call buf_free
    mov rax, r12
    mov rdx, r13
    LEAVE

; quantity: 1000000 -> "1M", 128000 -> "128K", as JavaScript's toFixed(1) rounds.
; in  rdi = BUF*, rsi = number (0: "-")
PRIV quantity
    ENTER
    mov rbx, rdi
    mov r12, rsi
    test rsi, rsi
    jz .dash
    mov r13, 1000000
    mov r14d, 'M'
    cmp rsi, r13
    jae .unit
    mov r13d, 1000
    mov r14d, 'K'
    cmp rsi, r13
    jae .unit
    call buf_u64
    LEAVE
.dash:
    mov esi, '-'
    call buf_byte
    LEAVE
.unit:
    mov rax, r12
    xor edx, edx
    div r13
    mov r15, rax                    ; whole units
    test rdx, rdx
    jz .whole
    lea rax, [rdx * 4]
    cmp rax, r13
    je .tie
    lea rcx, [r13 + r13 * 2]
    cmp rax, rcx
    je .tie
    ; one decimal, rounded to the nearest
    cvtsi2sd xmm0, r12
    cvtsi2sd xmm1, r13
    divsd xmm0, xmm1
    mov rdi, rbx
    mov esi, 1
    call buf_f64_fixed
    jmp .suffix
.tie:
    imul rax, rdx, 10
    xor edx, edx
    div r13
    inc rax
    mov r12, rax
    mov rdi, rbx
    mov rsi, r15
    call buf_u64
    mov rdi, rbx
    mov esi, '.'
    call buf_byte
    mov rdi, rbx
    mov rsi, r12
    call buf_u64
    jmp .suffix
.whole:
    mov rdi, rbx
    mov rsi, r15
    call buf_u64
.suffix:
    mov rdi, rbx
    mov esi, r14d
    call buf_byte
    LEAVE

; printable: text without control characters and escape sequences.
; in  rdi = BUF*, rsi, rdx = text
PRIV printable
    ENTER
    mov rbx, rdi
    mov r12, rsi
    lea r13, [rsi + rdx]
.next:
    cmp r12, r13
    jae .out
    movzx esi, byte [r12]
    inc r12
    cmp esi, 27
    je .escape
    cmp esi, 0x20
    jb .next
    cmp esi, 0x7f
    je .next
    cmp esi, 0xc2
    jne .put
    cmp r12, r13
    jae .put
    movzx eax, byte [r12]
    cmp eax, 0xa0
    jae .put
    inc r12
    jmp .next
.put:
    mov rdi, rbx
    call buf_byte
    jmp .next
.escape:
    cmp r12, r13
    jae .out
    cmp byte [r12], '['
    jne .next
    inc r12
.final:
    cmp r12, r13
    jae .out
    movzx eax, byte [r12]
    inc r12
    cmp al, 0x40
    jb .final
    jmp .next
.out:
    LEAVE

; login_help: what to do without a key.  in rdi = BUF*
PRIV login_help
    sub rsp, 8
    LSTR rsi, rdx, "Use /login or /provider (or /setup) to add a provider, API key, or custom model."
    call buf_append
    add rsp, 8
    ret

; cfg_provider_name: the name models.json gives a provider.
; in  rdi, rsi = provider id        out rax, rdx = name; 0, 0 when it gives none
FUNC cfg_provider_name
    push rdi
    push rsi
    sub rsp, 8
    JGET [m_config], "providers"
    mov rdi, rax
    mov rsi, [rsp + 16]
    mov rdx, [rsp + 8]
    add rsp, 24
    sub rsp, 8
    call json_get
    mov rdi, rax
    LSTR rsi, rdx, "name"
    call json_get_str
    add rsp, 8
    ret

; cfg_models_error: why models.json could not be used.  out rax, rdx = text; 0, 0 when it could
FUNC cfg_models_error
    sub rsp, 8
    call load_config
    add rsp, 8
    mov rax, [m_config_err]
    mov rdx, [m_config_err + 8]
    ret

; cfg_api_notes: which models of models.json are hidden because Typo does not know their api.
; in  rdi = BUF* to append to, rsi, rdx = text before each note
FUNC cfg_api_notes
    ENTER 32
    mov [L(0)], rdi
    mov [L(8)], rsi
    mov [L(16)], rdx
    call load_config
    JGET qword [m_config], "providers"
    mov rdi, rax
    call json_first
    mov rbx, rax
.unknown:
    test rbx, rbx
    jz .out
    JGET rbx, "models"
    mov rdi, rax
    test rax, rax
    jz .next_unknown
    call json_first
    mov r12, rax
.model:
    test r12, r12
    jz .next_unknown
    mov rdi, r12
    xor esi, esi
    xor edx, edx
    call is_chat_def
    test eax, eax
    jz .next_model
    JSTR r12, "api"
    test rax, rax
    jnz .api
    JSTR rbx, "api"
    test rax, rax
    jz .next_model
.api:
    mov r13, rax
    mov r14, rdx
    lea rdi, [apis]
    mov rsi, rax
    call in_table
    test eax, eax
    jnz .next_model
    STREQ r13, r14, "pi-virtual"
    jnz .next_model
    mov rdi, [L(0)]
    mov rsi, [L(8)]
    mov rdx, [L(16)]
    call buf_append
    mov rcx, [L(0)]
    BFMT rcx, "models.json: Typo does not know the api %c%s%c of provider %c%s%c, so the models that use it are hidden. Most servers use %c%s%c; others are %c%s%c, %c%s%c and %c%s%c.", 34, r13, r14, 34, 34, qword [rbx + JN.key], qword [rbx + JN.klen], 34, 34, completions_word, 18, 34, 34, responses_word, 16, 34, 34, messages_word, 18, 34, 34, google_word, 20, 34
    jmp .next_unknown
.next_model:
    mov r12, [r12 + JN.next]
    jmp .model
.next_unknown:
    mov rbx, [rbx + JN.next]
    jmp .unknown
.out:
    LEAVE

; warnings: what --list-models says about models.json.
PRIV list_warnings
    ENTER BUF_size + 8
    call load_config
    cmp qword [m_config_err], 0
    je .apis
    ERRLN "Warning: errors loading models.json:%c%s", 10, qword [m_config_err], qword [m_config_err + 8]
    jmp .out
.apis:
    xor eax, eax
    mov [L(0)], rax
    mov [L(8)], rax
    mov [L(16)], rax
    lea rdi, [L(0)]
    LSTR rsi, rdx, 10, "Warning: "
    call cfg_api_notes
    mov rsi, [L(BUF.len)]
    test rsi, rsi
    jz .names
    mov rdi, [L(0)]
    inc rdi                         ; the first newline
    dec rsi
    ERRLN "%s", rdi, rsi
    lea rdi, [L(0)]
    call buf_free
.names:
    JGET qword [m_config], "providers"
    mov r15, rax
    test rax, rax
    jz .out
    call load_auth
    test rax, rax
    js .out
    mov r14, rax
    mov rdi, r15
    call json_first
    mov rbx, rax
.unset:
    test rbx, rbx
    jz .out
    mov rdi, r14
    mov rsi, [rbx + JN.key]
    mov rdx, [rbx + JN.klen]
    call json_get
    test rax, rax
    jz .spec
    cmp byte [rax + JN.type], JT_OBJ
    je .next_unset
.spec:
    JSTR rbx, "apiKey"
    test rax, rax
    jz .next_unset
    test rdx, rdx
    jz .next_unset
    cmp byte [rax], '$'
    jne .next_unset
    mov r12, rax
    mov r13, rdx
    xor eax, eax
    mov [L(0)], rax
    mov [L(8)], rax
    mov [L(16)], rax
    sub rsp, BUF_size + 8
    mov qword [rsp], 0
    mov qword [rsp + 8], 0
    mov qword [rsp + 16], 0
    mov rdi, rsp
    mov rsi, r12
    mov rdx, r13
    xor ecx, ecx
    lea r8, [L(0)]
    call smod_expand
    mov rdi, rsp
    call buf_free
    add rsp, BUF_size + 8
    cmp qword [L(BUF.len)], 0
    je .freed
    ERRLN "Warning: %s is not set, so the models of provider %c%s%c are hidden.", qword [L(BUF.ptr)], qword [L(BUF.len)], 34, qword [rbx + JN.key], qword [rbx + JN.klen], 34
.freed:
    lea rdi, [L(0)]
    call buf_free
.next_unset:
    mov rbx, [rbx + JN.next]
    jmp .unset
.out:
    LEAVE

section .rodata
completions_word: db "openai-completions"
responses_word:   db "openai-responses"
messages_word:    db "anthropic-messages"
google_word:      db "google-generative-ai"
section .text

; smod_list: --list-models.  in rdi, rsi = query (rdi = 0: none)   out rax = 0 / -E_MSG
FUNC smod_list
    ENTER 256
    %define .query  L(0)
    %define .qlen   L(8)
    %define .rows   L(16)           ; BUF of {node, rank}
    %define .words  L(40)           ; BUF of STR
    %define .name   L(64)           ; BUF
    %define .cells  L(88)           ; BUF of STR, six per row
    %define .out    L(112)          ; BUF
    %define .cell   L(136)          ; BUF
    %define .width  L(160)          ; six qwords
    %define .i      L(208)
    %define .strict L(216)
    mov [.query], rdi
    mov [.qlen], rsi
    lea rdi, [.rows]
    mov ecx, (BUF_size * 6) / 8
    xor eax, eax
    rep stosq
%assign k 0
%rep 6
    mov qword [.width + 8 * k], 0
%assign k k + 1
%endrep
    mov edi, 2
    call enumerate
    JERR .out_of
    mov r12, rax
    call list_warnings
    mov rdi, r12
    call json_first
    mov rbx, rax
.row:
    test rbx, rbx
    jz .sort
    sub rsp, 16
    mov [rsp], rbx
    mov qword [rsp + 8], 0
    lea rdi, [.rows]
    mov rsi, rsp
    mov edx, 16
    call buf_append
    add rsp, 16
    mov rbx, [rbx + JN.next]
    jmp .row
.sort:
    mov rsi, [.rows + BUF.len]
    shr rsi, 4
    cmp rsi, 2
    jb .none_check
    mov rdi, [.rows + BUF.ptr]
    mov edx, 16
    lea rcx, [by_name]
    xor r8d, r8d
    call mem_sort
.none_check:
    cmp qword [.rows + BUF.len], 0
    jne .filter
    lea rdi, [.out]
    LSTR rsi, rdx, "No models available. "
    call buf_append
    lea rdi, [.out]
    call login_help
    jmp .newline
.filter:
    cmp qword [.query], 0
    je .table
    mov rdi, [.query]
    mov rsi, [.qlen]
    call str_trim_js
    mov rdi, rax
    mov rsi, rdx
    call lowered
    lea rdi, [.words]
    mov rsi, rax
    call words
    cmp qword [.words + BUF.len], 0
    je .table
    ; does any model hold all the words?
    xor r14d, r14d                  ; row
    xor r15d, r15d                  ; rows kept
    mov qword [.strict], 1
.pass:
    mov r14, 0
    mov r15, 0
.match:
    cmp r14, [.rows + BUF.len]
    jae .matched
    mov rax, [.rows + BUF.ptr]
    mov r12, [rax + r14]
    add r14, 16
    lea rdi, [.name]
    mov rsi, r12
    call search_name
    xor r13d, r13d                  ; word
    xor ebx, ebx                    ; score
.word:
    cmp r13, [.words + BUF.len]
    jae .keep
    mov rax, [.words + BUF.ptr]
    mov rdx, [rax + r13 + STR.ptr]
    mov rcx, [rax + r13 + STR.len]
    add r13, STR_size
    mov rdi, [.name + BUF.ptr]
    mov rsi, [.name + BUF.len]
    cmp qword [.strict], 0
    je .fuzzy
    call str_find
    test rax, rax
    js .match
    jmp .word
.fuzzy:
    call score_word
    test edx, edx
    jz .match
    add rbx, rax
    jmp .word
.keep:
    cmp qword [.strict], 0
    je .store
    ; a provider or model of exactly that name comes first
    mov ebx, 1
%macro EXACT 1
    mov rdi, r12
    LSTR rsi, rdx, %1
    call sutil_get_str
    mov rdi, rax
    mov rsi, rdx
    call lowered
    mov rsi, rax
    mov rdi, rdx
    call is_word
    test eax, eax
    jnz .exact
%endmacro
    EXACT "provider"
    EXACT "id"
    jmp .store
.exact:
    xor ebx, ebx
.store:
    mov rax, [.rows + BUF.ptr]
    mov [rax + r15], r12
    ; fuzzy scores are used for filtering only, as --list-models keeps the order
    cmp qword [.strict], 0
    jne .rank
    xor ebx, ebx
.rank:
    mov [rax + r15 + 8], rbx
    add r15, 16
    jmp .match
.matched:
    test r15, r15
    jnz .kept
    cmp qword [.strict], 0
    je .kept
    mov qword [.strict], 0
    jmp .pass
.kept:
    mov [.rows + BUF.len], r15
    mov rsi, r15
    shr rsi, 4
    cmp rsi, 2
    jb .table
    mov rdi, [.rows + BUF.ptr]
    mov edx, 16
    lea rcx, [by_rank]
    xor r8d, r8d
    call mem_sort
.table:
    ; the heading, then one row per model
%macro CELL 2
    lea rdi, [.cells]
    mov rsi, %1
    mov rdx, %2
    call buf_str
%endmacro
%macro TITLE 1
    LSTR r12, r13, %1
    CELL r12, r13
%endmacro
    TITLE "provider"
    TITLE "model"
    TITLE "context"
    TITLE "max-out"
    TITLE "thinking"
    TITLE "images"
    mov qword [.i], 0
.cells_of:
    mov rax, [.i]
    cmp rax, [.rows + BUF.len]
    jae .filled
    add qword [.i], 16
    mov rcx, [.rows + BUF.ptr]
    mov rbx, [rcx + rax]
%macro TEXTCELL 1
    mov rdi, rbx
    LSTR rsi, rdx, %1
    call sutil_get_str
    mov r12, rax
    mov r13, rdx
    mov qword [.cell + BUF.len], 0
    lea rdi, [.cell]
    mov rsi, r12
    mov rdx, r13
    call printable
    call .keep_cell
%endmacro
%macro NUMCELL 1
    JGET rbx, %1
    mov rdi, rax
    call json_i64
    xor r12d, r12d
    test edx, edx
    jz %%put
    test rax, rax
    cmovns r12, rax
%%put:
    mov qword [.cell + BUF.len], 0
    lea rdi, [.cell]
    mov rsi, r12
    call quantity
    call .keep_cell
%endmacro
    TEXTCELL "provider"
    TEXTCELL "id"
    NUMCELL "contextWindow"
    NUMCELL "maxTokens"
    JGET rbx, "reasoning"
    xor r12d, r12d
    test rax, rax
    jz .yes_no
    cmp byte [rax + JN.type], JT_BOOL
    jne .yes_no
    movzx r12d, byte [rax + JN.flag]
.yes_no:
    call .yes_cell
    JGET rbx, "input"
    mov rdi, rax
    xor r12d, r12d
    test rax, rax
    jz .image_cell
    call json_first
    mov r13, rax
.image:
    test r13, r13
    jz .image_cell
    mov rdi, r13
    LSTR rsi, rdx, "image"
    call json_is
    or r12d, eax
    mov r13, [r13 + JN.next]
    jmp .image
.image_cell:
    call .yes_cell
    jmp .cells_of
.filled:
    cmp qword [.cells + BUF.len], 6 * STR_size
    jne .widths
    lea rdi, [.out]
    LSTR rsi, rdx, "No models matching "
    call buf_append
    lea rdi, [.out]
    mov esi, '"'
    call buf_byte
    lea rdi, [.out]
    mov rsi, [.query]
    mov rdx, [.qlen]
    call buf_append
    lea rdi, [.out]
    mov esi, '"'
    call buf_byte
    jmp .newline
.widths:
    xor r14d, r14d                  ; offset
    xor r15d, r15d                  ; column
.measure:
    cmp r14, [.cells + BUF.len]
    jae .write
    mov rax, [.cells + BUF.ptr]
    mov rdi, [rax + r14 + STR.ptr]
    mov rsi, [rax + r14 + STR.len]
    call utf16_len
    cmp rax, [.width + r15 * 8]
    jbe .narrow
    mov [.width + r15 * 8], rax
.narrow:
    add r14, STR_size
    inc r15
    cmp r15, 6
    jb .measure
    xor r15d, r15d
    jmp .measure
.write:
    xor r14d, r14d
    xor r15d, r15d
.put:
    cmp r14, [.cells + BUF.len]
    jae .flush
    mov rax, [.cells + BUF.ptr]
    mov r12, [rax + r14 + STR.ptr]
    mov r13, [rax + r14 + STR.len]
    add r14, STR_size
    test r15, r15
    jz .value
    lea rdi, [.out]
    LSTR rsi, rdx, "  "
    call buf_append
.value:
    lea rdi, [.out]
    mov rsi, r12
    mov rdx, r13
    call buf_append
    mov rdi, r12
    mov rsi, r13
    call utf16_len
    mov rdx, [.width + r15 * 8]
    sub rdx, rax
    lea rdi, [.out]
    mov esi, ' '
    call buf_fill
    inc r15
    cmp r15, 6
    jb .put
    lea rdi, [.out]
    mov esi, 10
    call buf_byte
    xor r15d, r15d
    jmp .put
.newline:
    lea rdi, [.out]
    mov esi, 10
    call buf_byte
.flush:
    mov rdi, [.out + BUF.ptr]
    mov rsi, [.out + BUF.len]
    call out_write
    xor eax, eax
.out_of:
    mov rbx, rax
    lea rdi, [.rows]
    call buf_free
    lea rdi, [.words]
    call buf_free
    lea rdi, [.name]
    call buf_free
    lea rdi, [.cells]
    call buf_free
    lea rdi, [.out]
    call buf_free
    lea rdi, [.cell]
    call buf_free
    mov rax, rbx
    LEAVE

.keep_cell:                         ; the text of .cell into .cells
    sub rsp, 8
    lea rdi, [arena_env]
    lea rsi, [.cell]
    call buf_dup
    lea rdi, [.cells]
    mov rsi, rax
    call buf_str
    add rsp, 8
    ret
.yes_cell:                          ; r12d = 1 yes
    sub rsp, 8
    LSTR rsi, rdx, "no"
    test r12d, r12d
    jz .said
    LSTR rsi, rdx, "yes"
.said:
    lea rdi, [.cells]
    call buf_str
    add rsp, 8
    ret

; is_word: in rsi = text, rdi = length, [.words]     (only inside smod_list)
%undef .query
%undef .qlen
%undef .rows
%undef .words
%undef .name
%undef .cells
%undef .out
%undef .cell
%undef .width
%undef .i
%undef .strict

; is_word: is a text one of the query's words?  in rsi, rdi = text, length; uses the
; caller's frame: rbp = smod_list's
PRIV is_word
    push rbx
    push r12
    push r13
    mov r12, rsi
    mov r13, rdi
    xor ebx, ebx
.next:
    cmp rbx, [rbp - 304 + 48]
    jae .no
    mov rax, [rbp - 304 + 40]
    mov rdi, r12
    mov rsi, r13
    mov rdx, [rax + rbx + STR.ptr]
    mov rcx, [rax + rbx + STR.len]
    add rbx, STR_size
    call str_eq
    test eax, eax
    jz .next
    jmp .out
.no:
    xor eax, eax
.out:
    pop r13
    pop r12
    pop rbx
    ret

; utf16_len: length in UTF-16 units.  in rdi, rsi = UTF-8   out rax
PRIV utf16_len
    xor eax, eax
.next:
    test rsi, rsi
    jz .out
    mov cl, [rdi]
    mov dl, cl
    and dl, 0xc0
    cmp dl, 0x80
    je .step
    inc rax
    cmp cl, 0xf0
    jb .step
    inc rax
.step:
    inc rdi
    dec rsi
    jmp .next
.out:
    ret

; ---- choosing a model ----

section .bss
m_level:        resb STR_size       ; thinking level written after the chosen model
global m_fallback, m_quiet
m_fallback:     resq 1              ; cli_model made up a model for an id the provider lacks
m_quiet:        resq 1              ; cli_model says nothing about it
m_note:         resb STR_size       ; a session's model that could not be restored
m_key_provider: resb STR_size       ; the provider --api-key belongs to
section .text

; exact_ref: the one model a reference names: "provider/id" or an id.
; in  rdi = array, rsi, rdx = reference      out rax = model or 0 (also when ambiguous)
PRIV exact_ref
    ENTER 64
    mov r12, rdi
    mov rdi, rsi
    mov rsi, rdx
    call str_trim_js
    mov r13, rax                    ; whole reference
    mov r14, rdx
    test rdx, rdx
    jz .none
    mov rdi, rax
    mov rsi, rdx
    mov edx, '/'
    call str_find_byte
    test rax, rax
    js .whole
    mov rbx, rax
    mov rdi, r13
    mov rsi, rax
    call str_trim_js
    mov [L(0)], rax                 ; provider
    mov [L(8)], rdx
    lea rdi, [r13 + rbx + 1]
    mov rsi, r14
    sub rsi, rbx
    dec rsi
    call str_trim_js
    mov [L(16)], rax                ; id
    mov [L(24)], rdx
    jmp .search
.whole:
    mov qword [L(0)], 0
    mov [L(16)], r13
    mov [L(24)], r14
.search:
    mov rdi, r12
    call json_first
    mov rbx, rax
    mov qword [L(32)], 0            ; found
    xor r15d, r15d                  ; matches
.model:
    test rbx, rbx
    jz .counted
    cmp qword [L(0)], 0
    je .id
    mov rdi, rbx
    LSTR rsi, rdx, "provider"
    call sutil_get_str
    mov rdi, rax
    mov rsi, rdx
    mov rdx, [L(0)]
    mov rcx, [L(8)]
    call str_eq_ci
    test eax, eax
    jz .step
.id:
    mov rdi, rbx
    LSTR rsi, rdx, "id"
    call sutil_get_str
    mov rdi, rax
    mov rsi, rdx
    mov rdx, [L(16)]
    mov rcx, [L(24)]
    call str_eq_ci
    test eax, eax
    jz .step
    mov [L(32)], rbx
    inc r15d
.step:
    mov rbx, [rbx + JN.next]
    jmp .model
.counted:
    cmp r15d, 1
    jne .more
    mov rax, [L(32)]
    jmp .out
.more:
    test r15d, r15d
    jnz .none
    cmp qword [L(0)], 0             ; the id itself may contain a slash
    je .none
    jmp .whole
.none:
    xor eax, eax
.out:
    LEAVE

; dated: does an id end in -YYYYMMDD?  in rdi, rsi = id   out eax
PRIV dated
    cmp rsi, 9
    jb .no
    cmp byte [rdi + rsi - 9], '-'
    jne .no
    mov ecx, 8
.digit:
    mov al, [rdi + rsi - 1]
    sub al, '0'
    cmp al, 10
    jae .no
    dec rsi
    dec ecx
    jnz .digit
    mov eax, 1
    ret
.no:
    xor eax, eax
    ret

; partial: exact reference, else the best model whose id or name holds the text: an
; undated id before a dated one, then the id that sorts last.
; in  rdi = array, rsi, rdx = pattern      out rax = model or 0
PRIV partial
    ENTER 64
    mov r12, rdi
    mov r13, rsi
    mov r14, rdx
    call exact_ref
    test rax, rax
    jnz .out
    mov rdi, r13
    mov rsi, r14
    call lowered
    mov [L(0)], rax
    mov [L(8)], rdx
    mov qword [L(16)], 0            ; best
    mov rdi, r12
    call json_first
    mov rbx, rax
.model:
    test rbx, rbx
    jz .done
%macro HOLDS 1
    mov rdi, rbx
    LSTR rsi, rdx, %1
    call sutil_get_str
    mov rdi, rax
    mov rsi, rdx
    call lowered
    mov rdi, rax
    mov rsi, rdx
    mov rdx, [L(0)]
    mov rcx, [L(8)]
    call str_find
    test rax, rax
    jns .candidate
%endmacro
    HOLDS "id"
    HOLDS "name"
    jmp .step
.candidate:
    mov rdi, rbx
    LSTR rsi, rdx, "id"
    call sutil_get_str
    mov r12, rax
    mov r13, rdx
    mov rdi, rax
    mov rsi, rdx
    call dated
    xor eax, 1
    mov r14d, eax                   ; 1: not dated
    mov rdi, r12
    mov rsi, r13
    call lowered
    cmp qword [L(16)], 0
    je .take
    cmp r14, [L(24)]
    jb .step
    ja .take
    mov r12, rax
    mov r13, rdx
    mov rdi, rax
    mov rsi, rdx
    mov rdx, [L(32)]
    mov rcx, [L(40)]
    call str_cmp
    test eax, eax
    jle .step                       ; the earlier of equals wins
    mov rax, r12
    mov rdx, r13
.take:
    mov [L(16)], rbx
    mov [L(24)], r14
    mov [L(32)], rax
    mov [L(40)], rdx
.step:
    mov rbx, [rbx + JN.next]
    jmp .model
.done:
    mov rax, [L(16)]
.out:
    LEAVE

; level_of: is a text a thinking level?  in rdi, rsi     out eax
PRIV level_of
    mov rdx, rsi
    mov rsi, rdi
    lea rdi, [levels]
    jmp in_table

; parse_pattern: "pattern[:level]".
; in  rdi = array, rsi, rdx = pattern, rcx = 1 strict (only real levels are suffixes)
; out rax = model or 0, rdx, rcx = level (rdx = 0 none)
PRIV parse_pattern
    ENTER 80
    mov r12, rdi
    mov r13, rsi
    mov r14, rdx
    mov [L(0)], rcx
    mov qword [L(8)], 0             ; level
    mov qword [L(16)], 0
    mov qword [L(24)], 0            ; an invalid suffix was seen
.try:
    mov rdi, r12
    mov rsi, r13
    mov rdx, r14
    call partial
    test rax, rax
    jnz .found
    mov rdi, r13
    mov rsi, r14
    mov edx, ':'
    call str_rfind_byte
    test rax, rax
    js .none
    mov r15, rax
    lea rbx, [r13 + rax + 1]
    mov rsi, r14
    sub rsi, rax
    dec rsi
    mov [L(32)], rsi
    mov rdi, rbx
    call level_of
    test eax, eax
    jz .invalid
    cmp qword [L(8)], 0
    jne .shorter
    mov [L(8)], rbx
    mov rax, [L(32)]
    mov [L(16)], rax
    jmp .shorter
.invalid:
    cmp qword [L(0)], 0
    jne .none
    cmp qword [L(24)], 0
    jne .shorter
    mov qword [L(24)], 1
    mov [L(40)], r13
    mov [L(48)], r14
    mov [L(56)], rbx
.shorter:
    mov r14, r15
    jmp .try
.found:
    cmp qword [L(24)], 0
    je .level
    mov [L(64)], rax
    ERRLN "Warning: Invalid thinking level %c%s%c in pattern %c%s%c. Using default instead.", 34, qword [L(56)], qword [L(32)], 34, 34, qword [L(40)], qword [L(48)], 34
    mov rax, [L(64)]
    xor edx, edx
    xor ecx, ecx
    jmp .out
.level:
    mov rdx, [L(8)]
    mov rcx, [L(16)]
    jmp .out
.none:
    xor eax, eax
    xor edx, edx
    xor ecx, ecx
.out:
    LEAVE

; of_provider: the models of one provider (name matched without case).
; in  rdi = array, rsi, rdx = provider     out rax = new array (arena_mod), rdx = count
PRIV of_provider
    ENTER 16
    mov r12, rsi
    mov r13, rdx
    mov r15, rdi
    lea rdi, [arena_mod]
    call json_new_arr
    mov r14, rax
    mov rdi, r15
    call json_first
    mov rbx, rax
.model:
    test rbx, rbx
    jz .done
    mov rdi, rbx
    LSTR rsi, rdx, "provider"
    call sutil_get_str
    mov rdi, rax
    mov rsi, rdx
    mov rdx, r12
    mov rcx, r13
    call str_eq_ci
    mov r15, [rbx + JN.next]
    test eax, eax
    jz .step
    lea rdi, [arena_mod]
    mov rsi, rbx
    call json_clone
    mov rsi, rax
    mov rdi, r14
    call json_push
.step:
    mov rbx, r15
    jmp .model
.done:
    mov rax, r14
    mov rdx, [r14 + JN.len]
    LEAVE

; signed_in: is the provider of a model in the authenticated list?
; in  rdi = model, rsi = auth node     out eax
PRIV signed_in
    push rbx
    mov rbx, rsi
    LSTR rsi, rdx, "provider"
    call sutil_get_str
    mov rdi, rax
    mov rsi, rdx
    mov rdx, rbx
    call has_credentials
    pop rbx
    ret

; cli_model: the model named by --provider and --model (model_scope.rs).
; in  rdi = ARGS*      out rax = model node, or -E_MSG; sets m_level
FUNC cli_model
    ENTER 192
    %define .args   L(0)
    %define .all    L(8)
    %define .auth   L(16)
    %define .in     L(24)
    %define .ilen   L(32)
    %define .prov   L(40)           ; canonical provider, 0 none
    %define .plen   L(48)
    %define .pre    L(56)           ; length of the text before '/', -1 none
    %define .group  L(64)
    %define .raw    L(72)           ; array: models whose id is the input
    %define .pat    L(80)
    %define .patlen L(88)
    %define .only   L(96)           ; the one signed-in among raw, when it is one
    %define .count  L(104)
    mov [.args], rdi
    mov rax, [rdi + ARGS.model + STR.ptr]
    mov [.in], rax
    mov rax, [rdi + ARGS.model + STR.len]
    mov [.ilen], rax
    xor edi, edi
    call enumerate
    JERR .out
    mov [.all], rax
    cmp qword [rax + JN.len], 0
    jne .some
    ERRF "Error: No models available. Check your installation or add models to models.json."
    jmp .out
.some:
    call load_auth
    JERR .out
    mov [.auth], rax
    mov qword [.prov], 0
    mov qword [.pre], -1
    mov rdi, [.in]
    mov rsi, [.ilen]
    mov edx, '/'
    call str_find_byte
    test rax, rax
    js .explicit
    mov [.pre], rax
.explicit:
    mov rax, [.args]
    mov r12, [rax + ARGS.provider + STR.ptr]
    mov r13, [rax + ARGS.provider + STR.len]
    test r12, r12
    jnz .known
    cmp qword [.pre], 0
    jl .raw_list
    mov r12, [.in]
    mov r13, [.pre]
.known:
    mov rdi, [.all]
    mov rsi, r12
    mov rdx, r13
    call of_provider
    test rdx, rdx
    jz .unknown
    mov [.group], rax
    mov rdi, rax
    call json_first
    mov rdi, rax
    LSTR rsi, rdx, "provider"
    call sutil_get_str
    mov [.prov], rax
    mov [.plen], rdx
    jmp .raw_list
.unknown:
    mov rax, [.args]
    cmp qword [rax + ARGS.provider + STR.ptr], 0
    je .raw_list
    ERRF "Error: Unknown provider %c%s%c. Use --list-models to see available providers/models.", 34, r12, r13, 34
    jmp .out
.raw_list:
    lea rdi, [arena_mod]
    call json_new_arr
    mov [.raw], rax
    mov qword [.count], 0
    mov qword [.only], 0
    mov rdi, [.all]
    call json_first
    mov rbx, rax
.raw_next:
    test rbx, rbx
    jz .decide
    mov rdi, rbx
    LSTR rsi, rdx, "id"
    call sutil_get_str
    mov rdi, rax
    mov rsi, rdx
    mov rdx, [.in]
    mov rcx, [.ilen]
    call str_eq_ci
    mov r12, [rbx + JN.next]
    test eax, eax
    jz .raw_step
    mov rdi, rbx
    mov rsi, [.auth]
    call signed_in
    test eax, eax
    jz .push_raw
    inc qword [.count]
    mov [.only], rbx
.push_raw:
    lea rdi, [arena_mod]
    mov rsi, rbx
    call json_clone
    mov rsi, rax
    mov rdi, [.raw]
    call json_push
.raw_step:
    mov rbx, r12
    jmp .raw_next
.decide:
    cmp qword [.prov], 0
    je .no_provider
    ; the pattern: after "provider/" when the input starts with it
    mov rax, [.in]
    mov [.pat], rax
    mov rax, [.ilen]
    mov [.patlen], rax
    cmp qword [.pre], 0
    jl .in_group
    mov rdi, [.in]
    mov rsi, [.pre]
    mov rdx, [.prov]
    mov rcx, [.plen]
    call str_eq_ci
    test eax, eax
    jz .in_group
    mov rax, [.pre]
    inc rax
    add [.pat], rax
    sub [.patlen], rax
.in_group:
    mov rdi, [.group]
    mov rsi, [.pat]
    mov rdx, [.patlen]
    mov ecx, 1
    call parse_pattern
    test rax, rax
    jz .elsewhere
    mov [m_level], rdx
    mov [m_level + 8], rcx
    mov rbx, rax
    mov rax, [.args]
    cmp qword [rax + ARGS.provider + STR.ptr], 0
    jne .chosen
    mov rdi, rbx
    mov rsi, [.auth]
    call signed_in
    test eax, eax
    jnz .chosen
    cmp qword [.count], 1
    jne .chosen
    mov qword [m_level], 0
    mov rbx, [.only]
    jmp .chosen
.elsewhere:
    mov rax, [.args]
    cmp qword [rax + ARGS.provider + STR.ptr], 0
    jne .custom
    mov rdi, [.raw]
    call json_first
    test rax, rax
    jnz .first_raw
    mov rdi, [.all]
    mov rsi, [.in]
    mov rdx, [.ilen]
    mov ecx, 1
    call parse_pattern
    test rax, rax
    jz .custom
    mov [m_level], rdx
    mov [m_level + 8], rcx
    mov rbx, rax
    jmp .chosen
.first_raw:
    mov rbx, rax
    jmp .chosen
.custom:
    ; an id the provider does not list
    mov rax, [.args]
    cmp qword [rax + ARGS.thinking + STR.ptr], 0
    jne .resolve
    mov rdi, [.pat]
    mov rsi, [.patlen]
    mov edx, ':'
    call str_rfind_byte
    test rax, rax
    js .resolve
    mov r12, rax
    mov rdi, [.pat]
    lea rdi, [rdi + rax + 1]
    mov rsi, [.patlen]
    sub rsi, rax
    dec rsi
    mov r13, rdi
    mov r14, rsi
    call level_of
    test eax, eax
    jz .resolve
    mov [m_level], r13
    mov [m_level + 8], r14
    mov [.patlen], r12
.resolve:
    mov qword [m_fallback], 1
    lea rdi, [arena_mod]
    mov rsi, [.pat]
    mov rdx, [.patlen]
    call arena_dup
    mov rdi, [.prov]
    mov rsi, [.plen]
    mov rcx, rdx
    mov rdx, rax
    mov [.pat], rax
    mov [.patlen], rcx
    call resolve
    mov rbx, rax
    cmp qword [m_quiet], 0
    jne .quiet
    ERRLN "Warning: Model %c%s%c not found for provider %c%s%c. Using custom model id.", 34, qword [.pat], qword [.patlen], 34, 34, qword [.prov], qword [.plen], 34
.quiet:
    mov rax, rbx
    jmp .out
.no_provider:
    mov rdi, [.raw]
    cmp qword [rdi + JN.len], 1
    ja .ambiguous
    mov rdi, [.all]
    mov rsi, [.in]
    mov rdx, [.ilen]
    mov ecx, 1
    call parse_pattern
    test rax, rax
    jz .not_found
    mov [m_level], rdx
    mov [m_level + 8], rcx
    mov rbx, rax
    jmp .chosen
.not_found:
    ERRF "Error: Model %c%s%c not found. Use --list-models to see available models.", 34, qword [.in], qword [.ilen], 34
    jmp .out
.ambiguous:
    cmp qword [.count], 1
    jne .names
    mov rbx, [.only]
    jmp .chosen
.names:
    sub rsp, BUF_size + 8
    mov qword [rsp], 0
    mov qword [rsp + 8], 0
    mov qword [rsp + 16], 0
    mov rdi, [.raw]
    call json_first
    mov rbx, rax
.name:
    test rbx, rbx
    jz .named
    cmp qword [rsp + BUF.len], 0
    je .provider_part
    mov rdi, rsp
    LSTR rsi, rdx, ", "
    call buf_append
.provider_part:
    mov rdi, rbx
    LSTR rsi, rdx, "provider"
    call sutil_get_str
    mov rdi, rsp
    mov rsi, rax
    call buf_append
    mov rdi, rsp
    mov esi, '/'
    call buf_byte
    mov rdi, rbx
    LSTR rsi, rdx, "id"
    call sutil_get_str
    mov rdi, rsp
    mov rsi, rax
    call buf_append
    mov rbx, [rbx + JN.next]
    jmp .name
.named:
    lea rdi, [arena_mod]
    mov rsi, rsp
    call buf_dup
    mov r12, rax
    mov r13, rdx
    mov rdi, rsp
    call buf_free
    add rsp, BUF_size + 8
    LSTR r14, r15, "No matching provider is authenticated."
    cmp qword [.count], 0
    je .say
    LSTR r14, r15, "More than one matching provider is authenticated."
.say:
    ERRF "Error: Model %c%s%c is ambiguous across providers: %s. %s Use --provider or provider/model.", 34, qword [.in], qword [.ilen], 34, r12, r13, r14, r15
    jmp .out
.chosen:
    mov rax, rbx
.out:
    LEAVE
%undef .args
%undef .all
%undef .auth
%undef .in
%undef .ilen
%undef .prov
%undef .plen
%undef .pre
%undef .group
%undef .raw
%undef .pat
%undef .patlen
%undef .only
%undef .count

; glob: "*" (not across '/'), "?" and literal bytes, ASCII case ignored.
; in  rdi, rsi = pattern, rdx, rcx = text      out eax
PRIV glob
    test rsi, rsi
    jnz .some
    xor eax, eax
    test rcx, rcx
    setz al
    ret
.some:
    cmp byte [rdi], '*'
    je .star
    test rcx, rcx
    jz .no
    cmp byte [rdi], '?'
    je .any
    movzx eax, byte [rdi]
    movzx r8d, byte [rdx]
    cmp eax, r8d
    je .step
    or eax, 32
    or r8d, 32
    cmp eax, r8d
    jne .no
    sub eax, 'a'
    cmp eax, 26
    jae .no
    jmp .step
.any:
    cmp byte [rdx], '/'
    je .no
.step:
    inc rdi
    dec rsi
    inc rdx
    dec rcx
    jmp glob
.star:
    ; "*" matches nothing here
    push rdi
    push rsi
    push rdx
    push rcx
    sub rsp, 8
    inc rdi
    dec rsi
    call glob
    add rsp, 8
    pop rcx
    pop rdx
    pop rsi
    pop rdi
    test eax, eax
    jnz .yes
    test rcx, rcx
    jz .no
    cmp byte [rdx], '/'
    je .no
    inc rdx
    dec rcx
    jmp .star
.yes:
    mov eax, 1
    ret
.no:
    xor eax, eax
    ret

; scoped: the first usable model the --models patterns (or enabledModels) name.
; in  rdi = ARGS*, rsi = usable array, rdx, rcx = wanted provider, r8, r9 = wanted id
; out rax = model or 0; sets m_level
PRIV scoped
    ENTER 128
    %define .args   L(0)
    %define .models L(8)
    %define .wp     L(16)
    %define .wplen  L(24)
    %define .wi     L(32)
    %define .wilen  L(40)
    %define .first  L(48)
    %define .flevel L(56)
    %define .flen   L(64)
    %define .i      L(72)
    %define .enabled L(80)          ; node of enabledModels when no --models
    %define .pat    L(88)
    %define .patlen L(96)
    %define .whole  L(104)          ; its length with the level
    mov [.args], rdi
    mov [.models], rsi
    mov [.wp], rdx
    mov [.wplen], rcx
    mov [.wi], r8
    mov [.wilen], r9
    mov qword [.first], 0
    mov qword [.i], 0
    mov qword [.enabled], 0
    cmp qword [rdi + ARGS.models + BUF.len], 0
    jne .next
    call cfg_settings
    JGET rax, "enabledModels"
    mov rdi, rax
    test rax, rax
    jz .done
    call json_first
    mov [.enabled], rax
.next:
    mov rax, [.args]
    cmp qword [rax + ARGS.models + BUF.len], 0
    je .from_settings
    mov rcx, [.i]
    cmp rcx, [rax + ARGS.models + BUF.len]
    jae .done
    add qword [.i], STR_size
    mov rdx, [rax + ARGS.models + BUF.ptr]
    mov rax, [rdx + rcx + STR.ptr]
    mov [.pat], rax
    mov rax, [rdx + rcx + STR.len]
    mov [.patlen], rax
    jmp .pattern
.from_settings:
    mov rax, [.enabled]
    test rax, rax
    jz .done
    mov rcx, [rax + JN.next]
    mov [.enabled], rcx
    cmp byte [rax + JN.type], JT_STR
    jne .next
    mov rcx, [rax + JN.ptr]
    mov [.pat], rcx
    mov rcx, [rax + JN.len]
    mov [.patlen], rcx
.pattern:
    mov r14, [.pat]
    mov r15, [.patlen]
    mov [.whole], r15
    xor ecx, ecx
.wild:
    cmp rcx, r15
    jae .plain
    cmp byte [r14 + rcx], '*'
    je .globbed
    cmp byte [r14 + rcx], '?'
    je .globbed
    inc rcx
    jmp .wild
.plain:
    mov rdi, [.models]
    mov rsi, r14
    mov rdx, r15
    xor ecx, ecx
    call parse_pattern
    test rax, rax
    jz .unmatched
    mov rbx, rax
    mov r12, rdx
    mov r13, rcx
    call .consider
    jmp .next
.globbed:
    ; "pattern:level"
    xor r12d, r12d
    xor r13d, r13d
    mov rdi, r14
    mov rsi, r15
    mov edx, ':'
    call str_rfind_byte
    test rax, rax
    js .match
    mov rbx, rax
    lea rdi, [r14 + rax + 1]
    mov rsi, r15
    sub rsi, rax
    dec rsi
    mov r12, rdi
    mov r13, rsi
    call level_of
    test eax, eax
    jz .no_level
    mov r15, rbx
    jmp .match
.no_level:
    xor r12d, r12d
.match:
    mov rdi, [.models]
    call json_first
    mov rbx, rax
    mov qword [.patlen], r15
    xor r15d, r15d                  ; matches
.model:
    test rbx, rbx
    jz .matched
    mov rdi, rbx
    LSTR rsi, rdx, "id"
    call sutil_get_str
    mov rcx, rdx
    mov rdx, rax
    mov rdi, r14
    mov rsi, [.patlen]
    call glob
    test eax, eax
    jnz .hit
    mov rsi, rbx
    lea rdi, [arena_mod]
    call full_name
    mov rcx, rdx
    mov rdx, rax
    mov rdi, r14
    mov rsi, [.patlen]
    call glob
    test eax, eax
    jz .model_next
.hit:
    inc r15
    call .consider
.model_next:
    mov rbx, [rbx + JN.next]
    jmp .model
.matched:
    test r15, r15
    jnz .next
.unmatched:
    ERRLN "Warning: No models match pattern %c%s%c", 34, qword [.pat], qword [.whole], 34
    jmp .next
.done:
    mov rax, [.first]
    test rax, rax
    jz .out
    mov rcx, [.flevel]
    mov [m_level], rcx
    mov rcx, [.flen]
    mov [m_level + 8], rcx
.out:
    LEAVE

.consider:                          ; rbx = model, r12, r13 = its level
    push rbx
    cmp qword [.first], 0
    je .take
    ; the saved default wins when the list holds it
    cmp qword [.wp], 0
    je .skip
    cmp qword [.wi], 0
    je .skip
    mov rdi, rbx
    LSTR rsi, rdx, "provider"
    call sutil_get_str
    mov rdi, rax
    mov rsi, rdx
    mov rdx, [.wp]
    mov rcx, [.wplen]
    call str_eq
    test eax, eax
    jz .skip
    mov rdi, [rsp]
    LSTR rsi, rdx, "id"
    call sutil_get_str
    mov rdi, rax
    mov rsi, rdx
    mov rdx, [.wi]
    mov rcx, [.wilen]
    call str_eq
    test eax, eax
    jz .skip
    mov qword [.wp], 0              ; found once
.take:
    mov rax, [rsp]
    mov [.first], rax
    mov [.flevel], r12
    mov [.flen], r13
.skip:
    pop rbx
    ret
%undef .args
%undef .models
%undef .wp
%undef .wplen
%undef .wi
%undef .wilen
%undef .first
%undef .flevel
%undef .flen
%undef .i
%undef .enabled
%undef .pat
%undef .patlen
%undef .whole

; full_name: "provider/id".  in rdi = ARENA*, rsi = model     out rax, rdx
PRIV full_name
    ENTER
    mov rbx, rdi
    mov r12, rsi
    mov rdi, rsi
    LSTR rsi, rdx, "provider"
    call sutil_get_str
    mov rdi, rbx
    mov rsi, rax
    LSTR rcx, r8, "/"
    call sutil_concat
    mov r13, rax
    mov r14, rdx
    mov rdi, r12
    LSTR rsi, rdx, "id"
    call sutil_get_str
    mov rcx, rax
    mov r8, rdx
    mov rdi, rbx
    mov rsi, r13
    mov rdx, r14
    call sutil_concat
    LEAVE

; model_of: the model with exactly this provider and id.
; in  rdi = array, rsi, rdx = provider, rcx, r8 = id      out rax = model or 0
PRIV model_of
    ENTER 16
    mov r12, rsi
    mov r13, rdx
    mov r14, rcx
    mov r15, r8
    test r12, r12
    jz .none
    test r14, r14
    jz .none
    call json_first
    mov rbx, rax
.next:
    test rbx, rbx
    jz .none
    mov rdi, rbx
    LSTR rsi, rdx, "provider"
    call sutil_get_str
    mov rdi, rax
    mov rsi, rdx
    mov rdx, r12
    mov rcx, r13
    call str_eq
    test eax, eax
    jz .step
    mov rdi, rbx
    LSTR rsi, rdx, "id"
    call sutil_get_str
    mov rdi, rax
    mov rsi, rdx
    mov rdx, r14
    mov rcx, r15
    call str_eq
    test eax, eax
    jnz .found
.step:
    mov rbx, [rbx + JN.next]
    jmp .next
.found:
    mov rax, rbx
    LEAVE
.none:
    xor eax, eax
    LEAVE

; startup_default: the saved pair, else the first of the preferred models, else the first.
; in  rdi = array, rsi, rdx = provider (or 0), rcx, r8 = id (or 0)     out rax = model or 0
PRIV startup_default
    ENTER
    mov rbx, rdi
    call model_of
    test rax, rax
    jnz .out
    lea r12, [default_models]
.next:
    cmp qword [r12], 0
    je .first
    mov rdi, rbx
    mov rsi, [r12]
    mov rdx, [r12 + 8]
    mov rcx, [r12 + 16]
    mov r8, [r12 + 24]
    call model_of
    test rax, rax
    jnz .out
    add r12, 32
    jmp .next
.first:
    mov rdi, rbx
    call json_first
.out:
    LEAVE

; saved_model: the model a resumed session used (session.rs branch_model).
; in  rdi = BUF-free; out rax, rdx = provider, rcx, r8 = id; rax = 0 when there is none,
; r9 = 1 when the session has messages
PRIV saved_model
    ENTER 80
    mov qword [L(0)], 0             ; provider
    mov qword [L(8)], 0
    mov qword [L(16)], 0
    mov qword [L(24)], 0
    mov qword [L(32)], 0            ; has messages
    cmp qword [g_sess], 0
    je .done
    lea rdi, [arena_mod]
    call sess_context
    cmp qword [rax + JN.len], 0
    setne byte [L(32)]
    lea rdi, [arena_mod]
    call sess_branch
    mov rdi, rax
    call json_first
    mov rbx, rax
.entry:                             ; root to leaf: the last wins
    test rbx, rbx
    jz .done
    mov rdi, rbx
    LSTR rsi, rdx, "model_change"
    call sutil_type_is
    test eax, eax
    jz .message
    mov r12, rbx
    LSTR r13, r14, "modelId"
    jmp .take
.message:
    JGET rbx, "message"
    mov r12, rax
    mov rdi, rax
    LSTR rsi, rdx, "role"
    LSTR rcx, r8, "assistant"
    call sutil_is
    test eax, eax
    jz .step
    mov rdi, r12
    LSTR rsi, rdx, "api"
    LSTR rcx, r8, "pi-virtual"
    call sutil_is
    test eax, eax
    jnz .step
    LSTR r13, r14, "model"
.take:
    mov rdi, r12
    LSTR rsi, rdx, "provider"
    call json_get_str
    test rax, rax
    jz .step
    mov r15, rax
    mov [L(40)], rdx
    mov rdi, r12
    mov rsi, r13
    mov rdx, r14
    call json_get_str
    test rax, rax
    jz .step
    mov [L(0)], r15
    mov rcx, [L(40)]
    mov [L(8)], rcx
    mov [L(16)], rax
    mov [L(24)], rdx
.step:
    mov rbx, [rbx + JN.next]
    jmp .entry
.done:
    mov rax, [L(0)]
    mov rdx, [L(8)]
    mov rcx, [L(16)]
    mov r8, [L(24)]
    mov r9, [L(32)]
    LEAVE

; cfg_model_level: the level written with the chosen model.  out rax, rdx; 0, 0 none
FUNC cfg_model_level
    mov rax, [m_level]
    mov rdx, [m_level + 8]
    ret

; cfg_model_note: why a continued session goes on with another model.  out rax, rdx; 0, 0 none
FUNC cfg_model_note
    mov rax, [m_note]
    mov rdx, [m_note + 8]
    ret

; cfg_model_pick: flags, then the --models list, the session's model, the saved default,
; the first usable one.
; in  rdi = ARGS*
; out rax = model node; or -E_MSG, with edx = 1 when the command line is wrong (Typo must not
;     start) and 0 when only no model is there to use
FUNC cfg_model_pick
    ENTER 128
    %define .args   L(0)
    %define .usable L(8)
    %define .dp     L(16)           ; default provider
    %define .dplen  L(24)
    %define .dm     L(32)
    %define .dmlen  L(40)
    %define .existing L(48)
    %define .sp     L(56)           ; saved
    %define .splen  L(64)
    %define .si     L(72)
    %define .silen  L(80)
    %define .picked L(88)
    mov [.args], rdi
    mov [m_args], rdi
    mov rbx, rdi
    mov qword [m_level], 0
    mov qword [m_level + 8], 0
    mov qword [m_note], 0
    mov qword [m_note + 8], 0
    mov qword [m_key_provider], 0
    ; a flag for the model wins, but the patterns of --models are still looked at
    mov rax, [rbx + ARGS.model + STR.ptr]
    or rax, [rbx + ARGS.provider + STR.ptr]
    jz .settings
    call cfg_settings
    JGET rax, "enabledModels"
    mov rdi, rax
    call json_first
    or rax, [rbx + ARGS.models + BUF.len]
    jz .flags
    mov edi, 1
    call enumerate
    JERR .out
    mov rdi, rbx
    mov rsi, rax
    xor edx, edx
    xor r8d, r8d
    call scoped
    call .no_level
.flags:
    cmp qword [rbx + ARGS.model + STR.ptr], 0
    je .no_flag
    mov rdi, rbx
    call cli_model
    JERR .unknown
    mov [.picked], rax
    jmp .chosen
.no_flag:
    ERRF "Error: --provider requires --model (for example: --provider %s --model <pattern>)", qword [rbx + ARGS.provider + STR.ptr], qword [rbx + ARGS.provider + STR.len]
    jmp .wrong
.unknown:                           ; a mistake in models.json may be why
    sub rsp, BUF_size + 8
    mov rbx, rsp
    xor ecx, ecx
    mov [rbx], rcx
    mov [rbx + 8], rcx
    mov [rbx + 16], rcx
    mov rdi, rax
    call err_text
    mov rdi, rbx
    mov rsi, rax
    call buf_append
    call cfg_models_error
    test rax, rax
    jz .apis
    BFMT rbx, "%cmodels.json error: %s", 10, rax, rdx
.apis:
    mov rdi, rbx
    LSTR rsi, rdx, 10
    call cfg_api_notes
    ERRF "%s", qword [rbx + BUF.ptr], qword [rbx + BUF.len]
    mov rdi, rbx
    call buf_free
    mov rax, -E_MSG
.wrong:
    mov edx, 1
    LEAVE
.settings:
    call saved_model
    mov [.sp], rax
    mov [.splen], rdx
    mov [.si], rcx
    mov [.silen], r8
    mov [.existing], r9
    mov edi, 1
    call enumerate
    JERR .out
    mov [.usable], rax
    call cfg_settings
    mov rbx, rax
    JSTR rbx, "defaultProvider"
    mov [.dp], rax
    mov [.dplen], rdx
    JSTR rbx, "defaultModel"
    mov [.dm], rax
    mov [.dmlen], rdx
    mov rdi, [.args]
    mov rsi, [.usable]
    mov rdx, [.dp]
    mov rcx, [.dplen]
    mov r8, [.dm]
    mov r9, [.dmlen]
    call scoped
    cmp qword [.existing], 0
    jne .named
    mov [.picked], rax
    test rax, rax
    jnz .chosen
.named:
    call .no_level
    ; only a model the command line names says whose key --api-key is: a key must not go to
    ; whatever provider a continued session used last
    mov rax, [.args]
    cmp qword [rax + ARGS.api_key + STR.len], 0
    jne .key_needs_model
    mov rdi, [.usable]
    cmp qword [.sp], 0
    je .default
    mov rsi, [.sp]
    mov rdx, [.splen]
    mov rcx, [.si]
    mov r8, [.silen]
    call model_of
    test rax, rax
    jnz .take
    mov rdi, [.usable]
    mov rsi, [.sp]
    mov rdx, [.splen]
    mov rcx, [.si]
    mov r8, [.silen]
    call startup_default
    mov [.picked], rax
    test rax, rax
    jz .nothing
    lea rdi, [arena_mod]
    mov rsi, rax
    call full_name
    mov rcx, rax
    mov r8, rdx
    ERRF "Warning: Could not restore model %s/%s. Using %s", qword [.sp], qword [.splen], qword [.si], qword [.silen], rcx, r8
    call .keep_note
    jmp .chosen
.default:
    mov rsi, [.dp]
    mov rdx, [.dplen]
    mov rcx, [.dm]
    mov r8, [.dmlen]
    call startup_default
.take:
    mov [.picked], rax
    test rax, rax
    jnz .chosen
.nothing:
    sub rsp, BUF_size + 8
    mov qword [rsp], 0
    mov qword [rsp + 8], 0
    mov qword [rsp + 16], 0
    mov rdi, rsp
    call login_help
    mov rcx, [rsp + BUF.ptr]
    mov rdx, [rsp + BUF.len]
    ERRF "No API key found for the selected model.%c%c%s", 10, 10, rcx, rdx
    mov rbx, rax
    mov rdi, rsp
    call buf_free
    add rsp, BUF_size + 8
    mov rax, rbx
    jmp .out
.key_needs_model:
    ERRF "--api-key requires a model to be specified via --model, --provider/--model, or --models"
    jmp .wrong
.chosen:
    mov rdi, [.picked]
    LSTR rsi, rdx, "provider"
    call sutil_get_str
    lea rdi, [arena_cat]
    mov rsi, rax
    call arena_dup
    mov [m_key_provider], rax
    mov [m_key_provider + 8], rdx
    mov rax, [.picked]
.out:
    xor edx, edx
    LEAVE
.no_level:
    mov qword [m_level], 0
    mov qword [m_level + 8], 0
    ret
.keep_note:                         ; rax = -E_MSG
    sub rsp, 8
    mov rdi, rax
    call err_text
    lea rdi, [arena_cat]
    mov rsi, rax
    call arena_dup
    mov [m_note], rax
    mov [m_note + 8], rdx
    add rsp, 8
    ret
%undef .args
%undef .usable
%undef .dp
%undef .dplen
%undef .dm
%undef .dmlen
%undef .existing
%undef .sp
%undef .splen
%undef .si
%undef .silen
%undef .picked

; cfg_model_find: a model by id or pattern, of one provider or any.
; in  rdi, rsi = provider (rdi = 0: any), rdx, rcx = id or pattern
; out rax = model node or 0
FUNC cfg_model_find
    ENTER 16
    mov r12, rdi
    mov r13, rsi
    mov r14, rdx
    mov r15, rcx
    xor edi, edi
    call enumerate
    test rax, rax
    js .none
    mov rbx, rax
    test r12, r12
    jz .search
    mov rdi, rax
    mov rsi, r12
    mov rdx, r13
    call of_provider
    mov rbx, rax
.search:
    mov rdi, rbx
    mov rsi, r14
    mov rdx, r15
    call partial
    jmp .out
.none:
    xor eax, eax
.out:
    LEAVE

; cfg_thinking_clamp: the nearest level a model supports (thinking.rs clamp).
; in  rdi = model node or 0, rsi, rdx = wanted level      out rax, rdx = level
FUNC cfg_thinking_clamp
    ENTER 64
    mov r12, rdi
    mov rdi, rsi
    mov rsi, rdx
    call level_of
    mov r13d, eax                   ; index + 1
    test eax, eax
    jnz .start
    mov r13d, 1
.start:
    dec r13d
    mov r14d, r13d                  ; upwards from the wanted one
.up:
    cmp r14d, 7
    jae .down_from
    mov edi, r14d
    call .supported
    test eax, eax
    jnz .found
    inc r14d
    jmp .up
.down_from:
    mov r14d, r13d
.down:
    dec r14d
    js .off
    mov edi, r14d
    call .supported
    test eax, eax
    jnz .found
    jmp .down
.off:
    xor r14d, r14d
.found:
    mov eax, r14d
    shl eax, 4
    lea rcx, [levels]
    mov rdx, [rcx + rax + 8]
    mov rax, [rcx + rax]
    LEAVE

.supported:                         ; edi = level index, r12 = model
    push rbx
    mov ebx, edi
    mov eax, 1
    test r12, r12
    jz .answer
    JGET r12, "reasoning"
    test rax, rax
    jz .only_off
    cmp byte [rax + JN.type], JT_BOOL
    jne .only_off
    cmp byte [rax + JN.flag], 0
    je .only_off
    JGET r12, "thinkingLevelMap"
    mov rdi, rax
    mov eax, ebx
    shl eax, 4
    lea rcx, [levels]
    mov rsi, [rcx + rax]
    mov rdx, [rcx + rax + 8]
    call json_get
    test rax, rax
    jz .unmapped
    cmp byte [rax + JN.type], JT_NULL
    setne al
    movzx eax, al
    jmp .answer
.unmapped:
    xor eax, eax
    cmp ebx, 5                      ; xhigh and max only when mapped
    setb al
    jmp .answer
.only_off:
    xor eax, eax
    test ebx, ebx
    setz al
.answer:
    pop rbx
    ret

; ---- signing a request ----

; put_header: set a header, replacing one that differs only in case.
; in  rdi = ARENA*, rsi = headers, rdx, rcx = name, r8, r9 = value (lasting)
PRIV put_header
    ENTER 16
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    mov r14, rcx
    mov [L(0)], r8
    mov [L(8)], r9
    mov rdi, rsi
    call json_first
    mov r15, rax
.next:
    test r15, r15
    jz .set
    mov rdi, [r15 + JN.key]
    mov rsi, [r15 + JN.klen]
    mov rdx, r13
    mov rcx, r14
    call str_eq_ci
    test eax, eax
    jnz .drop
    mov r15, [r15 + JN.next]
    jmp .next
.drop:
    mov rdi, r12
    mov rsi, [r15 + JN.key]
    mov rdx, [r15 + JN.klen]
    call json_remove
.set:
    mov rdi, rbx
    mov rsi, r13
    mov rdx, r14
    call arena_dup
    mov r13, rax
    mov rdi, rbx
    mov rsi, r12
    mov rdx, r13
    mov rcx, r14
    mov r8, [L(0)]
    mov r9, [L(8)]
    call json_set_str
    LEAVE

; add_headers: resolve and add the headers of one source.
; in  rdi = ARENA*, rsi = headers, rdx = source object or 0, rcx = env
; out rax = 0 / -E_MSG
PRIV add_headers
    ENTER 16
    mov r12, rdi
    mov r13, rsi
    mov r14, rcx
    mov rdi, rdx
    test rdx, rdx
    jz .ok
    call json_first
    mov rbx, rax
.next:
    test rbx, rbx
    jz .ok
    cmp byte [rbx + JN.type], JT_STR
    jne .bad
    mov rdi, [rbx + JN.ptr]
    mov rsi, [rbx + JN.len]
    mov rdx, r14
    call resolve_value
    JERR .out
    mov rdi, r12
    mov rsi, rax
    call arena_dup
    mov r8, rax
    mov r9, rdx
    mov rdi, r12
    mov rsi, r13
    mov rdx, [rbx + JN.key]
    mov rcx, [rbx + JN.klen]
    call put_header
    mov rbx, [rbx + JN.next]
    jmp .next
.bad:
    ERRF "Expected string header"
    jmp .out
.ok:
    xor eax, eax
.out:
    LEAVE

; replace_in: every {NAME} of a text by a value.
; in  rdi = ARENA*, rsi, rdx = text, rcx, r8 = "{NAME}", r9 = env object    out rax, rdx
PRIV replace_in
    ENTER 80
    mov r12, rdi
    mov [L(0)], rsi
    mov [L(8)], rdx
    mov [L(16)], rcx
    mov [L(24)], r8
    mov r13, r9
.next:
    mov rdi, [L(0)]
    mov rsi, [L(8)]
    mov rdx, [L(16)]
    mov rcx, [L(24)]
    call str_find
    test rax, rax
    js .done
    mov r14, rax
    mov rdi, r13
    mov rsi, [L(16)]
    inc rsi
    mov rdx, [L(24)]
    sub rdx, 2
    call smod_env_value
    test rax, rax
    jz .done
    mov r15, rax
    mov rbx, rdx
    mov rdi, r12
    mov rsi, [L(0)]
    mov rdx, r14
    mov rcx, r15
    mov r8, rbx
    call sutil_concat
    mov r15, rax
    mov rbx, rdx
    mov rcx, [L(0)]
    add rcx, r14
    add rcx, [L(24)]
    mov r8, [L(8)]
    sub r8, r14
    sub r8, [L(24)]
    mov rdi, r12
    mov rsi, r15
    mov rdx, rbx
    call sutil_concat
    mov [L(0)], rax
    mov [L(8)], rdx
    jmp .next
.done:
    mov rax, [L(0)]
    mov rdx, [L(8)]
    LEAVE

; cfg_auth: what a request for a model needs.
; in  rdi = model node, rsi = AUTH*, rdx = ARENA*       out rax = 0 / -E_MSG
FUNC cfg_auth
    ENTER 128
    %define .model  L(0)
    %define .auth   L(8)
    %define .arena  L(16)
    %define .p      L(24)
    %define .plen   L(32)
    %define .id     L(40)
    %define .ilen   L(48)
    %define .rec    L(56)
    %define .env    L(64)
    %define .cfg    L(72)
    %define .key    L(80)
    %define .klen   L(88)
    %define .headers L(96)
    %define .bearer L(104)
    %define .kind   L(112)
    mov [.model], rdi
    mov [.auth], rsi
    mov [.arena], rdx
    mov rdi, rsi
    mov rsi, AUTH_size
    call mem_zero
    mov rdi, [.model]
    LSTR rsi, rdx, "provider"
    call sutil_get_str
    mov [.p], rax
    mov [.plen], rdx
    mov rdi, [.model]
    LSTR rsi, rdx, "id"
    call sutil_get_str
    mov [.id], rax
    mov [.ilen], rdx
    call load_auth
    JERR .out
    mov rdi, rax
    mov rsi, [.p]
    mov rdx, [.plen]
    call json_get
    mov [.rec], rax
    JGET rax, "env"
    mov [.env], rax
    mov rdi, [.p]
    mov rsi, [.plen]
    call provider_config
    mov [.cfg], rax
    mov qword [.key], 0
    mov qword [.klen], 0
    mov qword [.bearer], 0
    mov qword [.kind], 0
    ; --api-key belongs to the provider of the chosen model
    mov rbx, [m_args]
    test rbx, rbx
    jz .stored
    cmp qword [rbx + ARGS.api_key + STR.ptr], 0
    je .stored
    mov rdi, [.p]
    mov rsi, [.plen]
    mov rdx, [m_key_provider]
    mov rcx, [m_key_provider + 8]
    call str_eq
    test eax, eax
    jz .stored
    mov rax, [rbx + ARGS.api_key + STR.ptr]
    mov [.key], rax
    mov rax, [rbx + ARGS.api_key + STR.len]
    mov [.klen], rax
    jmp .keyed
.stored:
    mov rdi, [.rec]
    call stored_kind
    cmp eax, 3
    je .keyed
    cmp eax, 1
    je .api_key
    cmp eax, 2
    je .oauth
    ; nothing stored: models.json, then the environment
    JSTR qword [.cfg], "apiKey"
    test rax, rax
    jz .ambient_first
    mov r12, rax
    mov r13, rdx
    mov rdi, rax
    mov rsi, rdx
    xor edx, edx
    call resolve_value
    test rax, rax
    js .unresolved
    mov [.key], rax
    mov [.klen], rdx
    jmp .keyed
.unresolved:
    cmp byte [r12], '!'
    jne .missing_variables
    lea r12, [r12 + 1]
    dec r13
    ERRF "Failed to resolve API key for provider %c%s%c from shell command: %s", 34, qword [.p], qword [.plen], 34, r12, r13
    jmp .out
.missing_variables:
    xor eax, eax
    sub rsp, BUF_size * 2
    mov rdi, rsp
    mov ecx, (BUF_size * 2) / 8
    rep stosq
    mov rdi, rsp
    mov rsi, r12
    mov rdx, r13
    xor ecx, ecx
    lea r8, [rsp + BUF_size]
    call smod_expand
    LSTR r14, r15, "variable"
    mov rdi, [rsp + BUF_size + BUF.ptr]
    mov rsi, [rsp + BUF_size + BUF.len]
    mov edx, ','
    call str_find_byte
    test rax, rax
    js .one
    LSTR r14, r15, "variables"
.one:
    mov r12, [rsp + BUF_size + BUF.ptr]
    mov r13, [rsp + BUF_size + BUF.len]
    ERRF "Failed to resolve API key for provider %c%s%c from environment %s: %s", 34, qword [rbp - __frame + 24], qword [rbp - __frame + 32], 34, r14, r15, r12, r13
    mov r14, rax
    mov rdi, rsp
    call buf_free
    lea rdi, [rsp + BUF_size]
    call buf_free
    add rsp, BUF_size * 2
    mov rax, r14
    jmp .out
.api_key:
    JGET qword [.rec], "key"
    test rax, rax
    jz .fallback
    cmp byte [rax + JN.type], JT_STR
    jne .invalid_key
    mov rdi, [rax + JN.ptr]
    mov rsi, [rax + JN.len]
    test rsi, rsi
    jz .fallback
    mov rdx, [.env]
    call resolve_value
    test rax, rax
    js .fallback
    test rdx, rdx
    jz .fallback
    mov [.key], rax
    mov [.klen], rdx
    jmp .keyed
.invalid_key:
    ERRF "Invalid stored API key"
    jmp .out
.fallback:
    call .bedrock_token
    cmp qword [.key], 0
    jne .keyed
    mov rdi, [.p]
    mov rsi, [.plen]
    call ambient_key
    mov [.key], rax
    mov [.klen], rdx
    test rax, rax
    jnz .keyed
    mov rdi, [.p]
    mov rsi, [.plen]
    call bundled
    test rax, rax
    jnz .keyed
    mov rdi, [.model]
    LSTR rsi, rdx, "api"
    LSTR rcx, r8, "bedrock-converse-stream"
    call sutil_is
    test eax, eax
    jnz .keyed
    ERRF "Missing stored API key"
    jmp .out
.oauth:
    mov rdi, [.p]                   ; renewed under the lock of auth.json when it lapses
    mov rsi, [.plen]
    mov rdx, [.rec]
    mov rcx, [.arena]
    call signin_refresh
    JERR .out
    mov [.rec], rax
    JSTR qword [.rec], "access"
    mov [.key], rax
    mov [.klen], rdx
    mov qword [.kind], 1
    jmp .keyed
.ambient_first:
    call .bedrock_token
    cmp qword [.key], 0
    jne .keyed
    mov rdi, [.p]
    mov rsi, [.plen]
    LSTR rdx, rcx, "anthropic"
    call str_eq
    test eax, eax
    jz .ambient
    mov rdi, [.env]
    LSTR rsi, rdx, "ANTHROPIC_AUTH_TOKEN"
    call smod_env_value
    test rax, rax
    jz .ambient
    mov [.key], rax
    mov [.klen], rdx
    mov qword [.bearer], 1
    jmp .keyed
.ambient:
    mov rdi, [.p]
    mov rsi, [.plen]
    call ambient_key
    mov [.key], rax
    mov [.klen], rdx
.keyed:
    ; headers: the bundle, models.json's provider, override and definition
    mov rdi, [.arena]
    call json_new_obj
    mov [.headers], rax
    mov rdi, [.p]
    mov rsi, [.plen]
    call bundled
    mov rdi, rax
    mov rsi, [.id]
    mov rdx, [.ilen]
    call json_get
    JGET rax, "headers"
    call .headers_of
    JERR .out
    JGET qword [.cfg], "headers"
    call .headers_of
    JERR .out
    mov rdi, [.cfg]
    mov rsi, [.id]
    mov rdx, [.ilen]
    call override_of
    JGET rax, "headers"
    call .headers_of
    JERR .out
    mov rdi, [.cfg]
    mov rsi, [.id]
    mov rdx, [.ilen]
    call definition
    JGET rax, "headers"
    call .headers_of
    JERR .out
    ; Claude subscription tokens are never sent
    cmp qword [.key], 0
    je .secret_headers
    mov rdi, [.key]
    mov rsi, [.klen]
    call is_subscription_token
    test eax, eax
    jnz .subscription
.secret_headers:
    mov rdi, [.headers]
    call json_first
    mov rbx, rax
.check:
    test rbx, rbx
    jz .bearer_header
    mov rdi, [rbx + JN.ptr]
    mov rsi, [rbx + JN.len]
    call is_subscription_token
    test eax, eax
    jnz .subscription
    mov rbx, [rbx + JN.next]
    jmp .check
.subscription:
    ERRF "Claude subscriptions work through Claude Code. Install it, run `claude auth login` in a terminal, then choose a Claude Code model with /model. For an Anthropic API key, use /login anthropic."
    jmp .out
.bearer_header:
    cmp qword [.bearer], 0
    jne .authorization
    JGET qword [.cfg], "authHeader"
    test rax, rax
    jz .sendable
    cmp byte [rax + JN.type], JT_BOOL
    jne .sendable
    cmp byte [rax + JN.flag], 0
    je .sendable
.authorization:
    cmp qword [.key], 0
    je .sendable
    mov rdi, [.arena]
    LSTR rsi, rdx, "Bearer "
    mov rcx, [.key]
    mov r8, [.klen]
    call sutil_concat
    mov r8, rax
    mov r9, rdx
    mov rdi, [.arena]
    mov rsi, [.headers]
    LSTR rdx, rcx, "Authorization"
    call put_header
.sendable:
    cmp qword [.klen], 0
    jne .fill
    ; no key: fine only when something else signs the request
    mov rdi, [.headers]
    call json_first
    mov rbx, rax
.signing:
    test rbx, rbx
    jz .aws
%macro SIGNS 1
    mov rdi, [rbx + JN.key]
    mov rsi, [rbx + JN.klen]
    LSTR rdx, rcx, %1
    call str_eq_ci
    test eax, eax
    jnz .fill
%endmacro
    SIGNS "authorization"
    SIGNS "x-api-key"
    SIGNS "cf-aig-authorization"
    SIGNS "api-key"
    SIGNS "x-goog-api-key"
    mov rbx, [rbx + JN.next]
    jmp .signing
.aws:
    mov rdi, [.model]
    LSTR rsi, rdx, "api"
    LSTR rcx, r8, "bedrock-converse-stream"
    call sutil_is
    test eax, eax
    jz .vertex
    mov rdi, [.env]
    call aws_configured
    test eax, eax
    jnz .fill
.vertex:
    mov rdi, [.p]
    mov rsi, [.plen]
    LSTR rdx, rcx, "google-vertex"
    call str_eq
    test eax, eax
    jz .no_key
    mov rdi, [.env]
    call vertex_configured
    test eax, eax
    jnz .fill
.no_key:
    sub rsp, BUF_size + 8
    mov qword [rsp], 0
    mov qword [rsp + 8], 0
    mov qword [rsp + 16], 0
    mov rdi, rsp
    call login_help
    mov r12, [rsp]
    mov r13, [rsp + 8]
    ERRF "No API key found for %s.%c%c%s", qword [rbp - __frame + 24], qword [rbp - __frame + 32], 10, 10, r12, r13
    mov rbx, rax
    mov rdi, rsp
    call buf_free
    add rsp, BUF_size + 8
    mov rax, rbx
    jmp .out
.fill:
    mov rbx, [.auth]
    mov rax, [.klen]
    test rax, rax
    jz .fill_headers
    mov rdi, [.arena]
    mov rsi, [.key]
    mov rdx, rax
    call arena_dup
    mov [rbx + AUTH.key + STR.ptr], rax
    mov [rbx + AUTH.key + STR.len], rdx
.fill_headers:
    mov rax, [.headers]
    cmp qword [rax + JN.len], 0
    je .fill_base
    mov [rbx + AUTH.headers], rax
.fill_base:
    mov rax, [.kind]
    mov [rbx + AUTH.kind], rax
    ; Cloudflare addresses carry the account and gateway
    mov rdi, [.p]
    mov rsi, [.plen]
    mov rdx, [.env]
    call cloudflare_ready
    test eax, eax
    jnz .base
    ERRF "Set %s for %s", rsi, rdx, qword [.p], qword [.plen]
    jmp .out
.base:
    JSTR qword [.model], "baseUrl"
    test rax, rax
    jz .ok
    mov rdi, rax
    mov rsi, rdx
    mov edx, '{'
    mov r12, rax
    mov r13, rsi
    call str_find_byte
    test rax, rax
    js .ok
    mov rdi, [.arena]
    mov rsi, r12
    mov rdx, r13
    LSTR rcx, r8, "{CLOUDFLARE_ACCOUNT_ID}"
    mov r9, [.env]
    call replace_in
    mov rdi, [.arena]
    mov rsi, rax
    LSTR rcx, r8, "{CLOUDFLARE_GATEWAY_ID}"
    mov r9, [.env]
    call replace_in
    mov [rbx + AUTH.base_url + STR.ptr], rax
    mov [rbx + AUTH.base_url + STR.len], rdx
.ok:
    xor eax, eax
.out:
    LEAVE

.headers_of:                        ; rax = source object or 0
    sub rsp, 8
    mov rdx, rax
    mov rdi, [.arena]
    mov rsi, [.headers]
    mov rcx, [.env]
    call add_headers
    add rsp, 8
    ret
.bedrock_token:                     ; .key = the stored or ambient Bedrock token
    sub rsp, 8
    mov rdi, [.p]
    mov rsi, [.plen]
    LSTR rdx, rcx, "amazon-bedrock"
    call str_eq
    test eax, eax
    jnz .token
    mov rdi, [.model]
    LSTR rsi, rdx, "api"
    LSTR rcx, r8, "bedrock-converse-stream"
    call sutil_is
    test eax, eax
    jz .no_token
.token:
    mov rdi, [.env]
    LSTR rsi, rdx, "AWS_BEARER_TOKEN_BEDROCK"
    call smod_env_value
    mov [.key], rax
    mov [.klen], rdx
.no_token:
    add rsp, 8
    ret
%undef .model
%undef .auth
%undef .arena
%undef .p
%undef .plen
%undef .id
%undef .ilen
%undef .rec
%undef .env
%undef .cfg
%undef .key
%undef .klen
%undef .headers
%undef .bearer
%undef .kind

; smod_resolve: resolve_value for other modules (MCP headers and environment).
FUNC smod_resolve
    jmp resolve_value
