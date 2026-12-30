; Module "policy": reading shell commands, and whether one reaches the credential store
; (permissions.rs shell_segments, ShellCheck). A rough tokenizer, not a shell parser.
%include "src/policy.inc"

SHELL_BUDGET  equ 20000
ENTRIES       equ 256
MAX_DIRS      equ 64
SCAN_CLEAN    equ 0
SCAN_REACHES  equ 1
SCAN_GAVEUP   equ 2
GLOB_SHELL    equ 3             ; literal separator and leading dot

section .bss
alignb 8
segs:        resb SEGS_size         ; the command, read with and without quoting
words:       resb BUF_size          ; STR rows without repeats, `VAR=path` and `@path` split
seen:        resb 24                ; set of those words
dirs:        resb BUF_size          ; STR rows: folders the command may run in
reals:       resb 24                ; set: path -> STR* of its real path
changed:     resb 24                ; set of words that rm -r and the like act on
targets:     resb SEGS_size
budget:      resq 1
powershell:  resq 1

section .rodata
align 8
%macro NAME1 1
    [section .rodata.str]
    %%s: db %1
    %%e: db 0
    __SECT__
    dq %%s, %%e - %%s
%endmacro
%macro NAMES 1-*
  %rep %0
    NAME1 %1
    %rotate 1
  %endrep
    dq 0, 0
%endmacro
known_vars:    NAMES "TYPO_AGENT_DIR", "PI_CODING_AGENT_DIR", "HOME"
home_first:    NAMES "HOME", "TYPO_AGENT_DIR", "PI_CODING_AGENT_DIR"
hint_words:    NAMES "auth", "secr", ".json", "wallet", ".key", ".db", ".token"
risky_words:   NAMES "auth", "secr", "wallet", "timp", "~", ".typo", ".pi/"
changed_stops: NAMES `\r`, "HOME=", "AGENT_DIR=", "=-", `="-`, "='-", `\\\n`

section .text

; end_segment: close the simple command that started at row offset r14, if it has words
PRIV end_segment
    mov rax, [r15 + SEGS.words + BUF.len]
    cmp rax, r14
    je .none
    sub rsp, 24
    mov [rsp], r14
    mov [rsp + 8], rax
    lea rdi, [r15 + SEGS.segs]
    mov rsi, rsp
    mov edx, 16
    call buf_append
    mov r14, [rsp + 8]
    add rsp, 24
.none:
    ret

; flush: end the word [rbx, r12) if it has bytes
PRIV flush
    cmp r12, rbx
    je .none
    lea rdi, [r15 + SEGS.words]
    mov rsi, rbx
    mov rdx, r12
    sub rdx, rbx
    mov byte [r12], 0
    inc r12
    mov rbx, r12
    jmp buf_str
.none:
    ret

; pol_segments: split a command into simple commands, each a list of words.
; in  rdi, rsi = command, edx = powershell, ecx = follow quoting, r8 = SEGS* (rows added)
FUNC pol_segments
    ENTER 96
%define QUOTE L(0)
%define RUNS L(8)
%define INERT L(16)
%define PLAIN L(24)
%define PS L(32)
%define FOLLOW L(40)
%define CMD L(48)
%define CLEN L(56)
%define POS L(64)
    mov [CMD], rdi
    mov [CLEN], rsi
    mov [PS], rdx
    mov [FOLLOW], rcx
    mov r15, r8
    lea rdi, [rsi + rsi + 2]
    call pol_alloc
    mov rbx, rax                    ; start of the word
    mov r12, rax                    ; end of it
    mov r14, [r15 + SEGS.words + BUF.len]   ; first row of the segment
    xor eax, eax
    mov [QUOTE], rax
    mov [RUNS], rax
    mov [POS], rax
    mov [INERT], rax
    cmp qword [FOLLOW], 0
    jne .brackets
    cmp qword [PS], 0
    jne .brackets
    mov rdi, [CMD]
    mov rsi, [CLEN]
    HAS rdi, rsi, "xargs"
    xor eax, 1
    mov [INERT], rax
.brackets:
    ; `)` may only precede the root folder in a command without substitutions
    mov qword [PLAIN], 1
    xor ecx, ecx
    mov rsi, [CMD]
.scan:
    cmp rcx, [CLEN]
    jae .next
    mov al, [rsi + rcx]
    inc rcx
    cmp al, '$'
    je .fancy
    cmp al, '`'
    je .fancy
    cmp al, '('
    jne .scan
    cmp rcx, 2
    jb .scan
    mov al, [rsi + rcx - 2]
    cmp al, '<'
    je .fancy
    cmp al, '>'
    je .fancy
    jmp .scan
.fancy:
    mov qword [PLAIN], 0
.next:
    mov rcx, [POS]
    cmp rcx, [CLEN]
    jae .end
    mov rsi, [CMD]
    movzx eax, byte [rsi + rcx]
    inc qword [POS]
    cmp qword [QUOTE], 0
    je .open
    ; inside quotes
    cmp rax, [QUOTE]
    jne .inq
    mov qword [QUOTE], 0
    jmp .next
.inq:
    cmp al, '\'
    jne .add
    cmp qword [PS], 0
    jne .slash
    cmp qword [QUOTE], '"'
    jne .add
    mov rcx, [POS]
    cmp rcx, [CLEN]
    jae .add
    movzx edx, byte [rsi + rcx]
    cmp dl, '$'
    je .take
    cmp dl, '`'
    je .take
    cmp dl, '"'
    je .take
    cmp dl, '\'
    je .take
    cmp dl, 10
    jne .add
    inc qword [POS]
    jmp .next
.take:
    inc qword [POS]
    mov eax, edx
    jmp .add
.slash:
    mov eax, '/'
    jmp .add
.open:
    ; how many bytes of white space start here
    mov rdi, rsi
    add rdi, rcx
    mov rsi, [CLEN]
    sub rsi, rcx
    push rax
    call pol_space
    mov r8d, eax                    ; 0: not white space
    pop rax
    cmp qword [INERT], 0
    je .sym
    test r8d, r8d
    jnz .ends
    cmp al, '<'
    je .ends
    cmp al, '>'
    je .ends
    cmp al, ';'
    je .ends
    cmp al, '&'
    je .ends
    cmp al, '|'
    je .ends
    cmp al, '('
    je .ends
    cmp al, ')'
    je .ends
    cmp al, '`'
    jne .runs
.ends:
    cmp qword [RUNS], 0
    je .runs
    call .all_slashes
    jne .runs
    mov r12, rbx
.runs:
    cmp al, ';'
    jne .r2
    mov qword [RUNS], 1
    jmp .sym
.r2:
    cmp al, ')'
    jne .r3
    mov rcx, [PLAIN]
    mov [RUNS], rcx
    jmp .sym
.r3:
    cmp al, 0x27
    je .sym
    cmp al, '"'
    je .sym
    cmp al, '/'
    je .sym
    mov qword [RUNS], 0
.sym:
    cmp al, 0x27
    je .quote
    cmp al, '"'
    je .quote
    cmp al, '\'
    je .back
    cmp al, '<'
    je .redirect
    cmp al, '>'
    je .redirect
    cmp al, ';'
    je .split
    cmp al, '&'
    je .split
    cmp al, '|'
    je .split
    cmp al, '('
    je .split
    cmp al, ')'
    je .split
    cmp al, '`'
    je .split
    cmp al, 10
    je .split
    test r8d, r8d
    jz .add
    lea rcx, [r8 - 1]
    add [POS], rcx
    jmp .redirect
.quote:
    cmp qword [FOLLOW], 0
    je .next
    mov [QUOTE], rax
    jmp .next
.back:
    cmp qword [PS], 0
    jne .slash
    cmp qword [FOLLOW], 0
    je .next
    mov rcx, [POS]
    cmp rcx, [CLEN]
    jae .next
    mov rsi, [CMD]
    movzx eax, byte [rsi + rcx]
    inc qword [POS]
    cmp al, 10
    je .next
.add:
    mov [r12], al
    inc r12
    jmp .next
.redirect:
    call flush
    jmp .next
.split:
    cmp al, '('
    jne .seg
    cmp r12, rbx
    je .seg
    cmp byte [r12 - 1], '$'
    jne .seg
    dec r12
.seg:
    call flush
    call end_segment
    jmp .next
.end:
    cmp qword [RUNS], 0
    je .last
    call .all_slashes
    jne .last
    mov r12, rbx
.last:
    call flush
    call end_segment
    LEAVE
; ZF set when the word has bytes and all are "/"
.all_slashes:
    mov rcx, rbx
    cmp rcx, r12
    je .no
.s:
    cmp byte [rcx], '/'
    jne .done
    inc rcx
    cmp rcx, r12
    jb .s
    xor ecx, ecx
.done:
    ret
.no:
    or ecx, 1
    ret
%undef QUOTE
%undef RUNS
%undef INERT
%undef PLAIN
%undef PS
%undef FOLLOW
%undef CMD
%undef CLEN
%undef POS

; add_word: a word of the command for [words], with the known variables replaced, once
; in  rdi, rsi = text
PRIV add_word
    ENTER
    call substitute
    test rdx, rdx
    jz .out
    mov r12, rax
    mov r13, rdx
    lea rdi, [seen]
    mov rsi, rax
    mov ecx, 1
    call pol_set_put
    test eax, eax
    jz .out
    lea rdi, [words]
    mov rsi, r12
    mov rdx, r13
    call buf_str
.out:
    LEAVE

; substitute: $HOME, ${TYPO_AGENT_DIR} and the like replaced by their values.
; in  rdi, rsi = word       out rax, rdx (the word itself when there is no "$")
PRIV substitute
    ENTER 128
    mov r12, rdi
    mov r13, rsi
    mov dl, '$'
    call str_find_byte
    test rax, rax
    js .same
    xor eax, eax
%assign i 0
%rep 6
    mov [L(i)], rax
%assign i i+8
%endrep
    lea rbx, [known_vars]
.var:
    cmp qword [rbx], 0
    je .done
    mov rdi, [rbx]
    mov rsi, [rbx + 8]
    call env_get
    test rax, rax
    jz .nextvar
    test rdx, rdx
    jz .nextvar
    mov r14, rax                    ; value
    mov r15, rdx
    ; rebuild into L(0): "${NAME}" and "$NAME" not followed by a name character
    mov qword [L(8)], 0
    mov qword [L(48)], 0            ; position
.at:
    mov rcx, [L(48)]
    cmp rcx, r13
    jae .swapped
    cmp byte [r12 + rcx], '$'
    jne .keep
    mov rdx, rcx
    inc rdx                         ; after "$"
    xor r8d, r8d                    ; braces
    cmp rdx, r13
    jae .keep
    cmp byte [r12 + rdx], '{'
    jne .name
    mov r8d, 1
    inc rdx
.name:
    mov rax, rdx
    add rax, [rbx + 8]
    cmp rax, r13
    ja .keep
    mov [L(56)], rax                ; after the name
    mov [L(64)], r8
    lea rdi, [r12 + rdx]
    mov rsi, [rbx + 8]
    mov rdx, [rbx]
    mov rcx, rsi
    call str_eq
    test eax, eax
    jz .keep
    mov rax, [L(56)]
    cmp qword [L(64)], 0
    je .bare
    cmp rax, r13
    jae .keep
    cmp byte [r12 + rax], '}'
    jne .keep
    inc rax
    jmp .replace
.bare:
    cmp rax, r13
    jae .replace
    mov cl, [r12 + rax]
    cmp cl, '_'
    je .keep
    lea edx, [rcx - '0']
    cmp dl, 10
    jb .keep
    or cl, 0x20
    sub cl, 'a'
    cmp cl, 26
    jb .keep
.replace:
    mov [L(48)], rax
    lea rdi, [L(0)]
    mov rsi, r14
    mov rdx, r15
    call buf_append
    jmp .at
.keep:
    mov rcx, [L(48)]
    inc qword [L(48)]
    lea rdi, [L(0)]
    movzx esi, byte [r12 + rcx]
    call buf_byte
    jmp .at
.swapped:
    lea rdi, [pol_tmp]
    lea rsi, [L(0)]
    call buf_dup
    mov r12, rax
    mov r13, rdx
.nextvar:
    add rbx, 16
    jmp .var
.done:
    lea rdi, [L(0)]
    call buf_free
.same:
    mov rax, r12
    mov rdx, r13
    LEAVE

; shell_words: every word of the segments in rdi = SEGS*, with hidden paths split out, into
; [words] without repeats
PRIV shell_words
    ENTER
    mov r12, rdi
    mov qword [words + BUF.len], 0
    mov qword [seen], 0
    mov qword [seen + 8], 0
    xor ebx, ebx
.next:
    cmp rbx, [r12 + SEGS.words + BUF.len]
    jae .out
    mov rax, [r12 + SEGS.words + BUF.ptr]
    mov r13, [rax + rbx]
    mov r14, [rax + rbx + 8]
    add rbx, STR_size
    mov rdi, r13
    mov rsi, r14
    call add_word
    mov rdi, r13
    mov rsi, r14
    mov dl, '='
    call pol_tail
    cmp rdx, r14
    je .at
    mov rdi, rax
    mov rsi, rdx
    call add_word
.at:
    test r14, r14
    jz .next
    cmp byte [r13], '@'
    jne .next
    lea rdi, [r13 + 1]
    lea rsi, [r14 - 1]
    call add_word
    jmp .next
.out:
    LEAVE

; flag_after: is there a flag with one of the letters, or a long option, after a word?
; in  rbx = row offset, r15 = end, r12 = SEGS*, rdi = letters "r" / "rRa", rsi = their
;     number, rdx, rcx = "--long|..."       out eax
PRIV flag_after
    ENTER 48
    mov [L(0)], rdi
    mov [L(8)], rsi
    mov [L(16)], rdx
    mov [L(24)], rcx
    mov r13, rbx
.word:
    cmp r13, r15
    jae .no
    mov rax, [r12 + SEGS.words + BUF.ptr]
    mov rdi, [rax + r13]
    mov rsi, [rax + r13 + 8]
    mov r14, rdi
    mov [L(32)], rsi
    add r13, STR_size
    mov rdx, [L(16)]
    mov rcx, [L(24)]
    call pol_oneof
    test eax, eax
    jnz .yes
    cmp qword [L(32)], 1
    jb .word
    cmp byte [r14], '-'
    jne .word
    cmp qword [L(32)], 2
    jb .letters
    cmp byte [r14 + 1], '-'
    je .word
.letters:
    xor ecx, ecx
.letter:
    cmp rcx, [L(32)]
    jae .word
    mov al, [r14 + rcx]
    inc rcx
    mov rdx, [L(0)]
    mov r8, [L(8)]
.try:
    cmp al, [rdx]
    je .yes
    inc rdx
    dec r8
    jnz .try
    jmp .letter
.yes:
    mov eax, 1
    LEAVE
.no:
    xor eax, eax
    LEAVE

; walks: does a simple command walk folders?  in rdi = SEGS*, rsi, rdx = its row offsets,
; ecx = 1 to leave out the words rm, chmod and chown     out eax
PRIV walks
    ENTER 16
    mov r12, rdi
    mov rbx, rsi
    mov r15, rdx
    mov [L(0)], rcx
.word:
    cmp rbx, r15
    jae .no
    mov rax, [r12 + SEGS.words + BUF.ptr]
    mov rdi, [rax + rbx]
    mov rsi, [rax + rbx + 8]
    add rbx, STR_size
    mov dl, '/'
    call pol_tail
    mov r13, rax
    mov r14, rdx
    cmp qword [L(0)], 0
    je .names
    ISWORD r13, r14, "rm|chmod|chown"
    jnz .word
.names:
    ISWORD r13, r14, "tar|zip|rsync|rg"
    jnz .yes
    ISWORD r13, r14, "cp"
    jz .recursive
    LSTR rdi, rsi, "rRa"
    LSTR rdx, rcx, "--recursive|--archive"
    call flag_after
    test eax, eax
    jnz .yes
    jmp .word
.recursive:
    ISWORD r13, r14, "grep|egrep|fgrep|rm|chmod|chown|scp"
    jz .word
    LSTR rdi, rsi, "rR"
    LSTR rdx, rcx, "--recursive"
    call flag_after
    test eax, eax
    jz .word
.yes:
    mov eax, 1
    LEAVE
.no:
    xor eax, eax
    LEAVE

; walks_any: walks for every simple command of rdi = SEGS*, esi as ecx above    out eax
PRIV walks_any
    ENTER
    mov r12, rdi
    mov r13, rsi
    xor ebx, ebx
.next:
    xor eax, eax
    cmp rbx, [r12 + SEGS.segs + BUF.len]
    jae .out
    mov rax, [r12 + SEGS.segs + BUF.ptr]
    mov rsi, [rax + rbx]
    mov rdx, [rax + rbx + 8]
    add rbx, 16
    mov rdi, r12
    mov rcx, r13
    call walks
    test eax, eax
    jz .next
.out:
    LEAVE

; substitutes: does a text hold "$(" or a backtick?  in rdi, rsi      out eax
PRIV substitutes
    ENTER
    mov r12, rdi
    mov r13, rsi
    HAS rdi, rsi, "$("
    jnz .out
    mov rdi, r12
    mov rsi, r13
    mov dl, '`'
    call str_find_byte
    not rax
    shr rax, 63
.out:
    LEAVE

; is al a letter or digit (ecx = 0) or also "_" (ecx = 1)?  ZF clear when it is
PRIV alnum
    cmp al, '_'
    jne .other
    test ecx, ecx
    jnz .yes
.other:
    lea edx, [rax - '0']
    cmp dl, 10
    jb .yes
    mov dl, al
    or dl, 0x20
    sub dl, 'a'
    cmp dl, 26
    jb .yes
    xor edx, edx
    ret
.yes:
    or edx, 1
    ret

; target_row: a word for [targets]  in rdi, rsi = text
PRIV target_row
    mov rdx, rsi
    mov rsi, rdi
    lea rdi, [targets + SEGS.words]
    jmp buf_str

; split_value: the words of a variable's value become words to look at; a substitution or
; line break in it cannot be followed.  in rdi, rsi = value     out eax = 0 give up
PRIV split_value
    ENTER
    mov r12, rdi
    mov r13, rsi
.word:
    mov rdi, r12
    mov rsi, r13
    call pol_word
    test rdx, rdx
    jz .done
    mov r12, rdi
    mov r13, rsi
    mov r14, rax
    mov r15, rdx
    mov rdi, rax
    mov rsi, rdx
    call substitutes
    test eax, eax
    jnz .no
    mov rdi, r14
    mov rsi, r15
    call target_row
    jmp .word
.done:
    mov eax, 1
    LEAVE
.no:
    xor eax, eax
    LEAVE

; changed_folders: the words `rm -r`, `chmod -R` and `chown -R` can act on, when they are
; the only tools that walk folders, into the set [changed]. in rdi, rsi = command
; out eax = 1; 0 when that cannot be told (any word of the command then)
PRIV changed_folders
    ENTER 176
%define CMD L(0)
%define CLEN L(8)
%define KNOWN L(16)          ; set (24)
%define NEXT L(40)
%define SEGI L(48)
%define VAR L(56)
%define VLEN L(64)
%define WORD L(72)
%define BEFORE L(80)
%define FROM L(88)
%define PREFIX L(96)         ; "var="
%define PLEN L(104)
%define WPOS L(112)
%define WEND L(120)
%define ROW L(128)
%define CHAR L(136)
%define REDIR L(144)
%define FOUND L(152)
    mov [CMD], rdi
    mov [CLEN], rsi
    ; a tool that runs other words as commands
    xor ebx, ebx
.tool:
    cmp rbx, [segs + SEGS.words + BUF.len]
    jae .stops
    mov rax, [segs + SEGS.words + BUF.ptr]
    mov rdi, [rax + rbx]
    mov rsi, [rax + rbx + 8]
    add rbx, STR_size
    mov dl, '/'
    call pol_tail
    ISWORD rax, rdx, "xargs|parallel|eval"
    jz .tool
    jmp .no
.stops:
    lea rbx, [changed_stops]
.stop:
    mov rdx, [rbx]
    test rdx, rdx
    jz .lines
    mov rcx, [rbx + 8]
    mov rdi, [CMD]
    mov rsi, [CLEN]
    call pol_has
    jnz .no
    add rbx, 16
    jmp .stop
.lines:                             ; a substitution on a line that decides what is walked
    mov r12, [CMD]
    mov r13, r12
    add r13, [CLEN]
.line:
    cmp r12, r13
    jae .others
    mov rdi, r12
    mov rsi, r13
    sub rsi, r12
    mov dl, 10
    call str_find_byte
    mov r14, rax                    ; length of the line
    test rax, rax
    jns .have_line
    mov r14, r13
    sub r14, r12
.have_line:
    mov rdi, r12
    mov rsi, r14
    call substitutes
    test eax, eax
    jz .line_next
    ; its words of letters and digits
    xor ebx, ebx
    xor r15d, r15d                  ; start of the word
.ch:
    cmp rbx, r14
    jae .word_end
    mov al, [r12 + rbx]
    xor ecx, ecx
    call alnum
    jz .word_end
    inc rbx
    jmp .ch
.word_end:
    lea rdi, [r12 + r15]
    mov rsi, rbx
    sub rsi, r15
    ISWORD rdi, rsi, "rm|chmod|chown|for|cd|pushd"
    jnz .no
    inc rbx
    mov r15, rbx
    cmp rbx, r14
    jbe .ch
.line_next:
    lea r12, [r12 + r14 + 1]
    jmp .line
.others:
    lea rdi, [segs]
    mov esi, 1
    call walks_any
    test eax, eax
    jnz .no
    ; the `&` of `2>&1` and `&>` ends a segment, but not the command
    mov qword [REDIR], 0
    mov rdi, [CMD]
    mov rsi, [CLEN]
    HAS rdi, rsi, ">&"
    or [REDIR], rax
    mov rdi, [CMD]
    mov rsi, [CLEN]
    HAS rdi, rsi, "&>"
    or [REDIR], rax
    mov qword [targets + SEGS.words + BUF.len], 0
    mov qword [targets + SEGS.segs + BUF.len], 0
    xor r12d, r12d                  ; segment offset
.walking:
    cmp r12, [segs + SEGS.segs + BUF.len]
    jae .checked
    mov rax, [segs + SEGS.segs + BUF.ptr]
    mov rsi, [rax + r12]
    mov rdx, [rax + r12 + 8]
    add r12, 16
    lea rdi, [segs]
    xor ecx, ecx
    call walks
    test eax, eax
    jz .walking
    mov rax, [segs + SEGS.segs + BUF.ptr]
    mov rbx, [rax + r12 - 16]
    mov r15, [rax + r12 - 8]
    ; and the segment after it, when a redirection split the command
    cmp qword [REDIR], 0
    je .copy
    cmp r12, [segs + SEGS.segs + BUF.len]
    jae .copy
    mov r15, [rax + r12 + 8]
.copy:
    cmp rbx, r15
    jae .walking
    mov rax, [segs + SEGS.words + BUF.ptr]
    mov rdi, [rax + rbx]
    mov rsi, [rax + rbx + 8]
    add rbx, STR_size
    call target_row
    jmp .copy
.checked:
    xor ebx, ebx
.check:
    cmp rbx, [targets + SEGS.words + BUF.len]
    jae .vars
    mov rax, [targets + SEGS.words + BUF.ptr]
    mov r12, [rax + rbx]
    mov r13, [rax + rbx + 8]
    add rbx, STR_size
    mov rdi, r12
    mov rsi, r13
    call substitutes
    test eax, eax
    jnz .no
    mov rdi, r12
    mov rsi, r13
    mov dl, 10
    call str_find_byte
    test rax, rax
    jns .no
    jmp .check
.vars:
    xor eax, eax
    mov [KNOWN], rax
    mov [KNOWN + 8], rax
    mov [KNOWN + 16], rax
    lea rbx, [home_first]
.first:
    mov rsi, [rbx]
    test rsi, rsi
    jz .seeded
    mov rdx, [rbx + 8]
    lea rdi, [KNOWN]
    mov ecx, 1
    call pol_set_put
    add rbx, 16
    jmp .first
.seeded:
    mov qword [NEXT], 0             ; row offset into targets
    ; every "$name" in the target words, and in the values found for them
.target:
    mov rax, [NEXT]
    cmp rax, [targets + SEGS.words + BUF.len]
    jae .collect
    add qword [NEXT], STR_size
    add rax, [targets + SEGS.words + BUF.ptr]
    mov rcx, [rax]
    mov [WORD], rcx
    mov rcx, [rax + 8]
    mov [WEND], rcx
    mov qword [WPOS], 0
.dollar:
    mov rcx, [WPOS]
    cmp rcx, [WEND]
    jae .target
    mov rsi, [WORD]
    inc qword [WPOS]
    cmp byte [rsi + rcx], '$'
    jne .dollar
    ; the name after it
    inc rcx
    xor r8d, r8d                    ; braces
    cmp rcx, [WEND]
    jae .no
    cmp byte [rsi + rcx], '{'
    jne .vname
    mov r8d, 1
    inc rcx
.vname:
    mov r12, rcx                    ; start
.vchar:
    cmp rcx, [WEND]
    jae .vend
    mov al, [rsi + rcx]
    push rcx
    mov ecx, 1
    call alnum
    pop rcx
    jz .vend
    inc rcx
    jmp .vchar
.vend:
    cmp rcx, r12
    je .no
    movzx eax, byte [rsi + r12]
    sub al, '0'
    cmp al, 10
    jb .no
    test r8d, r8d
    jz .named
    cmp rcx, [WEND]
    jae .no
    cmp byte [rsi + rcx], '}'
    jne .no
.named:
    lea rax, [rsi + r12]
    mov [VAR], rax
    sub rcx, r12
    mov [VLEN], rcx
    lea rdi, [KNOWN]
    mov rsi, rax
    mov rdx, rcx
    mov ecx, 1
    call pol_set_put
    test eax, eax
    jz .dollar
    cmp qword [KNOWN], 64
    ja .no
    ; every place that sets it must be `x=value`, `x=$(mktemp -d)` or `for x in a b`
    mov rax, [targets + SEGS.words + BUF.len]
    mov [BEFORE], rax
    mov rdi, [VAR]
    mov rsi, [VLEN]
    LSTR rdx, rcx, "="
    CAT rdi, rsi, rdx, rcx, qword 0, qword 0
    mov [PREFIX], rax
    mov [PLEN], rdx
    mov qword [FROM], 0
    mov qword [FOUND], 0
.assign:
    mov rdi, [CMD]
    add rdi, [FROM]
    mov rsi, [CLEN]
    sub rsi, [FROM]
    mov rdx, [PREFIX]
    mov rcx, [PLEN]
    call str_find
    test rax, rax
    js .in_words
    add rax, [FROM]                 ; at
    mov rcx, rax
    add rax, [PLEN]
    mov [FROM], rax
    test rcx, rcx
    jz .value
    mov rsi, [CMD]
    mov al, [rsi + rcx - 1]
    mov [CHAR], rax
    mov ecx, 1
    call alnum
    jnz .assign
.value:
    mov r12, [CMD]
    mov r13, r12
    add r13, [CLEN]
    add r12, [FROM]
.quotes:
    cmp r12, r13
    jae .mktemp
    cmp byte [r12], '"'
    jne .mktemp
    inc r12
    jmp .quotes
.mktemp:
    mov rdi, r12
    mov rsi, r13
    sub rsi, r12
    LSTR rdx, rcx, "$(mktemp -d)"
    call str_starts
    test eax, eax
    jz .cut
    add r12, 12
.cut:
    mov r14, r12
.stopat:
    cmp r14, r13
    jae .valued
    cmp byte [r14], ';'
    je .valued
    mov rdi, r14
    mov rsi, r13
    sub rsi, r14
    call pol_space
    test eax, eax
    jnz .valued
    inc r14
    jmp .stopat
.valued:
    mov rax, [FROM]
    sub rax, [PLEN]
    test rax, rax
    jz .bad
    mov rsi, [CMD]
    cmp byte [rsi + rax - 1], '{'
    je .no
.bad:
    mov rdi, r12
    mov rsi, r14
    sub rsi, r12
    call substitutes
    test eax, eax
    jnz .no
    cmp r12, r14
    je .assign
    cmp byte [r12], '('
    je .no
    jmp .assign
.in_words:
    mov qword [SEGI], 0
.segment:
    mov rax, [SEGI]
    cmp rax, [segs + SEGS.segs + BUF.len]
    jae .assigned
    add qword [SEGI], 16
    add rax, [segs + SEGS.segs + BUF.ptr]
    mov rbx, [rax]                  ; row
    mov r15, [rax + 8]              ; end
    mov [ROW], rbx                  ; first of the segment
.each:
    cmp rbx, r15
    jae .segment
    mov rax, [segs + SEGS.words + BUF.ptr]
    mov r12, [rax + rbx]
    mov r13, [rax + rbx + 8]
    add rbx, STR_size
    mov rdi, r12
    mov rsi, r13
    mov rdx, [PREFIX]
    mov rcx, [PLEN]
    call str_starts
    test eax, eax
    jz .forloop
    add r12, [PLEN]
    sub r13, [PLEN]
    ; drop the first "$(mktemp -d)", then no substitution and no line break may be left
    mov rdi, r12
    mov rsi, r13
    LSTR rdx, rcx, "$(mktemp -d)"
    call str_find
    test rax, rax
    js .whole
    mov r14, rax
    mov rsi, r14
    lea rdx, [r12 + r14 + 12]
    mov rcx, r13
    sub rcx, r14
    sub rcx, 12
    CAT r12, rsi, rdx, rcx, qword 0, qword 0
    mov r12, rax
    mov r13, rdx
.whole:
    mov rdi, r12
    mov rsi, r13
    call substitutes
    test eax, eax
    jnz .no
    mov rdi, r12
    mov rsi, r13
    mov dl, 10
    call str_find_byte
    test rax, rax
    jns .no
    mov rdi, r12
    mov rsi, r13
    call split_value
    test eax, eax
    jz .no
    mov qword [FOUND], 1            ; an empty value sets it too
    jmp .each
.forloop:
    mov rdi, r12
    mov rsi, r13
    mov rdx, [VAR]
    mov rcx, [VLEN]
    call str_eq
    test eax, eax
    jz .forms
    ; `for x in a b`
    lea rax, [rbx - STR_size]
    cmp rax, [ROW]
    je .no
    mov rax, [segs + SEGS.words + BUF.ptr]
    mov rdi, [rax + rbx - 32]
    mov rsi, [rax + rbx - 24]
    ISWORD rdi, rsi, "for"
    jz .no
    cmp rbx, r15
    jae .no
    mov rax, [segs + SEGS.words + BUF.ptr]
    mov rdi, [rax + rbx]
    mov rsi, [rax + rbx + 8]
    ISWORD rdi, rsi, "in"
    jz .no
    lea rax, [rbx + STR_size]
    cmp rax, r15
    jae .no
    mov r14, rax
    mov qword [FOUND], 1
.items:
    cmp r14, r15
    jae .each
    mov rax, [segs + SEGS.words + BUF.ptr]
    mov rdi, [rax + r14]
    mov rsi, [rax + r14 + 8]
    add r14, STR_size
    call target_row
    jmp .items
.forms:
%macro FORM 1
    mov rdi, [VAR]
    mov rsi, [VLEN]
    LSTR rdx, rcx, %1
    CAT rdi, rsi, rdx, rcx, qword 0, qword 0
    mov rcx, rdx
    mov rdx, rax
    mov rdi, r12
    mov rsi, r13
    call pol_has
    jnz .no
%endmacro
    FORM ":="
    FORM "+="
    FORM "["
    jmp .each
.assigned:
    cmp qword [FOUND], 0
    je .no
    ; no value may run a command
    mov rbx, [BEFORE]
.values:
    cmp rbx, [targets + SEGS.words + BUF.len]
    jae .dollar
    mov rax, [targets + SEGS.words + BUF.ptr]
    mov r12, [rax + rbx]
    mov r13, [rax + rbx + 8]
    add rbx, STR_size
    mov rdi, r12
    mov rsi, r13
    call substitutes
    test eax, eax
    jnz .no
    mov rdi, r12
    mov rsi, r13
    mov dl, 10
    call str_find_byte
    test rax, rax
    jns .no
    jmp .values
.collect:
    ; the words of the targets, as shell_words gives them
    mov qword [changed], 0
    mov qword [changed + 8], 0
    lea rdi, [targets]             ; (the caller builds [words] again afterwards)
    call shell_words
    xor ebx, ebx
.put:
    cmp rbx, [words + BUF.len]
    jae .yes
    mov rax, [words + BUF.ptr]
    mov rsi, [rax + rbx]
    mov rdx, [rax + rbx + 8]
    add rbx, STR_size
    lea rdi, [changed]
    mov ecx, 1
    call pol_set_put
    jmp .put
.yes:
    mov eax, 1
    LEAVE
.no:
    xor eax, eax
    LEAVE
%undef CMD
%undef CLEN
%undef KNOWN
%undef NEXT
%undef SEGI
%undef VAR
%undef VLEN
%undef WORD
%undef BEFORE
%undef FROM
%undef PREFIX
%undef PLEN
%undef WPOS
%undef WEND
%undef ROW
%undef CHAR
%undef REDIR
%undef FOUND

; ---- the check ----

; real: one budgeted, cached resolution of symbolic links.  in rdi, rsi = absolute path
; out rax, rdx, or rax = 0 when the budget is spent
PRIV real
    ENTER
    mov r12, rdi
    mov r13, rsi
    lea rdi, [reals]
    mov rsi, r12
    mov rdx, r13
    call pol_set_find
    test rax, rax
    jz .miss
    mov rax, [rax]
    mov rdx, [rax + 8]
    mov rax, [rax]
    LEAVE
.miss:
    cmp qword [budget], 0
    je .spent
    dec qword [budget]
    mov rdi, r12
    mov rsi, r13
    call pol_real
    mov rdi, rax
    mov rsi, rdx
    call pol_dup
    mov r14, rax
    mov r15, rdx
    mov edi, STR_size
    call pol_alloc
    mov rbx, rax
    mov [rbx], r14
    mov [rbx + 8], r15
    mov rdi, r12
    mov rsi, r13
    call pol_dup
    lea rdi, [reals]
    mov rsi, rax
    mov rcx, rbx
    call pol_set_put
    mov rax, r14
    mov rdx, r15
    LEAVE
.spent:
    xor eax, eax
    xor edx, edx
    LEAVE

; expand_home: "~" and "~/x" are below the home folder.  in rdi, rsi     out rax, rdx
PRIV expand_home
    ENTER
    mov r12, rdi
    mov r13, rsi
    test rsi, rsi
    jz .same
    cmp byte [rdi], '~'
    jne .same
    cmp rsi, 1
    je .home
    cmp byte [rdi + 1], '/'
    jne .same
.home:
    call env_home
    test rax, rax
    js .same
    test rdx, rdx
    jz .same
    lea r14, [r12 + 1]
    lea r15, [r13 - 1]
.slashes:                           ; join: the rest is relative
    test r15, r15
    jz .join
    cmp byte [r14], '/'
    jne .join
    inc r14
    dec r15
    jmp .slashes
.join:
    lea rdi, [pol_tmp]
    mov rsi, rax
    mov rcx, r14
    mov r8, r15
    call path_join
    LEAVE
.same:
    mov rax, r12
    mov rdx, r13
    LEAVE

; lexical: path_input::resolve: an absolute path with "." and ".." removed by text
; in  rdi, rsi = base; rdx, rcx = path      out rax, rdx
PRIV lexical
    mov r8, rcx
    mov rcx, rdx
    mov rdx, rsi
    mov rsi, rdi
    lea rdi, [pol_tmp]
    jmp path_resolve

; resolve: a word as the files it can name from a folder: by text, and physically (".."
; after following links).  in rdi, rsi = base; rdx, rcx = word; r8 = 2 STR slots
; out eax = how many (1 or 2), or -1 when the budget is spent
PRIV resolve
    ENTER 80
    mov [L(0)], r8
    mov [L(8)], rdi
    mov [L(16)], rsi
    mov rdi, rdx
    mov rsi, rcx
    call expand_home
    mov r12, rax                    ; expanded
    mov r13, rdx
    mov rdi, [L(8)]
    mov rsi, [L(16)]
    mov rdx, r12
    mov rcx, r13
    call lexical
    mov rdi, rax
    mov rsi, rdx
    call real
    test rax, rax
    jz .spent
    mov rbx, [L(0)]
    mov [rbx], rax
    mov [rbx + 8], rdx
    ; a ".." part?
    xor r14d, r14d                  ; start of a part
    xor ecx, ecx
.seg:
    cmp rcx, r13
    je .seg_end
    cmp byte [r12 + rcx], '/'
    je .seg_end
    inc rcx
    jmp .seg
.seg_end:
    mov rax, rcx
    sub rax, r14
    cmp rax, 2
    jne .seg_next
    cmp word [r12 + r14], '..'
    je .physical
.seg_next:
    inc rcx
    mov r14, rcx
    cmp rcx, r13
    jbe .seg
    mov eax, 1
    LEAVE
.physical:
    mov r14, [L(8)]                 ; physical
    mov r15, [L(16)]
    xor ebx, ebx
    test r13, r13
    jz .walked
    cmp byte [r12], '/'
    jne .part
    LSTR rax, rdx, "/"
    mov r14, rax
    mov r15, rdx
.part:
    cmp rbx, r13
    jae .walked
    mov rax, rbx
.to:
    cmp rax, r13
    jae .got
    cmp byte [r12 + rax], '/'
    je .got
    inc rax
    jmp .to
.got:
    mov rcx, rax
    sub rcx, rbx                    ; length
    lea r8, [r12 + rbx]
    lea rbx, [rax + 1]
    test rcx, rcx
    jz .part
    cmp rcx, 1
    jne .parent
    cmp byte [r8], '.'
    je .part
.parent:
    cmp rcx, 2
    jne .name
    cmp word [r8], '..'
    jne .name
    mov rdi, r14
    mov rsi, r15
    call real
    test rax, rax
    jz .spent
    mov r14, rax
    mov r15, rdx
    mov rdi, rax
    mov rsi, rdx
    call path_dir
    test rdx, rdx
    jz .part
    cmp byte [r14], '/'
    jne .part
    mov r14, rax
    mov r15, rdx
    jmp .part
.name:
    lea rdi, [pol_tmp]
    mov rsi, r14
    mov rdx, r15
    xchg rcx, r8
    call path_join
    mov r14, rax
    mov r15, rdx
    jmp .part
.walked:
    mov rdi, r14
    mov rsi, r15
    call real
    test rax, rax
    jz .spent
    mov r14, rax
    mov r15, rdx
    mov rbx, [L(0)]
    mov rdi, [rbx]
    mov rsi, [rbx + 8]
    mov rdx, rax
    mov rcx, r15
    call str_eq
    test eax, eax
    mov eax, 1
    jnz .out
    mov [rbx + 16], r14
    mov [rbx + 24], r15
    mov eax, 2
.out:
    LEAVE
.spent:
    mov rax, -1
    LEAVE

; set by find_dirs: a target known only at run time, or too much to look up
section .bss
unknown_dir:  resq 1
unknown_one:  resq 1
spent:        resq 1
section .text

; cd_target: one folder a command changes to.  in rdi, rsi = word, edx = named by a flag
PRIV cd_target
    ENTER 64
    mov r14, rdx
    call substitute
    mov r12, rax
    mov r13, rdx
    mov rdi, rax
    mov rsi, rdx
    call pol_first_dynamic
    test rax, rax
    js .known
    test r14, r14
    jz .unknown
    mov qword [unknown_one], 1
    LEAVE
.unknown:
    mov qword [unknown_dir], 1
    LEAVE
.known:
    mov rdi, r12
    mov rsi, r13
    call expand_home
    mov r12, rax
    mov r13, rdx
    ; from every folder so far
    mov r14, [dirs + BUF.len]
    xor ebx, ebx
.from:
    cmp rbx, r14
    jae .out
    mov rax, [dirs + BUF.ptr]
    mov rdi, [rax + rbx]
    mov rsi, [rax + rbx + 8]
    add rbx, STR_size
    mov rdx, r12
    mov rcx, r13
    call lexical
    mov rdi, rax
    mov rsi, rdx
    call real
    test rax, rax
    jz .spent
    mov [L(0)], rax
    mov [L(8)], rdx
    lea rdi, [dirs]
    mov rsi, rax
    call has_row
    test eax, eax
    jnz .from
    cmp qword [dirs + BUF.len], MAX_DIRS * STR_size
    jae .spent
    lea rdi, [dirs]
    mov rsi, [L(0)]
    mov rdx, [L(8)]
    call buf_str
    jmp .from
.spent:
    mov qword [spent], 1
.out:
    LEAVE

; has_row: is rsi, rdx a row of the BUF of STR at rdi?
PRIV has_row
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

; find_dirs: the folder of the tool and every `cd`, `-C` and `--directory` target
PRIV find_dirs
    ENTER 32
    xor r14d, r14d                  ; segment offset
.segment:
    cmp r14, [segs + SEGS.segs + BUF.len]
    jae .out
    mov rax, [segs + SEGS.segs + BUF.ptr]
    mov rbx, [rax + r14]
    mov r15, [rax + r14 + 8]
    add r14, 16
    mov [L(0)], rbx                 ; first
.word:
    cmp rbx, r15
    jae .segment
    cmp qword [spent], 0
    jne .out
    mov rax, [segs + SEGS.words + BUF.ptr]
    mov r12, [rax + rbx]
    mov r13, [rax + rbx + 8]
    add rbx, STR_size
    ISWORD r12, r13, "cd|pushd|Set-Location"
    jnz .cd
    ISWORD r12, r13, "sl"
    jz .flags
    cmp qword [powershell], 0
    jne .cd
    lea rax, [rbx - STR_size]
    cmp rax, [L(0)]
    je .cd
.flags:
    ISWORD r12, r13, "-C|--chdir|--directory"
    jz .joined
    cmp rbx, r15
    jae .word
    mov rax, [segs + SEGS.words + BUF.ptr]
    mov rdi, [rax + rbx]
    mov rsi, [rax + rbx + 8]
    mov edx, 1
    call cd_target
    jmp .word
.joined:
%macro PREFIXED 2
    mov rdi, r12
    mov rsi, r13
    LSTR rdx, rcx, %1
    call str_starts
    test eax, eax
    jz %%no
    lea rdi, [r12 + %2]
    lea rsi, [r13 - %2]
    mov edx, 1
    call cd_target
    jmp .word
%%no:
%endmacro
    PREFIXED "--chdir=", 8
    PREFIXED "--directory=", 12
    PREFIXED "-C", 2
    jmp .word
.cd:
    ; `cd -` goes to the folder before
    mov r12, rbx
.dash:
    cmp r12, r15
    jae .plain
    mov rax, [segs + SEGS.words + BUF.ptr]
    mov rdi, [rax + r12]
    mov rsi, [rax + r12 + 8]
    add r12, STR_size
    ISWORD rdi, rsi, "-"
    jz .dash
    LSTR rdi, rsi, "$OLDPWD"
    xor edx, edx
    call cd_target
    jmp .word
.plain:
    mov r12, rbx
.first:
    cmp r12, r15
    jae .bare
    mov rax, [segs + SEGS.words + BUF.ptr]
    mov rdi, [rax + r12]
    mov rsi, [rax + r12 + 8]
    add r12, STR_size
    test rsi, rsi
    jz .go
    cmp byte [rdi], '-'
    je .first
.go:
    xor edx, edx
    call cd_target
    jmp .word
.bare:                              ; a bare `cd` goes home
    lea rax, [rbx - STR_size]
    cmp rax, [L(0)]
    jne .word
    LSTR rdi, rsi, "~"
    xor edx, edx
    call cd_target
    jmp .word
.out:
    LEAVE

; literal_hint: does a word hint at a credential file?  in rdi, rsi      out eax
PRIV literal_hint
    ENTER
    call pol_lower
    mov r12, rax
    mov r13, rdx
    lea rbx, [hint_words]
.next:
    mov rdx, [rbx]
    xor eax, eax
    test rdx, rdx
    jz .out
    mov rcx, [rbx + 8]
    mov rdi, r12
    mov rsi, r13
    call pol_has
    jnz .out
    add rbx, 16
    jmp .next
.out:
    LEAVE

; names_wallet: do the words of the command speak of a wallet?  in rdi, rsi = command
PRIV names_wallet
    ENTER 48
    mov [L(0)], rdi
    mov [L(8)], rsi
    xor ebx, ebx
.word:
    xor eax, eax
    cmp rbx, [words + BUF.len]
    jae .out
    mov rax, [words + BUF.ptr]
    mov rdi, [rax + rbx]
    mov rsi, [rax + rbx + 8]
    add rbx, STR_size
    call pol_lower
    mov r12, rax
    mov r13, rdx
    xor r14d, r14d                  ; position
    xor r15d, r15d                  ; start of a part
.ch:
    cmp r14, r13
    jae .part
    mov al, [r12 + r14]
    xor ecx, ecx
    call alnum
    jz .part
    inc r14
    jmp .ch
.part:
    lea rdi, [r12 + r15]
    mov rsi, r14
    sub rsi, r15
    ISWORD rdi, rsi, "wallet|reader|timp"
    jnz .yes
    ISWORD rdi, rsi, "proxy"
    jz .next
    mov rdi, [L(0)]
    mov rsi, [L(8)]
    HAS rdi, rsi, ".token"
    jnz .yes
.next:
    inc r14
    mov r15, r14
    cmp r14, r13
    jbe .ch
    jmp .word
.yes:
    mov eax, 1
.out:
    LEAVE

; glob_at: offset of the first of * ? [  in rdi, rsi     out rax, or -1
PRIV glob_at
    xor eax, eax
.next:
    cmp rax, rsi
    jae .none
    mov cl, [rdi + rax]
    cmp cl, '*'
    je .out
    cmp cl, '?'
    je .out
    cmp cl, '['
    je .out
    inc rax
    jmp .next
.none:
    mov rax, -1
.out:
    ret

; glob_reaches: does an entry of a folder whose name matches resolve to a credential file?
; in  rdi, rsi = folder; rdx, rcx = name pattern     out eax = 1 / 0, or -1 budget spent
PRIV glob_reaches
    ENTER 80
    mov r12, rdi
    mov r13, rsi
    mov [L(0)], rdx
    mov [L(8)], rcx
    cmp qword [budget], 0
    je .spent
    dec qword [budget]
    lea rdi, [pol_tmp]
    mov rsi, r12
    mov rdx, r13
    call dir_list
    test rax, rax
    js .no
    mov r14, rax                    ; entries
    mov r15, rdx                    ; left
    xor ebx, ebx                    ; number
.entry:
    test r15, r15
    jz .no
    test rbx, rbx
    jz .match
    test rbx, ENTRIES - 1
    jnz .match
    cmp qword [budget], 0
    je .spent
    dec qword [budget]
.match:
    inc rbx
    dec r15
    mov rdi, [L(0)]
    mov rsi, [L(8)]
    mov rdx, [r14 + DIRENT.ptr]
    mov rcx, [r14 + DIRENT.len]
    mov r8d, GLOB_SHELL
    call pol_glob
    test eax, eax
    jz .next
    lea rdi, [pol_tmp]
    mov rsi, r12
    mov rdx, r13
    mov rcx, [r14 + DIRENT.ptr]
    mov r8, [r14 + DIRENT.len]
    call path_join
    mov rdi, rax
    mov rsi, rdx
    call real
    test rax, rax
    jz .spent
    mov rdi, rax
    mov rsi, rdx
    call pol_store_file
    test eax, eax
    jnz .out
.next:
    add r14, DIRENT_size
    jmp .entry
.no:
    xor eax, eax
.out:
    LEAVE
.spent:
    mov eax, -1
    LEAVE

; scan: out eax = SCAN_*.  in rdi, rsi = command; rdx, rcx = the folder of the tool
PRIV scan
    ENTER 288
%define CMD L(0)
%define CLEN L(8)
%define RECURSIVE L(16)
%define HAVE_CHANGED L(24)
%define WALLET L(32)
%define STORE L(40)
%define VHINT L(48)
%define WIDX L(56)
%define WPTR L(64)
%define WLEN L(72)
%define DIRI L(80)
%define HINT L(88)
%define DPART L(96)
%define DPLEN L(104)
%define WALKED L(112)
%define BRACE L(120)         ; BUF
%define BIDX L(144)
%define GAT L(152)
%define RES L(160)           ; 2 STR
%define NRES L(192)
%define RIDX L(200)
%define BPTR L(208)
%define BLEN L(216)
%define CUT L(224)
%define REST L(232)
%define RLEN L(240)
%define PATTERN L(248)
%define PATLEN L(256)
%define FIDX L(264)
    mov [CMD], rdi
    mov [CLEN], rsi
    xor eax, eax
    mov [STORE], rax
    mov [VHINT], rax
    mov [BRACE], rax
    mov [BRACE + 8], rax
    mov [BRACE + 16], rax
    mov qword [budget], SHELL_BUDGET
    mov [unknown_dir], rax
    mov [unknown_one], rax
    mov [spent], rax
    mov [reals], rax
    mov [reals + 8], rax
    mov [segs + SEGS.words + BUF.len], rax
    mov [segs + SEGS.segs + BUF.len], rax
    mov qword [dirs + BUF.len], 0
    mov rsi, rdx
    mov rdx, rcx
    lea rdi, [dirs]
    call buf_str
    mov rdi, [CMD]
    mov rsi, [CLEN]
    mov rdx, [powershell]
    mov ecx, 1
    lea r8, [segs]
    call pol_segments
    mov rdi, [CMD]
    mov rsi, [CLEN]
    mov rdx, [powershell]
    xor ecx, ecx
    lea r8, [segs]
    call pol_segments
    call find_dirs
    cmp qword [spent], 0
    jne .gaveup
    lea rdi, [segs]
    xor esi, esi
    call walks_any
    mov [RECURSIVE], rax
    mov qword [HAVE_CHANGED], 0
    test eax, eax
    jz .words
    cmp qword [powershell], 0
    jne .words
    cmp qword [unknown_dir], 0
    jne .words
    mov rdi, [CMD]
    mov rsi, [CLEN]
    call changed_folders
    mov [HAVE_CHANGED], rax
.words:
    lea rdi, [segs]
    call shell_words
    mov rdi, [CMD]
    mov rsi, [CLEN]
    call names_wallet
    mov [WALLET], rax
    mov qword [WIDX], 0
.word:
    mov rax, [WIDX]
    cmp rax, [words + BUF.len]
    jae .done
    add qword [WIDX], STR_size
    add rax, [words + BUF.ptr]
    mov rdi, [rax]
    mov rsi, [rax + 8]
    mov [WPTR], rdi
    mov [WLEN], rsi
    mov dl, '$'
    call str_find_byte
    test rax, rax
    jns .dynamic
    mov rdi, [WPTR]
    mov rsi, [WLEN]
    mov dl, '`'
    call str_find_byte
    test rax, rax
    js .literal
    ; a name built at run time: the folder before it is literal
.dynamic:
    mov rdi, [WPTR]
    mov rsi, [WLEN]
    call pol_first_dynamic
    test rax, rax
    jns .prefix
    mov rax, [WLEN]
.prefix:
    mov rcx, rax
.back:
    test rcx, rcx
    jz .dir_part
    mov rsi, [WPTR]
    cmp byte [rsi + rcx - 1], '/'
    je .dir_part
    dec rcx
    jmp .back
.dir_part:
    mov [DPLEN], rcx
    mov rax, [WPTR]
    mov [DPART], rax
    mov rdi, [WPTR]
    mov rsi, [WLEN]
    call literal_hint
    mov [HINT], rax
    mov rax, [unknown_dir]
    or rax, [unknown_one]
    jz .each_dir
    cmp qword [HINT], 0
    je .each_dir
    mov rdi, [WPTR]
    mov rsi, [WLEN]
    mov rdx, [WALLET]
    call pol_could_cred
    test eax, eax
    jnz .reaches
.each_dir:
    mov qword [DIRI], 0
.ddir:
    mov rax, [DIRI]
    cmp rax, [dirs + BUF.len]
    jae .dyn_done
    add qword [DIRI], STR_size
    add rax, [dirs + BUF.ptr]
    mov rdi, [rax]
    mov rsi, [rax + 8]
    mov rdx, [DPART]
    mov rcx, [DPLEN]
    test rcx, rcx
    jnz .with
    LSTR rdx, rcx, "."
.with:
    lea r8, [RES]
    call resolve
    test rax, rax
    js .gaveup
    mov [NRES], rax
    cmp qword [DPLEN], 0
    jne .holds
    cmp qword [HINT], 0
    je .ddir
.holds:
    mov rdi, [RES]
    mov rsi, [RES + 8]
    call pol_store_dir
    test eax, eax
    jnz .reaches
    cmp qword [NRES], 2
    jb .ddir
    mov rdi, [RES + 16]
    mov rsi, [RES + 24]
    call pol_store_dir
    test eax, eax
    jnz .reaches
    jmp .ddir
.dyn_done:
    mov rax, [HINT]
    or [VHINT], rax
    mov rdi, [WPTR]
    mov rsi, [WLEN]
    call glob_at
    test rax, rax
    js .word
    mov qword [VHINT], 1
    jmp .word
.literal:
    mov qword [WALKED], 0
    cmp qword [RECURSIVE], 0
    je .braces
    cmp qword [HAVE_CHANGED], 0
    je .walked
    lea rdi, [changed]
    mov rsi, [WPTR]
    mov rdx, [WLEN]
    call pol_set_find
    test rax, rax
    jz .braces
.walked:
    mov qword [WALKED], 1
.braces:
    mov qword [BRACE + 8], 0
    mov rdi, [WPTR]
    mov rsi, [WLEN]
    lea rdx, [BRACE]
    call pol_braces
    test eax, eax
    jz .gaveup
    mov qword [BIDX], 0
.brace:
    mov rax, [BIDX]
    cmp rax, [BRACE + 8]
    jae .word
    add qword [BIDX], STR_size
    add rax, [BRACE]
    mov rdi, [rax]
    mov rsi, [rax + 8]
    mov [BPTR], rdi
    mov [BLEN], rsi
    ; in a folder only the shell knows, a credential name is enough
    mov r14, rdi
    mov r15, rsi
    mov dl, '/'
    call pol_tail
    mov r12, rax                    ; name
    mov r13, rdx
    cmp qword [unknown_dir], 0
    jne .named
    cmp qword [unknown_one], 0
    je .globbing
    cmp r13, r15
    jne .globbing                   ; it has a folder
.named:
    mov rdi, r12
    mov rsi, r13
    call pol_cred_name
    test eax, eax
    jz .globbing
    mov rdi, r14
    mov rsi, r15
    call pol_wallet_folder
    test eax, eax
    jnz .reaches
    mov rdi, r12
    mov rsi, r13
    call pol_wallet_name
    test eax, eax
    jz .reaches
.globbing:
    mov rdi, r14
    mov rsi, r15
    call glob_at
    mov [GAT], rax
    mov qword [DIRI], 0
.bdir:
    mov rax, [DIRI]
    cmp rax, [dirs + BUF.len]
    jae .brace
    add qword [DIRI], STR_size
    add rax, [dirs + BUF.ptr]
    mov r12, [rax]                  ; base
    mov r13, [rax + 8]
    cmp qword [GAT], 0
    jge .glob
    mov rdi, r12
    mov rsi, r13
    mov rdx, [BPTR]
    mov rcx, [BLEN]
    lea r8, [RES]
    call resolve
    test rax, rax
    js .gaveup
    mov [NRES], rax
    mov qword [RIDX], 0
.resolved:
    mov rax, [RIDX]
    cmp rax, [NRES]
    jae .bdir
    inc qword [RIDX]
    shl rax, 4
    mov r12, [RES + rax]
    mov r13, [RES + rax + 8]
    mov rdi, r12
    mov rsi, r13
    call pol_store_file
    test eax, eax
    jnz .reaches
    mov rdi, r12
    mov rsi, r13
    call pol_store_dir
    test eax, eax
    jz .walk
    mov qword [STORE], 1
.walk:
    cmp qword [WALKED], 0
    je .resolved
    mov rdi, r12
    mov rsi, r13
    call pol_store_reaches
    test eax, eax
    jnz .reaches
    jmp .resolved
.glob:
    ; the literal folder, then the rest against the credential files and the entries
    mov rcx, [GAT]
    mov rsi, [BPTR]
.cut:
    test rcx, rcx
    jz .nocut
    dec rcx
    cmp byte [rsi + rcx], '/'
    jne .cut
    mov qword [CUT], 1
    lea rdx, [rsi + rcx + 1]
    mov [REST], rdx
    mov rax, [BLEN]
    sub rax, rcx
    dec rax
    mov [RLEN], rax
    mov rdx, rsi
    inc rcx                         ; folder keeps its "/"
    jmp .folder
.nocut:
    mov qword [CUT], 0
    mov [REST], rsi
    mov rax, [BLEN]
    mov [RLEN], rax
    LSTR rdx, rcx, "."
.folder:
    mov rdi, r12
    mov rsi, r13
    lea r8, [RES]
    call resolve
    test rax, rax
    js .gaveup
    mov [NRES], rax
    mov qword [RIDX], 0
.folders:
    mov rax, [RIDX]
    cmp rax, [NRES]
    jae .bdir
    inc qword [RIDX]
    shl rax, 4
    mov r12, [RES + rax]
    mov r13, [RES + rax + 8]
    cmp qword [CUT], 0
    je .match
    mov rdi, r12
    mov rsi, r13
    call pol_store_dir
    test eax, eax
    jnz .reaches
.match:
    mov rdi, r12
    mov rsi, r13
    call pol_glob_lit
    mov rdi, rax
    mov rsi, rdx
    mov dl, '/'
    call pol_trim_end
    mov r14, rax
    mov r15, rdx
    LSTR rdx, rcx, "/"
    CAT r14, r15, rdx, rcx, qword [REST], qword [RLEN]
    mov [PATTERN], rax
    mov [PATLEN], rdx
    mov rdi, rax
    mov rsi, rdx
    call pol_glob_valid
    test eax, eax
    jz .folders
    mov qword [FIDX], 0
.file:
    mov rax, [FIDX]
    cmp rax, [tool_cred_list + BUF.len]
    jae .entries
    add qword [FIDX], STR_size
    add rax, [tool_cred_list + BUF.ptr]
    mov rdi, [PATTERN]
    mov rsi, [PATLEN]
    mov rdx, [rax]
    mov rcx, [rax + 8]
    mov r8d, GLOB_SHELL
    call pol_glob
    test eax, eax
    jnz .reaches
    jmp .file
.entries:
    mov rdi, [REST]
    mov rsi, [RLEN]
    mov dl, '/'
    call str_find_byte
    test rax, rax
    jns .folders
    mov rdi, [REST]
    mov rsi, [RLEN]
    call pol_glob_valid
    test eax, eax
    jz .folders
    mov rdi, r12
    mov rsi, r13
    mov rdx, [REST]
    mov rcx, [RLEN]
    call glob_reaches
    cmp eax, -1
    je .gaveup
    test eax, eax
    jnz .reaches
    jmp .folders
.done:
    ; the folder in one word and a variable-built credential name in another
    mov ebx, SCAN_CLEAN
    cmp qword [STORE], 0
    je .out
    cmp qword [VHINT], 0
    je .out
.reaches:
    mov ebx, SCAN_REACHES
    jmp .out
.gaveup:
    mov ebx, SCAN_GAVEUP
.out:
    lea rdi, [BRACE]
    call buf_free
    mov eax, ebx
    LEAVE

; risky: may a command the checker gave up on reach a credential?  in rdi, rsi = command
PRIV risky
    ENTER
    mov r14, rdi
    mov r15, rsi
    call pol_lower
    mov r12, rax
    mov r13, rdx
    ; two dots name the parent folder; PowerShell is left suspicious of any
    cmp qword [powershell], 0
    je .dots
    HAS r12, r13, ".."
    jnz .yes
    jmp .words
.dots:
    xor ecx, ecx
    xor edx, edx                    ; length of the run
.dot:
    cmp rcx, r13
    jae .run_end
    cmp byte [r12 + rcx], '.'
    jne .run_end
    inc edx
    inc rcx
    jmp .dot
.run_end:
    cmp edx, 2
    je .yes
    xor edx, edx
    inc rcx
    cmp rcx, r13
    jb .dot
.words:
    lea rbx, [risky_words]
.next:
    mov rdx, [rbx]
    test rdx, rdx
    jz .dirname
    mov rcx, [rbx + 8]
    mov rdi, r12
    mov rsi, r13
    call pol_has
    jnz .yes
    add rbx, 16
    jmp .next
.dirname:
    cmp qword [tool_cred_roots + BUF.len], 0
    je .no
    mov rax, [tool_cred_roots + BUF.ptr]
    mov rdi, [rax]
    mov rsi, [rax + 8]
    mov dl, '/'
    call pol_tail
    test rdx, rdx
    jz .no
    mov rdi, rax
    mov rsi, rdx
    call pol_lower
    mov rcx, rdx
    mov rdx, rax
    mov rdi, r12
    mov rsi, r13
    call pol_has
    jnz .yes
.no:
    xor eax, eax
    LEAVE
.yes:
    mov eax, 1
    LEAVE

; pol_shell_check: does a command reach the credential files? The caller has filled the
; lists with tool_cred_store.
; in  rdi, rsi = command, edx = powershell      out rax, rdx = why it is refused, or 0
FUNC pol_shell_check
    ENTER 32
    mov r12, rdi
    mov r13, rsi
    mov [powershell], rdx
    mov rdx, [pol + POL.cwd + STR.ptr]
    mov rcx, [pol + POL.cwd + STR.len]
    call scan
    cmp eax, SCAN_REACHES
    je .reaches
    cmp eax, SCAN_CLEAN
    je .clean
    mov rdi, r12
    mov rsi, r13
    call risky
    test eax, eax
    jz .clean
    LSTR rax, rdx, "the credential store (the command is too complex to check and mentions credentials)"
    LEAVE
.reaches:
    LSTR rax, rdx, "the credential store"
    LEAVE
.clean:
    xor eax, eax
    xor edx, edx
    LEAVE
