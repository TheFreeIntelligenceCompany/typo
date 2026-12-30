; Terminal interface: the multiline input editor. Text is UTF-8, the cursor a byte offset
; that always stands on a cluster boundary. Specification: editor.rs, editor_layout.rs,
; keybindings.rs (default keys).
%include "inc/typo.inc"
%include "src/tui.inc"

KILLS      equ 16
ACT_OTHER  equ 0
ACT_TYPE   equ 1
ACT_KILL   equ 2
ACT_YANK   equ 3
UNDO_MAX   equ 500
PASTE_LINES equ 10
PASTE_CHARS equ 1000

section .bss
alignb 16
text:       resb BUF_size
cursor:     resq 1
width:      resq 1                  ; wrap width of the last drawing
column:     resq 1                  ; wanted column of up and down + 1, 0 = none
action:     resq 1                  ; ACT_* of the previous key
jump:       resq 1                  ; 1 forward, -1 backward while a target is awaited
history:    resb BUF_size           ; STR rows, texts in arena_perm
hist_pos:   resq 1                  ; entries back from the newest, 0 = the draft
draft:      resb BUF_size
undo_arena: resb ARENA_size
undo:       resb BUF_size           ; rows of ptr, len, cursor
pastes:     resb BUF_size           ; STR rows, texts in arena_perm
kills:      resb BUF_size * KILLS
kill_top:   resq 1                  ; newest entry
kill_n:     resq 1
yank_at:    resq 1                  ; where the last yank started
yank_i:     resq 1                  ; entries back from the newest
lines:      resb BUF_size           ; visual lines: start, end
scroll:     resq 1                  ; first visual line shown
out_tmp:    resb BUF_size
tui_ed_width: resq 1

section .rodata
paste_head: db "[paste #"
s_dash: db 0xe2, 0x94, 0x80         ; ─
s_up:   db 0xe2, 0x86, 0x91         ; ↑
s_down: db 0xe2, 0x86, 0x93         ; ↓

align 8
keys:
    dq K_LEFT, ed_left
    dq M_CTRL | 'b', ed_left
    dq K_RIGHT, ed_right
    dq M_CTRL | 'f', ed_right
    dq M_ALT | K_LEFT, ed_word_left
    dq M_CTRL | K_LEFT, ed_word_left
    dq M_ALT | 'b', ed_word_left
    dq M_ALT | K_RIGHT, ed_word_right
    dq M_CTRL | K_RIGHT, ed_word_right
    dq M_ALT | 'f', ed_word_right
    dq K_HOME, ed_home
    dq M_CTRL | K_HOME, ed_home
    dq M_CTRL | 'a', ed_home
    dq K_END, ed_end
    dq M_CTRL | K_END, ed_end
    dq M_CTRL | 'e', ed_end
    dq K_BACK, ed_backspace
    dq M_SHIFT | K_BACK, ed_backspace
    dq K_DELETE, ed_delete
    dq M_SHIFT | K_DELETE, ed_delete
    dq M_CTRL | 'd', ed_delete
    dq M_CTRL | 'w', ed_kill_word_back
    dq M_ALT | K_BACK, ed_kill_word_back
    dq M_CTRL | K_BACK, ed_kill_word_back
    dq M_ALT | 'd', ed_kill_word_forward
    dq M_ALT | K_DELETE, ed_kill_word_forward
    dq M_CTRL | 'u', ed_kill_start
    dq M_CTRL | 'k', ed_kill_end
    dq M_CTRL | 'y', ed_yank
    dq M_ALT | 'y', ed_yank_pop
    dq M_CTRL | '-', ed_undo
    dq M_CTRL | '_', ed_undo
    dq M_SHIFT | K_ENTER, ed_newline
    dq M_CTRL | K_ENTER, ed_newline
    dq M_CTRL | 'j', ed_newline
    dq K_UP, ed_up
    dq K_DOWN, ed_down
    dq K_PGUP, ed_page_up
    dq K_PGDN, ed_page_down
    dq M_CTRL | ']', ed_jump_forward
    dq M_CTRL | M_ALT | ']', ed_jump_back
keys_end:

section .text

; ---- clusters ----

; marker_len: length of the paste marker that starts at an offset, or 0. Only markers of
; pastes that exist count.  in rdi = offset  out rax
PRIV marker_len
    ENTER
    mov rbx, [text + BUF.ptr]
    mov r12, [text + BUF.len]
    sub r12, rdi
    add rbx, rdi
    cmp r12, 10
    jb .no
    cmp byte [rbx], '['
    jne .no
    mov rax, [rbx]
    cmp rax, [paste_head]
    jne .no
    xor r13d, r13d                  ; the number
    mov r14d, 8
.digits:
    cmp r14, r12
    jae .no
    movzx eax, byte [rbx + r14]
    sub eax, '0'
    cmp eax, 9
    ja .after
    imul r13, r13, 10
    add r13, rax
    inc r14
    cmp r14, 20
    jb .digits
.after:
    mov rax, r13
    dec rax
    shl rax, 4
    cmp rax, [pastes + BUF.len]
    jae .no
.close:
    inc r14
    cmp r14, r12
    jae .no
    cmp r14, 48
    ja .no
    cmp byte [rbx + r14], ']'
    jne .close
    lea rax, [r14 + 1]
    LEAVE
.no:
    xor eax, eax
    LEAVE

; next_pos: the boundary after an offset.  in rdi = offset < length  out rax
PRIV next_pos
    ENTER
    mov rbx, rdi
    call marker_len
    test rax, rax
    jnz .add
    mov rsi, [text + BUF.ptr]
    lea rdi, [rsi + rbx]
    add rsi, [text + BUF.len]
    mov eax, 1
    cmp byte [rdi], 10
    je .add
    call tui_cluster
.add:
    add rax, rbx
    LEAVE

; line_start / line_end: of the logical line around an offset.  in rdi = offset  out rax
PRIV line_start
    mov rsi, [text + BUF.ptr]
    mov rax, rdi
.back:
    test rax, rax
    jz .done
    cmp byte [rsi + rax - 1], 10
    je .done
    dec rax
    jmp .back
.done:
    ret
PRIV line_end
    mov rsi, [text + BUF.ptr]
    mov rax, rdi
.next:
    cmp rax, [text + BUF.len]
    jae .done
    cmp byte [rsi + rax], 10
    je .done
    inc rax
    jmp .next
.done:
    ret

; prev_pos: the boundary before an offset.  in rdi = offset > 0  out rax
PRIV prev_pos
    ENTER
    mov r12, rdi
    mov rax, [text + BUF.ptr]
    cmp byte [rax + rdi - 1], 10
    jne .walk
    lea rax, [rdi - 1]
    LEAVE
.walk:
    call line_start
    mov rbx, rax
.next:
    mov rdi, rbx
    call next_pos
    cmp rax, r12
    jae .done
    mov rbx, rax
    jmp .next
.done:
    mov rax, rbx
    LEAVE

; class_at: 0 space or newline, 1 letter, digit or _, 2 punctuation, 3 paste marker
; in rdi = offset < length  out eax
PRIV class_at
    ENTER
    mov rbx, rdi
    call marker_len
    test rax, rax
    mov eax, 3
    jnz .done
    mov rax, [text + BUF.ptr]
    movzx edi, byte [rax + rbx]
    xor eax, eax
    cmp edi, ' '
    jbe .done
    mov eax, 1
    cmp edi, 0x80
    jae .done
    cmp edi, '_'
    je .done
    mov ecx, edi
    sub ecx, '0'
    cmp ecx, 9
    jbe .done
    or edi, 32
    sub edi, 'a'
    cmp edi, 25
    jbe .done
    mov eax, 2
.done:
    LEAVE

; word_back: where the word before the cursor starts.  out rax
PRIV word_back
    ENTER
    mov rbx, [cursor]
    xor r13d, r13d                  ; class of the word, once met
.next:
    test rbx, rbx
    jz .done
    mov rdi, rbx
    call prev_pos
    mov r12, rax
    mov rdi, rax
    call class_at
    test eax, eax
    jnz .word
    test r13d, r13d
    jnz .done
    jmp .take
.word:
    test r13d, r13d
    jz .first
    cmp eax, r13d
    jne .done
.first:
    mov r13d, eax
    cmp eax, 3
    jne .take
    mov rbx, r12
    jmp .done
.take:
    mov rbx, r12
    jmp .next
.done:
    mov rax, rbx
    LEAVE

; word_forward: where the word after the cursor ends.  out rax
PRIV word_forward
    ENTER
    mov rbx, [cursor]
    xor r13d, r13d
.next:
    cmp rbx, [text + BUF.len]
    jae .done
    mov rdi, rbx
    call class_at
    test eax, eax
    jnz .word
    test r13d, r13d
    jnz .done
    jmp .take
.word:
    test r13d, r13d
    jz .first
    cmp eax, r13d
    jne .done
.first:
    mov r13d, eax
    cmp eax, 3
    jne .take
    mov rdi, rbx
    call next_pos
    mov rbx, rax
    jmp .done
.take:
    mov rdi, rbx
    call next_pos
    mov rbx, rax
    jmp .next
.done:
    mov rax, rbx
    LEAVE

; ---- changes ----

; snapshot: remember the text for undo.
PRIV snapshot
    ENTER 32
    cmp qword [undo + BUF.len], UNDO_MAX * 24
    jb .room
    lea rdi, [undo]
    mov esi, 24
    call buf_consume                ; the oldest goes; its text stays until the next clear
.room:
    lea rdi, [undo_arena]
    mov rsi, [text + BUF.ptr]
    mov rdx, [text + BUF.len]
    call arena_dup
    mov [L(0)], rax
    mov [L(8)], rdx
    mov rax, [cursor]
    mov [L(16)], rax
    lea rdi, [undo]
    lea rsi, [L(0)]
    mov edx, 24
    call buf_append
    LEAVE

; splice: replace [rdi, rsi) by the text rdx, rcx (not from inside the buffer) and put the
; cursor after it.
PRIV splice
    ENTER
    mov r12, rdi                    ; from
    mov r13, rsi                    ; to
    mov r14, rdx
    mov r15, rcx
    lea rdi, [text]
    mov rsi, r15
    call buf_reserve
    mov rax, [text + BUF.ptr]
    lea rdi, [rax + r12]
    add rdi, r15
    lea rsi, [rax + r13]
    mov rdx, [text + BUF.len]
    sub rdx, r13
    call mem_move
    mov rdi, [text + BUF.ptr]
    add rdi, r12
    mov rsi, r14
    mov rdx, r15
    call mem_copy
    mov rax, r13
    sub rax, r12
    neg rax
    add rax, r15
    add [text + BUF.len], rax
    add r12, r15
    mov [cursor], r12
    LEAVE

; tui_ed_insert: put text at the cursor; typing groups into one undo step per word.
; in  rdi, rsi = clean text
FUNC tui_ed_insert
    ENTER
    mov rbx, rdi
    mov r12, rsi
    test rsi, rsi
    jz .done
    cmp qword [action], ACT_TYPE
    jne .save
    cmp byte [rbx], ' '
    jne .kept
.save:
    call snapshot
.kept:
    mov rdi, [cursor]
    mov rsi, rdi
    mov rdx, rbx
    mov rcx, r12
    call splice
    mov qword [action], ACT_TYPE
    mov qword [column], 0
    mov qword [hist_pos], 0
.done:
    LEAVE

; tui_ed_paste: pasted text. A long paste shows as a marker and is put back on submit.
; in  rdi, rsi = raw bytes from the terminal
FUNC tui_ed_paste
    ENTER 96
%define CLEAN L(0)              ; BUF
%define MARK  L(32)             ; BUF
    mov rbx, rdi
    mov r12, rsi
    xor eax, eax
    mov [CLEAN], rax
    mov [CLEAN + 8], rax
    mov [CLEAN + 16], rax
    mov [MARK], rax
    mov [MARK + 8], rax
    mov [MARK + 16], rax
    lea rdi, [CLEAN]
    mov rsi, rbx
    mov rdx, r12
    call tui_clean
    mov rbx, [CLEAN + BUF.ptr]
    mov r12, [CLEAN + BUF.len]
    test r12, r12
    jz .done
    xor r13d, r13d                  ; newlines
    xor ecx, ecx
.count:
    cmp byte [rbx + rcx], 10
    jne .c2
    inc r13
.c2:
    inc rcx
    cmp rcx, r12
    jb .count
    mov qword [action], ACT_OTHER
    inc r13                         ; lines
    cmp r13, PASTE_LINES
    ja .mark
    cmp r12, PASTE_CHARS
    ja .mark
    mov rdi, rbx
    mov rsi, r12
    call tui_ed_insert
    jmp .end
.mark:
    lea rdi, [arena_perm]
    mov rsi, rbx
    mov rdx, r12
    call arena_dup
    lea rdi, [pastes]
    mov rsi, rax
    call buf_str
    mov rax, [pastes + BUF.len]
    shr rax, 4
    mov r14, rax
    lea rbx, [MARK]
    cmp r13, PASTE_LINES
    jbe .chars
    BFMT rbx, "[paste #%u +%u lines]", r14, r13
    jmp .put
.chars:
    BFMT rbx, "[paste #%u %u chars]", r14, r12
.put:
    call snapshot
    mov rdi, [cursor]
    mov rsi, rdi
    mov rdx, [MARK + BUF.ptr]
    mov rcx, [MARK + BUF.len]
    call splice
.end:
    mov qword [action], ACT_OTHER
.done:
    lea rdi, [CLEAN]
    call buf_free
    lea rdi, [MARK]
    call buf_free
    LEAVE

; tui_ed_expand: the text with the paste markers replaced by what was pasted.
; in  rdi = BUF* to append to
FUNC tui_ed_expand
    ENTER
    mov rbx, rdi
    xor r12d, r12d                  ; position
    xor r13d, r13d                  ; start of the plain stretch
.next:
    cmp r12, [text + BUF.len]
    jae .tail
    mov rdi, r12
    call marker_len
    test rax, rax
    jz .plain
    mov r14, rax
    mov rsi, [text + BUF.ptr]
    add rsi, r13
    mov rdi, rbx
    mov rdx, r12
    sub rdx, r13
    call buf_append
    mov rsi, [text + BUF.ptr]
    lea rsi, [rsi + r12 + 8]
    xor eax, eax
.num:
    movzx ecx, byte [rsi]
    sub ecx, '0'
    cmp ecx, 9
    ja .got
    imul rax, rax, 10
    add rax, rcx
    inc rsi
    jmp .num
.got:
    dec rax
    shl rax, 4
    add rax, [pastes + BUF.ptr]
    mov rdi, rbx
    mov rsi, [rax + STR.ptr]
    mov rdx, [rax + STR.len]
    call buf_append
    add r12, r14
    mov r13, r12
    jmp .next
.plain:
    inc r12
    jmp .next
.tail:
    mov rsi, [text + BUF.ptr]
    add rsi, r13
    mov rdi, rbx
    mov rdx, [text + BUF.len]
    sub rdx, r13
    call buf_append
    LEAVE

; tui_ed_text: out rax, rdx = the text as shown
FUNC tui_ed_text
    mov rax, [text + BUF.ptr]
    mov rdx, [text + BUF.len]
    ret
; tui_ed_cursor: out rax = byte offset
FUNC tui_ed_cursor
    mov rax, [cursor]
    ret

; tui_ed_set: replace the text (as one undo step); the cursor goes to the end.
; in  rdi, rsi = clean text, not from inside the editor
FUNC tui_ed_set
    ENTER
    mov rbx, rdi
    mov r12, rsi
    call snapshot
    xor edi, edi
    mov rsi, [text + BUF.len]
    mov rdx, rbx
    mov rcx, r12
    call splice
    mov qword [action], ACT_OTHER
    mov qword [column], 0
    LEAVE

; tui_ed_clear: empty the editor and forget the undo steps.
FUNC tui_ed_clear
    ENTER
    mov qword [text + BUF.len], 0
    mov qword [cursor], 0
    mov qword [column], 0
    mov qword [action], 0
    mov qword [jump], 0
    mov qword [hist_pos], 0
    mov qword [scroll], 0
    mov qword [undo + BUF.len], 0
    lea rdi, [undo_arena]
    call arena_reset
    LEAVE

; tui_ed_history_add: in rdi, rsi = a submitted prompt
FUNC tui_ed_history_add
    ENTER
    mov rbx, rdi
    mov r12, rsi
    test rsi, rsi
    jz .done
    mov rax, [history + BUF.len]
    test rax, rax
    jz .add
    add rax, [history + BUF.ptr]
    mov rdi, [rax - STR_size]
    mov rsi, [rax - STR_size + STR.len]
    mov rdx, rbx
    mov rcx, r12
    call str_eq
    test eax, eax
    jnz .done
.add:
    lea rdi, [arena_perm]
    mov rsi, rbx
    mov rdx, r12
    call arena_dup
    lea rdi, [history]
    mov rsi, rax
    call buf_str
.done:
    mov qword [hist_pos], 0
    LEAVE

; ---- key actions ----

PRIV ed_left
    ENTER
    mov rdi, [cursor]
    test rdi, rdi
    jz .done
    call prev_pos
    mov [cursor], rax
.done:
    mov qword [column], 0
    LEAVE
PRIV ed_right
    ENTER
    mov rdi, [cursor]
    cmp rdi, [text + BUF.len]
    jae .done
    call next_pos
    mov [cursor], rax
.done:
    mov qword [column], 0
    LEAVE
PRIV ed_word_left
    ENTER
    call word_back
    mov [cursor], rax
    mov qword [column], 0
    LEAVE
PRIV ed_word_right
    ENTER
    call word_forward
    mov [cursor], rax
    mov qword [column], 0
    LEAVE
PRIV ed_home
    ENTER
    mov rdi, [cursor]
    call line_start
    mov [cursor], rax
    mov qword [column], 0
    LEAVE
PRIV ed_end
    ENTER
    mov rdi, [cursor]
    call line_end
    mov [cursor], rax
    mov qword [column], 0
    LEAVE

; erase: remove [rdi, rsi) as one undo step
PRIV erase
    ENTER
    mov rbx, rdi
    mov r12, rsi
    cmp rdi, rsi
    jae .done
    call snapshot
    mov rdi, rbx
    mov rsi, r12
    xor edx, edx
    xor ecx, ecx
    call splice
    mov qword [column], 0
.done:
    LEAVE

PRIV ed_backspace
    ENTER
    mov rdi, [cursor]
    test rdi, rdi
    jz .done
    call prev_pos
    mov rdi, rax
    mov rsi, [cursor]
    call erase
.done:
    LEAVE
PRIV ed_delete
    ENTER
    mov rdi, [cursor]
    cmp rdi, [text + BUF.len]
    jae .done
    call next_pos
    mov rdi, [cursor]
    mov rsi, rax
    call erase
.done:
    LEAVE
PRIV ed_newline
    ENTER 16
    mov qword [action], ACT_OTHER
    mov byte [L(0)], 10
    lea rdi, [L(0)]
    mov esi, 1
    call tui_ed_insert
    mov qword [action], ACT_OTHER
    LEAVE

; kill: cut [rdi, rsi) into the kill ring. edx = 1 when it lies before the cursor, so that
; consecutive kills join in reading order; rcx = the previous action.
PRIV kill
    ENTER 48
    mov rbx, rdi
    mov r12, rsi
    mov r13d, edx
    cmp rdi, rsi
    jae .done
    cmp rcx, ACT_KILL
    je .join
    mov rax, [kill_top]
    inc rax
    and rax, KILLS - 1
    mov [kill_top], rax
    cmp qword [kill_n], KILLS
    jae .fresh
    inc qword [kill_n]
.fresh:
    imul rax, [kill_top], BUF_size
    lea r14, [kills]
    add r14, rax
    mov qword [r14 + BUF.len], 0
    jmp .take
.join:
    imul rax, [kill_top], BUF_size
    lea r14, [kills]
    add r14, rax
.take:
    mov r15, r12
    sub r15, rbx                    ; length cut
    mov rdi, r14
    mov rsi, r15
    call buf_reserve
    test r13d, r13d
    jz .after
    mov rdi, [r14 + BUF.ptr]
    add rdi, r15
    mov rsi, [r14 + BUF.ptr]
    mov rdx, [r14 + BUF.len]
    call mem_move
    mov rdi, [r14 + BUF.ptr]
    jmp .copy
.after:
    mov rdi, [r14 + BUF.ptr]
    add rdi, [r14 + BUF.len]
.copy:
    mov rsi, [text + BUF.ptr]
    add rsi, rbx
    mov rdx, r15
    call mem_copy
    add [r14 + BUF.len], r15
    mov rdi, rbx
    mov rsi, r12
    call erase
    mov qword [action], ACT_KILL
.done:
    LEAVE

PRIV ed_kill_word_back
    ENTER
    mov rbx, [action]
    call word_back
    mov rdi, rax
    mov rsi, [cursor]
    mov edx, 1
    mov rcx, rbx
    call kill
    LEAVE
PRIV ed_kill_word_forward
    ENTER
    mov rbx, [action]
    call word_forward
    mov rsi, rax
    mov rdi, [cursor]
    xor edx, edx
    mov rcx, rbx
    call kill
    LEAVE
PRIV ed_kill_start
    ENTER
    mov rbx, [action]
    mov rdi, [cursor]
    call line_start
    cmp rax, [cursor]
    jne .go
    test rax, rax                   ; at the start of a line: join it to the one above
    jz .go
    dec rax
.go:
    mov rdi, rax
    mov rsi, [cursor]
    mov edx, 1
    mov rcx, rbx
    call kill
    LEAVE
PRIV ed_kill_end
    ENTER
    mov rbx, [action]
    mov rdi, [cursor]
    call line_end
    cmp rax, [cursor]
    jne .go
    cmp rax, [text + BUF.len]
    jae .go
    inc rax                         ; at the end of a line: take the newline
.go:
    mov rsi, rax
    mov rdi, [cursor]
    xor edx, edx
    mov rcx, rbx
    call kill
    LEAVE

; kill_entry: in rax = entries back from the newest  out rax = BUF*
PRIV kill_entry
    mov rcx, [kill_top]
    sub rcx, rax
    and rcx, KILLS - 1
    imul rcx, rcx, BUF_size
    lea rax, [kills]
    add rax, rcx
    ret

PRIV ed_yank
    ENTER
    cmp qword [kill_n], 0
    je .done
    call snapshot
    mov rax, [cursor]
    mov [yank_at], rax
    mov qword [yank_i], 0
    xor eax, eax
    call kill_entry
    mov rdi, [cursor]
    mov rsi, rdi
    mov rdx, [rax + BUF.ptr]
    mov rcx, [rax + BUF.len]
    call splice
    mov qword [action], ACT_YANK
.done:
    LEAVE
PRIV ed_yank_pop
    ENTER
    cmp qword [action], ACT_YANK
    jne .done
    cmp qword [kill_n], 1
    jbe .done
    call snapshot
    mov rax, [yank_i]
    inc rax
    cmp rax, [kill_n]
    jb .in
    xor eax, eax
.in:
    mov [yank_i], rax
    call kill_entry
    mov rdi, [yank_at]
    mov rsi, [cursor]
    mov rdx, [rax + BUF.ptr]
    mov rcx, [rax + BUF.len]
    call splice
    mov qword [action], ACT_YANK
.done:
    LEAVE

PRIV ed_undo
    ENTER
    mov rax, [undo + BUF.len]
    test rax, rax
    jz .done
    sub rax, 24
    mov [undo + BUF.len], rax
    add rax, [undo + BUF.ptr]
    mov rbx, rax
    xor edi, edi
    mov rsi, [text + BUF.len]
    mov rdx, [rbx]
    mov rcx, [rbx + 8]
    call splice
    mov rax, [rbx + 16]
    mov [cursor], rax
    mov qword [column], 0
.done:
    mov qword [action], ACT_OTHER
    LEAVE

; ---- jump to a character ----
PRIV ed_jump_forward
    mov qword [jump], 1
    ret
PRIV ed_jump_back
    mov qword [jump], -1
    ret

; jump_to: move to the next occurrence of a character.  in edi = code point
PRIV jump_to
    ENTER 16
    mov esi, edi
    lea rdi, [L(0)]
    xchg rdi, rsi
    call utf8_encode
    mov r14, rax                    ; its length
    mov rbx, [cursor]
.next:
    cmp qword [jump], 0
    jl .back
    cmp rbx, [text + BUF.len]
    jae .done
    mov rdi, rbx
    call next_pos
    mov rbx, rax
    jmp .test
.back:
    test rbx, rbx
    jz .done
    mov rdi, rbx
    call prev_pos
    mov rbx, rax
.test:
    mov rax, [text + BUF.len]
    sub rax, rbx
    cmp rax, r14
    jb .next
    mov rsi, [text + BUF.ptr]
    add rsi, rbx
    lea rdi, [L(0)]
    mov rcx, r14
    repe cmpsb
    jne .next
    mov [cursor], rbx
.done:
    mov qword [jump], 0
    mov qword [column], 0
    LEAVE

; ---- visual lines ----

; layout: split the text into the rows of the screen at width [width], as wrap_line of
; display_rows.rs does: a row is broken before the word that does not fit, or at the
; cluster itself when the word alone is wider than the row.
PRIV layout
    ENTER 64
%define SPACE_AT  L(24)         ; offset of the word that could start the next row
%define SPACE_W   L(32)         ; cells in the row before it
%define WAS_SPACE L(40)
    mov qword [lines + BUF.len], 0
    xor ebx, ebx                    ; row start
    xor r12d, r12d                  ; position
    xor r13d, r13d                  ; cells in the row
    mov qword [SPACE_AT], 0
    mov qword [WAS_SPACE], 0
.next:
    cmp r12, [text + BUF.len]
    jae .last
    mov rax, [text + BUF.ptr]
    cmp byte [rax + r12], 10
    je .newline
    mov rdi, r12
    call next_pos
    mov r15, rax                    ; end of the cluster
    mov rdi, [text + BUF.ptr]
    add rdi, r12
    mov rsi, r15
    sub rsi, r12
    call tui_text_width
    mov r14, rax                    ; its cells
    mov rax, [text + BUF.ptr]
    movzx eax, byte [rax + r12]
    xor ecx, ecx
    cmp al, ' '
    sete cl
    test ecx, ecx
    jnz .spaced
    cmp qword [WAS_SPACE], 0
    je .spaced
    mov [SPACE_AT], r12
    mov [SPACE_W], r13
.spaced:
    mov [WAS_SPACE], rcx
    lea rax, [r13 + r14]
    cmp rax, [width]
    jbe .fits
    cmp r12, rbx
    jbe .fits
    ; the row is full
    mov r8, r12                     ; where it ends
    mov r9, r13                     ; cells it takes with it
    cmp [SPACE_AT], rbx
    jbe .cut
    mov rax, r13
    sub rax, [SPACE_W]
    add rax, r14
    cmp rax, [width]
    ja .cut
    mov r8, [SPACE_AT]
    mov r9, [SPACE_W]
.cut:
    mov [L(0)], rbx
    mov [L(8)], r8
    sub r13, r9
    mov rbx, r8
    mov qword [SPACE_AT], 0
    lea rdi, [lines]
    lea rsi, [L(0)]
    mov edx, 16
    call buf_append
.fits:
    add r13, r14
    mov r12, r15
    jmp .next
.newline:
    mov [L(0)], rbx
    mov [L(8)], r12
    lea rdi, [lines]
    lea rsi, [L(0)]
    mov edx, 16
    call buf_append
    inc r12
    mov rbx, r12
    xor r13d, r13d
    mov qword [SPACE_AT], 0
    mov qword [WAS_SPACE], 0
    jmp .next
.last:
    mov [L(0)], rbx
    mov [L(8)], r12
    lea rdi, [lines]
    lea rsi, [L(0)]
    mov edx, 16
    call buf_append
    LEAVE

; cursor_row: the visual line of the cursor, after layout.  out rax = index
PRIV cursor_row
    mov rsi, [lines + BUF.ptr]
    mov rdx, [lines + BUF.len]
    shr rdx, 4
    xor eax, eax
    mov rcx, [cursor]
.next:
    lea r8, [rax + 1]
    cmp r8, rdx
    jae .done
    mov r9, r8
    shl r9, 4
    cmp rcx, [rsi + r9]             ; before the next row starts
    jb .done
    mov rax, r8
    jmp .next
.done:
    ret

; to_row: put the cursor on visual line rdi at the wanted column.
PRIV to_row
    ENTER
    mov r15, rdi
    call cursor_row
    shl rax, 4
    add rax, [lines + BUF.ptr]
    mov rbx, [rax]
    cmp qword [column], 0
    jne .have
    mov rdi, [text + BUF.ptr]
    add rdi, rbx
    mov rsi, [cursor]
    sub rsi, rbx
    call tui_text_width
    inc rax
    mov [column], rax
.have:
    shl r15, 4
    add r15, [lines + BUF.ptr]
    mov rbx, [r15]                  ; start of the row
    mov r12, [r15 + 8]              ; end
    mov r13, [column]
    dec r13
.walk:
    cmp rbx, r12
    jae .done
    mov rdi, rbx
    call next_pos
    mov r14, rax
    mov rdi, [text + BUF.ptr]
    add rdi, rbx
    mov rsi, r14
    sub rsi, rbx
    call tui_text_width
    cmp rax, r13
    ja .done
    sub r13, rax
    ; the end of a wrapped row belongs to the next one
    cmp r14, r12
    jb .step
    cmp r12, [text + BUF.len]
    jae .step
    mov rax, [text + BUF.ptr]
    cmp byte [rax + r12], 10
    jne .done
.step:
    mov rbx, r14
    jmp .walk
.done:
    mov [cursor], rbx
    LEAVE

; recall: show history entry number [hist_pos] back, or the draft.
PRIV recall
    ENTER
    mov rax, [hist_pos]
    test rax, rax
    jz .draft
    shl rax, 4
    mov rsi, [history + BUF.ptr]
    add rsi, [history + BUF.len]
    sub rsi, rax
    mov rbx, [rsi + STR.ptr]
    mov r12, [rsi + STR.len]
    jmp .set
.draft:
    mov rbx, [draft + BUF.ptr]
    mov r12, [draft + BUF.len]
.set:
    xor edi, edi
    mov rsi, [text + BUF.len]
    mov rdx, rbx
    mov rcx, r12
    call splice
    mov qword [column], 0
    LEAVE

PRIV ed_up
    ENTER
    call layout
    call cursor_row
    test rax, rax
    jz .top
    lea rdi, [rax - 1]
    call to_row
    LEAVE
.top:
    mov rax, [history + BUF.len]
    shr rax, 4
    cmp [hist_pos], rax
    jae .start
    cmp qword [hist_pos], 0
    jne .older
    cmp qword [text + BUF.len], 0
    jne .start
    mov qword [draft + BUF.len], 0
.older:
    inc qword [hist_pos]
    call recall
    LEAVE
.start:
    call ed_home
    LEAVE

PRIV ed_down
    ENTER
    call layout
    call cursor_row
    mov rcx, [lines + BUF.len]
    shr rcx, 4
    inc rax
    cmp rax, rcx
    jae .bottom
    mov rdi, rax
    call to_row
    LEAVE
.bottom:
    cmp qword [hist_pos], 0
    je .end
    dec qword [hist_pos]
    call recall
    LEAVE
.end:
    call ed_end
    LEAVE

PRIV ed_page_up
    ENTER
    mov ebx, 5
.again:
    call layout
    call cursor_row
    test rax, rax
    jz .done
    lea rdi, [rax - 1]
    call to_row
    dec ebx
    jnz .again
.done:
    LEAVE
PRIV ed_page_down
    ENTER
    mov ebx, 5
.again:
    call layout
    call cursor_row
    mov rcx, [lines + BUF.len]
    shr rcx, 4
    inc rax
    cmp rax, rcx
    jae .done
    mov rdi, rax
    call to_row
    dec ebx
    jnz .again
.done:
    LEAVE

; tui_ed_key: act on a key.  in rdi = key  out eax = 1 when the editor used it
FUNC tui_ed_key
    ENTER
    mov rbx, rdi
    cmp qword [jump], 0
    je .table
    cmp rbx, K_UP                   ; a printable character is the jump target
    jae .drop_jump
    cmp rbx, 32
    jb .drop_jump
    mov edi, ebx
    call jump_to
    jmp .used
.drop_jump:
    mov qword [jump], 0
.table:
    lea r12, [keys]
.find:
    cmp rbx, [r12]
    je .found
    add r12, 16
    lea rax, [keys_end]
    cmp r12, rax
    jb .find
    ; a character without modifiers, or with Shift
    mov rax, rbx
    mov rcx, M_SHIFT
    not rcx
    and rax, rcx
    cmp rax, K_UP
    jae .unused
    cmp rax, 32
    jb .unused
    mov edi, eax
    lea rsi, [out_tmp]
    push rax
    push rax
    mov qword [out_tmp + BUF.len], 0
    mov rdi, rsi
    mov rsi, rax
    call buf_char
    pop rax
    pop rax
    mov rdi, [out_tmp + BUF.ptr]
    mov rsi, [out_tmp + BUF.len]
    call tui_ed_insert
    jmp .used
.found:
    mov r13, [action]
    call [r12 + 8]
    ; an action that is not typing, killing or yanking ends those runs
    cmp [action], r13
    jne .used
    mov rax, [r12 + 8]
    lea rcx, [ed_kill_word_back]
    cmp rax, rcx
    jb .reset
    lea rcx, [ed_undo]
    cmp rax, rcx
    jb .used
.reset:
    mov qword [action], ACT_OTHER
.used:
    mov eax, 1
    LEAVE
.unused:
    xor eax, eax
    LEAVE

; ---- drawing ----

; border: a rule of the width, with "↑ N more" or "↓ N more" in it.
; in  rbx = BUF*, r12 = columns, r13 = hidden rows, r14 = arrow (3 bytes)
PRIV border
    ENTER 16
    BFMT rbx, "%c[38;5;59m", 27
    mov r15, r12
    test r13, r13
    jz .fill
    mov ecx, 3
.lead:
    push rcx
    push rcx
    mov rdi, rbx
    lea rsi, [s_dash]
    mov edx, 3
    call buf_append
    pop rcx
    pop rcx
    dec ecx
    jnz .lead
    mov eax, 3
    BFMT rbx, " %s %u more ", r14, rax, r13
    sub r15, 13
    mov rax, r13
.digits:
    cmp rax, 10
    jb .fill
    dec r15
    xor edx, edx
    mov ecx, 10
    div rcx
    jmp .digits
.fill:
    test r15, r15
    jle .done
    mov rdi, rbx
    lea rsi, [s_dash]
    mov edx, 3
    call buf_append
    dec r15
    jmp .fill
.done:
    BFMT rbx, "%c[0m%c", 27, 10
    LEAVE

; tui_ed_render: append the editor with its borders.
; in  rdi = BUF*, rsi = columns, rdx = most text rows
FUNC tui_ed_render
    ENTER 64
    mov rbx, rdi
    mov r12, rsi
    mov [L(0)], rdx
    lea rax, [rsi - 2]
    cmp rax, 1
    jge .w
    mov eax, 1
.w:
    mov [width], rax
    mov [tui_ed_width], rax
    call layout
    call cursor_row
    mov [L(8)], rax                 ; cursor row
    ; keep the cursor in view
    cmp rax, [scroll]
    jae .s1
    mov [scroll], rax
.s1:
    mov rcx, [scroll]
    add rcx, [L(0)]
    cmp rax, rcx
    jb .s2
    sub rax, [L(0)]
    inc rax
    mov [scroll], rax
.s2:
    mov rax, [lines + BUF.len]
    shr rax, 4
    mov [L(16)], rax                ; rows
    sub rax, [L(0)]
    jg .s3
    xor eax, eax
.s3:
    cmp [scroll], rax
    jbe .s4
    mov [scroll], rax
.s4:
    mov r13, [scroll]
    lea r14, [s_up]
    call border
    mov r15, [scroll]
.row:
    cmp r15, [L(16)]
    jae .bottom
    mov rax, [scroll]
    add rax, [L(0)]
    cmp r15, rax
    jae .bottom
    mov rax, r15
    shl rax, 4
    add rax, [lines + BUF.ptr]
    mov r13, [rax]                  ; start
    mov r14, [rax + 8]              ; end
    mov rdi, rbx
    mov esi, ' '
    call buf_byte
    cmp r15, [L(8)]
    jne .plain
    mov rsi, [text + BUF.ptr]
    add rsi, r13
    mov rdi, rbx
    mov rdx, [cursor]
    sub rdx, r13
    call buf_append
    mov rax, [cursor]
    cmp rax, r14
    jae .at_end
    mov rdi, rax
    call next_pos
    mov [L(24)], rax
    BFMT rbx, "%c[7m", 27
    mov rsi, [text + BUF.ptr]
    add rsi, [cursor]
    mov rdi, rbx
    mov rdx, [L(24)]
    sub rdx, [cursor]
    call buf_append
    BFMT rbx, "%c[27m", 27
    mov rsi, [text + BUF.ptr]
    add rsi, [L(24)]
    mov rdi, rbx
    mov rdx, r14
    sub rdx, [L(24)]
    jle .eol
    call buf_append
    jmp .eol
.at_end:
    BFMT rbx, "%c[7m %c[27m", 27, 27
    jmp .eol
.plain:
    mov rsi, [text + BUF.ptr]
    add rsi, r13
    mov rdi, rbx
    mov rdx, r14
    sub rdx, r13
    call buf_append
.eol:
    mov rdi, rbx
    mov esi, 10
    call buf_byte
    inc r15
    jmp .row
.bottom:
    mov r13, [L(16)]
    sub r13, r15
    lea r14, [s_down]
    call border
    LEAVE
