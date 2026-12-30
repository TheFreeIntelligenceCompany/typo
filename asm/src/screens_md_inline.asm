; Module "screens": the inline part of Markdown (CommonMark, with the settings the Rust
; version gives pulldown_cmark) and the rewrites interactive/markdown.rs makes before it:
; bare links become links, a formula is left as it was written.
%include "inc/typo.inc"
%include "src/tui.inc"
%include "src/screens.inc"
API md_ref, md_printable_cp

struc TK
    .type   resq 1
    .ptr    resq 1                  ; in the source, or an offset in [store]
    .len    resq 1                  ; delimiter runs: the characters still unused
    .ch     resb 1                  ; delimiter runs: the character
    .open   resb 1                  ; may open
    .close  resb 1                  ; may close
    .image  resb 1
    .active resb 4
    .opens  resq 1                  ; a nibble per match, the outermost lowest
    .closes resq 1
    .orig   resq 1
endstruc
T_TEXT   equ 0
T_STORE  equ 1
T_CODE   equ 2
T_DELIM  equ 3
T_LINK   equ 4                      ; ptr, len: the address in [store]
T_LINKEND equ 5
MAX_BRACKETS equ 32

section .rodata
; name, then the code point
%macro ENT 2
    db %1, 0
    dd %2
%endmacro
entities:
    ENT "amp", '&'
    ENT "lt", '<'
    ENT "gt", '>'
    ENT "quot", '"'
    ENT "apos", 39
    ENT "nbsp", 0xa0
    ENT "copy", 0xa9
    ENT "reg", 0xae
    ENT "trade", 0x2122
    ENT "mdash", 0x2014
    ENT "ndash", 0x2013
    ENT "hellip", 0x2026
    ENT "lsquo", 0x2018
    ENT "rsquo", 0x2019
    ENT "ldquo", 0x201c
    ENT "rdquo", 0x201d
    ENT "larr", 0x2190
    ENT "rarr", 0x2192
    ENT "times", 0xd7
    ENT "divide", 0xf7
    ENT "plusmn", 0xb1
    ENT "middot", 0xb7
    ENT "bull", 0x2022
    ENT "deg", 0xb0
    ENT "le", 0x2264
    ENT "ge", 0x2265
    ENT "ne", 0x2260
    ENT "check", 0x2713
    ENT "sect", 0xa7
    ENT "euro", 0x20ac
    ENT "pound", 0xa3
    ENT "frac12", 0xbd
    db 0
align 4
punct_ranges:
    dd 0xa1, 0xa9, 0xab, 0xac, 0xae, 0xb1, 0xb4, 0xb4, 0xb6, 0xb8, 0xbb, 0xbb, 0xbf, 0xbf
    dd 0xd7, 0xd7, 0xf7, 0xf7, 0x2010, 0x2027, 0x2030, 0x205e, 0x20a0, 0x20c0
    dd 0x2190, 0x2bff, 0x3001, 0x303f, 0xfe30, 0xfe6b, 0xff01, 0xff0f, 0xff1a, 0xff20
    dd 0xff3b, 0xff40, 0xff5b, 0xff65, 0x1f300, 0x1faff, 0
math_signs: db "_^=+*/<>()[]|-", 0
; what ends a bare address, besides white space
url_stops: dd '<', '>', '"', 39, '`', 0x3002, 0x3001, 0xff0c, 0xff1b, 0xff1a, 0xff01, 0xff1f, 0

section .bss
alignb 16
toks:       resb BUF_size
store:      resb BUF_size
brackets:   resq MAX_BRACKETS       ; token numbers
starts:     resq MAX_BRACKETS       ; where the bracket's text starts in the source
depth:      resq 1
base:       resq 1                  ; the source
end_:       resq 1
run:        resq 1                  ; plain text not yet in a token
floor:      resq 6 * 3 * 2 / 2 + 8  ; openers_bottom

section .text

; ---- tokens ----

; new_token: in edi = type, rsi = ptr, rdx = len       out rax = TK*
PRIV new_token
    ENTER TK_size
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    lea rdi, [L(0)]
    mov esi, TK_size
    call mem_zero
    mov [L(TK.type)], rbx
    mov [L(TK.ptr)], r12
    mov [L(TK.len)], r13
    mov [L(TK.orig)], r13
    lea rdi, [toks]
    lea rsi, [L(0)]
    mov edx, TK_size
    call buf_append
    mov rax, [toks + BUF.ptr]
    add rax, [toks + BUF.len]
    sub rax, TK_size
    LEAVE

; flush_run: the plain text up to rdi becomes a token
PRIV flush_run
    ENTER
    mov rbx, rdi
    mov rsi, [run]
    mov rdx, rdi
    sub rdx, rsi
    jle .done
    mov edi, T_TEXT
    call new_token
.done:
    mov [run], rbx
    LEAVE

; stored: a token for the bytes put into [store] since offset rsi.  in edi = type
PRIV stored
    mov rdx, [store + BUF.len]
    sub rdx, rsi
    jmp new_token

; punct: in edi = code point      out eax = 1
PRIV punct
    cmp edi, 128
    jae .wide
    xor eax, eax
    lea ecx, [rdi - 33]
    cmp ecx, 126 - 33
    ja .no
    mov ecx, edi
    or ecx, 32
    sub ecx, 'a'
    cmp ecx, 25
    jbe .no
    lea ecx, [rdi - '0']
    cmp ecx, 9
    jbe .no
    mov eax, 1
.no:
    ret
.wide:
    lea rcx, [punct_ranges]
.next:
    xor eax, eax
    cmp dword [rcx], 0
    je .no
    cmp edi, [rcx]
    jb .no
    cmp edi, [rcx + 4]
    jbe .yes
    add rcx, 8
    jmp .next
.yes:
    mov eax, 1
    ret

; class: of the character at rdi (the end of the source counts as white space)
; out eax = 0 white space, 1 punctuation, 2 other
PRIV class
    ENTER
    cmp rdi, [base]
    jb .space
    cmp rdi, [end_]
    jae .space
    call lone_tilde
    test eax, eax
    jnz .other
    mov rsi, [end_]
    call utf8_decode
    mov ebx, eax
    mov edi, eax
    call char_is_js_space
    test eax, eax
    jnz .space
    mov edi, ebx
    call punct
    test eax, eax
    jz .other
    mov eax, 1
    LEAVE
.other:
    mov eax, 2
    LEAVE
.space:
    xor eax, eax
    LEAVE

; lone_tilde: a single "~" is an ordinary character, as the Rust version hides it from its
; parser.  in rdi = position inside the source     out eax = 1; rdi is kept
PRIV lone_tilde
    xor eax, eax
    cmp byte [rdi], '~'
    jne .no
    lea rcx, [rdi + 1]
    cmp rcx, [end_]
    jae .prev
    cmp byte [rcx], '~'
    je .no
.prev:
    cmp rdi, [base]
    jbe .yes
    cmp byte [rdi - 1], '~'
    je .no
.yes:
    mov eax, 1
.no:
    ret

; before: the start of the character before rdi
PRIV before
    mov rax, rdi
.back:
    cmp rax, [base]
    jbe .out
    dec rax
    movzx ecx, byte [rax]
    and ecx, 0xc0
    cmp ecx, 0x80
    je .back
    ret
.out:
    mov rax, [base]
    dec rax
    ret

; entity: "&...;" at rdi. out rax = bytes used or 0, edx = code point
PRIV entity
    ENTER 16
    mov rbx, rdi
    lea r12, [rdi + 1]
    mov r13, [end_]
    cmp r12, r13
    jae .no
    cmp byte [r12], '#'
    je .number
    lea r14, [entities]
.name:
    cmp byte [r14], 0
    je .no
    mov rdi, r14
    call str_len
    mov r15, rax
    mov rdi, r12
    mov rsi, r13
    sub rsi, r12
    mov rdx, r14
    mov rcx, rax
    call str_starts
    test eax, eax
    jz .skip
    lea rax, [r12 + r15]
    cmp rax, r13
    jae .skip
    cmp byte [rax], ';'
    jne .skip
    mov edx, [r14 + r15 + 1]
    lea rax, [r15 + 2]
    LEAVE
.skip:
    lea r14, [r14 + r15 + 5]
    jmp .name
.number:
    inc r12
    mov r14d, 10
    cmp r12, r13
    jae .no
    mov al, [r12]
    or al, 32
    cmp al, 'x'
    jne .digits
    mov r14d, 16
    inc r12
.digits:
    xor r15d, r15d                  ; value
    mov qword [L(0)], 0             ; digits
.digit:
    cmp r12, r13
    jae .no
    cmp byte [r12], ';'
    je .last
    movzx edi, byte [r12]
    call hex_value
    cmp eax, -1
    je .no
    cmp eax, r14d
    jge .no
    imul r15d, r14d
    add r15d, eax
    inc r12
    inc qword [L(0)]
    cmp qword [L(0)], 7
    ja .no
    jmp .digit
.last:
    cmp qword [L(0)], 0
    je .no
    mov edx, r15d
    test edx, edx
    jz .bad
    cmp edx, 0x10ffff
    ja .bad
    mov eax, edx
    and eax, 0xfffff800
    cmp eax, 0xd800
    jne .good
.bad:
    mov edx, 0xfffd
.good:
    lea rax, [r12 + 1]
    sub rax, rbx
    LEAVE
.no:
    xor eax, eax
    LEAVE

; unescaped: append a link destination to [store], escapes and entities resolved.
; in  rdi = start, rsi = end
PRIV unescaped
    ENTER
    mov rbx, rdi
    mov r12, rsi
.next:
    cmp rbx, r12
    jae .done
    cmp byte [rbx], '\'
    jne .amp
    lea rax, [rbx + 1]
    cmp rax, r12
    jae .put
    movzx edi, byte [rax]
    cmp edi, 128
    jae .put
    call punct
    test eax, eax
    jz .put
    inc rbx
    jmp .put
.amp:
    cmp byte [rbx], '&'
    jne .put
    mov rdi, rbx
    call entity
    test rax, rax
    jz .put
    add rbx, rax
    mov edi, edx
    call md_printable_cp
    test eax, eax
    jz .next
    mov esi, edx
    lea rdi, [store]
    call buf_char
    jmp .next
.put:
    lea rdi, [store]
    movzx esi, byte [rbx]
    call buf_byte
    inc rbx
    jmp .next
.done:
    LEAVE

; spaces: skip blanks and line ends.  in rdi = position  out rax
PRIV spaces
    mov rax, rdi
.next:
    cmp rax, [end_]
    jae .done
    cmp byte [rax], ' '
    je .step
    cmp byte [rax], 10
    jne .done
.step:
    inc rax
    jmp .next
.done:
    ret

; inline_link: "(dest "title")" at rdi. out rax = bytes used or 0, r8 = dest, r9 = its end
PRIV inline_link
    ENTER 32
    mov rbx, rdi                    ; the '('
    lea rdi, [rdi + 1]
    call spaces
    mov r12, rax
    mov r13, [end_]
    cmp r12, r13
    jae .no
    cmp byte [r12], '<'
    jne .bare
    inc r12
    mov r14, r12
.angle:
    cmp r14, r13
    jae .no
    cmp byte [r14], '>'
    je .angled
    cmp byte [r14], 10
    je .no
    cmp byte [r14], '<'
    je .no
    inc r14
    jmp .angle
.angled:
    lea r15, [r14 + 1]
    jmp .dest
.bare:
    mov r14, r12
    xor r15d, r15d                  ; open parentheses
.char:
    cmp r14, r13
    jae .ended
    movzx eax, byte [r14]
    cmp al, ' '
    jbe .ended
    cmp al, '\'
    jne .paren
    lea rax, [r14 + 1]
    cmp rax, r13
    jae .step
    cmp byte [rax], ' '
    jbe .step
    mov r14, rax
    jmp .step
.paren:
    cmp al, '('
    jne .closing
    inc r15d
    cmp r15d, 32
    ja .no
    jmp .step
.closing:
    cmp al, ')'
    jne .step
    test r15d, r15d
    jz .ended
    dec r15d
.step:
    inc r14
    jmp .char
.ended:
    test r15d, r15d
    jnz .no
    mov r15, r14
.dest:
    mov [L(0)], r12
    mov [L(8)], r14
    mov rdi, r15
    call spaces
    mov r12, rax
    cmp r12, r13
    jae .no
    cmp r12, r15
    je .close                       ; a title needs a space before it
    movzx eax, byte [r12]
    mov dl, al
    cmp al, '"'
    je .title
    cmp al, 39
    je .title
    cmp al, '('
    jne .close
    mov dl, ')'
.title:
    inc r12
.tchar:
    cmp r12, r13
    jae .no
    cmp byte [r12], dl
    je .titled
    cmp byte [r12], '\'
    jne .tstep
    inc r12
.tstep:
    inc r12
    jmp .tchar
.titled:
    lea rdi, [r12 + 1]
    call spaces
    mov r12, rax
.close:
    cmp r12, r13
    jae .no
    cmp byte [r12], ')'
    jne .no
    lea rax, [r12 + 1]
    sub rax, rbx
    mov r8, [L(0)]
    mov r9, [L(8)]
    LEAVE
.no:
    xor eax, eax
    LEAVE

; ref_link: "[label]", "[]" or nothing after a ']' at rdi - 1. in rdi = position after ']',
; rsi = start of the bracket's text. out rax = bytes used, or -1; r8, r9 = the address
PRIV ref_link
    ENTER 16
    mov rbx, rdi
    mov r12, rsi                    ; label start
    lea r13, [rdi - 1]              ; label end: the ']'
    xor r14d, r14d                  ; bytes used
    cmp rbx, [end_]
    jae .look
    cmp byte [rbx], '['
    jne .look
    lea r15, [rbx + 1]
.scan:
    cmp r15, [end_]
    jae .look
    cmp byte [r15], '['
    je .look
    cmp byte [r15], ']'
    je .found
    inc r15
    jmp .scan
.found:
    lea r14, [r15 + 1]
    sub r14, rbx
    lea rax, [rbx + 1]
    cmp r15, rax
    je .look                        ; "[]": the text is the label
    mov r12, rax
    mov r13, r15
.look:
    mov rdi, r12
    mov rsi, r13
    sub rsi, r12
    call md_ref
    test rax, rax
    jz .no
    mov r8, rax
    lea r9, [rax + rdx]
    mov rax, r14
    LEAVE
.no:
    mov rax, -1
    LEAVE

; url_length: of the bare address at rdi, without the punctuation that ends its sentence.
; in  rdi = start, rsi = end      out rax
PRIV url_length
    ENTER 48
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdi                    ; position
    xor r14d, r14d                  ; open wide brackets
.next:
    cmp r13, r12
    jae .cut
    mov rdi, r13
    mov rsi, r12
    call utf8_decode
    mov r15d, eax
    mov [L(0)], rdx
    cmp eax, 0xff08
    jne .wide_close
    inc r14d
    jmp .keep
.wide_close:
    cmp eax, 0xff09
    jne .stop
    test r14d, r14d
    jz .cut
    dec r14d
    jmp .keep
.stop:
    lea rcx, [url_stops]
.stops:
    cmp dword [rcx], 0
    je .space
    cmp r15d, [rcx]
    je .cut
    add rcx, 4
    jmp .stops
.space:
    mov edi, r15d
    call char_is_js_space
    test eax, eax
    jnz .cut
.keep:
    add r13, [L(0)]
    jmp .next
.cut:
    ; brackets the address did not open, and sentence punctuation, are not its own
    mov qword [L(8)], 0             ; how many more close than open: ( [ {
    mov qword [L(16)], 0
    mov qword [L(24)], 0
    mov rax, rbx
.count:
    cmp rax, r13
    jae .trim
    movzx edi, byte [rax]
    inc rax
    call bracket
    cmp ecx, -1
    je .count
    add [rbp - __frame + 8 + rcx * 8], rdx
    jmp .count
.trim:
    cmp r13, rbx
    jbe .out
    movzx edi, byte [r13 - 1]
    cmp edi, '.'
    je .drop
    cmp edi, ','
    je .drop
    cmp edi, ';'
    je .drop
    cmp edi, ':'
    je .drop
    cmp edi, '!'
    je .drop
    cmp edi, '?'
    je .drop
    call bracket
    cmp ecx, -1
    je .out
    cmp rdx, 1
    jne .out
    cmp qword [rbp - __frame + 8 + rcx * 8], 0
    jle .out
    dec qword [rbp - __frame + 8 + rcx * 8]
.drop:
    dec r13
    jmp .trim
.out:
    mov rax, r13
    sub rax, rbx
    LEAVE

; bracket: in edi = byte   out ecx = kind 0..2 or -1, rdx = 1 closing, -1 opening
PRIV bracket
    mov rdx, -1
    xor ecx, ecx
    cmp edi, '('
    je .done
    inc ecx
    cmp edi, '['
    je .done
    inc ecx
    cmp edi, '{'
    je .done
    mov edx, 1
    xor ecx, ecx
    cmp edi, ')'
    je .done
    inc ecx
    cmp edi, ']'
    je .done
    inc ecx
    cmp edi, '}'
    je .done
    mov ecx, -1
.done:
    ret

; find: the next unescaped needle of rdx bytes (rsi) from rdi, up to rcx. out rax or 0
PRIV find_unescaped
    ENTER
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    mov r14, rcx
.next:
    lea rax, [rbx + r13]
    cmp rax, r14
    ja .none
    mov rdi, rbx
    mov rsi, r13
    mov rdx, r12
    mov rcx, r13
    call str_eq
    test eax, eax
    jz .step
    xor ecx, ecx                    ; backslashes before it
    mov rax, rbx
.back:
    cmp rax, [base]
    jbe .counted
    cmp byte [rax - 1], '\'
    jne .counted
    dec rax
    inc ecx
    jmp .back
.counted:
    test ecx, 1
    jnz .step
    mov rax, rbx
    LEAVE
.step:
    inc rbx
    jmp .next
.none:
    xor eax, eax
    LEAVE

; formula: the bytes of a "$...$", "$$...$$", "\(...\)" or "\[...\]" span at rdi, or 0.
PRIV formula
    ENTER 32
    mov rbx, rdi
    lea r12, [rdi + 1]
    mov r13, [end_]
    cmp r12, r13
    jae .no
    cmp byte [rbx], '$'
    jne .slash
    mov word [L(0)], "$"
    mov r14d, 1                     ; delimiter length
    cmp byte [r12], '$'
    jne .single
    mov word [L(0)], "$$"
    mov r14d, 2
    jmp .find
.single:
    cmp byte [r12], ' '
    jbe .no
    jmp .find
.slash:
    mov r14d, 2
    mov word [L(0)], "\)"
    cmp byte [r12], '('
    je .find
    mov word [L(0)], "\]"
    cmp byte [r12], '['
    jne .no
.find:
    ; a formula stays on its line
    mov rdi, rbx
    mov rsi, r13
    sub rsi, rbx
    mov dl, 10
    call str_find_byte
    cmp rax, -1
    je .whole
    lea r13, [rbx + rax]
.whole:
    lea r15, [rbx + r14]            ; content
    mov rdi, r15
    lea rsi, [L(0)]
    mov rdx, r14
    mov rcx, r13
    call find_unescaped
    test rax, rax
    jz .unclosed
    cmp rax, r15
    je .no
    cmp byte [rbx], '$'
    jne .yes
    cmp r14d, 1
    jne .yes
    ; "$5 and $6" are prices
    cmp byte [rax - 1], ' '
    je .no
    mov [L(8)], rax
    mov rdi, r15
    mov rsi, rax
    sub rsi, r15
    mov dl, '`'
    call str_find_byte
    cmp rax, -1
    jne .no
    mov rax, [L(8)]
    lea rcx, [rax + 1]              ; after
    cmp rcx, r13
    jae .yes
    movzx edx, byte [rcx]
    lea esi, [rdx - '0']
    cmp esi, 9
    jbe .no
    ; an environment variable is not a formula: $HOME$x
    mov esi, edx
    or esi, 32
    sub esi, 'a'
    cmp esi, 25
    jbe .named
    cmp edx, '_'
    jne .yes
.named:
    mov rdi, r15
    cmp byte [rdi], '_'
    je .env
    movzx ecx, byte [rdi]
    sub ecx, 'A'
    cmp ecx, 25
    ja .yes
.env:
    cmp rdi, rax
    jae .no
    movzx ecx, byte [rdi]
    inc rdi
    cmp ecx, '_'
    je .env
    lea edx, [rcx - 'A']
    cmp edx, 25
    jbe .env
    lea edx, [rcx - '0']
    cmp edx, 9
    jbe .env
    cmp rdi, rax                    ; one mark may end the name
    jne .yes
    or ecx, 32
    sub ecx, 'a'
    cmp ecx, 25
    ja .no
.yes:
    add rax, r14
    sub rax, rbx
    LEAVE
.unclosed:
    ; a formula still being written keeps the rest of its line as it is, and a "\[" that
    ; starts a line everything after it
    cmp byte [rbx], '\'
    jne .dollars
    cmp byte [rbx + 1], '['
    jne .rest
    mov rax, rbx
.lead:
    cmp rax, [base]
    jbe .all
    cmp byte [rax - 1], 10
    je .all
    cmp byte [rax - 1], ' '
    jne .rest
    dec rax
    jmp .lead
.all:
    mov r13, [end_]
    jmp .rest
.dollars:
    mov rax, r15
.pending:
    cmp rax, r13
    jae .no
    movzx ecx, byte [rax]
    inc rax
    cmp ecx, '\'
    jne .sign
    cmp rax, r13
    jae .no
    movzx ecx, byte [rax]
    or ecx, 32
    sub ecx, 'a'
    cmp ecx, 25
    jbe .rest
    jmp .pending
.sign:
    lea rdx, [math_signs]
.signs:
    cmp byte [rdx], 0
    je .pending
    cmp [rdx], cl
    je .rest
    inc rdx
    jmp .signs
.rest:
    mov rax, r13
    sub rax, rbx
    LEAVE
.no:
    xor eax, eax
    LEAVE

; angle: "<scheme:...>", "<mail@host>" or a tag at rdi.
; out rax = bytes or 0, edx = 1 address, 2 mail, 0 raw HTML
PRIV angle
    ENTER
    mov rbx, rdi
    lea r12, [rdi + 1]
    mov r13, [end_]
    cmp r12, r13
    jae .no
    mov rdi, r12
    mov rsi, r13
    sub rsi, r12
    mov dl, '>'
    call str_find_byte
    cmp rax, -1
    je .no
    lea r14, [r12 + rax]            ; the '>'
    movzx eax, byte [r12]
    cmp al, '!'
    je .comment
    xor r15d, r15d                  ; bit 0: space inside, bit 1: '@', bits 8..: ':' position
    mov rcx, r12
.scan:
    cmp rcx, r14
    jae .scanned
    movzx eax, byte [rcx]
    cmp al, '<'
    je .no
    cmp al, ' '
    ja .mark
    or r15d, 1
.mark:
    cmp al, '@'
    jne .colon
    or r15d, 2
.colon:
    cmp al, ':'
    jne .nextc
    cmp r15, 256
    jae .nextc
    mov rax, rcx
    sub rax, r12
    shl rax, 8
    or r15, rax
.nextc:
    inc rcx
    jmp .scan
.scanned:
    movzx eax, byte [r12]
    or eax, 32
    sub eax, 'a'
    cmp eax, 25
    ja .closing
    test r15d, 1
    jnz .tag
    mov rax, r15
    shr rax, 8
    cmp rax, 2
    jb .mail
    cmp rax, 32
    ja .mail
    mov edx, 1
    jmp .found
.mail:
    test r15d, 2
    jz .tag
    mov edx, 2
    jmp .found
.closing:
    cmp byte [r12], '/'
    je .tag
    cmp byte [r12], '?'
    jne .no
.tag:
    ; a name, then a space, "/" or the end
    mov rcx, r12
    cmp byte [rcx], '/'
    jne .name
    inc rcx
.name:
    cmp rcx, r14
    jae .raw
    movzx eax, byte [rcx]
    cmp al, ' '
    jbe .raw
    cmp al, '/'
    je .raw
    cmp al, '-'
    je .namec
    lea edx, [rax - '0']
    cmp edx, 9
    jbe .namec
    or eax, 32
    sub eax, 'a'
    cmp eax, 25
    ja .no
.namec:
    inc rcx
    jmp .name
.comment:
    mov rdi, rbx
    mov rsi, r13
    sub rsi, rbx
    LSTR rdx, rcx, "-->"
    call str_find
    cmp rax, -1
    je .no
    add rax, 3
    xor edx, edx
    LEAVE
.raw:
    xor edx, edx
.found:
    lea rax, [r14 + 1]
    sub rax, rbx
    LEAVE
.no:
    xor eax, eax
    LEAVE

; mail: the length of a bare mail address at rdi, or 0
PRIV mail
    ENTER
    mov rbx, rdi
    mov r12, rdi
    xor r13d, r13d                  ; '@' seen
    xor r14d, r14d                  ; after the last '.'
.next:
    cmp r12, [end_]
    jae .ended
    movzx edi, byte [r12]
    call mail_char
    test eax, eax
    jz .ended
    cmp byte [r12], '@'
    jne .dot
    mov r13d, 1
.dot:
    cmp byte [r12], '.'
    jne .step
    lea r14, [r12 + 1]
.step:
    inc r12
    jmp .next
.ended:
    test r13d, r13d
    jz .no
    test r14, r14
    jz .no
    mov rax, r12
    sub rax, r14
    sub rax, 2
    cmp rax, 10
    ja .no
.tld:
    cmp r14, r12
    jae .after
    movzx eax, byte [r14]
    or eax, 32
    sub eax, 'a'
    cmp eax, 25
    ja .no
    inc r14
    jmp .tld
.after:
    cmp r12, [end_]
    jae .yes
    movzx eax, byte [r12]
    cmp al, ' '
    jbe .yes
    cmp al, '('
    je .yes
    cmp al, ')'
    je .yes
    cmp al, '<'
    je .yes
    cmp al, '>'
    je .yes
    cmp al, '"'
    jne .no
.yes:
    mov rax, r12
    sub rax, rbx
    LEAVE
.no:
    xor eax, eax
    LEAVE

; mail_char: in edi = byte  out eax
PRIV mail_char
    mov eax, 1
    mov ecx, edi
    or ecx, 32
    sub ecx, 'a'
    cmp ecx, 25
    jbe .yes
    lea ecx, [rdi - '0']
    cmp ecx, 9
    jbe .yes
    cmp edi, '.'
    je .yes
    cmp edi, '%'
    je .yes
    cmp edi, '+'
    je .yes
    cmp edi, '_'
    je .yes
    cmp edi, '-'
    je .yes
    cmp edi, '@'
    je .yes
    xor eax, eax
.yes:
    ret

; link_tokens: an autolink of rdx bytes at rsi, shown as written; ecx = 1 for a mail address
PRIV link_tokens
    ENTER
    mov rbx, rsi
    mov r12, rdx
    mov r13, [store + BUF.len]
    test ecx, ecx
    jz .address
    lea rdi, [store]
    LSTR rsi, rdx, "mailto:"
    call buf_append
.address:
    lea rdi, [store]
    mov rsi, rbx
    mov rdx, r12
    call buf_append
    mov edi, T_LINK
    mov rsi, r13
    call stored
    mov edi, T_TEXT
    mov rsi, rbx
    mov rdx, r12
    call new_token
    mov edi, T_LINKEND
    xor esi, esi
    xor edx, edx
    call new_token
    ; no links inside links: open brackets stay text
    xor ecx, ecx
.deactivate:
    cmp rcx, [depth]
    jae .done
    lea rdx, [brackets]
    mov rax, [rdx + rcx * 8]
    add rax, [toks + BUF.ptr]
    cmp byte [rax + TK.image], 0
    jne .d1
    mov byte [rax + TK.active], 0
.d1:
    inc rcx
    jmp .deactivate
.done:
    LEAVE

; ---- emphasis ----

; process: pair the delimiter runs of the tokens from offset rdi to the end.
PRIV emphasis
    ENTER 48
    mov r12, rdi                    ; first
    mov [L(0)], rdi
    ; openers_bottom: per character (* _ ~), length mod 3 and "may also open"
    lea rdi, [floor]
    mov ecx, 18
    mov rax, r12
.init:
    mov [rdi], rax
    add rdi, 8
    dec ecx
    jnz .init
    mov rbx, r12                    ; closer
.closer:
    cmp rbx, [toks + BUF.len]
    jae .done
    mov r13, [toks + BUF.ptr]
    add r13, rbx
    cmp qword [r13 + TK.type], T_DELIM
    jne .next
    cmp byte [r13 + TK.close], 0
    je .next
    cmp qword [r13 + TK.len], 0
    je .next
    ; which floor
    xor ecx, ecx
    cmp byte [r13 + TK.ch], '_'
    jne .k1
    mov ecx, 6
.k1:
    cmp byte [r13 + TK.ch], '~'
    jne .k2
    mov ecx, 12
.k2:
    mov rax, [r13 + TK.orig]
    xor edx, edx
    mov r8d, 3
    div r8
    lea ecx, [rcx + rdx * 2]
    movzx eax, byte [r13 + TK.open]
    add ecx, eax
    lea rax, [floor]
    lea rax, [rax + rcx * 8]
    mov [L(8)], rax                 ; the floor of this kind of closer
    mov r14, rbx                    ; opener
.opener:
    cmp r14, [rax]
    jbe .none
    sub r14, TK_size
    mov r15, [toks + BUF.ptr]
    add r15, r14
    cmp qword [r15 + TK.type], T_DELIM
    jne .again
    mov cl, [r13 + TK.ch]
    cmp [r15 + TK.ch], cl
    jne .again
    cmp byte [r15 + TK.open], 0
    je .again
    cmp qword [r15 + TK.len], 0
    je .again
    cmp cl, '~'
    jne .three
    mov rax, [r15 + TK.len]
    cmp rax, [r13 + TK.len]
    je .match
    jmp .again
.three:
    ; the rule of three
    mov al, [r13 + TK.open]
    or al, [r15 + TK.close]
    jz .match
    mov rax, [r15 + TK.orig]
    add rax, [r13 + TK.orig]
    xor edx, edx
    mov ecx, 3
    div rcx
    test rdx, rdx
    jnz .match
    mov rax, [r13 + TK.orig]
    div rcx
    test rdx, rdx
    jz .match
.again:
    mov rax, [L(8)]
    jmp .opener
.match:
    mov eax, 1
    cmp qword [r15 + TK.len], 2
    jb .use
    cmp qword [r13 + TK.len], 2
    jb .use
    mov eax, 2
.use:
    cmp byte [r13 + TK.ch], '~'
    jne .take
    cmp eax, 2
    jne .next
.take:
    sub [r15 + TK.len], rax
    sub [r13 + TK.len], rax
    shl qword [r15 + TK.opens], 4
    or [r15 + TK.opens], rax
    inc qword [r13 + TK.closes]
    ; runs between the pair can no longer match
    lea rax, [r14 + TK_size]
.between:
    cmp rax, rbx
    jae .paired
    mov rcx, [toks + BUF.ptr]
    add rcx, rax
    mov word [rcx + TK.open], 0
    add rax, TK_size
    jmp .between
.paired:
    cmp qword [r13 + TK.len], 0
    jne .closer
    jmp .next
.none:
    mov rax, [L(8)]
    mov [rax], rbx
.next:
    add rbx, TK_size
    jmp .closer
.done:
    ; nothing inside may pair with anything outside
    mov rax, [L(0)]
.clear:
    cmp rax, [toks + BUF.len]
    jae .out
    mov rcx, [toks + BUF.ptr]
    add rcx, rax
    cmp qword [rcx + TK.type], T_DELIM
    jne .step
    mov word [rcx + TK.open], 0
.step:
    add rax, TK_size
    jmp .clear
.out:
    LEAVE

; ---- the scan ----

; scan: split the source into tokens
PRIV scan
    ENTER 64
    mov rbx, [base]                 ; position
    mov [run], rbx
    mov qword [depth], 0
.next:
    cmp rbx, [end_]
    jae .done
    movzx eax, byte [rbx]
    cmp al, '\'
    je .backslash
    cmp al, '`'
    je .code
    cmp al, '*'
    je .delim
    cmp al, '_'
    je .delim
    cmp al, '~'
    je .delim
    cmp al, '['
    je .open
    cmp al, '!'
    je .bang
    cmp al, ']'
    je .close
    cmp al, '<'
    je .angle
    cmp al, '&'
    je .entity
    cmp al, '$'
    je .formula
    cmp al, 10
    je .newline
    cmp al, 'h'
    je .url
    mov edi, eax
    call mail_char
    test eax, eax
    jnz .mail
.plain:
    inc rbx
    jmp .next

.backslash:
    lea r12, [rbx + 1]
    cmp r12, [end_]
    jae .plain
    movzx edi, byte [r12]
    cmp edi, '('
    je .formula
    cmp edi, '['
    je .formula
.escape:
    movzx edi, byte [rbx + 1]
    cmp edi, 10
    je .hard
    cmp edi, 128
    jae .plain
    call punct
    test eax, eax
    jz .plain
    lea rdi, [rbx + 1]
    call lone_tilde
    test eax, eax
    jnz .plain
    mov rdi, rbx
    call flush_run
    inc rbx                         ; the escaped character stays in the next run
    mov [run], rbx
    inc rbx
    jmp .next
.hard:
    mov rdi, rbx
    call flush_run
    inc rbx
    mov [run], rbx
    jmp .next

.formula:
    mov rdi, rbx
    call formula
    test rax, rax
    jz .not_formula
    add rbx, rax
    jmp .next
.not_formula:
    cmp byte [rbx], '\'
    je .escape
    jmp .plain

.newline:
    ; blanks before a line end only say that the break is hard
    mov r12, rbx
.trim:
    cmp r12, [run]
    jbe .trimmed
    cmp byte [r12 - 1], ' '
    jne .trimmed
    dec r12
    jmp .trim
.trimmed:
    mov rdi, r12
    call flush_run
    mov [run], rbx
    inc rbx
    jmp .next

.code:
    mov r12, rbx
.ticks:
    cmp r12, [end_]
    jae .counted
    cmp byte [r12], '`'
    jne .counted
    inc r12
    jmp .ticks
.counted:
    mov r13, r12
    sub r13, rbx                    ; run length
    mov r14, r12                    ; search
.search:
    cmp r14, [end_]
    jae .no_code
    cmp byte [r14], '`'
    jne .s1
    mov r15, r14
.s2:
    cmp r15, [end_]
    jae .s3
    cmp byte [r15], '`'
    jne .s3
    inc r15
    jmp .s2
.s3:
    mov rax, r15
    sub rax, r14
    cmp rax, r13
    je .span
    mov r14, r15
    jmp .search
.s1:
    inc r14
    jmp .search
.no_code:
    mov rbx, r12
    jmp .next
.span:
    mov rdi, rbx
    call flush_run
    mov rbx, r15                    ; after the closing run
    mov [run], rbx
    ; one space on each side goes, unless there is nothing else
    mov rax, r12
    cmp byte [rax], ' '
    je .left
    cmp byte [rax], 10
    jne .copy
.left:
    cmp byte [r14 - 1], ' '
    je .right
    cmp byte [r14 - 1], 10
    jne .copy
.right:
    mov rax, r12
.blank:
    cmp rax, r14
    jae .copy
    cmp byte [rax], ' '
    je .b1
    cmp byte [rax], 10
    jne .strip
.b1:
    inc rax
    jmp .blank
.strip:
    inc r12
    dec r14
.copy:
    mov r13, [store + BUF.len]
.byte:
    cmp r12, r14
    jae .coded
    movzx esi, byte [r12]
    cmp esi, 10
    jne .b2
    mov esi, ' '
.b2:
    lea rdi, [store]
    call buf_byte
    inc r12
    jmp .byte
.coded:
    mov edi, T_CODE
    mov rsi, r13
    call stored
    jmp .next

.delim:
    mov r12d, eax                   ; character
    mov r13, rbx
.same:
    cmp r13, [end_]
    jae .delim_counted
    cmp [r13], r12b
    jne .delim_counted
    inc r13
    jmp .same
.delim_counted:
    mov r14, r13
    sub r14, rbx                    ; length
    cmp r12d, '~'
    jne .flank
    cmp r14, 2
    je .flank
    mov rbx, r13                    ; one tilde, or three and more: text
    jmp .next
.flank:
    mov rdi, rbx
    call before
    mov rdi, rax
    call class
    mov [L(0)], rax                 ; before
    mov rdi, r13
    call class
    mov [L(8)], rax                 ; after
    ; left = after not space and (after not punct or before is space or punct)
    xor ecx, ecx
    test rax, rax
    jz .l_done
    cmp rax, 1
    jne .l_yes
    cmp qword [L(0)], 2
    je .l_done
.l_yes:
    mov ecx, 1
.l_done:
    mov [L(16)], rcx
    xor ecx, ecx
    mov rax, [L(0)]
    test rax, rax
    jz .r_done
    cmp rax, 1
    jne .r_yes
    cmp qword [L(8)], 2
    je .r_done
.r_yes:
    mov ecx, 1
.r_done:
    mov [L(24)], rcx
    mov rdi, rbx
    call flush_run
    mov edi, T_DELIM
    mov rsi, rbx
    mov rdx, r14
    call new_token
    mov [rax + TK.ch], r12b
    mov rcx, [L(16)]                ; left
    mov rdx, [L(24)]                ; right
    cmp r12d, '_'
    jne .flags
    ; "_" does not pair inside a word
    mov rsi, rdx
    xor esi, 1
    cmp qword [L(0)], 1
    jne .u1
    mov esi, 1
.u1:
    mov rdi, rcx
    xor edi, 1
    cmp qword [L(8)], 1
    jne .u2
    mov edi, 1
.u2:
    and ecx, esi
    and edx, edi
.flags:
    mov [rax + TK.open], cl
    mov [rax + TK.close], dl
    mov rbx, r13
    mov [run], rbx
    jmp .next

.bang:
    lea r12, [rbx + 1]
    cmp r12, [end_]
    jae .plain
    cmp byte [r12], '['
    jne .plain
    mov r13d, 1
    mov r14d, 2
    jmp .bracket
.open:
    xor r13d, r13d
    mov r14d, 1
.bracket:
    mov rcx, [depth]
    cmp rcx, MAX_BRACKETS
    jae .plain
    mov rdi, rbx
    call flush_run
    mov edi, T_TEXT
    mov rsi, rbx
    mov rdx, r14
    call new_token
    mov [rax + TK.image], r13b
    mov byte [rax + TK.active], 1
    sub rax, [toks + BUF.ptr]
    mov rcx, [depth]
    lea rdx, [brackets]
    mov [rdx + rcx * 8], rax
    add rbx, r14
    lea rdx, [starts]
    mov [rdx + rcx * 8], rbx
    inc qword [depth]
    mov [run], rbx
    jmp .next

.close:
    cmp qword [depth], 0
    je .plain
    dec qword [depth]
    mov rcx, [depth]
    lea rdx, [brackets]
    mov r12, [rdx + rcx * 8]        ; the bracket's token
    lea rdx, [starts]
    mov r13, [rdx + rcx * 8]
    mov rax, [toks + BUF.ptr]
    cmp byte [rax + r12 + TK.active], 0
    je .plain
    lea rdi, [rbx + 1]
    cmp rdi, [end_]
    jae .reference
    cmp byte [rdi], '('
    jne .reference
    call inline_link
    test rax, rax
    jz .reference
    lea r14, [rbx + 1 + rax]        ; after the link
    mov r15, r8
    mov [L(0)], r9
    jmp .linked
.reference:
    lea rdi, [rbx + 1]
    mov rsi, r13
    call ref_link
    cmp rax, -1
    je .plain
    lea r14, [rbx + 1 + rax]
    mov r15, r8
    mov [L(0)], r9
.linked:
    mov rdi, rbx
    call flush_run
    mov rbx, r14
    mov [run], rbx
    lea rdi, [r12 + TK_size]
    call emphasis
    mov r13, [store + BUF.len]
    mov rdi, r15
    mov rsi, [L(0)]
    call unescaped
    mov rax, [toks + BUF.ptr]
    add rax, r12
    cmp byte [rax + TK.image], 0
    je .link
    mov qword [rax + TK.len], 0     ; an image shows its description only
    jmp .next
.link:
    mov qword [rax + TK.type], T_LINK
    mov [rax + TK.ptr], r13
    mov rcx, [store + BUF.len]
    sub rcx, r13
    mov [rax + TK.len], rcx
    mov edi, T_LINKEND
    xor esi, esi
    xor edx, edx
    call new_token
    ; no links inside links
    xor ecx, ecx
.deactivate:
    cmp rcx, [depth]
    jae .next
    lea rdx, [brackets]
    mov rax, [rdx + rcx * 8]
    add rax, [toks + BUF.ptr]
    cmp byte [rax + TK.image], 0
    jne .d1
    mov byte [rax + TK.active], 0
.d1:
    inc rcx
    jmp .deactivate

.angle:
    mov rdi, rbx
    call angle
    test rax, rax
    jz .plain
    mov r12, rax
    test edx, edx
    jz .html
    mov r13d, edx
    mov rdi, rbx
    call flush_run
    lea rsi, [rbx + 1]
    lea rdx, [r12 - 2]
    xor ecx, ecx
    cmp r13d, 2
    sete cl
    call link_tokens
    add rbx, r12
    mov [run], rbx
    jmp .next
.html:
    add rbx, r12
    jmp .next

.entity:
    mov rdi, rbx
    call entity
    test rax, rax
    jz .plain
    mov r12, rax
    mov r13d, edx
    mov rdi, rbx
    call flush_run
    add rbx, r12
    mov [run], rbx
    mov edi, r13d
    call md_printable_cp
    test eax, eax
    jz .next
    mov r12, [store + BUF.len]
    lea rdi, [store]
    mov esi, r13d
    call buf_char
    mov edi, T_STORE
    mov rsi, r12
    call stored
    jmp .next

.url:
    cmp rbx, [base]
    je .scheme
    movzx eax, byte [rbx - 1]
    mov ecx, eax
    or ecx, 32
    sub ecx, 'a'
    cmp ecx, 25
    jbe .plain
    sub eax, '0'
    cmp eax, 9
    jbe .plain
    ; the Rust version links nothing between a "<" and the next ">"
    mov rax, rbx
.angled:
    cmp rax, [base]
    jbe .scheme
    dec rax
    cmp byte [rax], '>'
    je .scheme
    cmp byte [rax], '<'
    jne .angled
    mov rdi, rax
    mov rsi, [end_]
    sub rsi, rax
    mov dl, '>'
    call str_find_byte
    cmp rax, -1
    jne .plain
.scheme:
    mov rdi, rbx
    mov rsi, [end_]
    sub rsi, rbx
    LSTR rdx, rcx, "http://"
    call str_starts
    test eax, eax
    jnz .is_url
    mov rdi, rbx
    mov rsi, [end_]
    sub rsi, rbx
    LSTR rdx, rcx, "https://"
    call str_starts
    test eax, eax
    jz .mail
.is_url:
    mov rdi, rbx
    mov rsi, [end_]
    call url_length
    cmp rax, 8
    jbe .plain
    mov r12, rax
    mov rdi, rbx
    call flush_run
    mov rsi, rbx
    mov rdx, r12
    xor ecx, ecx
    call link_tokens
    add rbx, r12
    mov [run], rbx
    jmp .next

.mail:
    cmp byte [rbx], '@'
    je .plain
    cmp rbx, [base]
    je .m1
    movzx edi, byte [rbx - 1]
    cmp edi, ':'
    je .plain
    call mail_char
    test eax, eax
    jnz .plain
.m1:
    mov rdi, rbx
    call mail
    test rax, rax
    jz .plain
    mov r12, rax
    mov rdi, rbx
    call flush_run
    mov rsi, rbx
    mov rdx, r12
    mov ecx, 1
    call link_tokens
    add rbx, r12
    mov [run], rbx
    jmp .next

.done:
    mov rdi, [end_]
    call flush_run
    LEAVE

; scr_inline: draw a block's inline content.  in rdi = text, rsi = length
API md_text, md_code, md_open, md_close, md_link, md_link_end
FUNC scr_inline
    ENTER 16
    mov [base], rdi
    add rsi, rdi
    mov [end_], rsi
    mov qword [toks + BUF.len], 0
    mov qword [store + BUF.len], 0
    call scan
    xor edi, edi
    call emphasis
    xor ebx, ebx
.next:
    cmp rbx, [toks + BUF.len]
    jae .done
    mov r12, [toks + BUF.ptr]
    add r12, rbx
    add rbx, TK_size
    mov rax, [r12 + TK.type]
    cmp rax, T_TEXT
    jne .stored
    mov rdi, [r12 + TK.ptr]
    mov rsi, [r12 + TK.len]
    call md_text
    jmp .next
.stored:
    cmp rax, T_DELIM
    je .delim
    cmp rax, T_LINKEND
    je .end_link
    mov rdi, [store + BUF.ptr]
    add rdi, [r12 + TK.ptr]
    mov rsi, [r12 + TK.len]
    cmp rax, T_CODE
    je .code
    cmp rax, T_LINK
    je .link
    call md_text
    jmp .next
.code:
    call md_code
    jmp .next
.link:
    call md_link
    jmp .next
.end_link:
    call md_link_end
    jmp .next
.delim:
    mov r13, [r12 + TK.closes]
.closes:
    test r13, r13
    jz .literal
    call md_close
    dec r13
    jmp .closes
.literal:
    mov rdi, [r12 + TK.ptr]
    mov rsi, [r12 + TK.len]
    test rsi, rsi
    jz .opens
    call md_text
.opens:
    mov r13, [r12 + TK.opens]
.open:
    test r13, r13
    jz .next
    mov edi, 1                      ; 1 emphasis, 2 strong, 9 struck out
    mov rax, r13
    and eax, 15
    cmp eax, 2
    jne .o1
    mov edi, 2
.o1:
    cmp byte [r12 + TK.ch], '~'
    jne .o2
    mov edi, 9
.o2:
    call md_open
    shr r13, 4
    jmp .open
.done:
    LEAVE
