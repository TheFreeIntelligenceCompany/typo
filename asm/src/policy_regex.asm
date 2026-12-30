; Module "policy": the matchers of hooks, anchored case-insensitive regular expressions
; (hooks.rs `anchored`), as a Thompson NFA: groups, alternation, classes, * + ? {m,n}.
; A matcher is compiled each time it is used; names are short and matchers are few.
%include "src/policy.inc"

API pol_regex

RX_MAX    equ 1024              ; instructions
RXS_MAX   equ 256               ; character sets
RX_DEPTH  equ 100

OP_SET    equ 0                 ; one byte of set .x
OP_SPLIT  equ 1                 ; go on at pc + .x and at pc + .y
OP_JMP    equ 2                 ; go on at pc + .x
OP_MATCH  equ 3

struc RXI
    .op  resd 1
    .x   resd 1
    .y   resd 1
    .pad resd 1
endstruc

section .bss
alignb 16
code:    resb RX_MAX * RXI_size
sets:    resb RXS_MAX * 32
ncode:   resq 1
nsets:   resq 1
pos:     resq 1
pend:    resq 1
depth:   resq 1
bad:     resq 1
list_a:  resd RX_MAX
list_b:  resd RX_MAX
seen:    resb RX_MAX

section .text

; insert: a blank instruction at index rdi; what follows moves up. Jumps are relative and a
; fragment is complete when something is put before it, so they stay right.
PRIV insert
    mov rax, [ncode]
    cmp rax, RX_MAX - 1
    jae .full
    inc qword [ncode]
    mov rcx, rax
    sub rcx, rdi
    shl rcx, 4
    jz .blank
    push rdi
    lea rsi, [code]
    mov rax, rdi
    shl rax, 4
    add rsi, rax
    lea rdi, [rsi + RXI_size]
    mov rdx, rcx
    call mem_move
    pop rdi
.blank:
    shl rdi, 4
    lea rax, [code]
    add rax, rdi
    mov qword [rax], 0
    mov qword [rax + 8], 0
    ret
.full:
    mov qword [bad], 1
    lea rax, [code]
    ret

; emit: append an instruction.  in edi = op, esi = x, edx = y
PRIV emit
    push rdi
    push rsi
    push rdx
    mov rdi, [ncode]
    call insert
    pop rdx
    pop rsi
    pop rdi
    mov [rax + RXI.op], edi
    mov [rax + RXI.x], esi
    mov [rax + RXI.y], edx
    ret

; new_set: a cleared set and the instruction that reads it.  out rax = the set
PRIV new_set
    mov rax, [nsets]
    cmp rax, RXS_MAX
    jae .full
    inc qword [nsets]
    push rax
    xor edi, edi                    ; OP_SET
    mov esi, eax
    xor edx, edx
    call emit
    pop rax
    shl rax, 5
    lea rcx, [sets]
    add rax, rcx
    xor ecx, ecx
    mov [rax], rcx
    mov [rax + 8], rcx
    mov [rax + 16], rcx
    mov [rax + 24], rcx
    ret
.full:
    mov qword [bad], 1
    lea rax, [sets]
    ret

; add_byte: put a byte, and its other case, into a set.  in rdi = set, esi = byte
PRIV add_byte
    movzx eax, sil
    bts [rdi], rax
    mov ecx, eax
    or ecx, 0x20
    sub ecx, 'a'
    cmp ecx, 26
    jae .out
    xor eax, 0x20
    bts [rdi], rax
.out:
    ret

; add_range: in rdi = set, esi = first, edx = last
PRIV add_range
    push rbx
    mov ebx, edx
.next:
    cmp esi, ebx
    ja .out
    push rsi
    call add_byte
    pop rsi
    inc esi
    jmp .next
.out:
    pop rbx
    ret

PRIV invert
    not qword [rdi]
    not qword [rdi + 8]
    not qword [rdi + 16]
    not qword [rdi + 24]
    ret

; escape: what `\x` means, into the set rbx.  in eax = x      out nothing; [bad] when unknown
PRIV escape
    push r12
    mov r12d, eax
    or eax, 0x20
    cmp eax, 'd'
    je .digits
    cmp eax, 'w'
    je .word
    cmp eax, 's'
    je .space
    mov eax, r12d
    mov esi, 10
    cmp al, 'n'
    je .one
    mov esi, 9
    cmp al, 't'
    je .one
    mov esi, 13
    cmp al, 'r'
    je .one
    ; punctuation stands for itself; other letters and digits are not understood
    mov ecx, eax
    or ecx, 0x20
    sub ecx, 'a'
    cmp ecx, 26
    jb .bad
    mov ecx, eax
    sub ecx, '0'
    cmp ecx, 10
    jb .bad
    mov esi, eax
.one:
    mov rdi, rbx
    call add_byte
    jmp .out
.digits:
    mov rdi, rbx
    mov esi, '0'
    mov edx, '9'
    call add_range
    jmp .case
.word:
    mov rdi, rbx
    mov esi, '0'
    mov edx, '9'
    call add_range
    mov rdi, rbx
    mov esi, 'a'
    mov edx, 'z'
    call add_range
    mov rdi, rbx
    mov esi, '_'
    call add_byte
    jmp .case
.space:
    mov rdi, rbx
    mov esi, 9
    mov edx, 13
    call add_range
    mov rdi, rbx
    mov esi, ' '
    call add_byte
.case:
    test r12d, 0x20                 ; a capital letter means everything else
    jnz .out
    mov rdi, rbx
    call invert
    jmp .out
.bad:
    mov qword [bad], 1
.out:
    pop r12
    ret

; take: the next byte of the pattern.  out eax, CF set at the end
PRIV take
    mov rcx, [pos]
    cmp rcx, [pend]
    jae .end
    movzx eax, byte [rcx]
    inc qword [pos]
    clc
    ret
.end:
    xor eax, eax
    stc
    ret

; peek: out eax = the next byte, or -1
PRIV peek
    mov eax, -1
    mov rcx, [pos]
    cmp rcx, [pend]
    jae .out
    movzx eax, byte [rcx]
.out:
    ret

; class: after `[`
PRIV class
    ENTER 16
    call new_set
    mov rbx, rax
    xor r12d, r12d                  ; negated
    mov r13d, 1                     ; first
    call peek
    cmp eax, '^'
    jne .item
    inc qword [pos]
    mov r12d, 1
.item:
    call take
    jc .bad
    cmp al, ']'
    jne .member
    test r13d, r13d
    jz .done
.member:
    xor r13d, r13d
    cmp al, '['
    je .bad                         ; nested and POSIX classes are not understood
    cmp al, '\'
    jne .plain
    call take
    jc .bad
    call escape
    jmp .item
.plain:
    mov r14d, eax
    call peek
    cmp eax, '-'
    jne .single
    mov rcx, [pos]
    inc rcx
    cmp rcx, [pend]
    jae .single
    cmp byte [rcx], ']'
    je .single
    inc qword [pos]
    call take
    cmp al, '\'
    jne .last
    call take
    jc .bad
.last:
    cmp eax, r14d
    jb .bad
    mov rdi, rbx
    mov esi, r14d
    mov edx, eax
    call add_range
    jmp .item
.single:
    mov rdi, rbx
    mov esi, r14d
    call add_byte
    jmp .item
.done:
    test r12d, r12d
    jz .out
    mov rdi, rbx
    call invert
.out:
    LEAVE
.bad:
    mov qword [bad], 1
    LEAVE

; number: digits at [pos].  out rax = value, or -1 when there are none
PRIV number
    xor eax, eax
    xor r8d, r8d
.next:
    mov rcx, [pos]
    cmp rcx, [pend]
    jae .out
    movzx edx, byte [rcx]
    sub edx, '0'
    cmp edx, 10
    jae .out
    imul rax, rax, 10
    add rax, rdx
    cmp rax, 1000
    ja .big
    inc qword [pos]
    inc r8d
    jmp .next
.big:
    mov qword [bad], 1
.out:
    test r8d, r8d
    jnz .ret
    mov rax, -1
.ret:
    ret

; copy_fragment: append instructions [rdi, rdi+rsi) once more
PRIV copy_fragment
    ENTER
    mov r12, rdi
    mov r13, rsi
.next:
    test r13, r13
    jz .out
    cmp qword [bad], 0
    jne .out
    mov rax, r12
    shl rax, 4
    lea rcx, [code]
    add rax, rcx
    mov edi, [rax + RXI.op]
    mov esi, [rax + RXI.x]
    mov edx, [rax + RXI.y]
    call emit
    inc r12
    dec r13
    jmp .next
.out:
    LEAVE

; optional: put a split before the fragment [rdi, end) that may skip it
PRIV optional
    push rbx
    mov rbx, [ncode]
    sub rbx, rdi                    ; its length
    call insert
    mov dword [rax + RXI.op], OP_SPLIT
    mov dword [rax + RXI.x], 1
    inc ebx
    mov [rax + RXI.y], ebx
    pop rbx
    ret

; star: the fragment [rdi, end) any number of times
PRIV star
    push rbx
    mov rbx, rdi
    call optional
    ; jump back to the split; the split now also skips the jump
    mov rax, rbx
    shl rax, 4
    lea rcx, [code]
    inc dword [rcx + rax + RXI.y]
    mov rsi, rbx
    sub rsi, [ncode]
    mov edi, OP_JMP
    xor edx, edx
    call emit
    pop rbx
    ret

; quantify: the fragment from rdi on, followed by its quantifiers
PRIV quantify
    ENTER 16
    mov rbx, rdi
.again:
    call peek
    cmp eax, '*'
    je .star
    cmp eax, '+'
    je .plus
    cmp eax, '?'
    je .maybe
    cmp eax, '{'
    je .count
    LEAVE
.star:
    inc qword [pos]
    mov rdi, rbx
    call star
    jmp .lazy
.plus:
    inc qword [pos]
    mov rsi, rbx
    sub rsi, [ncode]
    mov edi, OP_SPLIT
    mov edx, 1
    call emit
    jmp .lazy
.maybe:
    inc qword [pos]
    mov rdi, rbx
    call optional
    jmp .lazy
.count:
    inc qword [pos]
    call number
    mov r12, rax                    ; least
    mov r13, rax                    ; most, -1 none
    test rax, rax
    js .bad
    call peek
    cmp eax, ','
    jne .close
    inc qword [pos]
    call number
    mov r13, rax
.close:
    call take
    cmp al, '}'
    jne .bad
    cmp r13, -1
    je .counted
    cmp r13, r12
    jb .bad
.counted:
    mov r14, [ncode]
    sub r14, rbx                    ; length of one copy
    ; the fragment is moved out of the way by emitting after it, then the original dropped
    mov r15, [ncode]                ; where the result starts
    xor ecx, ecx
    mov [L(0)], rcx
.least:
    mov rcx, [L(0)]
    cmp rcx, r12
    jae .rest
    mov rdi, rbx
    mov rsi, r14
    call copy_fragment
    inc qword [L(0)]
    jmp .least
.rest:
    cmp r13, -1
    jne .upto
    mov r12, [ncode]
    mov rdi, rbx
    mov rsi, r14
    call copy_fragment
    mov rdi, r12
    call star
    jmp .drop
.upto:
    mov rcx, [L(0)]
    cmp rcx, r13
    jae .drop
    mov r12, [ncode]
    mov rdi, rbx
    mov rsi, r14
    call copy_fragment
    mov rdi, r12
    call optional
    inc qword [L(0)]
    jmp .upto
.drop:
    cmp qword [bad], 0
    jne .out
    mov rdx, [ncode]
    sub rdx, r15
    shl rdx, 4
    lea rdi, [code]
    mov rax, rbx
    shl rax, 4
    add rdi, rax
    lea rsi, [code]
    mov rax, r15
    shl rax, 4
    add rsi, rax
    call mem_move
    sub [ncode], r14
.lazy:
    call peek
    cmp eax, '?'                    ; lazy or not, the whole name has to match
    jne .again
    inc qword [pos]
    jmp .again
.bad:
    mov qword [bad], 1
.out:
    LEAVE

; concat: atoms up to `|`, `)` or the end
PRIV concat
    ENTER 16
.next:
    cmp qword [bad], 0
    jne .out
    call peek
    cmp eax, -1
    je .out
    cmp eax, '|'
    je .out
    cmp eax, ')'
    je .out
    inc qword [pos]
    mov rbx, [ncode]
    mov [L(0)], rbx                 ; where the atom starts
    cmp al, '('
    je .group
    cmp al, '['
    je .class
    cmp al, '.'
    je .any
    cmp al, '^'
    je .next                        ; the match is anchored already
    cmp al, '$'
    je .next
    cmp al, '*'
    je .bad
    cmp al, '+'
    je .bad
    cmp al, '?'
    je .bad
    cmp al, '{'
    je .bad
    mov r12d, eax
    call new_set
    mov rbx, rax
    cmp r12b, '\'
    je .escape
    mov rdi, rax
    mov esi, r12d
    call add_byte
    jmp .atom
.escape:
    call take
    jc .bad
    call escape
    jmp .atom
.any:
    call new_set
    mov rdi, rax
    bts qword [rdi], 10
    call invert
    jmp .atom
.class:
    call class
    jmp .atom
.group:
    call peek
    cmp eax, '?'
    jne .inner
    inc qword [pos]
    call take                       ; only `(?:` is understood
    cmp al, ':'
    jne .bad
.inner:
    call alternation
    call take
    cmp al, ')'
    jne .bad
.atom:
    mov rdi, [L(0)]
    call quantify
    jmp .next
.bad:
    mov qword [bad], 1
.out:
    LEAVE

; alternation: concat ('|' alternation)?
PRIV alternation
    ENTER
    inc qword [depth]
    cmp qword [depth], RX_DEPTH
    ja .bad
    mov rbx, [ncode]
    call concat
    call peek
    cmp eax, '|'
    jne .out
    inc qword [pos]
    mov rdi, rbx
    call optional                   ; split: the first branch, or past it
    mov r12, [ncode]                ; the jump over the others
    mov edi, OP_JMP
    xor esi, esi
    xor edx, edx
    call emit
    mov rax, rbx
    shl rax, 4
    lea rcx, [code]
    inc dword [rcx + rax + RXI.y]
    call alternation
    mov rax, [ncode]
    sub rax, r12
    mov rcx, r12
    shl rcx, 4
    lea rdx, [code]
    mov [rdx + rcx + RXI.x], eax
.out:
    dec qword [depth]
    LEAVE
.bad:
    mov qword [bad], 1
    dec qword [depth]
    LEAVE

; add_state: follow the jumps from a pc into a list.  in edi = pc, rsi = list, rdx = count*
PRIV add_state
    cmp edi, [ncode]
    ja .out
    lea rax, [seen]
    cmp byte [rax + rdi], 0
    jne .out
    mov byte [rax + rdi], 1
    mov eax, edi
    shl rax, 4
    lea rcx, [code]
    add rax, rcx
    cmp dword [rax + RXI.op], OP_JMP
    je .jmp
    cmp dword [rax + RXI.op], OP_SPLIT
    je .split
    mov rax, [rdx]
    mov [rsi + rax * 4], edi
    inc qword [rdx]
.out:
    ret
.jmp:
    add edi, [rax + RXI.x]
    jmp add_state
.split:
    push rax
    push rdi
    push rsi
    push rdx
    push rdx
    add edi, [rax + RXI.x]
    call add_state
    pop rdx
    pop rdx
    pop rsi
    pop rdi
    pop rax
    add edi, [rax + RXI.y]
    jmp add_state

; pol_regex: does the whole text match the pattern, case aside?
; in  rdi, rsi = pattern, rdx, rcx = text (rdx = 0: only check the pattern)
; out eax = 1 match, 0 no match, -1 the pattern is not understood
FUNC pol_regex
    ENTER 64
%define TEXT L(0)
%define TLEN L(8)
%define COUNT L(16)
%define NEXTN L(24)
%define CUR L(32)
%define NXT L(40)
    mov [TEXT], rdx
    mov [TLEN], rcx
    mov [pos], rdi
    add rsi, rdi
    mov [pend], rsi
    xor eax, eax
    mov [ncode], rax
    mov [nsets], rax
    mov [depth], rax
    mov [bad], rax
    call alternation
    call peek
    cmp eax, -1
    jne .invalid                    ; an unmatched `)`
    mov edi, OP_MATCH
    xor esi, esi
    xor edx, edx
    call emit
    cmp qword [bad], 0
    jne .invalid
    cmp qword [TEXT], 0
    je .no
    lea rax, [list_a]
    mov [CUR], rax
    lea rax, [list_b]
    mov [NXT], rax
    lea rdi, [seen]
    mov esi, RX_MAX
    call mem_zero
    mov qword [COUNT], 0
    xor edi, edi
    mov rsi, [CUR]
    lea rdx, [COUNT]
    call add_state
    xor ebx, ebx                    ; position
.step:
    cmp rbx, [TLEN]
    jae .end
    mov rax, [TEXT]
    movzx r12d, byte [rax + rbx]
    inc rbx
    lea rdi, [seen]
    mov esi, RX_MAX
    call mem_zero
    mov qword [NEXTN], 0
    xor r13d, r13d
.state:
    cmp r13, [COUNT]
    jae .swap
    mov rax, [CUR]
    mov r14d, [rax + r13 * 4]
    inc r13
    mov eax, r14d
    shl rax, 4
    lea rcx, [code]
    cmp dword [rcx + rax + RXI.op], OP_SET
    jne .state
    mov eax, [rcx + rax + RXI.x]
    shl rax, 5
    lea rcx, [sets]
    bt [rcx + rax], r12
    jnc .state
    lea edi, [r14 + 1]
    mov rsi, [NXT]
    lea rdx, [NEXTN]
    call add_state
    jmp .state
.swap:
    mov rax, [CUR]
    mov rcx, [NXT]
    mov [CUR], rcx
    mov [NXT], rax
    mov rax, [NEXTN]
    mov [COUNT], rax
    jmp .step
.end:
    xor r13d, r13d
.last:
    cmp r13, [COUNT]
    jae .no
    mov rax, [CUR]
    mov eax, [rax + r13 * 4]
    inc r13
    shl rax, 4
    lea rcx, [code]
    cmp dword [rcx + rax + RXI.op], OP_MATCH
    jne .last
    mov eax, 1
    LEAVE
.no:
    xor eax, eax
    LEAVE
.invalid:
    mov eax, -1
    LEAVE
