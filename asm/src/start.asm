; Process entry: collect argv and envp, make the standard descriptors safe, check that the
; arguments are UTF-8 and hand them to main_dispatch (src/main.asm).
%include "inc/typo.inc"

section .text
global _start:function

; _start: entered by the kernel with argc, argv and envp on the stack. Never returns.
_start:
    xor ebp, ebp
    mov rax, [rsp]
    mov [g_argc], rax
    lea rcx, [rsp + 8]
    mov [g_argv], rcx
    lea rcx, [rcx + rax * 8 + 8]
    mov [g_envp], rcx
    and rsp, -16
    ; a missing stdin, stdout or stderr would give its number to the next file we open
    xor ebx, ebx
.fd:
    mov edi, ebx
    mov esi, 1                      ; F_GETFD
    SYSCALL SYS_fcntl
    cmp rax, -EBADF
    jne .fd_fine
    LSTR rdi, rsi, "/dev/null"
    mov edx, 2                      ; O_RDWR; the lowest free number is this one
    xor ecx, ecx
    call sys_open
    test rax, rax
    js .fd_fine
    mov edi, eax                    ; keep it open across exec, unlike our own files
    mov esi, 2                      ; F_SETFD
    xor edx, edx
    SYSCALL SYS_fcntl
.fd_fine:
    inc ebx
    cmp ebx, 3
    jb .fd
    ; a closed pipe is reported by write, not by a signal
    sub rsp, 32
    mov qword [rsp], 1              ; SIG_IGN
    mov qword [rsp + 8], 0
    mov qword [rsp + 16], 0
    mov qword [rsp + 24], 0
    mov edi, 13                     ; SIGPIPE
    mov rsi, rsp
    xor edx, edx
    mov r10d, 8
    SYSCALL SYS_rt_sigaction
    add rsp, 32
    ; argument vector as an array of STR, without the program name
    mov r12, [g_argc]
    test r12, r12
    jz .none
    dec r12
.none:
    mov rsi, r12
    shl rsi, 4
    lea rdi, [arena_perm]
    call arena_alloc
    mov r13, rax
    xor ebx, ebx
.argument:
    cmp rbx, r12
    jae .run
    mov rax, [g_argv]
    mov r14, [rax + rbx * 8 + 8]
    mov rdi, r14
    call str_len
    mov r15, rax
    mov rcx, rbx
    shl rcx, 4
    mov [r13 + rcx + STR.ptr], r14
    mov [r13 + rcx + STR.len], rax
    mov rdi, r14
    mov rsi, rax
    call utf8_check
    inc rbx
    cmp rax, r15
    je .argument
    ERRLN "Error: argument %u is not valid UTF-8", rbx
    mov edi, 1
    jmp sys_exit
.run:
    mov rdi, r13
    mov rsi, r12
    call main_dispatch
    mov edi, eax
    jmp sys_exit
