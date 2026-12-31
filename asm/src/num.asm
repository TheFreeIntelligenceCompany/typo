; Numbers with a decimal point.
;
; A decimal is a mantissa (u64), an exponent of ten (signed) and a sign, the model of the
; Rust version's JSON library, so that arithmetic and printing give the same digits.
; Floating point values travel in xmm0.
%include "inc/typo.inc"
HOT

section .rodata
align 8
pow10_f64:                          ; 1e0 .. 1e308
%assign i 0
%rep 309
    %defstr __digits i
    %strcat __number "1e", __digits
    %deftok __value __number
    dq __value
%assign i i + 1
%endrep
pow10_u64:                          ; 1 .. 10^19
%assign i 1
%rep 20
    dq i
%assign i i * 10
%endrep
f80_2p64:   dt 18446744073709551616.0
f80_2p63:   dt 9223372036854775808.0
%include "inc/grisu.inc"

section .text

; num_parts: split number text that follows the JSON grammar.
; in  rdi, rsi = text
; out rax = mantissa, rdx = exponent, ecx = 1 when negative
; Digits that do not fit in 64 bits are dropped as the Rust parser drops them.
FUNC num_parts
    push rbx
    push r12
    push r13
    lea r8, [rdi + rsi]             ; end
    xor eax, eax                    ; mantissa
    xor r9d, r9d                    ; exponent
    xor r10d, r10d                  ; sign
    xor r12d, r12d                  ; 1 after the decimal point
    mov r11d, 10
    cmp rdi, r8
    jae .done
    cmp byte [rdi], '-'
    jne .plus
    mov r10d, 1
    inc rdi
    jmp .digits
.plus:
    cmp byte [rdi], '+'
    jne .digits
    inc rdi
.digits:
    cmp rdi, r8
    jae .done
    movzx ecx, byte [rdi]
    inc rdi
    cmp cl, '.'
    je .point
    or ecx, 32
    cmp cl, 'e'
    je .exponent
    movzx ecx, byte [rdi - 1]
    sub ecx, '0'
    mov rbx, rax
    mul r11
    jc .overflow
    add rax, rcx
    jc .overflow
    sub r9, r12
    jmp .digits
.overflow:
    mov rax, rbx
    xor r12d, 1                     ; an integer digit that is lost scales by ten
    add r9, r12
    xor r12d, 1
    jmp .digits
.point:
    mov r12d, 1
    jmp .digits
.exponent:
    mov rbx, rax
    xor r13d, r13d                  ; exponent sign
    xor eax, eax
    cmp rdi, r8
    jae .scaled
    cmp byte [rdi], '-'
    jne .exp_plus
    mov r13d, 1
    inc rdi
    jmp .exp_digits
.exp_plus:
    cmp byte [rdi], '+'
    jne .exp_digits
    inc rdi
.exp_digits:
    cmp rdi, r8
    jae .scaled
    movzx ecx, byte [rdi]
    inc rdi
    sub ecx, '0'
    imul rax, rax, 10
    add rax, rcx
    mov ecx, 32767
    cmp rax, rcx
    cmova rax, rcx
    jmp .exp_digits
.scaled:
    test r13d, r13d
    jz .add
    neg rax
.add:
    add r9, rax
    mov rax, rbx
.done:
    mov rdx, r9
    mov ecx, r10d
    pop r13
    pop r12
    pop rbx
    ret

; num_f64: value of a decimal, computed in the steps of the Rust JSON library.
; in  rdi = mantissa, rsi = exponent, edx = 1 when negative     out xmm0
FUNC num_f64
    test rdi, rdi
    js .large
    cvtsi2sd xmm0, rdi
    jmp .scale
.large:                             ; halve, keeping the lost bit for rounding
    mov rax, rdi
    shr rax, 1
    and edi, 1
    or rax, rdi
    cvtsi2sd xmm0, rax
    addsd xmm0, xmm0
.scale:
    lea rcx, [pow10_f64]
    test rsi, rsi
    js .divide
    cmp rsi, 308
    ja .infinite
    mulsd xmm0, [rcx + rsi * 8]
    jmp .sign
.infinite:
    xorpd xmm1, xmm1
    ucomisd xmm0, xmm1
    je .sign                        ; 0e999 is 0
    mov rax, 0x7ff0000000000000
    movq xmm0, rax
    jmp .sign
.divide:
    neg rsi
    cmp rsi, 308
    jbe .last
    sub rsi, 308
    cmp rsi, 308
    ja .zero
    divsd xmm0, [rcx + rsi * 8]
    mov esi, 308
.last:
    divsd xmm0, [rcx + rsi * 8]
    jmp .sign
.zero:
    xorpd xmm0, xmm0
.sign:
    test edx, edx
    jz .out
    mov rax, 0x8000000000000000
    movq xmm1, rax
    xorpd xmm0, xmm1
.out:
    ret

; str_to_f64: parse a whole text as Rust's `str::parse::<f64>` does: optional sign, digits
; with an optional point and exponent, or inf / infinity / nan in any case.
; in  rdi, rsi = text       out eax = 1 and xmm0 = value; eax = 0 when malformed
; Worked out in 80 bits and rounded again to 64, so a decimal next to the middle of two values
; (about one in 30000 with 16 digits) can give the neighbour of the correctly rounded one.
FUNC str_to_f64
    ENTER 16
    mov r12, rdi
    mov r13, rsi
    lea r14, [rdi + rsi]
    ; check the grammar
    xor ebx, ebx                    ; digits seen
    mov rcx, rdi
    cmp rcx, r14
    jae .bad
    mov al, [rcx]
    cmp al, '-'
    je .signed
    cmp al, '+'
    jne .int
.signed:
    inc rcx
.int:
    mov r15, rcx                    ; after the sign
.int_digit:
    cmp rcx, r14
    jae .checked
    movzx eax, byte [rcx]
    lea edx, [rax - '0']
    cmp edx, 10
    jae .int_end
    inc ebx
    inc rcx
    jmp .int_digit
.int_end:
    cmp al, '.'
    jne .exp
    inc rcx
.frac_digit:
    cmp rcx, r14
    jae .checked
    movzx eax, byte [rcx]
    lea edx, [rax - '0']
    cmp edx, 10
    jae .exp
    inc ebx
    inc rcx
    jmp .frac_digit
.exp:
    test ebx, ebx
    jz .word
    or al, 32
    cmp al, 'e'
    jne .bad
    inc rcx
    cmp rcx, r14
    jae .bad
    mov al, [rcx]
    cmp al, '-'
    je .exp_signed
    cmp al, '+'
    jne .exp_first
.exp_signed:
    inc rcx
.exp_first:
    cmp rcx, r14
    jae .bad
.exp_digit:
    movzx eax, byte [rcx]
    sub eax, '0'
    cmp eax, 10
    jae .bad
    inc rcx
    cmp rcx, r14
    jb .exp_digit
.checked:
    test ebx, ebx
    jz .bad
    mov rdi, r12
    mov rsi, r13
    call num_parts
    mov ebx, ecx
    mov [L(0)], rax
    test rax, rax
    jz .zero
    cmp rdx, 5000                   ; outside the range of 80-bit numbers either way
    jg .infinite
    cmp rdx, -5000
    jl .zero
    fild qword [L(0)]
    test rax, rax
    jns .loaded
    fld tword [f80_2p64]
    faddp
.loaded:
    mov rcx, rdx
    neg rcx
    cmovs rcx, rdx                  ; |exponent|
    fld1                            ; power = 1, by squaring
    push 10
    fild qword [rsp]
    add rsp, 8
.power:                             ; st0 = square, st1 = power, st2 = value
    test ecx, 1
    jz .square
    fmul st1, st0
.square:
    fmul st0, st0
    shr ecx, 1
    jnz .power
    fstp st0
    test rdx, rdx
    js .down
    fmulp
    jmp .store
.down:
    fdivp
.store:
    fstp qword [L(0)]
    movsd xmm0, [L(0)]
    jmp .sign
.zero:
    xorpd xmm0, xmm0
    jmp .sign
.infinite:
    mov rax, 0x7ff0000000000000
    movq xmm0, rax
.sign:
    test ebx, ebx
    jz .ok
    mov rax, 0x8000000000000000
    movq xmm1, rax
    xorpd xmm0, xmm1
.ok:
    mov eax, 1
    LEAVE
.word:                              ; no digits: inf, infinity, nan
    mov rdi, r15
    mov rsi, r14
    sub rsi, r15
    mov rbx, rdi
    mov r13, rsi
    LSTR rdx, rcx, "inf"
    call str_eq_ci
    test eax, eax
    jnz .word_inf
    mov rdi, rbx
    mov rsi, r13
    LSTR rdx, rcx, "infinity"
    call str_eq_ci
    test eax, eax
    jnz .word_inf
    mov rdi, rbx
    mov rsi, r13
    LSTR rdx, rcx, "nan"
    call str_eq_ci
    test eax, eax
    jz .bad
    mov rax, 0x7ff8000000000000
    movq xmm0, rax
    jmp .word_sign
.word_inf:
    mov rax, 0x7ff0000000000000
    movq xmm0, rax
.word_sign:
    xor ebx, ebx
    cmp byte [r12], '-'
    sete bl
    jmp .sign
.bad:
    xorpd xmm0, xmm0
    xor eax, eax
    LEAVE

; f64_parts: a short decimal that reads back as the same value (Grisu2, as in the Rust
; JSON library). in xmm0 = finite value
; out rax = mantissa, rdx = exponent, ecx = 1 when negative
FUNC f64_parts
    ENTER 64
    %define .wp_w  L(0)
    %define .delta L(8)
    %define .k     L(16)
    %define .neg   L(24)
    %define .shift L(32)
    movq rax, xmm0
    mov rcx, rax
    shr rcx, 63
    mov [.neg], rcx
    btr rax, 63
    test rax, rax
    jz .zero
    mov rcx, rax
    shr rcx, 52                     ; biased exponent
    mov rdx, 0xfffffffffffff
    and rax, rdx                    ; significand
    test ecx, ecx
    jz .subnormal
    bts rax, 52
    sub rcx, 1075
    jmp .split
.subnormal:
    mov rcx, -1074
.split:
    mov r12, rax                    ; f
    mov r13, rcx                    ; e
    ; upper boundary, normalized: (2f + 1) * 2^(e-1)
    lea r14, [r12 * 2 + 1]
    lea r15, [r13 - 1]
    bsr rcx, r14
    xor ecx, 63
    shl r14, cl
    sub r15, rcx                    ; plus = r14 * 2^r15
    ; lower boundary with the same exponent
    mov rax, 0x10000000000000
    cmp r12, rax
    je .edge
    lea rbx, [r12 * 2 - 1]
    lea rcx, [r13 - 1]
    jmp .lower
.edge:
    lea rbx, [r12 * 4 - 1]
    lea rcx, [r13 - 2]
.lower:
    sub rcx, r15
    shl rbx, cl                     ; minus = rbx * 2^r15
    ; normalize w
    bsr rcx, r12
    xor ecx, 63
    shl r12, cl
    sub r13, rcx
    ; cached power: k = ceil((-61 - e) * log10(2)) + 347
    mov rax, -61
    sub rax, r15
    cvtsi2sd xmm0, rax
    mulsd xmm0, [log10_2]
    addsd xmm0, [f347]
    cvttsd2si rax, xmm0
    cvtsi2sd xmm1, rax
    ucomisd xmm0, xmm1
    jbe .index
    inc rax
.index:
    sar rax, 3
    inc rax                         ; index
    mov rcx, rax
    shl rcx, 3
    mov edx, 348
    sub rdx, rcx
    mov [.k], rdx
    lea rcx, [grisu_f]
    mov r8, [rcx + rax * 8]         ; power
    lea rcx, [grisu_e]
    movsx r9, word [rcx + rax * 2]
    ; rounded 64x64 products
    mov rax, r12
    mul r8
    bt rax, 63
    adc rdx, 0
    mov r12, rdx                    ; w
    mov rax, r14
    mul r8
    bt rax, 63
    adc rdx, 0
    mov r14, rdx                    ; w+
    mov rax, rbx
    mul r8
    bt rax, 63
    adc rdx, 0
    mov rbx, rdx                    ; w-
    lea rcx, [r15 + r9 + 64]        ; exponent of w+
    inc rbx
    dec r14
    mov rax, r14
    sub rax, r12
    mov [.wp_w], rax
    mov rax, r14
    sub rax, rbx
    mov [.delta], rax
    neg rcx                         ; one = 1 << cl
    mov [.shift], rcx
    ; digit generation
    mov rsi, r14
    shr rsi, cl                     ; p1, below 2^32
    mov r8d, 1
    shl r8, cl
    dec r8                          ; one - 1
    mov rdi, r14
    and rdi, r8                     ; p2
    mov r12, rsi                    ; buffer
    ; kappa = number of decimal digits of p1
    lea r9, [pow10_u64]
    xor r10d, r10d
.count:
    inc r10
    cmp rsi, [r9 + r10 * 8]
    jae .count
.integral:                          ; r10 = kappa > 0
    dec r10
    mov rax, rsi
    xor edx, edx
    div qword [r9 + r10 * 8]
    mov rsi, rdx                    ; p1 % 10^kappa
    mov rax, rsi
    mov rcx, [.shift]
    shl rax, cl
    add rax, rdi                    ; rest
    cmp rax, [.delta]
    jbe .integral_done
    test r10, r10
    jnz .integral
    ; fraction digits
    mov r11, [.delta]
.fraction:
    lea rdi, [rdi + rdi * 4]
    add rdi, rdi
    lea r11, [r11 + r11 * 4]
    add r11, r11
    mov rax, rdi
    mov rcx, [.shift]
    shr rax, cl
    lea r12, [r12 + r12 * 4]
    lea r12, [rax + r12 * 2]
    and rdi, r8
    dec r10
    cmp rdi, r11
    jae .fraction
    add [.k], r10
    ; round towards w: scaled distance
    mov rax, r10
    neg rax
    xor edx, edx
    cmp rax, 9
    jae .no_scale
    mov rdx, [r9 + rax * 8]
.no_scale:
    imul rdx, [.wp_w]               ; wp_w
    mov rax, rdi                    ; rest
    lea rcx, [r8 + 1]               ; ten_kappa = one
    jmp .round
.integral_done:
    add [.k], r10
    mov r13, [r9 + r10 * 8]         ; 10^kappa
    mov r14, rax
    mov rax, r12
    xor edx, edx
    div r13
    mov r12, rax
    mov rax, r14                    ; rest
    mov rcx, [.shift]
    shl r13, cl
    mov rcx, r13                    ; ten_kappa
    mov rdx, [.wp_w]
    mov r11, [.delta]
.round:                             ; rax rest, rcx ten_kappa, rdx wp_w, r11 delta
    cmp rax, rdx
    jae .rounded
    mov rsi, r11
    sub rsi, rax
    cmp rsi, rcx
    jb .rounded
    lea rsi, [rax + rcx]
    cmp rsi, rdx
    jb .lower_digit
    mov rdi, rdx
    sub rdi, rax                    ; wp_w - rest
    sub rsi, rdx                    ; rest + ten_kappa - wp_w
    cmp rdi, rsi
    jbe .rounded
.lower_digit:
    dec r12
    add rax, rcx
    jmp .round
.rounded:
    mov rax, r12
    mov r8, [.k]
    ; strip zeros behind the point
.strip:
    test r8, r8
    jns .out
    mov r9, rax
    xor edx, edx
    mov ecx, 10
    div rcx
    test rdx, rdx
    jnz .keep
    inc r8
    jmp .strip
.keep:
    mov rax, r9
.out:
    mov rdx, r8
    mov rcx, [.neg]
    LEAVE
.zero:
    xor eax, eax
    xor edx, edx
    mov rcx, [.neg]
    LEAVE

; ---- big numbers of BIG quadwords, least first; the state of f64_shortest needs 1081 bits
BIG equ 18

; big_mul10: rdi = number
PRIV big_mul10
    xor ecx, ecx
    xor r8d, r8d                    ; carry
    mov r9d, 10
.word:
    mov rax, [rdi + rcx * 8]
    mul r9
    add rax, r8
    adc rdx, 0
    mov [rdi + rcx * 8], rax
    mov r8, rdx
    inc ecx
    cmp ecx, BIG
    jb .word
    ret

; big_set: rdi = number, set to rsi shifted left by edx bits
PRIV big_set
    mov r8, rdi
    mov r9d, edx
    xor eax, eax
    mov ecx, BIG
    rep stosq
    mov ecx, r9d
    shr r9d, 6
    mov rax, rsi
    xor edx, edx
    and ecx, 63
    shld rdx, rax, cl
    shl rax, cl
    mov [r8 + r9 * 8], rax
    test rdx, rdx
    jz .out
    mov [r8 + r9 * 8 + 8], rdx
.out:
    ret

; big_cmp: compare rdi with rsi       out the flags of an unsigned comparison
PRIV big_cmp
    mov ecx, BIG
.word:
    dec ecx
    jz .last
    mov rax, [rdi + rcx * 8]
    cmp rax, [rsi + rcx * 8]
    je .word
    ret
.last:
    mov rax, [rdi]
    cmp rax, [rsi]
    ret

; big_add: rdi = rsi + rdx
PRIV big_add
    xor r8d, r8d
    xor ecx, ecx                    ; index; its loop keeps the carry flag
    mov r9d, BIG
.word:
    mov rax, [rsi + rcx * 8]
    adc rax, [rdx + rcx * 8]
    mov [rdi + rcx * 8], rax
    inc ecx
    dec r9d
    jnz .word
    ret

; big_sub: rdi -= rsi
PRIV big_sub
    xor ecx, ecx
    mov r9d, BIG
.word:
    mov rax, [rsi + rcx * 8]
    sbb [rdi + rcx * 8], rax
    inc ecx
    dec r9d
    jnz .word
    ret

; f64_shortest: the shortest decimal that reads back as the same value and, of those, the
; closest to it, by exact arithmetic (Steele and White). f64_parts is faster, but its last
; digit can be another one that also reads back.
; in xmm0 = finite value
; out rax = mantissa, rdx = exponent, ecx = 1 when negative
FUNC f64_shortest
    ENTER 5 * BIG * 8 + 16
    %define .r    L(0)                  ; value = r / s * 10^k
    %define .s    L(BIG * 8)
    %define .up   L(2 * BIG * 8)        ; half the distance to the next value, over s
    %define .down L(3 * BIG * 8)        ; and to the one before
    %define .t    L(4 * BIG * 8)
    %define .neg  L(5 * BIG * 8)
    movq rax, xmm0
    mov rcx, rax
    shr rcx, 63
    mov [.neg], rcx
    mov rbx, rax
    shr rax, 52
    and eax, 0x7ff
    mov rcx, 0xfffffffffffff
    and rbx, rcx                    ; the significand
    xor r15d, r15d                  ; 1 = the value before is half as far
    test eax, eax
    jz .tiny
    test rbx, rbx
    jnz .normal
    cmp eax, 1
    seta r15b
.normal:
    bts rbx, 52
    jmp .scaled
.tiny:
    test rbx, rbx
    jz .zero
    mov eax, 1
.scaled:
    lea r14d, [rax - 1075]          ; the power of two
    mov r12d, r14d
    xor eax, eax
    test r12d, r12d
    cmovs r12d, eax                 ; for r and the distances
    mov r13d, r14d
    neg r13d
    cmovs r13d, eax                 ; for s
    lea rdi, [.r]
    mov rsi, rbx
    lea edx, [r12 + r15 + 1]
    call big_set
    lea rdi, [.s]
    mov esi, 1
    lea edx, [r13 + r15 + 1]
    call big_set
    lea rdi, [.up]
    mov esi, 1
    lea edx, [r12 + r15]
    call big_set
    lea rdi, [.down]
    mov esi, 1
    mov edx, r12d
    call big_set
    and ebx, 1                      ; an even one also owns the ends of its range
    xor r14d, r14d                  ; k
.larger:
    call .reaches
    jz .smaller
    lea rdi, [.s]
    call big_mul10
    inc r14
    jmp .larger
.smaller:
    call .times10
    call .reaches
    jnz .first
    dec r14
    jmp .smaller
.first:
    xor r12d, r12d                  ; the digits
.digit:
    lea r12, [r12 + r12 * 4]
    add r12, r12
    dec r14
.subtract:
    lea rdi, [.r]
    lea rsi, [.s]
    call big_cmp
    jb .rest
    lea rdi, [.r]
    lea rsi, [.s]
    call big_sub
    inc r12
    jmp .subtract
.rest:
    lea rdi, [.r]                   ; may it end here?
    lea rsi, [.down]
    call big_cmp
    setb r13b
    sete cl
    test ebx, ebx
    jnz .odd
    or r13b, cl
.odd:
    call .reaches
    jnz .above
    test r13b, r13b
    jnz .done
    call .times10
    jmp .digit
.above:
    test r13b, r13b
    jz .round_up
    lea rdi, [.t]                   ; both ends fit: the closer one
    lea rsi, [.r]
    lea rdx, [.r]
    call big_add
    lea rdi, [.t]
    lea rsi, [.s]
    call big_cmp
    jb .done
.round_up:
    inc r12
.done:
    mov rax, r12
    mov rdx, r14
    mov rcx, [.neg]
    LEAVE
.zero:
    xor eax, eax
    xor edx, edx
    mov rcx, [.neg]
    LEAVE
; r + up reaches s?  out ZF clear when it does
.reaches:
    sub rsp, 8
    lea rdi, [.t]
    lea rsi, [.r]
    lea rdx, [.up]
    call big_add
    lea rdi, [.t]
    lea rsi, [.s]
    call big_cmp
    seta al
    sete cl
    test ebx, ebx
    jnz .judge
    or al, cl
.judge:
    test al, al
    lea rsp, [rsp + 8]
    ret
.times10:
    sub rsp, 8
    lea rdi, [.r]
    call big_mul10
    lea rdi, [.up]
    call big_mul10
    lea rdi, [.down]
    call big_mul10
    add rsp, 8
    ret

; buf_num: append a decimal as the Rust JSON library prints it: plain digits when they are
; short enough, else scientific notation.
; in  rdi = BUF*, rsi = mantissa, rdx = exponent, ecx = 1 when negative
FUNC buf_num
    ENTER 32
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    test ecx, ecx
    jz .digits
    mov esi, '-'
    call buf_byte
.digits:
    lea rdi, [L(0)]
    mov rsi, r12
    call u64_text
    mov r14, rax
    mov r15, rdx                    ; digits
    test r12, r12
    jz .plain                       ; 0, whatever the exponent
    test r13, r13
    jz .plain
    js .fraction
    lea rax, [r15 + r13]
    cmp rax, 20
    ja .scientific
    mov rdi, rbx
    mov rsi, r14
    mov rdx, r15
    call buf_append
    mov rdi, rbx
    mov esi, '0'
    mov rdx, r13
    call buf_fill
    LEAVE
.plain:
    mov rdi, rbx
    mov rsi, r14
    mov rdx, r15
    call buf_append
    LEAVE
.fraction:
    cmp r13, -18
    jle .scientific
    mov rdi, rbx
    mov rsi, r14
    mov rdx, r15
    mov rcx, r13
    call put_point
    LEAVE
.scientific:                        ; d.ddde+x
    mov rdi, rbx
    movzx esi, byte [r14]
    call buf_byte
    cmp r15, 1
    je .power
    mov rdi, rbx
    mov esi, '.'
    call buf_byte
    mov rdi, rbx
    lea rsi, [r14 + 1]
    lea rdx, [r15 - 1]
    call buf_append
.power:
    lea r12, [r13 + r15 - 1]        ; exponent of the first digit
    test r12, r12
    jz .out                         ; "1.5" with no exponent, as there
    test r13, r13
    js .small
    BFMT rbx, "e%d", r12
    LEAVE
.small:
    test r12, r12
    js .negative
    BFMT rbx, "e+%d", r12
    LEAVE
.negative:
    BFMT rbx, "e%d", r12
.out:
    LEAVE

; put_point: append digits with the point `-rcx` places from the right, zero-padded.
; in  rdi = BUF*, rsi, rdx = digits, rcx = negative exponent
PRIV put_point
    ENTER
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    mov r14, rcx
    neg r14                         ; digits after the point
    cmp r13, r14
    ja .inside
    BFMT rbx, "0."
    mov rdi, rbx
    mov esi, '0'
    mov rdx, r14
    sub rdx, r13
    call buf_fill
    mov rdi, rbx
    mov rsi, r12
    mov rdx, r13
    call buf_append
    LEAVE
.inside:
    mov rdi, rbx
    mov rsi, r12
    mov rdx, r13
    sub rdx, r14
    call buf_append
    mov rdi, rbx
    mov esi, '.'
    call buf_byte
    mov rdi, rbx
    lea rsi, [r12 + r13]
    sub rsi, r14
    mov rdx, r14
    call buf_append
    LEAVE

; buf_f64_json: append a value as the Rust version writes it to JSON; NaN and infinity
; become null.  in rdi = BUF*, xmm0 = value
FUNC buf_f64_json
    push rbx
    mov rbx, rdi
    movq rax, xmm0
    shr rax, 52
    and eax, 0x7ff
    cmp eax, 0x7ff
    je .null
    call f64_parts
    mov rdi, rbx
    mov rsi, rax
    pop rbx
    jmp buf_num
.null:
    LSTR rsi, rdx, "null"
    call buf_append
    pop rbx
    ret

; buf_f64: append a value as Rust's `{}` prints it: never in scientific notation.
; in  rdi = BUF*, xmm0 = value
FUNC buf_f64
    ENTER 32
    mov rbx, rdi
    movq rax, xmm0
    mov rcx, rax
    shr rcx, 52
    and ecx, 0x7ff
    cmp ecx, 0x7ff
    je .special
    call f64_shortest
    mov r12, rax
    mov r13, rdx
    test ecx, ecx
    jz .digits
    mov rdi, rbx
    mov esi, '-'
    call buf_byte
.digits:
    lea rdi, [L(0)]
    mov rsi, r12
    call u64_text
    mov r14, rax
    mov r15, rdx
    test r13, r13
    js .fraction
    mov rdi, rbx
    mov rsi, r14
    mov rdx, r15
    call buf_append
    test r12, r12
    jz .out
    mov rdi, rbx
    mov esi, '0'
    mov rdx, r13
    call buf_fill
    LEAVE
.fraction:
    mov rdi, rbx
    mov rsi, r14
    mov rdx, r15
    mov rcx, r13
    call put_point
.out:
    LEAVE
.special:
    mov rdx, rax
    shl rdx, 12
    jnz .nan
    test rax, rax
    js .minus
    BFMT rbx, "inf"
    LEAVE
.minus:
    BFMT rbx, "-inf"
    LEAVE
.nan:
    BFMT rbx, "NaN"
    LEAVE

; buf_f64_fixed: append a value with a fixed number of decimals, like `{:.N}`; ties go to
; the even digit of the exact value.
; in  rdi = BUF*, xmm0 = value, esi = decimals (0..15)
; The result is exact for up to 4 decimals. Values of 2^63 / 10^N and more fall back to
; the shortest digits followed by zeros.
FUNC buf_f64_fixed
    ENTER 48
    mov rbx, rdi
    mov r12d, esi
    movsd [L(0)], xmm0
    movq rax, xmm0
    mov rcx, rax
    shr rcx, 52
    and ecx, 0x7ff
    cmp ecx, 0x7ff
    je .plain
    test rax, rax
    jns .magnitude
    mov esi, '-'
    call buf_byte
.magnitude:
    fld qword [L(0)]
    fabs
    lea rcx, [pow10_u64]
    fild qword [rcx + r12 * 8]
    fmulp
    frndint                         ; round half to even
    fld tword [f80_2p63]
    fcomip st0, st1
    jbe .large
    fistp qword [L(8)]
    lea rdi, [L(16)]
    mov rsi, [L(8)]
    call u64_text
    test r12d, r12d
    jz .whole
    mov rdi, rbx
    mov rsi, rax
    mov ecx, r12d
    neg rcx
    call put_point
    LEAVE
.whole:
    mov rdi, rbx
    mov rsi, rax
    call buf_append
    LEAVE
.large:
    fstp st0
    movsd xmm0, [L(0)]
    andpd xmm0, [f64_abs_mask]
    mov rdi, rbx
    call buf_f64
    test r12d, r12d
    jz .out
    mov rdi, rbx
    mov esi, '.'
    call buf_byte
    mov rdi, rbx
    mov esi, '0'
    mov edx, r12d
    call buf_fill
.out:
    LEAVE
.plain:
    mov rdi, rbx
    call buf_f64
    LEAVE

section .rodata
align 16
f64_abs_mask: dq 0x7fffffffffffffff, 0
log10_2:      dq 0.30102999566398114
f347:         dq 347.0
