; Finding session files (session.rs discover, session_list.rs) and the time format of
; their headers.
%include "inc/typo.inc"
%include "src/session.inc"

section .rodata
align 4
month_days: dd 0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334

section .text

; digits: a decimal field.  in rdi = ptr, rsi = length (1..9)  out rax = value, edx = 1 valid
PRIV digits
    xor eax, eax
    xor edx, edx
    test rsi, rsi
    jz .out
    cmp rsi, 9
    ja .out
.next:
    movzx ecx, byte [rdi]
    sub ecx, '0'
    cmp ecx, 9
    ja .out
    imul rax, rax, 10
    add rax, rcx
    inc rdi
    dec rsi
    jnz .next
    mov edx, 1
.out:
    ret

; sstore_timestamp_parse: "YYYY-MM-DDTHH:MM:SS.sssZ" or with a +HH:MM offset.
; in  rdi, rsi = text     out rax = milliseconds since 1970, edx = 1 valid
FUNC sstore_timestamp_parse
    ENTER 96
    mov r12, rdi
    mov r13, rsi
    xor r14d, r14d                  ; position of T
.t:
    cmp r14, r13
    jae .bad
    mov al, [r12 + r14]
    or al, 32
    cmp al, 't'
    je .split
    inc r14
    jmp .t
.split:
    ; date: three fields split by '-'
    mov rdi, r12
    mov rsi, r14
    mov dl, '-'
    lea rcx, [L(0)]
    mov r8d, 3
    call fields
    cmp eax, 3
    jne .bad
    mov rax, [L(16)]                ; year
    mov rax, [L(8)]
    cmp qword [L(8)], 4
    ja .bad
    mov rdi, [L(0)]
    mov rsi, [L(8)]
    call digits
    test edx, edx
    jz .bad
    mov [L(48)], rax                ; year
    mov rdi, [L(16)]
    mov rsi, [L(24)]
    call digits
    test edx, edx
    jz .bad
    cmp rax, 1
    jb .bad
    cmp rax, 12
    ja .bad
    mov [L(56)], rax                ; month
    mov rdi, [L(32)]
    mov rsi, [L(40)]
    call digits
    test edx, edx
    jz .bad
    cmp rax, 1
    jb .bad
    cmp rax, 31
    ja .bad
    mov [L(64)], rax                ; day
    ; time and offset
    lea r12, [r12 + r14 + 1]
    sub r13, r14
    dec r13
    jz .bad
    xor r15d, r15d                  ; offset in minutes
    mov al, [r12 + r13 - 1]
    or al, 32
    cmp al, 'z'
    jne .offset
    dec r13
    jmp .clock
.offset:
    xor r14d, r14d
.sign:
    cmp r14, r13
    jae .bad
    mov al, [r12 + r14]
    cmp al, '+'
    je .signed
    cmp al, '-'
    je .signed
    inc r14
    jmp .sign
.signed:
    lea rbx, [r12 + r14 + 1]        ; HH:MM or HHMM
    mov rax, r13
    sub rax, r14
    dec rax
    cmp rax, 4
    je .short
    cmp rax, 5
    jne .bad
    cmp byte [rbx + 2], ':'
    jne .bad
    lea rdi, [rbx + 3]
    jmp .zone
.short:
    lea rdi, [rbx + 2]
.zone:
    mov esi, 2
    call digits
    test edx, edx
    jz .bad
    cmp rax, 59
    ja .bad
    mov r15, rax
    mov rdi, rbx
    mov esi, 2
    call digits
    test edx, edx
    jz .bad
    cmp rax, 23
    ja .bad
    imul rax, rax, 60
    add r15, rax
    cmp byte [r12 + r14], '-'
    jne .positive
    neg r15
.positive:
    mov r13, r14
.clock:
    mov rdi, r12
    mov rsi, r13
    mov dl, ':'
    lea rcx, [L(0)]
    mov r8d, 3
    call fields
    cmp eax, 2
    jb .bad
    cmp eax, 3
    ja .bad
    mov r14d, eax
    mov rdi, [L(0)]
    mov rsi, [L(8)]
    call digits
    test edx, edx
    jz .bad
    cmp rax, 23
    ja .bad
    imul rbx, rax, 60
    mov rdi, [L(16)]
    mov rsi, [L(24)]
    call digits
    test edx, edx
    jz .bad
    cmp rax, 59
    ja .bad
    add rbx, rax
    imul rbx, rbx, 60               ; seconds of the day
    xor r12d, r12d                  ; milliseconds
    cmp r14d, 3
    jb .days
    mov r13, [L(40)]                ; length of "ss.fff"
    mov rdi, [L(32)]
    mov rsi, r13
    mov edx, '.'
    call str_find_byte
    test rax, rax
    js .seconds
    mov r14, rax                    ; position of the dot
    mov r15, r15
    lea rcx, [rax + 1]              ; fraction digits
    mov r8, 100
.fraction:
    cmp rcx, r13
    jae .fraction_done
    mov rdx, [L(32)]
    movzx eax, byte [rdx + rcx]
    sub eax, '0'
    cmp eax, 9
    ja .bad
    imul rax, r8
    add r12, rax
    mov rax, r8
    xor edx, edx
    mov esi, 10
    div rsi
    mov r8, rax
    inc rcx
    jmp .fraction
.fraction_done:
    mov r13, r14
.seconds:
    mov rdi, [L(32)]
    mov rsi, r13
    call digits
    test edx, edx
    jz .bad
    cmp rax, 60
    ja .bad
    add rbx, rax
.days:
    ; days since 1970-01-01 (Howard Hinnant's days_from_civil)
    mov rax, [L(48)]
    cmp qword [L(56)], 2
    ja .march
    dec rax
.march:
    cqo
    mov rcx, 400
    idiv rcx
    test rdx, rdx
    jns .era
    dec rax
    add rdx, 400
.era:
    mov r8, rax                     ; era
    mov r9, rdx                     ; year of era
    mov rax, [L(56)]
    cmp rax, 2
    ja .after_feb
    add rax, 9
    jmp .mp
.after_feb:
    sub rax, 3
.mp:
    imul rax, rax, 153
    add rax, 2
    xor edx, edx
    mov rcx, 5
    div rcx
    add rax, [L(64)]
    dec rax                         ; day of year
    imul r10, r9, 365
    add rax, r10
    mov r10, r9
    shr r10, 2
    add rax, r10
    mov r10, rax
    mov rax, r9
    xor edx, edx
    mov rcx, 100
    div rcx
    sub r10, rax
    imul r8, r8, 146097
    add r10, r8
    sub r10, 719468
    imul rax, r10, 86400
    add rax, rbx
    imul rdx, r15, 60
    sub rax, rdx
    imul rax, rax, 1000
    add rax, r12
    mov edx, 1
    LEAVE
.bad:
    xor eax, eax
    xor edx, edx
    LEAVE

; fields: split at a byte.  in rdi, rsi = text, dl = byte, rcx = array of (ptr,len), r8 = max
; out eax = number of fields (max + 1 when there are more)
PRIV fields
    xor eax, eax
    mov r9, rdi                     ; start of the field
    lea r10, [rdi + rsi]
.next:
    cmp rdi, r10
    je .end
    cmp [rdi], dl
    je .end
    inc rdi
    jmp .next
.end:
    cmp rax, r8
    jae .more
    mov r11, rax
    shl r11, 4
    mov [rcx + r11], r9
    mov rsi, rdi
    sub rsi, r9
    mov [rcx + r11 + 8], rsi
    inc rax
    cmp rdi, r10
    je .out
    inc rdi
    mov r9, rdi
    jmp .next
.more:
    inc rax
.out:
    ret

; ---- folders ----

; sstore_project_dir: <agent>/sessions/--<folder with / \ : as ->--
; in  rdi, rsi = folder of the project    out rax, rdx = path (permanent); rax negative
FUNC sstore_project_dir
    ENTER
    mov r12, rdi
    mov r13, rsi
    test r13, r13
    jz .encode
    cmp byte [r12], '/'
    jne .encode
    inc r12
    dec r13
.encode:
    lea rdi, [arena_perm]
    lea rsi, [r13 + 5]
    call arena_alloc
    mov r14, rax
    mov word [rax], "--"
    lea rdi, [rax + 2]
    mov rsi, r12
    mov rdx, r13
    call mem_copy
    xor ecx, ecx
.each:
    cmp rcx, r13
    jae .closed
    mov al, [r14 + rcx + 2]
    cmp al, '/'
    je .dash
    cmp al, '\'
    je .dash
    cmp al, ':'
    jne .step
.dash:
    mov byte [r14 + rcx + 2], '-'
.step:
    inc rcx
    jmp .each
.closed:
    mov word [r14 + r13 + 2], "--"
    mov byte [r14 + r13 + 4], 0
    call env_agent_dir
    JERR .out
    mov rdi, rax
    mov rsi, rdx
    LSTR rdx, rcx, "sessions"
    call sutil_join
    mov rdi, rax
    mov rsi, rdx
    mov rdx, r14
    lea rcx, [r13 + 4]
    call sutil_join
.out:
    LEAVE

; configured: the folder named by --session-dir or the environment.
; in  rdi = ARGS*      out rax, rdx (rax = 0 when none)
PRIV configured
    push rbx
    mov rax, [rdi + ARGS.session_dir + STR.ptr]
    mov rdx, [rdi + ARGS.session_dir + STR.len]
    test rax, rax
    jz .env
    test rdx, rdx
    jnz .out
.env:
    LSTR rdi, rsi, "TYPO_SESSION_DIR"
    call env_get
    test rdx, rdx
    jnz .out
    LSTR rdi, rsi, "PI_CODING_AGENT_SESSION_DIR"
    call env_get
    test rdx, rdx
    jnz .out
    xor eax, eax
.out:
    pop rbx
    ret

; slist_dirs: where sessions of a project are.
; in  rdi = ARGS*, rsi = STR* folder of the project, rdx = DIRS* out
; DIRS: {.dir STR; .filter STR (ptr 0: none); .custom q}. out rax = 0 / negative
FUNC slist_dirs
    ENTER 32
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    mov qword [r13 + 16], 0
    mov qword [r13 + 24], 0
    mov qword [r13 + 32], 0
    mov rdi, [r12]
    mov rsi, [r12 + 8]
    call sstore_project_dir
    JERR .out
    mov r14, rax                    ; default folder
    mov r15, rdx
    mov rdi, rbx
    call configured
    test rax, rax
    jz .default
    mov qword [r13 + 32], 1
    lea rdi, [arena_perm]
    mov rsi, rax
    call path_from_input
    JERR .out
    mov rcx, rax
    mov r8, rdx
    lea rdi, [arena_perm]
    mov rsi, [r12]
    mov rdx, [r12 + 8]
    call path_resolve
    JERR .out
    mov [r13], rax
    mov [r13 + 8], rdx
    mov rdi, rax
    mov rsi, rdx
    mov rdx, r14
    mov rcx, r15
    call str_eq
    test eax, eax
    jnz .ok
    mov rax, [r12]
    mov [r13 + 16], rax
    mov rax, [r12 + 8]
    mov [r13 + 24], rax
    jmp .ok
.default:
    mov [r13], r14
    mov [r13 + 8], r15
.ok:
    xor eax, eax
.out:
    LEAVE

; matches: was a session started in this folder?
; in  rdi = header or item folder node's text (ptr), rsi = len, rdx, rcx = folder, r8 = 1 to
; compare the real path as well
PRIV matches
    ENTER 16
    mov r12, rdi
    mov r13, rsi
    mov r14, rdx
    mov r15, rcx
    mov rbx, r8
    test r13, r13
    jz .no
    call str_eq
    test eax, eax
    jnz .yes
    lea rdi, [arena_perm]
    mov rsi, r12
    mov rdx, r13
    call path_from_input
    test rax, rax
    js .real
    mov rcx, rax
    mov r8, rdx
    lea rdi, [arena_perm]
    mov rsi, r14
    mov rdx, r15
    call path_resolve
    test rax, rax
    js .real
    mov rdi, rax
    mov rsi, rdx
    mov rdx, r14
    mov rcx, r15
    call str_eq
    test eax, eax
    jnz .yes
.real:
    test rbx, rbx
    jz .no
    lea rdi, [arena_perm]
    mov rsi, r12
    mov rdx, r13
    call path_canonical
    test rax, rax
    js .no
    mov rdi, rax
    mov rsi, rdx
    mov rdx, r14
    mov rcx, r15
    call str_eq
    test eax, eax
    jnz .yes
.no:
    xor eax, eax
    LEAVE
.yes:
    mov eax, 1
    LEAVE

; jsonl: does a name end in ".jsonl" with something before it?  in rdi, rsi = name  out eax
PRIV jsonl
    cmp rsi, 7
    jb .no
    cmp dword [rdi + rsi - 6], ".jso"
    jne .no
    cmp word [rdi + rsi - 2], "nl"
    jne .no
    mov eax, 1
    ret
.no:
    xor eax, eax
    ret

; slist_discover: the session a folder offers: the newest one of the project, or the one a
; query names (the whole id, or with exact = 0 its start).
; in  rdi = DIRS*, rsi, rdx = query (rsi = 0: the newest), rcx = 1 whole id only
; out rax, rdx = path (permanent); rax = 0 none; negative error
FUNC slist_discover
    ENTER STAT_size + 112
    %define .dirs   L(0)
    %define .query  L(8)
    %define .qlen   L(16)
    %define .exact  L(24)
    %define .best   L(32)
    %define .blen   L(40)
    %define .rank   L(48)           ; exact match
    %define .mtime  L(56)
    %define .nsec   L(64)
    %define .count  L(72)
    %define .i      L(80)
    %define .stat   L(112)
    mov [.dirs], rdi
    mov [.query], rsi
    mov [.qlen], rdx
    mov [.exact], rcx
    mov qword [.best], 0
    mov qword [.blen], 0
    mov qword [.i], 0
    mov rsi, [rdi]
    mov rdx, [rdi + 8]
    lea rdi, [arena_perm]
    call dir_list
    cmp rax, -ENOENT
    je .none
    test rax, rax
    js .out
    mov r12, rax                    ; entries
    mov [.count], rdx
.next:
    cmp qword [.i], 0
    jl .done
    mov rax, [.i]
    cmp rax, [.count]
    jae .done
    inc qword [.i]
    imul rax, rax, DIRENT_size
    lea r13, [r12 + rax]
    mov rdi, [r13 + DIRENT.ptr]
    mov rsi, [r13 + DIRENT.len]
    call jsonl
    test eax, eax
    jz .next
    mov rdi, [.dirs]
    mov rsi, [rdi + 8]
    mov rdi, [rdi]
    mov rdx, [r13 + DIRENT.ptr]
    mov rcx, [r13 + DIRENT.len]
    call sutil_join
    mov r14, rax                    ; path
    mov r15, rdx
    mov rdi, rax
    mov rsi, rdx
    lea rdx, [.stat]
    call file_stat
    test rax, rax
    js .next
    mov eax, [.stat + STAT.mode]
    and eax, S_IFMT
    cmp eax, S_IFREG
    jne .next
    cmp qword [.query], 0
    jne .header
    ; only newer ones need their header read
    cmp qword [.best], 0
    je .header
    mov rax, [.stat + STAT.mtime]
    cmp rax, [.mtime]
    jl .next
    jg .header
    mov rax, [.stat + STAT.mtime + 8]
    cmp rax, [.nsec]
    jl .next
.header:
    lea rdi, [arena_perm]
    mov rsi, r14
    mov rdx, r15
    call sstore_read_header
    test rax, rax
    jz .next
    mov rbx, rax
    mov rax, [.dirs]
    cmp qword [.query], 0
    jne .by_id
    cmp qword [rax + 16], 0
    je .take
    JSTR rbx, "cwd"
    test rax, rax
    jz .next
    mov rdi, rax
    mov rsi, rdx
    mov rax, [.dirs]
    mov rdx, [rax + 16]
    mov rcx, [rax + 24]
    xor r8d, r8d
    call matches
    test eax, eax
    jz .next
    jmp .take
.by_id:
    JSTR rbx, "id"
    test rax, rax
    jz .next
    push rax
    push rdx
    mov rdi, rax
    mov rsi, rdx
    mov rdx, [.query]
    mov rcx, [.qlen]
    call str_eq
    pop rsi
    pop rdi
    mov ebx, eax                    ; whole id
    test eax, eax
    jnz .better
    cmp qword [.exact], 0
    jne .next
    mov rdx, [.query]
    mov rcx, [.qlen]
    call str_starts
    test eax, eax
    jz .next
.better:
    cmp qword [.best], 0
    je .take_rank
    cmp rbx, [.rank]
    jl .next
    jg .take_rank
    mov rax, [.stat + STAT.mtime]
    cmp rax, [.mtime]
    jl .next
    jg .take_rank
    mov rax, [.stat + STAT.mtime + 8]
    cmp rax, [.nsec]
    jl .next
    jg .take_rank
    mov rdi, r14
    mov rsi, r15
    mov rdx, [.best]
    mov rcx, [.blen]
    call str_cmp
    test eax, eax
    js .next
.take_rank:
    mov [.rank], rbx
.take:
    mov [.best], r14
    mov [.blen], r15
    mov rax, [.stat + STAT.mtime]
    mov [.mtime], rax
    mov rax, [.stat + STAT.mtime + 8]
    mov [.nsec], rax
    jmp .next
.done:
    mov rax, [.best]
    mov rdx, [.blen]
    jmp .out
.none:
    xor eax, eax
    xor edx, edx
.out:
    LEAVE
%undef .dirs
%undef .query
%undef .qlen
%undef .exact
%undef .best
%undef .blen
%undef .rank
%undef .mtime
%undef .nsec
%undef .count
%undef .i
%undef .stat

; ---- summaries ----

struc ITEM
    .path       resb STR_size
    .id         resb STR_size
    .parent     resb STR_size       ; ptr 0: none
    .cwd        resb STR_size
    .name       resb STR_size
    .first      resb STR_size
    .search     resb STR_size
    .modified   resq 1
    .file_modified resq 1
    .count      resq 1
endstruc

; clean_append: append text with control characters as spaces.  in rdi = BUF*, rsi, rdx
PRIV clean_append
    push rbx
    push r12
    push r13
    mov rbx, rdi
    mov r12, rsi
    lea r13, [rsi + rdx]
.next:
    cmp r12, r13
    jae .out
    movzx esi, byte [r12]
    inc r12
    cmp esi, 0x20
    jb .space
    cmp esi, 0x7f
    je .space
    cmp esi, 0xc2
    jne .put
    cmp r12, r13
    jae .put
    movzx eax, byte [r12]
    cmp eax, 0xa0
    jae .put
    inc r12                         ; U+0080..U+009F
.space:
    mov esi, ' '
.put:
    mov rdi, rbx
    call buf_byte
    jmp .next
.out:
    pop r13
    pop r12
    pop rbx
    ret

; content_text: a string, or the text of the parts joined with spaces.
; in  rdi = content node or 0, rsi = BUF*
PRIV content_text
    push rbx
    push r12
    push r13
    mov r12, rsi
    test rdi, rdi
    jz .out
    cmp byte [rdi + JN.type], JT_STR
    jne .parts
    mov rsi, [rdi + JN.ptr]
    mov rdx, [rdi + JN.len]
    mov rdi, r12
    call buf_append
    jmp .out
.parts:
    call json_first
    mov rbx, rax
    xor r13d, r13d
.part:
    test rbx, rbx
    jz .out
    JSTR rbx, "text"
    test rax, rax
    jz .step
    mov rbx, rbx
    test r13d, r13d
    jz .first
    push rax
    push rdx
    mov rdi, r12
    mov esi, ' '
    call buf_byte
    pop rdx
    pop rax
.first:
    mov r13d, 1
    mov rdi, r12
    mov rsi, rax
    call buf_append
.step:
    mov rbx, [rbx + JN.next]
    jmp .part
.out:
    pop r13
    pop r12
    pop rbx
    ret

; inspect: summary of one session file.
; in  rdi = ARENA* for the item, rsi, rdx = path, rcx, r8 = wanted id prefix (rcx = 0: any)
; out rax = ITEM* or 0
PRIV inspect
    ENTER STAT_size + 224
    %define .arena  L(0)
    %define .path   L(8)
    %define .plen   L(16)
    %define .prefix L(24)
    %define .pre    L(32)
    %define .item   L(40)
    %define .scratch L(48)          ; ARENA
    %define .lines  L(56)           ; position, end
    %define .search L(72)           ; BUF
    %define .txt   L(96)           ; BUF
    %define .activity L(120)
    %define .mark1  L(128)
    %define .mark2  L(136)
    %define .header L(144)
    %define .stat   L(224)
    mov [.arena], rdi
    mov [.path], rsi
    mov [.plen], rdx
    mov [.prefix], rcx
    mov [.pre], r8
    xor eax, eax
    mov [.scratch], rax
    mov [.search], rax
    mov [.search + 8], rax
    mov [.search + 16], rax
    mov [.txt], rax
    mov [.txt + 8], rax
    mov [.txt + 16], rax
    mov [.activity], rax
    xor r15d, r15d                  ; result
    mov rdi, [.path]
    mov rsi, [.plen]
    lea rdx, [.stat]
    call file_stat
    test rax, rax
    js .done
    mov eax, [.stat + STAT.mode]
    and eax, S_IFMT
    cmp eax, S_IFREG
    jne .done
    lea rdi, [.scratch]
    mov rsi, [.path]
    mov rdx, [.plen]
    call sstore_read_header
    test rax, rax
    jz .done
    mov [.header], rax
    mov rbx, rax
    mov rdi, rax
    LSTR rsi, rdx, "id"
    call sutil_get_str
    mov r12, rax
    mov r13, rdx
    cmp qword [.prefix], 0
    je .wanted
    mov rdi, rax
    mov rsi, rdx
    mov rdx, [.prefix]
    mov rcx, [.pre]
    call str_starts
    test eax, eax
    jz .done
.wanted:
    mov rdi, [.arena]
    mov esi, ITEM_size
    call arena_zalloc
    mov [.item], rax
    mov r14, rax
%macro KEEP 3                       ; field, ptr, len
    mov rdi, [.arena]
    mov rsi, %2
    mov rdx, %3
    call arena_dup
    mov [r14 + %1], rax
    mov [r14 + %1 + 8], rdx
%endmacro
    KEEP ITEM.path, [.path], [.plen]
    KEEP ITEM.id, r12, r13
    JSTR rbx, "parentSession"
    test rax, rax
    jz .cwd
    mov r12, rax
    mov r13, rdx
    KEEP ITEM.parent, r12, r13
.cwd:
    mov rdi, rbx
    LSTR rsi, rdx, "cwd"
    call sutil_get_str
    mov r12, rax
    mov r13, rdx
    KEEP ITEM.cwd, r12, r13
    imul rax, [.stat + STAT.mtime], 1000
    mov rcx, rax
    mov rax, [.stat + STAT.mtime + 8]
    xor edx, edx
    mov esi, 1000000
    div rsi
    add rax, rcx
    mov [r14 + ITEM.file_modified], rax
    mov [r14 + ITEM.modified], rax
    JSTR rbx, "timestamp"
    test rax, rax
    jz .read
    mov rdi, rax
    mov rsi, rdx
    call sstore_timestamp_parse
    test edx, edx
    jz .read
    mov [r14 + ITEM.modified], rax
.read:
    lea rdi, [.scratch]
    mov rsi, [.path]
    mov rdx, [.plen]
    xor ecx, ecx
    call file_read
    test rax, rax
    js .done
    mov [.lines], rax
    add rax, rdx
    mov [.lines + 8], rax
    ; past the header line
    mov qword [.header], 0
.line:
    mov rax, [.lines]
    test rax, rax
    jz .finish
    mov rsi, [.lines + 8]
    sub rsi, rax
    mov rdi, rax
    mov edx, 10
    call str_find_byte
    mov r12, [.lines]
    test rax, rax
    js .last
    mov r13, rax
    lea rax, [r12 + rax + 1]
    mov [.lines], rax
    jmp .parse
.last:
    mov r13, [.lines + 8]
    sub r13, r12
    mov qword [.lines], 0
.parse:
    lea rdi, [.scratch]
    call arena_mark
    mov [.mark1], rax
    mov [.mark2], rdx
    lea rdi, [.scratch]
    mov rsi, r12
    mov rdx, r13
    call sstore_parse_line
    test rax, rax
    jz .release
    mov rbx, rax
    cmp qword [.header], 0
    jne .entry
    ; the first object is the header
    mov qword [.header], 1
    jmp .release
.entry:
    mov rdi, rbx
    LSTR rsi, rdx, "session_info"
    call sutil_type_is
    test eax, eax
    jz .message
    mov rdi, rbx
    LSTR rsi, rdx, "name"
    call sutil_get_str
    mov rdi, rax
    mov rsi, rdx
    call str_trim_js
    mov r12, rax
    mov r13, rdx
    KEEP ITEM.name, r12, r13
    jmp .release
.message:
    mov rdi, rbx
    LSTR rsi, rdx, "message"
    call sutil_type_is
    test eax, eax
    jz .release
    JGET rbx, "message"
    mov r12, rax
    mov rdi, rax
    LSTR rsi, rdx, "role"
    call sutil_get_str
    mov r13, rax
    push rdx
    push rdx
    STREQ r13, [rsp], "system"
    jnz .skip_system
    inc qword [r14 + ITEM.count]
    STREQ r13, [rsp], "user"
    mov r15d, eax                   ; 1: the user
    jnz .spoken
    STREQ r13, [rsp], "assistant"
    jz .skip_system
.spoken:
    add rsp, 16
    JGET r12, "content"
    test rax, rax
    jz .unstarted
    mov r13, rax
    ; when something was last said
    JGET r12, "timestamp"
    mov rdi, rax
    call json_i64
    test edx, edx
    jz .entry_time
    test rax, rax
    jns .active
.entry_time:
    mov rdi, rbx
    LSTR rsi, rdx, "timestamp"
    call sutil_get_str
    mov rdi, rax
    mov rsi, rdx
    call sstore_timestamp_parse
    test edx, edx
    jz .text_of
.active:
    cmp rax, [.activity]
    jbe .text_of
    mov [.activity], rax
.text_of:
    mov qword [.txt + BUF.len], 0
    mov rdi, r13
    lea rsi, [.txt]
    call content_text
    test r15d, r15d
    jz .search_text
    cmp qword [r14 + ITEM.first + 8], 0
    jne .search_text
    mov r12, [.search + BUF.len]
    lea rdi, [.search]
    mov rsi, [.txt + BUF.ptr]
    mov rdx, [.txt + BUF.len]
    call clean_append
    mov rbx, [.search + BUF.len]
    sub rbx, r12
    mov r13, [.search + BUF.ptr]
    add r13, r12
    KEEP ITEM.first, r13, rbx
    mov [.search + BUF.len], r12
.search_text:
    lea rdi, [.search]
    mov esi, ' '
    call buf_byte
    lea rdi, [.search]
    mov rsi, [.txt + BUF.ptr]
    mov rdx, [.txt + BUF.len]
    call buf_append
.unstarted:
    xor r15d, r15d
    jmp .release
.skip_system:
    add rsp, 16
    xor r15d, r15d
.release:
    lea rdi, [.scratch]
    mov rsi, [.mark1]
    mov rdx, [.mark2]
    call arena_release
    jmp .line
.finish:
    mov rax, [.activity]
    test rax, rax
    jz .compose
    mov [r14 + ITEM.modified], rax
.compose:
    ; "{id} {name} {texts} {folder}" in lower case (ASCII)
    mov qword [.txt + BUF.len], 0
%macro PIECE 2
    lea rdi, [.txt]
    mov rsi, %1
    mov rdx, %2
    call buf_append
%endmacro
    PIECE [r14 + ITEM.id], [r14 + ITEM.id + 8]
    lea rdi, [.txt]
    mov esi, ' '
    call buf_byte
    PIECE [r14 + ITEM.name], [r14 + ITEM.name + 8]
    lea rdi, [.txt]
    mov esi, ' '
    call buf_byte
    PIECE [.search + BUF.ptr], [.search + BUF.len]
    lea rdi, [.txt]
    mov esi, ' '
    call buf_byte
    PIECE [r14 + ITEM.cwd], [r14 + ITEM.cwd + 8]
    mov qword [.search + BUF.len], 0
    lea rdi, [.search]
    mov rsi, [.txt + BUF.ptr]
    mov rdx, [.txt + BUF.len]
    call str_lower
    KEEP ITEM.search, [.search + BUF.ptr], [.search + BUF.len]
    mov r15, r14
.done:
    lea rdi, [.search]
    call buf_free
    lea rdi, [.txt]
    call buf_free
    lea rdi, [.scratch]
    call arena_free
    mov rax, r15
    LEAVE
%undef .arena
%undef .path
%undef .plen
%undef .prefix
%undef .pre
%undef .item
%undef .scratch
%undef .lines
%undef .search
%undef .txt
%undef .activity
%undef .mark1
%undef .mark2
%undef .header
%undef .stat

; scan_dir: summaries of the sessions of one folder.
; in  rdi = BUF* of ITEM pointers, rsi, rdx = folder, rcx = STR* project folder or 0 (keep
;     all), r8, r9 = id prefix (r8 = 0: any)     out rax = 0 / negative
PRIV scan_dir
    ENTER 64
    mov [L(0)], rdi
    mov [L(8)], rsi
    mov [L(16)], rdx
    mov [L(24)], rcx
    mov [L(32)], r8
    mov [L(40)], r9
    lea rdi, [arena_perm]
    call dir_list
    cmp rax, -ENOENT
    je .ok
    cmp rax, -ENOTDIR
    je .ok
    test rax, rax
    js .out
    mov r12, rax
    mov r13, rdx
    xor r14d, r14d
.next:
    cmp r14, r13
    jae .ok
    imul rax, r14, DIRENT_size
    lea r15, [r12 + rax]
    inc r14
    mov rdi, [r15 + DIRENT.ptr]
    mov rsi, [r15 + DIRENT.len]
    call jsonl
    test eax, eax
    jz .next
    mov rdi, [L(8)]
    mov rsi, [L(16)]
    mov rdx, [r15 + DIRENT.ptr]
    mov rcx, [r15 + DIRENT.len]
    call sutil_join
    mov rsi, rax
    lea rdi, [arena_perm]
    mov rcx, [L(32)]
    mov r8, [L(40)]
    call inspect
    test rax, rax
    jz .next
    mov r15, rax
    mov rcx, [L(24)]
    test rcx, rcx
    jz .keep
    mov rdi, [r15 + ITEM.cwd]
    mov rsi, [r15 + ITEM.cwd + 8]
    mov rdx, [rcx]
    mov rcx, [rcx + 8]
    mov r8d, 1
    call matches
    test eax, eax
    jz .next
.keep:
    mov [L(48)], r15
    mov rdi, [L(0)]
    lea rsi, [L(48)]
    mov edx, 8
    call buf_append
    jmp .next
.ok:
    xor eax, eax
.out:
    LEAVE

; slist_scan: summaries of a project's sessions, or of every project's.
; in  rdi = BUF* of ITEM pointers, rsi = ARGS*, rdx = STR* project folder, rcx = 1 all,
;     r8, r9 = id prefix (r8 = 0: any)      out rax = 0 / negative
FUNC slist_scan
    ENTER 96
    %define .items  L(0)
    %define .project L(8)
    %define .all    L(16)
    %define .prefix L(24)
    %define .pre    L(32)
    %define .dirs   L(40)           ; 40 bytes
    mov [.items], rdi
    mov [.project], rdx
    mov [.all], rcx
    mov [.prefix], r8
    mov [.pre], r9
    mov rdi, rsi
    mov rsi, rdx
    lea rdx, [.dirs]
    call slist_dirs
    JERR .out
    cmp qword [.all], 0
    je .one
    cmp qword [.dirs + 32], 0
    jne .custom_all
    mov rdi, [.dirs]
    mov rsi, [.dirs + 8]
    call path_dir
    mov r14, rax
    mov r15, rdx
    lea rdi, [arena_perm]
    mov rsi, rax
    call dir_list
    cmp rax, -ENOENT
    je .ok
    test rax, rax
    js .out
    mov r12, rax
    mov r13, rdx
    xor ebx, ebx
.sub:
    cmp rbx, r13
    jae .ok
    imul rax, rbx, DIRENT_size
    inc rbx
    mov rdx, [r12 + rax + DIRENT.ptr]
    mov rcx, [r12 + rax + DIRENT.len]
    mov rdi, r14
    mov rsi, r15
    call sutil_join
    mov rsi, rax
    mov rdi, [.items]
    xor ecx, ecx
    mov r8, [.prefix]
    mov r9, [.pre]
    call scan_dir
    JERR .out
    jmp .sub
.custom_all:
    xor ecx, ecx
    jmp .scan
.one:
    xor ecx, ecx
    cmp qword [.dirs + 16], 0
    je .scan
    mov rcx, [.project]
.scan:
    mov rdi, [.items]
    mov rsi, [.dirs]
    mov rdx, [.dirs + 8]
    mov r8, [.prefix]
    mov r9, [.pre]
    call scan_dir
    JERR .out
.ok:
    xor eax, eax
.out:
    LEAVE
%undef .items
%undef .project
%undef .all
%undef .prefix
%undef .pre
%undef .dirs

; slist_lookup: the best session whose id starts with a query.
; in  rdi = ARGS*, rsi = STR* project folder, rdx = 1 all folders, rcx, r8 = query
; out rax = path, rdx = its length, rcx = folder it was started in, r8 = length; rax = 0 none
FUNC slist_lookup
    ENTER 80
    %define .items  L(0)            ; BUF
    %define .query  L(24)
    %define .qlen   L(32)
    %define .tie    L(40)
    mov [.query], rcx
    mov [.qlen], r8
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    xor eax, eax
    mov [.items], rax
    mov [.items + 8], rax
    mov [.items + 16], rax
    call configured_tie
    mov qword [.tie], 0
    test eax, eax
    jnz .scan
    mov [.tie], r13
.scan:
    lea rdi, [.items]
    mov rsi, rbx
    mov rdx, r12
    mov rcx, r13
    mov r8, [.query]
    mov r9, [.qlen]
    call slist_scan
    JERR .out
    xor r14d, r14d                  ; best
    xor r15d, r15d                  ; its exactness
    xor r13d, r13d                  ; index
.next:
    cmp r13, [.items + BUF.len]
    jae .done
    mov rax, [.items + BUF.ptr]
    mov rbx, [rax + r13]
    add r13, 8
    mov rdi, [rbx + ITEM.id]
    mov rsi, [rbx + ITEM.id + 8]
    mov rdx, [.query]
    mov rcx, [.qlen]
    call str_eq
    mov r12d, eax
    test r14, r14
    jz .take
    cmp r12d, r15d
    jl .next
    jg .take
    mov rax, [rbx + ITEM.modified]
    cmp rax, [r14 + ITEM.modified]
    jb .next
    ja .take
    cmp qword [.tie], 0
    je .name
    mov rax, [rbx + ITEM.file_modified]
    cmp rax, [r14 + ITEM.file_modified]
    jb .next
    ja .take
.name:
    mov rdi, [rbx + ITEM.path]
    mov rsi, [rbx + ITEM.path + 8]
    call path_base
    push rax
    push rdx
    mov rdi, [r14 + ITEM.path]
    mov rsi, [r14 + ITEM.path + 8]
    call path_base
    mov rcx, rdx
    mov rdx, rax
    pop rsi
    pop rdi
    call str_cmp
    test eax, eax
    js .next
.take:
    mov r14, rbx
    mov r15d, r12d
    jmp .next
.done:
    lea rdi, [.items]
    call buf_free
    xor eax, eax
    test r14, r14
    jz .out
    mov rax, [r14 + ITEM.path]
    mov rdx, [r14 + ITEM.path + 8]
    mov rcx, [r14 + ITEM.cwd]
    mov r8, [r14 + ITEM.cwd + 8]
.out:
    LEAVE
%undef .items
%undef .query
%undef .qlen
%undef .tie

; configured_tie: is a session folder configured?  in rbx = ARGS*  out eax
PRIV configured_tie
    sub rsp, 8
    mov rdi, rbx
    call configured
    test rax, rax
    setnz al
    movzx eax, al
    add rsp, 8
    ret

; newest first, then by path
PRIV by_time
    mov rdi, [rdi]
    mov rsi, [rsi]
    mov rax, [rdi + ITEM.modified]
    cmp rax, [rsi + ITEM.modified]
    ja .before
    jb .after
    mov rdx, [rsi + ITEM.path]
    mov rcx, [rsi + ITEM.path + 8]
    mov rsi, [rdi + ITEM.path + 8]
    mov rdi, [rdi + ITEM.path]
    jmp str_cmp
.before:
    mov eax, -1
    ret
.after:
    mov eax, 1
    ret

; sess_list: summaries, newest first.
; in  rdi = ARENA*, rsi = ARGS*, edx = 1 for all folders
; out rax = array of {path,id,parentSession?,cwd,name,firstMessage,searchText,modified,
;     fileModified,messageCount}; negative error
FUNC sess_list
    ENTER 80
    mov rbx, rdi
    mov r12, rsi
    mov r13d, edx
    xor eax, eax
    mov [L(0)], rax
    mov [L(8)], rax
    mov [L(16)], rax
    lea rdi, [arena_perm]
    call sys_cwd
    mov [L(24)], rax
    mov [L(32)], rdx
    lea rdi, [L(0)]
    mov rsi, r12
    lea rdx, [L(24)]
    mov rcx, r13
    xor r8d, r8d
    xor r9d, r9d
    call slist_scan
    JERR .out
    mov rdi, [L(BUF.ptr)]
    mov rsi, [L(BUF.len)]
    shr rsi, 3
    mov edx, 8
    lea rcx, [by_time]
    xor r8d, r8d
    cmp rsi, 2
    jb .sorted
    call mem_sort
.sorted:
    mov rdi, rbx
    call json_new_arr
    mov r14, rax
    xor r13d, r13d
.item:
    cmp r13, [L(BUF.len)]
    jae .done
    mov rax, [L(BUF.ptr)]
    mov r12, [rax + r13]
    add r13, 8
    mov rdi, rbx
    call json_new_obj
    mov r15, rax
%macro FIELD 2
    mov rdi, rbx
    mov rsi, [r12 + %2]
    mov rdx, [r12 + %2 + 8]
    call arena_dup
    mov r8, rax
    mov r9, rdx
    mov rdi, rbx
    mov rsi, r15
    LSTR rdx, rcx, %1
    call json_set_str
%endmacro
    FIELD "path", ITEM.path
    FIELD "id", ITEM.id
    cmp qword [r12 + ITEM.parent], 0
    je .no_parent
    FIELD "parentSession", ITEM.parent
.no_parent:
    FIELD "cwd", ITEM.cwd
    FIELD "name", ITEM.name
    FIELD "firstMessage", ITEM.first
    FIELD "searchText", ITEM.search
%macro NUMBER 2
    mov rdi, rbx
    mov rsi, r15
    mov r8, [r12 + %2]
    LSTR rdx, rcx, %1
    call json_set_i64
%endmacro
    NUMBER "modified", ITEM.modified
    NUMBER "fileModified", ITEM.file_modified
    NUMBER "messageCount", ITEM.count
    mov rdi, r14
    mov rsi, r15
    call json_push
    jmp .item
.done:
    mov rax, r14
.out:
    mov rbx, rax
    lea rdi, [L(0)]
    call buf_free
    mov rax, rbx
    LEAVE
