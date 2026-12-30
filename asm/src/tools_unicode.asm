; Unicode for the tools: NFKC and NFD as the Rust crate unicode-normalization does them,
; White_Space, combining marks, lowercase, and the order `ls` sorts names in (an
; approximation of the root collation that the Rust version takes from ICU).
%include "src/tools.inc"

section .rodata
align 4
; ASCII punctuation and symbols in root collation order
; signs in the order the collation gives them, the currency signs apart: these come after
; all other symbols and before the digits
align 4
sign_order:
    dd 0x203e, 0x5f, 0x2017, 0x2d, 0x2010, 0x2012, 0x2013, 0x2014, 0x2015, 0x2c
    dd 0x3b, 0x3a, 0x203c, 0x21, 0xa1, 0x3f, 0xbf, 0x203d, 0x2026, 0x2025
    dd 0x2e, 0xb7, 0x27, 0x2039, 0x203a, 0x22, 0xab, 0xbb, 0x28, 0x29
    dd 0x5b, 0x5d, 0x7b, 0x7d, 0x2016, 0xa7, 0xb6, 0x40, 0x2a, 0x5c
    dd 0x26, 0x23, 0x25, 0x2030, 0x2031, 0x2020, 0x2021, 0x2022, 0x2023, 0x2027
    dd 0x2043, 0x2034, 0x2033, 0x2032, 0x2037, 0x2036, 0x2035, 0x2038, 0x203b, 0x203f
    dd 0x2040, 0x2041, 0x2042, 0x60, 0xb4, 0x5e, 0xaf, 0xa8, 0xb8, 0xb0
    dd 0xa9, 0xae, 0x2b, 0xb1, 0xf7, 0xd7, 0x3c, 0x3d, 0x3e, 0xac
    dd 0x7c, 0xa6, 0x7e, 0x2044
SIGN_N equ ($ - sign_order) / 4
money_order:
    dd 0xa4, 0xa2, 0x24, 0xa3, 0xa5, 0x20ac
MONEY_N equ ($ - money_order) / 4
; signs that only differ from another one at a later level: sign, the sign it reads as
variants:
    dd 0x2011, 0x2010,  0x2024, 0x2E,    0x2018, 0x27,    0x2019, 0x27,    0x201A, 0x27
    dd 0x201B, 0x27,    0x201C, 0x22,    0x201D, 0x22,    0x201E, 0x22,    0x201F, 0x22
VARIANT_N equ ($ - variants) / 8
; characters read as two or three others: character, then up to three (0 ends)
expansions:
    dd 0xDF, 's', 's', 0,      0xE6, 'a', 'e', 0,      0x153, 'o', 'e', 0
    dd 0xBC, '1', 0x2044, '4', 0xBD, '1', 0x2044, '2', 0xBE, '3', 0x2044, '4'
    dd 0xB9, '1', 0, 0,        0xB2, '2', 0, 0,        0xB3, '3', 0, 0
    dd 0xAA, 'a', 0, 0,        0xBA, 'o', 0, 0,        0x17F, 's', 0, 0
    dd 0x133, 'i', 'j', 0,    0x140, 'l', 0xB7, 0,    0x2116, 'n', 'o', 0,     0x2122, 't', 'm', 0
EXPANSION_N equ ($ - expansions) / 16
; combining marks with a fixed rank among the secondary weights, lightest first
align 4
mark_order:  dd 0x301, 0x300, 0x306, 0x302, 0x30C, 0x30A, 0x30D, 0x308, 0x344, 0x30B
             dd 0x303, 0x307, 0x338, 0x327, 0x328, 0x304
MARK_ORDER_N equ ($ - mark_order) / 4
; letters that have no decomposition: code point, base letter, how (0: variant after the
; base letter, 1: the base letter with a secondary difference)
align 4
odd_letters:
    dd 0xF0, 'd', 0,   0xF8, 'o', 1,   0xFE, 'z', 0,   0x111, 'd', 1
    dd 0x127, 'h', 1,  0x131, 'i', 0,  0x142, 'l', 1,  0x14B, 'n', 0,  0x167, 't', 1,  0x138, 'k', 0
ODD_N equ ($ - odd_letters) / 12

section .bss
alignb 8
work:       resb BUF_size          ; normalize's code points
key_nfd:    resb BUF_size
key_second: resb BUF_size

section .text

; table_find: binary search of rows of dwords sorted by their first one.
; in  rdi = table, esi = rows, edx = bytes per row, ecx = key
; out rax = the last row whose first dword is <= key, or 0        keeps rdi..r9 but rax
PRIV table_find
    push r10
    push r11
    push r8
    xor r8d, r8d                    ; low
    mov r10d, esi                   ; high (exclusive)
    xor eax, eax
.next:
    cmp r8d, r10d
    jae .out
    mov r11d, r8d
    add r11d, r10d
    shr r11d, 1
    push r11
    imul r11d, edx
    cmp [rdi + r11], ecx
    ja .high
    lea rax, [rdi + r11]
    pop r11
    lea r8d, [r11 + 1]
    jmp .next
.high:
    pop r10
    jmp .next
.out:
    pop r8
    pop r11
    pop r10
    ret

; in_ranges: in rdi = table of {lo, hi}, esi = rows, ecx = code point   out eax = 1 / 0
PRIV in_ranges
    mov edx, 8
    call table_find
    test rax, rax
    jz .out
    cmp ecx, [rax + 4]
    mov eax, 0
    seta al
    xor eax, 1
.out:
    ret

; tool_is_mark: a combining mark (general category M)?  in edi = code point  out eax
FUNC tool_is_mark
    mov ecx, edi
    xor eax, eax
    cmp ecx, 0x300
    jb .out
    lea rdi, [tbl_mark]
    mov esi, [tbl_mark_n]
    call in_ranges
.out:
    ret

; tool_is_white: Rust's char::is_whitespace.  in edi = code point  out eax = 1 / 0
FUNC tool_is_white
    mov eax, 1
    cmp edi, ' '
    je .yes
    lea ecx, [rdi - 9]
    cmp ecx, 4
    jbe .yes
    cmp edi, 0x85
    jb .no
    je .yes
    cmp edi, 0xA0
    je .yes
    cmp edi, 0x1680
    je .yes
    lea ecx, [rdi - 0x2000]
    cmp ecx, 10
    jbe .yes
    cmp edi, 0x2028
    je .yes
    cmp edi, 0x2029
    je .yes
    cmp edi, 0x202F
    je .yes
    cmp edi, 0x205F
    je .yes
    cmp edi, 0x3000
    je .yes
.no:
    xor eax, eax
.yes:
    ret

; ccc: canonical combining class.  in edi = code point  out eax
PRIV ccc
    xor eax, eax
    cmp edi, 0x300
    jb .out
    mov ecx, edi
    lea rdi, [tbl_ccc]
    mov esi, [tbl_ccc_n]
    mov edx, 8
    call table_find
    test rax, rax
    jz .out
    cmp [rax], ecx
    mov edi, ecx
    jne .zero
    mov eax, [rax + 4]
.out:
    ret
.zero:
    xor eax, eax
    ret

; push32: append a dword.  in rbx = BUF*, eax = value
PRIV push32
    push rax
    mov rdi, rbx
    mov rsi, rsp
    mov edx, 4
    call buf_append
    pop rax
    ret

; decompose: append the full decomposition of one character as dwords.
; in  rbx = BUF*, r12d = code point, r13d = 1 for compatibility
PRIV decompose
    sub rsp, 8
    mov eax, r12d
    cmp eax, 0xA0
    jb .self
    sub eax, 0xAC00                 ; Hangul syllables are computed
    cmp eax, 11172
    jae .table
    xor edx, edx
    mov ecx, 28
    div ecx
    mov r14d, edx                   ; trailing consonant
    xor edx, edx
    mov ecx, 21
    div ecx
    mov r15d, edx                   ; vowel
    add eax, 0x1100
    call push32
    lea eax, [r15 + 0x1161]
    call push32
    test r14d, r14d
    jz .done
    lea eax, [r14 + 0x11A7]
    call push32
    jmp .done
.table:
    mov ecx, r12d
    lea rdi, [tbl_canon]
    mov esi, [tbl_canon_n]
    mov edx, 8
    call table_find
    test rax, rax
    jz .compat
    cmp [rax], r12d
    je .found
.compat:
    test r13d, r13d
    jz .self
    mov ecx, r12d
    lea rdi, [tbl_compat]
    mov esi, [tbl_compat_n]
    mov edx, 8
    call table_find
    test rax, rax
    jz .self
    cmp [rax], r12d
    jne .self
.found:
    mov eax, [rax + 4]
    mov r14d, eax
    and r14d, 0xffffff              ; offset
    shr eax, 24
    mov r15d, eax                   ; count
.copy:
    test r15d, r15d
    jz .done
    lea rax, [tbl_chars]
    mov eax, [rax + r14 * 4]
    call push32
    inc r14d
    dec r15d
    jmp .copy
.self:
    mov eax, r12d
    call push32
.done:
    add rsp, 8
    ret

; compose_pair: in edi = first, esi = second   out eax = composite, or 0
PRIV compose_pair
    lea eax, [rdi - 0x1100]         ; Hangul: leading + vowel
    cmp eax, 19
    jae .lv
    lea edx, [rsi - 0x1161]
    cmp edx, 21
    jae .table
    imul eax, eax, 21
    add eax, edx
    imul eax, eax, 28
    add eax, 0xAC00
    ret
.lv:
    lea eax, [rdi - 0xAC00]         ; syllable without trailing consonant + trailing
    cmp eax, 11172
    jae .table
    lea edx, [rsi - 0x11A8]
    cmp edx, 27
    jae .table
    xor edx, edx
    mov ecx, 28
    div ecx
    test edx, edx
    jnz .table
    lea eax, [rdi + rsi - 0x11A7]
    ret
.table:
    mov eax, edi
    shl rax, 32
    mov ecx, esi
    or rax, rcx                     ; key
    xor r8d, r8d
    mov r9d, [tbl_comp_n]
    lea r10, [tbl_comp]
.next:
    cmp r8d, r9d
    jae .none
    lea ecx, [r8 + r9]
    shr ecx, 1
    imul edx, ecx, 12
    mov r11, [r10 + rdx]
    rol r11, 32                     ; first dword is the high half
    cmp r11, rax
    je .hit
    ja .high
    lea r8d, [rcx + 1]
    jmp .next
.high:
    mov r9d, ecx
    jmp .next
.hit:
    mov eax, [r10 + rdx + 8]
    ret
.none:
    xor eax, eax
    ret

; normalize: in rdi = BUF* out, rsi, rdx = UTF-8, ecx = 1 compatibility, r8d = 1 compose
PRIV normalize
    ENTER 80
    mov [L(0)], rdi
    mov r14, rsi
    mov r15, rsi
    add r15, rdx
    mov r13d, ecx
    mov [L(8)], r8
    lea rbx, [work]                 ; BUF of dwords, kept from call to call
    mov qword [rbx + BUF.len], 0
.decode:
    cmp r14, r15
    jae .decoded
    mov rdi, r14
    mov rsi, r15
    call utf8_decode
    add r14, rdx
    mov r12d, eax
    push r14
    push r15
    call decompose
    pop r15
    pop r14
    jmp .decode
.decoded:
    ; canonical order: stable insertion sort of each run of non-starters
    mov r12, [rbx + BUF.ptr]
    mov r13, [rbx + BUF.len]
    shr r13, 2
    mov r14d, 1
.sort:
    cmp r14, r13
    jae .sorted
    mov edi, [r12 + r14 * 4]
    call ccc
    test eax, eax
    jz .sort_next
    mov [L(40)], rax                ; class of the moving one
    mov r15, r14
.shift:
    test r15, r15
    jz .sort_next
    mov edi, [r12 + r15 * 4 - 4]
    call ccc
    cmp rax, [L(40)]
    jbe .sort_next
    mov eax, [r12 + r15 * 4 - 4]
    mov ecx, [r12 + r15 * 4]
    mov [r12 + r15 * 4 - 4], ecx
    mov [r12 + r15 * 4], eax
    dec r15
    jmp .shift
.sort_next:
    inc r14
    jmp .sort
.sorted:
    cmp qword [L(8)], 0
    je .write
    test r13, r13
    jz .write
    mov edi, [r12]
    call ccc
    mov qword [L(40)], 0            ; class of the last one kept
    test eax, eax
    jz .first
    mov qword [L(40)], 256
.first:
    mov qword [L(48)], 0            ; index of the starter
    mov r14d, 1                     ; read
    mov r15d, 1                     ; kept
.compose:
    cmp r14, r13
    jae .composed
    mov edi, [r12 + r14 * 4]
    call ccc
    mov [L(56)], rax
    mov rax, [L(48)]
    mov edi, [r12 + rax * 4]
    mov esi, [r12 + r14 * 4]
    call compose_pair
    test eax, eax
    jz .keep
    cmp qword [L(40)], 0
    je .merge
    mov rcx, [L(56)]
    cmp [L(40)], rcx
    jae .keep
.merge:
    mov rcx, [L(48)]
    mov [r12 + rcx * 4], eax
    inc r14
    jmp .compose
.keep:
    mov rax, [L(56)]
    test rax, rax
    jnz .nonstarter
    mov [L(48)], r15
.nonstarter:
    mov [L(40)], rax
    mov eax, [r12 + r14 * 4]
    mov [r12 + r15 * 4], eax
    inc r15
    inc r14
    jmp .compose
.composed:
    mov r13, r15
.write:
    xor r14d, r14d
.out_char:
    cmp r14, r13
    jae .done
    mov rdi, [L(0)]
    mov esi, [r12 + r14 * 4]
    call buf_char
    inc r14
    jmp .out_char
.done:
    lea rdi, [work]
    call tool_scratch_done
    LEAVE

; tool_scratch_done: empty a buffer that is used again and again; the memory is kept unless
; it grew large (making and freeing a buffer costs two system calls).  in rdi = BUF*
FUNC tool_scratch_done
    cmp qword [rdi + BUF.cap], 65536
    ja buf_free
    mov qword [rdi + BUF.len], 0
    ret

; tool_nfkc: append the NFKC form.  in rdi = BUF*, rsi, rdx = UTF-8
FUNC tool_nfkc
    mov ecx, 1
    mov r8d, 1
    jmp normalize

; tool_nfd: append the NFD form.  in rdi = BUF*, rsi, rdx = UTF-8
FUNC tool_nfd
    xor ecx, ecx
    xor r8d, r8d
    jmp normalize

; tool_nfkc_last: the last character of the NFKC form.
; in  rdi, rsi = UTF-8      out eax = code point, or -1 when there is none
FUNC tool_nfkc_last
    ENTER 32
    mov r14, rdi
    mov r15, rsi
    xor eax, eax
    mov [L(0)], rax
    mov [L(8)], rax
    mov [L(16)], rax
    lea rdi, [L(0)]
    mov rsi, r14
    mov rdx, r15
    call tool_nfkc
    mov rbx, -1
    mov rax, [L(8)]
    test rax, rax
    jz .out
    mov rdi, [L(0)]
    lea rsi, [rdi + rax]
    lea rdi, [rsi - 1]
.back:
    mov al, [rdi]
    and al, 0xC0
    cmp al, 0x80
    jne .at
    dec rdi
    jmp .back
.at:
    call utf8_decode
    mov ebx, eax
.out:
    lea rdi, [L(0)]
    call buf_free
    mov rax, rbx
    LEAVE

; lower_char: in ecx = code point   out eax = its lowercase mapping
PRIV lower_char
    mov eax, ecx
    cmp ecx, 128
    jae .table
    lea edx, [rcx - 'A']
    cmp edx, 26
    jae .out
    add eax, 32
.out:
    ret
.table:
    push rdi
    push rsi
    lea rdi, [tbl_lower]
    mov esi, [tbl_lower_n]
    mov edx, 8
    call table_find
    pop rsi
    pop rdi
    test rax, rax
    jz .same
    cmp [rax], ecx
    jne .same
    mov eax, [rax + 4]
    ret
.same:
    mov eax, ecx
    ret

; tool_lower: append the lowercase form.  in rdi = BUF*, rsi, rdx = UTF-8
FUNC tool_lower
    ENTER
    mov rbx, rdi
    mov r12, rsi
    lea r13, [rsi + rdx]
.next:
    cmp r12, r13
    jae .out
    mov rdi, r12
    mov rsi, r13
    call utf8_decode
    add r12, rdx
    mov ecx, eax
    call lower_char
    mov rdi, rbx
    mov esi, eax
    call buf_char
    jmp .next
.out:
    LEAVE

; weight: append a primary weight as three bytes.  in rbx = BUF*, eax = weight
PRIV weight
    bswap eax
    shr eax, 8
    push rax
    mov rdi, rbx
    mov rsi, rsp
    mov edx, 3
    call buf_append
    pop rax
    ret

; position: index of edi in a table of dwords.  in rsi = table, edx = count
; out eax = index, or -1 (flags set from it)
PRIV position
    xor eax, eax
.next:
    cmp [rsi + rax * 4], edi
    je .out
    inc eax
    cmp eax, edx
    jb .next
    mov eax, -1
.out:
    test eax, eax
    ret

; sign_weight: the primary weight of a sign or ASCII control.  in edi = code point
; out eax
PRIV sign_weight
    lea rsi, [money_order]
    mov edx, MONEY_N
    call position
    js .sign
    add eax, 0x1F0000
    ret
.sign:
    lea rsi, [sign_order]
    mov edx, SIGN_N
    call position
    js .unknown
    shl eax, 4
    add eax, 0x020000
    ret
.unknown:
    lea eax, [rdi + 0x100000]
    ret

; tool_coll_key: append a key whose byte order is the order of `ls`: the primary weights
; of every character, three zero bytes, then the secondary weights.
; in  rdi = BUF* out, rsi, rdx = name (lowercased UTF-8)
FUNC tool_coll_key
    ENTER 80
    mov rbx, rdi
    mov qword [key_nfd + BUF.len], 0
    mov qword [key_second + BUF.len], 0
    lea rdi, [key_nfd]
    call tool_nfd
    mov r12, [key_nfd + BUF.ptr]
    mov r13, r12
    add r13, [key_nfd + BUF.len]
.next:
    cmp r12, r13
    jae .done
    mov rdi, r12
    mov rsi, r13
    call utf8_decode
    add r12, rdx
    mov r14d, eax
    mov edi, eax
    call tool_is_mark
    test eax, eax
    jz .base
    ; a mark only counts at the second level
    xor ecx, ecx
    lea rax, [mark_order]
.rank:
    cmp [rax + rcx * 4], r14d
    je .ranked
    inc ecx
    cmp ecx, MARK_ORDER_N
    jb .rank
    mov ecx, r14d
    and ecx, 0x7F
    add ecx, MARK_ORDER_N
.ranked:
    lea esi, [rcx + 0x22]
    lea rdi, [key_second]
    call buf_byte
    jmp .next
.base:
    cmp r14d, 9
    jb .next                        ; other controls are ignored
    cmp r14d, 13
    jbe .space
    cmp r14d, ' '
    jb .next
    je .space
    cmp r14d, 127
    je .next
    ja .wide
    mov eax, r14d
    lea ecx, [rax - '0']
    cmp ecx, 10
    jb .digit
    mov ecx, eax
    or ecx, 32
    sub ecx, 'a'
    cmp ecx, 26
    jb .latin
    mov edi, r14d
    call sign_weight
    jmp .emit
.space:
    lea eax, [r14 + 0x010000]
    jmp .emit
.digit:
    shl ecx, 4
    lea eax, [rcx + 0x200000]
    jmp .emit
.latin:
    shl ecx, 4
    lea eax, [rcx + 0x300000]
    jmp .emit
.wide:
    cmp r14d, 0xA0
    je .space
    lea rax, [variants]
    xor ecx, ecx
.variant:
    cmp [rax + rcx * 8], r14d
    jne .variant_next
    mov r15d, ecx
    mov edi, [rax + rcx * 8 + 4]
    call sign_weight
    call weight
    lea rdi, [key_second]
    lea esi, [r15 + 0x23]
    call buf_byte
    jmp .next
.variant_next:
    inc ecx
    cmp ecx, VARIANT_N
    jb .variant
    lea r15, [expansions]
.expansion:
    cmp [r15], r14d
    je .expand
    add r15, 16
    lea rax, [expansions + EXPANSION_N * 16]
    cmp r15, rax
    jb .expansion
    jmp .odd
.expand:
    mov r14d, 4                     ; offset of the next character
.part:
    mov eax, [r15 + r14]
    test eax, eax
    jz .next
    lea ecx, [rax - '0']
    cmp ecx, 10
    jb .part_digit
    lea ecx, [rax - 'a']
    cmp ecx, 26
    jb .part_latin
    mov edi, eax
    call sign_weight
    jmp .part_put
.part_digit:
    shl ecx, 4
    lea eax, [rcx + 0x200000]
    jmp .part_put
.part_latin:
    shl ecx, 4
    lea eax, [rcx + 0x300000]
.part_put:
    call weight
    lea rdi, [key_second]
    mov esi, 0x21
    call buf_byte
    add r14d, 4
    cmp r14d, 16
    jb .part
    jmp .next
.odd:
    lea rax, [odd_letters]
    xor ecx, ecx
.odd_next:
    cmp [rax], r14d
    je .odd_found
    add rax, 12
    inc ecx
    cmp ecx, ODD_N
    jb .odd_next
    mov edi, r14d
    lea rsi, [money_order]
    mov edx, MONEY_N
    call position
    jns .sign
    lea rsi, [sign_order]
    mov edx, SIGN_N
    call position
    jns .sign
    mov ecx, r14d
    lea rdi, [tbl_punct]
    mov esi, [tbl_punct_n]
    call in_ranges
    test eax, eax
    jz .other
    lea eax, [r14 + 0x100000]
    jmp .emit
.sign:
    mov edi, r14d
    call sign_weight
    jmp .emit
.other:
    lea eax, [r14 + 0x400000]
    jmp .emit
.odd_found:
    mov ecx, [rax + 4]
    sub ecx, 'a'
    shl ecx, 4
    cmp dword [rax + 8], 0
    lea eax, [rcx + 0x300000 + 8]
    je .emit
    lea eax, [rcx + 0x300000]
    call weight
    lea rdi, [key_second]
    mov esi, 0x20
    call buf_byte
    lea rdi, [key_second]
    mov esi, 0x22 + 12              ; like a solidus overlay
    call buf_byte
    jmp .next
.emit:
    call weight
    lea rdi, [key_second]
    mov esi, 0x20
    call buf_byte
    jmp .next
.done:
    xor eax, eax
    call weight
    mov rdi, rbx
    mov rsi, [key_second + BUF.ptr]
    mov rdx, [key_second + BUF.len]
    call buf_append
    lea rdi, [key_nfd]
    call tool_scratch_done
    lea rdi, [key_second]
    call tool_scratch_done
    LEAVE
