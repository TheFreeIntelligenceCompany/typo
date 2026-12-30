; Helpers of the provider module: nodes, surrogate marks, the tolerant parser for tool
; arguments (stream_json.rs), Pi's short hash, pricing and strict schemas.
%include "inc/typo.inc"
%include "src/provider.inc"

section .text

; pu_eq: in rdi, rsi = nodes or 0   out eax = 1 when both are strings with equal text, or
; both are absent/null
FUNC pu_eq
    ENTER 32
    mov rbx, rdi
    mov r12, rsi
    call json_str
    mov r13, rax
    mov r14, rdx
    mov rdi, r12
    call json_str
    test rax, rax
    jz .none
    test r13, r13
    jz .no
    mov rdi, r13
    mov rsi, r14
    mov rcx, rdx
    mov rdx, rax
    call str_eq
    LEAVE
.none:
    test r13, r13
    jnz .no
    mov rdi, rbx
    mov rsi, r12
    call json_eq
    LEAVE
.no:
    xor eax, eax
    LEAVE

; pu_nonempty: text of a string node that is not empty.
; in rdi = node or 0     out rax, rdx = text; 0, 0 otherwise
FUNC pu_nonempty
    sub rsp, 8
    call json_str
    add rsp, 8
    test rdx, rdx
    jnz .out
    xor eax, eax
.out:
    ret

; pu_u64: value of a non-negative number node, as Rust's as_u64.
; in rdi = node or 0     out rax = value (0 when not one), edx = 1 when it is one
FUNC pu_u64
    sub rsp, 8
    call json_i64
    add rsp, 8
    test edx, edx
    jz .zero
    test rax, rax
    js .zero
    ret
.zero:
    xor eax, eax
    xor edx, edx
    ret

; pu_setd: set a member to a copy of a text.
; in rdi = ARENA*, rsi = object, rdx, rcx = key, r8, r9 = text
FUNC pu_setd
    ENTER
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    mov r14, rcx
    mov rsi, r8
    mov rdx, r9
    call arena_dup
    mov rdi, rbx
    mov rsi, r12
    mov r8, rax
    mov r9, rdx
    mov rdx, r13
    mov rcx, r14
    call json_set_str
    LEAVE

; pu_setc: set a member to a copy of a node (null for 0).
; in rdi = ARENA*, rsi = object, rdx, rcx = key, r8 = node    out rax = the copy
FUNC pu_setc
    ENTER
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    mov r14, rcx
    mov rsi, r8
    call json_clone
    mov rdi, rbx
    mov rsi, r12
    mov rdx, r13
    mov rcx, r14
    mov r8, rax
    call json_set
    LEAVE

; pu_text: a new string node with a copy of a text.  in rdi = ARENA*, rsi, rdx = text
FUNC pu_text
    ENTER
    mov rbx, rdi
    call arena_dup
    mov rdi, rbx
    mov rsi, rax
    call json_new_str
    LEAVE

; pu_empty: json's is_empty: null, "", [] or {}.  in rdi = node or 0  out eax
FUNC pu_empty
    mov eax, 1
    test rdi, rdi
    jz .out
    movzx ecx, byte [rdi + JN.type]
    cmp ecx, JT_NULL
    je .out
    cmp ecx, JT_BOOL
    je .no
    cmp ecx, JT_NUM
    je .no
    cmp qword [rdi + JN.len], 0
    je .out
.no:
    xor eax, eax
.out:
    ret

; pu_contains: in rdi, rsi = text, rdx, rcx = what     out eax = 1 / 0
FUNC pu_contains
    sub rsp, 8
    call str_find
    add rsp, 8
    not rax
    shr rax, 63
    ret

; pu_u16len: UTF-16 length of UTF-8 text.  in rdi, rsi = text  out rax
FUNC pu_u16len
    xor eax, eax
    xor ecx, ecx
.next:
    cmp rcx, rsi
    jae .done
    movzx edx, byte [rdi + rcx]
    inc rcx
    mov r8d, edx
    and r8d, 0xc0
    cmp r8d, 0x80
    je .next
    inc rax
    cmp edx, 0xf0
    jb .next
    inc rax
    jmp .next
.done:
    ret

; pu_u16take: bytes of the longest prefix of at most rdx UTF-16 units that does not split
; a character.  in rdi, rsi = text, rdx = units   out rax = bytes
FUNC pu_u16take
    xor ecx, ecx                    ; byte position
    xor r9d, r9d                    ; units
.next:
    cmp rcx, rsi
    jae .done
    movzx eax, byte [rdi + rcx]
    mov r8d, 1
    mov r10d, 1
    cmp eax, 0xc0
    jb .have
    mov r8d, 2
    cmp eax, 0xe0
    jb .have
    mov r8d, 3
    cmp eax, 0xf0
    jb .have
    mov r8d, 4
    mov r10d, 2
.have:
    lea rax, [r9 + r10]
    cmp rax, rdx
    ja .done
    mov r9, rax
    add rcx, r8
    jmp .next
.done:
    mov rax, rcx
    cmp rax, rsi
    cmova rax, rsi
    ret

; pu_hash: Pi's shortHash (two 32-bit states over UTF-16 units, base 36).
; in rdi, rsi = text, rdx = BUF* to append to
FUNC pu_hash
    ENTER 16
    mov r12, rdi
    lea r13, [rdi + rsi]
    mov r15, rdx
    mov ebx, 0xdeadbeef
    mov r14d, 0x41c6ce57
.next:
    cmp r12, r13
    jae .mix
    mov rdi, r12
    mov rsi, r13
    call utf8_decode
    add r12, rdx
    cmp eax, 0x10000
    jb .one
    sub eax, 0x10000
    mov ecx, eax
    shr eax, 10
    add eax, 0xd800
    and ecx, 0x3ff
    add ecx, 0xdc00
    mov [L(0)], ecx
    call .unit
    mov eax, [L(0)]
.one:
    call .unit
    jmp .next
.unit:
    mov ecx, eax
    xor ecx, ebx
    imul ebx, ecx, 2654435761
    xor eax, r14d
    imul r14d, eax, 1597334677
    ret
.mix:
    ; first = mix(first, second); second = mix(second, first)
    mov eax, ebx
    shr eax, 16
    xor eax, ebx
    imul eax, eax, 2246822507
    mov ecx, r14d
    shr ecx, 13
    xor ecx, r14d
    imul ecx, ecx, 3266489909
    xor eax, ecx
    mov ebx, eax
    mov eax, r14d
    shr eax, 16
    xor eax, r14d
    imul eax, eax, 2246822507
    mov ecx, ebx
    shr ecx, 13
    xor ecx, ebx
    imul ecx, ecx, 3266489909
    xor eax, ecx
    mov r14d, eax
    mov edi, r14d
    call .base36
    mov edi, ebx
    call .base36
    LEAVE
; .base36: edi = value, appended to r15
.base36:
    sub rsp, 40
    lea rsi, [rsp + 32]
    mov eax, edi
    mov ecx, 36
.digit:
    xor edx, edx
    div ecx
    add edx, '0'
    cmp edx, '9'
    jbe .put
    add edx, 'a' - '0' - 10
.put:
    dec rsi
    mov [rsi], dl
    test eax, eax
    jnz .digit
    lea rdx, [rsp + 32]
    sub rdx, rsi
    mov rdi, r15
    call buf_append
    add rsp, 40
    ret

; ---- surrogate marks ----
; A lone surrogate is held as U+FDD0 'h'|'l' XXXX and a real U+FDD0 as U+FDD0 '0'.
; Providers get neither: pairs are joined and lone halves dropped (sanitizeSurrogates).

; clean_text: in rdi = ARENA*, rsi, rdx = text   out rax, rdx = text without marks
PRIV clean_text
    ENTER 16
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    mov rdi, rsi
    mov rsi, rdx
    lea rdx, [mark]
    mov ecx, 3
    call str_find
    test rax, rax
    js .same
    mov rdi, rbx
    lea rsi, [r13 + 1]
    call arena_alloc
    mov r14, rax                    ; output
    mov r15, rax
    mov rbx, r12
    add r13, r12                    ; end
.next:
    cmp rbx, r13
    jae .done
    mov rax, r13
    sub rax, rbx
    cmp rax, 4
    jb .byte
    cmp word [rbx], 0xb7ef
    jne .byte
    cmp byte [rbx + 2], 0x90
    jne .byte
    cmp byte [rbx + 3], '0'
    je .literal
    cmp rax, 8
    jb .byte
    mov rdi, rbx
    call mark_unit                  ; eax = unit
    cmp byte [rbx + 3], 'h'
    jne .drop
    mov r12d, eax
    mov rax, r13
    sub rax, rbx
    cmp rax, 16
    jb .drop
    cmp word [rbx + 8], 0xb7ef
    jne .drop
    cmp byte [rbx + 10], 0x90
    jne .drop
    cmp byte [rbx + 11], 'l'
    jne .drop
    lea rdi, [rbx + 8]
    call mark_unit
    sub r12d, 0xd800
    shl r12d, 10
    lea edi, [r12 + rax + 0x10000 - 0xdc00]
    mov rsi, r14
    call utf8_encode
    add r14, rax
    add rbx, 16
    jmp .next
.drop:
    add rbx, 8
    jmp .next
.literal:
    mov word [r14], 0xb7ef
    mov byte [r14 + 2], 0x90
    add r14, 3
    add rbx, 4
    jmp .next
.byte:
    mov al, [rbx]
    mov [r14], al
    inc r14
    inc rbx
    jmp .next
.done:
    mov rax, r15
    mov rdx, r14
    sub rdx, r15
    LEAVE
.same:
    mov rax, r12
    mov rdx, r13
    LEAVE

; mark_unit: in rdi = mark   out eax = its UTF-16 unit
PRIV mark_unit
    push rbx
    push r12
    push r13
    mov r12, rdi
    xor ebx, ebx
    mov r13d, 4
.next:
    movzx edi, byte [r12 + r13]
    call hex_value
    shl ebx, 4
    or ebx, eax
    inc r13d
    cmp r13d, 8
    jb .next
    mov eax, ebx
    pop r13
    pop r12
    pop rbx
    ret

; pu_sanitize: remove the marks from every string of a tree, in place.
; in rdi = ARENA*, rsi = node or 0
FUNC pu_sanitize
    ENTER
    mov rbx, rdi
    mov r12, rsi
    test rsi, rsi
    jz .out
    movzx eax, byte [rsi + JN.type]
    cmp eax, JT_STR
    je .string
    cmp eax, JT_ARR
    je .children
    cmp eax, JT_OBJ
    jne .out
.children:
    mov r13, [r12 + JN.ptr]
.child:
    test r13, r13
    jz .out
    mov rdi, rbx
    mov rsi, r13
    call pu_sanitize
    mov r13, [r13 + JN.next]
    jmp .child
.string:
    mov rdi, rbx
    mov rsi, [r12 + JN.ptr]
    mov rdx, [r12 + JN.len]
    call clean_text
    mov [r12 + JN.ptr], rax
    mov [r12 + JN.len], rdx
.out:
    LEAVE

; pu_dump: compact JSON of a node into an arena.  in rdi = ARENA*, rsi = node
; out rax, rdx = text
FUNC pu_dump
    ENTER BUF_size
    mov rbx, rdi
    mov r12, rsi
    lea rdi, [L(0)]
    mov esi, BUF_size
    call mem_zero
    lea rdi, [L(0)]
    mov rsi, r12
    call json_write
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

; ---- tool arguments (stream_json.rs) ----
; The parser state of the tolerant reader.
struc TP
    .arena  resq 1
    .input  resq 1              ; start of the trimmed input
    .rest   resq 1
    .end    resq 1
    .malformed resq 1
    .unclosed resq 1
    .str    resb BUF_size
endstruc

; tp_space: skip blanks; rbx = TP*
PRIV tp_space
    mov rax, [rbx + TP.rest]
.next:
    cmp rax, [rbx + TP.end]
    jae .out
    movzx ecx, byte [rax]
    cmp ecx, ' '
    je .skip
    cmp ecx, 10
    je .skip
    cmp ecx, 13
    je .skip
    cmp ecx, 9
    jne .out
.skip:
    inc rax
    jmp .next
.out:
    mov [rbx + TP.rest], rax
    ret

; tp_eat: in dil = byte   out eax = 1 when it was next; rbx = TP*
PRIV tp_eat
    mov rax, [rbx + TP.rest]
    cmp rax, [rbx + TP.end]
    jae .no
    cmp [rax], dil
    jne .no
    inc qword [rbx + TP.rest]
    mov eax, 1
    ret
.no:
    xor eax, eax
    ret

; hex4: in rdi = 4 bytes   out eax = value, or -1
PRIV hex4
    push rbx
    push r12
    push r13
    mov r12, rdi
    xor ebx, ebx
    xor r13d, r13d
.next:
    movzx edi, byte [r12 + r13]
    call hex_value
    test eax, eax
    js .bad
    shl ebx, 4
    or ebx, eax
    inc r13d
    cmp r13d, 4
    jb .next
    mov eax, ebx
.bad:
    pop r13
    pop r12
    pop rbx
    ret

; tp_string: rbx = TP*   out rax = string node, or 0
PRIV tp_string
    push r12
    push r13
    push r14
    push r15
    sub rsp, 8
    mov dil, '"'
    call tp_eat
    test eax, eax
    jz .none
    mov r15, [rbx + TP.rest]        ; the source after the quote
    lea rdi, [rbx + TP.str]
    mov qword [rdi + BUF.len], 0
.next:
    mov r12, [rbx + TP.rest]
    mov r13, [rbx + TP.end]
    cmp r12, r13
    jae .finish
    mov rdi, r12
    mov rsi, r13
    call utf8_decode
    add [rbx + TP.rest], rdx
    cmp eax, '"'
    je .finish
    cmp eax, '\'
    je .escape
    cmp eax, 0x20
    jb .malformed
    lea rdi, [rbx + TP.str]
    mov rsi, r12
    call buf_append                 ; rdx still holds the length
    jmp .next
.escape:
    mov r12, [rbx + TP.rest]
    cmp r12, r13
    jae .finish
    movzx eax, byte [r12]
    cmp eax, 'u'
    je .unicode
    mov ecx, eax
    cmp eax, '"'
    je .put
    cmp eax, '/'
    je .put
    cmp eax, '\'
    je .put
    mov ecx, 8
    cmp eax, 'b'
    je .put
    mov ecx, 12
    cmp eax, 'f'
    je .put
    mov ecx, 10
    cmp eax, 'n'
    je .put
    mov ecx, 13
    cmp eax, 'r'
    je .put
    mov ecx, 9
    cmp eax, 't'
    je .put
    jmp .malformed
.put:
    inc qword [rbx + TP.rest]
    lea rdi, [rbx + TP.str]
    mov esi, ecx
    call buf_byte
    jmp .next
.unicode:
    mov rax, r13
    sub rax, r12
    cmp rax, 5
    jae .full
    ; a cut-off escape ends the string when only hex digits are left
    lea r14, [r12 + 1]
.hexrest:
    cmp r14, r13
    jae .finish
    movzx edi, byte [r14]
    call hex_value
    test eax, eax
    js .malformed
    inc r14
    jmp .hexrest
.full:
    lea rdi, [r12 + 1]
    call hex4
    test eax, eax
    js .malformed
    mov r14d, eax
    add qword [rbx + TP.rest], 5
    cmp r14d, 0xd800
    jb .scalar
    cmp r14d, 0xdfff
    ja .scalar
    cmp r14d, 0xdbff
    ja .replacement
    mov r12, [rbx + TP.rest]
    mov rax, r13
    sub rax, r12
    cmp rax, 6
    jb .replacement
    cmp word [r12], '\u'
    jne .replacement
    lea rdi, [r12 + 2]
    call hex4
    cmp eax, 0xdc00
    jl .replacement
    cmp eax, 0xdfff
    jg .replacement
    add qword [rbx + TP.rest], 6
    sub r14d, 0xd800
    shl r14d, 10
    lea r14d, [r14 + rax + 0x10000 - 0xdc00]
    jmp .scalar
.replacement:
    mov r14d, 0xfffd
.scalar:
    lea rdi, [rbx + TP.str]
    mov esi, r14d
    call buf_char
    jmp .next
.malformed:
    mov qword [rbx + TP.malformed], 1
    ; an unescaped quote later means the string ended: give nothing
    mov r12, r15
    xor r13d, r13d                  ; escaped
    mov r14, -1                     ; last backslash
.scan:
    cmp r12, [rbx + TP.end]
    jae .scanned
    movzx eax, byte [r12]
    cmp eax, '"'
    jne .noquote
    test r13d, r13d
    jz .none
.noquote:
    cmp eax, '\'
    jne .plain
    mov r14, r12
    xor r13d, 1
    jmp .scan_next
.plain:
    xor r13d, r13d
.scan_next:
    inc r12
    jmp .scan
.scanned:
    mov rax, [rbx + TP.end]
    mov [rbx + TP.rest], rax
    cmp r14, -1
    je .none
    ; retry the string up to the last escape
    lea rdi, [rbx + TP.str]
    mov qword [rdi + BUF.len], 0
    mov sil, '"'
    call buf_byte
    lea rdi, [rbx + TP.str]
    mov rsi, r15
    mov rdx, r14
    sub rdx, r15
    call buf_append
    lea rdi, [rbx + TP.str]
    mov sil, '"'
    call buf_byte
    mov rdi, [rbx + TP.arena]
    mov rsi, [rbx + TP.str + BUF.ptr]
    mov rdx, [rbx + TP.str + BUF.len]
    call json_parse_copy
    test rax, rax
    js .none
    cmp byte [rax + JN.type], JT_STR
    jne .none
    jmp .out
.finish:
    mov rdi, [rbx + TP.arena]
    mov rsi, [rbx + TP.str + BUF.ptr]
    mov rdx, [rbx + TP.str + BUF.len]
    test rsi, rsi
    jnz .have
    lea rsi, [mark]
    xor edx, edx
.have:
    call pu_text
    jmp .out
.none:
    xor eax, eax
.out:
    add rsp, 8
    pop r15
    pop r14
    pop r13
    pop r12
    ret

; tp_value: rbx = TP*, edi = depth   out rax = node, or 0
PRIV tp_value
    ENTER 32
    mov r15d, edi
    cmp edi, 128
    ja .none
    call tp_space
    mov r12, [rbx + TP.rest]
    cmp r12, [rbx + TP.end]
    jae .none
    movzx eax, byte [r12]
    cmp eax, '{'
    je .container
    cmp eax, '['
    je .container
    cmp eax, '"'
    jne .literal
    call tp_string
    LEAVE
.container:
    xor r14d, r14d                  ; 1 = object
    cmp eax, '{'
    sete r14b
    inc qword [rbx + TP.rest]
    mov rdi, [rbx + TP.arena]
    test r14d, r14d
    jz .array
    call json_new_obj
    jmp .made
.array:
    call json_new_arr
.made:
    mov r13, rax
.item:
    call tp_space
    mov edi, ']'
    test r14d, r14d
    jz .closing
    mov edi, '}'
.closing:
    call tp_eat
    test eax, eax
    jnz .closed
    test r14d, r14d
    jz .element
    call tp_string
    test rax, rax
    jz .open
    cmp byte [rax + JN.type], JT_STR
    jne .open
    mov rcx, [rax + JN.ptr]
    mov [L(0)], rcx
    mov rcx, [rax + JN.len]
    mov [L(8)], rcx
    call tp_space
    mov dil, ':'
    call tp_eat
    test eax, eax
    jz .open
    lea edi, [r15 + 1]
    call tp_value
    test rax, rax
    jz .open
    mov r8, rax
    mov rdi, [rbx + TP.arena]
    mov rsi, r13
    mov rdx, [L(0)]
    mov rcx, [L(8)]
    call json_set
    jmp .comma
.element:
    lea edi, [r15 + 1]
    call tp_value
    test rax, rax
    jz .open
    mov rdi, r13
    mov rsi, rax
    call json_push
.comma:
    call tp_space
    mov dil, ','
    call tp_eat
    jmp .item
.open:
    mov qword [rbx + TP.unclosed], 1
.closed:
    mov rax, r13
    LEAVE
.literal:
    ; r14 walks the table of literals
    lea r14, [literals]
.lit:
    mov r13, [r14]                  ; text
    test r13, r13
    jz .token
    mov rdi, r12
    mov rsi, [rbx + TP.end]
    sub rsi, r12
    mov rdx, r13
    mov rcx, [r14 + 8]
    call str_starts
    test eax, eax
    jz .prefix
    mov rax, [r14 + 8]
    add [rbx + TP.rest], rax
    jmp .lit_value
.prefix:
    mov rax, [rbx + TP.end]
    sub rax, r12
    cmp rax, [r14 + 16]
    jb .lit_next
    mov rdi, r13
    mov rsi, [r14 + 8]
    mov rdx, r12
    mov rcx, rax
    call str_starts
    test eax, eax
    jz .lit_next
    mov rax, [rbx + TP.end]
    mov [rbx + TP.rest], rax
.lit_value:
    mov rdi, [rbx + TP.arena]
    mov rax, [r14 + 24]
    cmp rax, 1
    ja .number_like
    je .true
    call json_new_null
    LEAVE
.number_like:
    xor esi, esi
    cmp rax, 3
    je .false
    call json_new_null              ; non-finite numbers become null
    LEAVE
.false:
    call json_new_bool
    LEAVE
.true:
    mov esi, 1
    call json_new_bool
    LEAVE
.lit_next:
    add r14, 32
    jmp .lit
.token:
    ; a number: to the next , ] } below the top level
    mov r13, [rbx + TP.end]
    test r15d, r15d
    jz .cut
    mov rax, r12
.find:
    cmp rax, r13
    jae .cut
    movzx ecx, byte [rax]
    cmp ecx, ','
    je .found
    cmp ecx, ']'
    je .found
    cmp ecx, '}'
    je .found
    inc rax
    jmp .find
.found:
    mov r13, rax
.cut:
    mov [rbx + TP.rest], r13
    sub r13, r12
    jz .none
    mov rdi, [rbx + TP.arena]
    mov rsi, r12
    mov rdx, r13
    call json_parse_copy
    test rax, rax
    jns .done
    ; recover against the last exponent marker of the whole input
    mov rdi, [rbx + TP.input]
    mov rsi, [rbx + TP.end]
    sub rsi, rdi
    mov dl, 'e'
    call str_rfind_byte
    test rax, rax
    js .none
    add rax, [rbx + TP.input]
    cmp rax, r12
    jb .none
    mov rdi, [rbx + TP.arena]
    mov rsi, r12
    mov rdx, rax
    sub rdx, r12
    call json_parse_copy
    test rax, rax
    js .none
.done:
    LEAVE
.none:
    xor eax, eax
    LEAVE

; tp_init: in rbx = TP* (zeroed by the caller), rdi = ARENA*, rsi, rdx = input
PRIV tp_init
    push r12
    mov [rbx + TP.arena], rdi
    ; trim JavaScript whitespace and byte order marks
    mov rdi, rsi
    mov rsi, rdx
    call str_trim_js
    mov [rbx + TP.input], rax
    mov [rbx + TP.rest], rax
    add rax, rdx
    mov [rbx + TP.end], rax
    pop r12
    ret

; pu_repaired: json_parse, then once more with bad escapes and control characters in
; strings repaired.  in rdi = ARENA*, rsi, rdx = text   out rax = node or a negative code
FUNC pu_repaired
    ENTER BUF_size + 16
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    call json_parse_copy
    test rax, rax
    jns .out
    mov [L(BUF_size)], rax
    lea rdi, [L(0)]
    mov esi, BUF_size
    call mem_zero
    xor r14d, r14d                  ; position
    xor r15d, r15d                  ; in a string
    mov qword [L(BUF_size + 8)], 0  ; changed
.next:
    cmp r14, r13
    jae .done
    movzx eax, byte [r12 + r14]
    inc r14
    cmp eax, '"'
    jne .notquote
    xor r15d, 1
    jmp .put
.notquote:
    test r15d, r15d
    jz .put
    cmp eax, '\'
    je .escape
    cmp eax, 0x20
    jb .control
.put:
    lea rdi, [L(0)]
    mov esi, eax
    call buf_byte
    jmp .next
.escape:
    lea rdi, [L(0)]
    mov sil, '\'
    call buf_byte
    cmp r14, r13
    jae .double
    movzx eax, byte [r12 + r14]
    cmp eax, '"'
    je .keep
    cmp eax, '\'
    je .keep
    cmp eax, '/'
    je .keep
    cmp eax, 'b'
    je .keep
    cmp eax, 'f'
    je .keep
    cmp eax, 'n'
    je .keep
    cmp eax, 'r'
    je .keep
    cmp eax, 't'
    je .keep
    cmp eax, 'u'
    je .keep
.double:
    mov qword [L(BUF_size + 8)], 1
    lea rdi, [L(0)]
    mov sil, '\'
    call buf_byte
    jmp .next
.keep:
    inc r14
    jmp .put
.control:
    mov qword [L(BUF_size + 8)], 1
    mov [L(BUF_size + 8) + 4], eax
    lea rdi, [L(0)]
    LSTR rsi, rdx, "\u00"
    call buf_append
    lea rdi, [L(0)]
    mov eax, [L(BUF_size + 8) + 4]
    shr eax, 4
    add eax, '0'
    mov esi, eax
    call buf_byte
    lea rdi, [L(0)]
    mov eax, [L(BUF_size + 8) + 4]
    and eax, 15
    lea rcx, [hex_digits]
    mov sil, [rcx + rax]
    call buf_byte
    jmp .next
.done:
    mov rax, [L(BUF_size)]
    cmp dword [L(BUF_size + 8)], 0
    je .free
    mov rdi, rbx
    mov rsi, [L(0) + BUF.ptr]
    mov rdx, [L(0) + BUF.len]
    call json_parse_copy
.free:
    mov r12, rax
    lea rdi, [L(0)]
    call buf_free
    mov rax, r12
.out:
    LEAVE

; numbers: rewrite every number the way the Rust version holds them
; in rdi = ARENA*, rsi = node
PRIV numbers
    ENTER BUF_size + 16
    mov rbx, rdi
    mov r12, rsi
    movzx eax, byte [rsi + JN.type]
    cmp eax, JT_NUM
    je .number
    cmp eax, JT_ARR
    je .children
    cmp eax, JT_OBJ
    jne .out
.children:
    mov r13, [r12 + JN.ptr]
.child:
    test r13, r13
    jz .out
    mov rdi, rbx
    mov rsi, r13
    call numbers
    mov r13, [r13 + JN.next]
    jmp .child
.number:
    mov rdi, [r12 + JN.ptr]
    mov rsi, [r12 + JN.len]
    call num_parts
    mov r13, rax                    ; mantissa
    mov r14, rdx                    ; exponent
    mov r15d, ecx                   ; negative
    lea rdi, [L(0)]
    mov esi, BUF_size
    call mem_zero
    test r13, r13
    jz .zero
    cmp r14, -308
    jl .round
    cmp r14, 15
    jg .round
    mov rax, (1 << 53) - 1
    mov rcx, r14
.scale:
    test rcx, rcx
    jle .limit
    xor edx, edx
    mov r8d, 10
    div r8
    dec rcx
    jmp .scale
.limit:
    cmp r13, rax
    ja .round
    lea rdi, [L(0)]
    mov rsi, r13
    mov rdx, r14
    mov ecx, r15d
    call buf_num
    jmp .store
.zero:
    lea rdi, [L(0)]
    mov sil, '0'
    call buf_byte
    jmp .store
.round:
    ; JavaScript's IEEE 754 rounding of the exact decimal
    mov rdi, [r12 + JN.ptr]
    mov rsi, [r12 + JN.len]
    call str_to_f64
    lea rdi, [L(0)]
    call buf_f64_json               ; null when not finite
    cmp qword [L(0) + BUF.len], 4
    jne .store
    mov rax, [L(0) + BUF.ptr]
    cmp dword [rax], "null"
    jne .store
    mov byte [r12 + JN.type], JT_NULL
    jmp .free
.store:
    mov rdi, rbx
    lea rsi, [L(0)]
    call buf_dup
    mov [r12 + JN.ptr], rax
    mov [r12 + JN.len], rdx
.free:
    lea rdi, [L(0)]
    call buf_free
.out:
    LEAVE

; pu_partial: tool arguments as far as they can be read; {} when nothing can.
; in rdi = ARENA*, rsi, rdx = text     out rax = node
FUNC pu_partial
    ENTER TP_size
    mov r12, rdi
    mov r13, rsi
    mov r14, rdx
    call json_parse_copy
    test rax, rax
    jns .normalize
    lea rdi, [L(0)]
    mov esi, TP_size
    call mem_zero
    lea rbx, [L(0)]
    mov rdi, r12
    mov rsi, r13
    mov rdx, r14
    call tp_init
    xor edi, edi
    call tp_value
    mov r15, rax
    cmp qword [rbx + TP.malformed], 0
    je .kept
    mov rdi, r12
    mov rsi, r13
    mov rdx, r14
    call pu_repaired
    test rax, rax
    js .kept
    mov r15, rax
    lea rdi, [rbx + TP.str]
    call buf_free
    mov rax, r15
    ; the repaired document is taken as it is
    jmp .normalize
.kept:
    lea rdi, [rbx + TP.str]
    call buf_free
    mov rax, r15
    test rax, rax
    jz .empty
    cmp byte [rax + JN.type], JT_NULL
    jne .normalize
    ; NaN and the infinities are numbers that JSON cannot hold, not a null
    mov rdi, r13
    mov rsi, r14
    call str_trim_js
    cmp byte [rax], 'N'
    je .number
    cmp byte [rax], 'I'
    je .number
    cmp byte [rax], '-'
    jne .empty
.number:
    mov rax, r15
    jmp .normalize
.empty:
    mov rdi, r12
    call json_new_obj
.normalize:
    mov r15, rax
    mov rdi, r12
    mov rsi, rax
    call numbers
    mov rax, r15
    LEAVE

; pu_cut_off: do finished arguments stop early or break at an unescaped quote?
; in rdi = ARENA* for scratch, rsi, rdx = text   out eax = 1 / 0
FUNC pu_cut_off
    ENTER TP_size + 16
    mov r12, rdi
    mov r13, rsi
    mov r14, rdx
    mov rdi, rsi
    mov rsi, rdx
    call str_trim_js
    test rdx, rdx
    jz .no
    mov rdi, r12
    mov rsi, r13
    mov rdx, r14
    call pu_repaired
    test rax, rax
    jns .no
    lea rdi, [L(0)]
    mov esi, TP_size
    call mem_zero
    lea rbx, [L(0)]
    mov rdi, r12
    mov rsi, r13
    mov rdx, r14
    call tp_init
    xor edi, edi
    call tp_value
    mov r15, rax
    lea rdi, [rbx + TP.str]
    call buf_free
    test r15, r15
    jz .yes
    cmp qword [rbx + TP.unclosed], 0
    jne .yes
    mov rdi, [rbx + TP.rest]
    mov rsi, [rbx + TP.end]
    sub rsi, rdi
    mov dl, '"'
    call str_find_byte
    test rax, rax
    js .no
.yes:
    mov eax, 1
    LEAVE
.no:
    xor eax, eax
    LEAVE

; ---- prices ----

; count: in rbx = object, rdi, rsi = key   out xmm0 = number or 0.0
PRIV count
    sub rsp, 8
    mov rdx, rsi
    mov rsi, rdi
    mov rdi, rbx
    call json_get
    mov rdi, rax
    call json_f64
    add rsp, 8
    ret

%macro NUM 2                        ; object register, "key"
    mov rdi, %1
    LSTR rsi, rdx, %2
    call json_get
    mov rdi, rax
    call json_f64
%endmacro

; pu_price: price_usage: set usage.cost from the rates of the model.
; in rdi = ARENA*, rsi = usage object, rdx = cost node or 0
FUNC pu_price
    ENTER 96
    ; L(0) prompt, L(8) rates, L(16) threshold, L(24) total, L(32) long writes
    mov r12, rdi
    mov r13, rsi
    mov r14, rdx
    NUM r13, "input"
    movsd [L(0)], xmm0
    NUM r13, "cacheRead"
    addsd xmm0, [L(0)]
    movsd [L(0)], xmm0
    NUM r13, "cacheWrite"
    addsd xmm0, [L(0)]
    movsd [L(0)], xmm0
    mov [L(8)], r14
    mov rax, -1
    cvtsi2sd xmm0, rax
    movsd [L(16)], xmm0
    JGET r14, "tiers"
    mov rdi, rax
    call json_first
    mov rbx, rax
.tier:
    test rbx, rbx
    jz .rated
    JGET rbx, "inputTokensAbove"
    mov rdi, rax
    call json_f64
    test eax, eax
    jz .tier_next
    movsd xmm1, [L(0)]
    comisd xmm1, xmm0
    jbe .tier_next
    comisd xmm0, [L(16)]
    jbe .tier_next
    movsd [L(16)], xmm0
    mov [L(8)], rbx
.tier_next:
    mov rbx, [rbx + JN.next]
    jmp .tier
.rated:
    mov rdi, r12
    call json_new_obj
    mov r15, rax                    ; cost object
    pxor xmm0, xmm0
    movsd [L(24)], xmm0
    mov r14, [L(8)]                 ; rates
%macro PART 1
    NUM r14, %1
    movsd xmm1, [million]
    divsd xmm0, xmm1
    movsd [L(40)], xmm0
    NUM r13, %1
    mulsd xmm0, [L(40)]
    movsd [L(40)], xmm0
    mov rdi, r12
    mov rsi, r15
    LSTR rdx, rcx, %1
    call json_set_f64
    movsd xmm0, [L(24)]
    addsd xmm0, [L(40)]
    movsd [L(24)], xmm0
%endmacro
    PART "input"
    PART "output"
    PART "cacheRead"
    ; cacheWrite, with the hour-long part priced at twice the input rate
    NUM r13, "cacheWrite1h"
    movsd [L(32)], xmm0
    NUM r14, "cacheWrite"
    movsd [L(40)], xmm0
    NUM r13, "cacheWrite"
    subsd xmm0, [L(32)]
    mulsd xmm0, [L(40)]
    movsd [L(40)], xmm0
    NUM r14, "input"
    addsd xmm0, xmm0
    mulsd xmm0, [L(32)]
    addsd xmm0, [L(40)]
    divsd xmm0, [million]
    movsd [L(40)], xmm0
    mov rdi, r12
    mov rsi, r15
    LSTR rdx, rcx, "cacheWrite"
    call json_set_f64
    movsd xmm0, [L(24)]
    addsd xmm0, [L(40)]
    mov rdi, r12
    mov rsi, r15
    LSTR rdx, rcx, "total"
    call json_set_f64
    mov rdi, r12
    mov rsi, r13
    mov r8, r15
    LSTR rdx, rcx, "cost"
    call json_set
    LEAVE

; pu_usage_empty: in rdi = ARENA*  out rax = the usage of a reply that reported none
FUNC pu_usage_empty
    ENTER
    mov rbx, rdi
    call json_new_obj
    mov r12, rax
    mov rdi, rbx
    call json_new_obj
    mov r13, rax
    JSETI rbx, r12, "input", 0
    JSETI rbx, r12, "output", 0
    JSETI rbx, r12, "cacheRead", 0
    JSETI rbx, r12, "cacheWrite", 0
    JSETI rbx, r12, "totalTokens", 0
    JSETI rbx, r13, "input", 0
    JSETI rbx, r13, "output", 0
    JSETI rbx, r13, "cacheRead", 0
    JSETI rbx, r13, "cacheWrite", 0
    JSETI rbx, r13, "total", 0
    JSETN rbx, r12, "cost", r13
    mov rax, r12
    LEAVE

; get_u: in rbx = object, rsi, rdx = key    out rax = as_u64 or 0, edx = present
PRIV get_u
    sub rsp, 8
    mov rdi, rbx
    call json_get
    mov rdi, rax
    call pu_u64
    add rsp, 8
    ret
%macro GETU 2
    mov rbx, %1
    LSTR rsi, rdx, %2
    call get_u
%endmacro

; pu_usage_chat: normalized_usage of a Chat Completions usage object.
; in rdi = ARENA*, rsi = usage node, rdx = model node    out rax = Pi usage
FUNC pu_usage_chat
    ENTER 96
    ; L(0) prompt, L(8) cached, L(16) written, L(24) input, L(32) output
    mov r12, rdi
    mov r13, rsi
    mov r14, rdx
    GETU r13, "prompt_tokens"
    mov [L(0)], rax
    JGET r13, "prompt_tokens_details"
    mov r15, rax
    GETU r15, "cached_tokens"
    test edx, edx
    jnz .cached
    GETU r13, "prompt_cache_hit_tokens"
    test edx, edx
    jnz .cached
    GETU r13, "cached_tokens"
.cached:
    mov [L(8)], rax
    GETU r15, "cache_write_tokens"
    mov [L(16)], rax
    mov rax, [L(0)]
    xor ecx, ecx
    sub rax, [L(8)]
    cmovb rax, rcx
    sub rax, [L(16)]
    cmovb rax, rcx
    mov [L(24)], rax
    GETU r13, "completion_tokens"
    mov [L(32)], rax
    mov rdi, r12
    call json_new_obj
    mov r15, rax
    JSETI r12, r15, "input", [L(24)]
    JSETI r12, r15, "output", [L(32)]
    JSETI r12, r15, "cacheRead", [L(8)]
    JSETI r12, r15, "cacheWrite", [L(16)]
    JGET r13, "completion_tokens_details"
    mov rbx, rax
    GETU rbx, "reasoning_tokens"
    mov [L(40)], rax
    JSETI r12, r15, "reasoning", [L(40)]
    mov rax, [L(24)]
    mov rcx, -1
    add rax, [L(32)]
    cmovc rax, rcx
    add rax, [L(8)]
    cmovc rax, rcx
    add rax, [L(16)]
    cmovc rax, rcx
    mov [L(40)], rax
    JSETI r12, r15, "totalTokens", [L(40)]
    JGET r14, "cost"
    mov rdx, rax
    mov rdi, r12
    mov rsi, r15
    call pu_price
    ; OpenRouter says what it charged
    JGET r14, "provider"
    PEQ rax, "openrouter"
    jz .done
    JGET r13, "is_byok"
    mov rdi, rax
    xor esi, esi
    call json_bool
    test eax, eax
    jnz .done
    JGET r13, "cost"
    mov rdi, rax
    call json_f64
    test eax, eax
    jz .done
    pxor xmm1, xmm1
    comisd xmm0, xmm1
    jb .done
    movsd [L(48)], xmm0             ; charged
    mulsd xmm0, xmm1                ; infinite gives NaN
    comisd xmm0, xmm1
    jp .done
    JGET r15, "cost"
    mov rbx, rax
    NUM rbx, "total"
    movsd [L(56)], xmm0             ; listed
%macro SHARE 1
    NUM rbx, %1
    mulsd xmm0, [L(48)]
    movsd xmm1, [L(56)]
    pxor xmm2, xmm2
    comisd xmm1, xmm2
    jbe %%none
    divsd xmm0, xmm1
    jmp %%set
%%none:
    pxor xmm0, xmm0
%%set:
    mov rdi, r12
    mov rsi, rbx
    LSTR rdx, rcx, %1
    call json_set_f64
%endmacro
    SHARE "input"
    SHARE "output"
    SHARE "cacheRead"
    SHARE "cacheWrite"
    movsd xmm0, [L(48)]
    mov rdi, r12
    mov rsi, rbx
    LSTR rdx, rcx, "total"
    call json_set_f64
.done:
    mov rax, r15
    LEAVE

; ---- strict schemas (tools/strict_schema.rs) ----

; has: in rdi = node, rsi, rdx = key   out eax = 1 when the object has it
PRIV has
    sub rsp, 8
    call json_get
    add rsp, 8
    test rax, rax
    setnz al
    movzx eax, al
    ret
%macro HAS 2
    mov rdi, %1
    LSTR rsi, rdx, %2
    call has
    test eax, eax
%endmacro

; type_is: does schema.type name the kind, as a string or in a list?
; in rdi = schema, rsi, rdx = kind   out eax
PRIV type_is
    ENTER
    mov r12, rsi
    mov r13, rdx
    JGET rdi, "type"
    mov rbx, rax
    mov rdi, rax
    mov rsi, r12
    mov rdx, r13
    call json_is
    test eax, eax
    jnz .out
    mov rdi, rbx
    call json_type
    cmp eax, JT_ARR
    jne .no
    mov rbx, [rbx + JN.ptr]
.next:
    test rbx, rbx
    jz .no
    mov rdi, rbx
    mov rsi, r12
    mov rdx, r13
    call json_is
    test eax, eax
    jnz .out
    mov rbx, [rbx + JN.next]
    jmp .next
.no:
    xor eax, eax
.out:
    LEAVE

; allows_null: in rdi = schema   out eax
PRIV allows_null
    ENTER
    mov rbx, rdi
    LSTR rsi, rdx, "null"
    call type_is
    test eax, eax
    jnz .out
    JGET rbx, "const"
    test rax, rax
    jz .enum
    cmp byte [rax + JN.type], JT_NULL
    je .yes
.enum:
    JGET rbx, "enum"
    mov rdi, rax
    call json_first
.value:
    test rax, rax
    jz .anyof
    cmp byte [rax + JN.type], JT_NULL
    je .yes
    mov rax, [rax + JN.next]
    jmp .value
.anyof:
    JGET rbx, "anyOf"
    mov rdi, rax
    call json_first
    mov r12, rax
.variant:
    test r12, r12
    jz .no
    mov rdi, r12
    call allows_null
    test eax, eax
    jnz .out
    mov r12, [r12 + JN.next]
    jmp .variant
.yes:
    mov eax, 1
    jmp .out
.no:
    xor eax, eax
.out:
    LEAVE

; refused: Anthropic's strict subset. in rbx = member node   out eax = 1 when unsupported
PRIV refused
    ENTER
    mov r12, [rbx + JN.key]
    mov r13, [rbx + JN.klen]
    lea r14, [bad_numeric]
    call .listed
    test eax, eax
    jnz .yes
    mov rdi, r12
    mov rsi, r13
    LSTR rdx, rcx, "minItems"
    call str_eq
    test eax, eax
    jz .format
    mov rdi, rbx
    call json_f64
    test eax, eax
    jz .yes
    pxor xmm1, xmm1
    ucomisd xmm0, xmm1
    je .no
    ucomisd xmm0, [one]
    je .no
    jmp .yes
.format:
    mov rdi, r12
    mov rsi, r13
    LSTR rdx, rcx, "format"
    call str_eq
    test eax, eax
    jz .no
    mov rdi, rbx
    call json_str
    test rax, rax
    jz .yes
    mov r12, rax
    mov r13, rdx
    lea r14, [good_formats]
    call .listed
    test eax, eax
    jnz .no
.yes:
    mov eax, 1
    LEAVE
.no:
    xor eax, eax
    LEAVE
; .listed: is r12, r13 in the NUL-separated list at r14?
.listed:
    sub rsp, 8
.entry:
    cmp byte [r14], 0
    je .absent
    mov rdi, r14
    call str_len
    mov r15, rax
    mov rdi, r14
    mov rsi, rax
    mov rdx, r12
    mov rcx, r13
    call str_eq
    test eax, eax
    jnz .present
    lea r14, [r14 + r15 + 1]
    jmp .entry
.present:
    add rsp, 8
    ret
.absent:
    xor eax, eax
    add rsp, 8
    ret

; strict: make one schema strict, in place.
; in rdi = ARENA*, rsi = schema, edx = 1 to apply Anthropic's keyword rules
; out eax = 0, or 1 when the schema cannot be strict
PRIV make_strict
    ENTER 32
    mov r12, rdi
    mov r13, rsi
    mov r14d, edx
    mov rdi, rsi
    call json_type
    cmp eax, JT_OBJ
    jne .fail
    lea r15, [bad_keywords]
.keyword:
    cmp byte [r15], 0
    je .keywords_done
    mov rdi, r15
    call str_len
    mov rbx, rax
    mov rdi, r13
    mov rsi, r15
    mov rdx, rax
    call json_get
    test rax, rax
    jnz .fail
    lea r15, [r15 + rbx + 1]
    jmp .keyword
.keywords_done:
    test r14d, r14d
    jz .anyof
    mov rbx, [r13 + JN.ptr]
.member:
    test rbx, rbx
    jz .anyof
    call refused
    test eax, eax
    jnz .fail
    mov rbx, [rbx + JN.next]
    jmp .member
.anyof:
    JGET r13, "anyOf"
    test rax, rax
    jz .items
    cmp byte [rax + JN.type], JT_ARR
    jne .fail
    cmp qword [rax + JN.len], 0
    je .fail
    mov rbx, [rax + JN.ptr]
.variant:
    test rbx, rbx
    jz .items
    mov rdi, rbx
    LSTR rsi, rdx, "object"
    call type_is
    test eax, eax
    jnz .fail
    mov rdi, rbx
    LSTR rsi, rdx, "array"
    call type_is
    test eax, eax
    jnz .fail
    HAS rbx, "properties"
    jnz .fail
    HAS rbx, "items"
    jnz .fail
    mov rdi, r12
    mov rsi, rbx
    mov edx, r14d
    call make_strict
    test eax, eax
    jnz .fail
    mov rbx, [rbx + JN.next]
    jmp .variant
.items:
    JGET r13, "items"
    test rax, rax
    jz .object
    cmp byte [rax + JN.type], JT_ARR
    je .fail
    mov rdi, r12
    mov rsi, rax
    mov edx, r14d
    call make_strict
    test eax, eax
    jnz .fail
.object:
    JGET r13, "type"
    PEQ rax, "object"
    jnz .is_object
    HAS r13, "properties"
    jnz .fail
    jmp .ok
.is_object:
    JGET r13, "additionalProperties"
    test rax, rax
    jz .props
    cmp byte [rax + JN.type], JT_BOOL
    jne .fail
    cmp byte [rax + JN.flag], 0
    jne .fail
.props:
    JGET r13, "properties"
    mov [L(0)], rax
    test rax, rax
    jz .required
    cmp byte [rax + JN.type], JT_OBJ
    jne .fail
.required:
    JGET r13, "required"
    mov [L(8)], rax
    test rax, rax
    jz .names
    cmp byte [rax + JN.type], JT_ARR
    jne .fail
    mov rbx, [rax + JN.ptr]
.req:
    test rbx, rbx
    jz .names
    cmp byte [rbx + JN.type], JT_STR
    jne .fail
    mov rdi, [L(0)]
    mov rsi, [rbx + JN.ptr]
    mov rdx, [rbx + JN.len]
    call json_get
    test rax, rax
    jz .fail
    mov rbx, [rbx + JN.next]
    jmp .req
.names:
    mov rdi, r12
    call json_new_arr
    mov [L(16)], rax
    mov rax, [L(0)]
    test rax, rax
    jz .set
    mov rbx, [rax + JN.ptr]
.property:
    test rbx, rbx
    jz .set
    mov rdi, r12
    mov rsi, rbx
    mov edx, r14d
    call make_strict
    test eax, eax
    jnz .fail
    ; optional properties accept null
    mov rdi, [L(8)]
    call json_first
    mov r15, rax
.is_required:
    test r15, r15
    jz .optional
    mov rdi, r15
    mov rsi, [rbx + JN.key]
    mov rdx, [rbx + JN.klen]
    call json_is
    test eax, eax
    jnz .named
    mov r15, [r15 + JN.next]
    jmp .is_required
.optional:
    mov rdi, rbx
    call allows_null
    test eax, eax
    jnz .named
    mov rdi, r12
    mov rsi, rbx
    call json_clone
    mov r15, rax
    mov rdi, r12
    call json_new_arr
    mov [L(24)], rax
    mov rdi, rax
    mov rsi, r15
    call json_push
    mov rdi, r12
    call json_new_obj
    mov r15, rax
    JSETL r12, r15, "type", "null"
    mov rdi, [L(24)]
    mov rsi, r15
    call json_push
    mov rdi, r12
    call json_new_obj
    mov r15, rax
    JSETN r12, r15, "anyOf", [L(24)]
    mov rdi, r12
    mov rsi, [L(0)]
    mov rdx, [rbx + JN.key]
    mov rcx, [rbx + JN.klen]
    mov r8, r15
    call json_set
    mov rbx, rax                    ; the replacement keeps the key and the place
.named:
    mov rdi, r12
    mov rsi, [rbx + JN.key]
    mov rdx, [rbx + JN.klen]
    call pu_text
    mov rdi, [L(16)]
    mov rsi, rax
    call json_push
    mov rbx, [rbx + JN.next]
    jmp .property
.set:
    JSETN r12, r13, "required", [L(16)]
    JSETB r12, r13, "additionalProperties", 0
.ok:
    xor eax, eax
    LEAVE
.fail:
    mov eax, 1
    LEAVE

; pu_strict: the parameters of a tool under constrained sampling (tool_parameters).
; in rdi = ARENA*, rsi = tool {name, description, parameters, constrainedSampling},
;    edx = 1 when the API takes strict tools, ecx = 1 for Anthropic's keyword rules
; out rax = parameters (a copy), edx = 1 strict; rax = -E_MSG when required but impossible
FUNC pu_strict
    ENTER 32
    mov r12, rdi
    mov r13, rsi
    mov [L(0)], rdx
    mov [L(8)], rcx
    JGET r13, "parameters"
    mov r14, rax
    mov rdi, r12
    mov rsi, rax
    call json_clone
    mov rbx, rax
    JGET r13, "constrainedSampling"
    mov r15, rax
    JGET r15, "type"
    PEQ rax, "json_schema"
    jz .plain
    JSTR r13, "name"
    mov [L(16)], rax
    mov [L(24)], rdx
    cmp qword [L(0)], 0
    jne .try
    JGET r15, "strict"
    PEQ rax, "require"
    jz .plain
    ERRF 'Tool "%s" requires JSON-schema constrained sampling, but strict tools are unsupported.', qword [L(16)], qword [L(24)]
    LEAVE
.try:
    JGET r14, "type"
    PEQ rax, "object"
    jz .impossible
    mov rdi, r12
    mov rsi, r14
    call json_clone
    mov r14, rax
    mov rdi, r12
    mov rsi, rax
    mov rdx, [L(8)]
    call make_strict
    test eax, eax
    jnz .impossible
    mov rax, r14
    mov edx, 1
    LEAVE
.impossible:
    JGET r15, "strict"
    PEQ rax, "require"
    jz .plain
    ERRF 'Tool "%s" requires JSON-schema constrained sampling, but the schema cannot be strict.', qword [L(16)], qword [L(24)]
    LEAVE
.plain:
    mov rax, rbx
    xor edx, edx
    LEAVE

section .rodata
mark: db 0xef, 0xb7, 0x90
align 8
one: dq 1.0
million: dq 1000000.0
%macro LIT 3                    ; text, shortest prefix, kind: 0 null 1 true 3 false 2 number
    [section .rodata.lit]
%%s: db %1
%%e:
    __SECT__
    dq %%s, %%e - %%s, %2, %3
%endmacro
align 8
literals:
    LIT "null", 1, 0
    LIT "true", 1, 1
    LIT "false", 1, 3
    LIT "Infinity", 1, 2
    LIT "-Infinity", 2, 2
    LIT "NaN", 1, 2
    dq 0
bad_numeric: db "minimum",0,"maximum",0,"exclusiveMinimum",0,"exclusiveMaximum",0,"multipleOf",0,"maxItems",0,"uniqueItems",0,"minContains",0,"maxContains",0,"minProperties",0,"maxProperties",0,0
good_formats: db "date-time",0,"time",0,"date",0,"duration",0,"email",0,"hostname",0,"uri",0,"ipv4",0,"ipv6",0,"uuid",0,0
bad_keywords: db "$ref",0,"$defs",0,"definitions",0,"allOf",0,"oneOf",0,"patternProperties",0,"dependentSchemas",0,"dependencies",0,"unevaluatedProperties",0,"propertyNames",0,"contains",0,"prefixItems",0,"not",0,"if",0,"then",0,"else",0,0
