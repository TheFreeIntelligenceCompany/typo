; Test program of the terminal interface: the core and the module without the command line
; of typo.  build/tui [flags..]        opens the interface as `typo` would
;           build/tui events COLS FILE  draws the transcript that agent events (one JSON
;                                       object per line, as --mode json writes) produce
;           build/tui width             prints the cells of each line of stdin
%include "inc/typo.inc"
%include "src/tui.inc"

section .bss
arena: resb ARENA_size
input: resb BUF_size

section .text

FUNC main_dispatch
    ENTER
    mov rbx, rdi                    ; argument STRs
    mov r12, rsi
    test rsi, rsi
    jz .run
    mov rdi, [rbx]
    mov rsi, [rbx + STR.len]
    LSTR rdx, rcx, "width"
    call str_eq
    test eax, eax
    jnz .width
    mov rdi, [rbx]
    mov rsi, [rbx + STR.len]
    LSTR rdx, rcx, "events"
    call str_eq
    test eax, eax
    jnz .events
.run:
    mov rdi, rbx
    mov rsi, r12
    call args_parse
    mov rdi, rax
    call tui_run
    LEAVE
.width:
    xor edi, edi
    lea rsi, [input]
    xor edx, edx
    call fd_read_all
    mov r13, [input + BUF.ptr]
    mov r14, r13
    add r14, [input + BUF.len]
.line:
    cmp r13, r14
    jae .ok
    mov rdi, r13
    mov rsi, r14
    sub rsi, r13
    mov dl, 10
    call str_find_byte
    cmp rax, -1
    jne .len
    mov rax, r14
    sub rax, r13
.len:
    mov r15, rax
    mov rdi, r13
    mov rsi, rax
    call tui_text_width
    mov rbx, rax
    lea r12, [input + BUF_size]     ; unused
    sub rsp, 32
    mov rdi, rsp
    mov rsi, rbx
    call u64_text
    mov rdi, rax
    mov rsi, rdx
    call out_line
    add rsp, 32
    lea r13, [r13 + r15 + 1]
    jmp .line
.ok:
    xor eax, eax
    LEAVE
.events:
    cmp r12, 3
    jb .usage
    mov rdi, [rbx + STR_size]
    mov rsi, [rbx + STR_size + STR.len]
    call str_to_u64
    mov [tui_cols], rax
    mov qword [tui_rows], 100000
    mov qword [tui_full], 0
    lea rdi, [arena]
    mov rsi, [rbx + 2 * STR_size]
    mov rdx, [rbx + 2 * STR_size + STR.len]
    xor ecx, ecx
    call file_read
    test rax, rax
    js .usage
    mov r13, rax
    lea r14, [rax + rdx]
.event:
    cmp r13, r14
    jae .draw
    mov rdi, r13
    mov rsi, r14
    sub rsi, r13
    mov dl, 10
    call str_find_byte
    cmp rax, -1
    jne .elen
    mov rax, r14
    sub rax, r13
.elen:
    mov r15, rax
    test rax, rax
    jz .next
    lea rdi, [arena]
    mov rsi, r13
    mov rdx, rax
    call json_parse
    test rax, rax
    js .next
    xor edi, edi
    mov rsi, rax
    call tui_on_event
.next:
    lea r13, [r13 + r15 + 1]
    jmp .event
.draw:
    call tui_render
    xor eax, eax
    LEAVE
.usage:
    mov eax, 2
    LEAVE
