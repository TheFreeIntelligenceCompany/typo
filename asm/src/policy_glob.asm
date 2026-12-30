; Module "policy": the patterns of rules, as the glob crate 0.3 reads them (permissions.rs
; glob_matches, expand_braces).
%include "src/policy.inc"

GLOB_SEP equ 1                  ; `*`, `?` and classes do not cross "/"
GLOB_DOT equ 2                  ; a leading "." must be written
GLOB_CI  equ 4                  ; ASCII case is ignored

section .text

; chr: the character at a position.  in rsi = pointer, rcx = end    out eax = code point,
; edx = its length. Text from JSON and the file system; a stray byte is one character.
PRIV chr
    push r10
    push r11
    call .one
    pop r11
    pop r10
    ret
.one:
    movzx eax, byte [rsi]
    mov edx, 1
    cmp al, 0xc0
    jb .out
    mov r11d, eax
    mov edx, 2
    and eax, 0x1f
    cmp r11d, 0xe0
    jb .more
    mov edx, 3
    and eax, 0x0f
    cmp r11d, 0xf0
    jb .more
    mov edx, 4
    and eax, 0x07
.more:
    lea r11, [rsi + rdx]
    cmp r11, rcx
    ja .bad
    mov r11d, 1
.byte:
    shl eax, 6
    movzx r10d, byte [rsi + r11]
    and r10d, 0x3f
    or eax, r10d
    inc r11d
    cmp r11d, edx
    jb .byte
.out:
    ret
.bad:
    movzx eax, byte [rsi]
    mov edx, 1
    ret

; pol_glob_valid: would Pattern::new accept it?  in rdi, rsi = pattern   out eax = 1 / 0
FUNC pol_glob_valid
    lea r8, [rdi + rsi]             ; end
    mov r9, rdi                     ; start
.next:
    cmp rdi, r8
    jae .yes
    mov al, [rdi]
    cmp al, '*'
    je .stars
    cmp al, '['
    je .class
    inc rdi
    jmp .next
.stars:
    mov rcx, rdi
.count:
    inc rdi
    cmp rdi, r8
    jae .counted
    cmp byte [rdi], '*'
    je .count
.counted:
    mov rax, rdi
    sub rax, rcx
    cmp rax, 2
    ja .no
    jne .next
    cmp rcx, r9                     ; `**` must be a whole part
    je .after
    cmp byte [rcx - 1], '/'
    jne .no
.after:
    cmp rdi, r8
    jae .yes
    cmp byte [rdi], '/'
    jne .no
    inc rdi
    jmp .next
.class:
    mov rsi, rdi
    mov rcx, r8
    call class_end
    test rax, rax
    jz .no
    mov rdi, rax
    jmp .next
.yes:
    mov eax, 1
    ret
.no:
    xor eax, eax
    ret

; class_end: where a `[...]` ends.  in rsi = its "[", rcx = end of the pattern
; out rax = after its "]", 0 when it is not closed; rdi = first specifier, r10 = "]",
;     r11d = 1 when negated
PRIV class_end
    xor r11d, r11d
    lea rdi, [rsi + 1]
    lea rax, [rsi + 1]
    cmp rax, rcx
    jae .no
    cmp byte [rax], '!'
    jne .plain
    inc r11d
    inc rdi
    lea rax, [rsi + 3]              ; "[!x]": the first may be "]"
    jmp .find
.plain:
    lea rax, [rsi + 2]
.find:
    cmp rax, rcx
    jae .no
    cmp byte [rax], ']'
    je .found
    inc rax
    jmp .find
.found:
    mov r10, rax
    inc rax
    ret
.no:
    xor eax, eax
    ret

; folded: ASCII lower case of eax when r15d asks for it
%macro FOLD 1
    test r15d, GLOB_CI
    jz %%k
    lea r11d, [%1 - 'A']
    cmp r11d, 26
    jae %%k
    or %1, 0x20
%%k:
%endmacro

; match: in rsi = pattern, rdi = text, r8b = the text follows a separator
;        r12 = end of pattern, r13 = end of text, r14 = start of pattern, r15d = flags
; out eax = 0 match, 1 this part does not match, 2 nothing can
PRIV match
    push rbx
    push rbp
    push r9
    mov ebp, r8d                    ; follows a separator
    mov rbx, rdi                    ; text position
.token:
    cmp rsi, r12
    jae .end
    cmp byte [rsi], '*'
    je .star
    cmp rbx, r13
    jae .never
    push rsi
    mov rsi, rbx
    mov rcx, r13
    call chr
    pop rsi
    add rbx, rdx
    mov r9d, eax                    ; the character of the text
    mov al, [rsi]
    cmp al, '?'
    je .any
    cmp al, '['
    je .set
    mov rcx, r12
    call chr
    add rsi, rdx
    mov ecx, r9d
    FOLD eax
    FOLD ecx
    cmp eax, ecx
    jne .fail
    jmp .taken
.any:
    inc rsi
    call .guard
    jmp .taken
.set:
    call .guard
    mov rcx, r12
    call class_end                  ; rdi..r10 the specifiers, r11d negated
    test rax, rax
    jz .fail
    push rax                        ; after the class
    push r11
    xor ecx, ecx                    ; found
.spec:
    cmp rdi, r10
    jae .specs
    push rcx
    mov rsi, rdi
    mov rcx, r10
    call chr
    pop rcx
    add rdi, rdx
    mov r11d, eax                   ; low
    mov eax, r11d                   ; high
    cmp rdi, r10
    jae .single
    cmp byte [rdi], '-'
    jne .single
    lea rsi, [rdi + 1]
    cmp rsi, r10
    jae .single
    push rcx
    mov rcx, r10
    mov r8d, r11d
    call chr
    mov r11d, r8d
    pop rcx
    lea rdi, [rsi + rdx]
.single:
    mov edx, r9d
    test r15d, GLOB_CI
    jz .range
    push r11
    push rax
    FOLD eax
    FOLD edx
    mov r8d, r11d
    lea r11d, [r8 - 'A']
    cmp r11d, 26
    jae .low
    or r8d, 0x20
.low:
    cmp edx, r8d
    jb .nofold
    cmp edx, eax
    ja .nofold
    pop rax
    pop r11
    or ecx, 1
    jmp .spec
.nofold:
    pop rax
    pop r11
    mov edx, r9d
.range:
    cmp edx, r11d
    jb .spec
    cmp edx, eax
    ja .spec
    or ecx, 1
    jmp .spec
.specs:
    pop r11
    pop rsi
    cmp ecx, r11d
    je .fail
.taken:
    xor ebp, ebp
    cmp r9d, '/'
    sete bpl
    jmp .token
; a wildcard or class refuses a separator or a hidden name
.guard:
    cmp r9d, '/'
    jne .hidden
    test r15d, GLOB_SEP
    jnz .refuse
.hidden:
    cmp r9d, '.'
    jne .fine
    test ebp, ebp
    jz .fine
    test r15d, GLOB_DOT
    jnz .refuse
.fine:
    ret
.refuse:
    add rsp, 8
    jmp .fail
.star:
    inc rsi
    xor r9d, r9d                    ; 1: recursive
    cmp rsi, r12
    jae .try
    cmp byte [rsi], '*'
    jne .try
    inc rsi
    mov r9d, 1
    cmp rsi, r12
    jae .try
    cmp byte [rsi], '/'
    jne .try
    inc rsi
    ; "**/**/" is one
.again:
    lea rax, [rsi + 2]
    cmp rax, r12
    ja .try
    cmp word [rsi], '**'
    jne .try
    mov rsi, rax
    cmp rsi, r12
    jae .try
    inc rsi
    jmp .again
.try:
    mov rdi, rbx
    mov r8d, ebp
    push rsi
    call match
    pop rsi
    cmp eax, 1
    jne .out
.extend:
    cmp rbx, r13
    jae .rest
    push rsi
    mov rsi, rbx
    mov rcx, r13
    call chr
    pop rsi
    add rbx, rdx
    test ebp, ebp
    jz .nodot
    cmp eax, '.'
    jne .nodot
    test r15d, GLOB_DOT
    jnz .fail
.nodot:
    xor ebp, ebp
    cmp eax, '/'
    sete bpl
    test r9d, r9d
    jz .plain
    test ebp, ebp
    jz .extend
    jmp .try
.plain:
    test ebp, ebp
    jz .try
    test r15d, GLOB_SEP
    jnz .fail
    jmp .try
.rest:                              ; the text is used up: what is left must match it
    mov rdi, rbx
    mov r8d, ebp
    call match
    jmp .out
.end:
    xor eax, eax
    cmp rbx, r13
    je .out
.fail:
    mov eax, 1
    jmp .out
.never:
    mov eax, 2
.out:
    pop r9
    pop rbp
    pop rbx
    ret

; pol_glob: does a valid pattern match?  in rdi, rsi = pattern; rdx, rcx = text; r8d = flags
; out eax = 1 / 0
FUNC pol_glob
    ENTER
    mov r14, rdi
    lea r12, [rdi + rsi]
    lea r13, [rdx + rcx]
    mov r15d, r8d
    mov rsi, rdi
    mov rdi, rdx
    mov r8d, 1
    call match
    test eax, eax
    sete al
    movzx eax, al
    LEAVE

; pol_match_text: glob_matches of permissions.rs: "*" matches all, a pattern that is not one
; is compared as text.  in rdi, rsi = pattern; rdx, rcx = text     out eax
FUNC pol_match_text
    ENTER
    mov r12, rdi
    mov r13, rsi
    mov r14, rdx
    mov r15, rcx
    cmp rsi, 1
    jne .pattern
    cmp byte [rdi], '*'
    je .yes
.pattern:
    call pol_glob_valid
    mov ebx, eax
    mov rdi, r12
    mov rsi, r13
    mov rdx, r14
    mov rcx, r15
    test ebx, ebx
    jz .text
    xor r8d, r8d
    call pol_glob
    LEAVE
.text:
    call str_eq
    LEAVE
.yes:
    mov eax, 1
    LEAVE

; pol_glob_lit: a pattern that matches only the text itself.  in rdi, rsi = text
; out rax, rdx (pol_tmp)
FUNC pol_glob_lit
    ENTER
    mov r12, rdi
    mov r13, rsi
    lea rdi, [rsi + rsi * 2 + 1]
    call pol_alloc
    mov rbx, rax
    mov rdi, rax
    xor ecx, ecx
.next:
    cmp rcx, r13
    jae .done
    mov al, [r12 + rcx]
    inc rcx
    cmp al, '?'
    je .wrap
    cmp al, '*'
    je .wrap
    cmp al, '['
    je .wrap
    cmp al, ']'
    je .wrap
    stosb
    jmp .next
.wrap:
    mov byte [rdi], '['
    mov [rdi + 1], al
    mov byte [rdi + 2], ']'
    add rdi, 3
    jmp .next
.done:
    mov rax, rbx
    mov rdx, rdi
    sub rdx, rbx
    LEAVE

; pol_braces: "a/{x,y}" -> "a/x", "a/y". in rdi, rsi = word, rdx = BUF* of STR (rows added)
; out eax = 1; 0 when it would give more than 256 words
MAX_BRACE equ 256
FUNC pol_braces
    ENTER 48
    mov r15, rdx                    ; results
    mov qword [L(0)], 0             ; todo: BUF of STR
    mov qword [L(8)], 0
    mov qword [L(16)], 0
    mov qword [L(24)], 0            ; done count
    mov rdx, rsi
    mov rsi, rdi
    lea rdi, [L(0)]
    call buf_str
.next:
    cmp qword [L(8)], 0
    je .good
    sub qword [L(8)], STR_size
    mov rax, [L(0)]
    add rax, [L(8)]
    mov r12, [rax]                  ; word
    mov r13, [rax + 8]
    ; the first {...} that holds a comma
    xor r14d, r14d                  ; from
.open:
    lea rdi, [r12 + r14]
    mov rsi, r13
    sub rsi, r14
    mov dl, '{'
    call str_find_byte
    test rax, rax
    js .plain
    lea rbx, [r14 + rax]            ; open
    lea rdi, [r12 + rbx]
    mov rsi, r13
    sub rsi, rbx
    mov dl, '}'
    call str_find_byte
    test rax, rax
    js .plain
    mov [L(32)], rax                ; close - open
    lea rdi, [r12 + rbx + 1]
    lea rsi, [rax - 1]
    mov dl, ','
    call str_find_byte
    test rax, rax
    jns .split
    lea r14, [rbx + 1]
    jmp .open
.plain:
    mov rdi, r15
    mov rsi, r12
    mov rdx, r13
    call buf_str
    inc qword [L(24)]
    jmp .next
.split:
    ; count the alternatives before building them
    mov rcx, [L(32)]
    dec rcx
    xor eax, eax
    lea rsi, [r12 + rbx + 1]
.commas:
    test rcx, rcx
    jz .counted
    dec rcx
    cmp byte [rsi + rcx], ','
    jne .commas
    inc eax
    jmp .commas
.counted:
    mov rcx, [L(8)]
    shr rcx, 4
    add rax, rcx
    add rax, [L(24)]
    inc rax
    cmp rax, MAX_BRACE
    ja .over
    xor r14d, r14d                  ; start of the alternative, inside the braces
.alt:
    lea rdi, [r12 + rbx + 1]
    add rdi, r14
    mov rsi, [L(32)]
    dec rsi
    sub rsi, r14
    mov [L(40)], rsi
    mov dl, ','
    call str_find_byte
    test rax, rax
    jns .have
    mov rax, [L(40)]
.have:
    mov [L(40)], rax                ; its length
    lea r8, [r12 + rbx + 1]
    add r8, r14
    CAT r12, rbx, r8, rax, qword 0, qword 0
    mov rsi, [L(32)]
    add rsi, rbx
    inc rsi                         ; after the "}"
    mov r8, r13
    sub r8, rsi
    add rsi, r12
    CAT rax, rdx, rsi, r8, qword 0, qword 0
    mov rsi, rax
    lea rdi, [L(0)]
    call buf_str
    add r14, [L(40)]
    inc r14
    mov rax, [L(32)]
    dec rax
    cmp r14, rax
    jbe .alt
    jmp .next
.good:
    mov ebx, 1
    jmp .out
.over:
    xor ebx, ebx
.out:
    lea rdi, [L(0)]
    call buf_free
    mov eax, ebx
    LEAVE
