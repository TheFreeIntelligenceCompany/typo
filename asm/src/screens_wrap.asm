; Module "screens": word wrapping that keeps colours and links across the inserted breaks.
; Specification: wrap.rs (wrap_text_with_ansi, terminal_row) and display_rows.rs in ../src.
%include "inc/typo.inc"
%include "src/tui.inc"
%include "src/screens.inc"

struc TRK
    .bits resq 1                    ; bit n: SGR attribute n is on
    .fg   resq 2                    ; parameter text, inside the source
    .bg   resq 2
    .link resq 2                    ; the whole opening sequence of an OSC 8 link
endstruc

section .rodata
attr_off:                           ; code, bits it clears
    db 21, 1 << 1
    db 22, (1 << 1) | (1 << 2)
    db 23, 1 << 3
    db 24, 1 << 4
    db 25, 1 << 5
    db 0
close_bel: db 27, "]8;;", 7
close_st:  db 27, "]8;;", 27, "\"
reset_seq: db 27, "[0m", 0

section .bss
alignb 8
inner:      resb TRK_size
outer:      resb TRK_size
lbuf:       resb BUF_size           ; the line with the codes carried into it
cur:        resb BUF_size           ; the row being filled
dest:       resq 1
width:      resq 1
trim_rows:  resq 1

section .text

; code_len: length of the CSI, OSC or APC sequence at a position, or 0.
; in  rdi = position, rsi = end       out rax
PRIV code_len
    xor eax, eax
    lea rcx, [rdi + 1]
    cmp rcx, rsi
    jae .done
    cmp byte [rdi], 27
    jne .done
    mov dl, [rcx]
    lea rcx, [rdi + 2]
    cmp dl, '['
    je .csi
    cmp dl, ']'
    je .osc
    cmp dl, '_'
    je .osc
    ret
.csi:
    cmp rcx, rsi
    jae .done
    mov dl, [rcx]
    inc rcx
    cmp dl, 'm'
    je .found
    cmp dl, 'G'
    je .found
    cmp dl, 'K'
    je .found
    cmp dl, 'H'
    je .found
    cmp dl, 'J'
    jne .csi
.found:
    mov rax, rcx
    sub rax, rdi
.done:
    ret
.osc:
    cmp rcx, rsi
    jae .done
    cmp byte [rcx], 7
    je .bel
    cmp byte [rcx], 27
    jne .more
    lea r8, [rcx + 1]
    cmp r8, rsi
    jae .more
    cmp byte [r8], '\'
    jne .more
    add rcx, 2
    jmp .found
.more:
    inc rcx
    jmp .osc
.bel:
    inc rcx
    jmp .found

; part: the next parameter of an SGR list.  in r13 = position, r14 = end
; out rax = its number (-1 when empty), r13 after the ';'
PRIV part
    mov rax, -1
.next:
    cmp r13, r14
    jae .done
    movzx ecx, byte [r13]
    inc r13
    cmp ecx, ';'
    je .done
    cmp rax, -1
    jne .digit
    xor eax, eax
.digit:
    imul rax, rax, 10
    sub ecx, '0'
    add rax, rcx
    cmp rax, 100000
    jb .next
    mov eax, 100000
    jmp .next
.done:
    ret

; process: let one sequence change a tracker.  in rdi = TRK*, rsi = sequence, rdx = length
PRIV process
    ENTER 16
    mov rbx, rdi
    mov r12, rsi
    mov r15, rdx
    ; a link
    cmp rdx, 4
    jb .done
    cmp dword [rsi], 0x3b385d1b     ; ESC ] 8 ;
    jne .sgr
    lea rdi, [rsi + 4]
    lea rsi, [rdx - 4]
    mov dl, ';'
    call str_find_byte
    cmp rax, -1
    je .done                        ; no address: leave the state
    lea rcx, [rax + 5]              ; offset of the address
    mov rdx, r15
    sub rdx, rcx                    ; with the terminator
    cmp byte [r12 + r15 - 1], 7
    je .bel
    sub rdx, 2
    jmp .url
.bel:
    dec rdx
.url:
    test rdx, rdx
    jg .open
    mov qword [rbx + TRK.link], 0
    jmp .done
.open:
    mov [rbx + TRK.link], r12
    mov [rbx + TRK.link + 8], r15
    jmp .done
.sgr:
    cmp byte [r12 + 1], '['
    jne .done
    cmp byte [r12 + r15 - 1], 'm'
    jne .done
    lea r13, [r12 + 2]
    lea r14, [r12 + r15 - 1]
    mov rax, r13                    ; only digits and ';' count
.check:
    cmp rax, r14
    jae .checked
    movzx ecx, byte [rax]
    inc rax
    cmp ecx, ';'
    je .check
    sub ecx, '0'
    cmp ecx, 9
    jbe .check
    jmp .done
.checked:
    cmp r13, r14
    je .reset
    mov rax, r14
    sub rax, r13
    cmp rax, 1
    jne .parts
    cmp byte [r13], '0'
    je .reset
.parts:
    cmp r13, r14
    jae .done
    mov [L(0)], r13                 ; where this parameter starts
    call part
    mov r15, rax
    cmp rax, 38
    je .colour
    cmp rax, 48
    je .colour
    jmp .plain
.colour:
    mov r12, r13                    ; look ahead
    call part
    cmp rax, 5
    je .indexed
    cmp rax, 2
    je .rgb
.back:
    mov r13, r12
    jmp .plain
.indexed:
    cmp r13, r14
    jae .back
    call part
    jmp .store
.rgb:
    mov qword [L(8)], 3
.rgb_next:
    cmp r13, r14
    jae .back
    call part
    dec qword [L(8)]
    jnz .rgb_next
.store:
    mov rax, [L(0)]
    mov rcx, r13
    cmp rcx, r14
    jae .whole
    dec rcx                         ; before the ';'
.whole:
    sub rcx, rax
    lea rdx, [rbx + TRK.fg]
    cmp r15, 38
    je .put
    lea rdx, [rbx + TRK.bg]
.put:
    mov [rdx], rax
    mov [rdx + 8], rcx
    jmp .parts
.plain:
    cmp r15, -1
    je .parts
    test r15, r15
    jnz .not_zero
    call clear_attrs
    jmp .parts
.not_zero:
    cmp r15, 9
    ja .off
    cmp r15, 6
    je .parts
    bts qword [rbx + TRK.bits], r15
    jmp .parts
.off:
    lea rax, [attr_off]
.off_next:
    cmp byte [rax], 0
    je .others
    movzx ecx, byte [rax]
    cmp r15, rcx
    je .clear
    add rax, 2
    jmp .off_next
.clear:
    movzx ecx, byte [rax + 1]
    not rcx
    and [rbx + TRK.bits], rcx
    jmp .parts
.others:
    mov eax, 7
    cmp r15, 27
    je .one
    mov eax, 8
    cmp r15, 28
    je .one
    mov eax, 9
    cmp r15, 29
    je .one
    cmp r15, 39
    jne .o39
    mov qword [rbx + TRK.fg], 0
    jmp .parts
.o39:
    cmp r15, 49
    jne .o49
    mov qword [rbx + TRK.bg], 0
    jmp .parts
.o49:
    lea rdx, [rbx + TRK.fg]
    lea rax, [r15 - 30]
    cmp rax, 7
    jbe .simple
    lea rax, [r15 - 90]
    cmp rax, 7
    jbe .simple
    lea rdx, [rbx + TRK.bg]
    lea rax, [r15 - 40]
    cmp rax, 7
    jbe .simple
    lea rax, [r15 - 100]
    cmp rax, 7
    ja .parts
.simple:
    mov rax, [L(0)]
    mov [rdx], rax
    mov rcx, r13
    cmp rcx, r14
    jae .swhole
    dec rcx
.swhole:
    sub rcx, rax
    mov [rdx + 8], rcx
    jmp .parts
.one:
    btr qword [rbx + TRK.bits], rax
    jmp .parts
.reset:
    call clear_attrs
.done:
    LEAVE

; clear_attrs: in rbx = TRK*; the link stays
PRIV clear_attrs
    mov qword [rbx + TRK.bits], 0
    mov qword [rbx + TRK.fg], 0
    mov qword [rbx + TRK.bg], 0
    ret

; update: process every sequence of a text.  in rdi = TRK*, rsi = text, rdx = length
PRIV update
    ENTER
    mov rbx, rdi
    mov r12, rsi
    lea r13, [rsi + rdx]
.next:
    cmp r12, r13
    jae .done
    mov rdi, r12
    mov rsi, r13
    call code_len
    test rax, rax
    jz .step
    mov r14, rax
    mov rdi, rbx
    mov rsi, r12
    mov rdx, rax
    call process
    add r12, r14
    jmp .next
.step:
    inc r12
    jmp .next
.done:
    LEAVE

; active: append the one sequence that turns the state of a tracker back on.
; in  rdi = BUF*, rsi = TRK*
PRIV active
    ENTER 16
    mov rbx, rdi
    mov r12, rsi
    mov rax, [r12 + TRK.bits]
    or rax, [r12 + TRK.fg]
    or rax, [r12 + TRK.bg]
    jz .link
    mov rdi, rbx
    LSTR rsi, rdx, 27, "["
    call buf_append
    xor r13d, r13d                  ; written
    mov r14d, 1
.bit:
    bt qword [r12 + TRK.bits], r14
    jnc .nobit
    call .separate
    mov rdi, rbx
    lea esi, [r14 + '0']
    call buf_byte
.nobit:
    inc r14d
    cmp r14d, 10
    jb .bit
    lea r14, [r12 + TRK.fg]
    call .colour
    lea r14, [r12 + TRK.bg]
    call .colour
    mov rdi, rbx
    mov esi, 'm'
    call buf_byte
.link:
    cmp qword [r12 + TRK.link], 0
    je .done
    mov rdi, rbx
    mov rsi, [r12 + TRK.link]
    mov rdx, [r12 + TRK.link + 8]
    call buf_append
.done:
    LEAVE
.colour:
    cmp qword [r14], 0
    je .none
    sub rsp, 8
    call .separate
    mov rdi, rbx
    mov rsi, [r14]
    mov rdx, [r14 + 8]
    call buf_append
    add rsp, 8
.none:
    ret
.separate:
    test r13d, r13d
    mov r13d, 1
    jz .first
    sub rsp, 8
    mov rdi, rbx
    mov esi, ';'
    call buf_byte
    add rsp, 8
.first:
    ret

; line_end: close underline and link before a break.  in rdi = BUF*, rsi = TRK*
PRIV line_end
    ENTER
    mov rbx, rdi
    mov r12, rsi
    bt qword [r12 + TRK.bits], 4
    jnc .link
    LSTR rsi, rdx, 27, "[24m"
    call buf_append
.link:
    mov rax, [r12 + TRK.link]
    test rax, rax
    jz .done
    mov rcx, [r12 + TRK.link + 8]
    mov rdi, rbx
    lea rsi, [close_st]
    mov edx, 7
    cmp byte [rax + rcx - 1], 7
    jne .put
    lea rsi, [close_bel]
    mov edx, 6
.put:
    call buf_append
.done:
    LEAVE

; trim_end: length of a text without white space at its end.  in rdi, rsi  out rax
PRIV trim_end
    ENTER
    mov rbx, rdi
    mov r12, rsi
.next:
    test r12, r12
    jz .done
    lea r13, [r12 - 1]
.start:
    test r13, r13
    jz .got
    movzx eax, byte [rbx + r13]
    and eax, 0xc0
    cmp eax, 0x80
    jne .got
    dec r13
    jmp .start
.got:
    lea rdi, [rbx + r13]
    lea rsi, [rbx + r12]
    call utf8_decode
    mov edi, eax
    call char_is_js_space
    test eax, eax
    jz .done
    mov r12, r13
    jmp .next
.done:
    mov rax, r12
    LEAVE

; emit: one wrapped row of styled text, closed as the terminal gets it.
; in  rdi = text, rsi = length
PRIV emit
    ENTER TRK_size
    mov rbx, rdi
    mov r12, rsi
    cmp qword [trim_rows], 0
    je .whole
    call trim_end
    mov r12, rax
.whole:
    mov r13, [dest]
    mov rdi, r13
    mov rsi, rbx
    mov rdx, r12
    call buf_append
    lea rdi, [L(0)]
    mov esi, TRK_size
    call mem_zero
    lea rdi, [L(0)]
    mov rsi, rbx
    mov rdx, r12
    call update
    cmp qword [L(TRK.link)], 0
    je .sgr
    mov rax, [L(TRK.link)]
    mov rcx, [L(TRK.link + 8)]
    mov rdi, r13
    lea rsi, [close_st]
    mov edx, 7
    cmp byte [rax + rcx - 1], 7
    jne .put
    lea rsi, [close_bel]
    mov edx, 6
.put:
    call buf_append
.sgr:
    mov rax, [L(TRK.bits)]
    or rax, [L(TRK.fg)]
    or rax, [L(TRK.bg)]
    jz .end
    mov rdi, r13
    lea rsi, [reset_seq]
    mov edx, 4
    call buf_append
.end:
    mov rdi, r13
    mov esi, 10
    call buf_byte
    LEAVE

; cell: the cluster at a position. in rdi = position, rsi = end
; out rax = bytes, edx = width, ecx = 1 space " ", 2 breaks anywhere (CJK), 0 other
PRIV cell
    ENTER
    mov rbx, rdi
    call tui_cluster
    mov r12, rax
    mov r13d, edx
    xor r14d, r14d
    cmp byte [rbx], ' '
    jne .cjk
    cmp rax, 1
    jne .done
    mov r14d, 1
    jmp .done
.cjk:
    cmp ecx, 0x1100
    jb .done
    lea rsi, [cjk_ranges]
.range:
    cmp dword [rsi], 0
    je .done
    cmp ecx, [rsi]
    jb .done
    cmp ecx, [rsi + 4]
    jbe .yes
    add rsi, 8
    jmp .range
.yes:
    mov r14d, 2
.done:
    mov rax, r12
    mov edx, r13d
    mov ecx, r14d
    LEAVE

section .rodata
align 4
; Han, Hiragana, Katakana, Hangul and Bopomofo, with their punctuation
cjk_ranges:
    dd 0x1100, 0x11ff, 0x2e80, 0x2fdf, 0x2ff0, 0x2fff, 0x3001, 0x303f
    dd 0x3041, 0x30ff, 0x3105, 0x318f, 0x31a0, 0x31ff, 0x3200, 0x32ff
    dd 0x3400, 0x4dbf, 0x4e00, 0x9fff, 0xa960, 0xa97f, 0xac00, 0xd7ff
    dd 0xf900, 0xfaff, 0xff61, 0xffdc, 0x20000, 0x3ffff, 0
section .text

; wrap_one: one line with escape codes, in [lbuf]. Appends its rows.
PRIV wrap_one
    ENTER 96
%define POS    L(0)
%define END    L(8)
%define TSTART L(16)                ; the token being read
%define KIND   L(24)                ; its kind, -1 none
%define PEND   L(32)                ; where codes waiting for a character start, or 0
%define USED   L(40)                ; cells of the row
    mov qword [trim_rows], 0
    mov rax, [lbuf + BUF.ptr]
    mov [POS], rax
    mov [TSTART], rax
    add rax, [lbuf + BUF.len]
    mov [END], rax
    mov rdi, [lbuf + BUF.ptr]
    mov rsi, [lbuf + BUF.len]
    test rsi, rsi
    jz .short
    call tui_text_width
    cmp rax, [width]
    ja .long
.short:
    mov rdi, [lbuf + BUF.ptr]
    mov rsi, [lbuf + BUF.len]
    call emit
    LEAVE
.long:
    mov qword [trim_rows], 1
    lea rdi, [inner]
    mov esi, TRK_size
    call mem_zero
    mov qword [cur + BUF.len], 0
    mov qword [KIND], -1
    mov qword [PEND], 0
    mov qword [USED], 0
.next:
    mov rbx, [POS]
    cmp rbx, [END]
    jae .last
    mov rdi, rbx
    mov rsi, [END]
    call code_len
    test rax, rax
    jz .visible
    cmp qword [PEND], 0
    jne .skip
    mov [PEND], rbx
.skip:
    add [POS], rax
    jmp .next
.visible:
    mov rdi, rbx
    mov rsi, [END]
    call cell
    mov r12, rax                    ; bytes
    mov r13d, ecx                   ; kind
    mov rax, [PEND]
    test rax, rax
    cmovz rax, rbx
    mov r14, rax                    ; where this character's token would start
    cmp qword [KIND], -1
    je .joined
    cmp r13d, 2                     ; a CJK character is a token of its own
    je .cut
    cmp [KIND], r13
    jne .cut
    jmp .joined
.cut:
    mov [L(48)], r12
    mov [L(56)], r13
    mov [L(64)], r14
    mov rdi, [TSTART]
    mov rsi, r14
    sub rsi, rdi
    call .token
    mov r12, [L(48)]
    mov r13, [L(56)]
    mov rax, [L(64)]
    mov [TSTART], rax
.joined:
    mov [KIND], r13
    mov qword [PEND], 0
    add [POS], r12
    cmp r13d, 2
    jne .next
    mov rdi, [TSTART]
    mov rsi, [POS]
    sub rsi, rdi
    call .token
    mov rax, [POS]
    mov [TSTART], rax
    mov qword [KIND], -1
    jmp .next
.last:
    mov rdi, [TSTART]
    mov rsi, [END]
    sub rsi, rdi
    jz .flush
    call .token
.flush:
    cmp qword [cur + BUF.len], 0
    je .done
    mov rdi, [cur + BUF.ptr]
    mov rsi, [cur + BUF.len]
    call emit
.done:
    LEAVE

; a token in rdi, rsi (a local subroutine: rsp is off by the return address)
.token:
    sub rsp, 8
    mov r15, rdi
    mov rbx, rsi
    call tui_text_width
    mov r12, rax                    ; cells
    mov rdi, r15
    mov rsi, rbx
    call is_space_token
    mov r14d, eax
    cmp r12, [width]
    jbe .fits
    test r14d, r14d
    jnz .fits
    ; too long for any row: break it by clusters
    cmp qword [cur + BUF.len], 0
    je .break
    lea rdi, [cur]
    lea rsi, [inner]
    call line_end
    mov rdi, [cur + BUF.ptr]
    mov rsi, [cur + BUF.len]
    call emit
.break:
    mov qword [cur + BUF.len], 0
    lea rdi, [cur]
    lea rsi, [inner]
    call active
    mov qword [USED], 0
    lea rbx, [r15 + rbx]            ; end of the token
.piece:
    cmp r15, rbx
    jae .token_done
    mov rdi, r15
    mov rsi, rbx
    call code_len
    test rax, rax
    jz .grapheme
    mov r12, rax
    lea rdi, [cur]
    mov rsi, r15
    mov rdx, rax
    call buf_append
    lea rdi, [inner]
    mov rsi, r15
    mov rdx, r12
    call process
    add r15, r12
    jmp .piece
.grapheme:
    mov rdi, r15
    mov rsi, rbx
    call cell
    mov r12, rax
    mov r14d, edx
    mov rax, [USED]
    add rax, r14
    cmp rax, [width]
    jbe .room
    lea rdi, [cur]
    lea rsi, [inner]
    call line_end
    mov rdi, [cur + BUF.ptr]
    mov rsi, [cur + BUF.len]
    call emit
    mov qword [cur + BUF.len], 0
    lea rdi, [cur]
    lea rsi, [inner]
    call active
    mov qword [USED], 0
.room:
    lea rdi, [cur]
    mov rsi, r15
    mov rdx, r12
    call buf_append
    add [USED], r14
    add r15, r12
    jmp .piece
.fits:
    mov rax, [USED]
    add rax, r12
    cmp rax, [width]
    jbe .add
    cmp qword [USED], 0
    je .add
    mov rdi, [cur + BUF.ptr]
    mov rsi, [cur + BUF.len]
    call trim_end
    mov [cur + BUF.len], rax
    lea rdi, [cur]
    lea rsi, [inner]
    call line_end
    mov rdi, [cur + BUF.ptr]
    mov rsi, [cur + BUF.len]
    call emit
    mov qword [cur + BUF.len], 0
    lea rdi, [cur]
    lea rsi, [inner]
    call active
    mov qword [USED], 0
    test r14d, r14d
    jnz .seen
.add:
    lea rdi, [cur]
    mov rsi, r15
    mov rdx, rbx
    call buf_append
    add [USED], r12
.seen:
    lea rdi, [inner]
    mov rsi, r15
    mov rdx, rbx
    call update
.token_done:
    add rsp, 8
    ret
%undef POS
%undef END
%undef TSTART
%undef KIND
%undef PEND
%undef USED

; is_space_token: nothing but white space, codes aside counting as text. out eax
PRIV is_space_token
    ENTER
    call trim_end
    xor ecx, ecx
    test rax, rax
    sete cl
    mov eax, ecx
    LEAVE

; wrap_plain: one line without codes (display_rows.rs wrap_plain_display).
; in  rdi = text, rsi = length
PRIV wrap_plain
    ENTER 64
%define START  L(0)
%define STOP   L(8)
%define USED   L(16)
%define AT     L(24)
%define TCELLS L(32)
%define SPACE  L(40)
    mov rbx, rdi                    ; position
    lea r12, [rdi + rsi]            ; end
    mov [START], rdi
    mov [STOP], rdi
    mov qword [USED], 0
    call tui_text_width
    cmp rax, [width]
    ja .next
    mov rdi, [dest]
    mov rsi, rbx
    mov rdx, r12
    sub rdx, rbx
    call buf_append
    mov rdi, [dest]
    mov esi, 10
    call buf_byte
    LEAVE
.next:
    cmp rbx, r12
    jae .last
    mov [AT], rbx
    mov rdi, rbx
    mov rsi, r12
    call cell
    mov r13d, edx                   ; cells of the token
    mov r14d, ecx                   ; kind of its first cluster
    add rbx, rax
    cmp r14d, 2
    je .have
.grow:
    cmp rbx, r12
    jae .have
    mov rdi, rbx
    mov rsi, r12
    call cell
    cmp ecx, 2
    je .have
    xor esi, esi
    cmp ecx, 1
    sete sil
    xor edi, edi
    cmp r14d, 1
    sete dil
    cmp esi, edi
    jne .have
    add r13d, edx
    add rbx, rax
    jmp .grow
.have:
    mov [TCELLS], r13
    mov rdi, [AT]
    mov rsi, rbx
    sub rsi, rdi
    call is_space_token
    mov [SPACE], rax
    cmp r13, [width]
    jbe .fits
    test eax, eax
    jnz .fits
    mov rdi, [START]
    mov rsi, [STOP]
    cmp rdi, rsi
    jae .broken
    call push_trimmed
.broken:
    mov r15, [AT]
    mov [START], r15
    mov qword [USED], 0
.piece:
    cmp r15, rbx
    jae .end
    mov rdi, r15
    mov rsi, rbx
    call cell
    mov r13, rax
    mov r14d, edx
    mov rax, [USED]
    add rax, r14
    cmp rax, [width]
    jbe .room
    mov rdi, [START]
    mov rsi, r15
    call push_trimmed
    mov [START], r15
    mov qword [USED], 0
.room:
    add [USED], r14
    add r15, r13
    jmp .piece
.fits:
    mov rax, [USED]
    test rax, rax
    jz .add
    add rax, r13
    cmp rax, [width]
    jbe .add
    mov rdi, [START]
    mov rsi, [STOP]
    call push_trimmed
    cmp qword [SPACE], 0
    jne .blank
    mov rax, [AT]
    mov [START], rax
    mov rax, [TCELLS]
    mov [USED], rax
    jmp .end
.blank:
    mov [START], rbx
    mov qword [USED], 0
    jmp .end
.add:
    add [USED], r13
.end:
    mov [STOP], rbx
    jmp .next
.last:
    mov rdi, [START]
    mov rsi, [STOP]
    cmp rdi, rsi
    jae .done
    call push_trimmed
.done:
    LEAVE
%undef START
%undef STOP
%undef USED
%undef AT
%undef TCELLS
%undef SPACE

; push_trimmed: the row from rdi to rsi without trailing space
PRIV push_trimmed
    ENTER
    mov rbx, rdi
    sub rsi, rdi
    call trim_end
    mov rdi, [dest]
    mov rsi, rbx
    mov rdx, rax
    call buf_append
    mov rdi, [dest]
    mov esi, 10
    call buf_byte
    LEAVE

; scr_display_rows: append the rows of a text to a buffer, each ended by '\n'.
; in  rdi = BUF*, rsi = text, rdx = length, rcx = cells (>= 1)
FUNC scr_display_rows
    ENTER 16
    mov [dest], rdi
    mov [width], rcx
    mov rbx, rsi                    ; position
    lea r12, [rsi + rdx]            ; end
    mov rdi, rsi
    mov rsi, rdx
    mov dl, 27
    call str_find_byte
    xor r15d, r15d                  ; styled
    cmp rax, -1
    setne r15b
    lea rdi, [outer]
    mov esi, TRK_size
    call mem_zero
    mov qword [L(0)], 0             ; not the first line
.line:
    mov rdi, rbx
    mov rsi, r12
    sub rsi, rbx
    mov dl, 10
    call str_find_byte
    mov r13, rax
    cmp rax, -1
    jne .have
    mov r13, r12
    sub r13, rbx
.have:
    test r15d, r15d
    jnz .styled
    mov rdi, rbx
    mov rsi, r13
    call wrap_plain
    jmp .advance
.styled:
    mov qword [lbuf + BUF.len], 0
    cmp qword [L(0)], 0
    je .bare
    lea rdi, [lbuf]
    lea rsi, [outer]
    call active
.bare:
    lea rdi, [lbuf]
    mov rsi, rbx
    mov rdx, r13
    call buf_append
    call wrap_one
    lea rdi, [outer]
    mov rsi, rbx
    mov rdx, r13
    call update
.advance:
    mov qword [L(0)], 1
    lea rax, [rbx + r13]
    cmp rax, r12
    jae .done
    lea rbx, [rax + 1]
    jmp .line
.done:
    LEAVE
