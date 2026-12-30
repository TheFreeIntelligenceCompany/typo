; The context budget (context_budget.rs, context.rs): which reserve and keep sizes apply to a
; model, what a request weighs, and how long tool output is shortened so that it fits.
%include "src/context.inc"

NF      equ 9                       ; settings of one layer
F_RET   equ 0
F_CLASS equ 1
F_TEL   equ 2
F_RES   equ 3
F_KEEP  equ 4
F_HEAD  equ 5
F_PREV  equ 6
F_SAFE  equ 7
F_BPT   equ 8
BUDGET_BITS equ 0x1fb               ; all but telemetry
LEGACY_BITS equ (1 << F_RES) | (1 << F_KEEP)
SMALL_WINDOW equ 65536

struc LAYER
    .mask resq 1
    .v    resq NF
endstruc
L_MODEL  equ 0                      ; highest first
L_LMODEL equ 1
L_GLOBAL equ 2
L_LEGACY equ 3
L_SHIP   equ 4
NL       equ 5

struc SPAN
    .size  resq 1
    .rank  resq 1                   ; 0 for an error result, 1 otherwise
    .msg   resq 1
    .block resq 1
    .node  resq 1                   ; the text block
endstruc

section .bss
alignb 8
cb_policy:  resb POLICY_size
layers:     resb LAYER_size * NL
path:       resb BUF_size
work:       resb BUF_size
key:        resb BUF_size
src:        resb BUF_size
source_text: resb BUF_size          ; where the settings came from (POLICY.source)
spans:      resb BUF_size

section .rodata
align 8
f_half:   dq 0.5
f_one:    dq 1.0
f_two:    dq 2.0
f_four:   dq 4.0
f_maxint: dq 9007199254740991.0
f_safety: dq 0.0625
f_5pct:   dq 0.05
f_125:    dq 1.25

fld0: db "taskRetention", 0
fld1: db "classifierModel", 0
fld2: db "telemetry", 0
fld3: db "reserveTokens", 0
fld4: db "keepRecentTokens", 0
fld5: db "outputHeadroomTokens", 0
fld6: db "toolPreviewFraction", 0
fld7: db "safetyMarginFraction", 0
fld8: db "bytesPerToolToken", 0
align 8
fields: dq fld0, fld1, fld2, fld3, fld4, fld5, fld6, fld7, fld8

; exact "provider/model" keys with shipped profiles: name, then kind
shipped:
    db "anthropic/claude-opus-4-6", 0, 1, "anthropic/claude-sonnet-4-6", 0, 1
    db "anthropic/claude-sonnet-4-5", 0, 1, "anthropic/claude-haiku-4-5", 0, 1
    db "openai/gpt-5.4", 0, 2, "openai/gpt-5.3-codex", 0, 2, "openai/gpt-5.2", 0, 2
    db "openai-codex/gpt-5.4", 0, 2, "openai-codex/gpt-5.3-codex", 0, 2
    db "deepseek/deepseek-chat", 0, 3, "deepseek/deepseek-reasoner", 0, 3
    db "openrouter/deepseek/deepseek-chat", 0, 3, 0
s_ship1: db "shipped:anthropic-4", 0
s_ship2: db "shipped:openai-gpt5", 0
s_ship3: db "shipped:deepseek", 0
markers:
    db "Traceback (most recent call last)", 0, "AssertionError", 0, "panicked at ", 0
    db "FAILED", 0, "error[E", 0, "Error:", 0, 0
debug_words:
    db "debug", 0, "traceback", 0, "failing test", 0, "fix the bug", 0, "stack trace", 0, 0
log_words:
    db ".log", 0, "log ", 0, "logs", 0, "aggregate", 0, "csv", 0, "count ", 0, 0
exact_words:
    db "exact format", 0, "verbatim", 0, "transform", 0, "schema", 0, 0

section .text

; ---- estimates ----

; cb_chars: UTF-16 units of UTF-8 text.  in rdi, rsi = text  out rax. Clobbers rcx, rdx.
FUNC cb_chars
    xor eax, eax
    xor ecx, ecx
.next:
    cmp rcx, rsi
    jae .out
    movzx edx, byte [rdi + rcx]
    inc rcx
    mov r8d, edx
    and r8d, 0xC0
    cmp r8d, 0x80
    je .next
    inc rax
    cmp edx, 0xF0
    jb .next
    inc rax
    jmp .next
.out:
    ret

; cb_dump_units: UTF-16 units of a node written as compact JSON.  in rdi = node  out rax
FUNC cb_dump_units
    ENTER
    mov r12, rdi
    mov qword [work + BUF.len], 0
    lea rdi, [work]
    mov rsi, r12
    call json_write
    mov rdi, [work + BUF.ptr]
    mov rsi, [work + BUF.len]
    call cb_chars
    LEAVE

; member_chars: units of a string member, 0 when absent.  in rdi = node, rsi, rdx = key
PRIV member_chars
    push rbx
    call json_get_str
    test rax, rax
    jz .none
    mov rdi, rax
    mov rsi, rdx
    call cb_chars
    pop rbx
    ret
.none:
    xor eax, eax
    pop rbx
    ret

%macro MCHARS 2
    mov rdi, %1
    LSTR rsi, rdx, %2
    call member_chars
%endmacro

; block_chars: what one content block weighs.  in rdi = block   out rax
PRIV block_chars
    ENTER
    mov r12, rdi
    JSTR r12, "type"
    mov r13, rax
    mov r14, rdx
    test rax, rax
    jz .text
    STREQ r13, r14, "image"
    jnz .image
    STREQ r13, r14, "image_url"
    jnz .image
    STREQ r13, r14, "thinking"
    jnz .thinking
    STREQ r13, r14, "toolCall"
    jz .text
    MCHARS r12, "name"
    mov rbx, rax
    JGET r12, "arguments"
    mov rdi, rax
    call cb_dump_units
    add rax, rbx
    LEAVE
.image:
    mov eax, 4800
    LEAVE
.thinking:
    MCHARS r12, "thinking"
    LEAVE
.text:
    MCHARS r12, "text"
    LEAVE

; content_chars: units of a message's content.  in rdi = message   out rax
PRIV content_chars
    ENTER
    JGET rdi, "content"
    mov r12, rax
    mov rdi, rax
    call json_str
    test rax, rax
    jz .parts
    mov rdi, rax
    mov rsi, rdx
    call cb_chars
    LEAVE
.parts:
    mov rdi, r12
    call json_first
    mov rbx, rax
    xor r13d, r13d
.next:
    test rbx, rbx
    jz .done
    mov rdi, rbx
    call block_chars
    add r13, rax
    mov rbx, [rbx + JN.next]
    jmp .next
.done:
    mov rax, r13
    LEAVE

; cb_msg_tokens: message_tokens of context.rs for a session message.  in rdi  out rax
FUNC cb_msg_tokens
    ENTER
    mov r12, rdi
    JSTR r12, "role"
    mov r13, rax
    mov r14, rdx
    test rax, rax
    jz .content
    STREQ r13, r14, "branchSummary"
    jnz .summary
    STREQ r13, r14, "compactionSummary"
    jnz .summary
    STREQ r13, r14, "bashExecution"
    jnz .bash
    STREQ r13, r14, "system"
    jnz .system
.content:
    mov rdi, r12
    call content_chars
    jmp .round
.summary:
    MCHARS r12, "summary"
    jmp .round
.bash:
    MCHARS r12, "command"
    mov rbx, rax
    MCHARS r12, "output"
    add rax, rbx
    jmp .round
.system:
    mov rdi, r12
    call content_chars
    mov r15, rax
    JGET r12, "sections"
    mov rdi, rax
    call json_first
    mov rbx, rax
.section:
    test rbx, rbx
    jz .tools
    mov rdi, rbx
    call json_str
    test rax, rax
    jz .section_next
    mov rdi, rax
    mov rsi, rdx
    call cb_chars
    add r15, rax
.section_next:
    mov rbx, [rbx + JN.next]
    jmp .section
.tools:
    JGET r12, "toolsAdded"
    mov rbx, rax
    mov rdi, rax
    call json_type
    cmp eax, JT_ARR
    jne .system_done
    mov rdi, rbx
    call cb_dump_units
    add r15, rax
.system_done:
    mov rax, r15
.round:
    add rax, 3
    shr rax, 2
    LEAVE

; cb_tools_tokens: what the declared tools weigh, as the Rust version writes them:
; [{"type":"function","function":...}, ...].  in rdi = array of definitions or 0  out rax
FUNC cb_tools_tokens
    ENTER
    mov r12, rdi
    call json_len
    test rax, rax
    jz .out
    imul r13, rax, 31
    mov rdi, r12
    call cb_dump_units
    add rax, r13
    add rax, 3
    shr rax, 2
.out:
    LEAVE

; ---- settings ----

; put_value: in rdi = LAYER*, esi = field, rdx = value
%macro PUT 2
    mov rax, %2
    mov rdi, [L(0)]
    mov [rdi + LAYER.v + %1 * 8], rax
    bts qword [rdi + LAYER.mask], %1
%endmacro

; invalid: "Invalid <path>.<field> setting: <value>. Expected <what>"  in r12 = field index,
; r13 = value node, rsi = what (NUL-terminated). Returns -E_MSG in rax.
PRIV invalid
    ENTER
    mov r15, rsi
    mov qword [work + BUF.len], 0
    ; a number or switch given as a string is shown without quotes, as in the Rust version
    cmp r12, F_CLASS
    jbe .quoted
    mov rdi, r13
    call json_str
    test rax, rax
    jz .quoted
    lea rdi, [work]
    mov rsi, rax
    call buf_append
    jmp .said
.quoted:
    lea rdi, [work]
    mov rsi, r13
    call json_write
.said:
    lea rax, [fields]
    mov rbx, [rax + r12 * 8]
    ERRF "Invalid %s.%z setting: %s. Expected %z", qword [path + BUF.ptr], qword [path + BUF.len], rbx, qword [work + BUF.ptr], qword [work + BUF.len], r15
    LEAVE

%macro BAD 1
    ZSTR rsi, %1
    call invalid
    jmp .out
%endmacro

; number_in: the value of a finite number node.  in rdi  out xmm0, eax = 1 / 0
PRIV number_in
    push rbx
    call json_f64
    test eax, eax
    jz .out
    movq rbx, xmm0
    btr rbx, 63
    mov rcx, 0x7ff0000000000000
    cmp rbx, rcx
    setb al
    movzx eax, al
.out:
    pop rbx
    ret

; parse_layer: read one object of settings into a layer. The path is in `path`.
; in  rdi = object, rsi = LAYER*, edx = the fields to read     out rax = 0 / -E_MSG
PRIV parse_layer
    ENTER 32
    mov [L(0)], rsi
    mov [L(8)], rdx
    mov r15, rdi
    xor r12d, r12d
.field:
    cmp r12, NF
    jae .ok
    mov rax, [L(8)]
    bt rax, r12
    jnc .next
    lea rax, [fields]
    mov rbx, [rax + r12 * 8]
    mov rdi, rbx
    call str_len
    mov rdx, rax
    mov rdi, r15
    mov rsi, rbx
    call json_get
    test rax, rax
    jz .next
    mov r13, rax
    cmp byte [rax + JN.type], JT_NULL
    je .next
    cmp r12, F_RET
    je .retention
    cmp r12, F_CLASS
    je .classifier
    cmp r12, F_TEL
    je .telemetry
    cmp r12, F_PREV
    jae .fraction
    ; a non-negative safe integer
    mov rdi, r13
    call number_in
    test eax, eax
    jz .bad_int
    pxor xmm1, xmm1
    comisd xmm0, xmm1
    jb .bad_int
    comisd xmm0, [f_maxint]
    ja .bad_int
    cvttsd2si rax, xmm0
    cvtsi2sd xmm1, rax
    ucomisd xmm0, xmm1
    jne .bad_int
    cmp r12, F_HEAD
    jne .int_ok
    test rax, rax
    jnz .int_ok
    ERRF "Invalid %s.outputHeadroomTokens setting: 0. Expected a positive safe integer.", qword [path + BUF.ptr], qword [path + BUF.len]
    jmp .out
.int_ok:
    mov rbx, rax
    mov rdi, [L(0)]
    mov [rdi + LAYER.v + r12 * 8], rbx
    bts qword [rdi + LAYER.mask], r12
    jmp .next
.bad_int:
    BAD "a non-negative safe integer."
.fraction:
    mov rdi, r13
    call number_in
    test eax, eax
    jz .not_finite
    movq rbx, xmm0
    pxor xmm1, xmm1
    cmp r12, F_SAFE
    je .safety
    cmp r12, F_BPT
    je .bpt
    comisd xmm0, xmm1
    jbe .bad_preview
    comisd xmm0, [f_one]
    ja .bad_preview
    jmp .int_stored
.safety:
    comisd xmm0, xmm1
    jb .bad_safety
    comisd xmm0, [f_half]
    ja .bad_safety
    jmp .int_stored
.bpt:
    comisd xmm0, [f_half]
    jb .bad_bpt
    comisd xmm0, [f_four]
    ja .bad_bpt
.int_stored:
    mov rdi, [L(0)]
    mov [rdi + LAYER.v + r12 * 8], rbx
    bts qword [rdi + LAYER.mask], r12
    jmp .next
.not_finite:
    BAD "a finite number."
.bad_preview:
    BAD "a number in (0, 1]."
.bad_safety:
    BAD "a number in [0, 0.5]."
.bad_bpt:
    BAD "a number in [0.5, 4]."
.retention:
    mov rdi, r13
    call json_str
    test rax, rax
    jz .bad_retention
    mov rdi, rax
    mov rsi, rdx
    call str_trim
    mov rbx, rax
    mov r14, rdx
    mov qword [work + BUF.len], 0
    lea rdi, [work]
    mov rsi, rbx
    mov rdx, r14
    call str_lower
    mov rbx, [work + BUF.ptr]
    mov r14, [work + BUF.len]
    xor eax, eax
    mov [L(16)], rax
    STREQ rbx, r14, "off"
    jnz .retention_ok
    STREQ rbx, r14, "none"
    jnz .retention_ok
    mov qword [L(16)], RET_DET
    STREQ rbx, r14, "deterministic"
    jnz .retention_ok
    STREQ rbx, r14, "default"
    jnz .retention_ok
    mov qword [L(16)], RET_CLASS
    STREQ rbx, r14, "classifier"
    jnz .retention_ok
    mov rdi, r13
    call json_str
    mov rbx, rax
    mov r14, rdx
    ERRF 'Invalid %s.taskRetention setting: %j. Expected "off", "deterministic", or "classifier".', qword [path + BUF.ptr], qword [path + BUF.len], rbx, r14
    jmp .out
.retention_ok:
    PUT F_RET, [L(16)]
    jmp .next
.bad_retention:
    BAD '"off", "deterministic", or "classifier".'
.classifier:
    mov rdi, r13
    call json_str
    test rax, rax
    jz .bad_classifier
    mov rdi, rax
    mov rsi, rdx
    call str_trim
    test rdx, rdx
    jz .bad_classifier
    PUT F_CLASS, 1
    jmp .next
.bad_classifier:
    BAD "a non-empty string."
.telemetry:
    cmp byte [r13 + JN.type], JT_BOOL
    jne .bad_telemetry
    movzx ebx, byte [r13 + JN.flag]
    PUT F_TEL, rbx
    jmp .next
.bad_telemetry:
    BAD "a boolean."
.next:
    inc r12
    jmp .field
.ok:
    xor eax, eax
.out:
    LEAVE

; set_path: path = prefix, or prefix.modelOverrides["key"] when edx = 1.  in rdi, rsi = prefix
PRIV set_path
    ENTER
    mov r12, rdi
    mov r13, rsi
    mov r14d, edx
    mov qword [path + BUF.len], 0
    lea rbx, [path]
    mov rdi, rbx
    mov rsi, r12
    mov rdx, r13
    call buf_append
    test r14d, r14d
    jz .out
    BFMT rbx, '.modelOverrides["%s"]', qword [key + BUF.ptr], qword [key + BUF.len]
.out:
    LEAVE

; not_object: "Invalid <path> setting: <value>. Expected an object."  in rdi = value
PRIV not_object
    ENTER
    mov r12, rdi
    mov qword [work + BUF.len], 0
    lea rdi, [work]
    mov rsi, r12
    call json_write
    ERRF "Invalid %s setting: %s. Expected an object.", qword [path + BUF.ptr], qword [path + BUF.len], qword [work + BUF.ptr], qword [work + BUF.len]
    LEAVE

%macro LAYERP 2
    lea %1, [layers + %2 * LAYER_size]
%endmacro

; read_layers: the four layers of the settings for the model in `key`.  out rax = 0 / -E_MSG
PRIV read_layers
    ENTER
    JGET [ag_settings], "compaction"
    mov r12, rax
    mov rdi, rax
    call json_type
    cmp eax, JT_OBJ
    jne .budget
    LSTR rdi, rsi, "compaction"
    xor edx, edx
    call set_path
    mov rdi, r12
    LAYERP rsi, L_LEGACY
    mov edx, LEGACY_BITS
    call parse_layer
    test rax, rax
    js .out
    JGET r12, "modelOverrides"
    mov r13, rax
    mov rdi, rax
    call json_type
    cmp eax, JT_OBJ
    jne .budget
    mov rdi, r13
    mov rsi, [key + BUF.ptr]
    mov rdx, [key + BUF.len]
    call json_get
    test rax, rax
    jz .budget
    mov r13, rax
    LSTR rdi, rsi, "compaction"
    mov edx, 1
    call set_path
    cmp byte [r13 + JN.type], JT_OBJ
    jne .bad
    mov rdi, r13
    LAYERP rsi, L_LMODEL
    mov edx, LEGACY_BITS
    call parse_layer
    test rax, rax
    js .out
.budget:
    JGET [ag_settings], "contextBudget"
    test rax, rax
    jz .ok
    mov r12, rax
    cmp byte [rax + JN.type], JT_NULL
    je .ok
    LSTR rdi, rsi, "contextBudget"
    xor edx, edx
    call set_path
    mov r13, r12
    cmp byte [r12 + JN.type], JT_OBJ
    jne .bad
    mov rdi, r12
    LAYERP rsi, L_GLOBAL
    mov edx, BUDGET_BITS | (1 << F_TEL)
    call parse_layer
    test rax, rax
    js .out
    JGET r12, "modelOverrides"
    test rax, rax
    jz .ok
    mov r13, rax
    cmp byte [rax + JN.type], JT_NULL
    je .ok
    cmp byte [rax + JN.type], JT_OBJ
    je .overrides
    LSTR rdi, rsi, "contextBudget.modelOverrides"
    xor edx, edx
    call set_path
    jmp .bad
.overrides:
    mov rdi, r13
    mov rsi, [key + BUF.ptr]
    mov rdx, [key + BUF.len]
    call json_get
    test rax, rax
    jz .ok
    mov r13, rax
    LSTR rdi, rsi, "contextBudget"
    mov edx, 1
    call set_path
    cmp byte [r13 + JN.type], JT_NULL
    je .ok
    cmp byte [r13 + JN.type], JT_OBJ
    jne .bad
    mov rdi, r13
    LAYERP rsi, L_MODEL
    mov edx, BUDGET_BITS | (1 << F_TEL)
    call parse_layer
    jmp .out
.bad:
    mov rdi, r13
    call not_object
    jmp .out
.ok:
    xor eax, eax
.out:
    LEAVE

; pick: the first layer that has a field.  in edi = field, rsi = default  out rax
PRIV pick
    lea rcx, [layers]
    mov edx, NL
.next:
    bt qword [rcx + LAYER.mask], rdi
    jc .found
    add rcx, LAYER_size
    dec edx
    jnz .next
    mov rax, rsi
    ret
.found:
    mov rax, [rcx + LAYER.v + rdi * 8]
    ret

%macro PICK 3
    mov edi, %2
    mov rsi, %3
    call pick
    mov [cb_policy + %1], rax
%endmacro

; model_number: a positive member of the model node.  in rdi = model, rsi, rdx = key
; out rax = value, 0 when it is not a number
PRIV model_number
    push rbx
    call json_get
    mov rdi, rax
    call json_f64
    test eax, eax
    jz .none
    cvttsd2si rax, xmm0
    test rax, rax
    jns .out
.none:
    xor eax, eax
.out:
    pop rbx
    ret

; cb_resolve: the budget for a model, into cb_policy.
; in  rdi = model node or 0     out rax = 0 / -E_MSG
FUNC cb_resolve
    ENTER 16
    mov r15, rdi
    lea rdi, [cb_policy]
    mov esi, POLICY_size
    call mem_zero
    lea rdi, [layers]
    mov esi, LAYER_size * NL
    call mem_zero
    ; the key of the model
    mov qword [key + BUF.len], 0
    lea r14, [key]
    test r15, r15
    jz .unknown
    JSTR r15, "provider"
    mov r12, rax
    mov r13, rdx
    JSTR r15, "id"
    mov rbx, rax
    mov r8, rdx
    mov [L(0)], r8
    BFMT r14, "%s/%s", r12, r13, rbx, qword [L(0)]
    jmp .keyed
.unknown:
    mov rdi, r14
    LSTR rsi, rdx, "unknown/unknown"
    call buf_append
.keyed:
    mov rdi, r15
    LSTR rsi, rdx, "contextWindow"
    call model_number
    mov [cb_policy + POLICY.window], rax
    mov rdi, r15
    LSTR rsi, rdx, "maxTokens"
    call model_number
    test rax, rax
    jnz .max
    mov eax, 16384
.max:
    mov [cb_policy + POLICY.maxtok], rax
    call read_layers
    test rax, rax
    js .out
    ; the shipped profile of this exact model
    xor r13d, r13d                  ; 0 none
    lea rbx, [shipped]
.ship:
    cmp byte [rbx], 0
    je .shipped
    mov rdi, rbx
    call str_len
    mov r12, rax
    mov rdi, rbx
    mov rsi, rax
    mov rdx, [key + BUF.ptr]
    mov rcx, [key + BUF.len]
    call str_eq
    test eax, eax
    jnz .profile
    lea rbx, [rbx + r12 + 2]
    jmp .ship
.profile:
    movzx r13d, byte [rbx + r12 + 1]
    mov qword [layers + L_SHIP * LAYER_size + LAYER.mask], (1 << F_SAFE) | (1 << F_BPT)
    mov rax, [f_125]
    mov rcx, [f_5pct]
    cmp r13d, 3
    jne .put_profile
    mov rax, [f_one]
    mov rcx, [f_safety]
.put_profile:
    mov [layers + L_SHIP * LAYER_size + LAYER.v + F_BPT * 8], rax
    mov [layers + L_SHIP * LAYER_size + LAYER.v + F_SAFE * 8], rcx
.shipped:
    ; default reserve (r12) and keep (rbx), scaled for small windows
    mov r12d, 16384
    mov ebx, 20000
    mov rax, [cb_policy + POLICY.window]
    test rax, rax
    jz .defaults
    cmp rax, SMALL_WINDOW
    jae .defaults
    mov rcx, rax
    shr rcx, 2
    cmp rcx, r12
    cmova rcx, r12
    mov edx, 256
    cmp rcx, rdx
    cmovb rcx, rdx
    mov r12, rcx
    shr rax, 1
    cmp rax, rbx
    cmova rax, rbx
    mov edx, 512
    cmp rax, rdx
    cmovb rax, rdx
    mov rbx, rax
.defaults:
    PICK POLICY.reserve, F_RES, r12
    PICK POLICY.keep, F_KEEP, rbx
    PICK POLICY.headroom, F_HEAD, 0
    PICK POLICY.preview, F_PREV, [f_one]
    PICK POLICY.safety, F_SAFE, [f_safety]
    PICK POLICY.bpt, F_BPT, [f_one]
    PICK POLICY.retention, F_RET, RET_DET
    PICK POLICY.telemetry, F_TEL, 0
    ; where the values came from
    mov qword [source_text + BUF.len], 0
    lea r12, [source_text]
    test qword [layers + L_MODEL * LAYER_size + LAYER.mask], BUDGET_BITS
    jz .not_model
    BFMT r12, "override:contextBudget[%s]", qword [key + BUF.ptr], qword [key + BUF.len]
    jmp .sourced
.not_model:
    test qword [layers + L_LMODEL * LAYER_size + LAYER.mask], BUDGET_BITS
    jz .not_lmodel
    BFMT r12, "override:compaction[%s]", qword [key + BUF.ptr], qword [key + BUF.len]
    jmp .sourced
.not_lmodel:
    LSTR rsi, rdx, "override:contextBudget"
    test qword [layers + L_GLOBAL * LAYER_size + LAYER.mask], BUDGET_BITS
    jnz .append
    LSTR rsi, rdx, "override:compaction"
    test qword [layers + L_LEGACY * LAYER_size + LAYER.mask], BUDGET_BITS
    jnz .append
    LSTR rsi, rdx, "shipped:anthropic-4"
    cmp r13d, 1
    je .append
    LSTR rsi, rdx, "shipped:openai-gpt5"
    cmp r13d, 2
    je .append
    LSTR rsi, rdx, "shipped:deepseek"
    cmp r13d, 3
    je .append
    call class_name
    mov r14, rax
    mov r15, rdx
    BFMT r12, "fallback:%s", r14, r15
    jmp .sourced
.append:
    mov rdi, r12
    call buf_append
.sourced:
    mov rax, [source_text + BUF.ptr]
    mov [cb_policy + POLICY.source + STR.ptr], rax
    mov rax, [source_text + BUF.len]
    mov [cb_policy + POLICY.source + STR.len], rax
    xor eax, eax
.out:
    LEAVE

; class_name: the endpoint class of cb_policy.window.  out rax, rdx
PRIV class_name
    mov rcx, [cb_policy + POLICY.window]
    LSTR rax, rdx, "unknown"
    test rcx, rcx
    jz .out
    LSTR rax, rdx, "small"
    cmp rcx, 32768
    jbe .out
    LSTR rax, rdx, "medium"
    cmp rcx, 131072
    jbe .out
    LSTR rax, rdx, "large"
.out:
    ret

; ---- the request ----

; contains: does one of a list of words occur?  in rdi, rsi = text, rdx = list  out eax
PRIV contains
    ENTER
    mov r12, rdi
    mov r13, rsi
    mov rbx, rdx
.word:
    cmp byte [rbx], 0
    je .no
    mov rdi, rbx
    call str_len
    mov r14, rax
    mov rdi, r12
    mov rsi, r13
    mov rdx, rbx
    mov rcx, rax
    call str_find
    test rax, rax
    jns .yes
    lea rbx, [rbx + r14 + 1]
    jmp .word
.yes:
    mov eax, 1
    LEAVE
.no:
    xor eax, eax
    LEAVE

; suffix_start: where a suffix of at most rdx bytes starts, on a character boundary.
; in  rdi, rsi = text, rdx = bytes     out rax
PRIV suffix_start
    mov rax, rsi
    sub rax, rdx
    jae .walk
    xor eax, eax
.walk:
    cmp rax, rsi
    jae .out
    mov cl, [rdi + rax]
    and cl, 0xC0
    cmp cl, 0x80
    jne .out
    inc rax
    jmp .walk
.out:
    ret

; prefix_len: at most rdx bytes, on a character boundary.  in rdi, rsi, rdx  out rax
PRIV prefix_len
    cmp rdx, rsi
    jb .walk
    mov rax, rsi
    ret
.walk:
    mov rax, rdx
.back:
    test rax, rax
    jz .out
    mov cl, [rdi + rax]
    and cl, 0xC0
    cmp cl, 0x80
    jne .out
    dec rax
    jmp .back
.out:
    ret

; error_text: does a tool's text look like a failure?  in rdi, rsi = text  out eax
PRIV error_text
    ENTER
    mov r12, rdi
    mov r13, rsi
    mov edx, 2048
    call prefix_len
    mov rdi, r12
    mov rsi, rax
    lea rdx, [markers]
    call contains
    test eax, eax
    jnz .out
    mov rdi, r12
    mov rsi, r13
    mov edx, 2048
    call suffix_start
    lea rdi, [r12 + rax]
    mov rsi, r13
    sub rsi, rax
    lea rdx, [markers]
    call contains
.out:
    LEAVE

; is_error: a tool result that failed.  in rdi = toolResult message   out eax
PRIV is_error
    ENTER
    mov r12, rdi
    JGET r12, "isError"
    mov rdi, rax
    xor esi, esi
    call json_bool
    test eax, eax
    jnz .out
    JGET r12, "content"
    mov r13, rax
    mov rdi, rax
    call json_str
    test rax, rax
    jz .blocks
    mov rdi, rax
    mov rsi, rdx
    call error_text
    jmp .out
.blocks:
    mov rdi, r13
    call json_first
    mov rbx, rax
.block:
    test rbx, rbx
    jz .no
    JSTR rbx, "text"
    test rax, rax
    jz .next
    mov rdi, rax
    mov rsi, rdx
    call error_text
    test eax, eax
    jnz .out
.next:
    mov rbx, [rbx + JN.next]
    jmp .block
.no:
    xor eax, eax
.out:
    LEAVE

; strategy: what the task is about (detect_task_strategy).  in rdi = messages
; out eax = 0 general, 1 log_aggregation, 2 debugging, 3 exact_transform
PRIV strategy
    ENTER 16
    mov r12, rdi
    call json_first
    mov rbx, rax
    xor r13d, r13d                  ; latest user message
    xor r14d, r14d                  ; a tool failed
.message:
    test rbx, rbx
    jz .seen
    JSTR rbx, "role"
    test rax, rax
    jz .next
    mov r15, rax
    mov [L(0)], rdx
    STREQ r15, [L(0)], "user"
    jz .tool
    mov r13, rbx
    jmp .next
.tool:
    STREQ r15, [L(0)], "toolResult"
    jz .next
    mov rdi, rbx
    call is_error
    or r14d, eax
.next:
    mov rbx, [rbx + JN.next]
    jmp .message
.seen:
    mov qword [work + BUF.len], 0
    test r13, r13
    jz .words
    JGET r13, "content"
    mov r15, rax
    mov rdi, rax
    call json_str
    test rax, rax
    jz .parts
    lea rdi, [work]
    mov rsi, rax
    call str_lower
    jmp .words
.parts:
    mov rdi, r15
    call json_first
    mov rbx, rax
.part:
    test rbx, rbx
    jz .words
    JSTR rbx, "text"
    test rax, rax
    jz .part_next
    mov r15, rax
    mov r13, rdx
    cmp qword [work + BUF.len], 0
    je .first
    lea rdi, [work]
    mov esi, 10
    call buf_byte
.first:
    lea rdi, [work]
    mov rsi, r15
    mov rdx, r13
    call str_lower
.part_next:
    mov rbx, [rbx + JN.next]
    jmp .part
.words:
    mov eax, 2
    test r14d, r14d
    jnz .out
    mov rdi, [work + BUF.ptr]
    mov rsi, [work + BUF.len]
    lea rdx, [debug_words]
    call contains
    test eax, eax
    mov eax, 2
    jnz .out
    mov rdi, [work + BUF.ptr]
    mov rsi, [work + BUF.len]
    lea rdx, [log_words]
    call contains
    test eax, eax
    mov eax, 1
    jnz .out
    mov rdi, [work + BUF.ptr]
    mov rsi, [work + BUF.len]
    lea rdx, [exact_words]
    call contains
    lea eax, [rax + rax * 2]        ; 3 or 0
.out:
    LEAVE

; preview: a shortened tool text into `work`.  in rdi, rsi = text, rdx = share, ecx = strategy
PRIV preview
    ENTER 32
    mov r12, rdi
    mov r13, rsi
    mov r14, rdx
    mov r15d, ecx
    mov rbx, rsi
    sub rbx, rdx
    jae .omitted
    xor ebx, ebx
.omitted:
    mov qword [path + BUF.len], 0   ; the notice
    lea rax, [path]
    cmp r15d, 1
    je .log
    cmp r15d, 2
    je .debug
    mov rdi, rax
    LSTR rsi, rdx, 10, "[Tool output shortened for context. Request a smaller range for omitted content.]", 10
    call buf_append
    jmp .noticed
.log:
    BFMT rax, "%c[Tool output shortened for context (~%u bytes omitted). Process large inputs on disk or request a smaller range.]%c", 10, rbx, 10
    jmp .noticed
.debug:
    BFMT rax, "%c[Tool output shortened for context (~%u bytes omitted; preserved head/tail error context). Request a smaller range for omitted lines.]%c", 10, rbx, 10
.noticed:
    cmp r14, [path + BUF.len]
    jae .effective
    mov qword [path + BUF.len], 0
    cmp r14, 5
    jb .effective
    lea rdi, [path]
    LSTR rsi, rdx, "[...]"
    call buf_append
.effective:
    mov rax, r14
    sub rax, [path + BUF.len]
    jae .avail
    xor eax, eax
.avail:
    mov rbx, rax                    ; bytes for head and tail
    ; head share: a third when debugging, two thirds for logs, else half
    xor edx, edx
    cmp r15d, 2
    je .third
    cmp r15d, 1
    je .two_thirds
    shr rax, 1
    jmp .head
.third:
    mov ecx, 3
    div rcx
    jmp .head
.two_thirds:
    add rax, rax
    mov ecx, 3
    div rcx
.head:
    mov [L(0)], rax
    sub rbx, rax
    mov rdi, r12
    mov rsi, r13
    mov rdx, rax
    call prefix_len
    mov qword [work + BUF.len], 0
    lea rdi, [work]
    mov rsi, r12
    mov rdx, rax
    call buf_append
    lea rdi, [work]
    mov rsi, [path + BUF.ptr]
    mov rdx, [path + BUF.len]
    call buf_append
    mov rdi, r12
    mov rsi, r13
    mov rdx, rbx
    call suffix_start
    lea rdi, [work]
    lea rsi, [r12 + rax]
    mov rdx, r13
    sub rdx, rax
    call buf_append
    LEAVE

PRIV span_order
    %assign i 0
    %rep 4
    mov rax, [rdi + i * 8]
    cmp rax, [rsi + i * 8]
    jb .less
    ja .more
    %assign i i+1
    %endrep
    xor eax, eax
    ret
.less:
    mov eax, -1
    ret
.more:
    mov eax, 1
    ret

; fixed_of: what a message weighs beyond its tool output, in the form it is sent in.
; in  rdi = message     out rax (tool results: images only)
PRIV fixed_of
    ENTER 32
    mov r12, rdi
    xor r13d, r13d                  ; units of the content
    xor r14d, r14d                  ; units of thinking
    xor r15d, r15d                  ; images of a tool result
    mov qword [L(8)], 0             ; bytes of the tool calls, written to `src`
    mov qword [src + BUF.len], 0
    JSTR r12, "role"
    mov [L(0)], rax
    mov [L(16)], rdx
    JGET r12, "content"
    mov rbx, rax
    mov rdi, rax
    call json_str
    test rax, rax
    jz .blocks
    mov rdi, rax
    mov rsi, rdx
    call cb_chars
    mov r13, rax
    jmp .counted
.blocks:
    mov rdi, rbx
    call json_first
    mov rbx, rax
.block:
    test rbx, rbx
    jz .counted
    JSTR rbx, "type"
    test rax, rax
    jz .block_next
    mov r12, rax
    mov [L(24)], rdx
    STREQ r12, [L(24)], "text"
    jz .not_text
    MCHARS rbx, "text"
    add r13, rax
    jmp .block_next
.not_text:
    STREQ r12, [L(24)], "image"
    jz .not_image
    inc r15
    add r13, 4800
    jmp .block_next
.not_image:
    STREQ r12, [L(24)], "thinking"
    jz .not_thinking
    MCHARS rbx, "thinking"
    add r14, rax
    jmp .block_next
.not_thinking:
    STREQ r12, [L(24)], "toolCall"
    jz .block_next
    ; {"type":"function","id":ID,"function":{"name":N,"arguments":"ARGS"}}
    cmp qword [src + BUF.len], 0
    jne .comma
    lea rdi, [src]
    mov esi, '['
    call buf_byte
    jmp .call
.comma:
    lea rdi, [src]
    mov esi, ','
    call buf_byte
.call:
    mov qword [work + BUF.len], 0
    JGET rbx, "arguments"
    lea rdi, [work]
    mov rsi, rax
    call json_write
    JSTR rbx, "id"
    mov r12, rax
    mov [L(24)], rdx
    lea rax, [src]
    BFMT rax, '{"type":"function","id":%j,"function":{"name":', r12, qword [L(24)]
    JSTR rbx, "name"
    mov r12, rax
    mov [L(24)], rdx
    lea rax, [src]
    BFMT rax, '%j,"arguments":%j}}', r12, qword [L(24)], qword [work + BUF.ptr], qword [work + BUF.len]
.block_next:
    mov rbx, [rbx + JN.next]
    jmp .block
.counted:
    mov rax, [L(0)]
    test rax, rax
    jz .plain
    STREQ rax, [L(16)], "toolResult"
    jz .plain
    imul rax, r15, 1200
    add rax, 8
    LEAVE
.plain:
    lea rax, [r13 + 3]
    shr rax, 2
    add rax, 8
    mov r13, rax
    lea rax, [r14 + 3]
    shr rax, 2
    add r13, rax
    cmp qword [src + BUF.len], 0
    je .done
    lea rdi, [src]
    mov esi, ']'
    call buf_byte
    mov rdi, [src + BUF.ptr]
    mov rsi, [src + BUF.len]
    call cb_chars
    add rax, 3
    shr rax, 2
    add r13, rax
.done:
    mov rax, r13
    LEAVE

; to_f64 / ceil and floor helpers
%macro I2F 2
    cvtsi2sd %1, %2
%endmacro

; cb_fit_messages: fit a request to the budget in cb_policy: shorten long tool output in
; place and say how many tokens the reply may have.
; in  rdi = ARENA* for new texts, rsi = messages (tool results may be changed), rdx = system
;     prompt units, rcx = tools or 0, r8 = running estimate of the context in tokens
; out rax = output limit, rdx = tool bytes left out; emits context_budget when telemetry is on
FUNC cb_fit_messages
    ENTER 160
    %define .arena  L(0)
    %define .msgs   L(8)
    %define .fixed  L(16)
    %define .tools  L(24)
    %define .est    L(32)
    %define .before L(40)
    %define .after  L(48)
    %define .total  L(56)
    %define .limit  L(64)
    %define .prev   L(72)
    %define .strat  L(80)
    %define .over   L(88)
    %define .budget L(96)
    %define .weight L(104)
    %define .count  L(112)
    %define .i      L(120)
    %define .node   L(128)
    mov [.arena], rdi
    mov [.msgs], rsi
    mov [.est], r8
    mov r12, rcx
    ; the system message: 8 and a quarter of its units
    lea rax, [rdx + 3]
    shr rax, 2
    add rax, 8
    mov [.fixed], rax
    mov rdi, r12
    call cb_tools_tokens
    add [.fixed], rax
    mov qword [.before], 0
    mov qword [.prev], 0
    mov qword [.strat], 0
    mov qword [.over], 0
    mov qword [spans + BUF.len], 0
    mov rdi, [.msgs]
    call json_first
    mov rbx, rax
    xor r14d, r14d                  ; message index
.message:
    test rbx, rbx
    jz .measured
    mov rdi, rbx
    call fixed_of
    add [.fixed], rax
    JSTR rbx, "role"
    test rax, rax
    jz .message_next
    STREQ rax, rdx, "toolResult"
    jz .message_next
    mov rdi, rbx
    call is_error
    xor eax, 1
    mov r15d, eax                   ; rank
    JGET rbx, "content"
    mov rdi, rax
    call json_first
    mov r12, rax
    xor r13d, r13d                  ; block index
.span:
    test r12, r12
    jz .message_next
    JSTR r12, "text"
    test rax, rax
    jz .span_next
    sub rsp, 48
    mov [rsp + SPAN.size], rdx
    mov [rsp + SPAN.rank], r15
    mov [rsp + SPAN.msg], r14
    mov [rsp + SPAN.block], r13
    mov [rsp + SPAN.node], r12
    add [.before], rdx
    lea rdi, [spans]
    mov rsi, rsp
    mov edx, SPAN_size
    call buf_append
    add rsp, 48
.span_next:
    inc r13
    mov r12, [r12 + JN.next]
    jmp .span
.message_next:
    inc r14
    mov rbx, [rbx + JN.next]
    jmp .message
.measured:
    mov rax, [.before]
    mov [.after], rax
    ; est tool tokens = ceil(bytes / bpt)
    I2F xmm0, qword [.before]
    divsd xmm0, [cb_policy + POLICY.bpt]
    roundsd xmm0, xmm0, 10
    cvttsd2si rax, xmm0
    add rax, [.fixed]
    mov [.total], rax
    mov rax, [cb_policy + POLICY.maxtok]
    mov [.limit], rax
    mov r12, [cb_policy + POLICY.window]
    test r12, r12
    jz .unprojected
    ; safety margin = min(round(window * fraction), 1024)
    I2F xmm0, r12
    mulsd xmm0, [cb_policy + POLICY.safety]
    addsd xmm0, [f_half]
    cvttsd2si r13, xmm0
    mov eax, 1024
    cmp r13, rax
    cmova r13, rax
    mov rax, r12
    sub rax, [.fixed]
    jbe .nothing
    sub rax, r13
    jbe .nothing
    cmp rax, 2
    jae .room
.nothing:
    mov qword [.limit], 1
    mov qword [.over], 1
    jmp .report
.room:
    mov r14, rax                    ; available
    mov rax, [cb_policy + POLICY.headroom]
    test rax, rax
    jnz .headroom
    mov rax, [cb_policy + POLICY.maxtok]
.headroom:
    cmp rax, [cb_policy + POLICY.maxtok]
    cmova rax, [cb_policy + POLICY.maxtok]
    mov rcx, r12
    shr rcx, 2
    cmp rax, rcx
    cmova rax, rcx
    mov rcx, r14
    shr rcx, 1
    cmp rax, rcx
    cmova rax, rcx
    test rax, rax
    jnz .limited
    mov eax, 1
.limited:
    mov [.limit], rax
    ; byte budget = floor(floor((available - limit) * fraction) * bpt)
    mov rcx, r14
    sub rcx, rax
    jae .has
    xor ecx, ecx
.has:
    I2F xmm0, rcx
    mulsd xmm0, [cb_policy + POLICY.preview]
    roundsd xmm0, xmm0, 9
    mulsd xmm0, [cb_policy + POLICY.bpt]
    cvttsd2si rax, xmm0
    mov [.budget], rax
    cmp qword [.before], 0
    je .unprojected
    cmp [.before], rax
    jbe .unprojected
    ; ---- shorten ----
    cmp qword [cb_policy + POLICY.retention], RET_OFF
    je .general
    mov rdi, [.msgs]
    call strategy
    mov [.strat], rax
.general:
    lea rdi, [spans]
    mov rax, [rdi + BUF.len]
    xor edx, edx
    mov ecx, SPAN_size
    div rcx
    mov [.count], rax
    mov rdi, [spans + BUF.ptr]
    mov rsi, rax
    mov edx, SPAN_size
    lea rcx, [span_order]
    xor r8d, r8d
    call mem_sort
    mov qword [.weight], 0
    xor ebx, ebx
.weigh:
    cmp rbx, [.count]
    jae .weighed
    imul rax, rbx, SPAN_size
    add rax, [spans + BUF.ptr]
    call .weight_of
    add [.weight], rcx
    inc rbx
    jmp .weigh
.weighed:
    mov qword [.after], 0
    xor ebx, ebx
.fit:
    cmp rbx, [.count]
    jae .report
    imul rax, rbx, SPAN_size
    add rax, [spans + BUF.ptr]
    mov r12, [rax + SPAN.size]
    mov r14, [rax + SPAN.node]
    call .weight_of
    ; share = budget * w / remaining weight
    xor r13d, r13d
    cmp qword [.weight], 0
    je .shared
    mov rax, [.budget]
    mul rcx
    div qword [.weight]
    mov r13, rax
.shared:
    sub [.weight], rcx
    jae .weight_ok
    mov qword [.weight], 0
.weight_ok:
    cmp r12, r13
    ja .cut
    sub [.budget], r12
    jae .kept
    mov qword [.budget], 0
.kept:
    add [.after], r12
    jmp .fit_next
.cut:
    JSTR r14, "text"
    mov rdi, rax
    mov rsi, rdx
    mov rdx, r13
    mov rcx, [.strat]
    call preview
    mov rdi, [.arena]
    lea rsi, [work]
    call buf_dup
    mov r12, rax
    mov r13, rdx
    add [.after], rdx
    sub [.budget], rdx
    jae .replace
    mov qword [.budget], 0
.replace:
    inc qword [.prev]
    mov rdi, [.arena]
    JSETS rdi, r14, "text", r12, r13
.fit_next:
    inc rbx
    jmp .fit

.weight_of:                         ; rax = span -> rcx
    mov ecx, 1
    cmp qword [rax + SPAN.rank], 0
    jne .one
    cmp qword [cb_policy + POLICY.retention], RET_OFF
    je .one
    cmp qword [.strat], 2
    jne .one
    mov ecx, 2
.one:
    ret

.unprojected:
    ; the reply limit of request_with_policy: what the running estimate leaves, within what
    ; the measured request leaves
    mov rax, [cb_policy + POLICY.maxtok]
    mov r12, [cb_policy + POLICY.window]
    test r12, r12
    jz .estimated
    mov rcx, r12
    sub rcx, [.est]
    jbe .floor
    sub rcx, 4096
    ja .bounded
.floor:
    mov ecx, 1
.bounded:
    cmp rax, rcx
    cmova rax, rcx
.estimated:
    mov rcx, [cb_policy + POLICY.headroom]
    test rcx, rcx
    jz .ceiling
    cmp rax, rcx
    cmova rax, rcx
.ceiling:
    test r12, r12
    jz .set_limit
    I2F xmm0, r12
    mulsd xmm0, [cb_policy + POLICY.safety]
    addsd xmm0, [f_half]
    cvttsd2si rcx, xmm0
    mov edx, 1024
    cmp rcx, rdx
    cmova rcx, rdx
    mov rdx, r12
    sub rdx, [.total]
    jbe .no_room
    sub rdx, rcx
    ja .room_left
.no_room:
    mov edx, 1
.room_left:
    cmp rax, rdx
    cmova rax, rdx
.set_limit:
    test rax, rax
    jnz .store
    mov eax, 1
.store:
    mov [.limit], rax

.report:
    cmp qword [cb_policy + POLICY.telemetry], 0
    je .done
    ; shortened requests report the size after
    I2F xmm0, qword [.after]
    divsd xmm0, [cb_policy + POLICY.bpt]
    roundsd xmm0, xmm0, 10
    cvttsd2si r13, xmm0
    add r13, [.fixed]
    cmp qword [.prev], 0
    cmove r13, [.total]
    EV "context_budget"
    mov r12, rax
    lea r14, [a_evt]
    mov rdi, r14
    JSETS rdi, r12, "profileSource", [cb_policy + POLICY.source + STR.ptr], [cb_policy + POLICY.source + STR.len]
    EVS r12, "profileVersion", "1"
    call class_name
    mov rbx, rax
    mov r15, rdx
    mov rdi, r14
    JSETS rdi, r12, "endpointClass", rbx, r15
    mov rdi, r14
    JSETI rdi, r12, "contextWindow", [cb_policy + POLICY.window]
    mov rdi, r14
    JSETI rdi, r12, "estimatedFixedTokens", [.fixed]
    mov rdi, r14
    JSETI rdi, r12, "estimatedTotalTokens", r13
    mov rdi, r14
    JSETI rdi, r12, "outputLimit", [.limit]
    mov rdi, r14
    JSETI rdi, r12, "toolBytesBefore", [.before]
    mov rdi, r14
    JSETI rdi, r12, "toolBytesAfter", [.after]
    mov rdi, r14
    JSETI rdi, r12, "previewedResults", [.prev]
    mov rax, [cb_policy + POLICY.retention]
    cmp rax, RET_OFF
    je .r_off
    cmp rax, RET_DET
    je .r_det
    EVS r12, "retentionMode", "classifier"
    jmp .r_done
.r_off:
    EVS r12, "retentionMode", "off"
    jmp .r_done
.r_det:
    EVS r12, "retentionMode", "deterministic"
.r_done:
    mov rax, [.strat]
    cmp rax, 1
    je .s_log
    cmp rax, 2
    je .s_debug
    cmp rax, 3
    je .s_exact
    EVS r12, "taskStrategy", "general"
    jmp .s_done
.s_log:
    EVS r12, "taskStrategy", "log_aggregation"
    jmp .s_done
.s_debug:
    EVS r12, "taskStrategy", "debugging"
    jmp .s_done
.s_exact:
    EVS r12, "taskStrategy", "exact_transform"
.s_done:
    mov rdi, r14
    JSETB rdi, r12, "mandatoryOverflow", [.over]
    mov rdi, r12
    call ag_emit
.done:
    mov rax, [.limit]
    mov rdx, [.before]
    sub rdx, [.after]
    jae .out
    xor edx, edx
.out:
    LEAVE
