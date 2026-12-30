; Terminal interface: the transcript, the footer and the drawing of both screen modes.
; A frame is a list of rows, each ended by '\n' and no wider than the terminal. The
; regular mode rewrites from the first row that changed and lets finished rows scroll into
; the terminal's history; the full screen mode owns the whole alternate screen.
; Specification: interactive.rs, interactive/transcript.rs, footer.rs, terminal.rs.
%include "inc/typo.inc"
%include "src/tui.inc"
API ag_refuse

SHELL_TAIL equ 5
DIFF_HEAD  equ 10
ERROR_HEAD equ 10

section .bss
alignb 16
tui_cols:       resq 1
tui_rows:       resq 1
tui_full:       resq 1
tui_expanded:   resq 1              ; Ctrl+O
tui_tool_mode:  resq 1              ; 0 compact, 1 full, 2 hidden
tui_scroll_off: resq 1              ; full screen: rows scrolled up from the end
tui_blocks:     resb BUF_size       ; BLK pointers
tui_status:     resb BUF_size       ; one line above the editor
tui_cwd:        resb STR_size
block_arena:    resb ARENA_size
body:           resb BUF_size       ; blocks of the frame
bottom:         resb BUF_size       ; editor and footer
frame:          resb BUF_size
prev:           resb BUF_size
prev_rows:      resq 1
view_top:       resq 1              ; regular mode: rows already above the screen
force:          resq 1
out:            resb BUF_size
tmp:            resb BUF_size
tmp2:           resb BUF_size
git_dir:        resb BUF_size
git_branch:     resb BUF_size
tok_in:         resq 1
tok_out:        resq 1
tok_read:       resq 1
tok_write:      resq 1
cost:           resq 1              ; double
price:          resq 1              ; double
context_used:   resq 1
git_arena:      resb ARENA_size

section .rodata
c_reset:   db 27, "[0m", 0
c_accent:  db 27, "[38;5;86m", 0
c_muted:   db 27, "[38;5;247m", 0
c_dim:     db 27, "[38;5;243m", 0
c_border:  db 27, "[38;5;59m", 0
c_warn:    db 27, "[38;5;221m", 0
c_error:   db 27, "[38;5;209m", 0
c_user:    db 27, "[48;5;233m", 0
s_ellipsis: db 0xe2, 0x80, 0xa6     ; …
s_bullet:  db 0xe2, 0x97, 0x8f      ; ●
thousand:  dq 1000.0

section .text

; tui_block_new: append an empty transcript entry.  in rdi = BK_*  out rax = BLK*
FUNC tui_block_new
    ENTER 16
    mov rbx, rdi
    lea rdi, [block_arena]
    mov esi, BLK_size
    call arena_zalloc
    mov [rax + BLK.kind], rbx
    mov [L(0)], rax
    lea rdi, [tui_blocks]
    lea rsi, [L(0)]
    mov edx, 8
    call buf_append
    mov rax, [L(0)]
    LEAVE

; tui_block_dirty: the entry changed.  in rdi = BLK*
FUNC tui_block_dirty
    mov qword [rdi + BLK.cachew], 0
    ret

; tui_blocks_clear: forget the transcript.
FUNC tui_blocks_clear
    ENTER
    xor ebx, ebx
.next:
    cmp rbx, [tui_blocks + BUF.len]
    jae .done
    mov rax, [tui_blocks + BUF.ptr]
    mov r12, [rax + rbx]
    lea rdi, [r12 + BLK.text]
    call buf_free
    lea rdi, [r12 + BLK.title]
    call buf_free
    lea rdi, [r12 + BLK.cache]
    call buf_free
    lea rdi, [r12 + BLK.diff]
    call buf_free
    add rbx, 8
    jmp .next
.done:
    mov qword [tui_blocks + BUF.len], 0
    mov qword [tui_scroll_off], 0
    lea rdi, [block_arena]
    call arena_reset
    mov qword [force], 1
    LEAVE

; tui_repaint: draw everything again at the next tui_render.
FUNC tui_repaint
    mov qword [force], 1
    ret

; tui_scroll: move the full screen view.  in rdi = rows, positive is back in time
FUNC tui_scroll
    add rdi, [tui_scroll_off]
    jns .ok
    xor edi, edi
.ok:
    mov [tui_scroll_off], rdi
    ret

; ---- helpers ----

; put_z: append a NUL-terminated text.  in rdi = BUF*, rsi = text
PRIV put_z
    ENTER
    mov rbx, rdi
    mov r12, rsi
    mov rdi, rsi
    call str_len
    mov rdi, rbx
    mov rsi, r12
    mov rdx, rax
    call buf_append
    LEAVE

%macro PUT 2                        ; buffer register or lea operand, C string label
    mov rdi, %1
    lea rsi, [%2]
    call put_z
%endmacro
%macro PUTS 3+                      ; buffer, literal
    mov rdi, %1
    LSTR rsi, rdx, %2, %3
    call buf_append
%endmacro
%macro PUTL 2
    mov rdi, %1
    LSTR rsi, rdx, %2
    call buf_append
%endmacro

; tui_trunc: append as much of a plain line as fits, "…" where it was cut.
; in  rdi = BUF*, rsi = text, rdx = length, rcx = cells (>= 1)
; out rax = cells used
FUNC tui_trunc
    ENTER 16
    mov r14, rdi
    mov rbx, rsi
    lea r12, [rsi + rdx]
    mov r15, rcx
    mov rdi, rsi
    mov rsi, rdx
    call tui_text_width
    cmp rax, r15
    ja .cut
    mov [L(0)], rax
    mov rdi, r14
    mov rsi, rbx
    mov rdx, r12
    sub rdx, rbx
    call buf_append
    mov rax, [L(0)]
    LEAVE
.cut:
    xor r13d, r13d                  ; used
.next:
    cmp rbx, r12
    jae .dots
    mov rdi, rbx
    mov rsi, r12
    call tui_cluster
    mov [L(0)], rax
    lea rcx, [r13 + rdx]
    cmp rcx, r15
    jae .dots
    mov r13, rcx
    mov rdi, r14
    mov rsi, rbx
    mov rdx, [L(0)]
    call buf_append
    add rbx, [L(0)]
    jmp .next
.dots:
    mov rdi, r14
    lea rsi, [s_ellipsis]
    mov edx, 3
    call buf_append
    lea rax, [r13 + 1]
    LEAVE

; count_rows: in rsi = pointer, rdx = length  out rax = '\n' count; clobbers rcx
PRIV count_rows
    xor eax, eax
    xor ecx, ecx
.next:
    cmp rcx, rdx
    jae .done
    cmp byte [rsi + rcx], 10
    jne .skip
    inc rax
.skip:
    inc rcx
    jmp .next
.done:
    ret

; skip_rows: offset of row number rdx in rows of rsi/rcx.
; in  rsi = pointer, rcx = length, rdx = rows to skip     out rax = offset
PRIV skip_rows
    xor eax, eax
.next:
    test rdx, rdx
    jz .done
    cmp rax, rcx
    jae .done
    cmp byte [rsi + rax], 10
    jne .same
    dec rdx
.same:
    inc rax
    jmp .next
.done:
    ret

; wrap_into: wrap text with the styles of one kind of row.
; in  rdi = BUF*, rsi, rdx = text, rcx = cells, r8 = prefix of the first row (C string),
;     r9 = prefix of the others (C string). Rows end with the reset sequence.
PRIV wrap_into
    ENTER WRAP_LOCAL
%define W(f) L(f)
    mov [L(WRAP.out)], rdi
    mov [L(WRAP.text)], rsi
    mov [L(WRAP.text + STR.len)], rdx
    cmp rcx, 1
    jge .wide
    mov ecx, 1
.wide:
    mov [L(WRAP.width)], rcx
    mov rbx, r8
    mov r12, r9
    mov [L(WRAP.first)], r8
    mov rdi, r8
    call str_len
    mov [L(WRAP.first + STR.len)], rax
    mov [L(WRAP.rest)], r12
    mov rdi, r12
    call str_len
    mov [L(WRAP.rest + STR.len)], rax
    lea rax, [c_reset]
    mov [L(WRAP.suffix)], rax
    mov qword [L(WRAP.suffix + STR.len)], 4
    mov qword [L(WRAP.pad)], 0
    mov qword [L(WRAP.count)], 0
    lea rdi, [rbp - __frame]
    call tui_wrap
    LEAVE
%if WRAP_size > WRAP_LOCAL
%error "WRAP grew"
%endif

; trimmed: drop trailing newlines of a BUF's text.  in rdi = BUF*  out rax, rdx
PRIV trimmed
    mov rax, [rdi + BUF.ptr]
    mov rdx, [rdi + BUF.len]
.next:
    test rdx, rdx
    jz .done
    cmp byte [rax + rdx - 1], 10
    jne .done
    dec rdx
    jmp .next
.done:
    ret

; ---- blocks ----

; render_tool: the body and header of a tool or shell entry.  in rbx = BLK*, r12 = cache
PRIV render_tool
    ENTER 64
    mov rbx, rdi
    lea r12, [rbx + BLK.cache]
    ; header: bullet, label, detail
    lea r13, [c_accent]
    test qword [rbx + BLK.flags], BF_FAILED
    jz .bullet
    lea r13, [c_error]
.bullet:
    PUTL r12, " "
    mov rdi, r12
    mov rsi, r13
    call put_z
    PUTL r12, {0xe2, 0x97, 0x8f, " "}
    PUT r12, c_reset
    PUTS r12, 27, "[1m"
    mov rdi, r12
    mov rsi, [rbx + BLK.label]
    mov rdx, [rbx + BLK.label + STR.len]
    call buf_append
    PUT r12, c_reset
    mov r14, [tui_cols]
    sub r14, [rbx + BLK.label + STR.len]
    sub r14, 6
    jle .no_detail
    cmp qword [rbx + BLK.title + BUF.len], 0
    je .no_detail
    PUTL r12, " "
    PUT r12, c_muted
    ; the first line of the detail
    mov rdi, [rbx + BLK.title + BUF.ptr]
    mov rsi, [rbx + BLK.title + BUF.len]
    mov dl, 10
    call str_find_byte
    cmp rax, -1
    jne .first
    mov rax, [rbx + BLK.title + BUF.len]
.first:
    mov rdi, r12
    mov rsi, [rbx + BLK.title + BUF.ptr]
    mov rdx, rax
    mov rcx, r14
    call tui_trunc
    PUT r12, c_reset
.no_detail:
    test qword [rbx + BLK.flags], BF_RUNNING
    jz .header_end
    PUTL r12, {" ", 0xe2, 0x80, 0xa6}
.header_end:
    mov rdi, r12
    mov esi, 10
    call buf_byte
    mov r15, [tui_expanded]
    cmp qword [tui_tool_mode], 1
    jne .m1
    mov r15, 1
.m1:
    cmp qword [tui_tool_mode], 2
    jne .m2
    test qword [rbx + BLK.flags], BF_FAILED
    jz .done
.m2:
    ; a diff of an edit or write
    cmp qword [rbx + BLK.diff + BUF.len], 0
    jne .diff
    test qword [rbx + BLK.flags], BF_FAILED
    jnz .failed
    cmp qword [rbx + BLK.kind], BK_SHELL
    je .shell
    mov rax, [rbx + BLK.label]
    cmp qword [rbx + BLK.label + STR.len], 4
    jne .quiet
    cmp dword [rax], "Bash"
    je .shell
.quiet:
    ; reading tools show their output only when asked
    test r15, r15
    jz .done
.shell:
    lea rdi, [rbx + BLK.text]
    call trimmed
    test rdx, rdx
    jz .done
    mov qword [tmp + BUF.len], 0
    lea rdi, [tmp]
    mov rsi, rax
    mov rcx, [tui_cols]
    sub rcx, 6
    lea r8, [c_muted]               ; prefix includes the indent below
    mov r9, r8
    call wrap_into
    mov rsi, [tmp + BUF.ptr]
    mov rdx, [tmp + BUF.len]
    call count_rows
    xor r13d, r13d                  ; rows to skip
    test r15, r15
    jnz .rows
    cmp rax, SHELL_TAIL
    jbe .rows
    lea r13, [rax - SHELL_TAIL]
    mov r14, r13
    PUTL r12, "     "
    PUT r12, c_dim
    BFMT r12, "%s (%u earlier lines %s Ctrl+O to expand)", qword [hidden_dots], 3, r14, qword [hidden_dot], 2
    PUT r12, c_reset
    mov rdi, r12
    mov esi, 10
    call buf_byte
.rows:
    mov rsi, [tmp + BUF.ptr]
    mov rcx, [tmp + BUF.len]
    mov rdx, r13
    call skip_rows
    mov r14, rax
    mov rdi, r12
    lea rsi, [tmp]
    mov rdx, r14
    call indent
    jmp .done
.failed:
    lea rdi, [rbx + BLK.text]
    call trimmed
    test rdx, rdx
    jz .done
    mov qword [tmp + BUF.len], 0
    lea rdi, [tmp]
    mov rsi, rax
    mov rcx, [tui_cols]
    sub rcx, 6
    lea r8, [c_error]
    mov r9, r8
    call wrap_into
    mov rsi, [tmp + BUF.ptr]
    mov rdx, [tmp + BUF.len]
    call count_rows
    xor r13d, r13d
    test r15, r15
    jnz .rows
    cmp rax, ERROR_HEAD
    jbe .rows
    lea r13, [rax - ERROR_HEAD]     ; the end of an error says what happened
    jmp .rows
.diff:
    mov r13, [rbx + BLK.diff + BUF.ptr]
    mov r14, r13
    add r14, [rbx + BLK.diff + BUF.len]
    mov qword [L(0)], 0             ; shown
.line:
    cmp r13, r14
    jae .done
    mov rdi, r13
    mov rsi, r14
    sub rsi, r13
    mov dl, 10
    call str_find_byte
    cmp rax, -1
    jne .has
    mov rax, r14
    sub rax, r13
.has:
    mov [L(8)], rax
    test r15, r15
    jnz .show
    cmp qword [L(0)], DIFF_HEAD
    jae .more
.show:
    inc qword [L(0)]
    PUTL r12, "    "
    lea rsi, [c_muted]
    cmp qword [L(8)], 0
    je .color
    cmp byte [r13], '+'
    jne .c1
    lea rsi, [c_accent]
.c1:
    cmp byte [r13], '-'
    jne .color
    lea rsi, [c_error]
.color:
    mov rdi, r12
    call put_z
    mov rdi, r12
    mov rsi, r13
    mov rdx, [L(8)]
    mov rcx, [tui_cols]
    sub rcx, 5
    jg .dw
    mov ecx, 1
.dw:
    call tui_trunc
    PUT r12, c_reset
    mov rdi, r12
    mov esi, 10
    call buf_byte
    add r13, [L(8)]
    inc r13
    jmp .line
.more:
    mov rsi, r13
    mov rdx, r14
    sub rdx, r13
    call count_rows
    lea r14, [rax + 1]
    PUTL r12, "     "
    PUT r12, c_dim
    BFMT r12, "%s (+%u more diff lines %s Ctrl+O to expand)", qword [hidden_dots], 3, r14, qword [hidden_dot], 2
    PUT r12, c_reset
    mov rdi, r12
    mov esi, 10
    call buf_byte
.done:
    LEAVE

section .rodata
dots_text: db 0xe2, 0x80, 0xa6
dot_text:  db 0xc2, 0xb7
align 8
hidden_dots: dq dots_text
hidden_dot:  dq dot_text
section .text

; indent: append the rows of a BUF from an offset, five cells in.
; in  rdi = BUF*, rsi = BUF* of rows, rdx = offset
PRIV indent
    ENTER
    mov rbx, rdi
    mov r12, [rsi + BUF.ptr]
    mov r13, [rsi + BUF.len]
    add r13, r12
    add r12, rdx
.next:
    cmp r12, r13
    jae .done
    mov rdi, r12
    mov rsi, r13
    sub rsi, r12
    mov dl, 10
    call str_find_byte
    cmp rax, -1
    je .done
    lea r14, [rax + 1]
    PUTL rbx, "     "
    mov rdi, rbx
    mov rsi, r12
    mov rdx, r14
    call buf_append
    add r12, r14
    jmp .next
.done:
    LEAVE

section .rodata
logo1: db 0xe2,0x96,0x80,0xe2,0x96,0x88,0xe2,0x96,0x80," ",0xe2,0x96,0x88,0xe2,0x96,0x84,0xe2,0x96,0x88," ",0xe2,0x96,0x88,0xe2,0x96,0x80,0xe2,0x96,0x88," ",0xe2,0x96,0x88,0xe2,0x96,0x80,0xe2,0x96,0x88
logo1_len equ $ - logo1
logo2: db " ",0xe2,0x96,0x88,"   ",0xe2,0x96,0x88,"  ",0xe2,0x96,0x88,0xe2,0x96,0x80,0xe2,0x96,0x80," ",0xe2,0x96,0x88,0xe2,0x96,0x84,0xe2,0x96,0x88
logo2_len equ $ - logo2
t_about: db "A terminal coding assistant.", 0
t_login: db "Coding assistant. Run /login.", 0
t_hint_model: db "/model switch", 0
t_hint_login: db "/login connect", 0
align 8
p_about: dq t_about
p_login: dq t_login
p_hint_model: dq t_hint_model
p_hint_login: dq t_hint_login
p_accent: dq c_accent
p_muted:  dq c_muted
p_dim:    dq c_dim
p_logo1:  dq logo1
p_logo2:  dq logo2
p_version: dq version_z
version_z: db TYPO_VERSION, 0
tmp_ptr equ tmp
section .text
; welcome: the card of a new conversation.  in rbx = BLK*
PRIV welcome
    ENTER 32
    lea r12, [rdi + BLK.cache]
    mov rbx, rdi
    mov r13, [tui_cols]
    cmp r13, 44
    jl .small
    lea r14, [r13 - 4]              ; inside the frame
    PUTL r12, " "
    PUT r12, c_accent
    PUTL r12, {0xe2, 0x95, 0xad}    ; ╭
    mov r15, r14
    call rule
    PUTL r12, {0xe2, 0x95, 0xae}    ; ╮
    PUT r12, c_reset
    mov rdi, r12
    mov esi, 10
    call buf_byte
    ; the logo rows
    mov qword [tmp + BUF.len], 0
    lea rdi, [tmp]
    BFMT rdi, "  %c[1m%z%s%c[0m   %c[1m%zWelcome to Typo!%c[0m  %ztypo %z%c[0m", 27, qword [p_accent], qword [p_logo1], logo1_len, 27, 27, qword [p_accent], 27, qword [p_dim], qword [p_version], 27
    call .row
    mov qword [tmp + BUF.len], 0
    lea rax, [p_about]
    cmp qword [rbx + BLK.flags], 0
    je .about
    lea rax, [p_login]
.about:
    mov r15, [rax]
    lea rdi, [tmp]
    BFMT rdi, "  %z%s%c[0m   %z%z%c[0m", qword [p_accent], qword [p_logo2], logo2_len, 27, qword [p_muted], r15, 27
    call .row
    mov qword [tmp + BUF.len], 0
    call .row
    mov qword [tmp + BUF.len], 0
    lea rdi, [tmp]
    BFMT rdi, "  %zDirectory:%c[0m  ", qword [p_muted], 27
    lea rdi, [tmp]
    mov rsi, [rbx + BLK.title + BUF.ptr]
    mov rdx, [rbx + BLK.title + BUF.len]
    mov rcx, r14
    sub rcx, 14
    call tui_trunc
    call .row
    mov qword [tmp + BUF.len], 0
    lea rdi, [tmp]
    BFMT rdi, "  %zModel:%c[0m      %z", qword [p_muted], 27, qword [p_accent]
    lea rdi, [tmp]
    mov rsi, [rbx + BLK.text + BUF.ptr]
    mov rdx, [rbx + BLK.text + BUF.len]
    mov rcx, r14
    sub rcx, 14
    call tui_trunc
    PUT tmp_ptr, c_reset
    call .row
    PUTL r12, " "
    PUT r12, c_accent
    PUTL r12, {0xe2, 0x95, 0xb0}    ; ╰
    mov r15, r14
    call rule
    PUTL r12, {0xe2, 0x95, 0xaf}    ; ╯
    PUT r12, c_reset
    mov rdi, r12
    mov esi, 10
    call buf_byte
    jmp .hints
.small:
    PUTL r12, " "
    PUT r12, c_accent
    PUTL r12, "Welcome to Typo!"
    PUT r12, c_reset
    mov rdi, r12
    mov esi, 10
    call buf_byte
.hints:
    mov qword [tmp + BUF.len], 0
    lea rdi, [tmp]
    lea rax, [p_hint_model]
    cmp qword [rbx + BLK.flags], 0
    je .hint
    lea rax, [p_hint_login]
.hint:
    mov r15, [rax]
    BFMT rdi, "%z  /help commands  ! shell  Ctrl+O tool output", r15
    mov rdi, r12
    mov esi, ' '
    call buf_byte
    PUT r12, c_dim
    mov rdi, r12
    mov rsi, [tmp + BUF.ptr]
    mov rdx, [tmp + BUF.len]
    mov rcx, r13
    dec rcx
    call tui_trunc
    PUT r12, c_reset
    mov rdi, r12
    mov esi, 10
    call buf_byte
    LEAVE
; one row of the card from tmp (a local subroutine: rsp is off by the return address)
.row:
    sub rsp, 8
    mov rdi, [tmp + BUF.ptr]
    mov rsi, [tmp + BUF.len]
    call tui_text_width
    mov r15, r14
    sub r15, rax
    PUTL r12, " "
    PUT r12, c_accent
    PUTL r12, {0xe2, 0x94, 0x82}    ; │
    PUT r12, c_reset
    mov rdi, r12
    mov rsi, [tmp + BUF.ptr]
    mov rdx, [tmp + BUF.len]
    call buf_append
    test r15, r15
    jle .row_end
    mov rdi, r12
    mov esi, ' '
    mov rdx, r15
    call buf_fill
.row_end:
    PUT r12, c_accent
    PUTL r12, {0xe2, 0x94, 0x82}
    PUT r12, c_reset
    mov rdi, r12
    mov esi, 10
    call buf_byte
    add rsp, 8
    ret


; rule: r15 horizontal line characters into r12 (keeps r12, r14)
PRIV rule
    ENTER
.next:
    test r15, r15
    jle .done
    PUTL r12, {0xe2, 0x94, 0x80}
    dec r15
    jmp .next
.done:
    LEAVE

; render_block: bring the cached rows of an entry up to date.  in rdi = BLK*
PRIV render_block
    ENTER 64
    mov rbx, rdi
    mov rax, [tui_cols]
    cmp [rbx + BLK.cachew], rax
    je .done
    mov [rbx + BLK.cachew], rax
    mov qword [rbx + BLK.cache + BUF.len], 0
    lea r12, [rbx + BLK.cache]
    lea rdi, [rbx + BLK.text]
    call trimmed
    mov r13, rax
    mov r14, rdx
    mov rax, [rbx + BLK.kind]
    cmp rax, BK_WELCOME
    je .welcome
    cmp rax, BK_USER
    je .user
    cmp rax, BK_ANSWER
    je .answer
    cmp rax, BK_THINK
    je .think
    cmp rax, BK_TOOL
    je .tool
    cmp rax, BK_SHELL
    je .tool
    ; notices and errors
    lea r8, [p_notice]
    cmp rax, BK_ERROR
    jne .plain
    lea r8, [p_error]
.plain:
    test r14, r14
    jz .done
    mov r9, r8
    mov rdi, r12
    mov rsi, r13
    mov rdx, r14
    mov rcx, [tui_cols]
    sub rcx, 2
    call wrap_into
    jmp .done
.welcome:
    mov rdi, rbx
    call welcome
    jmp .done
.tool:
    mov rdi, rbx
    call render_tool
    jmp .done
.think:
    test r14, r14
    jz .done
    mov rdi, r12
    mov rsi, r13
    mov rdx, r14
    mov rcx, [tui_cols]
    sub rcx, 2
    lea r8, [p_think]
    mov r9, r8
    call wrap_into
    jmp .done
.answer:
    test r14, r14
    jz .done
    ; Markdown when the screens module has it
    mov qword [tmp + BUF.len], 0
    lea rdi, [tmp]
    mov rsi, r13
    mov rdx, r14
    mov rcx, [tui_cols]
    sub rcx, 2
    call scr_markdown
    test rax, rax
    js .text
    cmp qword [tmp + BUF.len], 0
    je .text
    xor r13d, r13d
.md:
    mov rsi, [tmp + BUF.ptr]
    add rsi, r13
    mov rax, [tmp + BUF.len]
    sub rax, r13
    jle .done
    mov r14, rax
    mov rdi, rsi
    mov rsi, rax
    mov dl, 10
    call str_find_byte
    cmp rax, -1
    cmove rax, r14
    mov r14, rax
    PUTL r12, " "
    mov rdi, r12
    mov rsi, [tmp + BUF.ptr]
    add rsi, r13
    mov rdx, r14
    call buf_append
    PUT r12, c_reset
    mov rdi, r12
    mov esi, 10
    call buf_byte
    lea r13, [r13 + r14 + 1]
    jmp .md
.text:
    mov rdi, r12
    mov rsi, r13
    mov rdx, r14
    mov rcx, [tui_cols]
    sub rcx, 2
    lea r8, [p_answer]
    mov r9, r8
    call wrap_into
    jmp .done
.user:
    ; a shaded band: " ❯ " before the first row, every row filled to the edge
    mov rax, r12
    mov [L(WRAP.out)], rax
    mov [L(WRAP.text)], r13
    mov [L(WRAP.text + STR.len)], r14
    mov rcx, [tui_cols]
    sub rcx, 5
    jg .uw
    mov ecx, 1
.uw:
    mov [L(WRAP.width)], rcx
    lea rax, [u_first]
    mov [L(WRAP.first)], rax
    mov qword [L(WRAP.first + STR.len)], u_first_len
    lea rax, [u_rest]
    mov [L(WRAP.rest)], rax
    mov qword [L(WRAP.rest + STR.len)], u_rest_len
    lea rax, [u_end]
    mov [L(WRAP.suffix)], rax
    mov qword [L(WRAP.suffix + STR.len)], u_end_len
    mov qword [L(WRAP.pad)], 1
    mov qword [L(WRAP.count)], 0
    jmp .user_go
.done:
    LEAVE
.user_go:
    lea rdi, [rbp - __frame]
    call tui_wrap
    jmp .done
%if WRAP_size > 112
%error "WRAP grew"
%endif

section .rodata
p_notice: db " ", 27, "[38;5;247m", 0
p_error:  db " ", 27, "[38;5;209m", 0
p_think:  db " ", 27, "[3;38;5;243m", 0
p_answer: db " ", 0
u_first:  db " ", 27, "[48;5;233m ", 27, "[1;38;5;86m", 0xe2, 0x9d, 0xaf, 27, "[22;39m "
u_first_len equ $ - u_first
u_rest:   db " ", 27, "[48;5;233m   "
u_rest_len equ $ - u_rest
u_end:    db " ", 27, "[0m"
u_end_len equ $ - u_end
section .text

; ---- footer ----

; read_small: the text of a small file, trimmed.  in rdi, rsi = path  out rax, rdx or 0
PRIV read_small
    ENTER
    mov rdx, rsi
    mov rsi, rdi
    lea rdi, [git_arena]
    mov ecx, 65536
    call file_read
    test rax, rax
    js .no
    mov rdi, rax
    mov rsi, rdx
    call str_trim
    LEAVE
.no:
    xor eax, eax
    xor edx, edx
    LEAVE

; tui_footer_load: find the branch of the repository around the working folder.
FUNC tui_footer_load
    ENTER 96
    lea rdi, [git_arena]
    call arena_reset
    mov qword [git_branch + BUF.len], 0
    mov r12, [tui_cwd]              ; the folder being looked at
    mov r13, [tui_cwd + STR.len]
.up:
    test r13, r13
    jz .done
    lea rdi, [git_arena]
    mov rsi, r12
    mov rdx, r13
    LSTR rcx, r8, ".git"
    call path_join
    mov r14, rax
    mov r15, rdx
    mov rdi, rax
    mov rsi, rdx
    call file_kind
    cmp eax, S_IFDIR
    je .found
    cmp eax, S_IFREG
    je .file
    cmp r13, 1
    jbe .done
    mov rdi, r12
    mov rsi, r13
    call path_dir
    mov r12, rax
    mov r13, rdx
    jmp .up
.file:                              ; a worktree: "gitdir: path"
    mov rdi, r14
    mov rsi, r15
    call read_small
    cmp rdx, 8
    jbe .done
    lea rcx, [rax + 8]
    lea r8, [rdx - 8]
    lea rdi, [git_arena]
    mov rsi, r12
    mov rdx, r13
    call path_resolve
    mov r14, rax
    mov r15, rdx
.found:
    lea rdi, [git_arena]
    mov rsi, r14
    mov rdx, r15
    LSTR rcx, r8, "HEAD"
    call path_join
    mov rdi, rax
    mov rsi, rdx
    call read_small
    test rax, rax
    jz .done
    mov r14, rax
    mov r15, rdx
    mov rdi, rax
    mov rsi, rdx
    LSTR rdx, rcx, "ref: refs/heads/"
    call str_starts
    test eax, eax
    jz .detached
    add r14, 16
    sub r15, 16
    lea rdi, [git_branch]
    mov rsi, r14
    mov rdx, r15
    call tui_clean
    jmp .done
.detached:
    lea rdi, [git_branch]
    PUTL rdi, "detached"
.done:
    LEAVE

; tui_usage_reset / tui_usage_add: the totals of the footer.  add: in rdi = usage node
FUNC tui_usage_reset
    xor eax, eax
    mov [tok_in], rax
    mov [tok_out], rax
    mov [tok_read], rax
    mov [tok_write], rax
    mov [cost], rax
    mov [context_used], rax
    ret

%macro ADDUSE 2
    JGET rbx, %1
    mov rdi, rax
    call json_i64
    test edx, edx
    jz %%skip
    add [%2], rax
%%skip:
%endmacro

FUNC tui_usage_add
    ENTER
    mov rbx, rdi
    test rdi, rdi
    jz .done
    ADDUSE "input", tok_in
    ADDUSE "output", tok_out
    ADDUSE "cacheRead", tok_read
    ADDUSE "cacheWrite", tok_write
    JGET rbx, "cost"
    mov rdi, rax
    LSTR rsi, rdx, "total"
    call json_get
    mov rdi, rax
    call json_f64
    addsd xmm0, [cost]
    movsd [cost], xmm0
    JGET rbx, "totalTokens"
    mov rdi, rax
    call json_i64
    test edx, edx
    jz .done
    test rax, rax
    jle .done
    mov [context_used], rax
.done:
    LEAVE

; tenth: in rbx = BUF*, rax = value in tenths
PRIV tenth
    ENTER
    xor edx, edx
    mov ecx, 10
    div rcx
    mov r12, rax
    mov r13, rdx
    BFMT rbx, "%u.%u", r12, r13
    LEAVE

; tokens: a count as the footer writes it.  in rbx = BUF*, rsi = count
PRIV tokens
    ENTER
    mov r12, rsi
    cmp r12, 1000
    jae .k
    BFMT rbx, "%u", r12
    LEAVE
.k:
    cmp r12, 10000
    jae .kk
    lea rax, [r12 + 50]
    xor edx, edx
    mov ecx, 100
    div rcx
    call tenth
    jmp .suffix_k
.kk:
    cmp r12, 1000000
    jae .m
    lea rax, [r12 + 500]
    xor edx, edx
    mov ecx, 1000
    div rcx
    mov r13, rax
    BFMT rbx, "%u", r13
.suffix_k:
    PUTL rbx, "k"
    LEAVE
.m:
    cmp r12, 10000000
    jae .mm
    mov rax, r12
    add rax, 50000
    xor edx, edx
    mov ecx, 100000
    div rcx
    call tenth
    jmp .suffix_m
.mm:
    mov rax, r12
    add rax, 500000
    xor edx, edx
    mov ecx, 1000000
    div rcx
    mov r13, rax
    BFMT rbx, "%u", r13
.suffix_m:
    PUTL rbx, "M"
    LEAVE

; footer: the two rows below the editor, appended to [bottom].
PRIV footer
    ENTER 96
%define MODEL   L(0)
%define MODELN  L(8)
%define WINDOW  L(16)
%define WIDTH   L(24)
%define THINK   L(32)
%define THINKN  L(40)
%define PAID    L(48)               ; the model has a price
    lea rbx, [bottom]
    mov rax, [tui_cols]
    sub rax, 2
    jg .w
    mov eax, 1
.w:
    mov [WIDTH], rax
    ; folder and branch
    mov qword [tmp + BUF.len], 0
    call env_home
    test rax, rax
    jz .whole
    cmp rdx, 1
    jbe .whole
    mov r12, rax
    mov r13, rdx
    mov rdi, [tui_cwd]
    mov rsi, [tui_cwd + STR.len]
    mov rdx, r12
    mov rcx, r13
    call str_starts
    test eax, eax
    jz .whole
    mov rax, [tui_cwd]
    cmp [tui_cwd + STR.len], r13
    je .tilde
    cmp byte [rax + r13], '/'
    jne .whole
.tilde:
    lea rdi, [tmp]
    PUTL rdi, "~"
    mov rsi, [tui_cwd]
    add rsi, r13
    mov rdx, [tui_cwd + STR.len]
    sub rdx, r13
    lea rdi, [tmp]
    call buf_append
    jmp .branch
.whole:
    lea rdi, [tmp]
    mov rsi, [tui_cwd]
    mov rdx, [tui_cwd + STR.len]
    call buf_append
.branch:
    PUTL rbx, " "
    PUT rbx, c_muted
    mov rdi, rbx
    mov rsi, [tmp + BUF.ptr]
    mov rdx, [tmp + BUF.len]
    mov rcx, [WIDTH]
    call tui_trunc
    mov r12, [WIDTH]
    sub r12, rax
    PUT rbx, c_reset
    cmp qword [git_branch + BUF.len], 0
    je .line2
    cmp r12, 6
    jl .line2
    PUT rbx, c_accent
    PUTL rbx, " ("
    mov rdi, rbx
    mov rsi, [git_branch + BUF.ptr]
    mov rdx, [git_branch + BUF.len]
    lea rcx, [r12 - 3]
    call tui_trunc
    PUTL rbx, ")"
    PUT rbx, c_reset
.line2:
    mov rdi, rbx
    mov esi, 10
    call buf_byte
    ; the model
    xor eax, eax
    mov [MODEL], rax
    mov [MODELN], rax
    mov qword [WINDOW], 0
    mov [THINK], rax
    mov [PAID], rax
    call agent_model
    test rax, rax
    jle .stats
    mov r12, rax
    JSTR r12, "id"
    mov [MODEL], rax
    mov [MODELN], rdx
    JGET r12, "contextWindow"
    mov rdi, rax
    call json_i64
    test edx, edx
    jz .think
    mov [WINDOW], rax
.think:
    JGET r12, "cost"
    mov r13, rax
    JGET r13, "input"
    mov rdi, rax
    call json_f64
    movsd [price], xmm0
    JGET r13, "output"
    mov rdi, rax
    call json_f64
    addsd xmm0, [price]
    xorpd xmm1, xmm1
    ucomisd xmm0, xmm1
    seta byte [PAID]
    JGET r12, "reasoning"
    mov rdi, rax
    xor esi, esi
    call json_bool
    test eax, eax
    jz .stats
    call agent_thinking
    test rax, rax
    jle .stats
    mov [THINK], rax
    mov [THINKN], rdx
.stats:
    mov qword [tmp + BUF.len], 0
    lea r12, [tmp]
    cmp qword [tok_in], 0
    je .s1
    PUTL r12, {0xe2, 0x86, 0x91}
    mov rbx, r12
    mov rsi, [tok_in]
    call tokens
    PUTL r12, " "
.s1:
    cmp qword [tok_out], 0
    je .s2
    PUTL r12, {0xe2, 0x86, 0x93}
    mov rbx, r12
    mov rsi, [tok_out]
    call tokens
    PUTL r12, " "
.s2:
    cmp qword [tok_read], 0
    je .s3
    PUTL r12, "R"
    mov rbx, r12
    mov rsi, [tok_read]
    call tokens
    PUTL r12, " "
.s3:
    cmp qword [tok_write], 0
    je .s4
    PUTL r12, "W"
    mov rbx, r12
    mov rsi, [tok_write]
    call tokens
    PUTL r12, " "
.s4:
    movsd xmm0, [cost]
    mulsd xmm0, [thousand]
    cvtsd2si rax, xmm0
    xor edx, edx
    mov ecx, 1000
    div rcx
    mov r13, rax
    mov r14, rdx
    mov rax, r13
    or rax, r14
    or eax, [PAID]
    jz .context
    BFMT r12, "$%u.%03u ", r13, r14
.context:
    cmp qword [WINDOW], 0
    jle .s5
    mov rax, [context_used]
    mov ecx, 1000
    mul rcx
    mov r13, [WINDOW]
    cmp rdx, r13
    jae .s5
    div r13
    mov rbx, r12
    call tenth
    PUTL r12, "%/"
    mov rsi, [WINDOW]
    call tokens
    call agent_auto_compact
    test eax, eax
    jz .s5
    PUTL r12, " (auto-compact)"
.s5:
    lea rbx, [bottom]
    PUTL rbx, " "
    mov r15, [WIDTH]                ; cells left
    ; the permission mode, when Typo asks
    call permission_label
    test rax, rax
    jz .nolabel
    mov r13, rax
    mov r14, rdx
    STREQ r13, r14, "run freely"
    jnz .free
    PUT rbx, c_warn
    jmp .label
.free:
    PUT rbx, c_muted
.label:
    mov rdi, rbx
    mov rsi, r13
    mov rdx, r14
    mov rcx, r15
    call tui_trunc
    sub r15, rax
    PUT rbx, c_reset
    cmp r15, 2
    jl .end
    PUTL rbx, " "
    dec r15
.nolabel:
    test r15, r15
    jle .end
    PUT rbx, c_dim
    mov rdi, rbx
    mov rsi, [tmp + BUF.ptr]
    mov rdx, [tmp + BUF.len]
    mov rcx, r15
    call tui_trunc
    sub r15, rax
    PUT rbx, c_reset
    ; model and thinking level on the right
    mov qword [tmp2 + BUF.len], 0
    cmp qword [MODEL], 0
    jne .named
    lea rdi, [tmp2]
    PUTL rdi, "no model"
    jmp .right
.named:
    mov qword [tmp2 + BUF.len], 0
    lea r12, [tmp2]
    mov rdi, r12
    mov rsi, [MODEL]
    mov rdx, [MODELN]
    call tui_clean
    cmp qword [THINK], 0
    je .right
    PUTL r12, {" ", 0xe2, 0x80, 0xa2, " "}
    mov rdi, [THINK]
    mov rsi, [THINKN]
    LSTR rdx, rcx, "off"
    call str_eq
    test eax, eax
    jz .level
    PUTL r12, "thinking "
.level:
    mov rdi, r12
    mov rsi, [THINK]
    mov rdx, [THINKN]
    call tui_clean
.right:
    mov rdi, [tmp2 + BUF.ptr]
    mov rsi, [tmp2 + BUF.len]
    call tui_text_width
    mov r13, rax
    lea rax, [r15 - 2]
    cmp rax, 1
    jl .end
    cmp r13, rax
    jbe .fits
    mov r13, rax
.fits:
    mov rdi, rbx
    mov esi, ' '
    mov rdx, r15
    sub rdx, r13
    call buf_fill
    PUT rbx, c_accent
    mov rdi, rbx
    mov rsi, [tmp2 + BUF.ptr]
    mov rdx, [tmp2 + BUF.len]
    mov rcx, r13
    call tui_trunc
    PUT rbx, c_reset
.end:
    mov rdi, rbx
    mov esi, 10
    call buf_byte
    LEAVE

; permission_label: what the footer says about the permission mode.
; out rax, rdx = text, or 0 when tools run freely
PRIV permission_label
    ENTER
    cmp byte [ag_refuse], 0
    je .mode
    LSTR rax, rdx, "tools off"      ; the mode cannot be enforced: every tool is refused
    LEAVE
.mode:
    mov rbx, [g_args + ARGS.permission_mode]
    mov r12, [g_args + ARGS.permission_mode + STR.len]
    test rbx, rbx
    jnz .name
    call cfg_settings
    test rax, rax
    jle .none
    JSTR rax, "permissionMode"
    mov rbx, rax
    mov r12, rdx
    test rax, rax
    jz .none
.name:
    mov rdi, rbx
    mov rsi, r12
    call args_permission_mode
    test rax, rax
    jz .ask
    mov rcx, rax
    mov eax, [rcx]
    cmp eax, "unre"
    je .none
    cmp eax, "read"
    je .ro
    cmp eax, "auto"
    je .auto
    LSTR rax, rdx, "ask me first"
    LEAVE
.ask:
    LSTR rax, rdx, "ask me first"
    LEAVE
.ro:
    LSTR rax, rdx, "read only"
    LEAVE
.auto:
    LSTR rax, rdx, "auto approve"
    LEAVE
.none:
    LSTR rax, rdx, "run freely"
    LEAVE

; ---- the frame ----

; compose_bottom: working line, queued messages, status, editor, completions, footer.
PRIV compose_bottom
    ENTER
    lea rbx, [bottom]
    mov qword [bottom + BUF.len], 0
    mov rdi, rbx
    mov esi, 10
    call buf_byte
    mov rdi, rbx
    mov rsi, [tui_cols]
    call tui_spin                   ; the working line and queued messages
    cmp qword [tui_status + BUF.len], 0
    je .editor
    PUTL rbx, " "
    PUT rbx, c_muted
    mov rdi, rbx
    mov rsi, [tui_status + BUF.ptr]
    mov rdx, [tui_status + BUF.len]
    mov rcx, [tui_cols]
    dec rcx
    jg .sw
    mov ecx, 1
.sw:
    call tui_trunc
    PUT rbx, c_reset
    mov rdi, rbx
    mov esi, 10
    call buf_byte
.editor:
    mov rax, [tui_rows]             ; three tenths of the screen, at least five rows
    imul rax, rax, 3
    xor edx, edx
    mov ecx, 10
    div rcx
    cmp rax, 5
    jae .h
    mov eax, 5
.h:
    mov rcx, [tui_rows]
    sub rcx, 5
    jg .h2
    mov ecx, 1
.h2:
    cmp rax, rcx
    cmova rax, rcx
    mov rdi, rbx
    mov rsi, [tui_cols]
    mov rdx, rax
    call tui_ed_render
    mov rdi, rbx
    mov rsi, [tui_cols]
    call tui_complete_rows
    call footer
    LEAVE

; compose: build [frame] for the current screen.
PRIV compose
    ENTER 16
    mov qword [body + BUF.len], 0
    xor ebx, ebx
.next:
    cmp rbx, [tui_blocks + BUF.len]
    jae .blocks_done
    mov rax, [tui_blocks + BUF.ptr]
    mov r12, [rax + rbx]
    add rbx, 8
    test qword [r12 + BLK.flags], BF_GONE
    jnz .next
    mov rdi, r12
    call render_block
    cmp qword [r12 + BLK.cache + BUF.len], 0
    je .next
    cmp qword [body + BUF.len], 0
    je .first
    lea rdi, [body]
    mov esi, 10
    call buf_byte
.first:
    lea rdi, [body]
    mov rsi, [r12 + BLK.cache + BUF.ptr]
    mov rdx, [r12 + BLK.cache + BUF.len]
    call buf_append
    jmp .next
.blocks_done:
    call compose_bottom
    mov qword [frame + BUF.len], 0
    cmp qword [tui_full], 0
    jne .full
    lea rdi, [frame]
    mov rsi, [body + BUF.ptr]
    mov rdx, [body + BUF.len]
    call buf_append
    jmp .tail
.full:
    mov rsi, [bottom + BUF.ptr]
    mov rdx, [bottom + BUF.len]
    call count_rows
    mov r13, [tui_rows]
    sub r13, rax                    ; rows for the transcript
    jge .h
    xor r13d, r13d
.h:
    mov rsi, [body + BUF.ptr]
    mov rdx, [body + BUF.len]
    call count_rows
    mov r14, rax                    ; transcript rows
    sub rax, r13                    ; most that can be scrolled back
    jge .m
    xor eax, eax
.m:
    cmp [tui_scroll_off], rax
    jbe .s
    mov [tui_scroll_off], rax
.s:
    sub rax, [tui_scroll_off]
    mov r15, rax                    ; first row shown
    mov rsi, [body + BUF.ptr]
    mov rcx, [body + BUF.len]
    mov rdx, r15
    call skip_rows
    mov rbx, rax
    mov rsi, [body + BUF.ptr]
    mov rcx, [body + BUF.len]
    lea rdx, [r15 + r13]
    call skip_rows
    mov rdx, rax
    sub rdx, rbx
    lea rdi, [frame]
    mov rsi, [body + BUF.ptr]
    add rsi, rbx
    call buf_append
    mov rax, r14
    sub rax, r15
    mov rdx, r13
    sub rdx, rax
    jle .tail
    lea rdi, [frame]
    mov esi, 10
    call buf_fill
.tail:
    lea rdi, [frame]
    mov rsi, [bottom + BUF.ptr]
    mov rdx, [bottom + BUF.len]
    call buf_append
    LEAVE

; row_at: the row at an offset.  in rsi = BUF*, rdx = offset < length
; out rax = its length without the newline
PRIV row_at
    ENTER
    mov rdi, [rsi + BUF.ptr]
    mov rsi, [rsi + BUF.len]
    add rdi, rdx
    sub rsi, rdx
    mov rbx, rsi
    mov dl, 10
    call str_find_byte
    cmp rax, -1
    cmove rax, rbx
    LEAVE

; put_rows: append the rows of [frame] from an offset, separated by CR LF.  in rdi = offset
PRIV put_rows
    ENTER
    mov rbx, rdi
    xor r12d, r12d                  ; not the first
.next:
    cmp rbx, [frame + BUF.len]
    jae .done
    test r12, r12
    jz .row
    PUTS out_buf, 13, 10
.row:
    mov r12d, 1
    lea rsi, [frame]
    mov rdx, rbx
    call row_at
    mov r13, rax
    lea rdi, [out]
    mov rsi, [frame + BUF.ptr]
    add rsi, rbx
    mov rdx, rax
    call buf_append
    lea rbx, [rbx + r13 + 1]
    jmp .next
.done:
    LEAVE
out_buf equ out

; tui_render: bring the terminal up to date.
FUNC tui_render
    ENTER 64
    cmp qword [tui_cols], 0
    je .done
    call compose
    mov qword [out + BUF.len], 0
    PUTS out_buf, 27, "[?2026h"
    mov rsi, [frame + BUF.ptr]
    mov rdx, [frame + BUF.len]
    call count_rows
    mov r15, rax                    ; new rows
    cmp qword [tui_full], 0
    jne .full
    ; the first row that differs
    xor ebx, ebx                    ; offset in both
    xor r12d, r12d                  ; row number
    cmp qword [force], 0
    jne .all
.same:
    cmp rbx, [prev + BUF.len]
    jae .differs
    cmp rbx, [frame + BUF.len]
    jae .differs
    lea rsi, [frame]
    mov rdx, rbx
    call row_at
    mov r13, rax
    lea rsi, [prev]
    mov rdx, rbx
    call row_at
    cmp rax, r13
    jne .differs
    mov rsi, [frame + BUF.ptr]
    add rsi, rbx
    mov rdi, [prev + BUF.ptr]
    add rdi, rbx
    mov rcx, r13
    test rcx, rcx
    jz .equal
    repe cmpsb
    jne .differs
.equal:
    lea rbx, [rbx + r13 + 1]
    inc r12
    jmp .same
.differs:
    mov r14, [prev_rows]
    cmp r12, r15
    jne .changed
    cmp r12, r14
    je .nothing
.changed:
    test r14, r14
    jz .first
    cmp r12, [view_top]             ; a row that has scrolled away changed
    jb .all
    cmp r12, r14
    jb .up
    PUTS out_buf, 13, 10
    mov rdi, rbx
    call put_rows
    jmp .remember
.up:
    mov rax, r14
    dec rax
    sub rax, r12                    ; rows above the cursor
    jz .here
    mov [L(0)], rax
    lea rdi, [out]
    BFMT rdi, "%c[%uA", 27, qword [L(0)]
.here:
    PUTS out_buf, 13, 27, "[J"
    cmp r12, r15
    jb .rest
    ; only rows at the end went away
    test r12, r12
    jz .remember
    PUTS out_buf, 27, "[1A"
    jmp .remember
.rest:
    mov rdi, rbx
    call put_rows
    jmp .remember
.first:
    PUTL out_buf, {13}
    xor edi, edi
    call put_rows
    jmp .remember
.all:
    PUTS out_buf, 27, "[2J", 27, "[H", 27, "[3J"
    xor edi, edi
    call put_rows
    mov qword [view_top], 0
.remember:
    mov rax, r15
    sub rax, [tui_rows]
    jle .swap
    cmp rax, [view_top]
    jbe .swap
    mov [view_top], rax
    jmp .swap
.full:
    xor ebx, ebx                    ; offset in frame
    xor r12d, r12d                  ; row
    xor r14d, r14d                  ; offset in prev
    cmp qword [force], 0
    je .frows
    PUTS out_buf, 27, "[2J"
.frows:
    cmp r12, r15
    jae .remember_full
    cmp r12, [tui_rows]
    jae .remember_full
    lea rsi, [frame]
    mov rdx, rbx
    call row_at
    mov r13, rax
    cmp qword [force], 0
    jne .fwrite
    cmp r14, [prev + BUF.len]
    jae .fwrite
    lea rsi, [prev]
    mov rdx, r14
    call row_at
    mov [L(8)], rax
    cmp rax, r13
    jne .fwrite2
    mov rsi, [frame + BUF.ptr]
    add rsi, rbx
    mov rdi, [prev + BUF.ptr]
    add rdi, r14
    mov rcx, r13
    test rcx, rcx
    jz .fsame
    repe cmpsb
    je .fsame
.fwrite2:
    mov rax, [L(8)]
    lea r14, [r14 + rax + 1]
    jmp .fput
.fsame:
    mov rax, [L(8)]
    lea r14, [r14 + rax + 1]
    jmp .fnext
.fwrite:
    cmp r14, [prev + BUF.len]
    jae .fput
    lea rsi, [prev]
    mov rdx, r14
    call row_at
    lea r14, [r14 + rax + 1]
.fput:
    lea rax, [r12 + 1]
    mov [L(0)], rax
    lea rdi, [out]
    BFMT rdi, "%c[%u;1H%c[2K", 27, qword [L(0)], 27
    lea rdi, [out]
    mov rsi, [frame + BUF.ptr]
    add rsi, rbx
    mov rdx, r13
    call buf_append
.fnext:
    lea rbx, [rbx + r13 + 1]
    inc r12
    jmp .frows
.remember_full:
    mov qword [view_top], 0
.swap:
    mov [prev_rows], r15
    mov qword [prev + BUF.len], 0
    lea rdi, [prev]
    mov rsi, [frame + BUF.ptr]
    mov rdx, [frame + BUF.len]
    call buf_append
    mov qword [force], 0
    PUTS out_buf, 27, "[?2026l"
    mov rdi, [out + BUF.ptr]
    mov rsi, [out + BUF.len]
    call tui_out
.done:
    LEAVE
.nothing:
    LEAVE
