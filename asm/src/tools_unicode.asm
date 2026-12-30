; Unicode for the tools: NFKC and NFD as the Rust crate unicode-normalization does them,
; White_Space, combining marks, lowercase, and the order `ls` sorts names in (an
; approximation of the root collation that the Rust version takes from ICU).
%include "src/tools.inc"

section .rodata
align 4
; ASCII punctuation and symbols in root collation order
punct_order: db "_-,;:!?.'", '"', "()[]{}@*/\&#%`^+<=>|~", 0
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
    dd 0x127, 'h', 1,  0x131, 'i', 0,  0x142, 'l', 1,  0x14B, 'n', 0
ODD_N equ ($ - odd_letters) / 12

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
    lea rbx, [L(16)]                ; BUF of dwords
    xor eax, eax
    mov [rbx + BUF.ptr], rax
    mov [rbx + BUF.len], rax
    mov [rbx + BUF.cap], rax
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
    lea rdi, [L(16)]
    call buf_free
    LEAVE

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

; tool_coll_key: append a key whose byte order is the order of `ls`: the primary weights
; of every character, three zero bytes, then the secondary weights.
; in  rdi = BUF* out, rsi, rdx = name (lowercased UTF-8)
FUNC tool_coll_key
    ENTER 80
    mov rbx, rdi
    xor eax, eax
    mov [L(0)], rax                 ; BUF: NFD of the name
    mov [L(8)], rax
    mov [L(16)], rax
    mov [L(24)], rax                ; BUF: secondary weights
    mov [L(32)], rax
    mov [L(40)], rax
    lea rdi, [L(0)]
    call tool_nfd
    mov r12, [L(0)]
    mov r13, r12
    add r13, [L(8)]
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
    lea rdi, [L(24)]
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
    cmp r14d, '$'
    je .dollar
    mov eax, r14d
    lea ecx, [rax - '0']
    cmp ecx, 10
    jb .digit
    mov ecx, eax
    or ecx, 32
    sub ecx, 'a'
    cmp ecx, 26
    jb .latin
    lea rdi, [punct_order]
    xor ecx, ecx
.punct:
    cmp [rdi + rcx], r14b
    je .punct_found
    inc ecx
    cmp byte [rdi + rcx], 0
    jne .punct
.punct_found:
    shl ecx, 4
    lea eax, [rcx + 0x020000]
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
    ; currency signs come after every other sign and before the digits
.dollar:
    mov eax, 0x1F0002
    jmp .emit
.wide:
    mov eax, 0x1F0001               ; cent
    cmp r14d, 0xA2
    je .emit
    mov eax, 0x1F0000               ; the general currency sign
    cmp r14d, 0xA4
    je .emit
    mov eax, 0x1F0003               ; pound
    cmp r14d, 0xA3
    je .emit
    mov eax, 0x1F0004               ; yen
    cmp r14d, 0xA5
    je .emit
.quotes:
    lea ecx, [r14 - 0x20A0]
    cmp ecx, 0x20
    ja .not_money
    lea eax, [rcx + 0x1F0010]
    jmp .emit
.not_money:
    ; curly quotes are variants of the straight ones
    lea ecx, [r14 - 0x2018]
    cmp ecx, 3
    ja .double
    mov eax, 0x27
    jmp .variant
.double:
    lea ecx, [r14 - 0x201C]
    cmp ecx, 3
    ja .pairs
    mov eax, '"'
.variant:
    mov r15d, ecx                   ; which variant
    lea rdi, [punct_order]
    xor ecx, ecx
.same_quote:
    cmp [rdi + rcx], al
    je .quote_found
    inc ecx
    jmp .same_quote
.quote_found:
    shl ecx, 4
    lea eax, [rcx + 0x020000]
    call weight
    lea rdi, [L(24)]
    lea esi, [r15 + 0x23]
    call buf_byte
    jmp .next
    ; sharp s, ae and oe read as two letters
.pairs:
    mov r15d, 's' - 'a'
    mov ecx, 's' - 'a'
    cmp r14d, 0xDF
    je .pair
    mov r15d, 0
    mov ecx, 'e' - 'a'
    cmp r14d, 0xE6
    je .pair
    mov r15d, 'o' - 'a'
    cmp r14d, 0x153
    jne .odd
.pair:
    mov r14d, ecx                   ; second letter
    shl r15d, 4
    lea eax, [r15 + 0x300000]
    call weight
    lea rdi, [L(24)]
    mov esi, 0x21
    call buf_byte
    shl r14d, 4
    lea eax, [r14 + 0x300000]
    jmp .emit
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
    mov ecx, r14d
    lea rdi, [tbl_punct]
    mov esi, [tbl_punct_n]
    call in_ranges
    test eax, eax
    jz .other
    lea eax, [r14 + 0x100000]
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
    lea rdi, [L(24)]
    mov esi, 0x20
    call buf_byte
    lea rdi, [L(24)]
    mov esi, 0x22 + 12              ; like a solidus overlay
    call buf_byte
    jmp .next
.emit:
    call weight
    lea rdi, [L(24)]
    mov esi, 0x20
    call buf_byte
    jmp .next
.done:
    xor eax, eax
    call weight
    mov rdi, rbx
    mov rsi, [L(24)]
    mov rdx, [L(32)]
    call buf_append
    lea rdi, [L(0)]
    call buf_free
    lea rdi, [L(24)]
    call buf_free
    LEAVE
