; Module "policy": permission rules: reading them and matching a call (permissions.rs
; PermissionRule, path_rule_matches, path_arguments, normalize_lexical_path).
%include "src/policy.inc"

section .bss
alignb 8
call_stub:  resb TOOLCALL_size      ; what tool_resolve needs: an arena and the folder
paths:      resb BUF_size           ; rows {ptr, len, given as text}
braces_a:   resb BUF_size           ; the alternatives of a pattern

section .rodata
align 8
list_keys:
%macro KEY 1
    [section .rodata.str]
%%s: db %1
%%e:
    __SECT__
    dq %%s, %%e - %%s
%endmacro
    KEY "path"
    KEY "local_path"
    KEY "image_path"
    KEY "start_image"
    KEY "end_image"
    KEY "paths"
    KEY "reference_images"
    KEY "reference_videos"
rule_keys:
    KEY "tool"
    KEY "path"
    KEY "command"
    KEY "reason"
    KEY "description"
    KEY "comment"

section .text

; trimmed_str: the trimmed text of a string node.  in rdi = node
; out rax, rdx; 0, 0 when it is not a string or nothing is left
PRIV trimmed_str
    sub rsp, 8
    call json_str
    test rax, rax
    jz .none
    mov rdi, rax
    mov rsi, rdx
    call str_trim_js
    test rdx, rdx
    jnz .out
.none:
    xor eax, eax
    xor edx, edx
.out:
    add rsp, 8
    ret

; pol_rule_from: a `deny` or `ask` entry.  in rdi = node, rsi = PRULE* (zeroed)
; out eax = 1, 0 when it is neither a tool name nor an object
FUNC pol_rule_from
    ENTER
    mov r12, rdi
    mov r13, rsi
    call trimmed_str
    test rax, rax
    jz .object
    mov [r13 + PRULE.tool + STR.ptr], rax
    mov [r13 + PRULE.tool + STR.len], rdx
    jmp .yes
.object:
    mov rdi, r12
    call json_type
    cmp eax, JT_OBJ
    jne .no
    xor ebx, ebx
.field:
    mov rdi, r12
    lea rax, [rule_keys]
    mov rsi, [rax + rbx]
    mov rdx, [rax + rbx + 8]
    call json_get
    mov rdi, rax
    call trimmed_str
    mov [r13 + rbx], rax
    mov [r13 + rbx + 8], rdx
    add ebx, 16
    cmp ebx, PRULE_size
    jb .field
    cmp qword [r13 + PRULE.tool + STR.ptr], 0
    jne .yes
    LSTR rax, rdx, "*"
    mov [r13 + PRULE.tool + STR.ptr], rax
    mov [r13 + PRULE.tool + STR.len], rdx
.yes:
    mov eax, 1
    LEAVE
.no:
    xor eax, eax
    LEAVE

; pol_rule_allow_from: an `allow` entry, only when every part of it is understood.
; in / out as pol_rule_from
FUNC pol_rule_allow_from
    ENTER
    mov r12, rdi
    mov r13, rsi
    call json_type
    cmp eax, JT_STR
    je .take
    cmp eax, JT_OBJ
    jne .no
    mov rdi, r12
    call json_first
    mov rbx, rax
    xor r14d, r14d                  ; names tool, path or command
.member:
    test rbx, rbx
    jz .seen
    xor r15d, r15d
.key:
    lea rax, [rule_keys]
    mov rdi, [rbx + JN.key]
    mov rsi, [rbx + JN.klen]
    mov rdx, [rax + r15]
    mov rcx, [rax + r15 + 8]
    call str_eq
    test eax, eax
    jnz .known
    add r15d, 16
    cmp r15d, 6 * 16
    jb .key
    jmp .no
.known:
    cmp r15d, 3 * 16
    jae .next                       ; reason, description, comment
    mov r14d, 1
    mov rdi, rbx
    call trimmed_str
    test rax, rax
    jz .no
.next:
    mov rbx, [rbx + JN.next]
    jmp .member
.seen:
    test r14d, r14d
    jz .no
.take:
    mov rdi, r12
    mov rsi, r13
    call pol_rule_from
    LEAVE
.no:
    xor eax, eax
    LEAVE

; pol_cwd_call: the TOOLCALL for tool_resolve.  out rax
FUNC pol_cwd_call
    lea rax, [pol_tmp]
    mov [call_stub + TOOLCALL.arena], rax
    mov rax, [pol + POL.cwd + STR.ptr]
    mov [call_stub + TOOLCALL.cwd + STR.ptr], rax
    mov rax, [pol + POL.cwd + STR.len]
    mov [call_stub + TOOLCALL.cwd + STR.len], rax
    lea rax, [call_stub]
    ret

; pol_resolve: the file that a path of a call names.  in rdi, rsi = name
; out rax, rdx = absolute path, or rax < 0
FUNC pol_resolve
    push rdi
    push rsi
    sub rsp, 8
    call pol_cwd_call
    add rsp, 8
    mov rdi, rax
    pop rdx
    pop rsi
    jmp tool_resolve

; pol_real: symbolic links followed (permissions.rs real_path).  in rdi, rsi = absolute
; path      out rax, rdx (arena_tmp)
FUNC pol_real
    jmp tool_real_path

; pol_under: what follows a folder in a path.  in rdi, rsi = path; rdx, rcx = folder
; out rax, rdx = the rest, rdx = 0 when the path is not below it
FUNC pol_under
    ENTER
    mov r12, rdi
    mov r13, rsi
    mov r14, rdx
    mov r15, rcx
    call str_starts
    test eax, eax
    jz .no
    cmp r15, r13
    jae .no
    test r15, r15
    jz .no
    cmp byte [r14 + r15 - 1], '/'
    je .rest
    cmp byte [r12 + r15], '/'
    jne .no
    inc r15
.rest:
    lea rax, [r12 + r15]
    mov rdx, r13
    sub rdx, r15
    LEAVE
.no:
    xor eax, eax
    xor edx, edx
    LEAVE

; pol_normalize: "//", "." and ".." removed by text, "\" read as "/" (normalize_lexical_path)
; in  rdi, rsi = path       out rax, rdx
FUNC pol_normalize
    ENTER
    call str_trim_js
    mov r12, rax
    mov r13, rdx
    lea rdi, [rdx + 2]
    call pol_alloc
    mov r14, rax                    ; result
    mov rbx, rax                    ; end of it
    test r13, r13
    jz .done
    mov al, [r12]
    xor r15d, r15d                  ; starts with a slash
    cmp al, '/'
    je .slash
    cmp al, '\'
    jne .parts
.slash:
    mov r15d, 1
    mov byte [rbx], '/'
    inc rbx
    inc r14                         ; the parts begin after it
.parts:
    xor ecx, ecx                    ; position
.part:
    cmp rcx, r13
    jae .finish
    mov r8, rcx                     ; start of the part
.scan:
    cmp rcx, r13
    jae .have
    cmp byte [r12 + rcx], '/'
    je .have
    cmp byte [r12 + rcx], '\'
    je .have
    inc rcx
    jmp .scan
.have:
    mov rdx, rcx
    sub rdx, r8
    inc rcx
    test rdx, rdx
    jz .part
    cmp rdx, 1
    jne .dots
    cmp byte [r12 + r8], '.'
    je .part
.dots:
    cmp rdx, 2
    jne .add
    cmp word [r12 + r8], '..'
    jne .add
    cmp rbx, r14
    je .nothing
    ; drop the last part unless it is ".."
    mov rax, rbx
.back:
    cmp rax, r14
    je .at
    cmp byte [rax - 1], '/'
    je .at
    dec rax
    jmp .back
.at:
    mov rsi, rbx
    sub rsi, rax
    cmp rsi, 2
    jne .pop
    cmp word [rax], '..'
    je .nothing
.pop:
    mov rbx, rax
    cmp rbx, r14
    je .part
    dec rbx
    jmp .part
.nothing:
    test r15d, r15d
    jnz .part
.add:
    cmp rbx, r14
    je .first
    mov byte [rbx], '/'
    inc rbx
.first:
    mov rdi, rbx
    lea rsi, [r12 + r8]
    add rbx, rdx
    mov r9, rcx
    call mem_copy
    mov rcx, r9
    jmp .part
.finish:
    sub r14, r15
.done:
    mov rax, r14
    mov rdx, rbx
    sub rdx, r14
    LEAVE

; add_path: a row of [paths] for a value.  in rdi = node
PRIV add_path
    ENTER 32
    mov rbx, rdi
    call json_type
    cmp eax, JT_STR
    je .text
    cmp eax, JT_NUM
    je .number
    cmp eax, JT_BOOL
    jne .out
    LSTR rax, rdx, "true"
    cmp byte [rbx + JN.flag], 0
    jne .dumped
    LSTR rax, rdx, "false"
    jmp .dumped
.number:
    xor eax, eax
    mov [L(0)], rax
    mov [L(8)], rax
    mov [L(16)], rax
    lea rdi, [L(0)]
    mov rsi, rbx
    call json_write
    lea rdi, [pol_tmp]
    lea rsi, [L(0)]
    call buf_dup
    mov r12, rax
    mov r13, rdx
    lea rdi, [L(0)]
    call buf_free
    mov rax, r12
    mov rdx, r13
.dumped:
    xor ebx, ebx
    jmp .row
.text:
    mov rax, [rbx + JN.ptr]
    mov rdx, [rbx + JN.len]
    mov ebx, 1
.row:
    mov [L(0)], rax
    mov [L(8)], rdx
    mov [L(16)], rbx
    lea rdi, [paths]
    lea rsi, [L(0)]
    mov edx, 24
    call buf_append
.out:
    LEAVE

; pol_each_path: every file a call names.  in rdi = arguments      out rax = BUF* of rows of
; three qwords: pointer, length, 1 when it was given as text
FUNC pol_each_path
    ENTER
    mov r12, rdi
    mov qword [paths + BUF.len], 0
    JGET r12, "path"
    mov rdi, rax
    call json_type
    test eax, eax
    jnz .first
    JGET r12, "file_path"
    jmp .add
.first:
    JGET r12, "path"
.add:
    mov rdi, rax
    call add_path
    xor ebx, ebx                    ; key
.key:
    add ebx, 16
    mov rdi, r12
    lea rax, [list_keys]
    mov rsi, [rax + rbx]
    mov rdx, [rax + rbx + 8]
    call json_get
    cmp ebx, 5 * 16
    jae .list
    mov rdi, rax
    call add_path
    jmp .key
.list:
    mov rdi, rax
    mov r13, rax
    call json_type
    cmp eax, JT_ARR
    je .members
    cmp eax, JT_OBJ
    jne .next_key
.members:
    mov rdi, r13
    call json_first
    mov r13, rax
.member:
    test r13, r13
    jz .next_key
    mov rdi, r13
    call add_path
    mov r13, [r13 + JN.next]
    jmp .member
.next_key:
    cmp ebx, 7 * 16
    jb .key
    lea rax, [paths]
    LEAVE

; alternatives: the pattern and, unless this is an `allow` rule, what its braces give.
; in  rdi, rsi = pattern, edx = allow   out [braces_a] = STR rows
PRIV alternatives
    ENTER
    mov r12, rdi
    mov r13, rsi
    mov r14d, edx
    mov qword [braces_a + BUF.len], 0
    lea rdi, [braces_a]
    mov rsi, r12
    mov rdx, r13
    call buf_str
    test r14d, r14d
    jnz .out
    mov rdi, r12
    mov rsi, r13
    lea rdx, [braces_a]
    call pol_braces
    test eax, eax
    jnz .out
    mov qword [braces_a + BUF.len], STR_size
.out:
    LEAVE

; pattern_forms: a rule's path as two absolute patterns, the lexical and the real one.
; in  rdi, rsi = pattern; rdx, rcx = lexical folder; r8 = result of 4 qwords
PRIV pattern_forms
    ENTER 112
    mov [L(0)], r8                  ; result
    mov [L(8)], rdx                 ; folder
    mov [L(16)], rcx
    mov r12, rdi
    mov r13, rsi
    test rsi, rsi
    jz .expanded
    cmp byte [r12], '~'
    jne .expanded
    mov rdx, r13
    mov rsi, r12
    lea rdi, [pol_tmp]
    call path_from_input
    test rax, rax
    js .expanded
    mov r12, rax
    mov r13, rdx
.expanded:
    ; base (BUF at L(24)) and the parts that are left (BUF at L(48))
    xor eax, eax
%assign i 24
%rep 6
    mov [L(i)], rax
%assign i i+8
%endrep
    test r13, r13
    jz .relative
    cmp byte [r12], '/'
    je .root
.relative:
    lea rdi, [L(24)]
    mov rsi, [L(8)]
    mov rdx, [L(16)]
    call buf_append
    jmp .parts
.root:
    lea rdi, [L(24)]
    mov esi, '/'
    call buf_byte
.parts:
    xor ebx, ebx
.part:
    cmp rbx, r13
    jae .joined
    lea rdi, [r12 + rbx]
    mov rsi, r13
    sub rsi, rbx
    mov dl, '/'
    call str_find_byte
    mov r14, rax
    test rax, rax
    jns .have
    mov r14, r13
    sub r14, rbx
.have:
    lea r15, [r12 + rbx]            ; the part, r14 bytes
    lea rbx, [rbx + r14 + 1]
    test r14, r14
    jz .part
    cmp r14, 1
    jne .two
    cmp byte [r15], '.'
    je .part
.two:
    cmp r14, 2
    jne .name
    cmp word [r15], '..'
    jne .name
    cmp qword [L(56)], 0            ; rest.pop(), else base.pop()
    je .pop_base
    lea rdi, [L(48)]
    call pop_part
    jmp .part
.pop_base:
    lea rdi, [L(24)]
    call pop_part
    cmp qword [L(32)], 0
    jne .part
    mov rax, [L(24)]
    cmp byte [rax], '/'
    jne .part
    mov qword [L(32)], 1
    jmp .part
.name:
    cmp qword [L(56)], 0
    je .first
    lea rdi, [L(48)]
    mov esi, '/'
    call buf_byte
.first:
    lea rdi, [L(48)]
    mov rsi, r15
    mov rdx, r14
    call buf_append
    jmp .part
.joined:
    lea rdi, [pol_tmp]
    lea rsi, [L(24)]
    call buf_dup
    mov [L(72)], rax                ; base
    mov [L(80)], rdx
    lea rdi, [pol_tmp]
    lea rsi, [L(48)]
    call buf_dup
    mov r12, rax                    ; rest
    mov r13, rdx
    lea rdi, [L(24)]
    call buf_free
    lea rdi, [L(48)]
    call buf_free
    ; lexical = join(literal base, rest)
    mov rdi, [L(72)]
    mov rsi, [L(80)]
    call pol_glob_lit
    mov rdi, rax
    mov rsi, rdx
    mov rdx, r12
    mov rcx, r13
    call join_form
    mov rbx, [L(0)]
    mov [rbx], rax
    mov [rbx + 8], rdx
    ; where the first wildcard is, the rest is the tail
    mov r14, r13                    ; literal length
    xor r15d, r15d                  ; tail start
    mov r15, r13
    xor ecx, ecx
.wild:
    cmp rcx, r13
    jae .split
    mov al, [r12 + rcx]
    cmp al, '*'
    je .cut
    cmp al, '?'
    je .cut
    cmp al, '['
    je .cut
    inc rcx
    jmp .wild
.cut:
    xor r14d, r14d
    xor r15d, r15d
.slash:
    test rcx, rcx
    jz .split
    dec rcx
    cmp byte [r12 + rcx], '/'
    jne .slash
    mov r14, rcx
    lea r15, [rcx + 1]
.split:
    ; real = join(literal real(base / literal), tail)
    lea rdi, [pol_tmp]
    mov rsi, [L(72)]
    mov rdx, [L(80)]
    mov rcx, r12
    mov r8, r14
    call path_join
    mov rdi, rax
    mov rsi, rdx
    call pol_real
    mov rdi, rax
    mov rsi, rdx
    call pol_glob_lit
    mov rdi, rax
    mov rsi, rdx
    lea rcx, [r13]
    sub rcx, r15
    lea rdx, [r12 + r15]
    call join_form
    mov [rbx + 16], rax
    mov [rbx + 24], rdx
    LEAVE

; pop_part: drop the last part of a path in a BUF.  in rdi = BUF*
PRIV pop_part
    mov rax, [rdi + BUF.ptr]
    mov rcx, [rdi + BUF.len]
.back:
    test rcx, rcx
    jz .done
    dec rcx
    cmp byte [rax + rcx], '/'
    jne .back
.done:
    mov [rdi + BUF.len], rcx
    ret

; join_form: the folder, then "/" and the tail when there is one.
; in  rdi, rsi = folder; rdx, rcx = tail        out rax, rdx
PRIV join_form
    ENTER 16
    mov [L(0)], rdi
    mov [L(8)], rsi
    mov r12, rdx
    mov r13, rcx
    test rcx, rcx
    jz .folder
    mov dl, '/'
    call pol_trim_end
    mov r14, rax
    mov r15, rdx
    LSTR rdx, rcx, "/"
    CAT r14, r15, rdx, rcx, r12, r13
    LEAVE
.folder:
    mov rax, rdi
    mov rdx, rsi
    LEAVE

; path_matches: does a rule's path pattern cover a path argument of a tool?
; in  rdi, rsi = tool; rdx, rcx = pattern; r8, r9 = raw path; [allow_now]   out eax
PRIV path_matches
    ENTER 240
%define TOOL L(0)
%define PAT L(16)
%define RAW L(32)
%define LEX L(48)
%define REAL L(64)
%define FORMS L(80)          ; lexical and real pattern
%define LCWD L(112)
%define RCWD L(128)
%define OPENED L(144)
%define OREAL L(160)
    mov [TOOL], rdi
    mov [TOOL + 8], rsi
    mov [PAT], rdx
    mov [PAT + 8], rcx
    mov [RAW], r8
    mov [RAW + 8], r9
    ; escapes: a `..` part, or an encoded file: URL
    mov r12, r8
    mov r13, r9
    test r13, r13
    jz .esc_no
    cmp byte [r12], '@'
    jne .url
    inc r12
    dec r13
.url:
    mov rdi, r12
    mov rsi, r13
    call pol_lower
    mov rdi, rax
    mov rsi, rdx
    LSTR rdx, rcx, "file:"
    call str_starts
    test eax, eax
    jz .dotdot
    mov rdi, r12
    mov rsi, r13
    mov dl, '%'
    call str_find_byte
    test rax, rax
    jns .esc_yes
.dotdot:
    xor ebx, ebx                    ; start of a part
    xor ecx, ecx
.seg:
    cmp rcx, r13
    je .seg_end
    cmp byte [r12 + rcx], '/'
    je .seg_end
    cmp byte [r12 + rcx], '\'
    je .seg_end
    inc rcx
    jmp .seg
.seg_end:
    mov rax, rcx
    sub rax, rbx
    cmp rax, 2
    jne .seg_next
    cmp word [r12 + rbx], '..'
    je .esc_yes
.seg_next:
    inc rcx
    mov rbx, rcx
    cmp rcx, r13
    jbe .seg
.esc_no:
    xor r14d, r14d
    jmp .escaped
.esc_yes:
    mov r14d, 1
.escaped:                           ; r14d = escapes
    cmp byte [allow_now], 0
    je .resolve
    test r14d, r14d
    jnz .no
    mov rdi, [PAT]
    mov rsi, [PAT + 8]
    ISWORD rdi, rsi, "*|**"
    jnz .yes
.resolve:
    mov rdi, [RAW]
    mov rsi, [RAW + 8]
    call pol_resolve
    test rax, rax
    jns .resolved
    cmp byte [allow_now], 0
    jne .no
    mov rdi, [PAT]
    mov rsi, [PAT + 8]
    mov rdx, [RAW]
    mov rcx, [RAW + 8]
    call pol_match_text
    jmp .out
.resolved:
    mov [LEX], rax
    mov [LEX + 8], rdx
    lea rdi, [pol_tmp]
    mov rsi, [pol + POL.cwd + STR.ptr]
    mov rdx, [pol + POL.cwd + STR.len]
    LSTR rcx, r8, "."
    call path_resolve
    mov [LCWD], rax
    mov [LCWD + 8], rdx
    mov rdi, [LEX]
    mov rsi, [LEX + 8]
    call pol_real
    mov [REAL], rax
    mov [REAL + 8], rdx
    mov rdi, [LCWD]
    mov rsi, [LCWD + 8]
    call pol_real
    mov [RCWD], rax
    mov [RCWD + 8], rdx
    mov rdi, [PAT]
    mov rsi, [PAT + 8]
    mov rdx, [LCWD]
    mov rcx, [LCWD + 8]
    lea r8, [FORMS]
    call pattern_forms
    cmp byte [allow_now], 0
    je .strict
    mov rdi, [FORMS]
    mov rsi, [FORMS + 8]
    mov rdx, [LEX]
    mov rcx, [LEX + 8]
    call pol_match_text
    test eax, eax
    jz .out
    mov rdi, [FORMS + 16]
    mov rsi, [FORMS + 24]
    mov rdx, [REAL]
    mov rcx, [REAL + 8]
    call pol_match_text
    jmp .out
.strict:
    mov rdi, [PAT]
    mov rsi, [PAT + 8]
    mov rdx, [RAW]
    mov rcx, [RAW + 8]
    call pol_match_text
    test eax, eax
    jnz .out
    mov rdi, [LEX]
    mov rsi, [LEX + 8]
    call .one
    test eax, eax
    jnz .out
    mov rdi, [REAL]
    mov rsi, [REAL + 8]
    call .one
    test eax, eax
    jnz .out
    ; `read` also opens other spellings of a missing name
    mov rdi, [TOOL]
    mov rsi, [TOOL + 8]
    ISWORD rdi, rsi, "read"
    jz .no
    call pol_cwd_call
    mov rdi, rax
    mov rsi, [RAW]
    mov rdx, [RAW + 8]
    call tool_read_path
    test rax, rax
    js .no
    mov [OPENED], rax
    mov [OPENED + 8], rdx
    mov rdi, rax
    mov rsi, rdx
    mov rdx, [LEX]
    mov rcx, [LEX + 8]
    call str_eq
    test eax, eax
    jnz .no
    mov rdi, [OPENED]
    mov rsi, [OPENED + 8]
    call .one
    test eax, eax
    jnz .out
    mov rdi, [OPENED]
    mov rsi, [OPENED + 8]
    call pol_real
    mov rdi, rax
    mov rsi, rdx
    call .one
    jmp .out
.yes:
    mov eax, 1
    jmp .out
.no:
    xor eax, eax
.out:
    LEAVE
; one path form against both patterns and, when below the folder, the pattern as written
.one:
    push r12
    push r13
    sub rsp, 8
    mov r12, rdi
    mov r13, rsi
    xor ebx, ebx
.base:
    mov rdi, r12
    mov rsi, r13
    mov rdx, [LCWD + rbx]
    mov rcx, [LCWD + rbx + 8]
    call pol_under
    test rdx, rdx
    jz .base_next
    mov rcx, rdx
    mov rdx, rax
    mov rdi, [PAT]
    mov rsi, [PAT + 8]
    call pol_match_text
    test eax, eax
    jnz .one_out
.base_next:
    add ebx, 16
    cmp ebx, 32
    jb .base
    mov rdi, [FORMS]
    mov rsi, [FORMS + 8]
    mov rdx, r12
    mov rcx, r13
    call pol_match_text
    test eax, eax
    jnz .one_out
    mov rdi, [FORMS + 16]
    mov rsi, [FORMS + 24]
    mov rdx, r12
    mov rcx, r13
    call pol_match_text
.one_out:
    add rsp, 8
    pop r13
    pop r12
    ret

section .bss
allow_now:  resb 1
section .text

; pol_rule_matches: does a rule cover a call?
; in  rdi = PRULE*, rsi, rdx = tool, rcx = arguments, r8d = 1 for an `allow` rule
; out eax = 1 / 0
FUNC pol_rule_matches
    ENTER 96
%define TNAME L(0)
%define ARGS_N L(16)
%define SHELLS L(24)
%define IDX L(32)
%define CAND L(40)
%define ROWS L(48)
    mov r12, rdi
    mov [TNAME], rsi
    mov [TNAME + 8], rdx
    mov [ARGS_N], rcx
    mov [allow_now], r8b
    ; a `deny` or `ask` rule for the shell also covers starting a background command
    mov qword [SHELLS], 0
    test r8d, r8d
    jnz .tool
    ISWORD rsi, rdx, "background_shell"
    jz .tool
    JSTR [ARGS_N], "action"
    test rax, rax
    jz .tool
    mov rdi, rax
    mov rsi, rdx
    call str_trim_js
    mov rdi, rax
    mov rsi, rdx
    LSTR rdx, rcx, "start"
    call str_eq_ci
    mov [SHELLS], rax
.tool:
    mov rdi, [r12 + PRULE.tool + STR.ptr]
    mov rsi, [r12 + PRULE.tool + STR.len]
    movzx edx, byte [allow_now]
    call alternatives
    xor ebx, ebx
.alt:
    cmp rbx, [braces_a + BUF.len]
    jae .no
    mov rax, [braces_a + BUF.ptr]
    mov r14, [rax + rbx]
    mov r15, [rax + rbx + 8]
    add rbx, STR_size
    mov rdi, r14
    mov rsi, r15
    mov rdx, [TNAME]
    mov rcx, [TNAME + 8]
    call pol_match_text
    test eax, eax
    jnz .path
    cmp qword [SHELLS], 0
    je .alt
    mov rdi, r14
    mov rsi, r15
    LSTR rdx, rcx, "bash"
    call pol_match_text
    test eax, eax
    jnz .path
    mov rdi, r14
    mov rsi, r15
    LSTR rdx, rcx, "powershell"
    call pol_match_text
    test eax, eax
    jz .alt
.path:
    cmp qword [r12 + PRULE.path + STR.ptr], 0
    je .command
    cmp byte [allow_now], 0
    je .paths
    ; a shell or agent never opens `path`: a path rule must not approve it
    JGET [ARGS_N], "command"
    mov rdi, rax
    call json_type
    cmp eax, JT_STR
    je .no
    mov rdi, [TNAME]
    mov rsi, [TNAME + 8]
    ISWORD rdi, rsi, "bash|powershell|background_shell|subagent|workflow|delegate_external_agent"
    jnz .no
.paths:
    mov rdi, [ARGS_N]
    call pol_each_path
    ; matching a pattern may list the paths again, so copy them
    lea rdi, [pol_tmp]
    lea rsi, [paths]
    call buf_dup
    mov [ROWS], rax
    mov [ROWS + 8], rdx
    cmp byte [allow_now], 0
    je .any
    test rdx, rdx
    jz .no
.any:
    mov qword [IDX], 0
.cand:
    mov rax, [IDX]
    cmp rax, [ROWS + 8]
    jae .all
    add qword [IDX], 24
    add rax, [ROWS]
    mov [CAND], rax
    call .covers
    cmp byte [allow_now], 0
    je .any_one
    test eax, eax
    jz .no                          ; `allow` must cover every one
    jmp .cand
.any_one:
    test eax, eax
    jnz .command                    ; `deny` and `ask` need one
    jmp .cand
.all:
    cmp byte [allow_now], 0
    je .no
.command:
    cmp qword [r12 + PRULE.command + STR.ptr], 0
    je .yes
    JSTR [ARGS_N], "command"
    test rax, rax
    jz .no
    mov rdi, rax
    mov rsi, rdx
    call str_trim_js
    test rdx, rdx
    jz .no
    mov rdi, [r12 + PRULE.command + STR.ptr]
    mov rsi, [r12 + PRULE.command + STR.len]
    mov rcx, rdx
    mov rdx, rax
    call pol_match_text
    LEAVE
.yes:
    mov eax, 1
    LEAVE
.no:
    xor eax, eax
    LEAVE
; does the pattern (or one of its brace words) cover the candidate?
.covers:
    push r13
    mov r13, [CAND]
    cmp qword [r13 + 16], 0
    jne .given
    cmp byte [allow_now], 0
    jne .covers_no                  ; only a path given as text can be approved
.given:
    cmp qword [r13 + 8], 0
    je .covers_no
    mov rdi, [r12 + PRULE.path + STR.ptr]
    mov rsi, [r12 + PRULE.path + STR.len]
    movzx edx, byte [allow_now]
    call alternatives
    xor ebx, ebx
.covers_alt:
    cmp rbx, [braces_a + BUF.len]
    jae .covers_no
    mov rax, [braces_a + BUF.ptr]
    mov rdx, [rax + rbx]
    mov rcx, [rax + rbx + 8]
    add rbx, STR_size
    mov rdi, [TNAME]
    mov rsi, [TNAME + 8]
    mov r8, [r13]
    mov r9, [r13 + 8]
    push rbx
    call path_matches
    pop rbx
    test eax, eax
    jz .covers_alt
    jmp .covers_out
.covers_no:
    xor eax, eax
.covers_out:
    pop r13
    ret
