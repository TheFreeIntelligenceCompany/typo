; The session module: the entry point of a run (lib.rs run_args after the early exits,
; startup_session.rs) and the calls other modules make on the open session.
; The files it is made of: session_cfg (settings, trust, auth.json), session_models
; (models.json, catalog), session_store (session files), session_list, session_proj.
%include "inc/typo.inc"
%include "src/session.inc"

section .bss
alignb 16
s_args:     resq 1
g_launch:   resb STR_size           ; the folder typo was started in
g_cwd:      resb STR_size           ; the folder of the session's project
g_dir:      resb STR_size           ; where new sessions are written; ptr 0: in memory
arena_ids:  resb ARENA_size         ; ids handed to callers

section .text

; ---- opening ----

; swap: make a session the open one.  in rdi = SESS*
PRIV swap
    push qword [g_sess]
    mov [g_sess], rdi
    pop rdi
    jmp sstore_free

; path_like: does a selector name a file?  in rdi, rsi = text  out eax
PRIV path_like
    push rbx
    push r12
    sub rsp, 8
    mov rbx, rdi
    mov r12, rsi
    LSTR rdx, rcx, ".jsonl"
    call str_ends
    test eax, eax
    jnz .out
    mov rdi, rbx
    mov rsi, r12
    mov edx, '/'
    call str_find_byte
    test rax, rax
    jns .yes
    mov rdi, rbx
    mov rsi, r12
    mov edx, '\'
    call str_find_byte
    test rax, rax
    jns .yes
    xor eax, eax
    jmp .out
.yes:
    mov eax, 1
.out:
    add rsp, 8
    pop r12
    pop rbx
    ret

; abs_path: in rdi, rsi = path      out rax, rdx (permanent); negative on failure
PRIV abs_path
    ENTER
    mov r12, rdi
    mov r13, rsi
    lea rdi, [arena_perm]
    mov rsi, r12
    mov rdx, r13
    call path_from_input
    JERR .out
    mov rcx, rax
    mov r8, rdx
    lea rdi, [arena_perm]
    mov rsi, [g_launch]
    mov rdx, [g_launch + 8]
    call path_resolve
.out:
    LEAVE

; load_file: an existing path as a session.  in rdi, rsi = path  out rax = SESS*; -E_MSG
PRIV load_file
    ENTER
    mov r12, rdi
    mov r13, rsi
    call file_kind
    cmp eax, S_IFDIR
    je .dir
    mov rdi, r12
    mov rsi, r13
    xor edx, edx
    call sstore_load
    LEAVE
.dir:
    ERRF "EISDIR: illegal operation on a directory, read"
    LEAVE

; select_session: the file a selector leads to, asking before a session of another folder
; is forked (startup_session.rs select).
; in  rbx = ARGS*      out rax = 0 go on, 1 stop (answered no), negative error
PRIV select_session
    ENTER 128
    %define .dirs   L(0)            ; 40 bytes
    %define .sel    L(40)           ; STR* in ARGS
    %define .path   L(48)
    %define .plen   L(56)
    %define .other  L(64)
    %define .olen   L(72)
    %define .answer L(88)           ; BUF
    lea rax, [rbx + ARGS.fork]
    cmp qword [rax + STR.ptr], 0
    jne .have
    lea rax, [rbx + ARGS.session]
    cmp qword [rax + STR.ptr], 0
    je .ok
.have:
    mov [.sel], rax
    mov rdi, [rax + STR.ptr]
    mov rsi, [rax + STR.len]
    call path_like
    test eax, eax
    jnz .ok
    mov rdi, rbx
    lea rsi, [g_launch]
    lea rdx, [.dirs]
    call slist_dirs
    JERR .out
    mov rsi, [.sel]
    mov rdx, [rsi + STR.len]
    mov rsi, [rsi + STR.ptr]
    lea rdi, [.dirs]
    mov ecx, 1
    call slist_discover
    JERR .out
    test rax, rax
    jnz .found
    xor r12d, r12d                  ; this folder, then all
.lookup:
    mov rax, [.sel]
    mov rdi, rbx
    lea rsi, [g_launch]
    mov rdx, r12
    mov rcx, [rax + STR.ptr]
    mov r8, [rax + STR.len]
    call slist_lookup
    JERR .out
    test rax, rax
    jnz .matched
    inc r12
    cmp r12, 2
    jb .lookup
    jmp .ok                         ; Session::open reports the miss
.matched:
    test r12, r12
    jz .found
    cmp qword [rbx + ARGS.fork + STR.ptr], 0
    jne .found
    ; started in another project
    mov [.path], rax
    mov [.plen], rdx
    mov [.other], rcx
    mov [.olen], r8
    mov rdi, [rbx + ARGS.mode + STR.ptr]
    mov rsi, [rbx + ARGS.mode + STR.len]
    test rdi, rdi
    jz .terminal
    LSTR rdx, rcx, "rpc"
    call str_eq
    test eax, eax
    jnz .ask
.terminal:
    xor edi, edi
    call sys_isatty
    test eax, eax
    jnz .ask
    mov rax, [.sel]
    ERRF "Session found in different project: %s%cTypo cannot ask whether to fork it, because the input is not a terminal. To copy it into this folder, use --fork %s instead of --session.", qword [.other], qword [.olen], 10, qword [rax + STR.ptr], qword [rax + STR.len]
    jmp .out
.ask:
    xor eax, eax
    mov [.answer], rax
    mov [.answer + 8], rax
    mov [.answer + 16], rax
    lea rdi, [.answer]
    LSTR rsi, rdx, "Session found in different project: "
    call buf_append
    lea rdi, [.answer]
    mov rsi, [.other]
    mov rdx, [.olen]
    call buf_append
    mov rdi, [.answer + BUF.ptr]
    mov rsi, [.answer + BUF.len]
    call out_line
    mov edi, 2
    LSTR rsi, rdx, "Fork this session into current directory? [y/N] "
    call sys_write_all
    mov qword [.answer + BUF.len], 0
.read:
    lea rdi, [.answer]
    mov esi, 64
    call buf_reserve
    mov rsi, rax
    xor edi, edi
    mov edx, 1
    call sys_read
    test rax, rax
    jle .answered
    mov rsi, [.answer + BUF.ptr]
    add rsi, [.answer + BUF.len]
    cmp byte [rsi], 10
    je .answered
    inc qword [.answer + BUF.len]
    cmp qword [.answer + BUF.len], 4096
    jb .read
.answered:
    mov rdi, [.answer + BUF.ptr]
    mov rsi, [.answer + BUF.len]
    call str_trim_js
    mov r12, rax
    mov r13, rdx
    mov rdi, rax
    mov rsi, rdx
    LSTR rdx, rcx, "y"
    call str_eq_ci
    mov r14d, eax
    mov rdi, r12
    mov rsi, r13
    LSTR rdx, rcx, "yes"
    call str_eq_ci
    or r14d, eax
    lea rdi, [.answer]
    call buf_free
    test r14d, r14d
    jnz .fork
    LSTR rdi, rsi, "Aborted."
    call out_line
    mov eax, 1
    jmp .out
.fork:
    mov qword [rbx + ARGS.session + STR.ptr], 0
    mov qword [rbx + ARGS.session + STR.len], 0
    mov rax, [.path]
    mov [rbx + ARGS.fork + STR.ptr], rax
    mov rax, [.plen]
    mov [rbx + ARGS.fork + STR.len], rax
    jmp .ok
.found:
    mov rcx, [.sel]
    mov [rcx + STR.ptr], rax
    mov [rcx + STR.len], rdx
.ok:
    xor eax, eax
.out:
    LEAVE
%undef .dirs
%undef .sel
%undef .path
%undef .plen
%undef .other
%undef .olen
%undef .answer

; open_session: Session::open.  in rbx = ARGS*     out rax = SESS*; negative
PRIV open_session
    ENTER 128
    %define .dirs   L(0)
    %define .sel    L(40)           ; STR* or 0
    %define .expl   L(48)           ; STR: explicit path, ptr 0 none
    %define .path   L(64)           ; STR: chosen file
    %define .id     L(80)           ; STR* or 0
    xor eax, eax
    mov [.sel], rax
    mov [.expl], rax
    mov [.expl + 8], rax
    mov [.path], rax
    mov [.path + 8], rax
    mov [.id], rax
    cmp qword [rbx + ARGS.session_id + STR.ptr], 0
    je .no_id
    lea rax, [rbx + ARGS.session_id]
    mov [.id], rax
.no_id:
    cmp byte [rbx + ARGS.no_session], 0
    je .persist
    mov rdi, [.id]
    lea rsi, [g_cwd]
    xor edx, edx
    xor ecx, ecx
    call sstore_fresh
    jmp .out
.persist:
    mov rdi, rbx
    lea rsi, [g_launch]
    lea rdx, [.dirs]
    call slist_dirs
    JERR .out
    mov rax, [.dirs]
    mov [g_dir], rax
    mov rax, [.dirs + 8]
    mov [g_dir + 8], rax
    lea rax, [rbx + ARGS.fork]
    cmp qword [rax + STR.ptr], 0
    jne .selector
    lea rax, [rbx + ARGS.session]
    cmp qword [rax + STR.ptr], 0
    je .fork_id
.selector:
    mov [.sel], rax
    mov rdi, [rax + STR.ptr]
    mov rsi, [rax + STR.len]
    call path_like
    test eax, eax
    jz .fork_id
    mov rax, [.sel]
    mov rdi, [rax + STR.ptr]
    mov rsi, [rax + STR.len]
    call abs_path
    JERR .out
    mov [.expl], rax
    mov [.expl + 8], rdx
    mov [.path], rax
    mov [.path + 8], rdx
.fork_id:
    cmp qword [.id], 0
    je .discover
    cmp qword [rbx + ARGS.fork + STR.ptr], 0
    je .discover
    lea rdi, [.dirs]
    mov rax, [.id]
    mov rsi, [rax + STR.ptr]
    mov rdx, [rax + STR.len]
    mov ecx, 1
    call slist_discover
    JERR .out
    test rax, rax
    jz .discover
    mov rax, [.id]
    ERRF "Session already exists with id '%s'", qword [rax + STR.ptr], qword [rax + STR.len]
    jmp .out
.discover:
    cmp qword [.path], 0
    jne .chosen
    cmp qword [.sel], 0
    jne .find
    cmp qword [.id], 0
    jne .find
    cmp byte [rbx + ARGS.continue_session], 0
    je .chosen
.find:
    xor esi, esi
    xor edx, edx
    xor ecx, ecx                    ; a selector may be the start of an id
    mov rax, [.sel]
    test rax, rax
    jnz .by_query
    mov ecx, 1
    mov rax, [.id]
    test rax, rax
    jz .search
.by_query:
    mov rsi, [rax + STR.ptr]
    mov rdx, [rax + STR.len]
.search:
    lea rdi, [.dirs]
    call slist_discover
    JERR .out
    mov [.path], rax
    mov [.path + 8], rdx
    test rax, rax
    jnz .chosen
    mov rax, [.sel]
    test rax, rax
    jz .chosen
    ERRF "No session found matching '%s'", qword [rax + STR.ptr], qword [rax + STR.len]
    jmp .out
.chosen:
    cmp qword [rbx + ARGS.fork + STR.ptr], 0
    je .plain
    cmp qword [.path], 0
    jne .fork
    ERRF "Fork source not found"
    jmp .out
.fork:
    mov rdi, [.path]
    mov rsi, [.path + 8]
    call abs_path
    JERR .out
    mov r12, rax
    mov r13, rdx
    mov rdi, rax
    mov rsi, rdx
    call file_exists
    test eax, eax
    jz .cannot
    mov rdi, r12
    mov rsi, r13
    mov edx, 1
    call sstore_load
    cmp rax, -5099                  ; not a session
    je .cannot
    JERR .out
    mov rdi, rax
    mov rsi, [.id]
    lea rdx, [g_cwd]
    lea rcx, [g_dir]
    call sstore_fork_of
    jmp .out
.cannot:
    ERRF "Cannot fork: source session file is empty or invalid: %s", r12, r13
    jmp .out
.plain:
    cmp qword [.path], 0
    je .fresh
    mov rdi, [.path]
    mov rsi, [.path + 8]
    call file_exists
    test eax, eax
    jz .fresh
    mov rdi, [.path]
    mov rsi, [.path + 8]
    call load_file
    jmp .out
.fresh:
    mov rdi, [.id]
    lea rsi, [g_cwd]
    lea rdx, [g_dir]
    lea rcx, [.expl]
    call sstore_fresh
.out:
    LEAVE
%undef .dirs
%undef .sel
%undef .expl
%undef .path
%undef .id

; workspace: the folder a session belongs to; an error when it is gone.
; in  rdi = SESS*      out rax, rdx; rax = -E_MSG
PRIV workspace
    ENTER
    mov rbx, rdi
    mov rdi, [rbx + SESS.header]
    LSTR rsi, rdx, "cwd"
    call sutil_get_str
    mov r12, rax
    mov r13, rdx
    test rdx, rdx
    jz .launch
    mov rdi, rax
    mov rsi, rdx
    call abs_path
    JERR .out
    mov r14, rax
    mov r15, rdx
    mov rdi, rax
    mov rsi, rdx
    call file_kind
    cmp eax, S_IFDIR
    jne .gone
    mov rax, r14
    mov rdx, r15
    jmp .out
.launch:
    mov rax, [g_launch]
    mov rdx, [g_launch + 8]
    jmp .out
.gone:
    ERRF "Stored session working directory does not exist: %s%cSession file: %s%cCurrent working directory: %s", r12, r13, 10, qword [rbx + SESS.path + STR.ptr], qword [rbx + SESS.path + STR.len], 10, qword [g_launch], qword [g_launch + 8]
.out:
    LEAVE

; sess_open: open the session the arguments ask for.
; in  rdi = ARGS*      out rax = 0; 1 when the user declined (stop with success); -E_MSG
FUNC sess_open
    ENTER
    mov rbx, rdi
    mov [s_args], rdi
    mov qword [g_dir], 0
    mov qword [g_dir + 8], 0
    lea rdi, [arena_perm]
    call sys_cwd
    JERR .out
    mov [g_launch], rax
    mov [g_launch + 8], rdx
    mov [g_cwd], rax
    mov [g_cwd + 8], rdx
    cmp byte [rbx + ARGS.no_session], 0
    jne .open
    ; the folder for session files, decided before anything else
    mov rdi, rbx
    mov rsi, rax
    call scfg_session_dir_setting
    JERR .out
    test rax, rax
    jz .select
    mov [rbx + ARGS.session_dir + STR.ptr], rax
    mov [rbx + ARGS.session_dir + STR.len], rdx
.select:
    call select_session
    test rax, rax
    jnz .out
.open:
    call open_session
    JERR .out
    mov r12, rax
    mov rdi, rax
    call swap
    ; a continued session works here; an opened one where it was made
    cmp byte [rbx + ARGS.continue_session], 0
    je .stored
    cmp qword [rbx + ARGS.session + STR.ptr], 0
    je .name
.stored:
    mov rdi, r12
    call workspace
    JERR .out
    mov [g_cwd], rax
    mov [g_cwd + 8], rdx
.name:
    cmp qword [rbx + ARGS.name + STR.ptr], 0
    je .ok
    mov rdi, [rbx + ARGS.name + STR.ptr]
    mov rsi, [rbx + ARGS.name + STR.len]
    call sess_set_name
    JERR .out
.ok:
    xor eax, eax
.out:
    LEAVE

; ---- queries ----

FUNC sess_cwd                       ; out rax, rdx = folder of the session's project
    mov rax, [g_cwd]
    mov rdx, [g_cwd + 8]
    ret

FUNC sess_header
    mov rax, [g_sess]
    mov rax, [rax + SESS.header]
    ret

FUNC sess_id
    mov rax, [g_sess]
    mov rdi, [rax + SESS.header]
    LSTR rsi, rdx, "id"
    jmp sutil_get_str

FUNC sess_file
    mov rax, [g_sess]
    mov rdx, [rax + SESS.path + STR.len]
    mov rax, [rax + SESS.path + STR.ptr]
    test rdx, rdx
    jnz .out
    xor eax, eax
.out:
    ret

FUNC sess_damage                    ; out rax, rdx = what to say about lost lines; 0, 0
    mov rax, [g_sess]
    mov rdx, [rax + SESS.damage + STR.len]
    mov rax, [rax + SESS.damage + STR.ptr]
    ret

FUNC sess_leaf                      ; out rax = id node of the current leaf, or 0
    mov rax, [g_sess]
    mov rax, [rax + SESS.leaf]
    ret

FUNC sess_entries
    mov rax, [g_sess]
    mov rax, [rax + SESS.entries]
    ret

; sess_name: the last name given, trimmed.  out rax, rdx; 0, 0 when unset
FUNC sess_name
    ENTER
    mov rax, [g_sess]
    mov rdi, [rax + SESS.entries]
    call json_first
    mov rbx, rax
    xor r12d, r12d                  ; last session_info
.next:
    test rbx, rbx
    jz .done
    mov rdi, rbx
    LSTR rsi, rdx, "session_info"
    call sutil_type_is
    test eax, eax
    cmovnz r12, rbx
    mov rbx, [rbx + JN.next]
    jmp .next
.done:
    test r12, r12
    jz .none
    mov rdi, r12
    LSTR rsi, rdx, "name"
    call sutil_get_str
    mov rdi, rax
    mov rsi, rdx
    call str_trim_js
    test rdx, rdx
    jz .none
    LEAVE
.none:
    xor eax, eax
    xor edx, edx
    LEAVE

; ---- appending ----

; persisted: entries that only reach the file once it exists.  in rdi = entry  out eax
PRIV waits_for_file
    push rbx
    mov rbx, rdi
%macro WAITS 1
    mov rdi, rbx
    LSTR rsi, rdx, %1
    call sutil_type_is
    test eax, eax
    jnz .out
%endmacro
    WAITS "model_change"
    WAITS "thinking_level_change"
    WAITS "session_info"
    WAITS "custom_message"
.out:
    pop rbx
    ret

; append: in rdi = entry node in the session's arena, rsi = 1 to write now
; out rax, rdx = id; rax = negative error
PRIV append
    sub rsp, 8
    mov rdx, rsi
    mov rsi, rdi
    mov rdi, [g_sess]
    call sstore_append_entry
    add rsp, 8
    test rax, rax
    js .out
    mov rax, [rdx + JN.ptr]
    mov rdx, [rdx + JN.len]
.out:
    ret

; sess_append: in rdi = entry object without id, parentId, timestamp
; out rax, rdx = id; rax = negative error
FUNC sess_append
    ENTER
    mov rsi, rdi
    mov rax, [g_sess]
    lea rdi, [rax + SESS.arena]
    call json_clone
    mov rbx, rax
    mov r12d, 1
    mov rdi, rax
    call waits_for_file
    test eax, eax
    jz .write
    mov rax, [g_sess]
    cmp qword [rax + SESS.size], 0
    setne r12b
    movzx r12d, r12b
.write:
    mov rdi, rbx
    mov rsi, r12
    call append
    LEAVE

; sess_append_message: in rdi = message node      out rax, rdx = entry id; negative
FUNC sess_append_message
    ENTER
    mov r12, rdi
    mov rax, [g_sess]
    lea rbx, [rax + SESS.arena]
    mov rdi, rbx
    call json_new_obj
    mov r13, rax
    mov rdi, rbx
    mov rsi, rax
    LSTR r8, r9, "message"
    LSTR rdx, rcx, "type"
    call json_set_str
    mov rdi, rbx
    mov rsi, r12
    call json_clone
    mov r14, rax
    mov r8, rax
    mov rdi, rbx
    mov rsi, r13
    LSTR rdx, rcx, "message"
    call json_set
    ; a new file starts with what was asked or answered
    mov r15d, 1
    mov rax, [g_sess]
    cmp qword [rax + SESS.size], 0
    jne .write
    mov rdi, r14
    LSTR rsi, rdx, "role"
    LSTR rcx, r8, "user"
    call sutil_is
    test eax, eax
    jnz .write
    mov rdi, r14
    LSTR rsi, rdx, "role"
    LSTR rcx, r8, "assistant"
    call sutil_is
    mov r15d, eax
.write:
    mov rdi, r13
    mov rsi, r15
    call append
    LEAVE

; sess_set_name: in rdi, rsi = name        out rax = 0 / error
FUNC sess_set_name
    ENTER BUF_size + 8
    mov r12, rdi
    mov r13, rsi
    call str_trim_js
    mov r12, rax
    mov r13, rdx
    xor eax, eax
    mov [L(0)], rax
    mov [L(8)], rax
    mov [L(16)], rax
    xor r14d, r14d                  ; start of a line
    xor r15d, r15d
.byte:
    cmp r15, r13
    jae .piece
    cmp byte [r12 + r15], 10
    je .piece
    cmp byte [r12 + r15], 13
    je .piece
    inc r15
    jmp .byte
.piece:
    cmp r15, r14
    jbe .skip
    cmp qword [L(BUF.len)], 0
    je .add
    lea rdi, [L(0)]
    mov esi, ' '
    call buf_byte
.add:
    lea rdi, [L(0)]
    lea rsi, [r12 + r14]
    mov rdx, r15
    sub rdx, r14
    call buf_append
.skip:
    cmp r15, r13
    jae .entry
    inc r15
    mov r14, r15
    jmp .byte
.entry:
    mov rax, [g_sess]
    lea rbx, [rax + SESS.arena]
    mov rdi, rbx
    call json_new_obj
    mov r12, rax
    mov rdi, rbx
    mov rsi, rax
    LSTR r8, r9, "session_info"
    LSTR rdx, rcx, "type"
    call json_set_str
    mov rdi, rbx
    lea rsi, [L(0)]
    call buf_dup
    mov r8, rax
    mov r9, rdx
    mov rdi, rbx
    mov rsi, r12
    LSTR rdx, rcx, "name"
    call json_set_str
    mov rax, [g_sess]
    xor esi, esi
    cmp qword [rax + SESS.size], 0
    setne sil
    mov rdi, r12
    call append
    mov r12, rax
    lea rdi, [L(0)]
    call buf_free
    mov rax, r12
    test rax, rax
    js .out
    xor eax, eax
.out:
    LEAVE

; ---- the tree ----

; find_entry: the last entry with this id.  in rdi, rsi = id  out rax = entry or 0
PRIV find_entry
    ENTER
    mov r12, rdi
    mov r13, rsi
    xor r14d, r14d
    mov rax, [g_sess]
    mov rdi, [rax + SESS.entries]
    call json_first
    mov rbx, rax
.next:
    test rbx, rbx
    jz .done
    JSTR rbx, "id"
    test rax, rax
    jz .step
    mov rdi, rax
    mov rsi, rdx
    mov rdx, r12
    mov rcx, r13
    call str_eq
    test eax, eax
    cmovnz r14, rbx
.step:
    mov rbx, [rbx + JN.next]
    jmp .next
.done:
    mov rax, r14
    LEAVE

; sess_navigate: move the leaf.  in rdi, rsi = entry id (length 0: before the first one)
FUNC sess_navigate
    ENTER
    mov r12, rdi
    mov r13, rsi
    test r13, r13
    jz .root
    call find_entry
    test rax, rax
    jz .unknown
    JGET rax, "id"
    mov rbx, [g_sess]
    mov [rbx + SESS.leaf], rax
    xor eax, eax
    LEAVE
.root:
    mov rax, [g_sess]
    mov qword [rax + SESS.leaf], 0
    xor eax, eax
    LEAVE
.unknown:
    ERRF "Unknown session tree entry"
    LEAVE

; ---- other sessions ----

; sess_new: a fresh session in the same project.
; in  rdi, rsi = parent session file (rdi = 0: none)      out rax = 0 / error
FUNC sess_new
    ENTER
    mov r12, rdi
    mov r13, rsi
    xor edi, edi
    lea rsi, [g_cwd]
    lea rdx, [g_dir]
    xor ecx, ecx
    call sstore_fresh
    JERR .out
    mov rbx, rax
    test r12, r12
    jz .take
    test r13, r13
    jz .take
    lea rdi, [rbx + SESS.arena]
    mov rsi, [rbx + SESS.header]
    mov r8, r12
    mov r9, r13
    LSTR rdx, rcx, "parentSession"
    call json_set_str
    cmp qword [rbx + SESS.path + STR.len], 0
    je .take
    mov qword [rbx + SESS.pending + BUF.len], 0
    lea rdi, [rbx + SESS.pending]
    mov rsi, [rbx + SESS.header]
    call json_write
    lea rdi, [rbx + SESS.pending]
    mov esi, 10
    call buf_byte
.take:
    mov rdi, rbx
    call swap
    xor eax, eax
.out:
    LEAVE

; sess_switch: open another session file, or name a new one.
; in  rdi, rsi = path      out rax = 0 / -E_MSG
FUNC sess_switch
    ENTER 32 + STAT_size
    mov [L(16)], rdi
    mov [L(24)], rsi
    call abs_path
    JERR .out
    mov r12, rax
    mov r13, rdx
    mov rdi, rax
    mov rsi, rdx
    lea rdx, [L(32)]
    call file_stat
    cmp rax, -ENOENT
    je .new
    JERR .refused                   ; a name that no file can have is no new session
    mov eax, [L(32) + STAT.mode]
    and eax, S_IFMT
    cmp eax, S_IFDIR
    je .load
    cmp eax, S_IFREG
    jne .other
.load:
    mov rdi, r12
    mov rsi, r13
    call load_file
    JERR .out
    jmp .take
.new:
    mov rdi, r12
    mov rsi, r13
    call path_dir
    mov rdi, rax
    mov rsi, rdx
    mov edx, 0o777
    call dir_make_all
    JERR .io
    mov [L(0)], r12
    mov [L(8)], r13
    xor edi, edi
    lea rsi, [g_cwd]
    xor edx, edx
    lea rcx, [L(0)]
    call sstore_fresh
    JERR .out
.take:
    mov rbx, rax
    mov rdi, rax
    call workspace
    test rax, rax
    js .free
    mov [g_cwd], rax
    mov [g_cwd + 8], rdx
    mov rdi, rbx
    call swap
    xor eax, eax
    jmp .out
.free:
    mov r12, rax
    mov rdi, rbx
    call sstore_free
    mov rax, r12
    jmp .out
.other:
    ERRF "Not a session file: %s", r12, r13
.out:
    LEAVE
.refused:
    mov rbx, rax
    mov rdi, r12
    mov rsi, r13
    call tool_nul
    test rax, rax
    js .nul
    mov rax, rbx
.io:                                ; rax = -errno: say which path
    mov rdi, rax
    call err_text
    ERRF "%s: %s", qword [L(16)], qword [L(24)], rax, rdx
    LEAVE
.nul:
    ERRF "%s: file name contained an unexpected NUL byte", qword [L(16)], qword [L(24)]
    LEAVE

; branch_to: copy the path to a leaf into a new session and make it the open one.
; in  rdi = id node or 0      out rax = 0 / error
PRIV branch_to
    sub rsp, 8
    mov rsi, rdi
    mov rdi, [g_sess]
    test rsi, rsi
    jz .saved
    cmp qword [rdi + SESS.path + STR.len], 0
    je .saved
    cmp qword [rdi + SESS.size], 0
    je .unsaved
.saved:
    lea rdx, [g_cwd]
    call sstore_branch_from
    test rax, rax
    js .out
    mov rdi, rax
    call swap
    xor eax, eax
.out:
    add rsp, 8
    ret
.unsaved:
    ERRF "This session has not been saved yet. Send a message before cloning or forking it."
    jmp .out

; sess_fork: a new session that ends before one of the user's messages.
; in  rdi, rsi = entry id
; out rax = 0, rdx = text of that message, rcx = its length; rax negative: error
FUNC sess_fork
    ENTER BUF_size + 8
    call find_entry
    test rax, rax
    jz .invalid
    mov rbx, rax
    mov rdi, rax
    LSTR rsi, rdx, "message"
    call sutil_type_is
    test eax, eax
    jz .invalid
    JGET rbx, "message"
    mov r12, rax
    mov rdi, rax
    LSTR rsi, rdx, "role"
    LSTR rcx, r8, "user"
    call sutil_is
    test eax, eax
    jz .invalid
    ; the text, kept beyond the old session
    xor eax, eax
    mov [L(0)], rax
    mov [L(8)], rax
    mov [L(16)], rax
    mov rdi, r12
    lea rsi, [L(0)]
    call sproj_user_text
    lea rdi, [arena_ids]
    call arena_reset
    lea rdi, [arena_ids]
    lea rsi, [L(0)]
    call buf_dup
    mov r13, rax
    mov r14, rdx
    lea rdi, [L(0)]
    call buf_free
    JGET rbx, "parentId"
    mov r12, rax
    mov rdi, rax
    call sutil_truthy
    test eax, eax
    jnz .branch
    xor r12d, r12d
.branch:
    mov rdi, r12
    call branch_to
    JERR .out
    mov rdx, r13
    mov rcx, r14
    jmp .out
.invalid:
    ERRF "Invalid entry ID for forking"
.out:
    LEAVE

; sess_clone: the current branch as a new session.  out rax = 0 / error
FUNC sess_clone
    ENTER
    mov rax, [g_sess]
    mov rbx, [rax + SESS.leaf]
    mov rdi, rbx
    call sutil_truthy
    test eax, eax
    jz .none
    mov rdi, rbx
    call branch_to
    LEAVE
.none:
    ERRF "Cannot clone session: no current entry selected"
    LEAVE

; ---- the run ----

; fail: print the message of an error.  in rdi = code, rsi = 1 to mark it "Error: "
; out eax = 1
PRIV fail
    ENTER
    mov r12, rsi
    call err_text
    mov r13, rax
    mov r14, rdx
    test r12, r12
    jz .bare
%macro BARE 1
    mov rdi, r13
    mov rsi, r14
    LSTR rdx, rcx, %1
    call str_starts
    test eax, eax
    jnz .bare
%endmacro
    BARE "No session found matching"
    BARE "Session already exists with id"
    BARE "Error:"
    ERRLN "Error: %s", r13, r14
    jmp .out
.bare:
    ERRLN "%s", r13, r14
.out:
    mov eax, 1
    LEAVE

; session_folder: a --session-dir or TYPO_SESSION_DIR that is a file is named as such.
; in  rbx = ARGS*      out rax = 0 / -E_MSG
PRIV session_folder
    ENTER 16
    mov r12, [rbx + ARGS.session_dir + STR.ptr]
    mov r13, [rbx + ARGS.session_dir + STR.len]
    LSTR r14, r15, "--session-dir"
    test r12, r12
    jz .env
    test r13, r13
    jnz .check
.env:
    LSTR r14, r15, "TYPO_SESSION_DIR"
    mov rdi, r14
    mov rsi, r15
    call env_get
    mov r12, rax
    mov r13, rdx
    test rdx, rdx
    jnz .check
    LSTR r14, r15, "PI_CODING_AGENT_SESSION_DIR"
    mov rdi, r14
    mov rsi, r15
    call env_get
    mov r12, rax
    mov r13, rdx
    test rdx, rdx
    jz .ok
.check:
    lea rdi, [arena_perm]
    mov rsi, r12
    mov rdx, r13
    call path_from_input
    JERR .out
    mov rdi, rax
    mov rsi, rdx
    call file_kind
    test eax, eax
    jz .ok
    cmp eax, S_IFDIR
    je .ok
    ERRF "Error: %s: %s is not a folder. Name a folder.", r14, r15, r12, r13
    jmp .out
.ok:
    xor eax, eax
.out:
    LEAVE

; local_paths: --prompt-template and --theme must exist when they name a path.
; in  rdi = BUF of STR, rsi, rdx = flag name     out rax = 0 / -E_MSG
PRIV local_paths
    ENTER 16
    mov r12, [rdi + BUF.ptr]
    mov r13, [rdi + BUF.len]
    add r13, r12
    mov r14, rsi
    mov r15, rdx
.next:
    cmp r12, r13
    jae .ok
    mov rdi, [r12 + STR.ptr]
    mov rsi, [r12 + STR.len]
    add r12, STR_size
    mov [L(0)], rdi
    mov [L(8)], rsi
    call str_trim_js
    mov rbx, rax
    push rdx
    push rdx
%macro PACKAGE 1
    mov rdi, rbx
    mov rsi, [rsp]
    LSTR rdx, rcx, %1
    call str_starts
    test eax, eax
    jnz .package
%endmacro
    PACKAGE "npm:"
    PACKAGE "git:"
    PACKAGE "github:"
    PACKAGE "http:"
    PACKAGE "https:"
    PACKAGE "ssh:"
    PACKAGE "builtin:"
    add rsp, 16
    mov rdi, [L(0)]
    mov rsi, [L(8)]
    call abs_path
    JERR .out
    mov rdi, rax
    mov rsi, rdx
    call file_exists
    test eax, eax
    jnz .next
    ERRF "Error: %s path does not exist: %s", r14, r15, qword [L(0)], qword [L(8)]
    jmp .out
.package:
    add rsp, 16
    jmp .next
.ok:
    xor eax, eax
.out:
    LEAVE

; mode_is: in rbx = ARGS*, rdi, rsi = name     out eax
PRIV mode_is
    mov rdx, rdi
    mov rcx, rsi
    mov rdi, [rbx + ARGS.mode + STR.ptr]
    mov rsi, [rbx + ARGS.mode + STR.len]
    test rdi, rdi
    jz .no
    jmp str_eq
.no:
    xor eax, eax
    ret

; session_main: in rdi = ARGS*       out eax = exit code
FUNC session_main
    ENTER 32
    mov rbx, rdi
    mov [s_args], rdi
    lea rdi, [arena_perm]
    call sys_cwd
    JERR .error
    mov [g_launch], rax
    mov [g_launch + 8], rdx
    mov [g_cwd], rax
    mov [g_cwd + 8], rdx
    call smig_startup
    lea rdi, [rbx + ARGS.prompt_template]
    LSTR rsi, rdx, "--prompt-template"
    call local_paths
    JERR .error
    lea rdi, [rbx + ARGS.theme]
    LSTR rsi, rdx, "--theme"
    call local_paths
    JERR .error
    cmp byte [rbx + ARGS.list_models], 0
    je .acp
    call scfg_init_auth
    mov rdi, rbx
    mov rsi, [g_launch]
    mov rdx, [g_launch + 8]
    call cfg_load
    JERR .error
    mov rdi, [rbx + ARGS.list_query + STR.ptr]
    mov rsi, [rbx + ARGS.list_query + STR.len]
    call smod_list
    JERR .error
    xor eax, eax
    jmp .out
.acp:
    LSTR rdi, rsi, "acp"
    call mode_is
    test eax, eax
    jz .interactive
    call scfg_init_auth
    mov rdi, rbx
    call acp_run
    jmp .code
.interactive:
    mov rdi, rbx
    call args_interactive
    mov r12d, eax
    cmp byte [rbx + ARGS.no_session], 0
    jne .session
    call session_folder
    JERR .error
    cmp byte [rbx + ARGS.resume], 0
    je .session
    cmp qword [rbx + ARGS.session + STR.ptr], 0
    jne .session
    xor edi, edi
    call sys_isatty
    test eax, eax
    jnz .session
    ERRLN "--resume requires a terminal"
    mov eax, 1
    jmp .out
.session:
    mov rdi, rbx
    call sess_open
    test rax, rax
    js .open_failed
    jz .opened
    xor eax, eax                    ; the fork was declined
    jmp .out
.opened:
    mov rdi, rbx
    mov rsi, [g_cwd]
    mov rdx, [g_cwd + 8]
    call cfg_load
    JERR .error
    call scfg_init_auth
    mov rdi, rbx
    call agent_init
    JERR .error
    LSTR rdi, rsi, "rpc"
    call mode_is
    mov r13d, eax
    test eax, eax
    jnz .problems
    test r12d, r12d
    jnz .tui                        ; it shows them itself
.problems:
    call cfg_models_error
    test rax, rax
    jz .no_problems
    ERRLN "Warning: models.json error: %s", rax, rdx
.no_problems:
    test r13d, r13d
    jnz .rpc
    mov rdi, rbx
    call agent_run_print
    jmp .code
.tui:
    mov rdi, rbx
    call tui_run
    jmp .code
.rpc:
    mov rdi, rbx
    call agent_run_rpc
.code:
    ; a mode answers an exit code, or an error whose message is set
    test rax, rax
    js .error
    jmp .out
.open_failed:
    xor esi, esi
    cmp qword [rbx + ARGS.session + STR.ptr], 0
    jne .prefixed
    cmp qword [rbx + ARGS.fork + STR.ptr], 0
    je .report
.prefixed:
    mov esi, 1
.report:
    mov rdi, rax
    call fail
    jmp .out
.error:
    mov rdi, rax
    xor esi, esi
    call fail
.out:
    LEAVE
