; Macros shared by every file. Include inc/typo.inc, not this file.
%ifndef MACROS_INC
%define MACROS_INC

bits 64
default rel

; ---------------------------------------------------------------------------
; Short encodings
;
; `mov` and `lea` are macros that pick the shortest encoding of the same operation. They
; change no flag and no other register, but they may write below rsp: keep nothing there.
;
;   mov rdi, rbx              push rbx / pop rdi         2 bytes for 3
;   mov ecx, 5                push 5 / pop rcx           3 bytes for 5 (numbers -128 .. 127)
;   mov qword [rbp - 8], 0    push 0 / pop qword [...]   5 bytes for 8
;   lea rdi, [name]           mov edi, name              5 bytes for 7: the program is linked
;                                                        at a fixed address below 2 GiB
;
; They cost a few cycles, so a file or a part of a file whose loops matter writes HOT, and
; COLD at the end of the part. Between them `mov` and `lea` are encoded as written,
; functions start on 16 bytes, and ENTER and LEAVE are expanded in place.
; For other operands: ADR reg, name + offset  loads an address; LOADN reg, constant  loads a
; constant that has a name.
; ---------------------------------------------------------------------------
%define __hot 0
%macro HOT 0
    %define __hot 1
%endmacro
%macro COLD 0
    %define __hot 0
%endmacro

; __r_X: 64-bit form of register X. __d_X: 32-bit form. __s_X: defined when X needs no prefix.
%macro __REGS 1-*
    %rep %0 / 3
        %define __r_%1 %1
        %define __r_%2 %1
        %define __d_%1 %2
        %define __d_%2 %2
        %define __q_%1
        %if %3
            %define __s_%1
        %endif
        %rotate 3
    %endrep
%endmacro
__REGS rax, eax, 1, rbx, ebx, 1, rcx, ecx, 1, rdx, edx, 1, rsi, esi, 1, rdi, edi, 1, rbp, ebp, 1, rsp, esp, 1
__REGS r8, r8d, 0, r9, r9d, 0, r10, r10d, 0, r11, r11d, 0, r12, r12d, 0, r13, r13d, 0, r14, r14d, 0, r15, r15d, 0

%macro mov 2
    %assign __done 0
    %if __hot == 0
        %ifnum %2
            %if %2 >= -128 && %2 <= 127
                %iftoken %1
                    %ifdef __q_%1
                        push %2
                        pop %1
                        %assign __done 1
                    %elifdef __r_%1
                        %if %2 >= 0
                            push %2
                            pop __r_%1
                            %assign __done 1
                        %endif
                    %endif
                %else
                    %defstr __to %1
                    %substr __to __to 1, 5
                    %ifidn __to, "qword"
                        push %2
                        pop %1
                        %assign __done 1
                    %endif
                %endif
            %endif
        %else
            %iftoken %1
                %iftoken %2
                    %ifdef __s_%1
                        %ifdef __s_%2
                            push %2
                            pop %1
                            %assign __done 1
                        %endif
                    %endif
                %endif
            %endif
        %endif
    %endif
    %if __done == 0
        mov %1, %2
    %endif
%endmacro

%macro lea 2
    %assign __done 0
    %if __hot == 0
        %ifdef __q_%1
            %defstr __from %2
            %substr __from __from 2, -2
            %deftok __from __from
            %iftoken __from
                %ifid __from
                    __LEANAME %1, __from
                %endif
            %endif
        %endif
    %endif
    %if __done == 0
        lea %1, %2
    %endif
%endmacro
%macro __LEANAME 2
    %ifndef __q_%2
        ADR %1, %2
        %assign __done 1
    %endif
%endmacro
%macro ADR 2
    mov __d_%1, dword %2
%endmacro
%macro LOADN 2
    push %2
    pop __r_%1
%endmacro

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
    %if __hot
    align 16
    %endif
%1:
%endmacro

%macro PRIV 1
    %if __hot
    align 16
    %endif
%1:
%endmacro

;
; Outside HOT they are calls of the shared code in src/dense.asm: ENTER clobbers r11.
%macro ENTER 0-1 0
    %assign __frame (((%1) + 15) / 16) * 16 + 8
    %if __hot == 0 && __frame <= ENTER_MAX
        %xdefine __stub enter_ %+ __frame
        extern __stub
        call __stub
    %else
    push rbp
    mov rbp, rsp
    push rbx
    push r12
    push r13
    push r14
    push r15
    sub rsp, __frame
    %endif
    %assign __frame __frame + 40
%endmacro
%define L(off) rbp - __frame + (off)
ENTER_MAX equ 200

; Each LEAVE jumps to the one before it when that is near, at most seven times in a row.
%assign __leaves 0
%macro LEAVE 0
    %if __hot
    lea rsp, [rbp - 40]
    pop r15
    pop r14
    pop r13
    pop r12
    pop rbx
    pop rbp
    ret
    %else
        %if __leaves % 8
%%here:     jmp __lastleave
        %else
%%here:     jmp leave_all
        %endif
        %assign __leaves __leaves + 1
        %xdefine __lastleave %%here
    %endif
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
; Equal texts are kept once: .rodata.str is a section of strings that the linker merges. It
; may only be addressed by absolute relocations (`mov esi, text`), never relative to rip, and
; a text with a NUL inside, or one that is not made of literals, goes to .rodata instead.
; A text of 1 to 255 bytes has its length in front, which the shorthands below use.
; ---------------------------------------------------------------------------
section .rodata.str progbits alloc noexec nowrite merge strings
section .text
%macro __TEXT 2+                ; label, `db` operands: the text without its NUL
    %assign __plain 1
    __LITERALS %2
    %if __plain
        [section .rodata.str]
        %if __bytes > 0 && __bytes < 256
            db __bytes
        %endif
    %else
        [section .rodata]
    %endif
%1: db %2
%endmacro
%macro __LITERALS 1-*           ; sets __plain, and __bytes to the length
    %assign __bytes 0
    %rep %0
        %ifstr %1
            %strlen __one %1
            %assign __bytes __bytes + __one
        %elifnum %1
            %if %1 == 0
                %assign __plain 0
            %endif
            %assign __bytes __bytes + 1
        %else
            %assign __plain 0
        %endif
        %rotate 1
    %endrep
%endmacro

%macro LSTR 3+
    __TEXT %%s, %3
%%e: db 0
    __SECT__
    ADR %1, %%s
    %if __plain && __bytes < 128
        mov %2, __bytes
    %else
        mov %2, %%e - %%s
    %endif
%endmacro

%macro ZSTR 2+
    __TEXT %%s, %2
    db 0
    __SECT__
    ADR %1, %%s
%endmacro

; KEYSTR reg, "text": reg = pointer to a text whose length is the byte before it
%macro KEYSTR 2+
    __TEXT %%s, %2
    db 0
    %if __plain == 0 || __bytes == 0 || __bytes > 255
        %error KEYSTR needs a literal text of 1 to 255 bytes
    %endif
    __SECT__
    ADR %1, %%s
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
ARGS_MAX equ 6
%macro __PUSHARGS 0-*
    %rep %0
        %rotate -1
        push %1
    %endrep
%endmacro

; The callee takes the arguments off the stack: src/dense.asm has one entry per count.
%macro BFMT 2-3+
    %assign __n 0
    %if %0 > 2
        __COUNT %3
        __PUSHARGS %3
    %endif
    mov rdi, %1
    ZSTR rsi, %2
    __CALLN buf_fmt_
%endmacro
%macro __COUNT 1-*
    %assign __n %0
%endmacro
%macro __CALLN 1
    %if __n <= ARGS_MAX
        %xdefine __stub %1 %+ __n
    %else
        mov r11d, __n
        %xdefine __stub %1 %+ n
    %endif
    extern __stub
    call __stub
%endmacro

%macro ERRF 1-2+
    %assign __n 0
    %if %0 > 1
        __COUNT %2
        __PUSHARGS %2
    %endif
    ZSTR rdi, %1
    __CALLN err_fmt_
%endmacro

%macro ERRLN 1-2+
    %assign __n 0
    %if %0 > 1
        __COUNT %2
        __PUSHARGS %2
    %endif
    ZSTR rdi, %1, 10
    __CALLN err_print_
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
    KEYSTR rsi, %2
    call json_get_k
%endmacro
%macro JSTR 2+
    mov rdi, %1
    KEYSTR rsi, %2
    call json_get_str_k
%endmacro
%macro JSETN 4
    mov r8, %4
    mov rdi, %1
    mov rsi, %2
    KEYSTR rdx, %3
    call json_set_k
%endmacro
%macro JSETS 5
    mov r8, %4
    mov r9, %5
    mov rdi, %1
    mov rsi, %2
    KEYSTR rdx, %3
    call json_set_str_k
%endmacro
%macro JSETI 4
    mov r8, %4
    mov rdi, %1
    mov rsi, %2
    KEYSTR rdx, %3
    call json_set_i64_k
%endmacro
%macro JSETB 4
    mov r8, %4
    mov rdi, %1
    mov rsi, %2
    KEYSTR rdx, %3
    call json_set_bool_k
%endmacro
%macro JIS 2+
    mov rdi, %1
    KEYSTR rsi, %2
    call json_is_k
%endmacro

; STREQ ptr, len, "text"      eax = 1 when equal, with ZF clear
%macro STREQ 3+
    mov rsi, %2
    mov rdi, %1
    KEYSTR rdx, %3
    call str_eq_k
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
