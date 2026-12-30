; Pi v3 session files (session.rs): one JSON object per line, a header first, then a tree
; of entries joined by parentId. A session lives in its own arena (struct SESS).
%include "inc/typo.inc"
%include "src/session.inc"

section .bss
alignb 16
g_sess:     resq 1                  ; the open session, 0 before sess_open

section .text

; ---- creating and freeing ----

; new_struct: an empty SESS with its arena.  out rax = SESS*
PRIV new_struct
    sub rsp, 24
    mov qword [rsp], 0
    mov rdi, rsp
    mov esi, SESS_size
    call arena_zalloc
    mov rcx, [rsp]
    mov [rax + SESS.arena], rcx
    mov [rsp + 8], rax
    lea rdi, [rax + SESS.arena]
    call json_new_arr
    mov rcx, [rsp + 8]
    mov [rcx + SESS.entries], rax
    lea rdi, [rcx + SESS.arena]
    call json_new_obj
    mov rcx, [rsp + 8]
    mov [rcx + SESS.byid], rax
    mov rax, rcx
    add rsp, 24
    ret

; sstore_free: give a session back.  in rdi = SESS* or 0
FUNC sstore_free
    test rdi, rdi
    jz .none
    push rbx
    sub rsp, 16
    mov rbx, rdi
    lea rdi, [rbx + SESS.pending]
    call buf_free
    mov rax, [rbx + SESS.arena]
    mov [rsp], rax
    mov rdi, rsp
    call arena_free
    add rsp, 16
    pop rbx
.none:
    ret

; sstore_header: header node of a new session.
; in  rdi = ARENA*, rsi, rdx = id (rsi = 0: a new one), rcx, r8 = folder
; out rax = node; negative error
FUNC sstore_header
    ENTER 64
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    mov r14, rcx
    mov r15, r8
    test r12, r12
    jnz .have_id
    mov rdi, rbx
    mov esi, 40
    call arena_alloc
    mov r12, rax
    mov rdi, rax
    call uuid_v7
    JERR .out
    mov r12, rax
    mov r13, rdx
.have_id:
    mov rdi, rbx
    call json_new_obj
    mov [L(0)], rax
    mov rdi, rbx
    mov rsi, rax
    LSTR rdx, rcx, "type"
    LSTR r8, r9, "session"
    call json_set_str
    mov rdi, rbx
    mov rsi, [L(0)]
    LSTR rdx, rcx, "version"
    mov r8d, 3
    call json_set_i64
    mov rdi, rbx
    mov rsi, r12
    mov rdx, r13
    call arena_dup
    mov r8, rax
    mov r9, r13
    mov rdi, rbx
    mov rsi, [L(0)]
    LSTR rdx, rcx, "id"
    call json_set_str
    mov rdi, rbx
    call new_timestamp
    mov r8, rax
    mov r9d, 24
    mov rdi, rbx
    mov rsi, [L(0)]
    LSTR rdx, rcx, "timestamp"
    call json_set_str
    mov rdi, rbx
    mov rsi, r14
    mov rdx, r15
    call arena_dup
    mov r8, rax
    mov r9, r15
    mov rdi, rbx
    mov rsi, [L(0)]
    LSTR rdx, rcx, "cwd"
    call json_set_str
    mov rax, [L(0)]
.out:
    LEAVE

; new_timestamp: the time now as text.  in rdi = ARENA*  out rax = 24 bytes
PRIV new_timestamp
    push rbx
    mov esi, 32
    call arena_alloc
    mov rbx, rax
    call time_now_ms
    mov rdi, rax
    mov rsi, rbx
    call time_iso
    pop rbx
    ret

; file_name_in: "<folder>/<timestamp with - for : and .>_<id>.jsonl" in the arena.
; in  rdi = ARENA*, rsi, rdx = folder, rcx = header node     out rax, rdx
PRIV file_name_in
    ENTER BUF_size + 40
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    mov r14, rcx
    xor eax, eax
    mov [L(0)], rax
    mov [L(8)], rax
    mov [L(16)], rax
    test r13, r13
    jz .name
    lea rdi, [L(0)]
    mov rsi, r12
    mov rdx, r13
    call buf_append
    cmp byte [r12 + r13 - 1], '/'
    je .name
    lea rdi, [L(0)]
    mov esi, '/'
    call buf_byte
.name:
    mov r15, [L(BUF.len)]
    JSTR r14, "timestamp"
    mov rsi, rax
    lea rdi, [L(0)]
    call buf_append
    mov rdi, [L(BUF.ptr)]
    add rdi, r15
    mov rsi, [L(BUF.len)]
    sub rsi, r15
    mov r12, rdi
    mov r13, rsi
    mov dl, ':'
    mov cl, '-'
    call sutil_replace_byte
    mov rdi, r12
    mov rsi, r13
    mov dl, '.'
    mov cl, '-'
    call sutil_replace_byte
    lea rdi, [L(0)]
    mov esi, '_'
    call buf_byte
    JSTR r14, "id"
    lea rdi, [L(0)]
    mov rsi, rax
    call buf_append
    lea rdi, [L(0)]
    LSTR rsi, rdx, ".jsonl"
    call buf_append
    mov rdi, rbx
    lea rsi, [L(0)]
    call buf_dup
    mov r12, rax
    mov r13, rdx
    lea rdi, [L(0)]
    call buf_free
    mov rax, r12
    mov rdx, r13
    LEAVE

; queue_line: append a node as one line to the pending text.  in rdi = SESS*, rsi = node
PRIV queue_line
    push rbx
    mov rbx, rdi
    lea rdi, [rbx + SESS.pending]
    call json_write
    lea rdi, [rbx + SESS.pending]
    mov esi, 10
    call buf_byte
    pop rbx
    ret

; sstore_fresh: a new session.
; in  rdi = STR* id or 0, rsi = STR* folder of the project, rdx = STR* folder for the file
;     or 0, rcx = STR* file path or 0. Without file and folder it stays in memory.
; out rax = SESS*; negative error
FUNC sstore_fresh
    ENTER 16
    mov r12, rdi
    mov r13, rsi
    mov r14, rdx
    mov r15, rcx
    call new_struct
    mov rbx, rax
    xor esi, esi
    xor edx, edx
    test r12, r12
    jz .header
    mov rsi, [r12 + STR.ptr]
    mov rdx, [r12 + STR.len]
.header:
    lea rdi, [rbx + SESS.arena]
    mov rcx, [r13 + STR.ptr]
    mov r8, [r13 + STR.len]
    call sstore_header
    JERR .fail
    mov [rbx + SESS.header], rax
    test r15, r15
    jz .folder
    mov rsi, [r15 + STR.ptr]
    test rsi, rsi
    jz .folder
    lea rdi, [rbx + SESS.arena]
    mov rdx, [r15 + STR.len]
    call arena_dup
    jmp .path
.folder:
    test r14, r14
    jz .done
    cmp qword [r14 + STR.ptr], 0
    je .done
    lea rdi, [rbx + SESS.arena]
    mov rsi, [r14 + STR.ptr]
    mov rdx, [r14 + STR.len]
    mov rcx, [rbx + SESS.header]
    call file_name_in
.path:
    mov [rbx + SESS.path + STR.ptr], rax
    mov [rbx + SESS.path + STR.len], rdx
    mov rdi, rbx
    mov rsi, [rbx + SESS.header]
    call queue_line
.done:
    mov rax, rbx
    LEAVE
.fail:
    mov r12, rax
    mov rdi, rbx
    call sstore_free
    mov rax, r12
    LEAVE

; ---- the tree ----

; index_entry: remember an entry under its id.  in rdi = SESS*, rsi = entry node
PRIV index_entry
    push rbx
    push r12
    push r13
    push r14
    sub rsp, 8
    mov rbx, rdi
    mov r12, rsi
    JGET r12, "id"
    test rax, rax
    jz .out
    lea rdi, [rbx + SESS.arena]
    mov rsi, rax
    call sutil_dump
    mov r13, rax
    mov r14, rdx
    lea rdi, [rbx + SESS.arena]
    call json_new_null
    mov [rax + JN.ptr], r12
    mov r8, rax
    lea rdi, [rbx + SESS.arena]
    mov rsi, [rbx + SESS.byid]
    mov rdx, r13
    mov rcx, r14
    call json_set
.out:
    add rsp, 8
    pop r14
    pop r13
    pop r12
    pop rbx
    ret

; add_entry: append an entry node (in the session's arena) to the list.
; in  rdi = SESS*, rsi = entry
PRIV add_entry
    push rbx
    push r12
    sub rsp, 8
    mov rbx, rdi
    mov r12, rsi
    mov rdi, [rbx + SESS.entries]
    call json_push
    mov rdi, rbx
    mov rsi, r12
    call index_entry
    add rsp, 8
    pop r12
    pop rbx
    ret

; sstore_lookup: the wrapper of an id.  in rdi = SESS*, rsi = id node  out rax = wrapper or 0
FUNC sstore_lookup
    ENTER BUF_size + 8
    mov rbx, rdi
    mov r12, rsi
    xor eax, eax
    mov [L(0)], rax
    mov [L(8)], rax
    mov [L(16)], rax
    lea rdi, [L(0)]
    mov rsi, r12
    call json_write
    mov rdi, [rbx + SESS.byid]
    mov rsi, [L(BUF.ptr)]
    mov rdx, [L(BUF.len)]
    call json_get
    mov r13, rax
    lea rdi, [L(0)]
    call buf_free
    mov rax, r13
    LEAVE

; sstore_path: the entries from a leaf towards the root, following parentId; a loop ends
; the walk.
; in  rdi = SESS*, rsi = id node or 0, rdx = BUF* that receives entry pointers
FUNC sstore_path
    ENTER 16
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    mov rax, [r13 + BUF.len]
    mov [L(0)], rax                 ; where our rows begin
.next:
    mov rdi, r12
    call sutil_truthy
    test eax, eax
    jz .unmark
    mov rdi, rbx
    mov rsi, r12
    call sstore_lookup
    test rax, rax
    jz .unmark
    cmp byte [rax + JN.flag], 0
    jne .unmark
    mov byte [rax + JN.flag], 1
    mov r14, rax
    mov r15, [rax + JN.ptr]
    mov [L(8)], r15
    mov rdi, r13
    lea rsi, [L(8)]
    mov edx, 8
    call buf_append
    JGET r15, "parentId"
    mov r12, rax
    jmp .next
.unmark:
    mov r12, [L(0)]
.clear:
    cmp r12, [r13 + BUF.len]
    jae .out
    mov rax, [r13 + BUF.ptr]
    mov r14, [rax + r12]
    JGET r14, "id"
    mov rdi, rbx
    mov rsi, rax
    call sstore_lookup
    test rax, rax
    jz .skip
    mov byte [rax + JN.flag], 0
.skip:
    add r12, 8
    jmp .clear
.out:
    LEAVE

; ---- reading ----

; sstore_parse_line: one record of a session file, or 0 when it is not a JSON object.
; in  rdi = ARENA*, rsi, rdx = line      out rax = node or 0
FUNC sstore_parse_line
    ENTER BUF_size + 8
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    xor eax, eax
    mov [L(0)], rax
    mov [L(8)], rax
    mov [L(16)], rax
    mov rdi, r12
    mov rsi, r13
    call utf8_check
    cmp rax, r13
    je .text
    lea rdi, [L(0)]
    mov rsi, r12
    mov rdx, r13
    call utf8_lossy
    mov r12, [L(BUF.ptr)]
    mov r13, [L(BUF.len)]
.text:
    cmp r13, 3                      ; byte order marks at the start
    jb .parse
    cmp word [r12], 0xbbef
    jne .parse
    cmp byte [r12 + 2], 0xbf
    jne .parse
    add r12, 3
    sub r13, 3
    jmp .text
.parse:
    mov rdi, rbx
    mov rsi, r12
    mov rdx, r13
    call json_parse_copy
    test rax, rax
    js .none
    cmp byte [rax + JN.type], JT_OBJ
    je .done
.none:
    xor eax, eax
.done:
    mov r14, rax
    lea rdi, [L(0)]
    call buf_free
    mov rax, r14
    LEAVE

; blank: is a line only ASCII white space?  in rdi, rsi = line  out eax
PRIV blank
    test rsi, rsi
    jz .yes
    mov al, [rdi]
    cmp al, ' '
    je .step
    cmp al, 9
    jb .no
    cmp al, 13
    ja .no
    cmp al, 11
    je .no
.step:
    inc rdi
    dec rsi
    jmp blank
.yes:
    mov eax, 1
    ret
.no:
    xor eax, eax
    ret

; next_line: split at newlines.
; in  rdi = ptr to {position, end} qwords   out rax, rdx = line; rax = 0 after the last one
PRIV next_line
    push rbx
    mov rbx, rdi
    mov rax, [rbx]
    test rax, rax
    jz .out
    mov rdi, rax
    mov rsi, [rbx + 8]
    sub rsi, rax
    mov edx, 10
    call str_find_byte
    test rax, rax
    js .last
    mov rdx, rax
    mov rax, [rbx]
    lea rcx, [rax + rdx + 1]
    mov [rbx], rcx
    jmp .out
.last:
    mov rax, [rbx]
    mov rdx, [rbx + 8]
    sub rdx, rax
    mov qword [rbx], 0
.out:
    pop rbx
    ret

; valid_header: {type: "session", id: text}.  in rdi = node or 0  out eax
PRIV valid_header
    push rbx
    mov rbx, rdi
    test rdi, rdi
    jz .no
    LSTR rsi, rdx, "session"
    call sutil_type_is
    test eax, eax
    jz .no
    JGET rbx, "id"
    test rax, rax
    jz .no
    cmp byte [rax + JN.type], JT_STR
    jne .no
    mov eax, 1
    pop rbx
    ret
.no:
    xor eax, eax
    pop rbx
    ret

; header_version: in rdi = header  out rax = 1 when it says 3 or more, 0 older
PRIV is_current
    sub rsp, 8
    JGET rdi, "version"
    mov rdi, rax
    call json_f64
    test eax, eax
    jz .old
    mov rax, __float64__(3.0)
    movq xmm1, rax
    ucomisd xmm0, xmm1
    jb .old
    mov eax, 1
    add rsp, 8
    ret
.old:
    xor eax, eax
    add rsp, 8
    ret

; sstore_read_header: the header at the start of a session file, scanning at most 1 MiB.
; in  rdi = ARENA*, rsi, rdx = path      out rax = header node, or 0
FUNC sstore_read_header
    ENTER BUF_size + STAT_size + 64
    mov r12, rdi
    mov r13, rsi
    mov r14, rdx
    mov qword [L(0)], 0
    mov qword [L(8)], 0
    mov qword [L(16)], 0
    xor r15d, r15d                  ; result
    mov rdi, rsi
    mov rsi, rdx
    lea rdx, [L(BUF_size)]
    call file_stat
    test rax, rax
    js .done
    mov eax, [L(BUF_size + STAT.mode)]
    and eax, S_IFMT
    cmp eax, S_IFREG
    jne .done
    mov rdi, r13
    mov rsi, r14
    call file_open_read
    JERR .done
    mov ebx, eax
    mov r13, 0                      ; offset of the first unread line
.read:
    lea rdi, [L(0)]
    mov esi, 8192
    call buf_reserve
    mov edi, ebx
    mov rsi, rax
    mov edx, 8192
    call sys_read
    test rax, rax
    js .close
    add [L(BUF.len)], rax
    mov r14, rax                    ; 0 at the end of the file
.line:
    mov rdi, [L(BUF.ptr)]
    add rdi, r13
    mov rsi, [L(BUF.len)]
    sub rsi, r13
    jz .more
    mov edx, 10
    call str_find_byte
    test rax, rax
    js .partial
    inc rax
    jmp .take
.partial:
    test r14, r14
    jnz .more
    mov rax, [L(BUF.len)]
    sub rax, r13
.take:
    mov rdx, rax
    lea rcx, [r13 + rax]
    cmp rcx, (1 << 20) + 1          ; the limit is reached inside this line
    jge .close
    mov rsi, [L(BUF.ptr)]
    add rsi, r13
    mov r13, rcx
    mov rdi, r12
    call sstore_parse_line
    test rax, rax
    jz .line
    mov r15, rax
    mov rdi, rax
    call valid_header
    test eax, eax
    jnz .close
    xor r15d, r15d
    jmp .close
.more:
    test r14, r14
    jz .close
    cmp qword [L(BUF.len)], (1 << 20) + 1
    jle .read
.close:
    mov edi, ebx
    call sys_close
.done:
    lea rdi, [L(0)]
    call buf_free
    mov rax, r15
    LEAVE

; from_raw: build a session from the text of a version 3 file.
; in  rdi, rsi = path (empty: in memory), rdx, rcx = text
; out rax = SESS*; -E_MSG
PRIV from_raw
    ENTER 96
    %define .lines  L(0)            ; position, end
    %define .corrupt L(16)
    %define .branch L(32)           ; BUF
    %define .raw    L(56)
    %define .rlen   L(64)
    %define .cut    L(72)
    mov r12, rdi
    mov r13, rsi
    mov [.raw], rdx
    mov [.rlen], rcx
    mov [.lines], rdx
    add rcx, rdx
    mov [.lines + 8], rcx
    mov qword [.corrupt], 0
    mov qword [.cut], 0
    mov qword [.branch], 0
    mov qword [.branch + 8], 0
    mov qword [.branch + 16], 0
    call new_struct
    mov rbx, rax
    lea rdi, [rbx + SESS.arena]
    mov rsi, r12
    mov rdx, r13
    call arena_dup
    mov [rbx + SESS.path + STR.ptr], rax
    mov [rbx + SESS.path + STR.len], rdx
    xor r14d, r14d                  ; header
    xor r15d, r15d                  ; last record
.line:
    lea rdi, [.lines]
    call next_line
    test rax, rax
    jz .read
    mov r12, rax
    mov r13, rdx
    lea rdi, [rbx + SESS.arena]
    mov rsi, rax
    call sstore_parse_line
    test rax, rax
    jnz .record
    mov rdi, r12
    mov rsi, r13
    call blank
    test eax, eax
    jnz .line
    inc qword [.corrupt]
    jmp .line
.record:
    test r14, r14
    jnz .entry
    mov r14, rax
    jmp .line
.entry:
    mov r15, rax
    mov rdi, rbx
    mov rsi, rax
    call add_entry
    jmp .line
.read:
    test r14, r14
    jz .empty
    mov rdi, r14
    call valid_header
    test eax, eax
    jz .old
    mov rdi, r14
    call is_current
    test eax, eax
    jz .old
    mov [rbx + SESS.header], r14
    xor eax, eax
    test r15, r15
    jz .leaf
    JGET r15, "id"
.leaf:
    mov [rbx + SESS.leaf], rax
    mov rdi, rbx
    mov rsi, rax
    lea rdx, [.branch]
    call sstore_path
    ; a loop or a lost parent at the top of the branch
    mov r12, [.branch + BUF.len]
    test r12, r12
    jz .unanswered
    mov rax, [.branch + BUF.ptr]
    mov r13, [rax + r12 - 8]        ; the entry nearest the root
    JGET r13, "parentId"
    mov r13, rax
    mov rdi, rax
    call sutil_truthy
    test eax, eax
    jz .unanswered
    xor r14d, r14d
.cycle:
    cmp r14, r12
    jae .missing
    mov rax, [.branch + BUF.ptr]
    mov r15, [rax + r14]
    JGET r15, "id"
    mov rdi, rax
    mov rsi, r13
    call json_eq
    test eax, eax
    jnz .loops
    add r14, 8
    jmp .cycle
.missing:
    cmp qword [.corrupt], 0
    je .unanswered
    mov qword [.cut], 1
    lea rdi, [rbx + SESS.arena]
    mov rsi, r13
    call sutil_dump
    mov rcx, rax
    mov r8, rdx
    ERRLN "Warning: session %s skipped %u malformed JSONL line(s); branch ancestry stopped at missing parent %s.", qword [rbx + SESS.path + STR.ptr], qword [rbx + SESS.path + STR.len], qword [.corrupt], rcx, r8
.unanswered:
    xor r14d, r14d
.ask:
    cmp r14, [.branch + BUF.len]
    jae .tail
    mov rax, [.branch + BUF.ptr]
    mov r15, [rax + r14]
    add r14, 8
    mov rdi, r15
    call asks_or_answers
    test eax, eax
    jz .ask
    JGET r15, "message"
    mov rdi, rax
    LSTR rsi, rdx, "role"
    LSTR rcx, r8, "user"
    call sutil_is
    test eax, eax
    jz .tail
    JGET r15, "id"
    mov [rbx + SESS.unanswered], rax
.tail:
    mov rax, [.rlen]
    mov [rbx + SESS.size], rax
    test rax, rax
    jz .newline
    mov rcx, [.raw]
    cmp byte [rcx + rax - 1], 10
    je .damage
.newline:
    lea rdi, [rbx + SESS.pending]
    mov esi, 10
    call buf_byte
.damage:
    cmp qword [.corrupt], 0
    je .done
    mov rdi, rbx
    mov rsi, [.corrupt]
    mov rdx, [.cut]
    call damage_note
.done:
    lea rdi, [.branch]
    call buf_free
    mov rax, rbx
    LEAVE
.loops:
    ERRF "Cycle in session tree: %s cannot be opened because its history loops. Start a new session with /new, or run typo without --session or -c.", qword [rbx + SESS.path + STR.ptr], qword [rbx + SESS.path + STR.len]
    jmp .fail
.empty:
    ERRF "Empty or invalid session file"
    jmp .fail
.old:
    ERRF "Expected Pi v3 or newer session file"
.fail:
    mov r12, rax
    lea rdi, [.branch]
    call buf_free
    mov rdi, rbx
    call sstore_free
    mov rax, r12
    LEAVE
%undef .lines
%undef .corrupt
%undef .branch
%undef .raw
%undef .rlen
%undef .cut

; damage_note: "N lines of this session could not be read. ..."
; in  rdi = SESS*, rsi = lines, rdx = 1 when the branch was cut
PRIV damage_note
    ENTER BUF_size + 8
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    xor eax, eax
    mov [L(0)], rax
    mov [L(8)], rax
    mov [L(16)], rax
    lea rdi, [L(0)]
    mov rsi, r12
    call buf_u64
    lea rdi, [L(0)]
    LSTR rsi, rdx, " lines"
    cmp r12, 1
    jne .lines
    dec rdx
.lines:
    call buf_append
    lea rdi, [L(0)]
    LSTR rsi, rdx, " of this session could not be read. The rest was kept; the file was not rewritten."
    test r13, r13
    jz .said
    LSTR rsi, rdx, " of this session could not be read. Messages before the damage are not shown; the file was not rewritten."
.said:
    call buf_append
    lea rdi, [rbx + SESS.arena]
    lea rsi, [L(0)]
    call buf_dup
    mov [rbx + SESS.damage + STR.ptr], rax
    mov [rbx + SESS.damage + STR.len], rdx
    lea rdi, [L(0)]
    call buf_free
    LEAVE

; asks_or_answers: a request, a reply, a tool result or the note about a cut-off one.
; in  rdi = entry       out eax
PRIV asks_or_answers
    push rbx
    mov rbx, rdi
    LSTR rsi, rdx, "message"
    call sutil_type_is
    test eax, eax
    jz .custom
    JGET rbx, "message"
    JSTR rax, "role"
    test rax, rax
    jz .no
    mov rbx, rax
    push rdx
    push rdx
    STREQ rbx, [rsp], "user"
    jnz .yes2
    STREQ rbx, [rsp], "assistant"
    jnz .yes2
    STREQ rbx, [rsp], "toolResult"
    jnz .yes2
    add rsp, 16
.no:
    xor eax, eax
    pop rbx
    ret
.yes2:
    add rsp, 16
    mov eax, 1
    pop rbx
    ret
.custom:
    mov rdi, rbx
    LSTR rsi, rdx, "custom_message"
    call sutil_type_is
    test eax, eax
    jz .no
    mov rdi, rbx
    LSTR rsi, rdx, "customType"
    LSTR rcx, r8, "cut-off-reply"
    call sutil_is
    pop rbx
    ret

; ---- writing ----

; only_renames: is all that waits to be written a new name?  in rdi = SESS*  out eax
PRIV only_renames
    ENTER ARENA_size + 40
    mov rbx, rdi
    mov qword [L(0)], 0
    mov rax, [rbx + SESS.pending + BUF.ptr]
    mov [L(8)], rax
    add rax, [rbx + SESS.pending + BUF.len]
    mov [L(16)], rax
    mov r12d, 1
.line:
    lea rdi, [L(8)]
    call next_line
    test rax, rax
    jz .done
    test rdx, rdx
    jz .line
    lea rdi, [L(0)]
    mov rsi, rax
    call sstore_parse_line
    mov rdi, rax
    test rax, rax
    jz .no
    LSTR rsi, rdx, "session_info"
    call sutil_type_is
    test eax, eax
    jnz .line
.no:
    xor r12d, r12d
.done:
    lea rdi, [L(0)]
    call arena_free
    mov eax, r12d
    LEAVE

; adopt_renames: another process appended to the file. Only new names are accepted; they
; go before the entries still waiting to be written.
; in  rdi = SESS*, esi = fd, rdx = size of the file     out rax = 0 / -E_MSG
PRIV adopt_renames
    ENTER 96
    mov rbx, rdi
    mov r12d, esi
    mov r13, rdx
    sub r13, [rbx + SESS.size]
    jle .conflict
    lea rdi, [rbx + SESS.arena]
    lea rsi, [r13 + 1]
    call arena_alloc
    mov r14, rax
    xor r15d, r15d
.read:
    mov edi, r12d
    lea rsi, [r14 + r15]
    mov rdx, r13
    sub rdx, r15
    mov r10, [rbx + SESS.size]
    add r10, r15
    SYSCALL SYS_pread64
    cmp rax, -EINTR
    je .read
    test rax, rax
    jle .conflict
    add r15, rax
    cmp r15, r13
    jb .read
    mov rdi, r14
    mov rsi, r13
    call utf8_check
    cmp rax, r13
    jne .conflict
    cmp byte [r14 + r13 - 1], 10
    jne .conflict
    ; how many entries are waiting
    xor r15d, r15d
    mov rax, [rbx + SESS.pending + BUF.ptr]
    mov [L(0)], rax
    add rax, [rbx + SESS.pending + BUF.len]
    mov [L(8)], rax
    cmp qword [rbx + SESS.pending + BUF.len], 0
    je .counted
.waiting:
    lea rdi, [L(0)]
    call next_line
    test rax, rax
    jz .counted
    test rdx, rdx
    jz .waiting
    inc r15
    jmp .waiting
.counted:
    mov rax, [rbx + SESS.entries]
    mov rcx, [rax + JN.len]
    xor edx, edx
    sub rcx, r15
    cmovc rcx, rdx
    mov [L(16)], rcx                ; entries to stay in front
    ; detach the waiting ones, add the names, put them back
    mov qword [L(40)], 0            ; previous
    mov rdx, [rax + JN.ptr]
.seek:
    test rcx, rcx
    jz .split
    mov [L(40)], rdx
    mov rdx, [rdx + JN.next]
    dec rcx
    jmp .seek
.split:
    mov [L(48)], rdx                ; first waiting
    mov rsi, [rax + JN.tail]
    mov [L(56)], rsi
    mov rsi, [L(16)]
    mov [rax + JN.len], rsi
    mov rsi, [L(40)]
    mov [rax + JN.tail], rsi
    test rsi, rsi
    jnz .cut
    mov qword [rax + JN.ptr], 0
    jmp .add
.cut:
    mov qword [rsi + JN.next], 0
.add:
    mov rax, r14
    mov [L(0)], rax
    lea rax, [r14 + r13 - 1]        ; without the last newline
    mov [L(8)], rax
.rename:
    lea rdi, [L(0)]
    call next_line
    test rax, rax
    jz .rejoin
    lea rdi, [rbx + SESS.arena]
    mov rsi, rax
    call sstore_parse_line
    test rax, rax
    jz .broken
    mov [L(24)], rax
    mov rdi, rax
    LSTR rsi, rdx, "session_info"
    call sutil_type_is
    test eax, eax
    jz .broken
    JGET qword [L(24)], "id"
    test rax, rax
    jz .broken
    cmp byte [rax + JN.type], JT_STR
    jne .broken
    mov rdi, rbx
    mov rsi, [L(24)]
    call add_entry
    jmp .rename
.broken:
    mov qword [L(32)], 1
    jmp .join
.rejoin:
    mov qword [L(32)], 0
.join:
    mov rax, [rbx + SESS.entries]
    mov rdx, [L(48)]
    test rdx, rdx
    jz .joined
    mov rsi, [rax + JN.tail]
    test rsi, rsi
    jnz .link
    mov [rax + JN.ptr], rdx
    jmp .linked
.link:
    mov [rsi + JN.next], rdx
.linked:
    mov rsi, [L(56)]
    mov [rax + JN.tail], rsi
    add [rax + JN.len], r15
.joined:
    cmp qword [L(32)], 0
    jne .conflict
    add [rbx + SESS.size], r13
    xor eax, eax
    LEAVE
.conflict:
    ERRF "Session changed in another process"
    LEAVE

; path_error: "<path>: <words for the error>".  in rdi = SESS*, rsi = error  out rax
PRIV path_error
    push rbx
    mov rbx, rdi
    mov rdi, rsi
    call err_text
    ERRF "%s: %s", qword [rbx + SESS.path + STR.ptr], qword [rbx + SESS.path + STR.len], rax, rdx
    pop rbx
    ret

; flush: write the waiting lines.  in rdi = SESS*    out rax = 0 / negative
PRIV flush
    ENTER 32
    mov rbx, rdi
    cmp qword [rbx + SESS.path + STR.len], 0
    je .ok
    cmp qword [rbx + SESS.size], 0
    je .open
    mov rdi, [rbx + SESS.path + STR.ptr]
    mov rsi, [rbx + SESS.path + STR.len]
    call sstore_busy
    test eax, eax
    jz .open
    mov rdi, rbx
    call only_renames
    test eax, eax
    jnz .open
    call sess_busy_text
    jmp .out
.open:
    mov rdi, [rbx + SESS.path + STR.ptr]
    mov rsi, [rbx + SESS.path + STR.len]
    call path_dir
    test rdx, rdx
    jz .file
    mov rdi, rax
    mov rsi, rdx
    mov [L(0)], rdi
    mov [L(8)], rsi
    mov edx, 0o777
    call dir_make_all
    test rax, rax
    jns .file
    mov r12, rax
    mov rdi, rax
    call err_text
    ERRF "%s: %s", qword [L(0)], qword [L(8)], rax, rdx
    jmp .out
.file:
    mov edx, O_RDWR | O_APPEND
    cmp qword [rbx + SESS.size], 0
    jne .flags
    or edx, O_CREAT | O_EXCL
.flags:
    mov rdi, [rbx + SESS.path + STR.ptr]
    mov rsi, [rbx + SESS.path + STR.len]
    mov ecx, 0o600
    call sys_open
    test rax, rax
    js .open_failed
    mov r12d, eax
.lock:
    mov edi, r12d
    mov esi, 2                      ; LOCK_EX
    SYSCALL SYS_flock
    cmp rax, -EINTR
    je .lock
    test rax, rax
    js .fail
    mov edi, r12d
    xor esi, esi
    mov edx, 2                      ; SEEK_END
    SYSCALL SYS_lseek
    test rax, rax
    js .fail
    cmp rax, [rbx + SESS.size]
    je .write
    mov rdi, rbx
    mov esi, r12d
    mov rdx, rax
    call adopt_renames
    test rax, rax
    js .close
.write:
    mov edi, r12d
    mov rsi, [rbx + SESS.pending + BUF.ptr]
    mov rdx, [rbx + SESS.pending + BUF.len]
    call sys_write_all
    test rax, rax
    js .undo
    mov edi, r12d
    SYSCALL SYS_fdatasync
    test rax, rax
    js .undo
    mov rax, [rbx + SESS.pending + BUF.len]
    add [rbx + SESS.size], rax
    mov qword [rbx + SESS.pending + BUF.len], 0
    xor eax, eax
    jmp .close
.undo:                              ; while still locked, or no later save can succeed
    mov r13, rax
    cmp qword [rbx + SESS.size], 0
    jne .truncate
    mov rdi, [rbx + SESS.path + STR.ptr]
    mov rsi, [rbx + SESS.path + STR.len]
    call file_unlink
    jmp .undone
.truncate:
    mov edi, r12d
    mov rsi, [rbx + SESS.size]
    SYSCALL SYS_ftruncate
.undone:
    mov rax, r13
    jmp .close
.fail:
.close:
    mov r13, rax
    mov edi, r12d
    call sys_close
    mov rax, r13
    jmp .out
.open_failed:
    mov rdi, rbx
    mov rsi, rax
    call path_error
    jmp .out
.ok:
    xor eax, eax
.out:
    LEAVE

; Who works in a session holds a flock on <agent>/working/<hash of the path>, as session.rs
; does, so that a second Typo writes nothing into it. One hold of this process serves the
; run and every shell command in the same session.
MAX_HOLDS equ 8                     ; a run and the shell commands of one or more sessions
struc HOLD
    .users  resq 1                  ; 0 = free row
    .hash   resq 1
    .fd     resq 1
endstruc
section .bss
alignb 8
holds:      resb HOLD_size * MAX_HOLDS
section .text

; held: the row with a hash.  in rax = hash      out rax = HOLD* or 0
PRIV held
    lea rcx, [holds]
    mov edx, MAX_HOLDS
.next:
    cmp qword [rcx + HOLD.users], 0
    je .skip
    cmp [rcx + HOLD.hash], rax
    je .found
.skip:
    add rcx, HOLD_size
    dec edx
    jnz .next
    xor ecx, ecx
.found:
    mov rax, rcx
    ret

; sess_busy_text: the refusal while another Typo works in the session.  out rax = -E_MSG
FUNC sess_busy_text
    sub rsp, 8
    ERRF "Another Typo is still working in this session. When it is done, open it again with /resume. To go on now, use /new, or start Typo with --fork to work in a copy."
    add rsp, 8
    ret

; sess_hold: hold the open session while something works in it.
; out rax = token for sess_unhold; 0 when there is nothing to hold or no lock can be made, as
;     in a folder that cannot be written; -E_MSG while another Typo works there
FUNC sess_hold
    ENTER 48
    %define .mark   L(0)
    %define .file   L(16)
    %define .hash   L(32)
    mov rbx, [g_sess]
    test rbx, rbx
    jz .nothing
    cmp qword [rbx + SESS.path + STR.len], 0
    je .nothing
    lea rdi, [arena_tmp]
    call arena_mark
    mov [.mark], rax
    mov [.mark + 8], rdx
    ; the lock is named after the real folder, which a link leads to once it exists
    mov rdi, [rbx + SESS.path + STR.ptr]
    mov rsi, [rbx + SESS.path + STR.len]
    call path_dir
    mov rdi, rax
    mov rsi, rdx
    mov edx, 0o777
    call dir_make_all
    test rax, rax
    js .without
    mov rdi, [rbx + SESS.path + STR.ptr]
    mov rsi, [rbx + SESS.path + STR.len]
    call working_file
    test rax, rax
    js .without
    mov [.file + STR.ptr], rax
    mov [.file + STR.len], rdx
    mov [.hash], rcx
    mov rax, rcx
    call held
    mov r12, rax
    test rax, rax
    jnz .shared
    lea r12, [holds]
    mov ecx, MAX_HOLDS
.row:
    cmp qword [r12 + HOLD.users], 0
    je .make
    add r12, HOLD_size
    dec ecx
    jnz .row
    jmp .without
.make:
    mov rdi, [.file + STR.ptr]
    mov rsi, [.file + STR.len]
    call path_dir
    mov rdi, rax
    mov rsi, rdx
    mov edx, 0o777
    call dir_make_all
    test rax, rax
    js .without
    mov rdi, [.file + STR.ptr]
    mov rsi, [.file + STR.len]
    mov edx, O_CREAT | O_WRONLY
    mov ecx, 0o666
    call sys_open
    test rax, rax
    js .without
    mov r13, rax
    mov edi, eax
    mov esi, LOCK_EX | LOCK_NB
    SYSCALL SYS_flock
    test rax, rax
    js .refused
    mov [r12 + HOLD.fd], r13
    mov rax, [.hash]
    mov [r12 + HOLD.hash], rax
.shared:
    inc qword [r12 + HOLD.users]
    jmp .release
.refused:
    mov r12, rax
    mov edi, r13d
    call sys_close
    cmp r12, -EAGAIN
    jne .without
    call sess_busy_text
    mov r12, rax
    jmp .release
.without:
    xor r12d, r12d
.release:
    lea rdi, [arena_tmp]
    mov rsi, [.mark]
    mov rdx, [.mark + 8]
    call arena_release
    mov rax, r12
    LEAVE
.nothing:
    xor eax, eax
    LEAVE
    %undef .mark
    %undef .file
    %undef .hash

; sess_unhold: in rdi = &token of sess_hold, 0 for none; it is cleared
FUNC sess_unhold
    mov rax, [rdi]
    mov qword [rdi], 0
    test rax, rax
    jz .out
    dec qword [rax + HOLD.users]
    jnz .out
    mov edi, [rax + HOLD.fd]        ; the file stays: whoever opened it would hold a lost lock
    jmp sys_close
.out:
    ret

; sess_busy: is another Typo working in the open session at this moment?  out eax
FUNC sess_busy
    mov rax, [g_sess]
    mov rdi, [rax + SESS.path + STR.ptr]
    mov rsi, [rax + SESS.path + STR.len]
    test rsi, rsi
    jnz sstore_busy
    xor eax, eax
    ret

; sstore_busy: is another Typo working in a session?  in rdi, rsi = session path  out eax
FUNC sstore_busy
    ENTER 16
    mov r12, rdi
    mov r13, rsi
    lea rdi, [arena_tmp]
    call arena_mark
    mov [L(0)], rax
    mov [L(8)], rdx
    mov rdi, r12
    mov rsi, r13
    call working_file
    test rax, rax
    js .no
    mov r12, rax
    mov r13, rdx
    mov rax, rcx
    call held
    test rax, rax
    jnz .no                         ; that is us
    mov rdi, r12
    mov rsi, r13
    call file_open_read
    test rax, rax
    js .no
    mov ebx, eax
    mov edi, ebx
    mov esi, LOCK_SH | LOCK_NB      ; shared: two that only ask are not at work
    SYSCALL SYS_flock
    mov r12, rax
    mov edi, ebx
    call sys_close
    xor ebx, ebx
    cmp r12, -EAGAIN
    sete bl
    jmp .out
.no:
    xor ebx, ebx
.out:
    lea rdi, [arena_tmp]
    mov rsi, [L(0)]
    mov rdx, [L(8)]
    call arena_release
    mov eax, ebx
    LEAVE

; SipHash-1-3 with zero keys, fed like Rust's DefaultHasher.
%macro SIPROUND 0
    add r8, r9
    rol r9, 13
    xor r9, r8
    rol r8, 32
    add r10, r11
    rol r11, 16
    xor r11, r10
    add r8, r11
    rol r11, 21
    xor r11, r8
    add r10, r9
    rol r9, 17
    xor r9, r10
    rol r10, 32
%endmacro

; siphash13: in  rdi, rsi = bytes       out rax      clobbers rcx, rdx, r8-r11
PRIV siphash13
    mov r8, 0x736f6d6570736575
    mov r9, 0x646f72616e646f6d
    mov r10, 0x6c7967656e657261
    mov r11, 0x7465646279746573
    mov rdx, rsi
.block:
    cmp rsi, 8
    jb .last
    mov rax, [rdi]
    xor r11, rax
    SIPROUND
    xor r8, rax
    add rdi, 8
    sub rsi, 8
    jmp .block
.last:
    mov rax, rdx
    shl rax, 56
    xor ecx, ecx
.byte:
    test rsi, rsi
    jz .tail
    movzx edx, byte [rdi]
    shl rdx, cl
    or rax, rdx
    inc rdi
    dec rsi
    add ecx, 8
    jmp .byte
.tail:
    xor r11, rax
    SIPROUND
    xor r8, rax
    xor r10, 0xff
    SIPROUND
    SIPROUND
    SIPROUND
    mov rax, r8
    xor rax, r9
    xor rax, r10
    xor rax, r11
    ret

; working_file: the lock file that stands for a session file.
; in  rdi, rsi = session path       out rax, rdx = <agent>/working/<16 hex> in arena_tmp,
; rcx = the hash; rax negative without an agent folder
PRIV working_file
    ENTER BUF_size + 32
    mov r12, rdi
    mov r13, rsi
    xor eax, eax
    mov [L(0)], rax
    mov [L(8)], rax
    mov [L(16)], rax
    ; the folder's real path, as the file of a new session does not exist yet
    mov rdi, r12
    mov rsi, r13
    call path_dir
    lea rdi, [arena_tmp]
    mov rsi, rax
    call path_canonical
    test rax, rax
    js .hash
    mov r14, rax
    mov r15, rdx
    mov rdi, r12
    mov rsi, r13
    call path_base
    mov rcx, rax
    mov r8, rdx
    mov rsi, r14
    mov rdx, r15
    lea rdi, [arena_tmp]
    call path_join
    mov r12, rax
    mov r13, rdx
.hash:
    ; Path::hash: every component's bytes, then a mix of their lengths
    xor r14d, r14d                  ; lengths
    xor r15d, r15d                  ; start of the component
    xor ebx, ebx
.byte:
    cmp rbx, r13
    ja .done
    je .component
    cmp byte [r12 + rbx], '/'
    jne .step
.component:
    cmp rbx, r15
    jbe .skip
    mov rdx, rbx
    sub rdx, r15
    add r14, rdx
    ror r14, 2
    lea rsi, [r12 + r15]
    lea rdi, [L(0)]
    call buf_append
.skip:
    lea r15, [rbx + 1]
    ; a "." component is left out
    cmp r15, r13
    jae .step
    cmp byte [r12 + r15], '.'
    jne .step
    lea rax, [r15 + 1]
    cmp rax, r13
    je .dot
    cmp byte [r12 + rax], '/'
    jne .step
.dot:
    inc r15
.step:
    inc rbx
    jmp .byte
.done:
    mov [L(24)], r14
    lea rdi, [L(0)]
    lea rsi, [L(24)]
    mov edx, 8
    call buf_append
    mov rdi, [L(BUF.ptr)]
    mov rsi, [L(BUF.len)]
    call siphash13
    mov r14, rax
    lea rdi, [L(0)]
    call buf_free
    call env_agent_dir
    JERR .out
    mov r12, rax
    mov r13, rdx
    xor ebx, ebx
    lea rsi, [hex_digits]
.hex:
    rol r14, 4
    mov rax, r14
    and eax, 15
    mov al, [rsi + rax]
    mov [L(BUF_size) + rbx], al
    inc ebx
    cmp ebx, 16
    jb .hex
    lea rdi, [arena_tmp]
    mov rsi, r12
    mov rdx, r13
    LSTR rcx, r8, "working"
    call path_join
    mov rsi, rax
    lea rdi, [arena_tmp]
    lea rcx, [L(BUF_size)]
    mov r8d, 16
    call path_join
    mov rcx, r14
.out:
    LEAVE

; ---- appending ----

; sstore_append_entry: give an entry its id, parent and time, and write it.
; in  rdi = SESS*, rsi = object node in the session's arena, rdx = 1 to write now
; out rax = 0 and rdx = id node; negative error (then nothing was added)
FUNC sstore_append_entry
    ENTER 64
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    ; a new id of eight hex digits
    lea rdi, [rbx + SESS.arena]
    mov esi, 16
    call arena_alloc
    mov r14, rax
.id:
    mov rdi, r14
    call sutil_hex8
    JERR .out
    lea rdi, [rbx + SESS.arena]
    mov rsi, r14
    mov edx, 8
    call json_new_str
    mov r15, rax
    mov rdi, rbx
    mov rsi, rax
    call sstore_lookup
    test rax, rax
    jnz .id
    lea rdi, [rbx + SESS.arena]
    mov rsi, r12
    mov r8, r15
    LSTR rdx, rcx, "id"
    call json_set
    ; parentId
    lea rdi, [rbx + SESS.arena]
    mov rsi, [rbx + SESS.leaf]
    call json_clone
    mov r8, rax
    lea rdi, [rbx + SESS.arena]
    mov rsi, r12
    LSTR rdx, rcx, "parentId"
    call json_set
    ; a compaction made by a hook keeps itself
    mov rdi, r12
    LSTR rsi, rdx, "compaction"
    call sutil_type_is
    mov [L(0)], rax
    test eax, eax
    jz .stamp
    JGET r12, "fromHook"
    test rax, rax
    jz .stamp
    cmp byte [rax + JN.type], JT_BOOL
    jne .stamp
    cmp byte [rax + JN.flag], 0
    je .stamp
    JGET r12, "firstKeptEntryId"
    test rax, rax
    jz .keep_self
    cmp byte [rax + JN.type], JT_NULL
    jne .stamp
.keep_self:
    lea rdi, [rbx + SESS.arena]
    mov rsi, r12
    mov r8, r14
    mov r9d, 8
    LSTR rdx, rcx, "firstKeptEntryId"
    call json_set_str
.stamp:
    lea rdi, [rbx + SESS.arena]
    call new_timestamp
    mov r8, rax
    mov r9d, 24
    lea rdi, [rbx + SESS.arena]
    mov rsi, r12
    LSTR rdx, rcx, "timestamp"
    call json_set_str
    cmp qword [L(0)], 0
    je .commit
    JGET r12, "systemMessage"
    mov [L(8)], rax
    mov rdi, rax
    LSTR rsi, rdx, "role"
    LSTR rcx, r8, "system"
    call sutil_is
    test eax, eax
    jz .commit
    call time_now_ms
    mov r8, rax
    lea rdi, [rbx + SESS.arena]
    mov rsi, [L(8)]
    LSTR rdx, rcx, "timestamp"
    call json_set_i64
.commit:
    mov rax, [rbx + SESS.leaf]
    mov [L(16)], rax                ; previous leaf
    mov rax, [rbx + SESS.pending + BUF.len]
    mov [L(24)], rax
    mov rax, [rbx + SESS.entries]
    mov rax, [rax + JN.tail]
    mov [L(32)], rax
    mov [rbx + SESS.leaf], r15
    cmp qword [rbx + SESS.path + STR.len], 0
    je .add
    mov rdi, rbx
    mov rsi, r12
    call queue_line
.add:
    mov rdi, rbx
    mov rsi, r12
    call add_entry
    test r13, r13
    jz .ok
    cmp qword [rbx + SESS.path + STR.len], 0
    je .ok
    mov rdi, rbx
    call flush
    test rax, rax
    jns .ok
    ; take it back
    mov [L(40)], rax
    lea rdi, [rbx + SESS.arena]
    mov rsi, r15
    call sutil_dump
    mov rdi, [rbx + SESS.byid]
    mov rsi, rax
    call json_remove
    mov rax, [L(16)]
    mov [rbx + SESS.leaf], rax
    mov rax, [L(24)]
    mov [rbx + SESS.pending + BUF.len], rax
    mov rax, [rbx + SESS.entries]
    mov rcx, [L(32)]
    mov [rax + JN.tail], rcx
    dec qword [rax + JN.len]
    test rcx, rcx
    jnz .unlink
    mov qword [rax + JN.ptr], 0
    jmp .undone
.unlink:
    mov qword [rcx + JN.next], 0
.undone:
    mov rax, [L(40)]
    jmp .out
.ok:
    mov rdx, r15
    xor eax, eax
.out:
    LEAVE

; ---- loading ----

; migrate: upgrade a transcript of an older Pi.
; in  rdi = ARENA*, rsi, rdx = text, rcx = BUF* for the new text
; out rax = 0 nothing to do, 1 upgraded into the buffer; -E_MSG (-E_HEADER for a bad file)
E_HEADER equ 5099                   ; message is set, and the file is not a session
PRIV migrate
    ENTER 112
    %define .lines  L(0)
    %define .out_buf L(16)
    %define .arena  L(24)
    %define .header L(32)
    %define .old    L(40)           ; 1 when version < 2
    %define .order  L(48)           ; BUF of id nodes, position 0 = the header
    %define .ids    L(72)           ; object: ids used
    %define .entries L(80)          ; array of entries
    %define .slot   L(88)
    mov [.arena], rdi
    mov [.lines], rsi
    add rdx, rsi
    mov [.lines + 8], rdx
    mov [.out_buf], rcx
    xor eax, eax
    mov [.order], rax
    mov [.order + 8], rax
    mov [.order + 16], rax
    xor r14d, r14d
.first:
    lea rdi, [.lines]
    call next_line
    test rax, rax
    jz .empty
    mov rdi, [.arena]
    mov rsi, rax
    call sstore_parse_line
    test rax, rax
    jz .first
    mov [.header], rax
    mov rdi, rax
    call valid_header
    test eax, eax
    jz .noheader
    JGET qword [.header], "version"
    mov rdi, rax
    call json_f64
    mov rcx, __float64__(1.0)
    movq xmm1, rcx
    test eax, eax
    jnz .version
    movsd xmm0, xmm1
.version:
    mov rcx, __float64__(3.0)
    movq xmm2, rcx
    ucomisd xmm0, xmm2
    jae .current
    mov rcx, __float64__(2.0)
    movq xmm2, rcx
    ucomisd xmm0, xmm2
    setb al
    movzx eax, al
    mov [.old], rax
    mov rdi, [.arena]
    call json_new_obj
    mov [.ids], rax
    mov rdi, [.arena]
    call json_new_arr
    mov [.entries], rax
    mov qword [.slot], 0            ; order[0] = null
    lea rdi, [.order]
    lea rsi, [.slot]
    mov edx, 8
    call buf_append
.entry:
    lea rdi, [.lines]
    call next_line
    test rax, rax
    jz .write
    mov rdi, [.arena]
    mov rsi, rax
    call sstore_parse_line
    test rax, rax
    jz .entry
    mov rbx, rax
    cmp qword [.old], 0
    je .role
.new_id:
    mov rdi, [.arena]
    mov esi, 16
    call arena_alloc
    mov r12, rax
    mov rdi, rax
    call sutil_hex8
    JERR .done
    mov rdi, [.ids]
    mov rsi, r12
    mov edx, 8
    call json_get
    test rax, rax
    jnz .new_id
    mov rdi, [.arena]
    call json_new_null
    mov r8, rax
    mov rdi, [.arena]
    mov rsi, [.ids]
    mov rdx, r12
    mov ecx, 8
    call json_set
    ; parentId is the entry before
    mov rax, [.order + BUF.ptr]
    add rax, [.order + BUF.len]
    mov rsi, [rax - 8]
    mov rdi, [.arena]
    call json_clone
    mov r8, rax
    mov rdi, [.arena]
    mov rsi, rbx
    LSTR rdx, rcx, "parentId"
    call json_set
    mov rdi, [.arena]
    mov rsi, rbx
    mov r8, r12
    mov r9d, 8
    LSTR rdx, rcx, "id"
    call json_set_str
    mov [.slot], rax
    lea rdi, [.order]
    lea rsi, [.slot]
    mov edx, 8
    call buf_append
    mov rdi, rbx
    LSTR rsi, rdx, "compaction"
    call sutil_type_is
    test eax, eax
    jz .role
    mov rdi, rbx
    LSTR rsi, rdx, "firstKeptEntryIndex"
    call json_remove
    test rax, rax
    jz .role
    mov rdi, rax
    call json_i64
    test edx, edx
    jz .role
    test rax, rax
    js .role
    mov rcx, [.order + BUF.len]
    shr rcx, 3
    cmp rax, rcx
    jae .role
    mov rcx, [.order + BUF.ptr]
    mov rsi, [rcx + rax * 8]
    test rsi, rsi
    jz .role
    mov rdi, [.arena]
    call json_clone
    mov r8, rax
    mov rdi, [.arena]
    mov rsi, rbx
    LSTR rdx, rcx, "firstKeptEntryId"
    call json_set
.role:
    mov rdi, rbx
    LSTR rsi, rdx, "message"
    call sutil_type_is
    test eax, eax
    jz .keep
    JGET rbx, "message"
    mov r12, rax
    mov rdi, rax
    LSTR rsi, rdx, "role"
    LSTR rcx, r8, "hookMessage"
    call sutil_is
    test eax, eax
    jz .keep
    mov rdi, [.arena]
    mov rsi, r12
    LSTR r8, r9, "custom"
    LSTR rdx, rcx, "role"
    call json_set_str
.keep:
    mov rdi, [.entries]
    mov rsi, rbx
    call json_push
    jmp .entry
.write:
    mov rdi, [.arena]
    mov rsi, [.header]
    LSTR rdx, rcx, "version"
    mov r8d, 3
    call json_set_i64
    mov rdi, [.out_buf]
    mov rsi, [.header]
    call json_write
    mov rdi, [.out_buf]
    mov esi, 10
    call buf_byte
    mov rdi, [.entries]
    call json_first
    mov rbx, rax
.line:
    test rbx, rbx
    jz .upgraded
    mov rdi, [.out_buf]
    mov rsi, rbx
    call json_write
    mov rdi, [.out_buf]
    mov esi, 10
    call buf_byte
    mov rbx, [rbx + JN.next]
    jmp .line
.upgraded:
    mov eax, 1
    jmp .done
.current:
    xor eax, eax
    jmp .done
.empty:
    ERRF "Empty or invalid session file"
    mov rax, -E_HEADER
    jmp .done
.noheader:
    ERRF "Missing session header"
    mov rax, -E_HEADER
.done:
    mov rbx, rax
    lea rdi, [.order]
    call buf_free
    mov rax, rbx
    LEAVE
%undef .lines
%undef .out_buf
%undef .arena
%undef .header
%undef .old
%undef .order
%undef .ids
%undef .entries
%undef .slot

; read_session_file: the whole file, refusing pipes and devices.
; in  rdi = ARENA*, rsi, rdx = path     out rax, rdx = text; negative: -E_MSG or -errno
PRIV read_session_file
    ENTER STAT_size + 16
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    mov rdi, rsi
    mov rsi, rdx
    lea rdx, [L(0)]
    call file_stat
    test rax, rax
    js .read
    mov eax, [L(STAT.mode)]
    and eax, S_IFMT
    cmp eax, S_IFREG
    je .read
    cmp eax, S_IFDIR
    je .read
    ERRF "Not a session file: %s", r12, r13
    jmp .out
.read:
    mov rdi, rbx
    mov rsi, r12
    mov rdx, r13
    xor ecx, ecx
    call file_read
.out:
    LEAVE

; sstore_load: open a session file, upgrading an older one on disk.
; in  rdi, rsi = path, rdx = 1 to only read (never write the file: fork and listing)
; out rax = SESS*; -E_MSG
FUNC sstore_load
    ENTER 192
    %define .arena  L(0)
    %define .path   L(8)
    %define .plen   L(16)
    %define .raw    L(24)
    %define .rlen   L(32)
    %define .up     L(40)           ; BUF
    %define .ro     L(64)
    %define .sess   L(72)
    %define .lost   L(80)
    %define .lines  L(88)
    %define .fd     L(104)
    %define .tmp    L(112)          ; BUF
    %define .target L(136)
    %define .tlen   L(144)
    %define .mode   L(152)
    mov [.path], rdi
    mov [.plen], rsi
    mov [.ro], rdx
    xor eax, eax
    mov [.arena], rax
    mov [.up], rax
    mov [.up + 8], rax
    mov [.up + 16], rax
    mov [.tmp], rax
    mov [.tmp + 8], rax
    mov [.tmp + 16], rax
    mov [.sess], rax
    lea rdi, [.arena]
    mov rsi, [.path]
    mov rdx, [.plen]
    call read_session_file
    test rax, rax
    js .read_failed
    mov [.raw], rax
    mov [.rlen], rdx
    test rdx, rdx
    jnz .upgrade
    cmp qword [.ro], 0
    jne .upgrade
    ; an empty file that was named is given a header
    mov rdi, [.path]
    mov rsi, [.plen]
    mov edx, O_RDWR
    xor ecx, ecx
    call sys_open
    test rax, rax
    js .io
    mov [.fd], rax
    mov rdi, rax
    mov esi, 2
    SYSCALL SYS_flock
    mov rdi, [.fd]
    xor esi, esi
    mov edx, 2
    SYSCALL SYS_lseek
    test rax, rax
    jnz .changed_close
    lea rdi, [arena_perm]
    call sys_cwd
    lea rdi, [.arena]
    xor esi, esi
    mov rcx, rax
    mov r8, rdx
    call sstore_header
    JERR .close_fail
    lea rdi, [.up]
    mov rsi, rax
    call json_write
    lea rdi, [.up]
    mov esi, 10
    call buf_byte
    mov rdi, [.fd]
    mov rsi, [.up + BUF.ptr]
    mov rdx, [.up + BUF.len]
    call sys_write_all
    JERR .close_fail
    mov rdi, [.fd]
    SYSCALL SYS_fdatasync
    mov rdi, [.fd]
    call sys_close
    mov rdi, [.path]
    mov rsi, [.plen]
    mov rdx, [.up + BUF.ptr]
    mov rcx, [.up + BUF.len]
    call from_raw
    jmp .done
.changed_close:
    ERRF "Session changed during initialization"
.close_fail:
    mov rbx, rax
    mov rdi, [.fd]
    call sys_close
    mov rax, rbx
    jmp .done
.upgrade:
    lea rdi, [.arena]
    mov rsi, [.raw]
    mov rdx, [.rlen]
    lea rcx, [.up]
    call migrate
    test rax, rax
    jz .current
    jns .upgraded
    cmp rax, -E_HEADER
    jne .done
    cmp qword [.ro], 0
    jne .done
    ERRF "Session file is not a valid pi session: %s", qword [.path], qword [.plen]
    jmp .done
.current:
    mov rdi, [.path]
    mov rsi, [.plen]
    mov rdx, [.raw]
    mov rcx, [.rlen]
    call from_raw
    JERR .done
    cmp qword [.ro], 0
    jne .done
    cmp qword [rax + SESS.pending + BUF.len], 0
    je .done
    ; a missing last newline; a file that cannot be written still opens
    mov [.sess], rax
    mov rdi, rax
    call flush
    mov rax, [.sess]
    jmp .done
.upgraded:
    mov rdi, [.path]
    mov rsi, [.plen]
    mov rdx, [.up + BUF.ptr]
    mov rcx, [.up + BUF.len]
    call from_raw
    JERR .done
    mov [.sess], rax
    cmp qword [.ro], 0
    jne .done
    ; lines that cannot be read are kept in a copy
    xor r12d, r12d
    mov rax, [.raw]
    mov [.lines], rax
    add rax, [.rlen]
    mov [.lines + 8], rax
.count:
    lea rdi, [.lines]
    call next_line
    test rax, rax
    jz .counted
    mov r13, rax
    mov r14, rdx
    mov rdi, rax
    mov rsi, rdx
    call blank
    test eax, eax
    jnz .count
    lea rdi, [.arena]
    mov rsi, r13
    mov rdx, r14
    call sstore_parse_line
    test rax, rax
    jnz .count
    inc r12
    jmp .count
.counted:
    test r12, r12
    jz .rewrite
    mov [.lost], r12
    lea rdi, [.arena]
    mov rsi, [.path]
    mov rdx, [.plen]
    call with_extension_damaged
    mov r13, rax
    mov r14, rdx
    mov rdi, rax
    mov rsi, rdx
    mov rdx, [.raw]
    mov rcx, [.rlen]
    xor r8d, r8d
    call file_write_atomic
    test rax, rax
    js .fail
    mov rbx, [.sess]
    mov rdi, rbx
    mov rsi, [.lost]
    mov rdx, r13
    mov rcx, r14
    call migrated_damage
.rewrite:
    mov rdi, [.path]
    mov rsi, [.plen]
    xor edx, edx
    xor ecx, ecx
    call sys_open
    test rax, rax
    js .io_fail
    mov [.fd], rax
    mov rdi, rax
    mov esi, 2
    SYSCALL SYS_flock
    lea rdi, [.arena]
    mov rsi, [.path]
    mov rdx, [.plen]
    xor ecx, ecx
    call file_read
    test rax, rax
    js .rewrite_fail
    mov rdi, rax
    mov rsi, rdx
    mov rdx, [.raw]
    mov rcx, [.rlen]
    call str_eq
    test eax, eax
    jnz .unchanged
    ERRF "Session changed during migration"
    jmp .rewrite_fail
.unchanged:
    ; through a link, the file it leads to is replaced
    lea rdi, [.arena]
    mov rsi, [.path]
    mov rdx, [.plen]
    call path_canonical
    test rax, rax
    js .rewrite_fail
    mov [.target], rax
    mov [.tlen], rdx
    mov qword [.mode], 0o600
    sub rsp, STAT_size
    mov rdi, [.fd]
    mov rsi, rsp
    SYSCALL SYS_fstat
    mov eax, [rsp + STAT.mode]
    add rsp, STAT_size
    and eax, 0o7777
    mov [.mode], rax
    mov rdi, [.target]
    mov rsi, [.tlen]
    mov rdx, [.up + BUF.ptr]
    mov rcx, [.up + BUF.len]
    mov r8, [.mode]
    call file_write_atomic
    test rax, rax
    js .rewrite_fail
    mov rdi, [.fd]
    call sys_close
    mov rax, [.sess]
    jmp .done
.rewrite_fail:
    mov rbx, rax
    mov rdi, [.fd]
    call sys_close
    mov rax, rbx
    jmp .fail
.io_fail:
.fail:
    mov rbx, rax
    mov rdi, [.sess]
    call sstore_free
    mov rax, rbx
    jmp .done
.io:
.read_failed:
    cmp rax, -E_MSG
    je .done
    mov rdi, rax
    call err_text
    ERRF "%s: %s", qword [.path], qword [.plen], rax, rdx
.done:
    mov rbx, rax
    lea rdi, [.up]
    call buf_free
    lea rdi, [.arena]
    call arena_free
    mov rax, rbx
    LEAVE
%undef .arena
%undef .path
%undef .plen
%undef .raw
%undef .rlen
%undef .up
%undef .ro
%undef .sess
%undef .lost
%undef .lines
%undef .fd
%undef .tmp
%undef .target
%undef .tlen
%undef .mode

; with_extension_damaged: "x.jsonl" -> "x.jsonl.damaged" (Rust's with_extension).
; in  rdi = ARENA*, rsi, rdx = path     out rax, rdx
PRIV with_extension_damaged
    ENTER
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    mov rdi, rsi
    mov rsi, rdx
    call path_base
    mov r14, rdx                    ; length of the name
    mov r15, rax
    mov rdi, rax
    mov rsi, rdx
    mov edx, '.'
    call str_rfind_byte
    test rax, rax
    jle .add
    sub r14, rax
    sub r13, r14                    ; drop the old extension
.add:
    mov rdi, rbx
    mov rsi, r12
    mov rdx, r13
    LSTR rcx, r8, ".jsonl.damaged"
    call sutil_concat
    LEAVE

; migrated_damage: in rdi = SESS*, rsi = lines lost, rdx, rcx = the copy's path
PRIV migrated_damage
    ENTER BUF_size + 8
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    mov r14, rcx
    xor eax, eax
    mov [L(0)], rax
    mov [L(8)], rax
    mov [L(16)], rax
    lea rdi, [L(0)]
    mov rsi, r12
    call buf_u64
    lea rdi, [L(0)]
    LSTR rsi, rdx, " lines"
    cmp r12, 1
    jne .lines
    dec rdx
.lines:
    call buf_append
    lea rdi, [L(0)]
    LSTR rsi, rdx, " of this session could not be read. The rest was kept; the old file is saved as "
    call buf_append
    mov rdi, r13
    mov rsi, r14
    call path_base
    lea rdi, [L(0)]
    mov rsi, rax
    call buf_append
    lea rdi, [L(0)]
    mov esi, '.'
    call buf_byte
    lea rdi, [rbx + SESS.arena]
    lea rsi, [L(0)]
    call buf_dup
    mov [rbx + SESS.damage + STR.ptr], rax
    mov [rbx + SESS.damage + STR.len], rdx
    lea rdi, [L(0)]
    call buf_free
    LEAVE

; ---- branches and forks ----

; sstore_branch_from: a new session holding one path of the tree (branched_entries).
; in  rdi = SESS* source, rsi = id node of the new leaf or 0 (header only),
;     rdx = STR* project folder
; out rax = SESS*; negative
FUNC sstore_branch_from
    ENTER 192
    %define .src    L(0)
    %define .target L(8)
    %define .cwd    L(16)
    %define .path   L(24)           ; BUF of entry pointers, leaf first
    %define .arena  L(48)
    %define .header L(56)
    %define .raw    L(64)           ; BUF
    %define .skipped L(88)          ; BUF of id texts (STR)
    %define .map    L(112)          ; object: skipped id -> replacement node
    %define .parent L(120)
    %define .ids    L(128)          ; object: id texts on the path
    %define .labels L(136)          ; BUF of entry pointers, 0 = removed
    %define .pos    L(160)          ; object: target -> slot number
    mov [.src], rdi
    mov [.target], rsi
    mov [.cwd], rdx
    xor eax, eax
    mov [.arena], rax
    mov [.path], rax
    mov [.path + 8], rax
    mov [.path + 16], rax
    mov [.raw], rax
    mov [.raw + 8], rax
    mov [.raw + 16], rax
    mov [.skipped], rax
    mov [.skipped + 8], rax
    mov [.skipped + 16], rax
    mov [.labels], rax
    mov [.labels + 8], rax
    mov [.labels + 16], rax
    mov [.parent], rax
    mov rbx, [.src]
    cmp qword [.target], 0
    je .header_line
    cmp qword [rbx + SESS.path + STR.len], 0
    je .header_line
    mov rdi, [rbx + SESS.path + STR.ptr]
    mov rsi, [rbx + SESS.path + STR.len]
    call file_exists
    test eax, eax
    jnz .header_line
    ERRF "This session has not been saved yet. Send a message before cloning or forking it."
    jmp .done
.header_line:
    mov rdx, [.cwd]
    lea rdi, [.arena]
    xor esi, esi
    mov rcx, [rdx + STR.ptr]
    mov r8, [rdx + STR.len]
    xor edx, edx
    call sstore_header
    JERR .done
    mov [.header], rax
    cmp qword [rbx + SESS.path + STR.len], 0
    je .walk
    lea rdi, [arena_perm]
    call sys_cwd
    lea rdi, [.arena]
    mov rsi, rax
    mov rcx, [rbx + SESS.path + STR.ptr]
    mov r8, [rbx + SESS.path + STR.len]
    cmp byte [rcx], '/'
    je .absolute
    call path_join
    jmp .parent_session
.absolute:
    mov rax, rcx
    mov rdx, r8
.parent_session:
    mov r8, rax
    mov r9, rdx
    lea rdi, [.arena]
    mov rsi, [.header]
    LSTR rdx, rcx, "parentSession"
    call json_set_str
.walk:
    lea rdi, [.raw]
    mov rsi, [.header]
    call json_write
    lea rdi, [.raw]
    mov esi, 10
    call buf_byte
    cmp qword [.target], 0
    je .build
    mov rdi, rbx
    mov rsi, [.target]
    lea rdx, [.path]
    call sstore_path
    cmp qword [.path + BUF.len], 0
    jne .copy
    lea rdi, [.arena]
    mov rsi, [.target]
    call sutil_dump
    ERRF "Entry %s not found", rax, rdx
    jmp .done
.copy:
    lea rdi, [.arena]
    call json_new_obj
    mov [.map], rax
    lea rdi, [.arena]
    call json_new_obj
    mov [.ids], rax
    lea rdi, [.arena]
    call json_new_obj
    mov [.pos], rax
    mov r14, [.path + BUF.len]      ; root first
.entry:
    test r14, r14
    jz .label_scan
    sub r14, 8
    mov rax, [.path + BUF.ptr]
    mov r15, [rax + r14]
    JGET r15, "id"
    mov r13, rax
    test rax, rax
    jz .noid
    mov rdi, r15
    LSTR rsi, rdx, "label"
    call sutil_type_is
    test eax, eax
    jz .take
    lea rdi, [.arena]
    mov rsi, r13
    call sutil_dump
    mov rsi, rax
    lea rdi, [.skipped]
    call buf_str
    jmp .entry
.take:
    xor r12d, r12d
.replace_skipped:
    cmp r12, [.skipped + BUF.len]
    jae .taken
    lea rdi, [.arena]
    mov rsi, r13
    call json_clone
    mov r8, rax
    mov rax, [.skipped + BUF.ptr]
    mov rdx, [rax + r12 + STR.ptr]
    mov rcx, [rax + r12 + STR.len]
    lea rdi, [.arena]
    mov rsi, [.map]
    call json_set
    add r12, STR_size
    jmp .replace_skipped
.taken:
    mov qword [.skipped + BUF.len], 0
    lea rdi, [.arena]
    mov rsi, r15
    call json_clone
    mov r12, rax
    lea rdi, [.arena]
    mov rsi, [.parent]
    call json_clone
    mov r8, rax
    lea rdi, [.arena]
    mov rsi, r12
    LSTR rdx, rcx, "parentId"
    call json_set
    ; a kept entry that was a label now is the one after it
    mov rdi, r12
    LSTR rsi, rdx, "compaction"
    call sutil_type_is
    test eax, eax
    jz .written
    JGET r15, "firstKeptEntryId"
    mov rdi, rax
    mov rsi, r13
    call json_eq
    test eax, eax
    jnz .written
    JGET r15, "firstKeptEntryId"
    lea rdi, [.arena]
    mov rsi, rax
    call sutil_dump
    mov rdi, [.map]
    mov rsi, rax
    call json_get
    test rax, rax
    jz .written
    lea rdi, [.arena]
    mov rsi, rax
    call json_clone
    mov r8, rax
    lea rdi, [.arena]
    mov rsi, r12
    LSTR rdx, rcx, "firstKeptEntryId"
    call json_set
.written:
    lea rdi, [.raw]
    mov rsi, r12
    call json_write
    lea rdi, [.raw]
    mov esi, 10
    call buf_byte
    lea rdi, [.arena]
    mov rsi, r13
    call sutil_dump
    mov r12, rax
    mov r15, rdx
    lea rdi, [.arena]
    call json_new_null
    mov r8, rax
    lea rdi, [.arena]
    mov rsi, [.ids]
    mov rdx, r12
    mov rcx, r15
    call json_set
    mov [.parent], r13
    jmp .entry
.noid:
    ERRF "Missing session entry id"
    jmp .done
.label_scan:
    lea rdi, [.arena]
    call json_new_obj
    mov [.pos], rax
    mov rdi, [rbx + SESS.entries]
    call json_first
    mov r15, rax
.label:
    test r15, r15
    jz .labels_done
    mov rdi, r15
    LSTR rsi, rdx, "label"
    call sutil_type_is
    test eax, eax
    jz .next_label
    JGET r15, "targetId"
    lea rdi, [.arena]
    mov rsi, rax
    call sutil_dump
    mov r12, rax
    mov r13, rdx
    JGET r15, "label"
    mov rdi, rax
    call sutil_truthy
    mov r14d, eax
    mov rdi, [.pos]
    mov rsi, r12
    mov rdx, r13
    call json_get
    test rax, rax
    jz .new_target
    mov rcx, [rax + JN.len]         ; the slot, kept in the wrapper
    mov rdx, [.labels + BUF.ptr]
    test r14d, r14d
    jz .drop_label
    mov [rdx + rcx], r15
    jmp .next_label
.drop_label:
    mov qword [rdx + rcx], 0
    mov rdi, [.pos]
    mov rsi, r12
    mov rdx, r13
    call json_remove
    jmp .next_label
.new_target:
    test r14d, r14d
    jz .next_label
    lea rdi, [.arena]
    call json_new_null
    mov rcx, [.labels + BUF.len]
    mov [rax + JN.len], rcx
    mov r8, rax
    lea rdi, [.arena]
    mov rsi, [.pos]
    mov rdx, r12
    mov rcx, r13
    call json_set
    mov [.map], r15                 ; the map is not needed any more
    lea rdi, [.labels]
    lea rsi, [.map]
    mov edx, 8
    call buf_append
.next_label:
    mov r15, [r15 + JN.next]
    jmp .label
.labels_done:
    xor r14d, r14d
.emit:
    cmp r14, [.labels + BUF.len]
    jae .build
    mov rax, [.labels + BUF.ptr]
    mov r15, [rax + r14]
    add r14, 8
    test r15, r15
    jz .emit
    JGET r15, "targetId"
    lea rdi, [.arena]
    mov rsi, rax
    call sutil_dump
    mov rdi, [.ids]
    mov rsi, rax
    call json_get
    test rax, rax
    jz .emit
.label_id:
    lea rdi, [.arena]
    mov esi, 16
    call arena_alloc
    mov r13, rax
    mov rdi, rax
    call sutil_hex8
    JERR .done
    lea rdi, [.arena]
    mov rsi, r13
    mov edx, 8
    call json_new_str
    mov [.map], rax
    lea rdi, [.arena]
    mov rsi, rax
    call sutil_dump
    mov r12, rax
    mov rdi, [.ids]
    mov rsi, rax
    call json_get
    test rax, rax
    jnz .label_id
    lea rdi, [.arena]
    call json_new_null
    mov r8, rax
    lea rdi, [.arena]
    mov rsi, [.ids]
    mov rdx, r12
    mov ecx, 10
    call json_set
    lea rdi, [.arena]
    call json_new_obj
    mov r12, rax
    lea rdi, [.arena]
    mov rsi, r12
    LSTR r8, r9, "label"
    LSTR rdx, rcx, "type"
    call json_set_str
    lea rdi, [.arena]
    mov rsi, r12
    mov r8, r13
    mov r9d, 8
    LSTR rdx, rcx, "id"
    call json_set_str
    lea rdi, [.arena]
    mov rsi, [.parent]
    call json_clone
    mov r8, rax
    lea rdi, [.arena]
    mov rsi, r12
    LSTR rdx, rcx, "parentId"
    call json_set
%macro COPYFIELD 1
    JGET r15, %1
    lea rdi, [.arena]
    mov rsi, rax
    call json_clone
    mov r8, rax
    lea rdi, [.arena]
    mov rsi, r12
    LSTR rdx, rcx, %1
    call json_set
%endmacro
    COPYFIELD "targetId"
    COPYFIELD "label"
    COPYFIELD "timestamp"
    lea rdi, [.raw]
    mov rsi, r12
    call json_write
    lea rdi, [.raw]
    mov esi, 10
    call buf_byte
    mov rax, [.map]
    mov [.parent], rax
    jmp .emit
.build:
    ; the file beside the source, or nowhere
    xor r12d, r12d
    xor r13d, r13d
    cmp qword [rbx + SESS.path + STR.len], 0
    je .make
    mov rdi, [rbx + SESS.path + STR.ptr]
    mov rsi, [rbx + SESS.path + STR.len]
    call path_dir
    mov rsi, rax
    lea rdi, [.arena]
    mov rcx, [.header]
    call file_name_in
    mov r12, rax
    mov r13, rdx
.make:
    mov rdi, r12
    mov rsi, r13
    mov rdx, [.raw + BUF.ptr]
    mov rcx, [.raw + BUF.len]
    call from_raw
    JERR .done
    mov r14, rax
    mov qword [r14 + SESS.size], 0
    mov qword [r14 + SESS.pending + BUF.len], 0
    test r13, r13
    jz .made
    lea rdi, [r14 + SESS.pending]
    mov rsi, [.raw + BUF.ptr]
    mov rdx, [.raw + BUF.len]
    call buf_append
    mov rdi, r14
    call has_dialogue
    test eax, eax
    jz .made
    mov rdi, r14
    call flush
    test rax, rax
    jns .made
    mov rbx, rax
    mov rdi, r14
    call sstore_free
    mov rax, rbx
    jmp .done
.made:
    mov rax, r14
.done:
    mov rbx, rax
    lea rdi, [.path]
    call buf_free
    lea rdi, [.raw]
    call buf_free
    lea rdi, [.skipped]
    call buf_free
    lea rdi, [.labels]
    call buf_free
    lea rdi, [.arena]
    call arena_free
    mov rax, rbx
    LEAVE
%undef .src
%undef .target
%undef .cwd
%undef .path
%undef .arena
%undef .header
%undef .raw
%undef .skipped
%undef .map
%undef .parent
%undef .ids
%undef .labels
%undef .pos

; has_dialogue: is there a user or assistant message?  in rdi = SESS*  out eax
PRIV has_dialogue
    push rbx
    push r12
    sub rsp, 8
    mov rdi, [rdi + SESS.entries]
    call json_first
    mov rbx, rax
.next:
    test rbx, rbx
    jz .no
    mov rdi, rbx
    LSTR rsi, rdx, "message"
    call sutil_type_is
    test eax, eax
    jz .step
    JGET rbx, "message"
    mov r12, rax
    mov rdi, rax
    LSTR rsi, rdx, "role"
    LSTR rcx, r8, "user"
    call sutil_is
    test eax, eax
    jnz .yes
    mov rdi, r12
    LSTR rsi, rdx, "role"
    LSTR rcx, r8, "assistant"
    call sutil_is
    test eax, eax
    jnz .yes
.step:
    mov rbx, [rbx + JN.next]
    jmp .next
.no:
    xor eax, eax
.yes:
    add rsp, 8
    pop r12
    pop rbx
    ret

; sstore_fork_of: fork a whole session into a new file (--fork).
; in  rdi = SESS* source (loaded read-only), rsi = STR* id or 0, rdx = STR* folder of the
;     project, rcx = STR* folder for the file
; out rax = the same SESS*, now the fork; negative (the source is freed)
FUNC sstore_fork_of
    ENTER 64
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    mov r14, rcx
    ; the new header: type, version, id, timestamp, cwd, parentSession
    xor esi, esi
    xor edx, edx
    test r12, r12
    jz .id
    mov rsi, [r12 + STR.ptr]
    mov rdx, [r12 + STR.len]
.id:
    lea rdi, [rbx + SESS.arena]
    mov rcx, [r13 + STR.ptr]
    mov r8, [r13 + STR.len]
    call sstore_header
    JERR .fail
    mov r15, rax
    lea rdi, [rbx + SESS.arena]
    mov rsi, rax
    mov r8, [rbx + SESS.path + STR.ptr]
    mov r9, [rbx + SESS.path + STR.len]
    LSTR rdx, rcx, "parentSession"
    call json_set_str
    mov [rbx + SESS.header], r15
    lea rdi, [rbx + SESS.arena]
    mov rsi, [r14 + STR.ptr]
    mov rdx, [r14 + STR.len]
    mov rcx, r15
    call file_name_in
    mov [rbx + SESS.path + STR.ptr], rax
    mov [rbx + SESS.path + STR.len], rdx
    mov qword [rbx + SESS.pending + BUF.len], 0
    mov rdi, rbx
    mov rsi, r15
    call queue_line
    mov rdi, [rbx + SESS.entries]
    call json_first
    mov r15, rax
.entry:
    test r15, r15
    jz .write
    mov rdi, rbx
    mov rsi, r15
    call queue_line
    mov r15, [r15 + JN.next]
    jmp .entry
.write:
    mov qword [rbx + SESS.size], 0
    mov rdi, rbx
    call flush
    test rax, rax
    js .fail
    mov rax, rbx
    LEAVE
.fail:
    mov r12, rax
    mov rdi, rbx
    call sstore_free
    mov rax, r12
    LEAVE
