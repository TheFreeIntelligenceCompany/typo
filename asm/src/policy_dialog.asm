; Module "policy": the terminal's question before a tool call (permissions.rs `approval`).
; It takes the place of the message box; questions are answered in the order they came.
%include "src/policy.inc"
%include "src/tui.inc"

API pol_dialog_add, pol_dialog_drop, pol_dialog_active, pol_dialog_render, pol_dialog_key
API pol_gate_answer, agent_abort, pol, time_mono_ms

MAX_ASKS equ 32
EARLY_MS equ 500                ; an Enter this soon after the question opened is not meant for it

struc ASK
    .id     resq 1
    .tc     resq 1
    .reason resb STR_size
endstruc

section .bss
alignb 16
asks:     resb MAX_ASKS * ASK_size
nasks:    resq 1
choice:   resq 1                ; 0 once, 1 for this run, 2 deny
scroll:   resq 1                ; rows of the preview above the window
cut:      resq 1                ; the preview did not fit
shown:    resq 1                ; id the choice was set for
opened:   resq 1                ; when that question was first drawn
early:    resq 1                ; an Enter came too soon
title:    resb BUF_size
body:     resb BUF_size         ; preview, unwrapped
rows_buf: resb BUF_size         ; preview, wrapped
reason_b: resb BUF_size
line:     resb BUF_size
clean:    resb BUF_size
wrap:     resb WRAP_size

section .text

; pol_dialog_active: out eax = 1 while a question is open
FUNC pol_dialog_active
    xor eax, eax
    cmp qword [nasks], 0
    setne al
    ret

; pol_dialog_add: in  rdi = gate id, rsi = TOOLCALL*, rdx, rcx = why it is asked
FUNC pol_dialog_add
    ENTER
    mov rax, [nasks]
    cmp rax, MAX_ASKS
    jae .full
    imul rax, rax, ASK_size
    lea rbx, [asks + rax]
    mov [rbx + ASK.id], rdi
    mov [rbx + ASK.tc], rsi
    mov [rbx + ASK.reason + STR.ptr], rdx
    mov [rbx + ASK.reason + STR.len], rcx
    inc qword [nasks]
    call tui_dirty
    LEAVE
.full:                              ; nobody is asked, so nothing runs
    xor esi, esi
    call pol_gate_answer
    LEAVE

; pol_dialog_drop: forget a question.  in rdi = gate id
FUNC pol_dialog_drop
    ENTER
    xor ebx, ebx
.find:
    cmp rbx, [nasks]
    jae .out
    imul rax, rbx, ASK_size
    cmp [asks + rax], rdi
    je .found
    inc rbx
    jmp .find
.found:
    dec qword [nasks]
    mov rdx, [nasks]
    sub rdx, rbx
    imul rdx, rdx, ASK_size
    lea rdi, [asks + rax]
    lea rsi, [asks + rax + ASK_size]
    call mem_move
    call tui_dirty
.out:
    LEAVE

; answer: what the user chose for the question on screen.  in rdi = 0 deny, 1 once, 2 all
PRIV answer
    ENTER
    mov r12, rdi
    mov r13, [asks + ASK.id]
    mov rdi, r13
    call pol_dialog_drop
    mov rdi, r13
    mov rsi, r12
    call pol_gate_answer
    ; "Allow all" also answers the calls of that tool that wait
    call tui_dirty
    LEAVE

; pol_dialog_key: a key while a question is open.  in rdi = key      out eax = 1
FUNC pol_dialog_key
    ENTER
    cmp qword [nasks], 0
    je .not
    cmp rdi, K_UP
    je .up
    cmp rdi, K_DOWN
    je .down
    cmp rdi, K_ENTER
    je .enter
    cmp rdi, K_ESC
    je .deny
    cmp rdi, K_PGUP
    je .page_up
    cmp rdi, K_PGDN
    je .page_down
    mov rax, M_CTRL | 'c'
    cmp rdi, rax
    je .stop
    jmp .used                       ; a key meant for the question types nothing
.up:
    cmp qword [choice], 0
    je .used
    dec qword [choice]
    jmp .redraw
.down:
    cmp qword [choice], 2
    je .used
    inc qword [choice]
    jmp .redraw
.page_up:
    sub qword [scroll], 5
    jns .redraw
    mov qword [scroll], 0
    jmp .redraw
.page_down:
    add qword [scroll], 5
    jmp .redraw
.enter:
    mov rax, [asks + ASK.id]
    cmp rax, [shown]
    jne .too_soon
    call time_mono_ms
    sub rax, [opened]
    cmp rax, EARLY_MS
    jb .too_soon
    mov edi, 1
    cmp qword [choice], 0
    je .say
    mov edi, 2
    cmp qword [choice], 1
    je .say
.deny:
    xor edi, edi
.say:
    call answer
    jmp .used
.too_soon:
    mov qword [early], 1
    jmp .redraw
.stop:
    ; stops the reply: the pending calls are refused by the abort
    call agent_abort
.redraw:
    call tui_dirty
.used:
    mov eax, 1
    LEAVE
.not:
    xor eax, eax
    LEAVE

; visible: append text with control and direction characters spelled out, tabs as spaces.
; in  rdi = BUF*, rsi, rdx = text (a newline stays)
PRIV visible
    ENTER 16
    mov rbx, rdi
    mov r12, rsi
    lea r13, [rsi + rdx]
.next:
    cmp r12, r13
    jae .out
    mov rdi, r12
    mov rsi, r13
    sub rsi, r12
    call utf8_decode                ; rax = code point or negative, rdx = bytes
    mov r14, rax
    mov r15, rdx
    test rax, rax
    js .bad
    cmp rax, 10
    je .plain
    cmp rax, 9
    je .tab
    cmp rax, 32
    jb .hex
    cmp rax, 127
    jb .plain
    cmp rax, 160
    jb .hex
    cmp rax, 0x061c
    je .uni
    cmp rax, 0x200e
    je .uni
    cmp rax, 0x200f
    je .uni
    lea rcx, [rax - 0x202a]
    cmp rcx, 4
    jbe .uni
    lea rcx, [rax - 0x2066]
    cmp rcx, 3
    jbe .uni
.plain:
    mov rdi, rbx
    mov rsi, r12
    mov rdx, r15
    call buf_append
    jmp .step
.tab:
    mov rdi, rbx
    LSTR rsi, rdx, "    "
    call buf_append
    jmp .step
.hex:
    mov edi, r14d
    shr edi, 4
    call hex_digit
    mov [L(0)], al
    mov edi, r14d
    call hex_digit
    mov [L(1)], al
    BFMT rbx, "\x"
    mov rdi, rbx
    lea rsi, [L(0)]
    mov edx, 2
    call buf_append
    jmp .step
.uni:
    mov edi, r14d
    shr edi, 12
    call hex_digit
    mov [L(0)], al
    mov edi, r14d
    shr edi, 8
    call hex_digit
    mov [L(1)], al
    mov edi, r14d
    shr edi, 4
    call hex_digit
    mov [L(2)], al
    mov edi, r14d
    call hex_digit
    mov [L(3)], al
    BFMT rbx, "\u{"
    mov rdi, rbx
    lea rsi, [L(0)]
    mov edx, 4
    call buf_append
    mov rdi, rbx
    mov esi, '}'
    call buf_byte
    jmp .step
.bad:
    mov r15d, 1
    BFMT rbx, "?"
.step:
    test r15, r15
    jnz .forward
    mov r15d, 1
.forward:
    add r12, r15
    jmp .next
.out:
    LEAVE

PRIV hex_digit
    mov eax, edi
    and eax, 15
    add eax, '0'
    cmp eax, '9'
    jbe .out
    add eax, 'a' - '0' - 10
.out:
    ret

; count_lines: as Rust's str::lines.  in rdi, rsi = text     out rax
PRIV count_lines
    xor eax, eax
    test rsi, rsi
    jz .out
    xor ecx, ecx
.next:
    cmp byte [rdi + rcx], 10
    jne .step
    inc rax
.step:
    inc rcx
    cmp rcx, rsi
    jb .next
    cmp byte [rdi + rsi - 1], 10
    je .out
    inc rax
.out:
    ret

; text_of: a string argument.  in rdi = arguments, rsi, rdx = key    out rax, rdx; 0 if not text
PRIV text_of
    sub rsp, 8
    call json_get
    mov rdi, rax
    call json_str
    add rsp, 8
    ret

; path_of: `path`, else `file_path`.  in rdi = arguments     out rax, rdx
PRIV path_of
    push rbx
    mov rbx, rdi
    LSTR rsi, rdx, "path"
    call text_of
    test rax, rax
    jnz .out
    mov rdi, rbx
    LSTR rsi, rdx, "file_path"
    call text_of
.out:
    pop rbx
    ret

; named_file: append the file as the call names it, followed by the file it really is when
; a link leads elsewhere.  in rdi = BUF*, rsi, rdx = path as given
PRIV named_file
    ENTER 32
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    call visible
    mov rdi, r12
    mov rsi, r13
    call pol_resolve
    test rax, rax
    js .out
    mov r14, rax
    mov r15, rdx
    mov rdi, rax
    mov rsi, rdx
    call pol_normalize
    mov [L(0)], rax                 ; plain
    mov [L(8)], rdx
    ; the session folder may itself be reached through a link: that is not news
    mov rdi, [pol + POL.cwd + STR.ptr]
    mov rsi, [pol + POL.cwd + STR.len]
    call pol_real
    mov [L(16)], rax
    mov [L(24)], rdx
    mov rdi, r14
    mov rsi, r15
    call pol_real
    mov r14, rax
    mov r15, rdx
    ; the expected file: the real folder and what the plain path has below the folder
    mov rcx, [pol + POL.cwd + STR.len]
    cmp [L(8)], rcx
    jbe .outside
    mov rdi, [L(0)]
    mov rsi, rcx
    mov rdx, [pol + POL.cwd + STR.ptr]
    call str_eq
    test eax, eax
    jz .outside
    mov rcx, [pol + POL.cwd + STR.len]
    mov rax, [L(0)]
    cmp byte [rax + rcx], '/'
    jne .outside
    add rax, rcx
    mov rdx, [L(8)]
    sub rdx, rcx
    CAT qword [L(16)], qword [L(24)], rax, rdx, qword 0, qword 0
    jmp .compare
.outside:
    mov rax, [L(0)]
    mov rdx, [L(8)]
.compare:
    mov rdi, rax
    mov rsi, rdx
    mov rdx, r14
    mov rcx, r15
    call str_eq
    test eax, eax
    jnz .out
    BFMT rbx, " → "
    mov rdi, rbx
    mov rsi, r14
    mov rdx, r15
    call visible
.out:
    LEAVE

; question: build [title] and [body] for a call.  in rdi = TOOLCALL*
; out rax = the shell's name of the second choice is built by session_choice
PRIV question
    ENTER STAT_size + 96
%define NAME L(0)
%define NLEN L(8)
%define ARGS_ L(16)
%define CMD L(24)
%define CMDN L(32)
%define PATH L(40)
%define PATHN L(48)
%define BG L(56)
%define NEW L(64)
    mov r12, rdi
    mov rax, [r12 + TOOLCALL.name + STR.ptr]
    mov [NAME], rax
    mov rax, [r12 + TOOLCALL.name + STR.len]
    mov [NLEN], rax
    mov r13, [r12 + TOOLCALL.args]
    mov [ARGS_], r13
    lea rdi, [pol_tmp]
    call arena_reset
    mov qword [title + BUF.len], 0
    mov qword [body + BUF.len], 0
    lea rbx, [title]
    mov rdi, r13
    LSTR rsi, rdx, "command"
    call text_of
    mov [CMD], rax
    mov [CMDN], rdx
    mov rdi, r13
    call path_of
    mov [PATH], rax
    mov [PATHN], rdx
    mov qword [BG], 0
    ; a write over or into a file says so
    STREQ [NAME], [NLEN], "write"
    jz .shell
    cmp qword [PATH], 0
    je .shell
    mov rdi, r13
    LSTR rsi, rdx, "content"
    call text_of
    test rax, rax
    jz .shell
    mov rdi, rax
    mov rsi, rdx
    call count_lines
    mov [NEW], rax
    mov rdi, [PATH]
    mov rsi, [PATHN]
    call pol_resolve
    test rax, rax
    js .shell
    mov r14, rax
    mov r15, rdx
    mov rdi, rax
    mov rsi, rdx
    lea rdx, [L(96)]
    call file_stat
    cmp rax, -ENOENT
    jne .exists
    BFMT rbx, "Create "
    mov rdi, rbx
    mov rsi, [PATH]
    mov rdx, [PATHN]
    call named_file
    mov r14, [NEW]
    BFMT rbx, "? (%u line", r14
    cmp r14, 1
    je .one
    BFMT rbx, "s"
.one:
    BFMT rbx, ")"
    jmp .preview
.exists:
    test rax, rax
    jnz .shell
    mov eax, [L(96) + STAT.mode]
    and eax, S_IFMT
    cmp eax, S_IFREG
    jne .shell
    cmp qword [L(96) + STAT.size], 10 << 20
    ja .shell
    lea rdi, [pol_tmp]
    mov rsi, r14
    mov rdx, r15
    mov rcx, 11 << 20
    call file_read
    test rax, rax
    js .shell
    mov rdi, rax
    mov rsi, rdx
    call count_lines
    mov r14, rax
    BFMT rbx, "Replace "
    mov rdi, rbx
    mov rsi, [PATH]
    mov rdx, [PATHN]
    call named_file
    mov r15, [NEW]
    BFMT rbx, "? (%u → %u line", r14, r15
    cmp r15, 1
    je .one
    BFMT rbx, "s)"
    jmp .preview
.shell:
    STREQ [NAME], [NLEN], "background_shell"
    jz .shell2
    cmp qword [CMD], 0
    jne .background
    BFMT rbx, "Allow changes to background commands?"
    jmp .preview
.shell2:
    ISWORD qword [NAME], qword [NLEN], "bash|powershell"
    jz .paths
    cmp qword [CMD], 0
    je .paths
    mov rdi, r13
    LSTR rsi, rdx, "background"
    call json_get
    mov rdi, rax
    xor esi, esi
    call json_bool
    test eax, eax
    jnz .background
    LSTR rsi, rdx, "Bash"
    STREQ [NAME], [NLEN], "bash"
    jnz .shellname
    LSTR rsi, rdx, "PowerShell"
.shellname:
    mov r14, rsi
    mov r15, rdx
    BFMT rbx, "Allow %s to run this command?", r14, r15
    jmp .preview
.background:
    mov qword [BG], 1
    BFMT rbx, "Allow this command to run in the background?"
    jmp .preview
.paths:
    cmp qword [PATH], 0
    je .bare
    BFMT rbx, "Allow %s to ", qword [NAME], qword [NLEN]
    mov rdi, rbx
    mov rsi, [PATH]
    mov rdx, [PATHN]
    call named_file
    BFMT rbx, "?"
    jmp .preview
.bare:
    BFMT rbx, "Allow %s?", qword [NAME], qword [NLEN]

    ; ---- what the call will do ----
.preview:
    lea rbx, [line]
    mov qword [line + BUF.len], 0
    ISWORD qword [NAME], qword [NLEN], "bash|powershell|background_shell"
    jz .content
    cmp qword [CMD], 0
    je .content
    mov rdi, rbx
    mov rsi, [CMD]
    mov rdx, [CMDN]
    call buf_append
    jmp .shown
.content:
    STREQ [NAME], [NLEN], "write"
    jz .edit
    mov rdi, [ARGS_]
    LSTR rsi, rdx, "content"
    call text_of
    test rax, rax
    jz .json
    mov rdi, rbx
    mov rsi, rax
    call buf_append
    jmp .shown
.edit:
    STREQ [NAME], [NLEN], "edit"
    jz .json
    mov rdi, rbx
    mov rsi, [ARGS_]
    call edit_lines
    test eax, eax
    jnz .shown
    mov qword [line + BUF.len], 0
.json:
    mov r13, [ARGS_]
    mov rdi, r13
    call json_len
    test rax, rax
    jz .shown
    mov rdi, rbx
    mov rsi, r13
    mov edx, 2
    call json_write_pretty
.shown:
    lea rdi, [body]
    mov rsi, [line + BUF.ptr]
    mov rdx, [line + BUF.len]
    call visible
    mov rax, [BG]
    LEAVE
%undef NAME
%undef NLEN
%undef ARGS_
%undef CMD
%undef CMDN
%undef PATH
%undef PATHN
%undef BG
%undef NEW

; prefixed: each line of a text with a mark before it.  in rdi = BUF*, rsi, rdx = text,
; ecx = mark byte
PRIV prefixed
    ENTER
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    mov r14d, ecx
.next:
    test r13, r13
    jz .out
    cmp qword [rbx + BUF.len], 0
    je .mark
    mov rdi, rbx
    mov esi, 10
    call buf_byte
.mark:
    mov rdi, rbx
    mov esi, r14d
    call buf_byte
    mov rdi, rbx
    mov esi, ' '
    call buf_byte
    mov rdi, r12
    mov rsi, r13
    mov edx, 10
    call str_find_byte
    mov r15, r13
    test rax, rax
    js .rest
    mov r15, rax
.rest:
    mov rdi, rbx
    mov rsi, r12
    mov rdx, r15
    call buf_append
    cmp r15, r13
    jae .out
    lea r12, [r12 + r15 + 1]
    sub r13, r15
    dec r13
    jmp .next
.out:
    LEAVE

; one_edit: the removed and added lines of a replacement.  in rdi = BUF*, rsi = object
; out eax = 0 when it does not have both texts
PRIV one_edit
    ENTER 32
    mov rbx, rdi
    mov r12, rsi
    mov rdi, rsi
    LSTR rsi, rdx, "oldText"
    call text_of
    test rax, rax
    jz .no
    mov r13, rax
    mov r14, rdx
    mov rdi, r12
    LSTR rsi, rdx, "newText"
    call text_of
    test rax, rax
    jz .no
    mov r15, rax
    mov [L(0)], rdx
    mov rdi, rbx
    mov rsi, r13
    mov rdx, r14
    mov ecx, '-'
    call prefixed
    mov rdi, rbx
    mov rsi, r15
    mov rdx, [L(0)]
    mov ecx, '+'
    call prefixed
    mov eax, 1
    LEAVE
.no:
    xor eax, eax
    LEAVE

; edit_lines: an edit as the change it makes: the `edits` array and a top-level pair.
; in  rdi = BUF*, rsi = arguments       out eax = 0 when it cannot be shown so
PRIV edit_lines
    ENTER 32
    mov rbx, rdi
    mov r12, rsi
    JGET r12, "edits"
    mov r13, rax
    mov rdi, rax
    call json_type
    xor r14d, r14d                  ; how many pairs
    cmp eax, JT_ARR
    jne .top
    mov rdi, r13
    call json_len
    mov r14, rax
.top:
    xor r15d, r15d                  ; a top-level pair too
    mov rdi, r12
    LSTR rsi, rdx, "oldText"
    call text_of
    test rax, rax
    jnz .has
    mov rdi, r12
    LSTR rsi, rdx, "newText"
    call text_of
    test rax, rax
    jz .count
.has:
    mov r15d, 1
.count:
    mov rax, r14
    add rax, r15
    jz .no
    mov [L(8)], rax                 ; all
    mov qword [L(0)], 0             ; done
    test r14, r14
    jz .last
    mov rdi, r13
    call json_first
    mov r13, rax
.pair:
    test r13, r13
    jz .last
    call .number
    mov rdi, rbx
    mov rsi, r13
    call one_edit
    test eax, eax
    jz .no
    mov r13, [r13 + JN.next]
    jmp .pair
.last:
    test r15, r15
    jz .yes
    call .number
    mov rdi, rbx
    mov rsi, r12
    call one_edit
    test eax, eax
    jz .no
.yes:
    mov eax, 1
    LEAVE
.no:
    xor eax, eax
    LEAVE
.number:
    sub rsp, 8
    inc qword [L(0)]
    cmp qword [L(8)], 1
    je .numbered
    cmp qword [rbx + BUF.len], 0
    je .head
    mov rdi, rbx
    mov esi, 10
    call buf_byte
.head:
    BFMT rbx, "edit %u of %u", qword [L(0)], qword [L(8)]
.numbered:
    add rsp, 8
    ret

; row: one row of the box.  in rdi = BUF* out, rsi, rdx = text, rcx = inner width
PRIV row
    ENTER
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    mov r14, rcx
    lea rdi, [wrap]
    mov esi, WRAP_size
    call mem_zero
    mov [wrap + WRAP.out], rbx
    mov [wrap + WRAP.text + STR.ptr], r12
    mov [wrap + WRAP.text + STR.len], r13
    mov [wrap + WRAP.width], r14
    LSTR rax, rdx, "  │ "
    mov [wrap + WRAP.first + STR.ptr], rax
    mov [wrap + WRAP.first + STR.len], rdx
    mov [wrap + WRAP.rest + STR.ptr], rax
    mov [wrap + WRAP.rest + STR.len], rdx
    LSTR rax, rdx, " │"
    mov [wrap + WRAP.suffix + STR.ptr], rax
    mov [wrap + WRAP.suffix + STR.len], rdx
    mov qword [wrap + WRAP.pad], 1
    lea rdi, [wrap]
    call tui_wrap
    LEAVE

; rule: a horizontal edge.  in rdi = BUF*, rsi, rdx = left end, rcx, r8 = right end,
; r9 = width between the ends
PRIV rule
    ENTER
    mov rbx, rdi
    mov r12, rcx
    mov r13, r8
    mov r14, r9
    call buf_append
.line:
    test r14, r14
    jz .end
    mov rdi, rbx
    LSTR rsi, rdx, "─"
    call buf_append
    dec r14
    jmp .line
.end:
    mov rdi, rbx
    mov rsi, r12
    mov rdx, r13
    call buf_append
    mov rdi, rbx
    mov esi, 10
    call buf_byte
    LEAVE

; pol_dialog_render: the question as a box.  in rdi = BUF* (rows end in newlines),
; rsi = columns, rdx = rows of the screen
FUNC pol_dialog_render
    ENTER 96
%define OUT L(0)
%define WIDTH L(8)           ; of the text
%define ROWS L(16)
%define TOTAL L(24)
%define ROOM L(32)
%define BG L(40)
%define I L(48)
    cmp qword [nasks], 0
    je .out
    mov [OUT], rdi
    mov rax, rsi
    sub rax, 8
    cmp rax, 10
    jge .width
    mov eax, 10
.width:
    mov [WIDTH], rax
    mov [ROWS], rdx
    mov rax, [asks + ASK.id]
    cmp rax, [shown]
    je .built
    mov [shown], rax
    mov qword [scroll], 0
    mov qword [choice], 0
    mov qword [cut], 0
    mov qword [early], 0
    call time_mono_ms
    mov [opened], rax
.built:
    mov rdi, [asks + ASK.tc]
    call question
    mov [BG], rax
    ; the title sits in the top edge when it fits, else in rows of its own
    mov rdi, [OUT]
    LSTR rsi, rdx, "  ╭ "
    call buf_append
    mov rdi, [title + BUF.ptr]
    mov rsi, [title + BUF.len]
    call utf8_count
    mov rbx, rax
    cmp rax, [WIDTH]
    ja .long
    mov rdi, [OUT]
    mov rsi, [title + BUF.ptr]
    mov rdx, [title + BUF.len]
    call buf_append
    mov rdi, [OUT]
    LSTR rsi, rdx, " "
    LSTR rcx, r8, "╮"
    mov r9, [WIDTH]
    sub r9, rbx
    call rule
    jmp .preview
.long:
    mov rdi, [OUT]
    xor esi, esi
    xor edx, edx
    LSTR rcx, r8, "╮"
    mov r9, [WIDTH]
    inc r9
    call rule
    mov rdi, [OUT]
    mov rsi, [title + BUF.ptr]
    mov rdx, [title + BUF.len]
    mov rcx, [WIDTH]
    call row
.preview:
    mov qword [rows_buf + BUF.len], 0
    cmp qword [body + BUF.len], 0
    je .reason
    mov qword [I], 0
.line:
    mov r12, [I]
    cmp r12, [body + BUF.len]
    jae .wrapped
    mov rdi, [body + BUF.ptr]
    add rdi, r12
    mov rsi, [body + BUF.len]
    sub rsi, r12
    mov edx, 10
    call str_find_byte
    mov rbx, [body + BUF.len]
    sub rbx, r12
    test rax, rax
    js .whole
    mov rbx, rax
.whole:
    lea rax, [r12 + rbx + 1]
    mov [I], rax
    mov qword [clean + BUF.len], 0
    lea rdi, [clean]
    LSTR rsi, rdx, "  "
    call buf_append
    lea rdi, [clean]
    mov rsi, [body + BUF.ptr]
    add rsi, r12
    mov rdx, rbx
    call buf_append
    lea rdi, [rows_buf]
    mov rsi, [clean + BUF.ptr]
    mov rdx, [clean + BUF.len]
    mov rcx, [WIDTH]
    call row
    jmp .line
.wrapped:
    ; how many rows there are and how many can be shown
    mov rdi, [rows_buf + BUF.ptr]
    mov rsi, [rows_buf + BUF.len]
    call count_lines
    mov [TOTAL], rax
    mov rcx, [ROWS]
    sub rcx, 16
    cmp rcx, 3
    jge .room
    mov ecx, 3
.room:
    mov [ROOM], rcx
    sub rax, rcx
    jg .over
    xor eax, eax
    jmp .clamp
.over:
    mov qword [cut], 1
.clamp:
    cmp [scroll], rax
    jbe .window
    mov [scroll], rax
.window:
    mov r12, [rows_buf + BUF.ptr]
    mov r13, [rows_buf + BUF.len]
    xor r14d, r14d                  ; row number
.emit:
    test r13, r13
    jz .emitted
    mov rdi, r12
    mov rsi, r13
    mov edx, 10
    call str_find_byte
    mov r15, rax
    inc r15
    mov rax, r14
    sub rax, [scroll]
    js .skip
    cmp rax, [ROOM]
    jae .skip
    mov rdi, [OUT]
    mov rsi, r12
    mov rdx, r15
    call buf_append
.skip:
    inc r14
    add r12, r15
    sub r13, r15
    jmp .emit
.emitted:
    mov rax, [TOTAL]
    cmp rax, [ROOM]
    jbe .gap
    sub rax, [ROOM]
    mov rbx, rax
    mov qword [clean + BUF.len], 0
    lea r12, [clean]
    BFMT r12, "  … %u more lines (PgUp/PgDn scroll)", rbx
    mov rdi, [OUT]
    mov rsi, [clean + BUF.ptr]
    mov rdx, [clean + BUF.len]
    mov rcx, [WIDTH]
    call row
.gap:
    call .blank
.reason:
    ; the reason, without backticks, with the mode's name
    mov qword [reason_b + BUF.len], 0
    mov r12, [asks + ASK.reason + STR.ptr]
    mov r13, [asks + ASK.reason + STR.len]
    mov rdi, r12
    mov rsi, r13
    LSTR rdx, rcx, "Ask mode is on:"
    call str_starts
    test eax, eax
    jz .copy
    lea rdi, [reason_b]
    LSTR rsi, rdx, "Ask me first is on:"
    call buf_append
    add r12, 15
    sub r13, 15
.copy:
    test r13, r13
    jz .said
    cmp byte [r12], '`'
    je .tick
    lea rdi, [reason_b]
    movzx esi, byte [r12]
    call buf_byte
.tick:
    inc r12
    dec r13
    jmp .copy
.said:
    mov rdi, [OUT]
    mov rsi, [reason_b + BUF.ptr]
    mov rdx, [reason_b + BUF.len]
    mov rcx, [WIDTH]
    call row
    cmp qword [BG], 0
    je .note
    mov rdi, [OUT]
    LSTR rsi, rdx, "It keeps running after Esc. /shells stops it."
    mov rcx, [WIDTH]
    call row
.note:
    mov rdi, [OUT]
    LSTR rsi, rdx, '"Allow all" can be taken back with /permissions forget.'
    mov rcx, [WIDTH]
    call row
    cmp qword [early], 0
    je .spaced
    mov rdi, [OUT]
    LSTR rsi, rdx, "This question just opened. Press Enter again to choose."
    mov rcx, [WIDTH]
    call row
.spaced:
    call .blank
    ; a command that runs and cannot be seen whole is not approved by an early Enter
    cmp qword [cut], 1
    jne .options
    mov qword [cut], 2
    mov rax, [asks + ASK.tc]
    ISWORD qword [rax + TOOLCALL.name + STR.ptr], qword [rax + TOOLCALL.name + STR.len], "bash|powershell|background_shell|edit|saveTool"
    jz .options
    mov qword [choice], 2
.options:
    xor ebx, ebx
.option:
    mov qword [clean + BUF.len], 0
    lea r12, [clean]
    cmp rbx, [choice]
    jne .unmarked
    BFMT r12, "→ "
    jmp .label
.unmarked:
    BFMT r12, "  "
.label:
    cmp rbx, 1
    je .all
    ja .denial
    BFMT r12, "Allow once"
    jmp .put
.denial:
    BFMT r12, "Deny"
    jmp .put
.all:
    mov rdi, r12
    mov rsi, [asks + ASK.tc]
    call session_choice
.put:
    mov rdi, [OUT]
    mov rsi, [clean + BUF.ptr]
    mov rdx, [clean + BUF.len]
    mov rcx, [WIDTH]
    call row
    inc rbx
    cmp rbx, 3
    jb .option
    mov rdi, [OUT]
    LSTR rsi, rdx, "  ├"
    LSTR rcx, r8, "┤"
    mov r9, [WIDTH]
    add r9, 2
    call rule
    mov rdi, [OUT]
    LSTR rsi, rdx, "↑↓ move   Enter choose   Ctrl+C stop the reply   Esc deny"
    mov rcx, [WIDTH]
    call row
    mov rdi, [OUT]
    LSTR rsi, rdx, "  ╰"
    LSTR rcx, r8, "╯"
    mov r9, [WIDTH]
    add r9, 2
    call rule
.out:
    LEAVE
.blank:
    sub rsp, 8
    mov rdi, [OUT]
    LSTR rsi, rdx, " "
    mov rcx, [WIDTH]
    call row
    add rsp, 8
    ret
%undef OUT
%undef WIDTH
%undef ROWS
%undef TOTAL
%undef ROOM
%undef BG
%undef I

; session_choice: what the second choice covers.  in rdi = BUF*, rsi = TOOLCALL*
PRIV session_choice
    ENTER
    mov rbx, rdi
    mov r12, [rsi + TOOLCALL.name + STR.ptr]
    mov r13, [rsi + TOOLCALL.name + STR.len]
    BFMT rbx, "Allow "
    ISWORD r12, r13, "edit|write"
    jz .shell
    BFMT rbx, "all file changes"
    jmp .until
.shell:
    ISWORD r12, r13, "bash|powershell"
    jz .background
    BFMT rbx, "all %s commands", r12, r13
    jmp .until
.background:
    STREQ r12, r13, "background_shell"
    jz .agent
    BFMT rbx, "all background commands"
    jmp .until
.agent:
    STREQ r12, r13, "subagent"
    jz .workflow
    BFMT rbx, "starting any agent"
    jmp .until
.workflow:
    STREQ r12, r13, "workflow"
    jz .other
    BFMT rbx, "saving and running any workflow"
    jmp .until
.other:
    BFMT rbx, "all %s calls", r12, r13
.until:
    BFMT rbx, " until you exit"
    LEAVE
