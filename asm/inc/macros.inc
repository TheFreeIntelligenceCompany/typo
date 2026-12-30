; Macros shared by every file. Include inc/typo.inc, not this file.
%ifndef MACROS_INC
%define MACROS_INC

bits 64
default rel

; ---------------------------------------------------------------------------
; Functions
;
;   API name, ...           declare functions or data that other files use; in a header
;   FUNC name               start a global function; also when API declared it
;   PRIV name               start a private function
;
;   FUNC my_thing
;       ENTER 64            ; 64 bytes of locals
;       mov [L(0)], rdi     ; locals are L(0) .. L(63), addressed from rbp
;       ...
;       LEAVE               ; restores rbx r12-r15 rbp and returns
;
; NASM refuses `global x` after `extern x`; a name declared with API is global in the file
; that defines it without a `global` line, so data declared with API needs none.
;
; ENTER saves rbx, rbp and r12-r15 and keeps rsp 16-byte aligned, so the body can
; `call` at once. LEAVE works from any stack depth and may be used more than once.
; ---------------------------------------------------------------------------
%macro API 1-*
    %rep %0
        extern %1
        %define __api_%1
        %rotate 1
    %endrep
%endmacro

%macro FUNC 1
    %ifndef __api_%1
    global %1:function
    %endif
    align 16
%1:
%endmacro

%macro PRIV 1
    align 16
%1:
%endmacro

%macro ENTER 0-1 0
    push rbp
    mov rbp, rsp
    push rbx
    push r12
    push r13
    push r14
    push r15
    %assign __frame (((%1) + 15) / 16) * 16 + 8
    sub rsp, __frame
    %assign __frame __frame + 40
%endmacro
%define L(off) rbp - __frame + (off)

%macro LEAVE 0
    lea rsp, [rbp - 40]
    pop r15
    pop r14
    pop r13
    pop r12
    pop rbx
    pop rbp
    ret
%endmacro

; ---------------------------------------------------------------------------
; These macros switch sections and back, so do not %define a local name `.text`.
;
; Text constants (in .rodata, NUL-terminated, the length excludes the NUL)
;
;   LSTR rdi, rsi, "text"        rdi = pointer, rsi = length
;   LSTR rdi, rsi, "a", 10       any `db` operands
;   ZSTR rdi, "text"             pointer only
;   STRDEF name, "text"          defines `name` and the constant `name_len`
; ---------------------------------------------------------------------------
%macro LSTR 3+
    [section .rodata]
%%s: db %3
%%e: db 0
    __SECT__
    lea %1, [%%s]
    mov %2, %%e - %%s
%endmacro

%macro ZSTR 2+
    [section .rodata]
%%s: db %2, 0
    __SECT__
    lea %1, [%%s]
%endmacro

%macro STRDEF 2+
    [section .rodata]
%1: db %2
%1 %+ _len equ $ - %1
    db 0
    __SECT__
%endmacro

; EMBED name, "path": data that `make size` counts as embedded data, not code.
; Defines `name` and `name_len`. The path is relative to asm/.
%macro EMBED 2
    [section .embed progbits alloc noexec nowrite align=16]
%1: incbin %2
%1 %+ _len equ $ - %1
    db 0
    __SECT__
%endmacro

; ---------------------------------------------------------------------------
; Formatting: BFMT buf, "format", args...
;
; Appends to a growable buffer (see buf_fmt in src/mem.asm for the directives). `buf`
; is a register that holds the BUF*. Each argument is a register, a 32-bit immediate or
; `qword [L(n)]`; %s and %j take two arguments, pointer then length. Arguments must not be
; addressed from rsp. Clobbers what any call
; clobbers.
;
; ERRF "format", args...    replaces the text of g_err and sets rax = -E_MSG
; ERRLN "format", args...   writes one line to stderr
; ---------------------------------------------------------------------------
%macro BFMT 2-*
    %assign __n %0 - 2
    %if __n & 1
        sub rsp, 8
    %endif
    %rep __n
        %rotate -1
        push %1
    %endrep
    ; rotated right by n: the buffer and the format are now arguments n+1 and n+2,
    ; so rotate back.
    %rotate __n
    mov rdi, %1
    [section .rodata]
%%f: db %2, 0
    __SECT__
    lea rsi, [%%f]
    mov rdx, rsp
    call buf_fmt
    add rsp, ((__n + 1) / 2) * 16
%endmacro

%macro ERRF 1-*
    %assign __n %0 - 1
    %if __n & 1
        sub rsp, 8
    %endif
    %rep __n
        %rotate -1
        push %1
    %endrep
    %rotate __n
    [section .rodata]
%%f: db %1, 0
    __SECT__
    lea rdi, [%%f]
    mov rsi, rsp
    call err_fmt
    add rsp, ((__n + 1) / 2) * 16
%endmacro

%macro ERRLN 1-*
    %assign __n %0 - 1
    %if __n & 1
        sub rsp, 8
    %endif
    %rep __n
        %rotate -1
        push %1
    %endrep
    %rotate __n
    [section .rodata]
%%f: db %1, 10, 0
    __SECT__
    lea rdi, [%%f]
    mov rsi, rsp
    call err_print
    add rsp, ((__n + 1) / 2) * 16
%endmacro

; ---------------------------------------------------------------------------
; JSON shorthands. Every one is a plain call: it clobbers the caller-saved registers.
;
;   JGET node, "key"          rax = member node or 0 (node may be 0)
;   JSTR node, "key"          rax, rdx = text and length, or 0, 0 when absent or not text
;   JSETN arena, obj, "key", node            put a node
;   JSETS arena, obj, "key", ptr, len        put text (not copied)
;   JSETI arena, obj, "key", integer
;   JSETB arena, obj, "key", 0|1
;   JIS node, "text"          eax = 1 when node is a string equal to the text
; Operands must be registers other than rdi, rsi, rdx, rcx, r8, r9, immediates or
; `[L(n)]` memory; JSETN's node may also be rax.
; ---------------------------------------------------------------------------
%macro JGET 2+
    mov rdi, %1
    LSTR rsi, rdx, %2
    call json_get
%endmacro
%macro JSTR 2+
    mov rdi, %1
    LSTR rsi, rdx, %2
    call json_get_str
%endmacro
%macro JSETN 4
    mov r8, %4
    mov rdi, %1
    mov rsi, %2
    LSTR rdx, rcx, %3
    call json_set
%endmacro
%macro JSETS 5
    mov r8, %4
    mov r9, %5
    mov rdi, %1
    mov rsi, %2
    LSTR rdx, rcx, %3
    call json_set_str
%endmacro
%macro JSETI 4
    mov r8, %4
    mov rdi, %1
    mov rsi, %2
    LSTR rdx, rcx, %3
    call json_set_i64
%endmacro
%macro JSETB 4
    mov r8, %4
    mov rdi, %1
    mov rsi, %2
    LSTR rdx, rcx, %3
    call json_set_bool
%endmacro
%macro JIS 2+
    mov rdi, %1
    LSTR rsi, rdx, %2
    call json_is
%endmacro

; STREQ ptr, len, "text"      eax = 1 when equal, with ZF clear
%macro STREQ 3+
    mov rsi, %2
    mov rdi, %1
    LSTR rdx, rcx, %3
    call str_eq
    test eax, eax
%endmacro

; ---------------------------------------------------------------------------
; System calls: SYSCALL number. Result in rax, clobbers rcx and r11 only.
; EINTR is not retried here; use the sys_* functions.
; ---------------------------------------------------------------------------
%macro SYSCALL 1
    mov eax, %1
    syscall
%endmacro

; Jump when rax holds a negative error (-4095..-1 or a code from errors.inc).
%macro JERR 1
    test rax, rax
    js %1
%endmacro

%endif
