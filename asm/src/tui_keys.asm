; Terminal interface: turns the bytes of the terminal into keys, pastes and mouse reports.
; Specification: stdin_buffer.rs, terminal.rs, keyboard_protocol.rs.
%include "inc/typo.inc"
%include "src/tui.inc"

PASTE_MAX equ 16 * 1024 * 1024

section .bss
tui_in_paste: resq 1                ; 1 between ESC[200~ and ESC[201~
kitty_seen:   resq 1

section .rodata
paste_end: db 27, "[201~"
; final byte of CSI and SS3 sequences -> key
finals: db 'A', 'B', 'C', 'D', 'H', 'F'
finals_keys: dd K_UP, K_DOWN, K_RIGHT, K_LEFT, K_HOME, K_END
; number of a "CSI n ~" sequence -> key
tildes: dd 0, K_HOME, 0, K_DELETE, K_END, K_PGUP, K_PGDN, K_HOME, K_END

section .text

; tui_decode: handle what starts at the front of the input.
; in  rdi = bytes, rsi = count (> 0), rdx = 1 when nothing more will come for this
;     sequence (the escape timeout ran out)
; out rax = bytes consumed, 0 = wait for more
FUNC tui_decode
    ENTER 16
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    cmp qword [tui_in_paste], 0
    jne .paste
    movzx eax, byte [rbx]
    cmp al, 27
    je .escape
    cmp al, 32
    jb .control
    cmp al, 127
    je .backspace
    jb .ascii
    ; UTF-8
    mov ecx, 2
    cmp al, 0xe0
    jb .need
    mov ecx, 3
    cmp al, 0xf0
    jb .need
    mov ecx, 4
.need:
    cmp r12, rcx
    jae .whole
    test r13, r13
    jz .more
.whole:
    mov rdi, rbx
    lea rsi, [rbx + r12]
    call utf8_decode
    mov r14, rdx
    cmp eax, 0xfffd                 ; an invalid byte types nothing
    je .skip
    cmp eax, 0xa0
    jb .skip
    mov edi, eax
    call tui_key
.skip:
    mov rax, r14
    LEAVE
.ascii:
    mov edi, eax
    call tui_key
    mov eax, 1
    LEAVE
.backspace:
    mov edi, K_BACK
    call tui_key
    mov eax, 1
    LEAVE
.control:
    mov edi, eax
    call control_key
    mov rdi, rax
    call tui_key
    mov eax, 1
    LEAVE

.escape:
    cmp r12, 1
    ja .e2
    test r13, r13
    jz .more
.lone:
    mov edi, K_ESC
    call tui_key
    mov eax, 1
    LEAVE
.e2:
    mov al, [rbx + 1]
    cmp al, '['
    je .csi
    cmp al, 'O'
    je .ss3
    cmp al, ']'
    je .string
    cmp al, 'P'
    je .string
    cmp al, '_'
    je .string
    cmp al, 27
    je .double
    ; Alt + key
    mov r14d, 2
    cmp al, 127
    je .alt_back
    cmp al, 8
    je .alt_back
    cmp al, 32
    jb .alt_control
    cmp al, 0x80
    jae .lone
    movzx edi, al
    mov rax, M_ALT
    or rdi, rax
    call tui_key
    mov rax, r14
    LEAVE
.alt_back:
    mov rdi, M_ALT | K_BACK
    call tui_key
    mov rax, r14
    LEAVE
.alt_control:
    movzx edi, al
    call control_key
    mov rdi, M_ALT
    or rdi, rax
    call tui_key
    mov rax, r14
    LEAVE
.double:
    ; ESC ESC [ .. is Alt + that key; a lone pair is two escapes
    cmp r12, 3
    jb .wait_double
    mov al, [rbx + 2]
    cmp al, '['
    je .alt_seq
    cmp al, 'O'
    jne .lone
.alt_seq:
    lea rdi, [rbx + 1]
    lea rsi, [r12 - 1]
    mov rdx, M_ALT
    call sequence
    test rax, rax
    jz .maybe
    inc rax
    LEAVE
.wait_double:
    test r13, r13
    jz .more
    jmp .lone
.maybe:
    test r13, r13
    jnz .lone
    jmp .more
.ss3:
.csi:
    cmp r12, 3
    jae .seq
    test r13, r13
    jz .more
    ; Alt+[ or Alt+O typed by hand
    movzx edi, byte [rbx + 1]
    mov rax, M_ALT
    or rdi, rax
    call tui_key
    mov eax, 2
    LEAVE
.seq:
    mov rdi, rbx
    mov rsi, r12
    xor edx, edx
    call sequence
    test rax, rax
    jnz .out
    test r13, r13
    jz .more
    mov rax, r12                    ; a broken sequence is dropped
    LEAVE
.string:
    ; OSC, DCS, APC replies of the terminal: swallow up to BEL or ST
    mov r14d, 2
.str_next:
    cmp r14, r12
    jae .str_more
    mov al, [rbx + r14]
    inc r14
    cmp al, 7
    je .str_done
    cmp al, 27
    jne .str_next
    cmp r14, r12
    jae .str_more
    inc r14
.str_done:
    mov rax, r14
    LEAVE
.str_more:
    test r13, r13
    jz .more
    ; the user typed Alt+] and the like
    movzx edi, byte [rbx + 1]
    mov rax, M_ALT
    or rdi, rax
    call tui_key
    mov eax, 2
    LEAVE

.paste:
    mov rdi, rbx
    mov rsi, r12
    lea rdx, [paste_end]
    mov ecx, 6
    call str_find
    cmp rax, -1
    je .paste_wait
    mov r14, rax
    mov rdi, rbx
    mov rsi, rax
    call tui_paste
    mov qword [tui_in_paste], 0
    lea rax, [r14 + 6]
    LEAVE
.paste_wait:
    cmp r12, PASTE_MAX
    jb .more
    mov rdi, rbx                    ; an endless paste is taken in pieces
    lea rsi, [r12 - 6]
    call tui_paste
    lea rax, [r12 - 6]
    LEAVE
.more:
    xor eax, eax
.out:
    LEAVE

; control_key: the key of a byte below 32.  in edi = byte  out rax = key
PRIV control_key
    mov eax, K_ENTER
    cmp edi, 13
    je .done
    mov eax, K_TAB
    cmp edi, 9
    je .done
    mov eax, K_BACK
    cmp edi, 8
    je .done
    mov rax, M_CTRL
    cmp edi, 0
    je .space
    cmp edi, 27
    jae .high
    lea ecx, [rdi + 'a' - 1]
    or rax, rcx
.done:
    ret
.space:
    or rax, ' '
    ret
.high:
    lea ecx, [rdi + 64]             ; 28 \  29 ]  30 ^  31 _
    cmp edi, 31
    jne .h2
    mov ecx, '-'                    ; Ctrl+- sends 31
.h2:
    or rax, rcx
    ret

; sequence: one CSI or SS3 sequence.
; in  rdi = bytes starting with ESC, rsi = count (>= 2), rdx = modifiers to add
; out rax = bytes consumed, 0 = incomplete
PRIV sequence
    ENTER 64
%define PARAMS  L(0)            ; 4 numbers
%define SUB1    L(32)           ; first sub-parameter of parameter 1 (event type)
%define PREFIX  L(40)           ; '<', '?', '>' or 0
%define SHIFTED L(48)           ; kitty's shifted code
    mov rbx, rdi
    mov r12, rsi
    mov r15, rdx
    xor eax, eax
    mov [PARAMS], rax
    mov [L(8)], rax
    mov [L(16)], rax
    mov [L(24)], rax
    mov [SUB1], rax
    mov [PREFIX], rax
    mov [SHIFTED], rax
    cmp byte [rbx + 1], 'O'
    je .ss3
    mov r13d, 2                     ; position
    cmp r13, r12
    jae .incomplete
    mov al, [rbx + r13]
    cmp al, '<'
    je .prefix
    cmp al, '?'
    je .prefix
    cmp al, '>'
    jne .params
.prefix:
    mov [PREFIX], al
    inc r13
.params:
    xor r14d, r14d                  ; parameter index
    xor ecx, ecx                    ; sub-parameter index
.next:
    cmp r13, r12
    jae .incomplete
    cmp r13, 64
    ja .drop
    movzx eax, byte [rbx + r13]
    inc r13
    cmp al, ';'
    je .semi
    cmp al, ':'
    je .colon
    lea edx, [rax - '0']
    cmp edx, 9
    ja .final
    cmp r14, 4
    jae .next
    cmp ecx, 1
    je .subdigit
    test ecx, ecx
    jnz .next
    mov rsi, [PARAMS + r14 * 8]
    cmp rsi, 0x1fffff
    ja .next
    imul rsi, rsi, 10
    add rsi, rdx
    mov [PARAMS + r14 * 8], rsi
    jmp .next
.subdigit:
    lea rsi, [SHIFTED]
    test r14, r14
    jz .sub_add
    lea rsi, [SUB1]
    cmp r14, 1
    jne .next
.sub_add:
    cmp qword [rsi], 0x1fffff
    ja .next
    imul rdi, [rsi], 10
    add rdi, rdx
    mov [rsi], rdi
    jmp .next
.semi:
    inc r14
    xor ecx, ecx
    jmp .next
.colon:
    inc ecx
    jmp .next
.final:
    cmp al, 0x40
    jb .next
    mov r14d, eax                   ; final byte
    cmp byte [PREFIX], '<'
    je .mouse
    cmp byte [PREFIX], 0
    jne .reply
    cmp al, '~'
    je .tilde
    cmp al, 'u'
    je .kitty
    cmp al, 'Z'
    je .backtab
    ; arrows, home, end, F keys: CSI 1;mods X
    mov rax, [SUB1]
    cmp rax, 3
    je .consumed                    ; key released
    mov rsi, [PARAMS + 8]
    mov edi, r14d
    jmp .letter
.ss3:
    cmp r12, 3
    jb .incomplete
    movzx edi, byte [rbx + 2]
    mov r13d, 3
    xor esi, esi
    cmp edi, 'M'
    jne .letter
    mov edi, K_ENTER                ; keypad enter
    jmp .send
.letter:
    xor ecx, ecx
    lea r8, [finals]
.find:
    cmp dil, [r8 + rcx]
    je .found
    inc ecx
    cmp ecx, 6
    jb .find
    jmp .consumed
.found:
    lea r8, [finals_keys]
    mov edi, [r8 + rcx * 4]
    jmp .mods
.backtab:
    mov rdi, M_SHIFT | K_TAB
    jmp .send
.tilde:
    mov rax, [PARAMS]
    cmp rax, 200
    je .paste_start
    cmp rax, 201
    je .consumed
    cmp rax, 27
    je .other
    cmp qword [SUB1], 3
    je .consumed
    cmp rax, 8
    ja .consumed
    lea r8, [tildes]
    mov edi, [r8 + rax * 4]
    test edi, edi
    jz .consumed
    mov rsi, [PARAMS + 8]
    jmp .mods
.other:                             ; modifyOtherKeys: CSI 27;mods;code~
    mov rdi, [PARAMS + 16]
    mov rsi, [PARAMS + 8]
    jmp .code
.kitty:
    cmp qword [SUB1], 3
    je .consumed
    mov rdi, [PARAMS]
    mov rsi, [PARAMS + 8]
    ; a shifted printable reports what it types
    test rsi, rsi
    jz .code
    lea rax, [rsi - 1]
    and eax, 7
    cmp eax, 1
    jne .code
    cmp qword [SHIFTED], 0
    je .code
    mov rdi, [SHIFTED]
    xor esi, esi
.code:
    cmp rdi, 13
    mov eax, K_ENTER
    cmove rdi, rax
    cmp rdi, 57414                  ; keypad enter
    cmove rdi, rax
    cmp rdi, 9
    mov eax, K_TAB
    cmove rdi, rax
    cmp rdi, 27
    mov eax, K_ESC
    cmove rdi, rax
    cmp rdi, 127
    mov eax, K_BACK
    cmove rdi, rax
    cmp rdi, 8
    cmove rdi, rax
    cmp rdi, 32
    jb .consumed
    cmp rdi, 0xe000                 ; modifier and keypad keys of the private area
    jb .mods
    cmp rdi, 0xf8ff
    jbe .consumed
    cmp rdi, K_ESC
    ja .consumed
.mods:
    test rsi, rsi
    jz .send
    dec rsi
    and esi, 7                      ; shift, alt, ctrl; super and locks are ignored
    ; Shift + printable without the shifted form
    cmp esi, 1
    jne .with
    cmp edi, 'a'
    jb .with
    cmp edi, 'z'
    ja .with
    sub edi, 32
    xor esi, esi
.with:
    shl rsi, 32
    or rdi, rsi
.send:
    or rdi, r15
    call tui_key
    jmp .consumed
.paste_start:
    mov qword [tui_in_paste], 1
    jmp .consumed
.mouse:
    cmp r14d, 'M'
    je .mouse_go
    cmp r14d, 'm'
    jne .consumed
.mouse_go:
    mov rdi, [PARAMS]
    mov rsi, [PARAMS + 8]
    mov rdx, [PARAMS + 16]
    xor ecx, ecx
    cmp r14d, 'm'
    sete cl
    call tui_mouse
    jmp .consumed
.reply:
    cmp byte [PREFIX], '?'
    jne .consumed
    cmp r14d, 'u'
    jne .da
    mov qword [kitty_seen], 1
    jmp .consumed
.da:
    cmp r14d, 'c'
    jne .consumed
    mov rdi, [kitty_seen]
    call tui_probe_reply
.consumed:
    mov rax, r13
    LEAVE
.drop:
    mov rax, r13
    LEAVE
.incomplete:
    xor eax, eax
    LEAVE
