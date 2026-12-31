; Text: comparing, searching, trimming, numbers, UTF-8, hex and paths.
; Text is always pointer + length; nothing here needs a NUL unless it says so.
%include "inc/typo.inc"
HOT

section .text

; str_len: length of NUL-terminated text.  in rdi = pointer  out rax = length
FUNC str_len
    xor eax, eax
.loop:
    cmp byte [rdi + rax], 0
    je .out
    inc rax
    jmp .loop
.out:
    ret

; str_eq: compare two texts.
; in  rdi, rsi = first; rdx, rcx = second       out eax = 1 equal, 0 not
FUNC str_eq
    cmp rsi, rcx
    jne .no
    mov rcx, rsi
    mov rsi, rdx
    ; rdi, rsi = pointers, rcx = length
.block:
    cmp rcx, 16
    jb .tail
    movdqu xmm0, [rdi]
    movdqu xmm1, [rsi]
    pcmpeqb xmm0, xmm1
    pmovmskb eax, xmm0
    cmp eax, 0xffff
    jne .no
    add rdi, 16
    add rsi, 16
    sub rcx, 16
    jmp .block
.tail:
    test rcx, rcx
    jz .yes
    mov al, [rdi]
    cmp al, [rsi]
    jne .no
    inc rdi
    inc rsi
    dec rcx
    jmp .tail
.yes:
    mov eax, 1
    ret
.no:
    xor eax, eax
    ret

; str_eq_ci: compare ignoring ASCII case.
; in  rdi, rsi = first; rdx, rcx = second       out eax = 1 equal, 0 not
FUNC str_eq_ci
    cmp rsi, rcx
    jne .no
.loop:
    test rsi, rsi
    jz .yes
    movzx eax, byte [rdi]
    movzx ecx, byte [rdx]
    lea r8d, [rax - 'A']
    lea r9d, [rax + 32]
    cmp r8d, 26
    cmovb eax, r9d
    lea r8d, [rcx - 'A']
    lea r9d, [rcx + 32]
    cmp r8d, 26
    cmovb ecx, r9d
    cmp eax, ecx
    jne .no
    inc rdi
    inc rdx
    dec rsi
    jmp .loop
.yes:
    mov eax, 1
    ret
.no:
    xor eax, eax
    ret

; str_cmp: order two texts by their bytes (the order of Rust's `str`).
; in  rdi, rsi = first; rdx, rcx = second
; out eax = negative, 0 or positive
FUNC str_cmp
    mov r8, rsi
    cmp r8, rcx
    cmova r8, rcx                   ; shorter length
    xor r9d, r9d
.loop:
    cmp r9, r8
    jae .length
    movzx eax, byte [rdi + r9]
    movzx r10d, byte [rdx + r9]
    inc r9
    sub eax, r10d
    jz .loop
    ret
.length:
    xor eax, eax
    cmp rsi, rcx
    seta al
    sbb eax, 0                      ; 1 longer, -1 shorter, 0 same
    ret

; str_starts: does the text begin with a prefix?
; in  rdi, rsi = text; rdx, rcx = prefix        out eax = 1 / 0
FUNC str_starts
    cmp rsi, rcx
    jb .no
    mov rsi, rcx
    jmp str_eq
.no:
    xor eax, eax
    ret

; str_ends: does the text end with a suffix?
; in  rdi, rsi = text; rdx, rcx = suffix        out eax = 1 / 0
FUNC str_ends
    cmp rsi, rcx
    jb .no
    add rdi, rsi
    sub rdi, rcx
    mov rsi, rcx
    jmp str_eq
.no:
    xor eax, eax
    ret

; str_find_byte: first position of a byte (SSE2).
; in  rdi, rsi = text; dl = byte                out rax = index, or -1
FUNC str_find_byte
    movzx edx, dl
    movd xmm1, edx
    punpcklbw xmm1, xmm1
    pshuflw xmm1, xmm1, 0
    punpcklqdq xmm1, xmm1
    xor eax, eax
.block:
    lea rcx, [rax + 16]
    cmp rcx, rsi
    ja .tail
    movdqu xmm0, [rdi + rax]
    pcmpeqb xmm0, xmm1
    pmovmskb r8d, xmm0
    test r8d, r8d
    jnz .hit
    mov rax, rcx
    jmp .block
.hit:
    bsf r8d, r8d
    add rax, r8
    ret
.tail:
    cmp rax, rsi
    jae .none
    cmp [rdi + rax], dl
    je .out
    inc rax
    jmp .tail
.none:
    mov rax, -1
.out:
    ret

; str_rfind_byte: last position of a byte.
; in  rdi, rsi = text; dl = byte                out rax = index, or -1
FUNC str_rfind_byte
    mov rax, rsi
.loop:
    dec rax
    js .out
    cmp [rdi + rax], dl
    jne .loop
.out:
    ret

; str_find: first position of one text inside another (SSE2 on the first and last byte).
; in  rdi, rsi = text; rdx, rcx = what to find  out rax = index, or -1; empty is found at 0
FUNC str_find
    xor eax, eax
    test rcx, rcx
    jz .ret
    cmp rcx, rsi
    ja .none_early
    push rbx
    push r12
    push r13
    push r14
    push r15
    mov r12, rdi                    ; text
    mov r13, rdx                    ; needle
    mov r14, rcx                    ; needle length
    mov r15, rsi
    sub r15, rcx                    ; last start position
    movzx eax, byte [rdx]
    movd xmm2, eax
    punpcklbw xmm2, xmm2
    pshuflw xmm2, xmm2, 0
    punpcklqdq xmm2, xmm2
    movzx eax, byte [rdx + rcx - 1]
    movd xmm3, eax
    punpcklbw xmm3, xmm3
    pshuflw xmm3, xmm3, 0
    punpcklqdq xmm3, xmm3
    xor ebx, ebx
.block:                             ; needs start+15 <= last start, so every load is inside
    lea rax, [rbx + 15]
    cmp rax, r15
    ja .single
    movdqu xmm0, [r12 + rbx]
    lea rcx, [r12 + rbx]
    movdqu xmm1, [rcx + r14 - 1]
    pcmpeqb xmm0, xmm2
    pcmpeqb xmm1, xmm3
    pand xmm0, xmm1
    pmovmskb r11d, xmm0
.candidate:
    test r11d, r11d
    jz .advance
    bsf r10d, r11d
    lea eax, [r11 - 1]
    and r11d, eax
    lea rdi, [r12 + rbx]
    add rdi, r10
    mov rsi, r14
    mov rdx, r13
    mov rcx, r14
    call str_eq                     ; keeps r8-r11
    test eax, eax
    jz .candidate
    lea rax, [rbx + r10]
    jmp .out
.advance:
    add rbx, 16
    jmp .block
.single:
    cmp rbx, r15
    ja .none
    lea rdi, [r12 + rbx]
    mov rsi, r14
    mov rdx, r13
    mov rcx, r14
    call str_eq
    test eax, eax
    jnz .at
    inc rbx
    jmp .single
.at:
    mov rax, rbx
    jmp .out
.none:
    mov rax, -1
.out:
    pop r15
    pop r14
    pop r13
    pop r12
    pop rbx
.ret:
    ret
.none_early:
    mov rax, -1
    ret

; str_trim: drop ASCII whitespace (space, \t \n \v \f \r) from both ends.
; in  rdi, rsi = text       out rax, rdx = the part that is left
FUNC str_trim
    mov rax, rdi
    mov rdx, rsi
.front:
    test rdx, rdx
    jz .out
    movzx ecx, byte [rax]
    cmp cl, ' '
    je .skip
    sub ecx, 9
    cmp ecx, 5
    jae .back
.skip:
    inc rax
    dec rdx
    jmp .front
.back:
    movzx ecx, byte [rax + rdx - 1]
    cmp cl, ' '
    je .drop
    sub ecx, 9
    cmp ecx, 5
    jae .out
.drop:
    dec rdx
    jmp .back                       ; the first byte is not whitespace, so this ends
.out:
    ret

; char_is_js_space: JavaScript whitespace (what String.prototype.trim removes).
; in  edi = code point      out eax = 1 / 0         clobbers nothing else
FUNC char_is_js_space
    cmp edi, 0x20
    je .yes
    jb .control
    cmp edi, 0xa0
    jb .no
    je .yes
    cmp edi, 0xfeff
    je .yes
    cmp edi, 0x1680
    je .yes
    cmp edi, 0x2000
    jb .no
    cmp edi, 0x200a
    jbe .yes
    cmp edi, 0x2028
    je .yes
    cmp edi, 0x2029
    je .yes
    cmp edi, 0x202f
    je .yes
    cmp edi, 0x205f
    je .yes
    cmp edi, 0x3000
    je .yes
.no:
    xor eax, eax
    ret
.control:
    lea eax, [rdi - 9]
    cmp eax, 5
    jae .no
.yes:
    mov eax, 1
    ret

; str_trim_js: drop JavaScript whitespace from both ends. The text must be valid UTF-8.
; in  rdi, rsi = text       out rax, rdx = the part that is left
FUNC str_trim_js
    push rbx
    push r12
    push r13
    mov rbx, rdi
    lea r12, [rdi + rsi]
.front:
    cmp rbx, r12
    jae .out
    mov rdi, rbx
    mov rsi, r12
    call utf8_decode
    mov r13, rdx
    mov edi, eax
    call char_is_js_space
    test eax, eax
    jz .back
    add rbx, r13
    jmp .front
.back:
    mov r13, r12
.start:                             ; step back to the first byte of the last character
    dec r13
    cmp r13, rbx
    jbe .decode
    mov al, [r13]
    and al, 0xc0
    cmp al, 0x80
    je .start
.decode:
    mov rdi, r13
    mov rsi, r12
    call utf8_decode
    mov edi, eax
    call char_is_js_space
    test eax, eax
    jz .out
    mov r12, r13
    jmp .back
.out:
    mov rax, rbx
    mov rdx, r12
    sub rdx, rbx
    pop r13
    pop r12
    pop rbx
    ret

; str_lower: append text with ASCII letters lowered.  in rdi = BUF*, rsi, rdx = text
FUNC str_lower
    push rbx
    push r12
    push r13
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    mov rsi, rdx
    call buf_reserve
    add [rbx + BUF.len], r13
    xor ecx, ecx
.loop:
    cmp rcx, r13
    jae .out
    movzx edx, byte [r12 + rcx]
    lea esi, [rdx - 'A']
    lea edi, [rdx + 32]
    cmp esi, 26
    cmovb edx, edi
    mov [rax + rcx], dl
    inc rcx
    jmp .loop
.out:
    pop r13
    pop r12
    pop rbx
    ret

; ---------------------------------------------------------------------------
; Integers
; ---------------------------------------------------------------------------

; u64_text: write a number in decimal into 24 bytes of scratch space.
; in  rdi = scratch, rsi = value    out rax, rdx = text inside the scratch
FUNC u64_text
    lea r8, [rdi + 24]
    mov r9, r8
    mov rax, rsi
    mov r10d, 10
.loop:
    xor edx, edx
    div r10
    add edx, '0'
    dec r9
    mov [r9], dl
    test rax, rax
    jnz .loop
    mov rax, r9
    mov rdx, r8
    sub rdx, r9
    ret

; u64_hex: the same in lowercase hex.
; in  rdi = scratch, rsi = value    out rax, rdx = text inside the scratch
FUNC u64_hex
    lea r8, [rdi + 24]
    mov r9, r8
    lea r10, [hex_digits]
.loop:
    mov eax, esi
    and eax, 15
    mov al, [r10 + rax]
    dec r9
    mov [r9], al
    shr rsi, 4
    jnz .loop
    mov rax, r9
    mov rdx, r8
    sub rdx, r9
    ret

; str_to_u64: parse a whole text as an unsigned decimal number.
; in  rdi, rsi = text       out rax = value, edx = 1; edx = 0 when malformed or too large
; (rdx rather than a negative rax, because every value of rax is a valid number)
FUNC str_to_u64
    xor eax, eax
    test rsi, rsi
    jz .bad
    mov r8d, 10
.loop:
    movzx ecx, byte [rdi]
    sub ecx, '0'
    cmp ecx, 9
    ja .bad
    mul r8
    jc .bad
    add rax, rcx
    jc .bad
    inc rdi
    dec rsi
    jnz .loop
    mov edx, 1
    ret
.bad:
    xor eax, eax
    xor edx, edx
    ret

; str_to_i64: parse a whole text as a signed decimal number (a leading + or - is allowed).
; in  rdi, rsi = text       out rax = value, edx = 1; edx = 0 when malformed or out of range
FUNC str_to_i64
    test rsi, rsi
    jz .bad
    mov al, [rdi]
    cmp al, '-'
    je .minus
    cmp al, '+'
    jne .plain
    inc rdi
    dec rsi
.plain:
    call str_to_u64
    test rax, rax
    js .bad
    ret
.minus:
    inc rdi
    dec rsi
    call str_to_u64
    test edx, edx
    jz .bad
    mov rcx, rax
    neg rax
    jz .fine
    jns .bad                        ; magnitude above 2^63
    bt rcx, 63
    jnc .fine
    cmp rax, rcx                    ; only 2^63 itself is its own negation
    jne .bad
.fine:
    ret
.bad:
    xor eax, eax
    xor edx, edx
    ret

; hex_encode: append bytes as lowercase hex.  in rdi = BUF*, rsi, rdx = bytes
FUNC hex_encode
    push rbx
    push r12
    push r13
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    lea rsi, [rdx + rdx]
    call buf_reserve
    lea r8, [hex_digits]
    lea rcx, [r13 + r13]
    add [rbx + BUF.len], rcx
.loop:
    test r13, r13
    jz .out
    movzx ecx, byte [r12]
    mov edx, ecx
    shr edx, 4
    and ecx, 15
    mov dl, [r8 + rdx]
    mov cl, [r8 + rcx]
    mov [rax], dl
    mov [rax + 1], cl
    add rax, 2
    inc r12
    dec r13
    jmp .loop
.out:
    pop r13
    pop r12
    pop rbx
    ret

; hex_value: value of one hex digit.  in dil = byte  out eax = 0..15, or -1
FUNC hex_value
    movzx eax, dil
    sub eax, '0'
    cmp eax, 10
    jb .out
    movzx eax, dil
    or eax, 32
    sub eax, 'a'
    cmp eax, 6
    jae .bad
    add eax, 10
    ret
.bad:
    mov eax, -1
.out:
    ret

; ---------------------------------------------------------------------------
; UTF-8
; ---------------------------------------------------------------------------

; utf8_check: length of the valid UTF-8 at the start of a text (strict: no overlong
; forms, no surrogates, nothing above U+10FFFF).
; in  rdi, rsi = text       out rax = valid bytes; equal to rsi when all of it is valid
FUNC utf8_check
    xor eax, eax
.ascii:
    lea rcx, [rax + 16]
    cmp rcx, rsi
    ja .char
    movdqu xmm0, [rdi + rax]
    pmovmskb edx, xmm0
    test edx, edx
    jnz .skip
    mov rax, rcx
    jmp .ascii
.skip:
    bsf edx, edx
    add rax, rdx
.char:
    cmp rax, rsi
    jae .out
    movzx ecx, byte [rdi + rax]
    cmp ecx, 0x80
    jae .multi
    inc rax
    test al, 15
    jnz .char
    jmp .ascii
.multi:
    mov r8, rsi
    sub r8, rax                     ; bytes left
    cmp ecx, 0xc2
    jb .out
    cmp ecx, 0xe0
    jb .two
    cmp ecx, 0xf0
    jb .three
    cmp ecx, 0xf4
    ja .out
    cmp r8, 4
    jb .out
    movzx edx, byte [rdi + rax + 1]
    cmp ecx, 0xf0
    jne .not_f0
    cmp edx, 0x90
    jb .out
.not_f0:
    cmp ecx, 0xf4
    jne .not_f4
    cmp edx, 0x8f
    ja .out
.not_f4:
    and edx, 0xc0
    cmp edx, 0x80
    jne .out
    movzx edx, byte [rdi + rax + 2]
    and edx, 0xc0
    cmp edx, 0x80
    jne .out
    movzx edx, byte [rdi + rax + 3]
    and edx, 0xc0
    cmp edx, 0x80
    jne .out
    add rax, 4
    jmp .char
.three:
    cmp r8, 3
    jb .out
    movzx edx, byte [rdi + rax + 1]
    cmp ecx, 0xe0
    jne .not_e0
    cmp edx, 0xa0
    jb .out
.not_e0:
    cmp ecx, 0xed
    jne .not_ed
    cmp edx, 0x9f
    ja .out
.not_ed:
    and edx, 0xc0
    cmp edx, 0x80
    jne .out
    movzx edx, byte [rdi + rax + 2]
    and edx, 0xc0
    cmp edx, 0x80
    jne .out
    add rax, 3
    jmp .char
.two:
    cmp r8, 2
    jb .out
    movzx edx, byte [rdi + rax + 1]
    and edx, 0xc0
    cmp edx, 0x80
    jne .out
    add rax, 2
    jmp .char
.out:
    ret

; utf8_decode: read one character. An invalid byte reads as U+FFFD, length 1.
; in  rdi = pointer, rsi = end of the text (rdi < rsi)
; out eax = code point, rdx = bytes used        clobbers rcx, r8, r9
FUNC utf8_decode
    movzx eax, byte [rdi]
    mov edx, 1
    cmp eax, 0x80
    jb .out
    mov r8, rsi
    sub r8, rdi                     ; bytes left
    cmp eax, 0xc2
    jb .bad
    cmp eax, 0xe0
    jb .two
    cmp eax, 0xf0
    jb .three
    cmp eax, 0xf4
    ja .bad
    cmp r8, 4
    jb .bad
    mov ecx, 3
    and eax, 7
    mov r9d, 0x10000
    jmp .rest
.two:
    cmp r8, 2
    jb .bad
    mov ecx, 1
    and eax, 31
    mov r9d, 0x80
    jmp .rest
.three:
    cmp r8, 3
    jb .bad
    mov ecx, 2
    and eax, 15
    mov r9d, 0x800
.rest:
    mov edx, 1
.more:
    movzx r8d, byte [rdi + rdx]
    xor r8d, 0x80
    cmp r8d, 0x3f
    ja .bad
    shl eax, 6
    or eax, r8d
    inc edx
    dec ecx
    jnz .more
    cmp eax, r9d                    ; overlong
    jb .bad
    cmp eax, 0x10ffff
    ja .bad
    mov ecx, eax
    and ecx, 0xfffff800
    cmp ecx, 0xd800                 ; surrogate
    jne .out
.bad:
    mov eax, 0xfffd
    mov edx, 1
.out:
    ret

; utf8_encode: write one character.
; in  edi = code point (<= 0x10FFFF), rsi = output, 4 bytes     out rax = bytes written
FUNC utf8_encode
    mov eax, edi
    cmp edi, 0x80
    jae .two
    mov [rsi], al
    mov eax, 1
    ret
.two:
    cmp edi, 0x800
    jae .three
    shr eax, 6
    or al, 0xc0
    mov [rsi], al
    mov eax, edi
    and al, 0x3f
    or al, 0x80
    mov [rsi + 1], al
    mov eax, 2
    ret
.three:
    cmp edi, 0x10000
    jae .four
    shr eax, 12
    or al, 0xe0
    mov [rsi], al
    mov eax, edi
    shr eax, 6
    and al, 0x3f
    or al, 0x80
    mov [rsi + 1], al
    mov eax, edi
    and al, 0x3f
    or al, 0x80
    mov [rsi + 2], al
    mov eax, 3
    ret
.four:
    shr eax, 18
    or al, 0xf0
    mov [rsi], al
    mov eax, edi
    shr eax, 12
    and al, 0x3f
    or al, 0x80
    mov [rsi + 1], al
    mov eax, edi
    shr eax, 6
    and al, 0x3f
    or al, 0x80
    mov [rsi + 2], al
    mov eax, edi
    and al, 0x3f
    or al, 0x80
    mov [rsi + 3], al
    mov eax, 4
    ret

; buf_char: append one character as UTF-8.  in rdi = BUF*, esi = code point
FUNC buf_char
    push rbx
    push r12
    sub rsp, 8
    mov rbx, rdi
    mov r12d, esi
    mov esi, 4
    call buf_reserve
    mov edi, r12d
    mov rsi, rax
    call utf8_encode
    add [rbx + BUF.len], rax
    add rsp, 8
    pop r12
    pop rbx
    ret

; utf8_lossy: append text, replacing invalid sequences by U+FFFD the way Rust's
; String::from_utf8_lossy does (one mark per maximal invalid prefix).
; in  rdi = BUF*, rsi, rdx = bytes
FUNC utf8_lossy
    push rbx
    push r12
    push r13
    push r14
    push r15
    mov rbx, rdi
    mov r12, rsi
    lea r13, [rsi + rdx]
.loop:
    mov rdi, r12
    mov rsi, r13
    sub rsi, r12
    jz .out
    call utf8_check
    mov r14, rax
    test rax, rax
    jz .bad
    mov rdi, rbx
    mov rsi, r12
    mov rdx, rax
    call buf_append
    add r12, r14
    cmp r12, r13
    jae .out
.bad:
    mov rdi, rbx
    mov esi, 0xfffd
    call buf_char
    ; how much of the broken sequence belongs to this mark
    movzx eax, byte [r12]
    inc r12
    cmp eax, 0xc2
    jb .loop
    cmp eax, 0xf4
    ja .loop
    mov ecx, 1                      ; continuation bytes the lead announces
    cmp eax, 0xe0
    jb .second
    inc ecx
    cmp eax, 0xf0
    jb .second
    inc ecx
.second:
    cmp r12, r13
    jae .out
    movzx edx, byte [r12]
    mov r8d, 0x80                   ; allowed range of the second byte
    mov r9d, 0xbf
    cmp eax, 0xe0
    jne .n1
    mov r8d, 0xa0
.n1:
    cmp eax, 0xed
    jne .n2
    mov r9d, 0x9f
.n2:
    cmp eax, 0xf0
    jne .n3
    mov r8d, 0x90
.n3:
    cmp eax, 0xf4
    jne .n4
    mov r9d, 0x8f
.n4:
    cmp edx, r8d
    jb .loop
    cmp edx, r9d
    ja .loop
    inc r12
.others:
    dec ecx
    jz .loop
    cmp r12, r13
    jae .out
    mov dl, [r12]
    and dl, 0xc0
    cmp dl, 0x80
    jne .loop
    inc r12
    jmp .others
.out:
    pop r15
    pop r14
    pop r13
    pop r12
    pop rbx
    ret

; utf8_count: number of characters in valid UTF-8.  in rdi, rsi = text  out rax = count
FUNC utf8_count
    xor eax, eax
    lea rsi, [rdi + rsi]
.loop:
    cmp rdi, rsi
    jae .out
    mov cl, [rdi]
    inc rdi
    and cl, 0xc0
    cmp cl, 0x80
    je .loop
    inc rax
    jmp .loop
.out:
    ret

; utf8_floor: move a byte offset back to a character boundary.
; in  rdi, rsi = valid UTF-8, rdx = offset      out rax = boundary <= offset
FUNC utf8_floor
    mov rax, rdx
    cmp rax, rsi
    jae .end
.loop:
    test rax, rax
    jz .out
    mov cl, [rdi + rax]
    and cl, 0xc0
    cmp cl, 0x80
    jne .out
    dec rax
    jmp .loop
.end:
    mov rax, rsi
.out:
    ret

; ---------------------------------------------------------------------------
; Paths. Results are allocated in the arena and NUL-terminated.
; ---------------------------------------------------------------------------

; path_base: the part after the last slash.  in rdi, rsi = path  out rax, rdx = name
FUNC path_base
    push rdi
    push rsi
    sub rsp, 8
    mov edx, '/'
    call str_rfind_byte
    add rsp, 8
    pop rdx
    pop rcx
    inc rax                         ; -1 becomes 0: the whole path
    sub rdx, rax
    add rax, rcx
    ret

; path_dir: the part before the last slash; "/" for a file in the root, "" without a slash.
; in  rdi, rsi = path       out rax, rdx = folder
FUNC path_dir
    push rdi
    sub rsp, 8
    mov edx, '/'
    call str_rfind_byte
    add rsp, 8
    pop rcx
    mov rdx, rax
    mov rax, rcx
    test rdx, rdx
    js .none
    jnz .out
    mov edx, 1
.out:
    ret
.none:
    xor edx, edx
    ret

; path_join: base + "/" + name, or name alone when it is absolute.
; in  rdi = ARENA*, rsi, rdx = base, rcx, r8 = name     out rax, rdx = path
FUNC path_join
    ENTER 32
    mov [L(0)], rdi
    mov r12, rsi
    mov r13, rdx
    mov r14, rcx
    mov r15, r8
    test r8, r8
    jz .both
    cmp byte [rcx], '/'
    jne .both
    mov rsi, rcx
    mov rdx, r8
    call arena_dup
    LEAVE
.both:
    lea rsi, [r13 + r15 + 2]
    call arena_alloc
    mov rbx, rax
    mov rdi, rax
    mov rsi, r12
    mov rdx, r13
    call mem_copy
    test r13, r13
    jz .name
    cmp byte [rbx + r13 - 1], '/'
    je .name
    mov byte [rbx + r13], '/'
    inc r13
.name:
    lea rdi, [rbx + r13]
    mov rsi, r14
    mov rdx, r15
    call mem_copy
    add r13, r15
    mov byte [rbx + r13], 0
    mov rax, rbx
    mov rdx, r13
    LEAVE

; path_resolve: absolute path with ".", ".." and double slashes removed by text alone, as
; node:path.resolve does; symbolic links are not looked at.
; in  rdi = ARENA*, rsi, rdx = absolute base, rcx, r8 = path    out rax, rdx = path
FUNC path_resolve
    push rbx
    push r12
    push r13
    call path_join
    mov rsi, rax                    ; reading position
    lea r8, [rax + rdx]             ; end
    mov rbx, rax                    ; start of the result, which is never longer
    mov rdi, rax                    ; writing position
.part:
    cmp rsi, r8
    jae .end
    cmp byte [rsi], '/'
    jne .word
    inc rsi
    jmp .part
.word:
    mov rcx, rsi
.scan:
    cmp rcx, r8
    jae .have
    cmp byte [rcx], '/'
    je .have
    inc rcx
    jmp .scan
.have:                              ; the part is rsi .. rcx
    mov rdx, rcx
    sub rdx, rsi
    cmp rdx, 1
    jne .not_dot
    cmp byte [rsi], '.'
    je .drop
.not_dot:
    cmp rdx, 2
    jne .copy
    cmp word [rsi], '..'
    jne .copy
.up:
    cmp rdi, rbx
    jbe .drop
    dec rdi
    cmp byte [rdi], '/'
    jne .up
.drop:
    mov rsi, rcx
    jmp .part
.copy:                              ; the result so far ends before rsi, so '/' fits
    mov byte [rdi], '/'
    inc rdi
.bytes:
    mov al, [rsi]
    mov [rdi], al
    inc rsi
    inc rdi
    cmp rsi, rcx
    jb .bytes
    jmp .part
.end:
    cmp rdi, rbx
    jne .done
    mov byte [rdi], '/'
    inc rdi
.done:
    mov byte [rdi], 0
    mov rax, rbx
    mov rdx, rdi
    sub rdx, rbx
    pop r13
    pop r12
    pop rbx
    ret

; path_from_input: what a user means by a path: "~" and "~/x" are below the home folder,
; file:// URLs are decoded, everything else is copied as it is (it may stay relative).
; in  rdi = ARENA*, rsi, rdx = text     out rax, rdx = path, or rax = -E_MSG
FUNC path_from_input
    ENTER 32
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    test rdx, rdx
    jz .plain
    cmp byte [r12], '~'
    jne .url
    cmp rdx, 1
    je .home
    cmp byte [r12 + 1], '/'
    jne .plain
.home:
    call env_home
    test rax, rax
    jz .plain
    mov rcx, rax
    mov r9, rdx
    lea r8, [r13 - 1]
    lea rsi, [r12 + 1]
.slashes:                           ; keep the rest relative so that path_join joins it
    test r8, r8
    jz .join
    cmp byte [rsi], '/'
    jne .join
    inc rsi
    dec r8
    jmp .slashes
.join:
    mov rdi, rbx
    xchg rcx, rsi                   ; rsi = home, rcx = rest
    mov rdx, r9
    test r8, r8
    jz .only_home
    call path_join
    LEAVE
.only_home:
    call arena_dup
    LEAVE
.url:
    mov rdi, r12
    mov rsi, r13
    LSTR rdx, rcx, "file://"
    call str_starts
    test eax, eax
    jnz .file
.plain:
    mov rdi, rbx
    mov rsi, r12
    mov rdx, r13
    call arena_dup
    LEAVE
.file:
    add r12, 7
    sub r13, 7
    mov rdi, r12
    mov rsi, r13
    LSTR rdx, rcx, "localhost"
    call str_starts
    test eax, eax
    jz .root
    add r12, 9
    sub r13, 9
.root:
    test r13, r13
    jz .empty
    mov al, [r12]
    cmp al, '/'
    je .path
    cmp al, '?'
    je .empty
    cmp al, '#'
    jne .bad_host
.empty:                             ; no path is the root folder
    LSTR r12, r13, "/"
.path:
    lea r14, [r12 + r13]
    mov rdi, rbx
    lea rsi, [r13 + 1]
    call arena_alloc
    mov r15, rax
    mov [L(0)], rax
.decode:
    cmp r12, r14
    jae .decoded
    movzx eax, byte [r12]
    inc r12
    cmp al, '?'
    je .decoded
    cmp al, '#'
    je .decoded
    cmp al, '%'
    jne .put
    lea rcx, [r12 + 2]
    cmp rcx, r14
    ja .malformed
    movzx edi, byte [r12]
    call hex_value
    test eax, eax
    js .malformed
    mov r13d, eax
    movzx edi, byte [r12 + 1]
    call hex_value
    test eax, eax
    js .malformed
    shl r13d, 4
    or eax, r13d
    add r12, 2
    cmp al, '/'
    je .separator
.put:
    mov [r15], al
    inc r15
    jmp .decode
.decoded:
    mov byte [r15], 0
    mov rdi, [L(0)]
    mov rsi, r15
    sub rsi, rdi
    mov r13, rsi
    call utf8_check
    cmp rax, r13
    jne .malformed
    mov rax, [L(0)]
    mov rdx, r13
    LEAVE
.malformed:
    ERRF "URI malformed"
    LEAVE
.separator:
    ERRF "File URL path contains an encoded path separator"
    LEAVE
.bad_host:
    ERRF "Invalid file URL path or host"
    LEAVE

section .rodata
hex_digits: db "0123456789abcdef"
