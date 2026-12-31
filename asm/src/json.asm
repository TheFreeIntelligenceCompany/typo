; JSON: parser to a node tree, accessors, builders and writer.
;
; - Keys keep their order. A repeated key keeps its first place and takes the last value.
; - Number text is kept exactly as it was read. (The Rust version rewrites 1e3 as 1000.)
; - Unpaired \uD800-\uDFFF escapes survive a round trip: they are held as U+FDD0, 'h' or
;   'l' and four hex digits, and a real U+FDD0 as U+FDD0 '0', like the Rust version.
; - Nodes are linked into their parent, so a node can have only one parent. Use json_clone
;   to put the same value in two places.
; - Text without escapes points into the source: keep the source as long as the tree, or
;   use json_parse_copy.
; - Every function that reads a node accepts 0 and treats it as "absent", so lookups chain.
%include "inc/typo.inc"
HOT

TAB_FROM equ 16                     ; objects with this many members get a hash table

struc TAB
    .mask   resq 1                  ; slots - 1
    .slots  resq 0
endstruc

section .bss
alignb 16
json_err_pos:  resq 1               ; byte offset of the error
json_err_line: resq 1               ; from 1
json_err_col:  resq 1               ; from 1, in characters
json_err_char: resq 1               ; code point, for -E_JSON_CHAR
json_err_buf:  resb BUF_size

section .text

; key_hash: in rdi, rsi = key  out eax = hash   keeps rdi, rsi, rdx, r8-r11
PRIV key_hash
    push rdi
    push rsi
    mov eax, esi
.eight:
    cmp rsi, 8
    jb .rest
    crc32 rax, qword [rdi]
    add rdi, 8
    sub rsi, 8
    jmp .eight
.rest:
    test rsi, rsi
    jz .out
    crc32 eax, byte [rdi]
    inc rdi
    dec rsi
    jmp .rest
.out:
    pop rsi
    pop rdi
    ret

; find_member: in rdi = object node, rsi, rdx = key, ecx = its hash
; out rax = member or 0     clobbers caller-saved registers
PRIV find_member
    push rbx
    push r12
    push r13
    push r14
    push r15
    mov r12, rsi
    mov r13, rdx
    mov r14d, ecx
    mov r15, [rdi + JN.tab]
    test r15, r15
    jnz .table
    mov rbx, [rdi + JN.ptr]
.list:
    test rbx, rbx
    jz .none
    cmp [rbx + JN.hash], r14d
    jne .next
    mov rdi, [rbx + JN.key]
    mov rsi, [rbx + JN.klen]
    mov rdx, r12
    mov rcx, r13
    call str_eq
    test eax, eax
    jnz .hit
.next:
    mov rbx, [rbx + JN.next]
    jmp .list
.table:
    and r14, [r15 + TAB.mask]
.slot:
    mov rbx, [r15 + TAB.slots + r14 * 8]
    test rbx, rbx
    jz .none
    mov rdi, [rbx + JN.key]
    mov rsi, [rbx + JN.klen]
    mov rdx, r12
    mov rcx, r13
    call str_eq
    test eax, eax
    jnz .hit
    inc r14
    and r14, [r15 + TAB.mask]
    jmp .slot
.none:
    xor ebx, ebx
.hit:
    mov rax, rbx
    pop r15
    pop r14
    pop r13
    pop r12
    pop rbx
    ret

; index_member: put a member that was just appended into the hash table, building or
; growing the table when it is time.  in rdi = ARENA*, rsi = object, rdx = member
PRIV index_member
    mov rcx, [rsi + JN.len]
    mov rax, [rsi + JN.tab]
    test rax, rax
    jz .small
    lea r8, [rcx + rcx]
    cmp r8, [rax + TAB.mask]
    ja .build                       ; keep it at most half full
.insert:                            ; rax = table, rdx = member
    mov ecx, [rdx + JN.hash]
    and rcx, [rax + TAB.mask]
.probe:
    cmp qword [rax + TAB.slots + rcx * 8], 0
    je .put
    inc rcx
    and rcx, [rax + TAB.mask]
    jmp .probe
.put:
    mov [rax + TAB.slots + rcx * 8], rdx
    ret
.small:
    cmp rcx, TAB_FROM
    jb .out
.build:
    push rbx
    push r12
    push r13
    mov rbx, rsi
    mov r12d, 64
.size:
    lea rax, [rcx * 4]
    cmp r12, rax
    jae .sized
    add r12, r12
    jmp .size
.sized:
    lea rsi, [r12 * 8 + TAB.slots]
    call arena_zalloc
    lea rcx, [r12 - 1]
    mov [rax + TAB.mask], rcx
    mov [rbx + JN.tab], rax
    mov rdx, [rbx + JN.ptr]
.member:
    test rdx, rdx
    jz .built
    call .insert
    mov rdx, [rdx + JN.next]
    jmp .member
.built:
    pop r13
    pop r12
    pop rbx
.out:
    ret

; ---------------------------------------------------------------------------
; Parser
; ---------------------------------------------------------------------------

; json_parse: parse one JSON text; whitespace may surround it, nothing else.
; in  rdi = ARENA* for the nodes, rsi, rdx = text
; out rax = root node; or -E_JSON_CHAR, -E_JSON_EOF, -E_JSON_DEPTH, -E_UTF8, and then
;     err_text gives the same words as the Rust version and json_err_* the place
FUNC json_parse
    ENTER 32 + JSON_MAX_DEPTH * 8
    ; rbx = reading position, r12 = end, r13 = depth, r14 = node being filled, r15 = arena
    %define .start L(0)
    %define .spare L(8)
    %define .stack L(32)
    mov r15, rdi
    mov rbx, rsi
    lea r12, [rsi + rdx]
    mov [.start], rsi
    mov rdi, rsi
    mov rsi, rdx
    call utf8_check
    lea rcx, [rbx + rax]
    cmp rcx, r12
    jne .bad_utf8
    xor r13d, r13d
    mov rdi, r15
    mov esi, JN_size
    call arena_zalloc
    mov r14, rax
    mov [.spare], rax               ; the root
.value:                             ; parse a value into r14
    call .byte
.value_byte:                        ; al = its first byte, already read
    cmp al, '"'
    je .string
    cmp al, '{'
    je .object
    cmp al, '['
    je .array
    cmp al, '-'
    je .number
    lea ecx, [rax - '0']
    cmp cl, 10
    jb .number
    cmp al, 't'
    je .true
    cmp al, 'f'
    je .false
    cmp al, 'n'
    je .null
    jmp .unexpected

.true:
    mov ecx, 'rue'
    mov byte [r14 + JN.flag], 1
    mov edx, 3
    jmp .boolean
.false:
    mov ecx, 'alse'
    mov byte [r14 + JN.flag], 0
    mov edx, 4
.boolean:
    mov byte [r14 + JN.type], JT_BOOL
    jmp .word
.null:
    mov ecx, 'ull'
    mov edx, 3
.word:
    cmp rbx, r12
    jae .eof
    mov al, [rbx]
    inc rbx
    cmp al, cl
    jne .unexpected
    shr ecx, 8
    dec edx
    jnz .word
    jmp .done

.number:                            ; rbx is behind the first byte
    lea r8, [rbx - 1]
    cmp al, '-'
    jne .int
    cmp rbx, r12
    jae .eof
    mov al, [rbx]
    inc rbx
    lea ecx, [rax - '0']
    cmp cl, 10
    jae .unexpected
.int:
    cmp al, '0'
    je .int_done
.int_digit:
    cmp rbx, r12
    jae .number_done
    mov al, [rbx]
    lea ecx, [rax - '0']
    cmp cl, 10
    jae .int_done
    inc rbx
    jmp .int_digit
.int_done:
    cmp rbx, r12
    jae .number_done
    mov al, [rbx]
    cmp al, '.'
    jne .maybe_exp
    inc rbx
    cmp rbx, r12
    jae .eof
    mov al, [rbx]
    inc rbx
    lea ecx, [rax - '0']
    cmp cl, 10
    jae .unexpected
.frac:
    cmp rbx, r12
    jae .number_done
    mov al, [rbx]
    lea ecx, [rax - '0']
    cmp cl, 10
    jae .maybe_exp
    inc rbx
    jmp .frac
.maybe_exp:
    or al, 32
    cmp al, 'e'
    jne .number_done
    inc rbx
    cmp rbx, r12
    jae .eof
    mov al, [rbx]
    inc rbx
    cmp al, '-'
    je .exp_sign
    cmp al, '+'
    jne .exp_first
.exp_sign:
    cmp rbx, r12
    jae .eof
    mov al, [rbx]
    inc rbx
.exp_first:
    lea ecx, [rax - '0']
    cmp cl, 10
    jae .unexpected
.exp_digit:
    cmp rbx, r12
    jae .number_done
    mov al, [rbx]
    lea ecx, [rax - '0']
    cmp cl, 10
    jae .number_done
    inc rbx
    jmp .exp_digit
.number_done:
    mov byte [r14 + JN.type], JT_NUM
    mov [r14 + JN.ptr], r8
    mov rax, rbx
    sub rax, r8
    mov [r14 + JN.len], rax
    jmp .done

.string:
    call .text
    mov byte [r14 + JN.type], JT_STR
    mov [r14 + JN.ptr], rax
    mov [r14 + JN.len], rdx
    jmp .done

.array:
    call .byte
    mov byte [r14 + JN.type], JT_ARR
    cmp al, ']'
    je .done
    call .push
    movzx r8d, al
    push r8
    push r8
    call .child
    pop rax
    pop rax
    jmp .value_byte

.object:
    call .byte
    mov byte [r14 + JN.type], JT_OBJ
    cmp al, '}'
    je .done
    cmp r13, JSON_MAX_DEPTH         ; checked before the key, as there
    jae .depth
    cmp al, '"'
    jne .unexpected
    call .push
.member:                            ; the opening quote of a key has been read
    call .text
    push rdx
    push rax
    mov rdi, rax
    mov rsi, rdx
    call key_hash
    mov rcx, [.stack + r13 * 8 - 8] ; the object
    mov r14, rcx
    push rax
    sub rsp, 8
    mov rdi, rcx
    mov rsi, [rsp + 16]
    mov rdx, [rsp + 24]
    mov ecx, eax
    call find_member
    test rax, rax
    jnz .again
    mov rdi, r15
    mov esi, JN_size
    call arena_zalloc
    mov rdx, rax
    add rsp, 8
    pop rcx
    mov [rdx + JN.hash], ecx
    pop rcx
    mov [rdx + JN.key], rcx
    pop rcx
    mov [rdx + JN.klen], rcx
    mov rdi, r15
    mov rsi, r14
    mov r14, rdx
    call link_child
    mov rdi, r15
    mov rsi, [.stack + r13 * 8 - 8]
    mov rdx, r14
    call index_member
    jmp .colon
.again:                             ; the key was there: replace its value in place
    add rsp, 32
    mov r14, rax
    xor ecx, ecx
    mov [r14 + JN.type], cx
    mov [r14 + JN.ptr], rcx
    mov [r14 + JN.len], rcx
    mov [r14 + JN.tail], rcx
    mov [r14 + JN.tab], rcx
.colon:
    call .byte
    cmp al, ':'
    jne .unexpected
    jmp .value

.done:                              ; r14 is complete: go on with its container
    test r13, r13
    jz .end
    call .byte
    mov rcx, [.stack + r13 * 8 - 8]
    cmp byte [rcx + JN.type], JT_OBJ
    je .in_object
    cmp al, ','
    je .element
    cmp al, ']'
    je .pop
    jmp .unexpected
.element:
    call .child
    jmp .value
.in_object:
    cmp al, ','
    jne .close
    call .byte
    cmp al, '"'
    jne .unexpected
    jmp .member
.close:
    cmp al, '}'
    jne .unexpected
.pop:
    mov r14, rcx
    dec r13
    jmp .done
.end:                               ; only whitespace may follow
    cmp rbx, r12
    jae .finish
    mov al, [rbx]
    inc rbx
    cmp al, ' '
    je .end
    cmp al, 10
    je .end
    cmp al, 13
    je .end
    cmp al, 9
    je .end
    jmp .unexpected
.finish:
    mov rax, [.spare]
    LEAVE

; helpers of json_parse: they share its registers and leave through its error exits,
; which restore the stack from rbp
.push:                              ; open the container r14
    cmp r13, JSON_MAX_DEPTH
    jae .depth
    mov [.stack + r13 * 8], r14
    inc r13
    ret
.child:                             ; new element of the innermost array, into r14
    mov rdi, r15
    mov esi, JN_size
    call arena_zalloc
    mov r14, rax
    mov rsi, [.stack + r13 * 8 - 8]
    mov rdx, rax
    jmp link_child
.byte:                              ; next byte that is not whitespace, into al
    cmp rbx, r12
    jae .eof
    movzx eax, byte [rbx]
    inc rbx
    cmp al, ' '
    ja .byte_out
    je .byte
    cmp al, 10
    je .byte
    cmp al, 13
    je .byte
    cmp al, 9
    je .byte
.byte_out:
    ret
.text:                              ; text behind an opening quote, into rax, rdx
    mov r8, rbx
    mov rdi, rbx
    mov rsi, r12
    call scan_plain
    mov rbx, rax
    cmp rbx, r12
    jae .eof
    mov cl, [rbx]
    inc rbx
    cmp cl, '\'
    je .escaped
    cmp cl, '"'
    jne .unexpected                 ; a control character
    mov rax, r8
    lea rdx, [rbx - 1]
    sub rdx, r8
    ret
.escaped:
    ; find the closing quote first: the text without escapes is never longer than
    ; 7/6 of the source (\ud800 becomes 8 bytes), so twice the source is enough
    push r14
    push r8
    lea rcx, [rbx - 1]              ; at the backslash, which may escape a quote
.closing:
    cmp rcx, r12
    jae .measured
    mov al, [rcx]
    inc rcx
    cmp al, '"'
    je .measured
    cmp al, '\'
    jne .closing
    inc rcx
    jmp .closing
.measured:
    cmp rcx, r12
    cmova rcx, r12
    sub rcx, r8
    mov rdi, r15
    lea rsi, [rcx + rcx + 16]
    sub rsp, 8
    call arena_alloc
    add rsp, 8
    mov r14, rax                    ; writing position
    pop r8
    push rax
    sub rsp, 8
    ; copy what came before the first backslash
    mov rsi, r8
    lea rdx, [rbx - 1]
    sub rdx, r8
    mov rdi, r14
    add r14, rdx
    call mem_copy
.escape:                            ; rbx is behind a backslash
    cmp rbx, r12
    jae .eof
    movzx eax, byte [rbx]
    inc rbx
    cmp al, 'u'
    je .unicode
    cmp al, '"'
    je .literal
    cmp al, '\'
    je .literal
    cmp al, '/'
    je .literal
    mov ecx, 10
    cmp al, 'n'
    je .control
    mov ecx, 9
    cmp al, 't'
    je .control
    mov ecx, 13
    cmp al, 'r'
    je .control
    mov ecx, 8
    cmp al, 'b'
    je .control
    mov ecx, 12
    cmp al, 'f'
    jne .unexpected
.control:
    mov eax, ecx
.literal:
    mov [r14], al
    inc r14
.run:                               ; plain bytes up to the next special one
    mov rdi, rbx
    mov rsi, r12
    call scan_plain
    mov rsi, rbx
    mov rdx, rax
    sub rdx, rbx
    mov rbx, rax
    mov rdi, r14
    add r14, rdx
    call mem_copy
    cmp rbx, r12
    jae .eof
    mov cl, [rbx]
    inc rbx
    cmp cl, '\'
    je .escape
    cmp cl, '"'
    jne .unexpected
    add rsp, 8
    pop rax
    mov rdx, r14
    sub rdx, rax
    pop r14
    ret
.unicode:
    call .hex4
    mov edi, eax
    and eax, 0xf800
    cmp eax, 0xd800
    je .surrogate
.scalar:
    push rdi
    sub rsp, 8
    mov rsi, r14
    call utf8_encode
    add r14, rax
    add rsp, 8
    pop rdi
    cmp edi, 0xfdd0
    jne .run
    mov byte [r14], '0'
    inc r14
    jmp .run
.surrogate:
    mov r9d, edi
    cmp edi, 0xdc00
    jae .lone
    lea rcx, [rbx + 2]
    cmp rcx, r12
    ja .lone
    cmp word [rbx], '\u'
    jne .lone
    push rbx
    add rbx, 2
    call .hex4                      ; malformed digits are an error here too
    pop rcx
    lea edx, [rax - 0xdc00]
    cmp edx, 0x400
    jae .unread
    sub r9d, 0xd800
    shl r9d, 10
    lea edi, [r9 + rdx + 0x10000]
    jmp .scalar
.unread:
    mov rbx, rcx
.lone:                              ; U+FDD0, 'h' or 'l', four hex digits
    mov word [r14], 0xb7ef
    mov byte [r14 + 2], 0x90
    mov eax, 'h'
    mov ecx, 'l'
    cmp r9d, 0xdc00
    cmovae eax, ecx
    mov [r14 + 3], al
    lea r8, [hex_digits]
    mov ecx, 4
.marker:
    rol r9w, 4
    mov eax, r9d
    and eax, 15
    mov al, [r8 + rax]
    mov [r14 + 4], al
    inc r14
    dec ecx
    jnz .marker
    add r14, 4
    jmp .run
.hex4:                              ; four hex digits into eax; keeps r9
    xor r11d, r11d
    mov r10d, 4
.hex_digit:
    cmp rbx, r12
    jae .eof
    movzx edi, byte [rbx]
    inc rbx
    call hex_value
    test eax, eax
    js .unexpected
    shl r11d, 4
    or r11d, eax
    dec r10d
    jnz .hex_digit
    mov eax, r11d
    ret

.eof:
    mov rax, -E_JSON_EOF
    jmp .fail
.depth:
    mov rax, -E_JSON_DEPTH
    jmp .fail
.bad_utf8:
    mov rbx, rcx
    mov rax, -E_UTF8
.fail:
    sub rbx, [.start]
    mov [json_err_pos], rbx
    LEAVE
.unexpected:                        ; the byte before rbx
    lea rdi, [rbx - 1]
    mov rsi, r12
    call utf8_decode
    mov [json_err_char], rax
    mov rdi, [.start]
    lea rsi, [rbx - 1]
    sub rsi, rdi
    mov [json_err_pos], rsi
    call err_place
    mov rax, -E_JSON_CHAR
    LEAVE

; scan_plain: first byte that ends plain string text: a quote, a backslash or a control.
; in  rdi = position, rsi = end     out rax = position of it, or the end
; keeps r8-r11
PRIV scan_plain
    movdqa xmm3, [plain_quote]
    movdqa xmm4, [plain_slash]
    movdqa xmm5, [plain_space]
    mov rax, rdi
.block:
    lea rcx, [rax + 16]
    cmp rcx, rsi
    ja .tail
    movdqu xmm0, [rax]
    movdqa xmm1, xmm0
    movdqa xmm2, xmm0
    pcmpeqb xmm1, xmm3
    pcmpeqb xmm2, xmm4
    por xmm1, xmm2
    pminub xmm0, xmm5               ; byte <= 0x1f stays below 0x20
    pcmpeqb xmm0, xmm5              ; ff where byte >= 0x20
    pmovmskb edx, xmm0
    xor edx, 0xffff
    pmovmskb ecx, xmm1
    or ecx, edx
    jnz .hit
    add rax, 16
    jmp .block
.hit:
    bsf ecx, ecx
    add rax, rcx
    ret
.tail:
    cmp rax, rsi
    jae .out
    mov cl, [rax]
    cmp cl, ' '
    jb .out
    cmp cl, '"'
    je .out
    cmp cl, '\'
    je .out
    inc rax
    jmp .tail
.out:
    ret

; err_place: line and column of an offset, counted as the Rust version counts them: a
; position right behind a line break belongs to the line that ended.
; in  rdi, rsi = the text before the error
PRIV err_place
    push rbx
    push r12
    sub rsp, 8
    test rsi, rsi
    jz .count
    cmp byte [rdi + rsi - 1], 10
    jne .count
    dec rsi
    jz .count
    cmp byte [rdi + rsi - 1], 13
    jne .count
    dec rsi
.count:
    mov rbx, rdi                    ; start of the last line
    lea r12, [rdi + rsi]
    mov eax, 1
.scan:
    cmp rdi, r12
    jae .line
    cmp byte [rdi], 10
    jne .next
    inc rax
    lea rbx, [rdi + 1]
.next:
    inc rdi
    jmp .scan
.line:
    mov [json_err_line], rax
    mov rdi, rbx
    mov rsi, r12
    sub rsi, rbx
    call utf8_count
    inc rax
    mov [json_err_col], rax
    add rsp, 8
    pop r12
    pop rbx
    ret

; json_err_text: words for the last parse error (err_text calls this).
; in  rdi = -E_JSON_CHAR, -E_JSON_EOF or -E_JSON_DEPTH      out rax, rdx = text
FUNC json_err_text
    cmp rdi, -E_JSON_EOF
    je .eof
    cmp rdi, -E_JSON_DEPTH
    je .depth
    push rbx
    lea rdi, [json_err_buf]
    call buf_reset
    lea rbx, [json_err_buf]
    BFMT rbx, "Unexpected character: "
    mov rdi, rbx
    mov esi, [json_err_char]
    call buf_char
    BFMT rbx, " at (%u:%u)", qword [json_err_line], qword [json_err_col]
    mov rax, [rbx + BUF.ptr]
    mov rdx, [rbx + BUF.len]
    pop rbx
    ret
.eof:
    LSTR rax, rdx, "Unexpected end of JSON"
    ret
.depth:
    LSTR rax, rdx, "Exceeded depth limit"
    ret

; json_parse_copy: json_parse on a copy of the text, so that the source can go away.
; in  rdi = ARENA*, rsi, rdx = text     out as json_parse
FUNC json_parse_copy
    push rbx
    mov rbx, rdi
    call arena_dup
    mov rdi, rbx
    mov rsi, rax
    pop rbx
    jmp json_parse

; json_parse_file: read and parse a file; a leading byte order mark is skipped.
; in  rdi = ARENA*, rsi, rdx = path     out rax = root, -errno or as json_parse
FUNC json_parse_file
    push rbx
    mov rbx, rdi
    xor ecx, ecx
    call file_read
    JERR .out
    cmp rdx, 3
    jb .parse
    mov ecx, [rax]
    and ecx, 0xffffff
    cmp ecx, 0xbfbbef
    jne .parse
    add rax, 3
    sub rdx, 3
.parse:
    mov rdi, rbx
    mov rsi, rax
    pop rbx
    jmp json_parse
.out:
    pop rbx
    ret

; ---------------------------------------------------------------------------
; Reading
; ---------------------------------------------------------------------------

; json_get: member of an object by name.
; in  rdi = node or 0, rsi, rdx = key       out rax = member, or 0
FUNC json_get
    test rdi, rdi
    jz .none
    cmp byte [rdi + JN.type], JT_OBJ
    jne .none
    mov r8, rdi
    mov rdi, rsi
    mov rsi, rdx
    call key_hash
    mov rsi, rdi
    mov rdi, r8
    mov ecx, eax
    jmp find_member
.none:
    xor eax, eax
    ret

; json_path: follow a dotted path of member names, "usage.cost.total".
; in  rdi = node or 0, rsi, rdx = path      out rax = node, or 0
FUNC json_path
    push rbx
    push r12
    push r13
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
.part:
    test rbx, rbx
    jz .out
    mov rdi, r12
    mov rsi, r13
    mov edx, '.'
    call str_find_byte
    test rax, rax
    js .last
    mov rdi, rbx
    mov rsi, r12
    mov rdx, rax
    lea r12, [r12 + rax + 1]
    sub r13, rax
    dec r13
    call json_get
    mov rbx, rax
    jmp .part
.last:
    mov rdi, rbx
    mov rsi, r12
    mov rdx, r13
    call json_get
    mov rbx, rax
.out:
    mov rax, rbx
    pop r13
    pop r12
    pop rbx
    ret

; json_at: element of an array (or member of an object) by position, from 0. This walks
; the list: to visit all of them, follow JN.next instead.
; in  rdi = node or 0, rsi = index          out rax = node, or 0
FUNC json_at
    xor eax, eax
    test rdi, rdi
    jz .out
    cmp byte [rdi + JN.type], JT_ARR
    jb .out
    cmp rsi, [rdi + JN.len]
    jae .out
    mov rax, [rdi + JN.ptr]
.next:
    test rsi, rsi
    jz .out
    mov rax, [rax + JN.next]
    dec rsi
    jmp .next
.out:
    ret

; json_len: number of elements or members.  in rdi = node or 0  out rax; 0 for scalars
FUNC json_len
    xor eax, eax
    test rdi, rdi
    jz .out
    cmp byte [rdi + JN.type], JT_ARR
    jb .out
    mov rax, [rdi + JN.len]
.out:
    ret

; json_first: first child to iterate from; go on with [node + JN.next].
; in  rdi = node or 0       out rax = node, or 0 for empty containers and scalars
FUNC json_first
    xor eax, eax
    test rdi, rdi
    jz .out
    cmp byte [rdi + JN.type], JT_ARR
    jb .out
    mov rax, [rdi + JN.ptr]
.out:
    ret

; json_type: JT_* of a node; JT_NULL for 0.  in rdi = node or 0  out eax
FUNC json_type
    xor eax, eax
    test rdi, rdi
    jz .out
    movzx eax, byte [rdi + JN.type]
.out:
    ret

; json_str: text of a string node.
; in  rdi = node or 0       out rax, rdx = text; 0, 0 when it is not a string
; An empty string gives a non-zero pointer and length 0.
FUNC json_str
    xor eax, eax
    xor edx, edx
    test rdi, rdi
    jz .out
    cmp byte [rdi + JN.type], JT_STR
    jne .out
    mov rax, [rdi + JN.ptr]
    mov rdx, [rdi + JN.len]
.out:
    ret

; json_get_str: text of a member.
; in  rdi = object or 0, rsi, rdx = key     out rax, rdx = text; 0, 0 when absent
FUNC json_get_str
    sub rsp, 8
    call json_get
    add rsp, 8
    mov rdi, rax
    jmp json_str

; json_is: is this node a string with exactly this text?
; in  rdi = node or 0, rsi, rdx = text      out eax = 1 / 0
FUNC json_is
    test rdi, rdi
    jz .no
    cmp byte [rdi + JN.type], JT_STR
    jne .no
    mov rcx, rdx
    mov rdx, rsi
    mov rsi, [rdi + JN.len]
    mov rdi, [rdi + JN.ptr]
    jmp str_eq
.no:
    xor eax, eax
    ret

; json_bool: value of a boolean node.
; in  rdi = node or 0, esi = what to give when it is not a boolean      out eax
FUNC json_bool
    mov eax, esi
    test rdi, rdi
    jz .out
    cmp byte [rdi + JN.type], JT_BOOL
    jne .out
    movzx eax, byte [rdi + JN.flag]
.out:
    ret

; json_i64: value of a whole number.
; in  rdi = node or 0       out rax = value, edx = 1
;     edx = 0 when it is not a number, has decimals (even 1.0) or does not fit
FUNC json_i64
    test rdi, rdi
    jz .no
    cmp byte [rdi + JN.type], JT_NUM
    jne .no
    mov rsi, [rdi + JN.len]
    mov rdi, [rdi + JN.ptr]
    sub rsp, 8
    call num_parts
    add rsp, 8
    test rdx, rdx
    jnz .no
    test ecx, ecx
    jz .positive
    mov rdx, 0x8000000000000000
    cmp rax, rdx
    ja .no
    neg rax
    mov edx, 1
    ret
.positive:
    test rax, rax
    js .no
    mov edx, 1
    ret
.no:
    xor eax, eax
    xor edx, edx
    ret

; json_f64: value of a number node.
; in  rdi = node or 0       out xmm0 = value, eax = 1; 0.0 and eax = 0 when not a number
FUNC json_f64
    test rdi, rdi
    jz .no
    cmp byte [rdi + JN.type], JT_NUM
    jne .no
    mov rsi, [rdi + JN.len]
    mov rdi, [rdi + JN.ptr]
    sub rsp, 8
    call num_parts
    mov rdi, rax
    mov rsi, rdx
    mov edx, ecx
    call num_f64
    add rsp, 8
    mov eax, 1
    ret
.no:
    xorpd xmm0, xmm0
    xor eax, eax
    ret

; json_eq: do two trees hold the same value? Members may be in another order; numbers are
; compared by value.  in rdi, rsi = nodes or 0  out eax = 1 / 0
FUNC json_eq
    ENTER 16
    mov rbx, rdi
    mov r12, rsi
    cmp rbx, r12
    je .yes
    call json_type
    mov r13d, eax
    mov rdi, r12
    call json_type
    cmp eax, r13d
    jne .no
    cmp eax, JT_NULL
    je .yes
    cmp eax, JT_BOOL
    je .flag
    cmp eax, JT_NUM
    je .number
    mov rax, [rbx + JN.len]
    cmp rax, [r12 + JN.len]
    jne .no
    cmp r13d, JT_STR
    je .string
    mov r14, [rbx + JN.ptr]
    mov r15, [r12 + JN.ptr]
.child:
    test r14, r14
    jz .yes
    cmp r13d, JT_ARR
    je .pair
    mov rdi, r12
    mov rsi, [r14 + JN.key]
    mov rdx, [r14 + JN.klen]
    call json_get
    mov r15, rax
    test rax, rax
    jz .no
.pair:
    mov rdi, r14
    mov rsi, r15
    call json_eq
    test eax, eax
    jz .no
    mov r14, [r14 + JN.next]
    mov r15, [r15 + JN.next]
    jmp .child
.flag:
    mov al, [rbx + JN.flag]
    cmp al, [r12 + JN.flag]
    je .yes
    jmp .no
.string:
    mov rdi, [rbx + JN.ptr]
    mov rsi, rax
    mov rdx, [r12 + JN.ptr]
    mov rcx, rax
    call str_eq
    LEAVE
.number:
    mov rdi, rbx
    call json_f64
    movsd [L(0)], xmm0
    mov rdi, r12
    call json_f64
    ucomisd xmm0, [L(0)]
    jne .no
.yes:
    mov eax, 1
    LEAVE
.no:
    xor eax, eax
    LEAVE

; ---------------------------------------------------------------------------
; Building. All of these take the ARENA* first and return the new node in rax. Text is
; referred to, not copied, unless the name ends in _copy.
; ---------------------------------------------------------------------------

; json_new_null / json_new_arr / json_new_obj: in rdi = ARENA*  out rax = node
FUNC json_new_null
    mov esi, JN_size
    jmp arena_zalloc
FUNC json_new_arr
    mov esi, JN_size
    sub rsp, 8
    call arena_zalloc
    add rsp, 8
    mov byte [rax + JN.type], JT_ARR
    ret
FUNC json_new_obj
    mov esi, JN_size
    sub rsp, 8
    call arena_zalloc
    add rsp, 8
    mov byte [rax + JN.type], JT_OBJ
    ret

; json_new_bool: in rdi = ARENA*, esi = 0 / 1   out rax = node
FUNC json_new_bool
    push rsi
    mov esi, JN_size
    call arena_zalloc
    pop rsi
    mov byte [rax + JN.type], JT_BOOL
    test esi, esi
    setnz [rax + JN.flag]
    ret

; json_new_str: in rdi = ARENA*, rsi, rdx = valid UTF-8     out rax = node
FUNC json_new_str
    push rsi
    push rdx
    mov esi, JN_size
    sub rsp, 8
    call arena_zalloc
    add rsp, 8
    pop rdx
    pop rsi
    mov byte [rax + JN.type], JT_STR
    lea rcx, [empty_text]
    test rsi, rsi
    cmovz rsi, rcx                  ; a string node never has a zero pointer
    mov [rax + JN.ptr], rsi
    mov [rax + JN.len], rdx
    ret

; json_new_str_copy: json_new_str with its own copy of the text
FUNC json_new_str_copy
    push rbx
    mov rbx, rdi
    call arena_dup
    mov rdi, rbx
    mov rsi, rax
    pop rbx
    jmp json_new_str

; json_new_num: number from its text, which must follow the JSON grammar.
; in  rdi = ARENA*, rsi, rdx = text         out rax = node
FUNC json_new_num
    sub rsp, 8
    call json_new_str
    add rsp, 8
    mov byte [rax + JN.type], JT_NUM
    ret

; json_new_i64: in rdi = ARENA*, rsi = value    out rax = node
FUNC json_new_i64
    push rbx
    push r12
    sub rsp, BUF_size + 40
    mov rbx, rdi
    mov r12, rsi
    lea rdi, [rsp + BUF_size]
    mov rcx, rsi
    neg rcx
    cmovns rsi, rcx                 ; magnitude (2^63 stays itself, read as unsigned)
    call u64_text
    test r12, r12
    jns .copy
    dec rax                         ; at most 19 digits, so there is room in front
    mov byte [rax], '-'
    inc rdx
.copy:
    mov rdi, rbx
    mov rsi, rax
    call arena_dup
    mov rdi, rbx
    mov rsi, rax
    call json_new_num
    add rsp, BUF_size + 40
    pop r12
    pop rbx
    ret

; json_new_f64: in rdi = ARENA*, xmm0 = value   out rax = node; null for NaN and infinity
FUNC json_new_f64
    push rbx
    push r12
    sub rsp, 88                     ; BUF and 48 bytes for it to write into
    mov rbx, rdi
    movq rax, xmm0
    shr rax, 52
    and eax, 0x7ff
    cmp eax, 0x7ff
    je .null
    lea rax, [rsp + 32]
    mov [rsp + BUF.ptr], rax
    mov qword [rsp + BUF.len], 0
    mov qword [rsp + BUF.cap], 48   ; the longest number text is 27 bytes
    mov rdi, rsp
    call buf_f64_json
    mov rdi, rbx
    mov rsi, rsp
    call buf_dup
    mov rdi, rbx
    mov rsi, rax
    call json_new_num
    jmp .out
.null:
    call json_new_null
.out:
    add rsp, 88
    pop r12
    pop rbx
    ret

; link_child: append a node to a container without looking at its key.
; in  rsi = container, rdx = node
PRIV link_child
    mov qword [rdx + JN.next], 0
    mov rax, [rsi + JN.tail]
    test rax, rax
    jz .first
    mov [rax + JN.next], rdx
    jmp .set
.first:
    mov [rsi + JN.ptr], rdx
.set:
    mov [rsi + JN.tail], rdx
    inc qword [rsi + JN.len]
    ret

; json_push: append a node to an array.
; in  rdi = array, rsi = node (not linked anywhere)     out rax = the node
FUNC json_push
    mov rdx, rsi
    mov rsi, rdi
    xor eax, eax
    mov [rdx + JN.key], rax
    mov [rdx + JN.klen], rax
    sub rsp, 8
    call link_child
    add rsp, 8
    mov rax, rdx
    ret

; json_set: put a member into an object. A key that is there keeps its place.
; in  rdi = ARENA*, rsi = object, rdx, rcx = key (not copied), r8 = node (not linked)
; out rax = the node
FUNC json_set
    push rbx
    push r12
    push r13
    push r14
    sub rsp, 8
    mov r12, rdi
    mov r13, rsi
    mov rbx, r8
    mov [rbx + JN.key], rdx
    mov [rbx + JN.klen], rcx
    mov rdi, rdx
    mov rsi, rcx
    call key_hash
    mov [rbx + JN.hash], eax
    mov rdi, r13
    mov rsi, [rbx + JN.key]
    mov rdx, [rbx + JN.klen]
    mov ecx, eax
    call find_member
    test rax, rax
    jnz .replace
    mov rsi, r13
    mov rdx, rbx
    call link_child
    mov rdi, r12
    mov rsi, r13
    mov rdx, rbx
    call index_member
    jmp .out
.replace:
    mov r14, rax                    ; the old member
    cmp rax, rbx
    je .out
    mov rax, [r14 + JN.next]
    mov [rbx + JN.next], rax
    cmp [r13 + JN.tail], r14
    jne .head
    mov [r13 + JN.tail], rbx
.head:
    lea rcx, [r13 + JN.ptr]         ; the link that leads to the old member
.find:
    mov rax, [rcx]
    cmp rax, r14
    je .relink
    lea rcx, [rax + JN.next]
    jmp .find
.relink:
    mov [rcx], rbx
    mov rax, [r13 + JN.tab]
    test rax, rax
    jz .out
    mov ecx, [r14 + JN.hash]
.probe:
    and rcx, [rax + TAB.mask]
    cmp [rax + TAB.slots + rcx * 8], r14
    je .slot
    inc rcx
    jmp .probe
.slot:
    mov [rax + TAB.slots + rcx * 8], rbx
.out:
    mov rax, rbx
    add rsp, 8
    pop r14
    pop r13
    pop r12
    pop rbx
    ret

; json_set_str / _i64 / _bool: make a node and put it into an object.
; in  rdi = ARENA*, rsi = object, rdx, rcx = key, r8 = value (r8, r9 = text, not copied)
; out rax = the node
FUNC json_set_str
    push rdi
    push rsi
    push rdx
    push rcx
    sub rsp, 8
    mov rsi, r8
    mov rdx, r9
    call json_new_str
    jmp set_new
FUNC json_set_i64
    push rdi
    push rsi
    push rdx
    push rcx
    sub rsp, 8
    mov rsi, r8
    call json_new_i64
    jmp set_new
FUNC json_set_bool
    push rdi
    push rsi
    push rdx
    push rcx
    sub rsp, 8
    mov rsi, r8
    call json_new_bool
set_new:
    mov r8, rax
    add rsp, 8
    pop rcx
    pop rdx
    pop rsi
    pop rdi
    jmp json_set

; json_set_f64: in rdi = ARENA*, rsi = object, rdx, rcx = key, xmm0 = value
; out rax = the node
FUNC json_set_f64
    push rdi
    push rsi
    push rdx
    push rcx
    sub rsp, 8
    call json_new_f64
    jmp set_new

; json_remove: take a member out of an object.
; in  rdi = object or 0, rsi, rdx = key     out rax = the removed node, or 0
FUNC json_remove
    push rbx
    mov rbx, rdi
    call json_get
    test rax, rax
    jz .out
    lea rcx, [rbx + JN.ptr]
    xor r8d, r8d                    ; the member before it
.find:
    mov rdx, [rcx]
    cmp rdx, rax
    je .unlink
    mov r8, rdx
    lea rcx, [rdx + JN.next]
    jmp .find
.unlink:
    mov rdx, [rax + JN.next]
    mov [rcx], rdx
    cmp [rbx + JN.tail], rax
    jne .count
    mov [rbx + JN.tail], r8
.count:
    dec qword [rbx + JN.len]
    mov qword [rbx + JN.tab], 0     ; lookups walk the list until the next json_set
    mov qword [rax + JN.next], 0
.out:
    pop rbx
    ret

; json_clone: deep copy, texts included, that needs neither the old arena nor source.
; in  rdi = ARENA*, rsi = node or 0         out rax = node (null for 0)
FUNC json_clone
    ENTER
    mov r12, rdi
    mov rbx, rsi
    mov esi, JN_size
    call arena_zalloc
    mov r13, rax
    test rbx, rbx
    jz .out
    movzx eax, word [rbx + JN.type]
    mov [r13 + JN.type], ax
    cmp al, JT_ARR
    jae .children
    cmp al, JT_NUM
    jb .out
    mov rdi, r12
    mov rsi, [rbx + JN.ptr]
    mov rdx, [rbx + JN.len]
    call arena_dup
    mov [r13 + JN.ptr], rax
    mov [r13 + JN.len], rdx
    jmp .out
.children:
    mov rbx, [rbx + JN.ptr]
.child:
    test rbx, rbx
    jz .out
    mov rdi, r12
    mov rsi, rbx
    call json_clone
    mov r14, rax
    mov rsi, r13
    mov rdx, rax
    call link_child
    cmp byte [r13 + JN.type], JT_OBJ
    jne .next
    mov rdi, r12
    mov rsi, [rbx + JN.key]
    mov rdx, [rbx + JN.klen]
    call arena_dup
    mov [r14 + JN.key], rax
    mov [r14 + JN.klen], rdx
    mov eax, [rbx + JN.hash]
    mov [r14 + JN.hash], eax
    mov rdi, r12
    mov rsi, r13
    mov rdx, r14
    call index_member
.next:
    mov rbx, [rbx + JN.next]
    jmp .child
.out:
    mov rax, r13
    LEAVE

; ---------------------------------------------------------------------------
; Writer
; ---------------------------------------------------------------------------

; json_write: append a tree as compact JSON, however deep it is nested.
; in  rdi = BUF*, rsi = node or 0 (null)      out rax = 0
FUNC json_write
    mov rdx, -1
    jmp write_root

; json_write_pretty: the same with one item per line.
; in  rdi = BUF*, rsi = node or 0, edx = spaces per level       out as json_write
FUNC json_write_pretty
PRIV write_root
    ENTER BUF_size + 8
    mov r12, rdi                    ; buffer
    mov r13, rdx                    ; spaces per level, -1 compact
    mov rbx, rsi
    xor r14d, r14d                  ; depth
    xor r15d, r15d                  ; type of the container that is open
    mov [L(BUF.ptr)], r15           ; the nodes of the open containers
    mov [L(BUF.len)], r15
    mov [L(BUF.cap)], r15
.node:
    xor eax, eax
    test rbx, rbx
    jz .null
    mov al, [rbx + JN.type]
    cmp al, JT_ARR
    jae .container
    cmp al, JT_NUM
    ja .string
    je .number
    test al, al
    jz .null
    LSTR rsi, rdx, "true"
    cmp byte [rbx + JN.flag], 0
    jne .raw
    LSTR rsi, rdx, "false"
    jmp .raw
.null:
    LSTR rsi, rdx, "null"
    jmp .raw
.number:                            ; a short whole number stands as it is
    mov rsi, [rbx + JN.ptr]
    mov rdx, [rbx + JN.len]
    cmp rdx, 19
    ja .decimal
    mov ecx, 1                      ; behind a sign
.digit:
    cmp rcx, rdx
    jae .raw
    mov al, [rsi + rcx]
    inc ecx
    sub al, '0'
    cmp al, 10
    jb .digit
.decimal:                           ; the others are laid out as the Rust version does
    mov rdi, rsi
    mov rsi, rdx
    call num_parts
    mov rdi, r12
    mov rsi, rax
    call buf_num
    jmp .after
.raw:
    mov rdi, r12
    call buf_append
    jmp .after
.string:
    mov rdi, r12
    mov rsi, [rbx + JN.ptr]
    mov rdx, [rbx + JN.len]
    call json_write_str
    jmp .after
.container:
    mov esi, '['
    cmp al, JT_ARR
    je .open
    mov esi, '{'
.open:
    push rax
    push rax
    mov rdi, r12
    call buf_byte
    pop rax
    pop rax
    cmp qword [rbx + JN.ptr], 0
    je .close                       ; al = its type
    mov r15d, eax
    push rbx
    push rbx
    lea rdi, [L(0)]
    mov rsi, rsp
    mov edx, 8
    call buf_append
    pop rbx
    pop rbx
    inc r14
    mov rbx, [rbx + JN.ptr]
.child:
    call write_line
    cmp r15d, JT_OBJ
    jne .node
    mov rdi, r12
    mov rsi, [rbx + JN.key]
    mov rdx, [rbx + JN.klen]
    call json_write_str
    mov rdi, r12
    mov esi, ':'
    call buf_byte
    test r13, r13
    js .node
    mov rdi, r12
    mov esi, ' '
    call buf_byte
    jmp .node
.close:
    mov esi, ']'
    cmp al, JT_ARR
    je .closed
    mov esi, '}'
.closed:
    mov rdi, r12
    call buf_byte
.after:                             ; rbx is written: its neighbour, or the end of its container
    test r14, r14
    jz .done
    mov rbx, [rbx + JN.next]
    test rbx, rbx
    jz .last
    mov rdi, r12
    mov esi, ','
    call buf_byte
    jmp .child
.last:
    dec r14
    call write_line
    mov rax, [L(BUF.ptr)]
    mov rbx, [rax + r14 * 8]
    lea rcx, [r14 * 8]
    mov [L(BUF.len)], rcx
    movzx r15d, byte [rbx + JN.type]
    mov eax, r15d
    test r14, r14
    jz .close
    mov rcx, [L(BUF.ptr)]
    mov rcx, [rcx + r14 * 8 - 8]
    movzx r15d, byte [rcx + JN.type]
    jmp .close
.done:
    lea rdi, [L(0)]
    call buf_free
    xor eax, eax
    LEAVE

; write_line: line break and indentation of the pretty form, nothing in the compact form
PRIV write_line
    test r13, r13
    js .out
    sub rsp, 8
    mov rdi, r12
    mov esi, 10
    call buf_byte
    mov rdi, r12
    mov esi, ' '
    mov rdx, r13
    imul rdx, r14
    call buf_fill
    add rsp, 8
.out:
    ret

; json_write_str: append text as a JSON string literal with its quotes. Write streamed
; text with this instead of building nodes.
; in  rdi = BUF*, rsi, rdx = valid UTF-8 (with surrogate marks, see the top of the file)
FUNC json_write_str
    ENTER
    mov rbx, rdi
    mov r12, rsi
    lea r13, [rsi + rdx]            ; end
    lea rsi, [rdx + 2]
    call buf_reserve                ; so that most texts grow the buffer once
    mov rdi, rbx
    mov esi, '"'
    call buf_byte
.run:
    mov r14, r12                    ; start of the run
.more:
    mov rdi, r12
    mov rsi, r13
    call scan_marked
    mov r12, rax
    mov rdi, rbx
    mov rsi, r14
    mov rdx, r12
    sub rdx, r14
    call buf_append
    cmp r12, r13
    jae .done
    movzx eax, byte [r12]
    cmp al, 0xef
    je .mark
    inc r12
    mov edx, '\"'
    cmp al, '"'
    je .two
    mov edx, '\\'
    cmp al, '\'
    je .two
    mov edx, '\n'
    cmp al, 10
    je .two
    mov edx, '\r'
    cmp al, 13
    je .two
    mov edx, '\t'
    cmp al, 9
    je .two
    mov edx, '\b'
    cmp al, 8
    je .two
    mov edx, '\f'
    cmp al, 12
    je .two
    BFMT rbx, "\u%04x", rax
    jmp .run
.two:
    push rdx
    mov rsi, rsp
    mov edx, 2
    sub rsp, 8
    mov rdi, rbx
    call buf_append
    add rsp, 16
    jmp .run
.mark:                              ; U+FDD0 at r12
    mov rcx, r13
    sub rcx, r12
    cmp rcx, 4
    jb .plain
    mov al, [r12 + 3]
    cmp al, '0'
    je .real
    cmp al, 'h'
    je .unit
    cmp al, 'l'
    jne .plain
.unit:
    cmp rcx, 8
    jb .plain
    xor r15d, r15d
    lea r14, [r12 + 4]
    mov ecx, 4
.digit:
    movzx edi, byte [r14]
    inc r14
    call hex_value
    test eax, eax
    js .plain
    shl r15d, 4
    or r15d, eax
    dec ecx
    jnz .digit
    add r12, 8
    BFMT rbx, "\u%04x", r15
    jmp .run
.real:
    add r12, 4
    BFMT rbx, "\ufdd0"
    jmp .run
.plain:                             ; not a mark: the character itself
    mov r14, r12
    add r12, 3
    jmp .more
.done:
    mov rdi, rbx
    mov esi, '"'
    call buf_byte
    LEAVE

; scan_marked: scan_plain that also stops at U+FDD0 (EF B7 90).
; in  rdi = position, rsi = end     out rax = position, or the end
PRIV scan_marked
    push rbx
    push r12
    sub rsp, 8
    mov r12, rsi
    mov rbx, rdi
    call scan_plain
    mov rcx, rax
    sub rcx, rbx                    ; plain bytes, which may contain marks
    mov rdi, rbx
    mov rsi, rcx
    mov rbx, rax
    LSTR rdx, rcx, 0xef, 0xb7, 0x90
    mov r12, rdi
    call str_find
    test rax, rax
    js .none
    add rax, r12
    jmp .out
.none:
    mov rax, rbx
.out:
    add rsp, 8
    pop r12
    pop rbx
    ret

section .rodata
align 16
plain_quote: times 16 db '"'
plain_slash: times 16 db '\'
plain_space: times 16 db ' '
empty_text:  db 0
