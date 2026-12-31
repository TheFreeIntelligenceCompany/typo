; Shared code that the macros in inc/macros.inc call instead of expanding it: prologues and
; the epilogue of functions, and the ends of formatting and of the JSON shorthands.
%include "inc/typo.inc"
HOT
section .text

; enter_N: the prologue of a function with N bytes below its saved registers (ENTER).
; Clobbers r11 only. The return address is popped and pushed again, so that `ret` goes where
; the processor expects it.
%assign n 8
%rep ENTER_MAX / 16 + 1
global enter_ %+ n
enter_ %+ n:
    pop r11
    push rbp
    mov rbp, rsp
    sub rsp, n + 40
    jmp enter_rest
    %assign n n + 16
%endrep

align 16
enter_rest:
    mov [rbp - 8], rbx
    mov [rbp - 16], r12
    mov [rbp - 24], r13
    mov [rbp - 32], r14
    mov [rbp - 40], r15
    push r11
    ret

; leave_all: the epilogue (LEAVE)
FUNC leave_all
    lea rsp, [rbp - 40]
    pop r15
    pop r14
    pop r13
    pop r12
    pop rbx
    pop rbp
    ret

; The entries behind BFMT, ERRF and ERRLN: NAME_N has N arguments on the stack, which it
; removes; NAME_n has r11 of them. The rest as for buf_fmt, err_fmt and err_print.
%macro WITHARGS 2                   ; function, register that takes the address of the arguments
%assign n 0
%rep ARGS_MAX + 1
global %1_ %+ n
%1_ %+ n:
    lea %2, [rsp + 8]
    %if n & 1
    call %1
    %else
    push rax                        ; keeps the stack aligned
    call %1
    pop rcx
    %endif
    ret n * 8
    %assign n n + 1
%endrep
global %1_n
%1_n:
    lea %2, [rsp + 8]
    push rbp
    mov rbp, rsp
    push r11
    push r11
    and rsp, -16
    call %1
    mov r11, [rbp - 8]
    mov rcx, [rbp + 8]
    lea rsp, [rbp + r11 * 8 + 16]
    mov rbp, [rbp]
    jmp rcx
%endmacro
WITHARGS buf_fmt, rdx
WITHARGS err_fmt, rsi
WITHARGS err_print, rsi

; The entries behind the JSON shorthands and STREQ: as the function without _k, but the length
; of the key is the byte before it (KEYSTR).
%macro KEYED 3                      ; function, register of the key, of its length

%1_k:
    movzx %3, byte [%2 - 1]
    jmp %1
%endmacro
KEYED json_get, rsi, edx
KEYED json_get_str, rsi, edx
KEYED json_is, rsi, edx
KEYED json_set, rdx, ecx
KEYED json_set_str, rdx, ecx
KEYED json_set_i64, rdx, ecx
KEYED json_set_bool, rdx, ecx

; out eax as for str_eq, and the flags of `test eax, eax`
FUNC str_eq_k
    movzx ecx, byte [rdx - 1]
    call str_eq
    test eax, eax
    ret
