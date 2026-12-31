; Terminal interface: cell widths, grapheme clusters, cleaning of outside text and word
; wrapping. Specification: width.rs, wrap.rs.
%include "inc/typo.inc"
HOT
%include "src/tui.inc"

section .rodata
%include "src/tui_width.inc"

section .text

; in_table: binary search.  in edi = code point, rsi = table, rdx = rows  out eax = 1 / 0
; clobbers rcx, r8, r9
PRIV in_table
    xor eax, eax
    xor ecx, ecx                    ; low
.next:
    cmp rcx, rdx
    jae .done
    lea r8, [rcx + rdx]
    shr r8, 1
    cmp edi, [rsi + r8 * 8]
    jb .lower
    cmp edi, [rsi + r8 * 8 + 4]
    ja .higher
    mov eax, 1
.done:
    ret
.lower:
    mov rdx, r8
    jmp .next
.higher:
    lea rcx, [r8 + 1]
    jmp .next

; cp_width: cells of one character.  in edi = code point  out eax = 0..3
; clobbers rcx, rdx, rsi, r8, r9
PRIV cp_width
    cmp edi, 32
    jb .zero
    cmp edi, 127
    jb .one
    cmp edi, 160
    jb .zero
    lea rsi, [tw_zero]
    mov edx, tw_zero_n
    call in_table
    test eax, eax
    jnz .zero
    lea rsi, [tw_two]
    mov edx, tw_two_n
    call in_table
    test eax, eax
    jnz .two
    lea rsi, [tw_three]
    mov edx, tw_three_n
    call in_table
    test eax, eax
    jnz .three
.one:
    mov eax, 1
    ret
.two:
    mov eax, 2
    ret
.three:
    mov eax, 3
    ret
.zero:
    xor eax, eax
    ret

; tui_cluster: the grapheme cluster at the start of a text (combining marks, variation
; selectors, ZWJ sequences, skin tones, flags, Hangul jamo) and its width in cells.
; in  rdi = pointer, rsi = end (rdi < rsi)
; out rax = bytes, edx = width, ecx = first code point
FUNC tui_cluster
    ENTER 32
    mov rbx, rdi                    ; start
    mov r12, rsi                    ; end
    movzx eax, byte [rdi]
    cmp al, 0x7f
    jae .slow
    cmp al, 32
    jb .slow
    lea rcx, [rdi + 1]
    cmp rcx, rsi
    jae .ascii
    cmp byte [rcx], 0x80            ; followed by ASCII: nothing can join it
    jae .slow
.ascii:
    mov ecx, eax
    mov eax, 1
    mov edx, 1
    LEAVE
.slow:
    cmp al, 9
    jne .decode
    mov eax, 1
    mov edx, 3
    mov ecx, 9
    LEAVE
.decode:
    mov rdi, rbx
    mov rsi, r12
    call utf8_decode
    mov r13d, eax                   ; first code point
    lea r14, [rbx + rdx]            ; position
    mov edi, eax
    call cp_width
    mov r15d, eax                   ; width
    cmp r13d, 32
    jb .out
    ; an isolated regional indicator takes two cells, a pair is one flag
    lea eax, [r13 - 0x1f1e6]
    cmp eax, 25
    ja .joins
    mov r15d, 2
    cmp r14, r12
    jae .out
    mov rdi, r14
    mov rsi, r12
    call utf8_decode
    sub eax, 0x1f1e6
    cmp eax, 25
    ja .joins
    add r14, rdx
    jmp .out
.joins:
    cmp r14, r12
    jae .out
    cmp byte [r14], 0x80
    jb .out
    mov rdi, r14
    mov rsi, r12
    call utf8_decode
    mov [L(0)], rax
    mov [L(8)], rdx
    cmp eax, 0x200d                 ; zero width joiner: takes the next one along
    jne .not_zwj
    add r14, rdx
    cmp r14, r12
    jae .out
    mov rdi, r14
    mov rsi, r12
    call utf8_decode
    add r14, rdx
    cmp r15d, 2
    jae .joins
    mov edi, eax
    call cp_width
    cmp eax, 2
    jne .joins
    mov r15d, 2
    jmp .joins
.not_zwj:
    cmp eax, 0xfe0f                 ; emoji presentation
    jne .not_vs
    cmp r13d, 0x203c
    jb .take
    mov r15d, 2
    jmp .take
.not_vs:
    lea ecx, [rax - 0x1f3fb]        ; skin tone
    cmp ecx, 4
    jbe .take
    lea ecx, [rax - 0x1160]         ; Hangul vowels and finals join a lead
    cmp ecx, 0x1ff - 0x160
    jbe .take
    cmp eax, 0xa0
    jb .out
    mov edi, eax
    lea rsi, [tw_marks]
    mov edx, tw_marks_n
    call in_table
    mov [L(16)], rax
    mov rdi, [L(0)]
    call cp_width
    test eax, eax
    jz .zero_width
    cmp qword [L(16)], 0
    je .out
    ; a spacing mark with a width of its own starts a new cluster
    jmp .out
.zero_width:
    mov rax, [L(16)]
    add r15d, eax                   ; terminals give a trailing spacing mark a cell
.take:
    add r14, [L(8)]
    jmp .joins
.out:
    mov rax, r14
    sub rax, rbx
    mov edx, r15d
    mov ecx, r13d
    LEAVE

; tui_text_width: cells a UTF-8 text takes; escape sequences count nothing.
; in  rdi, rsi = text       out rax = cells
FUNC tui_text_width
    ENTER
    mov rbx, rdi
    lea r12, [rdi + rsi]
    xor r13d, r13d
.next:
    cmp rbx, r12
    jae .done
    cmp byte [rbx], 27
    je .escape
    mov rdi, rbx
    mov rsi, r12
    call tui_cluster
    add rbx, rax
    add r13, rdx
    jmp .next
.escape:
    mov rdi, rbx
    mov rsi, r12
    call escape_len
    add rbx, rax
    jmp .next
.done:
    mov rax, r13
    LEAVE

; escape_len: length of the escape sequence at rdi (rsi = end), at least 1.
; clobbers rcx, rdx
PRIV escape_len
    lea rcx, [rdi + 1]
    cmp rcx, rsi
    jae .one
    mov al, [rcx]
    inc rcx
    cmp al, '['
    je .csi
    cmp al, ']'
    je .string
    cmp al, '_'
    je .string
    cmp al, 'P'
    je .string
    jmp .done                       ; a two byte sequence
.csi:
    cmp rcx, rsi
    jae .done
    mov al, [rcx]
    inc rcx
    cmp al, 0x40
    jb .csi
    jmp .done
.string:
    cmp rcx, rsi
    jae .done
    mov al, [rcx]
    inc rcx
    cmp al, 7
    je .done
    cmp al, 27
    jne .string
    cmp rcx, rsi
    jae .done
    inc rcx                         ; the backslash of ST
.done:
    mov rax, rcx
    sub rax, rdi
    ret
.one:
    mov eax, 1
    ret

; tui_clean: append text from outside so that it cannot drive the terminal: escape
; sequences and control characters are dropped, a tab becomes three spaces, CR and CRLF
; become newlines, invalid UTF-8 becomes U+FFFD.
; in  rdi = BUF*, rsi, rdx = text
FUNC tui_clean
    ENTER 16
    mov r14, rdi
    mov rbx, rsi
    lea r12, [rsi + rdx]
.next:
    cmp rbx, r12
    jae .done
    movzx eax, byte [rbx]
    cmp al, 0x80
    jae .wide
    inc rbx
    cmp al, 127
    je .next
    cmp al, 32
    jae .put
    cmp al, 10
    je .put
    cmp al, 9
    je .tab
    cmp al, 13
    je .cr
    cmp al, 27
    jne .next
    lea rdi, [rbx - 1]
    mov rsi, r12
    call escape_len
    lea rbx, [rbx + rax - 1]
    jmp .next
.cr:
    cmp rbx, r12
    jae .newline
    cmp byte [rbx], 10
    je .next
.newline:
    mov eax, 10
.put:
    mov rdi, r14
    mov esi, eax
    call buf_byte
    jmp .next
.tab:
    mov rdi, r14
    mov esi, ' '
    mov edx, 3
    call buf_fill
    jmp .next
.wide:
    mov rdi, rbx
    mov rsi, r12
    call utf8_decode
    add rbx, rdx
    cmp eax, 0xa0                   ; C1 controls drive terminals too
    jb .next
    mov rdi, r14
    mov esi, eax
    call buf_char
    jmp .next
.done:
    LEAVE

; cjk: may a line break on both sides of this character?  in edi = code point  out eax
PRIV cjk
    xor eax, eax
    cmp edi, 0x1100
    jb .no
    cmp edi, 0x11ff
    jbe .yes
    cmp edi, 0x2e80
    jb .no
    cmp edi, 0x9fff
    jbe .yes
    cmp edi, 0xac00
    jb .no
    cmp edi, 0xd7ff
    jbe .yes
    cmp edi, 0xf900
    jb .no
    cmp edi, 0xfaff
    jbe .yes
    cmp edi, 0x20000
    jb .no
    cmp edi, 0x3ffff
    jbe .yes
.no:
    ret
.yes:
    inc eax
    ret

; tui_wrap: word wrap as wrapTextWithAnsi does for plain text. Appends every row to a
; buffer as prefix, text, padding, suffix, '\n'.
; in  rdi = WRAP*
FUNC tui_wrap
    ENTER 64
%define LN_END   L(0)          ; end of the current input line
%define ROW      L(8)          ; start of the current row
%define ROWW     L(16)         ; its width
%define TEND     L(24)         ; end of the token
%define TW       L(32)         ; its width
%define ALL_END  L(40)
    mov r15, rdi
    mov rbx, [r15 + WRAP.text + STR.ptr]
    mov rax, [r15 + WRAP.text + STR.len]
    add rax, rbx
    mov [ALL_END], rax
.line:
    mov rdi, rbx
    mov rsi, [ALL_END]
    sub rsi, rbx
    mov dl, 10
    call str_find_byte
    cmp rax, -1
    jne .cut
    mov rax, [ALL_END]
    sub rax, rbx
.cut:
    add rax, rbx
    mov [LN_END], rax
    mov [ROW], rbx
    mov qword [ROWW], 0
.token:
    cmp rbx, [LN_END]
    jae .line_done
    ; measure the token at rbx: a run of spaces, one CJK cluster, or a word
    mov r12, rbx                    ; scan
    xor r13d, r13d                  ; width
    cmp byte [rbx], ' '
    jne .word
.spaces:
    inc r12
    inc r13
    cmp r12, [LN_END]
    jae .have
    cmp byte [r12], ' '
    je .spaces
    jmp .have
.word:
    cmp r12, [LN_END]
    jae .have
    cmp byte [r12], ' '
    je .have
    mov rdi, r12
    mov rsi, [LN_END]
    call tui_cluster
    mov r14, rax
    mov [L(48)], rdx
    mov edi, ecx
    call cjk
    test eax, eax
    jz .part
    cmp r12, rbx
    jne .have                       ; the word ends before the CJK character
    add r12, r14
    add r13, [L(48)]
    jmp .have
.part:
    add r12, r14
    add r13, [L(48)]
    jmp .word
.have:
    mov [TEND], r12
    mov [TW], r13
    cmp byte [rbx], ' '
    je .fit
    cmp r13, [r15 + WRAP.width]
    jbe .fit
    ; a word longer than a row: end the row, then break it by clusters
    cmp qword [ROWW], 0
    je .chop_start
    mov rsi, [ROW]
    mov rdx, rbx
    call emit
.chop_start:
    mov [ROW], rbx
    mov qword [ROWW], 0
.chop:
    cmp rbx, [TEND]
    jae .token
    mov rdi, rbx
    mov rsi, [TEND]
    call tui_cluster
    mov r14, rax
    mov r13, rdx
    mov rax, [ROWW]
    add rax, r13
    cmp rax, [r15 + WRAP.width]
    jbe .chop_add
    cmp qword [ROWW], 0
    je .chop_add                    ; one cluster wider than the row stays alone
    mov rsi, [ROW]
    mov rdx, rbx
    call emit
    mov [ROW], rbx
    mov qword [ROWW], 0
.chop_add:
    add [ROWW], r13
    add rbx, r14
    jmp .chop
.fit:
    mov rax, [ROWW]
    add rax, [TW]
    cmp rax, [r15 + WRAP.width]
    jbe .add
    cmp qword [ROWW], 0
    je .add
    mov rsi, [ROW]
    mov rdx, rbx
    call emit
    mov qword [ROWW], 0
    cmp byte [rbx], ' '
    jne .fresh
    mov rbx, [TEND]                 ; spaces at a break are dropped
    mov [ROW], rbx
    jmp .token
.fresh:
    mov [ROW], rbx
.add:
    mov rax, [TW]
    add [ROWW], rax
    mov rbx, [TEND]
    jmp .token
.line_done:
    mov rsi, [ROW]
    mov rdx, rbx
    call emit
    cmp rbx, [ALL_END]
    jae .done
    inc rbx                         ; the newline
    jmp .line
.done:
    LEAVE

; emit: one row.  in r15 = WRAP*, rsi = start, rdx = end of its text. Uses the frame of
; tui_wrap only through r15; keeps rbx.
PRIV emit
    ENTER
    mov r12, rsi
    mov r13, rdx
.trim:
    cmp r13, r12
    jbe .trimmed
    cmp byte [r13 - 1], ' '
    jne .trimmed
    dec r13
    jmp .trim
.trimmed:
    mov r14, [r15 + WRAP.out]
    lea rax, [r15 + WRAP.first]
    lea rcx, [r15 + WRAP.rest]
    cmp qword [r15 + WRAP.count], 0
    cmovne rax, rcx
    mov rdi, r14
    mov rsi, [rax + STR.ptr]
    mov rdx, [rax + STR.len]
    call buf_append
    mov rdi, r14
    mov rsi, r12
    mov rdx, r13
    sub rdx, r12
    call buf_append
    cmp qword [r15 + WRAP.pad], 0
    je .suffix
    mov rdi, r12
    mov rsi, r13
    sub rsi, r12
    call tui_text_width
    mov rdx, [r15 + WRAP.width]
    sub rdx, rax
    jbe .suffix
    mov rdi, r14
    mov esi, ' '
    call buf_fill
.suffix:
    mov rdi, r14
    mov rsi, [r15 + WRAP.suffix + STR.ptr]
    mov rdx, [r15 + WRAP.suffix + STR.len]
    call buf_append
    mov rdi, r14
    mov esi, 10
    call buf_byte
    inc qword [r15 + WRAP.count]
    LEAVE
