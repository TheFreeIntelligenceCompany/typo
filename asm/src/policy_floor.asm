; Module "policy": the hard safety floor (permissions.rs destructive_violation,
; credential_violation_in): destructive commands and direct access to credentials.
%include "src/policy.inc"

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
pol_cred_files:   NAMES "auth.json", "secrets.json", "credentials.json", "byo-credentials.json", "pending-login.json", "oauth.json", "oauth.json.migrated"
pol_wallet_files: NAMES "wallet.key", "wallet.db", "wallet.db-wal", "wallet.db-shm", "wallet.db-journal", "reader.key", "wallet.reader.key", "proxy.token", "timp-proxy.token", "timp-proxy.json"
pol_cred_dirs:    NAMES ".typo/agent", ".pi/agent", ".free-pi/agent", ".typo/timp", ".timp"
path_keys:        NAMES "path", "file_path", "directory", "dir", "cwd", "local_path", "image_path", "start_image", "end_image"
fetch_patterns:   NAMES "<(curl ", "<(wget ", "<( curl ", "<( wget ", `-c "$(curl `, `-c "$(wget `, `eval "$(curl `, `eval "$(wget `, "eval $(curl ", "eval $(wget ", "eval `curl ", "eval `wget "

section .text

; ---- names of credential files ----

; in_names: rdi, rsi = text, rdx = NAMES table    out eax = 1 when one equals it (no case)
PRIV in_names
    ENTER
    mov r12, rdi
    mov r13, rsi
    mov rbx, rdx
.next:
    mov rdx, [rbx]
    xor eax, eax
    test rdx, rdx
    jz .out
    mov rcx, [rbx + 8]
    mov rdi, r12
    mov rsi, r13
    call str_eq_ci
    add rbx, 16
    test eax, eax
    jz .next
.out:
    LEAVE

FUNC pol_wallet_name
    lea rdx, [pol_wallet_files]
    jmp in_names

; pol_cred_name: credential_filename.  in rdi, rsi = file name      out eax
FUNC pol_cred_name
    ENTER
    mov r12, rdi
    mov r13, rsi
    lea rdx, [pol_cred_files]
    call in_names
    test eax, eax
    jnz .out
    mov rdi, r12
    mov rsi, r13
    call pol_wallet_name
    test eax, eax
    jnz .out
    mov rdi, r12
    mov rsi, r13
    call tool_drive_name
.out:
    LEAVE

; first_dynamic: offset of the first of * ? [ { $ `, else -1.  in rdi, rsi  out rax
FUNC pol_first_dynamic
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
    cmp cl, '{'
    je .out
    cmp cl, '$'
    je .out
    cmp cl, '`'
    je .out
    inc rax
    jmp .next
.none:
    mov rax, -1
.out:
    ret

; pol_wallet_folder: may_be_wallet_folder.  in rdi, rsi = word     out eax
FUNC pol_wallet_folder
    ENTER
    mov r12, rdi
    mov r13, rsi
    mov dl, '/'
    call pol_tail
    cmp rdx, r13
    je .yes                         ; no folder part
    mov rsi, r13
    sub rsi, rdx
    dec rsi                         ; the folder
    mov rdi, r12
    mov dl, '/'
    call pol_tail
    mov r14, rax
    mov r15, rdx
    mov rdi, rax
    mov rsi, rdx
    call pol_first_dynamic
    test rax, rax
    jns .yes
    mov rdi, r14
    mov rsi, r15
    call pol_lower
    test rdx, rdx
    jz .yes
    ISWORD rax, rdx, ".|..|timp|.timp"
    LEAVE
.yes:
    mov eax, 1
    LEAVE

; in_name: al a letter, digit or "_"?  ZF clear then (eax = 1)
%macro IN_NAME 1
    mov al, %1
    call is_in_name
%endmacro
PRIV is_in_name
    lea ecx, [rax - '0']
    cmp cl, 10
    jb .yes
    cmp al, '_'
    je .yes
    or al, 0x20
    lea ecx, [rax - 'a']
    cmp cl, 26
    jb .yes
    xor eax, eax
    ret
.yes:
    mov eax, 1
    ret

; pol_names_folder: does lower-case text name the folder as a whole path part?
; in  rdi, rsi = text; rdx, rcx = folder    out eax
FUNC pol_names_folder
    ENTER 16
    mov r12, rdi
    mov r13, rsi
    mov r14, rdx
    mov r15, rcx
    xor ebx, ebx                    ; where to look from
    test rcx, rcx
    jz .no
.find:
    mov rdi, r12
    add rdi, rbx
    mov rsi, r13
    sub rsi, rbx
    mov rdx, r14
    mov rcx, r15
    call str_find
    test rax, rax
    js .no
    add rbx, rax                    ; match
    ; root = what is before, without the trailing name characters
    mov rdx, rbx
.root:
    test rdx, rdx
    jz .rooted
    IN_NAME [r12 + rdx - 1]
    test eax, eax
    jz .rooted
    dec rdx
    jmp .root
.rooted:
    cmp byte [r14], '.'
    jne .starts
    test rdx, rdx
    jz .bare
    mov al, [r12 + rdx - 1]
    cmp al, '$'
    je .starts
    cmp al, '-'
    jne .bare
    lea rcx, [rdx + 1]
    cmp rbx, rcx
    je .starts
.bare:
    cmp rbx, rdx                    ; nothing was trimmed
    jne .again
    test rdx, rdx
    jz .starts
    mov al, [r12 + rdx - 1]
    cmp al, '-'
    je .again
    cmp al, '.'
    je .again
.starts:
    lea rcx, [rbx + r15]
    cmp rcx, r13
    jae .yes
    mov al, [r12 + rcx]
    cmp al, '-'
    je .again
    cmp al, '.'
    je .again
    IN_NAME al
    test eax, eax
    jz .yes
.again:
    add rbx, r15                    ; matches do not overlap
    cmp rbx, r13
    jb .find
.no:
    xor eax, eax
    LEAVE
.yes:
    mov eax, 1
    LEAVE

; pol_could_cred: could_be_credential_name: may a word built from variables name a
; credential file?  in rdi, rsi = word, edx = the command names a wallet     out eax
FUNC pol_could_cred
    ENTER 16
    mov r12, rdi
    mov r13, rsi
    mov [L(0)], rdx
    mov dl, '/'
    call pol_tail
    mov r14, rax
    mov r15, rdx
    lea rdi, [rdx + 1]
    call pol_alloc
    mov rbx, rax                    ; pattern
    mov rdi, rax
    xor ecx, ecx
.next:
    cmp rcx, r15
    jae .built
    mov al, [r14 + rcx]
    inc rcx
    cmp al, '$'
    je .dollar
    cmp al, '`'
    je .tick
    stosb
    jmp .next
.tick:
    mov dl, '`'
    jmp .until
.dollar:
    cmp rcx, r15
    jae .star
    cmp byte [r14 + rcx], '{'
    jne .plain
    mov dl, '}'
.until:
    cmp rcx, r15
    jae .star
    mov al, [r14 + rcx]
    inc rcx
    cmp al, dl
    jne .until
    jmp .star
.plain:
    cmp rcx, r15
    jae .star
    mov al, [r14 + rcx]
    call is_in_name_keep
    jz .star
    inc rcx
    jmp .plain
.star:
    mov al, '*'
    stosb
    jmp .next
.built:
    mov r14, rbx                    ; pattern
    mov r15, rdi
    sub r15, rbx
    mov rdi, rbx
    mov rsi, r15
    call pol_glob_valid
    test eax, eax
    jz .out
    ; a part of the name before the ending
    mov rdi, r14
    mov rsi, r15
.dot:
    test rsi, rsi
    jz .nostem
    dec rsi
    cmp byte [rdi + rsi], '.'
    jne .dot
.stem:
    test rsi, rsi
    jz .nostem
    dec rsi
    mov al, [rdi + rsi]
    cmp al, '_'
    je .stem
    call is_in_name_keep
    jz .stem
    mov qword [L(0)], 1
.nostem:
    lea rbx, [pol_cred_files]
    call .table
    jnz .yes
    cmp qword [L(0)], 0
    je .drive
    mov rdi, r12
    mov rsi, r13
    call pol_wallet_folder
    test eax, eax
    jz .drive
    lea rbx, [pol_wallet_files]
    call .table
    jnz .yes
.drive:
    LSTR rdx, rcx, "agent-drive-0.json"
    mov rdi, r14
    mov rsi, r15
    mov r8d, 4                      ; no case
    call pol_glob
    LEAVE
.yes:
    mov eax, 1
.out:
    LEAVE
; does the pattern match a name of the table at rbx?  ZF clear when it does
.table:
    sub rsp, 8
.row:
    mov rdx, [rbx]
    xor eax, eax
    test rdx, rdx
    jz .row_out
    mov rcx, [rbx + 8]
    mov rdi, r14
    mov rsi, r15
    mov r8d, 4
    call pol_glob
    add rbx, 16
    test eax, eax
    jz .row
.row_out:
    add rsp, 8
    test eax, eax
    ret

; is al a name character?  ZF clear when it is; keeps rcx, rdi, rsi
PRIV is_in_name_keep
    push rcx
    call is_in_name
    pop rcx
    test eax, eax
    ret

; ---- destructive commands ----

; strip_token: quotes removed everywhere, then ( ) ` from both ends.
; in  rdi, rsi = word       out rax, rdx (pol_tmp)
PRIV strip_token
    ENTER
    mov r12, rdi
    mov r13, rsi
    lea rdi, [rsi + 1]
    call pol_alloc
    mov r14, rax
    mov rdi, rax
    xor ecx, ecx
.next:
    cmp rcx, r13
    jae .built
    mov al, [r12 + rcx]
    inc rcx
    cmp al, '"'
    je .next
    cmp al, 0x27
    je .next
    stosb
    jmp .next
.built:
    mov r15, rdi                    ; end
.front:
    cmp r14, r15
    jae .done
    mov al, [r14]
    cmp al, '('
    je .f
    cmp al, ')'
    je .f
    cmp al, '`'
    jne .back
.f:
    inc r14
    jmp .front
.back:
    mov al, [r15 - 1]
    cmp al, '('
    je .b
    cmp al, ')'
    je .b
    cmp al, '`'
    jne .done
.b:
    dec r15
    cmp r15, r14
    ja .back
.done:
    mov rax, r14
    mov rdx, r15
    sub rdx, r14
    LEAVE

; dangerous_rm: in rdi, rsi = command       out rax, rdx = what it deletes, or rax = 0
PRIV dangerous_rm
    ENTER 112
    %define SEG L(0)
    %define SLEN L(8)
    %define HOME L(16)
    %define HLEN L(24)
    %define TOK L(32)           ; BUF of STR
    %define IDX L(56)
    %define REC L(64)
    %define DASH L(72)
    %define TGT L(80)           ; offset of the next argument looked at
    mov r12, rdi
    lea r13, [rdi + rsi]            ; end
    xor eax, eax
    mov [HOME], rax
    mov [HLEN], rax
    mov [TOK], rax
    mov [TOK + 8], rax
    mov [TOK + 16], rax
    call env_home
    test rax, rax
    js .segments
    test rdx, rdx
    jz .segments
    mov rdi, rax
    mov rsi, rdx
    call pol_lower
    xor ecx, ecx
.slashes:
    cmp rcx, rdx
    jae .trim
    cmp byte [rax + rcx], '\'
    jne .s
    mov byte [rax + rcx], '/'
.s:
    inc rcx
    jmp .slashes
.trim:
    mov rdi, rax
    mov rsi, rdx
    mov dl, '/'
    call pol_trim_end
    mov [HOME], rax
    mov [HLEN], rdx
.segments:
    cmp r12, r13
    jae .none
    mov r14, r12
.seg:
    cmp r14, r13
    jae .cut
    mov al, [r14]
    cmp al, ';'
    je .cut
    cmp al, 10
    je .cut
    cmp al, '|'
    je .cut
    cmp al, '&'
    je .cut
    inc r14
    jmp .seg
.cut:
    mov [SEG], r12
    mov rax, r14
    sub rax, r12
    mov [SLEN], rax
    lea r12, [r14 + 1]
    mov qword [TOK + 8], 0
.tok:
    mov rdi, [SEG]
    mov rsi, [SLEN]
    call pol_word
    mov [SEG], rdi
    mov [SLEN], rsi
    test rdx, rdx
    jz .tokens
    mov rdi, rax
    mov rsi, rdx
    call strip_token
    test rdx, rdx
    jz .tok
    mov rsi, rax
    lea rdi, [TOK]
    call buf_str
    jmp .tok
.tokens:
    mov qword [IDX], 0
.find:
    mov rbx, [IDX]
    cmp rbx, [TOK + 8]
    jae .segments
    add qword [IDX], STR_size
    add rbx, [TOK]
    mov rdi, [rbx]
    mov rsi, [rbx + 8]
    mov dl, '/'
    call pol_tail
    ISWORD rax, rdx, "rm"
    jz .find
    ; flags first
    mov qword [REC], 0
    mov qword [DASH], 0
    mov r15, [IDX]
.flags:
    cmp r15, [TOK + 8]
    jae .flagged
    mov rbx, [TOK]
    mov rdi, [rbx + r15]
    mov rsi, [rbx + r15 + 8]
    add r15, STR_size
    cmp qword [DASH], 0
    jne .flags
    ISWORD rdi, rsi, "--"
    jz .notdash
    mov qword [DASH], 1
    jmp .flags
.notdash:
    mov rdi, [rbx + r15 - STR_size]
    mov rsi, [rbx + r15 - STR_size + 8]
    cmp rsi, 2
    jb .flags
    cmp byte [rdi], '-'
    jne .flags
    cmp byte [rdi + 1], '-'
    jne .short
    ISWORD rdi, rsi, "--recursive"
    jz .flags
    mov qword [REC], 1
    jmp .flags
.short:
    mov al, [rdi + rsi - 1]
    or al, 0x20
    cmp al, 'r'
    jne .shorter
    mov qword [REC], 1
.shorter:
    dec rsi
    cmp rsi, 1
    ja .short
    jmp .flags
.flagged:
    cmp qword [REC], 0
    je .find
    mov qword [DASH], 0
    mov rax, [IDX]
    mov [TGT], rax
.target:
    mov r15, [TGT]
    cmp r15, [TOK + 8]
    jae .find
    add qword [TGT], STR_size
    mov rbx, [TOK]
    mov r14, [rbx + r15]
    mov r15, [rbx + r15 + 8]
    cmp qword [DASH], 0
    jne .is_target
    ISWORD r14, r15, "--"
    jz .opt
    mov qword [DASH], 1
    jmp .target
.opt:
    cmp r15, 2
    jb .is_target
    cmp byte [r14], '-'
    je .target
.is_target:
    mov rdi, r14
    mov rsi, r15
    call pol_lower
    mov r14, rax
    mov r15, rdx
    mov rdi, rax
    mov rsi, rdx
    call pol_normalize
    mov rbx, rax
    mov [REC], rdx                  ; (the flag is not needed any more)
    ISWORD rax, rdx, "/|/*"
    jnz .root
    ISWORD r14, r15, "~|~/|~/*|$home|${home}|$home/|$home/*|${home}/|${home}/*"
    jnz .home
    cmp qword [HLEN], 0
    je .next_target
    mov rdx, [REC]
    cmp rdx, 2
    jb .whole
    cmp word [rbx + rdx - 2], '/*'
    jne .whole
    sub rdx, 2
.whole:
    mov rdi, rbx
    mov rsi, rdx
    mov dl, '/'
    call pol_trim_end
    mov rdi, rax
    mov rsi, rdx
    mov rdx, [HOME]
    mov rcx, [HLEN]
    call str_eq
    test eax, eax
    jnz .home
.next_target:
    mov qword [REC], 1
    jmp .target
.root:
    LSTR rax, rdx, "recursive delete of root filesystem"
    jmp .found
.home:
    LSTR rax, rdx, "recursive delete of home directory"
    jmp .found
.none:
    xor eax, eax
    xor edx, edx
.found:
    mov rbx, rax
    mov r12, rdx
    lea rdi, [TOK]
    call buf_free
    mov rax, rbx
    mov rdx, r12
    LEAVE
%undef SEG
%undef SLEN
%undef HOME
%undef HLEN
%undef TOK
%undef IDX
%undef REC
%undef DASH
%undef TGT

; is_shell: a word names a shell.  in rdi, rsi      out eax
PRIV is_shell
    sub rsp, 8
    mov dl, '/'
    call pol_tail
    ISWORD rax, rdx, "sh|bash|zsh|dash|ksh|fish"
    add rsp, 8
    ret

; stage_token: the next word of a pipeline stage without the characters that only wrap it.
; in  rdi, rsi      out rax, rdx (r8d = 1 when there was one), rdi, rsi = rest
PRIV stage_token
    ENTER
    call pol_word
    mov r12, rdi
    mov r13, rsi
    xor r8d, r8d
    test rdx, rdx
    jz .out
    mov r14, rax
    lea r15, [rax + rdx]
.front:
    cmp r14, r15
    jae .done
    mov al, [r14]
    call .wraps
    jne .back
    inc r14
    jmp .front
.back:
    mov al, [r15 - 1]
    call .wraps
    jne .done
    dec r15
    cmp r15, r14
    ja .back
.done:
    mov rax, r14
    mov rdx, r15
    sub rdx, r14
    mov r8d, 1
.out:
    mov rdi, r12
    mov rsi, r13
    LEAVE
.wraps:
    cmp al, '\'
    je .w
    cmp al, '"'
    je .w
    cmp al, 0x27
    je .w
    cmp al, '('
    je .w
    cmp al, ')'
    je .w
    cmp al, '{'
    je .w
    cmp al, '}'
    je .w
    cmp al, ';'
.w:
    ret

; pol_pipe_to_shell: in rdi, rsi = command      out eax = 1 / 0
FUNC pol_pipe_to_shell
    ENTER 48
    call pol_lower
    mov r12, rax                    ; position
    lea r13, [rax + rdx]
    mov [L(0)], rax
    mov [L(8)], rdx
    mov qword [L(16)], 0            ; something was fetched
.stage:
    mov r14, r12
.seek:
    cmp r14, r13
    jae .cut
    cmp byte [r14], '|'
    je .cut
    inc r14
    jmp .seek
.cut:
    mov r15, r14
    sub r15, r12                    ; length of the stage
    cmp qword [L(16)], 0
    je .fetch
    mov rdi, r12
    mov rsi, r15
.amp:
    test rsi, rsi
    jz .head
    cmp byte [rdi], '&'
    jne .head
    inc rdi
    dec rsi
    jmp .amp
.head:
    call stage_token
    test r8d, r8d
    jz .fetch
    test rdx, rdx
    jz .head
    mov [L(24)], rdi
    mov [L(32)], rsi
    mov rbx, rax
    mov [L(40)], rdx
    ISWORD rax, rdx, "command|exec|nohup"
    jz .first
    mov rdi, [L(24)]
    mov rsi, [L(32)]
    jmp .head
.first:
    mov rdi, rbx
    mov rsi, [L(40)]
    call is_shell
    test eax, eax
    jnz .yes
    mov rdi, rbx
    mov rsi, [L(40)]
    ISWORD rdi, rsi, "sudo|env"
    jz .fetch
.later:
    mov rdi, [L(24)]
    mov rsi, [L(32)]
    call stage_token
    mov [L(24)], rdi
    mov [L(32)], rsi
    test r8d, r8d
    jz .fetch
    mov rdi, rax
    mov rsi, rdx
    call is_shell
    test eax, eax
    jnz .yes
    jmp .later
.fetch:
    mov rdi, r12
    mov rsi, r15
.word:
    call pol_word
    test rdx, rdx
    jz .next
    mov rbx, rdi
    mov [L(40)], rsi
    mov rdi, rax
    mov rsi, rdx
    mov dl, '/'
    call pol_tail
    ISWORD rax, rdx, "curl|wget"
    jz .w
    mov qword [L(16)], 1
.w:
    mov rdi, rbx
    mov rsi, [L(40)]
    jmp .word
.next:
    lea r12, [r14 + 1]
    cmp r14, r13
    jb .stage
    mov rdi, [L(0)]
    mov rsi, [L(8)]
    call pol_squeeze
    mov r12, rax
    mov r13, rdx
    lea rbx, [fetch_patterns]
.pattern:
    mov rdx, [rbx]
    test rdx, rdx
    jz .no
    mov rcx, [rbx + 8]
    mov rdi, r12
    mov rsi, r13
    call pol_has
    jnz .yes
    add rbx, 16
    jmp .pattern
.no:
    xor eax, eax
    LEAVE
.yes:
    mov eax, 1
    LEAVE

; is_disk: a word names a disk device.  in rdi, rsi     out eax
PRIV is_disk
    ENTER
    mov r12, rdi
    mov r13, rsi
    LSTR rdx, rcx, "/dev/"
    call str_starts
    test eax, eax
    jz .out
%macro PFX 1
    mov rdi, r12
    mov rsi, r13
    add rdi, 5
    sub rsi, 5
    LSTR rdx, rcx, %1
    call str_starts
    test eax, eax
    jnz .out
%endmacro
    PFX "sd"
    PFX "hd"
    PFX "vd"
    PFX "xvd"
    PFX "nvme"
    PFX "mmcblk"
    PFX "disk"
    xor eax, eax
.out:
    LEAVE

; overwrites_disk: in rdi, rsi = command    out rax, rdx = what, or 0
PRIV overwrites_disk
    ENTER 80
    mov r12, rdi
    mov r13, rsi
    xor eax, eax
%assign i 0
%rep 6
    mov [L(i)], rax
%assign i i+8
%endrep
    lea r8, [L(0)]                  ; SEGS: words BUF, segments BUF
    xor edx, edx
    mov ecx, 1
    call pol_segments
    xor r14d, r14d                  ; segment offset
.segment:
    cmp r14, [L(32)]
    jae .redirect
    mov rax, [L(24)]
    mov rbx, [rax + r14]            ; first word offset
    mov r15, [rax + r14 + 8]        ; offset after the last
    add r14, 16
    mov [L(48)], rbx
.skip:
    cmp rbx, r15
    jae .dd
    mov rax, [L(0)]
    mov rdi, [rax + rbx]
    mov rsi, [rax + rbx + 8]
    add rbx, STR_size
    ISWORD rdi, rsi, "sudo|command|exec|nohup"
    jnz .skip
    mov rax, [L(0)]
    mov rdi, [rax + rbx - STR_size]
    mov rsi, [rax + rbx - STR_size + 8]
    mov dl, '/'
    call pol_tail
    ISWORD rax, rdx, "mkfs"
    jnz .mkfs
.dd:
    mov qword [L(56)], 0            ; 1: dd, 2: of=disk
    mov rbx, [L(48)]
.word:
    cmp rbx, r15
    jae .words
    mov rax, [L(0)]
    mov rdi, [rax + rbx]
    mov rsi, [rax + rbx + 8]
    add rbx, STR_size
    cmp rsi, 3
    jb .base
    cmp word [rdi], 'of'
    jne .base
    cmp byte [rdi + 2], '='
    jne .base
    push rdi
    push rsi
    add rdi, 3
    sub rsi, 3
    call is_disk
    pop rsi
    pop rdi
    test eax, eax
    jz .base
    or qword [L(56)], 2
.base:
    mov dl, '/'
    call pol_tail
    ISWORD rax, rdx, "dd"
    jz .word
    or qword [L(56)], 1
    jmp .word
.words:
    cmp qword [L(56)], 3
    jne .segment
.raw:
    LSTR rax, rdx, "raw block device overwrite"
    jmp .out
.mkfs:
    LSTR rax, rdx, "filesystem format command"
    jmp .out
.redirect:                          ; after each ">" (and one space) comes the target
    xor ebx, ebx
.gt:
    cmp rbx, r13
    jae .none
    cmp byte [r12 + rbx], '>'
    jne .next_gt
    lea rdi, [r12 + rbx + 1]
    mov rsi, r13
    sub rsi, rbx
    dec rsi
    jz .none
    ; up to the next ">", but "> " loses its space first
    mov dl, '>'
    push rdi
    push rsi
    call str_find_byte
    pop rsi
    pop rdi
    test rax, rax
    js .part
    mov rsi, rax
.part:
    call pol_word
    test rdx, rdx
    jz .next_gt
    mov rdi, rax
    mov rsi, rdx
    call is_disk
    test eax, eax
    jnz .raw
.next_gt:
    inc rbx
    jmp .gt
.none:
    xor eax, eax
    xor edx, edx
.out:
    mov rbx, rax
    mov r12, rdx
    lea rdi, [L(0)]
    call buf_free
    lea rdi, [L(24)]
    call buf_free
    mov rax, rbx
    mov rdx, r12
    LEAVE

section .rodata
align 8
%macro NEEDLE 2
    [section .rodata.str]
    %%n: db %1
    %%ne:
    %%d: db %2
    %%de:
    __SECT__
    dq %%n, %%ne - %%n, %%d, %%de - %%d
%endmacro
needles:
    NEEDLE "mkfs.", "filesystem format command"
    NEEDLE ":(){ :|:& };:", "fork bomb"
    NEEDLE "dd if=/dev/zero of=/dev/", "raw block device overwrite"
    NEEDLE "dd if=/dev/urandom of=/dev/", "raw block device overwrite"
    NEEDLE "chmod -r 777 /", "recursive world-writable root chmod"
    NEEDLE "chmod -r 0777 /", "recursive world-writable root chmod"
    NEEDLE "chmod --recursive 777 /", "recursive world-writable root chmod"
    dq 0
section .text

; pol_destructive: in rdi, rsi = tool name, rdx = arguments     out rax, rdx = the refusal
; (pol_tmp), or rax = 0
FUNC pol_destructive
    ENTER
    mov r12, rdx
    ISWORD rdi, rsi, "bash|powershell|background_shell"
    jz .none
    JSTR r12, "command"
    test rax, rax
    jz .none
    mov r12, rax
    mov r13, rdx
    mov rdi, rax
    mov rsi, rdx
    call dangerous_rm
    test rax, rax
    jnz .blocked
    mov rdi, r12
    mov rsi, r13
    call pol_pipe_to_shell
    test eax, eax
    jz .disk
    LSTR rax, rdx, "piping remote download directly into a shell"
    jmp .blocked
.disk:
    mov rdi, r12
    mov rsi, r13
    call overwrites_disk
    test rax, rax
    jnz .blocked
    mov rdi, r12
    mov rsi, r13
    call pol_squeeze
    mov rdi, rax
    mov rsi, rdx
    call pol_lower
    mov r12, rax
    mov r13, rdx
    lea rbx, [needles]
.needle:
    mov rdx, [rbx]
    test rdx, rdx
    jz .none
    mov rcx, [rbx + 8]
    mov rdi, r12
    mov rsi, r13
    call pol_has
    jnz .needle_hit
    add rbx, 32
    jmp .needle
.needle_hit:
    mov rax, [rbx + 16]
    mov rdx, [rbx + 24]
.blocked:
    mov r12, rax
    mov r13, rdx
    LSTR rdi, rsi, "Blocked by hard safety floor: "
    CAT rdi, rsi, r12, r13, qword 0, qword 0
    LEAVE
.none:
    xor eax, eax
    xor edx, edx
    LEAVE

; ---- direct access to credential files ----

; ssh_text: ~/.ssh/id_* except the public halves, by text.  in rdi, rsi = path  out eax
PRIV ssh_text
    ENTER
    call pol_normalize
    mov rdi, rax
    mov rsi, rdx
    call pol_lower
    mov r12, rax
    mov r13, rdx
    HAS rax, rdx, "/.ssh/id_"
    jz .out
    mov rdi, r12
    mov rsi, r13
    LSTR rdx, rcx, ".pub"
    call str_ends
    xor eax, 1
.out:
    LEAVE

; pol_store_dir: is a path one of the folders that hold credentials?  in rdi, rsi  out eax
; (tool_cred_store has filled the lists)
FUNC pol_store_dir
    mov rdx, rsi
    mov rsi, rdi
    lea rdi, [tool_cred_roots]
    jmp pol_contains_ci_row_exact

PRIV pol_contains_ci_row_exact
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

; pol_store_file: is a path a credential file, by name, place or identity? in rdi, rsi
FUNC pol_store_file
    ENTER STAT_size + 16
    mov r12, rdi
    mov r13, rsi
    mov dl, '/'
    call pol_tail
    mov rdi, rax
    mov rsi, rdx
    call pol_cred_name
    test eax, eax
    jz .listed
    mov rdi, r12
    mov rsi, r13
    call path_dir
    mov rdi, rax
    mov rsi, rdx
    call pol_store_dir
    test eax, eax
    jnz .out
.listed:
    lea rdi, [tool_cred_list]
    mov rsi, r12
    mov rdx, r13
    call pol_contains_ci_row_exact
    test eax, eax
    jnz .out
    mov rdi, r12
    mov rsi, r13
    lea rdx, [L(0)]
    call file_stat
    test rax, rax
    js .no
    mov rdi, [L(0) + STAT.dev]
    mov rsi, [L(0) + STAT.ino]
    call tool_cred_has_id
    LEAVE
.no:
    xor eax, eax
.out:
    LEAVE

; pol_store_reaches: does a walk from this folder reach a credential folder?  in rdi, rsi
FUNC pol_store_reaches
    ENTER
    mov r12, rdi
    mov r13, rsi
    mov r14, [tool_cred_roots + BUF.ptr]
    mov r15, [tool_cred_roots + BUF.len]
    add r15, r14
.next:
    xor eax, eax
    cmp r14, r15
    jae .out
    mov rdi, [r14]
    mov rsi, [r14 + 8]
    add r14, STR_size
    mov rdx, r12
    mov rcx, r13
    call str_eq
    test eax, eax
    jnz .out
    mov rdi, [r14 - STR_size]
    mov rsi, [r14 - STR_size + 8]
    mov rdx, r12
    mov rcx, r13
    call pol_under
    test rdx, rdx
    jz .next
    mov eax, 1
.out:
    LEAVE

; credential_path: is_credential_path.  in rdi, rsi = path, edx = the tool walks folders,
; ecx = the tool reads, r8d = the store is filled        out eax
PRIV credential_path
    ENTER 64
    mov r12, rdi
    mov r13, rsi
    mov [L(0)], rdx
    mov [L(8)], rcx
    mov [L(16)], r8
    call pol_normalize
    mov rdi, rax
    mov rsi, rdx
    call pol_lower
    mov r14, rax
    mov r15, rdx
    ; <credential folder>/<credential file>
    mov rdi, rax
    mov rsi, rdx
    mov dl, '/'
    call pol_tail
    cmp rdx, r15
    je .ssh
    mov rbx, r15
    sub rbx, rdx
    dec rbx                         ; length of the folder
    mov rdi, rax
    mov rsi, rdx
    call pol_cred_name
    test eax, eax
    jz .ssh
    lea rax, [pol_cred_dirs]
    mov [L(24)], rax
.suffix:
    mov rax, [L(24)]
    mov rdx, [rax]
    test rdx, rdx
    jz .ssh
    mov rcx, [rax + 8]
    add qword [L(24)], 16
    mov [L(32)], rdx
    mov [L(40)], rcx
    mov rdi, r14
    mov rsi, rbx
    call str_eq
    test eax, eax
    jnz .yes
    mov rcx, [L(40)]
    cmp rbx, rcx
    jbe .suffix
    mov rdi, rbx
    sub rdi, rcx
    cmp byte [r14 + rdi - 1], '/'
    jne .suffix
    add rdi, r14
    mov rsi, rcx
    mov rdx, [L(32)]
    call str_eq
    test eax, eax
    jnz .yes
    jmp .suffix
.ssh:
    HAS r14, r15, "/.ssh/id_"
    jnz .yes
    mov rdi, r14
    mov rsi, r15
    LSTR rdx, rcx, ".ssh/id_"
    call str_starts
    test eax, eax
    jnz .yes
    cmp qword [L(16)], 0
    je .no
    mov rdi, r12
    mov rsi, r13
    call pol_resolve
    test rax, rax
    js .no
    mov r14, rax                    ; resolved
    mov r15, rdx
    mov rdi, rax
    mov rsi, rdx
    call pol_real
    mov [L(24)], rax
    mov [L(32)], rdx
    mov rdi, rax
    mov rsi, rdx
    call pol_store_file
    test eax, eax
    jnz .yes
    mov rdi, [L(24)]
    mov rsi, [L(32)]
    call ssh_text
    test eax, eax
    jnz .yes
    cmp qword [L(0)], 0
    je .lexical
    mov rdi, [L(24)]
    mov rsi, [L(32)]
    call pol_store_dir
    test eax, eax
    jnz .yes
.lexical:
    mov rdi, r14
    mov rsi, r15
    call ssh_text
    test eax, eax
    jnz .yes
    cmp qword [L(8)], 0
    je .no
    call pol_cwd_call
    mov rdi, rax
    mov rsi, r12
    mov rdx, r13
    call tool_read_path
    test rax, rax
    js .no
    mov [L(24)], rax
    mov [L(32)], rdx
    mov rdi, rax
    mov rsi, rdx
    mov rdx, r14
    mov rcx, r15
    call str_eq
    test eax, eax
    jnz .no
    mov rdi, [L(24)]
    mov rsi, [L(32)]
    call pol_real
    mov r14, rax
    mov r15, rdx
    mov rdi, rax
    mov rsi, rdx
    call pol_store_file
    test eax, eax
    jnz .yes
    mov rdi, r14
    mov rsi, r15
    call ssh_text
    test eax, eax
    jnz .yes
.no:
    xor eax, eax
    LEAVE
.yes:
    mov eax, 1
    LEAVE

; prints_credential: does the command run a `typo` subcommand that prints a saved key?
; in  rdi, rsi = command, edx = powershell      out eax
PRIV prints_credential
    ENTER 96
    mov r12, rdi
    mov r13, rsi
    mov [L(48)], rdx
    xor eax, eax
%assign i 0
%rep 6
    mov [L(i)], rax
%assign i i+8
%endrep
    lea r8, [L(0)]
    mov ecx, 1
    call pol_segments
    mov qword [L(56)], 0            ; segment offset
.segment:
    mov r14, [L(56)]
    cmp r14, [L(32)]
    jae .no
    add qword [L(56)], 16
    add r14, [L(24)]
    mov rbx, [r14]                  ; first word
    mov r15, [r14 + 8]              ; end
    mov qword [L(64)], 0            ; a word names typo
.typo:
    cmp rbx, r15
    jae .typed
    mov rax, [L(0)]
    mov rdi, [rax + rbx]
    mov rsi, [rax + rbx + 8]
    add rbx, STR_size
    HAS rdi, rsi, "typo"
    jz .typo
    mov qword [L(64)], 1
.typed:
    mov rbx, [r14]
    mov [L(72)], rbx                ; first
.word:
    cmp rbx, r15
    jae .segment
    mov rax, [L(0)]
    lea rax, [rax + rbx]
    mov [L(80)], rax
    add rbx, STR_size
    ; a pair of words
    cmp rbx, r15
    jae .run
    mov rdi, [rax]
    mov rsi, [rax + 8]
    ISWORD rdi, rsi, "auth"
    jz .secret
    mov rax, [L(80)]
    mov rdi, [rax + 16]
    mov rsi, [rax + 24]
    ISWORD rdi, rsi, "print-api-key|print-bearer-token"
    jnz .yes
    mov rax, [L(80)]
    mov rdi, [rax + 16]
    mov rsi, [rax + 24]
    ISWORD rdi, rsi, "check"
    jz .run
    mov rax, rbx
    add rax, STR_size
.cred:
    cmp rax, r15
    jae .run
    mov rcx, [L(0)]
    mov rdi, [rcx + rax]
    mov rsi, [rcx + rax + 8]
    add rax, STR_size
    mov [L(88)], rax
    ISWORD rdi, rsi, "--credentials"
    jnz .yes
    mov rax, [L(88)]
    jmp .cred
.secret:
    mov rax, [L(80)]
    mov rdi, [rax]
    mov rsi, [rax + 8]
    ISWORD rdi, rsi, "secret"
    jz .run
    mov rax, [L(80)]
    mov rdi, [rax + 16]
    mov rsi, [rax + 24]
    ISWORD rdi, rsi, "get|path"
    jz .run
    cmp qword [L(64)], 0
    jne .yes
.run:                               ; quoted text that is run is looked into
    mov rax, [L(80)]
    cmp qword [rax + 8], r13
    jae .word
    mov rdi, [rax]
    mov rsi, [rax + 8]
    HAS rdi, rsi, "$("
    jnz .into
    mov rax, [L(80)]
    mov rdi, [rax]
    mov rsi, [rax + 8]
    mov dl, '`'
    call str_find_byte
    test rax, rax
    jns .into
    lea rax, [rbx - STR_size]
    cmp rax, [L(72)]
    je .word
    mov rax, [L(80)]
    mov rdi, [rax - STR_size]
    mov rsi, [rax - STR_size + 8]
    ISWORD rdi, rsi, "-c|-lc|eval"
    jz .word
.into:
    mov rax, [L(80)]
    mov rdi, [rax]
    mov rsi, [rax + 8]
    mov rdx, [L(48)]
    call prints_credential
    test eax, eax
    jz .word
.yes:
    mov ebx, 1
    jmp .out
.no:
    xor ebx, ebx
.out:
    lea rdi, [L(0)]
    call buf_free
    lea rdi, [L(24)]
    call buf_free
    mov eax, ebx
    LEAVE

; names_any: does lower-case text hold a name of the table?  in rdi, rsi = text, rdx = table
PRIV names_any
    ENTER
    mov r12, rdi
    mov r13, rsi
    mov rbx, rdx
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

; globs: could a word of the text be a file glob?  `[`, `[[` and `$?` are not.
; in  rdi, rsi = squeezed text      out eax
PRIV globs
    ENTER
    mov r12, rdi
    mov r13, rsi
.word:
    call pol_word
    xor ecx, ecx
    test rdx, rdx
    jz .out
    mov r12, rdi
    mov r13, rsi
    mov r14, rax
    mov r15, rdx
    ISWORD r14, r15, "[|[["
    jnz .next
    xor ecx, ecx
.byte:
    cmp rcx, r15
    jae .next
    mov al, [r14 + rcx]
    inc rcx
    cmp al, '*'
    je .yes
    cmp al, '['
    je .yes
    cmp al, '?'
    jne .byte
    cmp rcx, 1
    je .yes
    cmp byte [r14 + rcx - 2], '$'
    je .byte
.yes:
    mov ecx, 1
    jmp .out
.next:
    mov rdi, r12
    mov rsi, r13
    jmp .word
.out:
    mov eax, ecx
    LEAVE

; shell_credential: the shell half of credential_violation_in.
; in  rdi, rsi = command, edx = powershell, ecx = the store is filled
; out rax, rdx = what is reached, or rax = 0
PRIV shell_credential
    ENTER 128
    mov r12, rdi
    mov r13, rsi
    mov [L(0)], rdx
    mov [L(8)], rcx
    call pol_squeeze
    mov rdi, rax
    mov rsi, rdx
    call pol_lower
    mov r14, rax                    ; text
    mov r15, rdx
    HAS r14, r15, "typo secret get"
    jnz .vault
    HAS r14, r15, "typo secret path"
    jnz .vault
    HAS r14, r15, "typo timp withdraw"
    jnz .wallet
    ; a word holding "timp" right before "withdraw"
    xor eax, eax
%assign i 16
%rep 6
    mov [L(i)], rax
%assign i i+8
%endrep
    mov rdi, r12
    mov rsi, r13
    mov rdx, [L(0)]
    mov ecx, 1
    lea r8, [L(16)]
    call pol_segments
    xor ebx, ebx
.segment:
    cmp rbx, [L(48)]
    jae .no_wallet
    mov rax, [L(40)]
    mov rcx, [rax + rbx]
    mov rdx, [rax + rbx + 8]
    add rbx, 16
    mov [L(64)], rcx
    mov [L(72)], rdx
.pair:
    mov rcx, [L(64)]
    lea rax, [rcx + STR_size]
    cmp rax, [L(72)]
    jae .segment
    mov [L(64)], rax
    add rcx, [L(16)]
    mov [L(80)], rcx
    mov rdi, [rcx]
    mov rsi, [rcx + 8]
    HAS rdi, rsi, "timp"
    jz .pair
    mov rcx, [L(80)]
    mov rdi, [rcx + 16]
    mov rsi, [rcx + 24]
    ISWORD rdi, rsi, "withdraw"
    jz .pair
    call .free
    jmp .wallet
.no_wallet:
    call .free
    mov rdi, r12
    mov rsi, r13
    mov rdx, [L(0)]
    call prints_credential
    test eax, eax
    jnz .printed
    ; is a credential folder named?
    xor ebx, ebx                    ; in_agent_dir
    lea rax, [pol_cred_dirs]
    mov [L(64)], rax
.dirname:
    mov rax, [L(64)]
    cmp qword [rax], 0
    je .store_names
    add qword [L(64)], 16
    mov rdi, r14
    mov rsi, r15
    mov rdx, [rax]
    mov rcx, [rax + 8]
    call pol_names_folder
    or ebx, eax
    jmp .dirname
.store_names:
    cmp qword [L(8)], 0
    je .named
    call env_agent_dir
    mov rdi, rax
    mov rsi, rdx
    call pol_lower
    mov rcx, rdx
    mov rdx, rax
    mov rdi, r14
    mov rsi, r15
    call pol_names_folder
    or ebx, eax
    mov qword [L(64)], 0
.root:
    mov rax, [L(64)]
    cmp rax, [tool_cred_roots + BUF.len]
    jae .named
    add qword [L(64)], STR_size
    add rax, [tool_cred_roots + BUF.ptr]
    mov rdi, [rax]
    mov rsi, [rax + 8]
    call pol_lower
    mov rcx, rdx
    mov rdx, rax
    mov rdi, r14
    mov rsi, r15
    call pol_names_folder
    or ebx, eax
    jmp .root
.named:
    mov rdi, r14
    mov rsi, r15
    lea rdx, [pol_cred_files]
    call names_any
    mov [L(72)], rax
    mov rdi, r14
    mov rsi, r15
    lea rdx, [pol_wallet_files]
    call names_any
    or [L(72)], rax
    HAS r14, r15, "agent-drive-"
    or [L(72)], rax
    HAS r14, r15, "secr"
    mov [L(80)], rax                ; guessing
    HAS r14, r15, "auth."
    or [L(80)], rax
    mov rdi, r14
    mov rsi, r15
    call globs
    or [L(80)], rax
    cmp qword [L(72)], 0
    je .in_dir
    test ebx, ebx
    jnz .reach
    HAS r14, r15, "typo_agent_dir"
    jnz .reach
    HAS r14, r15, "pi_coding_agent_dir"
    jnz .reach
.in_dir:
    test ebx, ebx
    jz .check
    cmp qword [L(80)], 0
    jne .reach
.check:
    cmp qword [L(8)], 0
    je .clean
    mov rdi, r12
    mov rsi, r13
    mov rdx, [L(0)]
    call pol_shell_check            ; rax, rdx = why, or 0
    jmp .out
.vault:
    LSTR rax, rdx, "the secrets vault (`typo secret get`)"
    jmp .out
.wallet:
    LSTR rax, rdx, "the TIMP wallet (`typo timp withdraw`)"
    jmp .out
.printed:
    LSTR rax, rdx, "a saved key, token or secret"
    jmp .out
.reach:
    LSTR rax, rdx, "the credential store"
    jmp .out
.clean:
    xor eax, eax
    xor edx, edx
.out:
    LEAVE
.free:
    sub rsp, 8
    lea rdi, [L(16)]
    call buf_free
    lea rdi, [L(40)]
    call buf_free
    add rsp, 8
    ret

; pol_credential: in rdi, rsi = tool name, rdx = arguments      out rax, rdx = the refusal
; (pol_tmp), or rax = 0. Holds in every mode. The caller releases arena_tmp.
FUNC pol_credential
    ENTER 64
    mov r12, rdi
    mov r13, rsi
    mov r14, rdx
    ISWORD r12, r13, "read|write|edit|grep|agent_drive_save|agent_drive_get|look_at_image|preview_media|preview_3d_model|capture_screenshot|image_to_svg|create_video|share_document"
    jnz .files
    ISWORD r12, r13, "bash|powershell|background_shell"
    jz .none
    JSTR r14, "command"
    test rax, rax
    jz .none
    mov r14, rax
    mov r15, rdx
    call tool_cred_store
    mov ebx, eax
    ISWORD r12, r13, "powershell"
    mov edx, eax
    mov rdi, r14
    mov rsi, r15
    mov ecx, ebx
    call shell_credential
    test rax, rax
    jz .none
    mov r12, rax
    mov r13, rdx
    LSTR rdi, rsi, "Blocked by hard safety floor: direct access to "
    CAT rdi, rsi, r12, r13, qword 0, qword 0
    LEAVE
.files:
    call tool_cred_store
    mov [L(0)], rax
    ISWORD r12, r13, "grep"
    mov [L(8)], rax                 ; walks folders
    ISWORD r12, r13, "read|share_document"
    mov [L(16)], rax                ; reads
    xor ebx, ebx
.key:
    lea rax, [path_keys]
    mov rsi, [rax + rbx]
    test rsi, rsi
    jz .none
    mov rdx, [rax + rbx + 8]
    mov rdi, r14
    call json_get
    add rbx, 16
    mov rdi, rax
    call json_str
    test rax, rax
    jz .key
    mov [L(24)], rax
    mov [L(32)], rdx
    mov rdi, rax
    mov rsi, rdx
    mov rdx, [L(8)]
    mov rcx, [L(16)]
    mov r8, [L(0)]
    call credential_path
    test eax, eax
    jz .key
    LSTR rdi, rsi, "Blocked by hard safety floor: direct access to credential file `"
    mov r8, rdi
    mov r9, rsi
    mov r14, [L(24)]
    mov r15, [L(32)]
    LSTR rax, rdx, "`"
    CAT r8, r9, r14, r15, rax, rdx
    LEAVE
.none:
    xor eax, eax
    xor edx, edx
    LEAVE
