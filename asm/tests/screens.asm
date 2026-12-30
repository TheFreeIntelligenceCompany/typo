; Test program of module "screens": the core and the modules without the command line of
; typo.  build/screens COLS   draws the Markdown of stdin, as the terminal interface does
%include "inc/typo.inc"

section .bss
input:  resb BUF_size
drawn:  resb BUF_size

section .text

FUNC main_dispatch
    ENTER
    mov rbx, rdi                    ; argument STRs
    mov rdi, [rbx]
    mov rsi, [rbx + STR.len]
    call str_to_u64
    mov r12, rax
    xor edi, edi
    lea rsi, [input]
    mov edx, 1 << 24
    call fd_read_all
    lea rdi, [drawn]
    mov rsi, [input + BUF.ptr]
    mov rdx, [input + BUF.len]
    mov rcx, r12
    call scr_markdown
    mov edi, 1
    mov rsi, [drawn + BUF.ptr]
    mov rdx, [drawn + BUF.len]
    call sys_write_all
    xor eax, eax
    LEAVE
