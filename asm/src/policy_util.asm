; Module "policy": text helpers. Scratch memory is the arena pol_tmp, which the callers of
; the module's entry points mark and release.
%include "src/policy.inc"

section .bss
pol_tmp:    resb ARENA_size

section .text

; pol_alloc: in rdi = bytes     out rax = zeroed memory in pol_tmp
FUNC pol_alloc
    mov rsi, rdi
    lea rdi, [pol_tmp]
    jmp arena_zalloc

; pol_dup: in rdi, rsi = text   out rax, rdx = NUL-terminated copy
FUNC pol_dup
    mov rdx, rsi
    mov rsi, rdi
    lea rdi, [pol_tmp]
    jmp arena_dup

; pol_cat3: in rdi, rsi; rdx, rcx; r8, r9     out rax, rdx = the three joined
FUNC pol_cat3
    ENTER 48
    mov [L(0)], rdi
    mov [L(8)], rsi
    mov [L(16)], rdx
    mov [L(24)], rcx
    mov [L(32)], r8
    mov [L(40)], r9
    lea rdi, [rsi + rcx]
    add rdi, r9
    mov r12, rdi
    inc rdi
    call pol_alloc
    mov r13, rax
    mov rbx, rax
    xor r14d, r14d
.part:
    mov rdi, rbx
    mov rsi, [L(r14 * 8)]
    mov rdx, [L(r14 * 8 + 8)]
    add rbx, rdx
    call mem_copy
    add r14, 2
    cmp r14, 6
    jb .part
    mov rax, r13
    mov rdx, r12
    LEAVE

; pol_has: in rdi, rsi = text; rdx, rcx = needle    out eax = 1 when found, ZF clear
FUNC pol_has
    sub rsp, 8
    call str_find
    add rsp, 8
    not rax
    shr rax, 63
    test eax, eax
    ret

; pol_oneof: in rdi, rsi = text; rdx, rcx = "a|b|c"     out eax = 1 when it is one of them
FUNC pol_oneof
    ENTER
    mov r12, rdi
    mov r13, rsi
    mov r14, rdx
    lea r15, [rdx + rcx]
.next:
    mov rbx, r14
.scan:
    cmp rbx, r15
    jae .have
    cmp byte [rbx], '|'
    je .have
    inc rbx
    jmp .scan
.have:
    mov rdi, r12
    mov rsi, r13
    mov rdx, r14
    mov rcx, rbx
    sub rcx, r14
    call str_eq
    test eax, eax
    jnz .out
    lea r14, [rbx + 1]
    cmp r14, r15
    jbe .next
.out:
    LEAVE

; pol_lower: ASCII lower-case copy.  in rdi, rsi = text     out rax, rdx
FUNC pol_lower
    call pol_dup
    xor ecx, ecx
.next:
    cmp rcx, rdx
    jae .out
    mov sil, [rax + rcx]
    lea edi, [rsi - 'A']
    cmp dil, 26
    jae .keep
    or byte [rax + rcx], 0x20
.keep:
    inc rcx
    jmp .next
.out:
    ret

; pol_push: add a row to a BUF of STR.  in rdi = BUF*, rsi, rdx = text
FUNC pol_push
    jmp buf_str

; pol_space: a White_Space character at the start of a text (what Rust splits words at).
; in  rdi, rsi = text       out eax = its length in bytes, 0 when it is none
FUNC pol_space
    xor eax, eax
    test rsi, rsi
    jz .out
    movzx ecx, byte [rdi]
    cmp ecx, ' '
    je .one
    lea edx, [rcx - 9]
    cmp edx, 4
    jbe .one
    cmp ecx, 0xc2
    jb .out
    cmp rsi, 2
    jb .out
    cmp ecx, 0xc2
    jne .three
    cmp byte [rdi + 1], 0x85
    je .two
    cmp byte [rdi + 1], 0xa0
    jne .out
.two:
    mov eax, 2
    ret
.one:
    mov eax, 1
.out:
    ret
.three:
    cmp rsi, 3
    jb .out
    movzx edx, byte [rdi + 1]
    shl edx, 8
    mov dl, [rdi + 2]
    cmp ecx, 0xe1                   ; U+1680
    jne .e2
    cmp edx, 0x9a80
    jne .out
    jmp .yes
.e2:
    cmp ecx, 0xe3                   ; U+3000
    jne .e2b
    cmp edx, 0x8080
    jne .out
    jmp .yes
.e2b:
    cmp ecx, 0xe2
    jne .out
    cmp edx, 0x819f                 ; U+205F
    je .yes
    cmp dh, 0x80                    ; U+2000..200A, 2028, 2029, 202F
    jne .out
    cmp dl, 0x8a
    jbe .yes
    cmp dl, 0xa8
    je .yes
    cmp dl, 0xa9
    je .yes
    cmp dl, 0xaf
    jne .out
.yes:
    mov eax, 3
    ret

; pol_word: the next word of a text split at white space.
; in  rdi, rsi = text       out rax, rdx = word (rdx 0 = none), rdi, rsi = what follows
FUNC pol_word
.skip:
    call pol_space
    test eax, eax
    jz .word
    add rdi, rax
    sub rsi, rax
    jmp .skip
.word:
    mov r8, rdi
.next:
    test rsi, rsi
    jz .end
    call pol_space
    test eax, eax
    jnz .end
    inc rdi
    dec rsi
    jmp .next
.end:
    mov rax, r8
    mov rdx, rdi
    sub rdx, r8
    ret

; pol_squeeze: the words of a text joined by single spaces.  in rdi, rsi  out rax, rdx
FUNC pol_squeeze
    ENTER
    mov r12, rdi
    mov r13, rsi
    lea rdi, [rsi + 1]
    call pol_alloc
    mov r14, rax
    mov rbx, rax
    mov rdi, r12
    mov rsi, r13
.next:
    call pol_word
    test rdx, rdx
    jz .done
    cmp rbx, r14
    je .first
    mov byte [rbx], ' '
    inc rbx
.first:
    mov r12, rdi
    mov r13, rsi
    mov rdi, rbx
    mov rsi, rax
    add rbx, rdx
    call mem_copy
    mov rdi, r12
    mov rsi, r13
    jmp .next
.done:
    mov rax, r14
    mov rdx, rbx
    sub rdx, r14
    LEAVE

; pol_tail: what follows the last byte that is one of two.  in rdi, rsi = text, dl = byte
; out rax, rdx = tail
FUNC pol_tail
    mov rax, rdi
    mov rcx, rsi
.next:
    test rcx, rcx
    jz .all
    cmp [rdi + rcx - 1], dl
    je .found
    dec rcx
    jmp .next
.found:
    lea rax, [rdi + rcx]
    mov rdx, rsi
    sub rdx, rcx
    ret
.all:
    mov rdx, rsi
    ret

; pol_trim_end: drop a byte from the end.  in rdi, rsi = text, dl = byte     out rax, rdx
FUNC pol_trim_end
.next:
    test rsi, rsi
    jz .out
    cmp [rdi + rsi - 1], dl
    jne .out
    dec rsi
    jmp .next
.out:
    mov rax, rdi
    mov rdx, rsi
    ret

; pol_contains_ci_row: is a text a row of a BUF of STR?  in rdi = BUF*, rsi, rdx = text
; out eax = 1
FUNC pol_contains_ci_row
    ENTER
    mov rbx, [rdi + BUF.ptr]
    mov r12, [rdi + BUF.len]
    add r12, rbx
    mov r13, rsi
    mov r14, rdx
.next:
    xor eax, eax
    cmp rbx, r12
    jae .out
    mov rdi, [rbx]
    mov rsi, [rbx + 8]
    mov rdx, r13
    mov rcx, r14
    call str_eq
    add rbx, STR_size
    test eax, eax
    jz .next
.out:
    LEAVE

; ---- a set of texts with one value each, in pol_tmp ----
; A set is {count, capacity, rows}; all zero is empty. A row is {ptr, len, value, hash}.
%define ROW 32

; hash: in rdi, rsi = text  out rax
PRIV hash
    mov rax, 0xcbf29ce484222325
    mov rcx, 0x100000001b3
    xor edx, edx
.next:
    cmp rdx, rsi
    jae .out
    xor al, [rdi + rdx]
    imul rax, rcx
    inc rdx
    jmp .next
.out:
    ret

; slot: in r12 = set, r13, r14 = text, r15 = hash   out rax = its row or the empty one
PRIV slot
    mov rbx, r15
.next:
    mov rax, [r12 + 8]
    dec rax
    and rbx, rax
    mov rax, rbx
    shl rax, 5
    add rax, [r12 + 16]
    cmp qword [rax], 0
    je .out
    cmp [rax + 24], r15
    jne .other
    push rax
    mov rdi, [rax]
    mov rsi, [rax + 8]
    mov rdx, r13
    mov rcx, r14
    call str_eq
    test eax, eax
    pop rax
    jnz .out
.other:
    inc rbx
    jmp .next
.out:
    ret

; pol_set_find: in rdi = set, rsi, rdx = text   out rax = address of its value, or 0
FUNC pol_set_find
    ENTER
    mov r12, rdi
    mov r13, rsi
    mov r14, rdx
    xor eax, eax
    cmp qword [r12], 0
    je .out
    mov rdi, rsi
    mov rsi, rdx
    call hash
    mov r15, rax
    call slot
    mov rcx, rax
    xor eax, eax
    cmp qword [rcx], 0
    je .out
    lea rax, [rcx + 16]
.out:
    LEAVE

; pol_set_put: add a text (kept, not copied) with a value.  in rdi = set, rsi, rdx = text,
; rcx = value       out eax = 1 when it was new
FUNC pol_set_put
    ENTER 32
    mov r12, rdi
    mov [L(0)], rsi
    mov [L(8)], rdx
    mov [L(16)], rcx
    mov rax, [r12]
    lea rax, [rax * 2 + 2]
    cmp rax, [r12 + 8]
    jbe .room
    ; grow and place every row again
    mov rbx, [r12 + 8]
    mov r15, [r12 + 16]
    mov rdi, rbx
    add rdi, rdi
    mov eax, 64
    cmp rdi, rax
    cmovb rdi, rax
    mov [r12 + 8], rdi
    shl rdi, 5
    call pol_alloc
    mov [r12 + 16], rax
.move:
    test rbx, rbx
    jz .room
    dec rbx
    cmp qword [r15], 0
    je .moved
    push rbx
    push r15
    mov r13, [r15]
    mov r14, [r15 + 8]
    mov r15, [r15 + 24]
    call slot
    pop r15
    pop rbx
    mov rdi, rax
    mov rsi, r15
    mov edx, ROW
    call mem_copy
.moved:
    add r15, ROW
    jmp .move
.room:
    mov r13, [L(0)]
    mov r14, [L(8)]
    mov rdi, r13
    mov rsi, r14
    call hash
    mov r15, rax
    call slot
    xor ecx, ecx
    cmp qword [rax], 0
    jne .out
    mov [rax], r13
    mov [rax + 8], r14
    mov rdx, [L(16)]
    mov [rax + 16], rdx
    mov [rax + 24], r15
    inc qword [r12]
    mov ecx, 1
.out:
    mov eax, ecx
    LEAVE
