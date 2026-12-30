; Module "screens": keybindings.json. A key the user bound to an action is handed to the
; terminal interface as that action's default key, and a default key that was bound away
; does nothing. Specification: keybindings.rs, keybinding_config.rs.
%include "inc/typo.inc"
%include "src/tui.inc"
%include "src/screens.inc"

MAX_KEYS equ 8
struc ACT
    .name     resq 1                ; C strings
    .legacy   resq 1
    .canon    resq 1                ; the key the interface acts on
    .defaults resq 3                ; 0 terminated unless full
    .set      resq 1                ; 1: the file names this action
    .n        resq 1
    .keys     resq MAX_KEYS
endstruc

%macro ACTION 4-6 0, 0              ; name, legacy, canonical key, defaults..
%defstr %%n %1
%defstr %%l %2
section .rodata
%%name: db %%n, 0
%%legacy: db %%l, 0
section .data
    dq %%name, %%legacy, %3, %4, %5, %6
    times MAX_KEYS + 2 dq 0
%endmacro

section .data
align 8
actions:
    ACTION app.interrupt, interrupt, K_ESC, K_ESC
    ACTION app.clear, clear, M_CTRL | 'c', M_CTRL | 'c'
    ACTION app.exit, exit, M_CTRL | 'd', M_CTRL | 'd'
    ACTION app.suspend, suspend, M_CTRL | 'z', M_CTRL | 'z'
    ACTION app.thinking.cycle, cycleThinkingLevel, M_SHIFT | K_TAB, M_SHIFT | K_TAB
    ACTION app.model.select, selectModel, M_CTRL | 'l', M_CTRL | 'l'
    ACTION app.tools.expand, expandTools, M_CTRL | 'o', M_CTRL | 'o'
    ACTION app.thinking.toggle, toggleThinking, M_CTRL | 't', M_CTRL | 't'
    ACTION app.editor.external, externalEditor, M_CTRL | 'g', M_CTRL | 'g'
    ACTION app.message.copy, copyMessage, M_CTRL | 'x', M_CTRL | 'x'
    ACTION app.message.followUp, followUp, M_ALT | K_ENTER, M_ALT | K_ENTER
    ACTION app.message.dequeue, dequeue, M_ALT | K_UP, M_ALT | K_UP
    ACTION tui.input.submit, submit, K_ENTER, K_ENTER
    ACTION tui.input.newLine, newLine, M_SHIFT | K_ENTER, M_SHIFT | K_ENTER, M_CTRL | 'j'
    ACTION tui.editor.cursorUp, cursorUp, K_UP, K_UP
    ACTION tui.editor.cursorDown, cursorDown, K_DOWN, K_DOWN
    ACTION tui.editor.cursorLeft, cursorLeft, K_LEFT, K_LEFT, M_CTRL | 'b'
    ACTION tui.editor.cursorRight, cursorRight, K_RIGHT, K_RIGHT, M_CTRL | 'f'
    ACTION tui.editor.cursorWordLeft, cursorWordLeft, M_ALT | 'b', M_ALT | K_LEFT, M_CTRL | K_LEFT, M_ALT | 'b'
    ACTION tui.editor.cursorWordRight, cursorWordRight, M_ALT | 'f', M_ALT | K_RIGHT, M_CTRL | K_RIGHT, M_ALT | 'f'
    ACTION tui.editor.cursorLineStart, cursorLineStart, K_HOME, K_HOME, M_CTRL | K_HOME, M_CTRL | 'a'
    ACTION tui.editor.cursorLineEnd, cursorLineEnd, K_END, K_END, M_CTRL | K_END, M_CTRL | 'e'
    ACTION tui.editor.jumpForward, jumpForward, M_CTRL | ']', M_CTRL | ']'
    ACTION tui.editor.jumpBackward, jumpBackward, M_CTRL | M_ALT | ']', M_CTRL | M_ALT | ']'
    ACTION tui.editor.pageUp, pageUp, K_PGUP, K_PGUP, M_CTRL | K_PGUP
    ACTION tui.editor.pageDown, pageDown, K_PGDN, K_PGDN, M_CTRL | K_PGDN
    ACTION tui.editor.deleteCharBackward, deleteCharBackward, K_BACK, K_BACK
    ; ctrl+d is app.exit's row above, which also deletes forward in a text
    ACTION tui.editor.deleteCharForward, deleteCharForward, K_DELETE, K_DELETE
    ACTION tui.editor.deleteWordBackward, deleteWordBackward, M_CTRL | 'w', M_CTRL | 'w', M_ALT | K_BACK
    ACTION tui.editor.deleteWordForward, deleteWordForward, M_ALT | 'd', M_ALT | 'd', M_ALT | K_DELETE
    ACTION tui.editor.deleteToLineStart, deleteToLineStart, M_CTRL | 'u', M_CTRL | 'u'
    ACTION tui.editor.deleteToLineEnd, deleteToLineEnd, M_CTRL | 'k', M_CTRL | 'k'
    ACTION tui.editor.yank, yank, M_CTRL | 'y', M_CTRL | 'y'
    ACTION tui.editor.yankPop, yankPop, M_ALT | 'y', M_ALT | 'y'
    ACTION tui.editor.undo, undo, M_CTRL | '-', M_CTRL | '-'
actions_end:

section .rodata
; names of keys that are not one character
%macro KEYNAME 2
    %strlen %%n %1
    db %%n, %1
    dd %2
%endmacro
key_names:
    KEYNAME "enter", K_ENTER
    KEYNAME "return", K_ENTER
    KEYNAME "escape", K_ESC
    KEYNAME "esc", K_ESC
    KEYNAME "tab", K_TAB
    KEYNAME "backspace", K_BACK
    KEYNAME "delete", K_DELETE
    KEYNAME "home", K_HOME
    KEYNAME "end", K_END
    KEYNAME "pageup", K_PGUP
    KEYNAME "pagedown", K_PGDN
    KEYNAME "up", K_UP
    KEYNAME "down", K_DOWN
    KEYNAME "left", K_LEFT
    KEYNAME "right", K_RIGHT
    KEYNAME "space", ' '
    db 0

section .bss
arena:  resb ARENA_size
loaded: resq 1
lower:  resb 64

section .text

; parse_key: "ctrl+shift+x" as the decoder reports it.  in rdi, rsi  out rax = key or 0
PRIV parse_key
    ENTER
    cmp rsi, 1
    jb .no
    cmp rsi, 63
    ja .no
    xor ecx, ecx
.lower:
    cmp rcx, rsi
    jae .lowered
    mov al, [rdi + rcx]
    lea edx, [rax - 'A']
    cmp dl, 25
    ja .keep
    or al, 32
.keep:
    lea rdx, [lower]
    mov [rdx + rcx], al
    inc rcx
    jmp .lower
.lowered:
    cmp byte [rdi + rsi - 1], '+'
    je .no
    lea rbx, [lower]
    mov r12, rsi                    ; length left
    xor r13d, r13d                  ; modifiers
.modifier:
    mov rdi, rbx
    mov rsi, r12
    LSTR rdx, rcx, "shift+"
    call str_starts
    test eax, eax
    jz .alt
    mov rax, M_SHIFT
    mov ecx, 6
    jmp .taken
.alt:
    mov rdi, rbx
    mov rsi, r12
    LSTR rdx, rcx, "alt+"
    call str_starts
    test eax, eax
    jz .ctrl
    mov rax, M_ALT
    mov ecx, 4
    jmp .taken
.ctrl:
    mov rdi, rbx
    mov rsi, r12
    LSTR rdx, rcx, "ctrl+"
    call str_starts
    test eax, eax
    jz .name
    mov rax, M_CTRL
    mov ecx, 5
.taken:
    or r13, rax
    add rbx, rcx
    sub r12, rcx
    jmp .modifier
.name:
    lea r14, [key_names]
.next:
    movzx r15d, byte [r14]
    test r15d, r15d
    jz .char
    mov rdi, rbx
    mov rsi, r12
    lea rdx, [r14 + 1]
    mov rcx, r15
    call str_eq
    test eax, eax
    jnz .named
    lea r14, [r14 + r15 + 5]
    jmp .next
.named:
    mov eax, [r14 + r15 + 1]
    or rax, r13
    LEAVE
.char:
    cmp r12, 1
    jne .no
    movzx eax, byte [rbx]
    cmp eax, 32
    jbe .no
    cmp eax, 127
    jae .no
    ; a shifted letter alone arrives as the capital
    mov rcx, M_SHIFT
    cmp r13, rcx
    jne .mods
    lea ecx, [rax - 'a']
    cmp ecx, 25
    ja .mods
    sub eax, 32
    LEAVE
.mods:
    or rax, r13
    LEAVE
.no:
    xor eax, eax
    LEAVE

; take: add the key named by a JSON string to an action.  in rdi = ACT*, rsi = node
PRIV take
    ENTER
    mov rbx, rdi
    mov rdi, rsi
    call json_str
    mov rdi, rax
    mov rsi, rdx
    call parse_key
    test rax, rax
    jz .done
    mov rcx, [rbx + ACT.n]
    cmp rcx, MAX_KEYS
    jae .done
    mov [rbx + ACT.keys + rcx * 8], rax
    inc qword [rbx + ACT.n]
.done:
    LEAVE

; load: read the agent folder's keybindings.json once
PRIV load
    ENTER
    mov qword [loaded], 1
    call env_agent_dir
    test rax, rax
    js .done
    lea rdi, [arena]
    mov rsi, rax
    LSTR rcx, r8, "keybindings.json"
    call path_join
    lea rdi, [arena]
    mov rsi, rax
    call json_parse_file
    test rax, rax
    js .done
    mov r12, rax                    ; the object
    mov rdi, rax
    call json_type
    cmp eax, JT_OBJ
    jne .done
    lea rbx, [actions]
.action:
    lea rax, [actions_end]
    cmp rbx, rax
    jae .done
    mov rdi, [rbx + ACT.name]
    call str_len
    mov rdi, r12
    mov rsi, [rbx + ACT.name]
    mov rdx, rax
    call json_get
    test rax, rax
    jnz .have
    mov rdi, [rbx + ACT.legacy]
    call str_len
    mov rdi, r12
    mov rsi, [rbx + ACT.legacy]
    mov rdx, rax
    call json_get
    test rax, rax
    jz .next
.have:
    mov r13, rax
    mov rdi, rax
    call json_type
    cmp eax, JT_STR
    jne .array
    mov qword [rbx + ACT.set], 1
    mov rdi, rbx
    mov rsi, r13
    call take
    jmp .next
.array:
    cmp eax, JT_ARR
    jne .next
    ; a list with something else than names in it is not a setting
    mov rdi, r13
    call json_first
    mov r14, rax
.check:
    test r14, r14
    jz .strings
    mov rdi, r14
    call json_type
    cmp eax, JT_STR
    jne .next
    mov r14, [r14 + JN.next]
    jmp .check
.strings:
    mov qword [rbx + ACT.set], 1
    mov rdi, r13
    call json_first
    mov r14, rax
.each:
    test r14, r14
    jz .next
    mov rdi, rbx
    mov rsi, r14
    call take
    mov r14, [r14 + JN.next]
    jmp .each
.next:
    add rbx, ACT_size
    jmp .action
.done:
    LEAVE

; scr_remap: what the interface should take a pressed key for.
; in rdi = key      out rax = key, or 0 when it has been bound away
FUNC scr_remap
    ENTER
    mov rbx, rdi
    cmp qword [loaded], 0
    jne .ready
    call load
.ready:
    ; bound by the user: the first action that names it
    lea rax, [actions]
    lea r8, [actions_end]
.user:
    cmp rax, r8
    jae .away
    xor ecx, ecx
.key:
    cmp rcx, [rax + ACT.n]
    jae .user_next
    cmp [rax + ACT.keys + rcx * 8], rbx
    je .bound
    inc rcx
    jmp .key
.user_next:
    add rax, ACT_size
    jmp .user
.bound:
    mov rax, [rax + ACT.canon]
    LEAVE
.away:
    ; a default of an action the user moved, and of no action left in place
    xor r9d, r9d                    ; moved
    lea rax, [actions]
.def:
    cmp rax, r8
    jae .decide
    xor ecx, ecx
.d:
    cmp ecx, 3
    jae .def_next
    cmp [rax + ACT.defaults + rcx * 8], rbx
    jne .d_next
    cmp qword [rax + ACT.set], 0
    je .same
    mov r9d, 1
.d_next:
    inc ecx
    jmp .d
.def_next:
    add rax, ACT_size
    jmp .def
.decide:
    test r9d, r9d
    jz .same
    xor eax, eax
    LEAVE
.same:
    mov rax, rbx
    LEAVE
