; ls, grep and find (search.rs). grep runs ripgrep and find runs fd, as the Rust version
; does; their output is read as it arrives, so both can be cancelled.
%include "src/tools.inc"

O_DIRECTORY equ 0o200000
MAX_LINE_UNITS equ 500

struc SEA
    .head    resb OPH_size
    .find    resq 1             ; 0 grep, 1 find
    .pid     resq 1
    .out_fd  resq 1             ; -1 once closed
    .err_fd  resq 1
    .exited  resq 1
    .status  resq 1
    .limited resq 1
    .count   resq 1
    .limit   resq 1             ; f64
    .context resq 1             ; f64
    .dir     resb STR_size      ; search path, absolute
    .is_dir  resq 1
    .outb    resb BUF_size      ; grep: the unparsed line; find: everything
    .errb    resb BUF_size
    .matches resb BUF_size      ; MATCH rows
    .seen    resb BUF_size      ; grep: the file last asked about
    .hidden  resq 1             ; and whether it is kept from the model
endstruc
struc MATCH
    .path    resb STR_size
    .line    resq 1
    .text    resb STR_size      ; ptr 0 when the event had no text
endstruc
struc ENT
    .key     resb STR_size
    .name    resb STR_size
    .isdir   resq 1
endstruc

section .bss
alignb 8
lossy:      resb BUF_size          ; a name with bad bytes replaced

section .text

; number_or: an argument as f64, or the default.
; in  rdi = arguments, rsi = key, rdx = length, rcx = default bits     out rax = bits
PRIV number_or
    push rbx
    mov rbx, rcx
    call json_get
    test rax, rax
    jz .default
    cmp byte [rax + JN.type], JT_NUM
    jne .default
    mov rdi, rax
    call json_f64
    movq rbx, xmm0
.default:
    mov rax, rbx
    pop rbx
    ret

; put_f64: set a member to a number.  in rdi = arena, rsi = object, rdx, rcx = key,
; r8 = bits
PRIV put_f64
    ENTER 16
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    mov r14, rcx
    movq xmm0, r8
    call json_new_f64
    mov r8, rax
    mov rdi, rbx
    mov rsi, r12
    mov rdx, r13
    mov rcx, r14
    call json_set
    LEAVE

; add_notice: start the next notice.  in rdi = BUF*
PRIV add_notice
    push rbx
    mov rbx, rdi
    cmp qword [rbx + BUF.len], 0
    je .out
    LSTR rsi, rdx, ". "
    call buf_append
.out:
    pop rbx
    ret

; limit_notice: "{limit} {what} limit reached. Use limit={2x} for more{tail}"
; in  rdi = BUF*, rsi = limit bits, rdx, rcx = " what limit reached. ..." and r8, r9 = tail
PRIV limit_notice
    ENTER 48
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    mov r14, rcx
    mov [L(0)], r8
    mov [L(8)], r9
    call add_notice
    mov rdi, rbx
    movq xmm0, r12
    call buf_f64
    mov rdi, rbx
    mov rsi, r13
    mov rdx, r14
    call buf_append
    mov rdi, rbx
    movq xmm0, r12
    addsd xmm0, xmm0
    call buf_f64
    mov rdi, rbx
    mov rsi, [L(0)]
    mov rdx, [L(8)]
    call buf_append
    LEAVE

; output: the result of a list of lines: at most 50 KiB of whole lines, with notices.
; in  rdi = arena, rsi = BUF* of joined lines, rdx = number of lines, rcx = details
;     object, r8 = BUF* of notices
; out rax = result node
PRIV output
    ENTER 64
    mov rbx, rdi
    mov r12, [rsi + BUF.ptr]
    mov r13, [rsi + BUF.len]
    mov [L(0)], rdx                 ; lines
    mov [L(8)], rcx                 ; details
    mov [L(16)], r8                 ; notices
    mov r14, r13                    ; bytes shown
    cmp r13, MAX_OUT
    jbe .notices
    xor r14d, r14d
    xor r15d, r15d                  ; lines taken
    xor r8d, r8d                    ; line start
.line:
    cmp r8, r13
    jae .taken
    mov r9, r8
.end:
    cmp r9, r13
    jae .found
    cmp byte [r12 + r9], 10
    je .found
    inc r9
    jmp .end
.found:
    cmp r9, MAX_OUT                 ; the kept lines are a prefix
    ja .taken
    mov r14, r9
    inc r15
    lea r8, [r9 + 1]
    jmp .line
.taken:
    mov [L(24)], r15
    mov rdi, rbx
    call json_new_obj
    mov r15, rax
    mov rdi, rbx
    mov rsi, r12
    mov rdx, r14
    call arena_dup
    JSETS rbx, r15, "content", rax, rdx
    JSETB rbx, r15, "truncated", 1
    LSTR rax, rdx, "bytes"
    JSETS rbx, r15, "truncatedBy", rax, rdx
    JSETI rbx, r15, "totalLines", [L(0)]
    JSETI rbx, r15, "totalBytes", r13
    JSETI rbx, r15, "outputLines", [L(24)]
    JSETI rbx, r15, "outputBytes", r14
    JSETB rbx, r15, "lastLinePartial", 0
    xor eax, eax
    cmp qword [L(24)], 0
    sete al
    mov [L(32)], rax
    JSETB rbx, r15, "firstLineExceedsLimit", [L(32)]
    mov rax, 9007199254740991
    mov [L(32)], rax
    JSETI rbx, r15, "maxLines", [L(32)]
    JSETI rbx, r15, "maxBytes", MAX_OUT
    JSETN rbx, [L(8)], "truncation", r15
    mov rdi, [L(16)]
    call add_notice
    mov rdi, [L(16)]
    LSTR rsi, rdx, "50.0KB limit reached"
    call buf_append
.notices:
    JGET [L(8)], "linesTruncated"
    test rax, rax
    jz .join
    mov rdi, [L(16)]
    call add_notice
    mov rdi, [L(16)]
    LSTR rsi, rdx, "Some lines truncated to 500 chars. Use read tool to see full lines"
    call buf_append
.join:
    xor eax, eax
    mov [L(32)], rax
    mov [L(40)], rax
    mov [L(48)], rax
    lea rdi, [L(32)]
    mov rsi, r12
    mov rdx, r14
    call buf_append
    mov rax, [L(16)]
    cmp qword [rax + BUF.len], 0
    je .result
    lea rdi, [L(32)]
    LSTR rsi, rdx, 10, 10, "["
    call buf_append
    mov rax, [L(16)]
    lea rdi, [L(32)]
    mov rsi, [rax + BUF.ptr]
    mov rdx, [rax + BUF.len]
    call buf_append
    lea rdi, [L(32)]
    mov esi, ']'
    call buf_byte
.result:
    mov rdi, rbx
    mov rsi, [L(32)]
    mov rdx, [L(40)]
    call tool_text_result
    mov r15, rax
    lea rdi, [L(32)]
    call buf_free
    mov rax, [L(8)]
    cmp qword [rax + JN.len], 0
    je .out
    JSETN rbx, r15, "details", [L(8)]
.out:
    mov rax, r15
    LEAVE

; by_key: in rdi, rsi = ENT*    out eax
PRIV by_key
    mov rax, rsi
    mov rsi, [rdi + ENT.key + STR.len]
    mov rdi, [rdi + ENT.key + STR.ptr]
    mov rdx, [rax + ENT.key + STR.ptr]
    mov rcx, [rax + ENT.key + STR.len]
    jmp str_cmp

; tool_lower_lossy: append the lowercase of a name, bad bytes replaced.
; in  rdi = BUF*, rsi = text, rdx = length
PRIV tool_lower_lossy
    ENTER
    mov rbx, rdi
    mov qword [lossy + BUF.len], 0
    lea rdi, [lossy]
    call utf8_lossy
    mov rdi, rbx
    mov rsi, [lossy + BUF.ptr]
    mov rdx, [lossy + BUF.len]
    call tool_lower
    LEAVE

; tool_ls: in rdi = TOOLCALL*, rsi = arguments     out rax = result node or negative
FUNC tool_ls
    ENTER 8480
    %define v_tool_ls_path   L(0)
    %define v_tool_ls_plen   L(8)
    %define v_tool_ls_limit  L(16)
    %define v_tool_ls_rows   L(24)           ; BUF of ENT
    %define v_tool_ls_lines  L(48)           ; BUF
    %define v_tool_ls_notes  L(72)           ; BUF
    %define v_tool_ls_tmp    L(96)           ; BUF
    %define v_tool_ls_count  L(120)
    %define v_tool_ls_fd     L(128)
    %define v_tool_ls_details L(136)
    %define v_tool_ls_st     L(144)          ; STAT
    %define v_tool_ls_dents  L(256)          ; 8192 bytes
    %define v_tool_ls_tmp2   L(8448)
    mov rbx, rdi
    mov r12, rsi
    mov r15, [rbx + TOOLCALL.arena]
    lea rdi, [v_tool_ls_rows]
    mov esi, 96
    call mem_zero
    mov rax, __float64__(500.0)
    mov rcx, rax
    mov rdi, r12
    LSTR rsi, rdx, "limit"
    call number_or
    mov [v_tool_ls_limit], rax
    JSTR r12, "path"
    test rdx, rdx
    jnz .named
    LSTR rax, rdx, "."
.named:
    mov r13, rax
    mov r14, rdx
    mov rdi, rbx
    mov rsi, rax
    call tool_resolve
    test rax, rax
    js .done
    mov [v_tool_ls_path], rax
    mov [v_tool_ls_plen], rdx
    mov rdi, rax
    mov rsi, rdx
    lea rdx, [v_tool_ls_st]
    call file_stat
    test rax, rax
    js .missing
    mov eax, [v_tool_ls_st + STAT.mode]
    and eax, S_IFMT
    cmp eax, S_IFDIR
    jne .not_dir
    mov rdi, [v_tool_ls_path]
    mov rsi, [v_tool_ls_plen]
    mov edx, O_DIRECTORY
    xor ecx, ecx
    call sys_open
    test rax, rax
    js .unreadable
    mov [v_tool_ls_fd], rax
.batch:
    mov rdi, [v_tool_ls_fd]
    lea rsi, [v_tool_ls_dents]
    mov edx, 8192
    SYSCALL SYS_getdents64
    test rax, rax
    js .read_failed
    jz .read
    mov r13, rax                    ; bytes
    xor r14d, r14d
.entry:
    cmp r14, r13
    jae .batch
    lea rsi, [v_tool_ls_dents + 19]
    add rsi, r14
    movzx eax, word [rsi - 3]
    add r14, rax
    cmp word [rsi], 0x002e          ; "."
    je .entry
    cmp word [rsi], 0x2e2e
    jne .keep
    cmp byte [rsi + 2], 0
    je .entry
.keep:
    xor eax, eax
.len:
    cmp byte [rsi + rax], 0
    je .sized
    inc rax
    jmp .len
.sized:
    mov rdx, rax
    mov rdi, r15
    call arena_dup
    mov [v_tool_ls_tmp2], rax
    mov [v_tool_ls_tmp2 + 8], rdx
    mov qword [v_tool_ls_tmp + BUF.len], 0
    lea rdi, [v_tool_ls_tmp]
    mov rsi, rax
    call tool_lower_lossy
    mov qword [v_tool_ls_lines + BUF.len], 0
    lea rdi, [v_tool_ls_lines]
    mov rsi, [v_tool_ls_tmp + BUF.ptr]
    mov rdx, [v_tool_ls_tmp + BUF.len]
    call tool_coll_key
    mov rdi, r15
    lea rsi, [v_tool_ls_lines]
    call buf_dup
    mov [v_tool_ls_tmp2 + 16], rax
    mov [v_tool_ls_tmp2 + 24], rdx
    mov qword [v_tool_ls_lines + BUF.len], 0
    lea rdi, [v_tool_ls_rows]
    mov esi, ENT_size
    call buf_reserve
    mov rcx, [v_tool_ls_tmp2]
    mov [rax + ENT.name + STR.ptr], rcx
    mov rcx, [v_tool_ls_tmp2 + 8]
    mov [rax + ENT.name + STR.len], rcx
    mov rcx, [v_tool_ls_tmp2 + 16]
    mov [rax + ENT.key + STR.ptr], rcx
    mov rcx, [v_tool_ls_tmp2 + 24]
    mov [rax + ENT.key + STR.len], rcx
    add qword [v_tool_ls_rows + BUF.len], ENT_size
    jmp .entry
.read:
    mov rdi, [v_tool_ls_fd]
    call sys_close
    jmp .sort
.read_failed:
    mov r13, rax
    mov rdi, [v_tool_ls_fd]
    call sys_close
    mov rax, r13
.unreadable:
    mov rdi, rax
    ZSTR rsi, "scandir"
    mov rdx, [v_tool_ls_path]
    mov rcx, [v_tool_ls_plen]
    call tool_fs_error
    mov rdi, rax
    call err_text
    mov r13, rax
    mov r14, rdx
    lea rdi, [v_tool_ls_tmp]
    mov rsi, r13
    mov rdx, r14
    call buf_append
    ERRF "Cannot read directory: %s", qword [v_tool_ls_tmp + BUF.ptr], qword [v_tool_ls_tmp + BUF.len]
    jmp .free
.missing:
    ERRF "Path not found: %s", qword [v_tool_ls_path], qword [v_tool_ls_plen]
    jmp .done
.not_dir:
    ERRF "Not a directory: %s", qword [v_tool_ls_path], qword [v_tool_ls_plen]
    jmp .done
.sort:
    mov rdi, [v_tool_ls_rows + BUF.ptr]
    mov rax, [v_tool_ls_rows + BUF.len]
    xor edx, edx
    mov ecx, ENT_size
    div rcx
    mov rsi, rax
    mov [v_tool_ls_count], rax
    mov edx, ENT_size
    lea rcx, [by_key]
    xor r8d, r8d
    call mem_sort
    mov rdi, r15
    call json_new_obj
    mov [v_tool_ls_details], rax
    mov r13, [v_tool_ls_rows + BUF.ptr]
    xor r14d, r14d                  ; lines
.row:
    cmp qword [v_tool_ls_count], 0
    je .listed
    dec qword [v_tool_ls_count]
    cvtsi2sd xmm0, r14
    movq xmm1, qword [v_tool_ls_limit]
    comisd xmm0, xmm1
    jb .take
    mov rdi, r15
    mov rsi, [v_tool_ls_details]
    LSTR rdx, rcx, "entryLimitReached"
    mov r8, [v_tool_ls_limit]
    call put_f64
    lea rdi, [v_tool_ls_notes]
    mov rsi, [v_tool_ls_limit]
    LSTR rdx, rcx, " entries limit reached. Use limit="
    LSTR r8, r9, " for more"
    call limit_notice
    jmp .listed
.take:
    mov qword [v_tool_ls_tmp + BUF.len], 0
    lea rdi, [v_tool_ls_tmp]
    mov rsi, [v_tool_ls_path]
    mov rdx, [v_tool_ls_plen]
    call buf_append
    lea rdi, [v_tool_ls_tmp]
    mov esi, '/'
    call buf_byte
    lea rdi, [v_tool_ls_tmp]
    mov rsi, [r13 + ENT.name + STR.ptr]
    mov rdx, [r13 + ENT.name + STR.len]
    call buf_append
    mov rdi, [v_tool_ls_tmp + BUF.ptr]
    mov rsi, [v_tool_ls_tmp + BUF.len]
    lea rdx, [v_tool_ls_st]
    call file_stat
    test rax, rax
    js .skip
    test r14, r14
    jz .first
    lea rdi, [v_tool_ls_lines]
    mov esi, 10
    call buf_byte
.first:
    lea rdi, [v_tool_ls_lines]
    mov rsi, [r13 + ENT.name + STR.ptr]
    mov rdx, [r13 + ENT.name + STR.len]
    call utf8_lossy
    mov eax, [v_tool_ls_st + STAT.mode]
    and eax, S_IFMT
    cmp eax, S_IFDIR
    jne .plain
    lea rdi, [v_tool_ls_lines]
    mov esi, '/'
    call buf_byte
.plain:
    inc r14
.skip:
    add r13, ENT_size
    jmp .row
.listed:
    test r14, r14
    jnz .output
    mov rdi, r15
    LSTR rsi, rdx, "(empty directory)"
    call tool_text_result
    jmp .free
.output:
    mov rdi, r15
    lea rsi, [v_tool_ls_lines]
    mov rdx, r14
    mov rcx, [v_tool_ls_details]
    lea r8, [v_tool_ls_notes]
    call output
.free:
    mov r13, rax
    lea rdi, [v_tool_ls_rows]
    call buf_free
    lea rdi, [v_tool_ls_lines]
    call buf_free
    lea rdi, [v_tool_ls_notes]
    call buf_free
    lea rdi, [v_tool_ls_tmp]
    call buf_free
    mov rax, r13
.done:
    LEAVE

; program: a tool's binary: <agent dir>/bin/<name>, else from PATH.
; in  rdi = arena, rsi, rdx = name     out rax = NUL-terminated path, or 0
PRIV program
    ENTER 48
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    call env_agent_dir
    test rax, rax
    js .path
    test rdx, rdx
    jz .path
    xor ecx, ecx
    mov [L(0)], rcx
    mov [L(8)], rcx
    mov [L(16)], rcx
    mov r14, rax
    mov r15, rdx
    lea rdi, [L(0)]
    mov rsi, rax
    call buf_append
    lea rdi, [L(0)]
    LSTR rsi, rdx, "/bin/"
    call buf_append
    lea rdi, [L(0)]
    mov rsi, r12
    mov rdx, r13
    call buf_append
    mov rdi, [L(0)]
    mov rsi, [L(8)]
    call file_kind
    xor r14d, r14d
    cmp eax, S_IFREG
    jne .not_there
    mov rdi, rbx
    lea rsi, [L(0)]
    call buf_dup
    mov r14, rax
.not_there:
    lea rdi, [L(0)]
    call buf_free
    mov rax, r14
    test rax, rax
    jnz .out
.path:
    mov rdi, rbx
    mov rsi, r12
    mov rdx, r13
    call proc_which
    test rax, rax
    jns .out
    xor eax, eax
.out:
    LEAVE

; has_git: is this folder or one above it in a git repository?  in rdi, rsi = absolute dir
PRIV has_git
    ENTER 32
    mov r12, rdi
    mov r13, rsi
    xor eax, eax
    mov [L(0)], rax
    mov [L(8)], rax
    mov [L(16)], rax
    xor r14d, r14d
.dir:
    mov qword [L(8)], 0
    lea rdi, [L(0)]
    mov rsi, r12
    mov rdx, r13
    call buf_append
    lea rdi, [L(0)]
    LSTR rsi, rdx, "/.git"
    call buf_append
    mov rdi, [L(0)]
    mov rsi, [L(8)]
    call file_exists
    test eax, eax
    jnz .yes
    cmp r13, 1
    jbe .done
    mov rdi, r12
    mov rsi, r13
    call path_dir
    cmp rdx, r13
    jae .done
    test rdx, rdx
    jz .done
    mov r12, rax
    mov r13, rdx
    jmp .dir
.yes:
    mov r14d, 1
.done:
    lea rdi, [L(0)]
    call buf_free
    mov eax, r14d
    LEAVE

; push_arg: append a pointer to the argument list.  in rdi = BUF*, rsi = NUL-terminated
PRIV push_arg
    push rsi
    mov rsi, rsp
    mov edx, 8
    call buf_append
    add rsp, 8
    ret

%macro PUSHLIT 2
    mov rdi, %1
    ZSTR rsi, %2
    call push_arg
%endmacro
%macro PUSHREG 2
    mov rsi, %2
    mov rdi, %1
    call push_arg
%endmacro

; tool_search_start: in rdi = TOOLCALL*, rsi = arguments, edx = 0 grep, 1 find
; out rax = handle while it runs, 0 when the result was given
FUNC tool_search_start
    ENTER SPAWN_size + STAT_size + 160
    %define v_tool_search_start_argv    L(0)           ; BUF
    %define v_tool_search_start_spawn   L(32)
    %define v_tool_search_start_st      L(32 + SPAWN_size)
    %define v_tool_search_start_args    L(32 + SPAWN_size + STAT_size)
    %define v_tool_search_start_pattern L(40 + SPAWN_size + STAT_size)
    %define v_tool_search_start_program L(48 + SPAWN_size + STAT_size)
    %define v_tool_search_start_tmp     L(56 + SPAWN_size + STAT_size)    ; BUF
    mov r12, rdi
    mov [v_tool_search_start_args], rsi
    mov r14d, edx
    mov esi, OP_SEARCH
    mov edx, SEA_size
    call tool_op_new
    mov rbx, rax
    mov [rbx + SEA.find], r14
    mov qword [rbx + SEA.out_fd], -1
    mov qword [rbx + SEA.err_fd], -1
    mov r15, [r12 + TOOLCALL.arena]
    lea rdi, [v_tool_search_start_argv]
    mov esi, 24
    call mem_zero
    lea rdi, [v_tool_search_start_tmp]
    mov esi, 24
    call mem_zero
    ; the program
    test r14d, r14d
    jnz .want_fd
    mov rdi, r15
    LSTR rsi, rdx, "rg"
    call program
    test rax, rax
    jnz .have_program
    ERRF "ripgrep (rg) is not available and could not be downloaded"
    jmp .fail
.want_fd:
    mov rdi, r15
    LSTR rsi, rdx, "fd"
    call program
    test rax, rax
    jnz .have_program
    mov rdi, r15
    LSTR rsi, rdx, "fdfind"
    call program
    test rax, rax
    jnz .have_program
    ERRF "fd is not available and could not be downloaded"
    jmp .fail
.have_program:
    mov [v_tool_search_start_program], rax
    ; where to search
    mov rdi, [v_tool_search_start_args]
    LSTR rsi, rdx, "path"
    call json_get
    mov rdi, rax
    call json_str
    test rdx, rdx
    jnz .path_named
    LSTR rax, rdx, "."
.path_named:
    mov rsi, rax
    mov rdi, r12
    call tool_resolve
    test rax, rax
    js .fail
    mov [rbx + SEA.dir + STR.ptr], rax
    mov [rbx + SEA.dir + STR.len], rdx
    JSTR [v_tool_search_start_args], "pattern"
    mov rdi, r15
    mov rsi, rax
    call arena_dup
    mov [v_tool_search_start_pattern], rax
    lea r13, [v_tool_search_start_argv]
    PUSHREG r13, [v_tool_search_start_program]
    test r14d, r14d
    jnz .find_args

    ; ---- grep
    mov rdi, [rbx + SEA.dir + STR.ptr]
    mov rsi, [rbx + SEA.dir + STR.len]
    lea rdx, [v_tool_search_start_st]
    call file_stat
    test rax, rax
    js .missing
    mov eax, [v_tool_search_start_st + STAT.mode]
    and eax, S_IFMT
    cmp eax, S_IFDIR
    sete cl
    movzx ecx, cl
    mov [rbx + SEA.is_dir], rcx
    je .searchable
    cmp eax, S_IFREG
    je .searchable
    ; /dev/null, by any name, reads to its end at once
    cmp eax, S_IFCHR
    jne .special
    mov r14, [v_tool_search_start_st + STAT.rdev]
    LSTR rdi, rsi, "/dev/null"
    lea rdx, [v_tool_search_start_st]
    call file_stat
    test rax, rax
    js .special
    cmp [v_tool_search_start_st + STAT.rdev], r14
    mov r14d, 0
    je .searchable
.special:
    ERRF "Cannot search %s: not a regular file (a pipe or device).", qword [rbx + SEA.dir + STR.ptr], qword [rbx + SEA.dir + STR.len]
    jmp .fail
.searchable:
    mov rdi, [v_tool_search_start_args]
    LSTR rsi, rdx, "limit"
    mov rcx, __float64__(100.0)
    call number_or
    movq xmm0, rax
    mov rax, __float64__(1.0)
    movq xmm1, rax
    maxsd xmm0, xmm1
    movsd [rbx + SEA.limit], xmm0
    mov rdi, [v_tool_search_start_args]
    LSTR rsi, rdx, "context"
    xor ecx, ecx
    call number_or
    movq xmm0, rax
    xorpd xmm1, xmm1
    maxsd xmm0, xmm1
    mov rax, __float64__(1000.0)
    movq xmm1, rax
    minsd xmm0, xmm1
    movsd [rbx + SEA.context], xmm0
    PUSHLIT r13, "--json"
    PUSHLIT r13, "--line-number"
    PUSHLIT r13, "--color=never"
    PUSHLIT r13, "--hidden"
    JGET [v_tool_search_start_args], "ignoreCase"
    mov rdi, rax
    xor esi, esi
    call json_bool
    test eax, eax
    jz .case
    PUSHLIT r13, "--ignore-case"
.case:
    JGET [v_tool_search_start_args], "literal"
    mov rdi, rax
    xor esi, esi
    call json_bool
    test eax, eax
    jz .literal
    PUSHLIT r13, "--fixed-strings"
.literal:
    JSTR [v_tool_search_start_args], "glob"
    test rdx, rdx
    jz .no_glob
    mov rdi, r15
    mov rsi, rax
    call arena_dup
    mov [v_tool_search_start_st], rax
    PUSHLIT r13, "--glob"
    PUSHREG r13, [v_tool_search_start_st]
.no_glob:
    PUSHLIT r13, "--"
    PUSHREG r13, [v_tool_search_start_pattern]
    PUSHREG r13, [rbx + SEA.dir + STR.ptr]
    jmp .spawn_it

    ; ---- find
.find_args:
    mov rdi, [v_tool_search_start_args]
    LSTR rsi, rdx, "limit"
    mov rcx, __float64__(1000.0)
    call number_or
    mov [rbx + SEA.limit], rax
    PUSHLIT r13, "--glob"
    PUSHLIT r13, "--color=never"
    PUSHLIT r13, "--hidden"
    mov rdi, [rbx + SEA.dir + STR.ptr]
    mov rsi, [rbx + SEA.dir + STR.len]
    call has_git
    test eax, eax
    jnz .in_git
    PUSHLIT r13, "--no-require-git"
.in_git:
    mov rax, [v_tool_search_start_pattern]
.slash:
    cmp byte [rax], 0
    je .pattern_ready
    cmp byte [rax], '/'
    je .full_path
    inc rax
    jmp .slash
.full_path:
    PUSHLIT r13, "--full-path"
    mov rax, [v_tool_search_start_pattern]
    cmp byte [rax], '/'
    je .pattern_ready
    cmp word [rax], "**"
    jne .prefix
    cmp byte [rax + 2], '/'
    je .pattern_ready
.prefix:
    lea rdi, [v_tool_search_start_tmp]
    LSTR rsi, rdx, "**/"
    call buf_append
    JSTR [v_tool_search_start_args], "pattern"
    lea rdi, [v_tool_search_start_tmp]
    mov rsi, rax
    call buf_append
    mov rdi, r15
    lea rsi, [v_tool_search_start_tmp]
    call buf_dup
    mov [v_tool_search_start_pattern], rax
.pattern_ready:
    PUSHLIT r13, "--max-results"
    mov qword [v_tool_search_start_tmp + BUF.len], 0
    lea rdi, [v_tool_search_start_tmp]
    movsd xmm0, [rbx + SEA.limit]
    call buf_f64
    mov rdi, r15
    lea rsi, [v_tool_search_start_tmp]
    call buf_dup
    mov [v_tool_search_start_st], rax
    PUSHREG r13, [v_tool_search_start_st]
    PUSHLIT r13, "--"
    PUSHREG r13, [v_tool_search_start_pattern]
    PUSHREG r13, [rbx + SEA.dir + STR.ptr]

.spawn_it:
    mov rdi, r13
    xor esi, esi
    call push_arg
    JSTR [v_tool_search_start_args], "pattern"
    mov rdi, rax
    mov rsi, rdx
    call tool_nul
    test rax, rax
    js .spawn_failed
    test r14d, r14d
    jnz .whole
    JSTR [v_tool_search_start_args], "glob"
    mov rdi, rax
    mov rsi, rdx
    call tool_nul
    test rax, rax
    js .spawn_failed
.whole:
    mov rdi, [rbx + SEA.dir + STR.ptr]
    mov rsi, [rbx + SEA.dir + STR.len]
    call tool_nul
    test rax, rax
    js .spawn_failed
    lea rdi, [v_tool_search_start_spawn]
    mov esi, SPAWN_size
    call mem_zero
    mov rax, [v_tool_search_start_program]
    mov [v_tool_search_start_spawn + SPAWN.path], rax
    mov rax, [v_tool_search_start_argv + BUF.ptr]
    mov [v_tool_search_start_spawn + SPAWN.argv], rax
    mov qword [v_tool_search_start_spawn + SPAWN.flags], SP_PIPE_OUT | SP_PIPE_ERR | SP_NULL_IN | SP_GROUP | SP_LISTED | SP_NONBLOCK
    lea rdi, [v_tool_search_start_spawn]
    call proc_spawn
    test rax, rax
    js .spawn_failed
    mov [rbx + SEA.pid], rax
    mov rax, [v_tool_search_start_spawn + SPAWN.out_fd]
    mov [rbx + SEA.out_fd], rax
    mov rax, [v_tool_search_start_spawn + SPAWN.err_fd]
    mov [rbx + SEA.err_fd], rax
    mov rdi, [rbx + SEA.out_fd]
    mov esi, 1
    lea rdx, [on_output]
    mov rcx, rbx
    call loop_fd_add
    mov rdi, [rbx + SEA.err_fd]
    mov esi, 1
    lea rdx, [on_error]
    mov rcx, rbx
    call loop_fd_add
    mov rdi, [rbx + SEA.pid]
    lea rsi, [on_exit]
    mov rdx, rbx
    call loop_child_add
    lea rdi, [v_tool_search_start_argv]
    call buf_free
    lea rdi, [v_tool_search_start_tmp]
    call buf_free
    mov rax, [rbx + OPH.id]
    LEAVE
.missing:
    ERRF "Path not found: %s", qword [rbx + SEA.dir + STR.ptr], qword [rbx + SEA.dir + STR.len]
    jmp .fail
.spawn_failed:
    mov rdi, rax
    ZSTR rsi, "spawn"
    xor edx, edx
    xor ecx, ecx
    call tool_fs_error
    mov rdi, rax
    call err_text
    mov r13, rax
    mov r15, rdx
    mov qword [v_tool_search_start_tmp + BUF.len], 0
    lea rdi, [v_tool_search_start_tmp]
    mov rsi, rax
    call buf_append
    LSTR rax, rdx, "fd"
    cmp qword [rbx + SEA.find], 0
    jne .named_program
    LSTR rax, rdx, "ripgrep"
.named_program:
    ERRF "Failed to run %s: %s", rax, rdx, qword [v_tool_search_start_tmp + BUF.ptr], qword [v_tool_search_start_tmp + BUF.len]
.fail:
    mov r13, rax
    lea rdi, [v_tool_search_start_argv]
    call buf_free
    lea rdi, [v_tool_search_start_tmp]
    call buf_free
    mov rdi, rbx
    mov rsi, r13
    mov edx, 1
    call tool_op_finish
    xor eax, eax
    LEAVE

; close_pipe: stop watching a pipe and close it.  in rdi = qword holding the fd
PRIV close_pipe
    push rbx
    mov rbx, rdi
    cmp qword [rbx], 0
    jl .out
    mov rdi, [rbx]
    call loop_fd_del
    mov rdi, [rbx]
    call sys_close
    mov qword [rbx], -1
.out:
    pop rbx
    ret

; drain: read what a pipe holds now.  in rdi = qword holding the fd, rsi = BUF*
; out eax = 1 when it ended
PRIV drain
    push rbx
    push r12
    sub rsp, 8
    mov rbx, rdi
    mov r12, rsi
.more:
    mov rdi, r12
    mov esi, 65536
    call buf_reserve
    mov rsi, rax
    mov rdi, [rbx]
    mov edx, 65536
    call sys_read
    cmp rax, -EAGAIN
    je .open
    cmp rax, -EINTR
    je .more
    test rax, rax
    jle .ended
    add [r12 + BUF.len], rax
    jmp .out_open
.ended:
    mov rdi, rbx
    call close_pipe
    mov eax, 1
    jmp .out
.out_open:
.open:
    xor eax, eax
.out:
    add rsp, 8
    pop r12
    pop rbx
    ret

PRIV on_error
    push rbx
    mov rbx, rdi
    lea rdi, [rbx + SEA.err_fd]
    lea rsi, [rbx + SEA.errb]
    call drain
    mov rdi, rbx
    call settle
    pop rbx
    ret

PRIV on_output
    push rbx
    mov rbx, rdi
    lea rdi, [rbx + SEA.out_fd]
    lea rsi, [rbx + SEA.outb]
    call drain
    cmp qword [rbx + SEA.find], 0
    jne .settle
    mov rdi, rbx
    mov esi, eax
    call parse_lines
.settle:
    mov rdi, rbx
    call settle
    pop rbx
    ret

PRIV on_exit
    push rbx
    mov rbx, rdi
    mov [rbx + SEA.status], rsi
    mov qword [rbx + SEA.exited], 1
    call settle
    pop rbx
    ret

; base64: append the bytes of a base64 text.  in rdi = BUF*, rsi, rdx = text
PRIV base64
    ENTER 16
    mov rbx, rdi
    mov r12, rsi
    lea r13, [rsi + rdx]
    xor r14d, r14d                  ; bits held
    xor r15d, r15d                  ; how many
.next:
    cmp r12, r13
    jae .done
    movzx eax, byte [r12]
    inc r12
    lea ecx, [rax - 'A']
    cmp ecx, 25
    jbe .have
    lea ecx, [rax - 'a']
    cmp ecx, 25
    ja .digit
    add ecx, 26
    jmp .have
.digit:
    lea ecx, [rax - '0']
    cmp ecx, 9
    ja .other
    add ecx, 52
    jmp .have
.other:
    mov ecx, 62
    cmp eax, '+'
    je .have
    mov ecx, 63
    cmp eax, '/'
    jne .next
.have:
    shl r14d, 6
    or r14d, ecx
    add r15d, 6
    cmp r15d, 8
    jb .next
    sub r15d, 8
    mov esi, r14d
    mov ecx, r15d
    shr esi, cl
    mov rdi, rbx
    call buf_byte
    jmp .next
.done:
    LEAVE

; one_line: one JSON event of ripgrep.  in rdi = SEA*, rsi, rdx = line
PRIV one_line
    ENTER 80
    %define v_one_line_mark  L(0)
    %define v_one_line_mark2 L(8)
    %define v_one_line_path  L(16)            ; BUF
    %define v_one_line_node  L(40)
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    cmp qword [rbx + SEA.limited], 0
    jne .out
    lea rdi, [arena_tmp]
    call arena_mark
    mov [v_one_line_mark], rax
    mov [v_one_line_mark2], rdx
    lea rdi, [v_one_line_path]
    mov esi, 24
    call mem_zero
    lea rdi, [arena_tmp]
    mov rsi, r12
    mov rdx, r13
    call json_parse
    test rax, rax
    jle .release
    mov r12, rax
    JSTR r12, "type"
    STREQ rax, rdx, "match"
    jz .release
    JGET r12, "data"
    test rax, rax
    jz .release
    mov r12, rax
    JGET r12, "path"
    test rax, rax
    jz .release
    mov r13, rax
    JGET r13, "text"
    test rax, rax
    jz .bytes
    mov rdi, rax
    call json_str
    lea rdi, [v_one_line_path]
    mov rsi, rax
    call buf_append
    jmp .named
.bytes:
    JSTR r13, "bytes"
    test rax, rax
    jz .release
    lea rdi, [v_one_line_path]
    mov rsi, rax
    call base64
.named:
    mov rdi, [v_one_line_path + BUF.ptr]
    mov rsi, [v_one_line_path + BUF.len]
    mov rdx, [rbx + SEA.seen + BUF.ptr]
    mov rcx, [rbx + SEA.seen + BUF.len]
    call str_eq
    test eax, eax
    jnz .asked
    mov qword [rbx + SEA.seen + BUF.len], 0
    lea rdi, [rbx + SEA.seen]
    mov rsi, [v_one_line_path + BUF.ptr]
    mov rdx, [v_one_line_path + BUF.len]
    call buf_append
    mov rdi, [v_one_line_path + BUF.ptr]
    mov rsi, [v_one_line_path + BUF.len]
    call tool_cred_path
    test eax, eax
    jnz .answer
    mov rdi, [v_one_line_path + BUF.ptr]
    mov rsi, [v_one_line_path + BUF.len]
    call pol_hides                  ; a deny rule protects it
.answer:
    mov [rbx + SEA.hidden], rax
.asked:
    cmp dword [rbx + SEA.hidden], 0
    jne .release
    inc qword [rbx + SEA.count]
    JGET r12, "line_number"
    test rax, rax
    jz .counted
    mov rdi, rax
    call json_i64
    mov r14, rax
    lea rdi, [rbx + SEA.matches]
    mov esi, MATCH_size
    call buf_reserve
    mov r15, rax
    mov [r15 + MATCH.line], r14
    mov rax, [rbx + OPH.call]
    mov r14, [rax + TOOLCALL.arena]
    mov rdi, r14
    lea rsi, [v_one_line_path]
    call buf_dup
    mov [r15 + MATCH.path + STR.ptr], rax
    mov [r15 + MATCH.path + STR.len], rdx
    mov qword [r15 + MATCH.text + STR.ptr], 0
    mov qword [r15 + MATCH.text + STR.len], 0
    JGET r12, "lines"
    test rax, rax
    jz .added
    JGET rax, "text"
    test rax, rax
    jz .added
    mov rdi, rax
    call json_str
    mov rdi, r14
    mov rsi, rax
    call arena_dup
    mov [r15 + MATCH.text + STR.ptr], rax
    mov [r15 + MATCH.text + STR.len], rdx
.added:
    add qword [rbx + SEA.matches + BUF.len], MATCH_size
.counted:
    cvtsi2sd xmm0, qword [rbx + SEA.count]
    comisd xmm0, [rbx + SEA.limit]
    jb .release
    mov qword [rbx + SEA.limited], 1
    mov edi, [rbx + SEA.pid]
    mov esi, SIGKILL
    call proc_kill_group
    lea rdi, [rbx + SEA.out_fd]
    call close_pipe
.release:
    lea rdi, [v_one_line_path]
    call buf_free
    lea rdi, [arena_tmp]
    mov rsi, [v_one_line_mark]
    mov rdx, [v_one_line_mark2]
    call arena_release
.out:
    LEAVE

; parse_lines: handle the whole lines read so far.  in rdi = SEA*, esi = 1 at the end
PRIV parse_lines
    ENTER 16
    mov rbx, rdi
    mov r14d, esi
    xor r12d, r12d                  ; consumed
.line:
    mov rax, [rbx + SEA.outb + BUF.len]
    cmp r12, rax
    jae .done
    sub rax, r12
    mov rdi, [rbx + SEA.outb + BUF.ptr]
    add rdi, r12
    mov rsi, rax
    mov edx, 10
    call str_find_byte
    mov r13, rax
    test rax, rax
    jns .whole
    test r14d, r14d
    jz .done
    mov r13, [rbx + SEA.outb + BUF.len]
    sub r13, r12
.whole:
    mov rdi, rbx
    mov rsi, [rbx + SEA.outb + BUF.ptr]
    add rsi, r12
    mov rdx, r13
    call one_line
    lea r12, [r12 + r13 + 1]
    jmp .line
.done:
    mov rax, [rbx + SEA.outb + BUF.len]
    cmp r12, rax
    cmova r12, rax
    lea rdi, [rbx + SEA.outb]
    mov rsi, r12
    call buf_consume
    LEAVE

; settle: once the program has ended and its pipes are closed, give the result.
; in  rdi = SEA*
PRIV settle
    push rbx
    mov rbx, rdi
    cmp qword [rbx + SEA.exited], 0
    je .out
    cmp qword [rbx + SEA.head + OPH.cancel], 0
    jne .cancelled
    cmp qword [rbx + SEA.limited], 0
    jne .finish
    ; a child of the program that kept a pipe open does not hold the result up
    lea rdi, [rbx + SEA.out_fd]
.rest_out:
    cmp qword [rbx + SEA.out_fd], 0
    jl .out_done
    lea rdi, [rbx + SEA.out_fd]
    lea rsi, [rbx + SEA.outb]
    mov rax, [rbx + SEA.outb + BUF.len]
    push rax
    push rax
    call drain
    pop rcx
    pop rcx
    test eax, eax
    jnz .out_done
    cmp rcx, [rbx + SEA.outb + BUF.len]
    jne .rest_out
.out_done:
    cmp qword [rbx + SEA.find], 0
    jne .rest_err
    mov rdi, rbx
    mov esi, 1
    call parse_lines
.rest_err:
    cmp qword [rbx + SEA.err_fd], 0
    jl .finish
    lea rdi, [rbx + SEA.err_fd]
    lea rsi, [rbx + SEA.errb]
    mov rax, [rbx + SEA.errb + BUF.len]
    push rax
    push rax
    call drain
    pop rcx
    pop rcx
    test eax, eax
    jnz .finish
    cmp rcx, [rbx + SEA.errb + BUF.len]
    jne .rest_err
.finish:
    call end_pipes
    mov rdi, rbx
    cmp qword [rbx + SEA.find], 0
    jne .find
    call grep_result
    jmp .give
.find:
    call find_result
    jmp .give
.cancelled:
    call end_pipes
    ERRF "Operation aborted"
.give:
    mov r8, rax
    push r8
    push r8
    lea rdi, [rbx + SEA.outb]
    call buf_free
    lea rdi, [rbx + SEA.errb]
    call buf_free
    lea rdi, [rbx + SEA.matches]
    call buf_free
    lea rdi, [rbx + SEA.seen]
    call buf_free
    pop rsi
    pop rsi
    mov rdi, rbx
    xor edx, edx
    call tool_op_finish
.out:
    pop rbx
    ret

PRIV end_pipes
    sub rsp, 8
    lea rdi, [rbx + SEA.out_fd]
    call close_pipe
    lea rdi, [rbx + SEA.err_fd]
    call close_pipe
    add rsp, 8
    ret

; tool_search_cancel: in rdi = SEA*. The result follows from the loop.
FUNC tool_search_cancel
    push rbx
    mov rbx, rdi
    cmp qword [rbx + SEA.exited], 0
    jne .out
    mov edi, [rbx + SEA.pid]
    mov esi, SIGKILL
    call proc_kill_group
.out:
    pop rbx
    ret

; exit_of: in rdi = wait status    out eax = exit code, or -1 when a signal ended it
PRIV exit_of
    sub rsp, 8
    call proc_exit_code
    add rsp, 8
    test edx, edx
    jz .out
    mov eax, -1
.out:
    ret

; stderr_text: the trimmed stderr of the program.  in rdi = SEA*, rsi = BUF* to append to
PRIV stderr_text
    push rbx
    mov rbx, rsi
    mov rsi, [rdi + SEA.errb + BUF.len]
    mov rdi, [rdi + SEA.errb + BUF.ptr]
    call str_trim
    mov rdi, rbx
    mov rsi, rax
    call utf8_lossy
    pop rbx
    ret

; failed: the program's own words, or what it ended with.
; in  rdi = SEA*, rsi, rdx = program name, rcx = exit code     out rax = -E_MSG
PRIV failed
    ENTER 32
    mov r12, rdi
    mov r13, rsi
    mov r14, rdx
    mov r15, rcx
    lea rdi, [L(0)]
    mov esi, 24
    call mem_zero
    mov rdi, r12
    lea rsi, [L(0)]
    call stderr_text
    cmp qword [L(8)], 0
    jne .give
    lea rdi, [L(0)]
    mov rsi, r13
    mov rdx, r14
    call buf_append
    lea rdi, [L(0)]
    LSTR rsi, rdx, " exited with code "
    call buf_append
    test r15d, r15d
    js .null
    lea rdi, [L(0)]
    mov rsi, r15
    call buf_u64
    jmp .give
.null:
    lea rdi, [L(0)]
    LSTR rsi, rdx, "null"
    call buf_append
.give:
    ERRF "%s", qword [L(0)], qword [L(8)]
    mov rbx, rax
    lea rdi, [L(0)]
    call buf_free
    mov rax, rbx
    LEAVE

; find_result: in rdi = SEA*       out rax = result node or negative
PRIV find_result
    ENTER 128
    %define v_find_result_lines L(0)             ; BUF
    %define v_find_result_notes L(24)            ; BUF
    %define v_find_result_count L(48)
    %define v_find_result_code  L(56)
    %define v_find_result_details L(64)
    mov rbx, rdi
    mov rax, [rbx + OPH.call]
    mov r15, [rax + TOOLCALL.arena]
    lea rdi, [v_find_result_lines]
    mov esi, 56
    call mem_zero
    mov rdi, [rbx + SEA.status]
    call exit_of
    mov [v_find_result_code], rax
    test eax, eax
    jz .ran
    cmp qword [rbx + SEA.outb + BUF.len], 0
    jne .ran
    mov rdi, rbx
    LSTR rsi, rdx, "fd"
    mov rcx, [v_find_result_code]
    call failed
    jmp .free
.ran:
    mov r12, [rbx + SEA.outb + BUF.ptr]
    mov r13, r12
    add r13, [rbx + SEA.outb + BUF.len]
.line:
    cmp r12, r13
    jae .all
    mov rdi, r12
    mov rsi, r13
    sub rsi, r12
    mov edx, 10
    call str_find_byte
    mov rsi, rax
    test rax, rax
    jns .sized
    mov rsi, r13
    sub rsi, r12
.sized:
    lea r14, [r12 + rsi + 1]        ; next line
    mov rdi, r12
    call str_trim
    mov r12, r14
    test rdx, rdx
    jz .line
    ; show it relative to the folder searched
    mov r14, rax
    mov [v_find_result_details], rdx
    mov rdi, rax
    mov rsi, rdx
    mov rdx, [rbx + SEA.dir + STR.ptr]
    mov rcx, [rbx + SEA.dir + STR.len]
    call str_starts
    test eax, eax
    jz .relative
    mov rcx, [rbx + SEA.dir + STR.len]
    mov rax, [rbx + SEA.dir + STR.ptr]
    cmp byte [rax + rcx - 1], '/'
    je .strip
    cmp rcx, [v_find_result_details]
    jae .relative
    cmp byte [r14 + rcx], '/'
    jne .relative
    inc rcx
.strip:
    add r14, rcx
    sub [v_find_result_details], rcx
.relative:
    cmp qword [v_find_result_count], 0
    je .first
    lea rdi, [v_find_result_lines]
    mov esi, 10
    call buf_byte
.first:
    lea rdi, [v_find_result_lines]
    mov rsi, r14
    mov rdx, [v_find_result_details]
    call utf8_lossy
    inc qword [v_find_result_count]
    jmp .line
.all:
    cmp qword [v_find_result_count], 0
    jne .some
    mov rdi, r15
    LSTR rsi, rdx, "No files found matching pattern"
    call tool_text_result
    jmp .free
.some:
    mov rdi, r15
    call json_new_obj
    mov [v_find_result_details], rax
    cvtsi2sd xmm0, qword [v_find_result_count]
    comisd xmm0, [rbx + SEA.limit]
    jb .output
    mov rdi, r15
    mov rsi, [v_find_result_details]
    LSTR rdx, rcx, "resultLimitReached"
    mov r8, [rbx + SEA.limit]
    call put_f64
    lea rdi, [v_find_result_notes]
    mov rsi, [rbx + SEA.limit]
    LSTR rdx, rcx, " results limit reached. Use limit="
    LSTR r8, r9, " for more, or refine pattern"
    call limit_notice
.output:
    mov rdi, r15
    lea rsi, [v_find_result_lines]
    mov rdx, [v_find_result_count]
    mov rcx, [v_find_result_details]
    lea r8, [v_find_result_notes]
    call output
.free:
    mov r12, rax
    lea rdi, [v_find_result_lines]
    call buf_free
    lea rdi, [v_find_result_notes]
    call buf_free
    mov rax, r12
    LEAVE

; tool_add_output: append a line of at most 500 UTF-16 units.
; in  rdi = BUF*, rsi, rdx = text (UTF-8)     out eax = 1 when it was cut
FUNC tool_add_output
    ENTER 16
    mov rbx, rdi
    mov r12, rsi
    lea r13, [rsi + rdx]
    mov r14, rsi                    ; position
    xor r15d, r15d                  ; units
.next:
    cmp r14, r13
    jae .whole
    mov rdi, r14
    mov rsi, r13
    call utf8_decode
    mov ecx, 1
    cmp eax, 0x10000
    jb .unit
    mov ecx, 2
.unit:
    lea rax, [r15 + rcx]
    cmp rax, MAX_LINE_UNITS
    ja .cut
    mov r15, rax
    add r14, rdx
    jmp .next
.whole:
    mov rdi, rbx
    mov rsi, r12
    mov rdx, r13
    sub rdx, r12
    call buf_append
    xor eax, eax
    LEAVE
.cut:
    mov rdi, rbx
    mov rsi, r12
    mov rdx, r14
    sub rdx, r12
    call buf_append
    cmp r15, MAX_LINE_UNITS
    jae .mark
    mov rdi, rbx                    ; half of a surrogate pair
    mov esi, 0xFFFD
    call buf_char
.mark:
    mov rdi, rbx
    LSTR rsi, rdx, "... [truncated]"
    call buf_append
    mov eax, 1
    LEAVE

; load_lines: the lines of a file for context: UTF-16 with a mark is decoded, "\r" is
; dropped.  in rdi = path, rsi = length, rdx = BUF* out (cleared)
; out eax = 1 loaded, 2 too large, 0 unreadable
PRIV load_lines
    ENTER 48
    %define v_load_lines_raw L(0)               ; BUF
    mov r12, rdi
    mov r13, rsi
    mov rbx, rdx
    mov qword [rbx + BUF.len], 0
    lea rdi, [v_load_lines_raw]
    mov esi, 24
    call mem_zero
    mov rdi, r12
    mov rsi, r13
    call tool_cred_path
    test eax, eax
    jnz .unreadable
    mov rdi, r12
    mov rsi, r13
    mov edx, O_RDONLY
    call tool_open_file
    test rax, rax
    js .unreadable
    test edx, edx
    jz .unreadable
    mov r14, rax
    mov edi, eax
    lea rsi, [v_load_lines_raw]
    mov edx, MAX_FILE
    call fd_read_all
    mov r15, rax
    mov edi, r14d
    call sys_close
    cmp r15, -E_TOOBIG
    je .large
    test r15, r15
    js .unreadable
    mov r12, [v_load_lines_raw + BUF.ptr]
    mov r13, [v_load_lines_raw + BUF.len]
    cmp r13, 2
    jb .utf8
    cmp word [r12], 0xFEFF
    je .little
    cmp word [r12], 0xFFFE
    je .big
    cmp r13, 3
    jb .utf8
    cmp word [r12], 0xBBEF
    jne .utf8
    cmp byte [r12 + 2], 0xBF
    jne .utf8
    add r12, 3
    sub r13, 3
.utf8:
    xor r14d, r14d                  ; start of a run without "\r"
.run:
    cmp r14, r13
    jae .loaded
    mov r15, r14
.cr:
    cmp r15, r13
    jae .found
    cmp byte [r12 + r15], 13
    je .found
    inc r15
    jmp .cr
.found:
    mov rdi, rbx
    lea rsi, [r12 + r14]
    mov rdx, r15
    sub rdx, r14
    call utf8_lossy
    lea r14, [r15 + 1]
    jmp .run
.little:
    xor r15d, r15d
    jmp .utf16
.big:
    mov r15d, 1
.utf16:
    mov r14d, 2
.unit:
    lea rax, [r14 + 2]
    cmp rax, r13
    ja .odd
    call .read
    add r14, 2
    mov esi, eax
    and eax, 0xFC00
    cmp eax, 0xD800
    je .high
    cmp eax, 0xDC00
    je .lone
    cmp esi, 13
    je .unit
    jmp .put
.high:
    lea rax, [r14 + 2]
    cmp rax, r13
    ja .lone
    mov [v_load_lines_raw + BUF.cap + 8], rsi
    call .read
    mov rsi, [v_load_lines_raw + BUF.cap + 8]
    mov ecx, eax
    and ecx, 0xFC00
    cmp ecx, 0xDC00
    jne .lone
    add r14, 2
    sub esi, 0xD800
    shl esi, 10
    lea esi, [rsi + rax - 0xDC00 + 0x10000]
    jmp .put
.lone:
    mov esi, 0xFFFD
.put:
    mov rdi, rbx
    call buf_char
    jmp .unit
.odd:
    cmp r14, r13
    jae .loaded
    mov rdi, rbx
    mov esi, 0xFFFD
    call buf_char
.loaded:
    mov r14d, 1
    jmp .free
.large:
    mov r14d, 2
    jmp .free
.unreadable:
    xor r14d, r14d
.free:
    lea rdi, [v_load_lines_raw]
    call buf_free
    mov eax, r14d
    LEAVE
.read:
    movzx eax, word [r12 + r14]
    test r15d, r15d
    jz .read_done
    xchg al, ah
.read_done:
    ret

; grep_result: in rdi = SEA*       out rax = result node or negative
PRIV grep_result
    ENTER 224
    %define v_grep_result_lines   L(0)           ; BUF, joined
    %define v_grep_result_notes   L(24)          ; BUF
    %define v_grep_result_file    L(48)          ; BUF, the lines of the cached file
    %define v_grep_result_one     L(72)          ; BUF, one output line
    %define v_grep_result_count   L(96)          ; output lines
    %define v_grep_result_code    L(104)
    %define v_grep_result_details L(112)
    %define v_grep_result_cached  L(120)         ; path of the cached file (STR*) or 0
    %define v_grep_result_state   L(128)
    %define v_grep_result_total   L(136)         ; lines of the cached file
    %define v_grep_result_i       L(144)         ; f64
    %define v_grep_result_hi      L(152)         ; f64
    %define v_grep_result_n       L(160)         ; f64
    %define v_grep_result_name    L(168)
    %define v_grep_result_nlen    L(176)
    %define v_grep_result_cut     L(184)
    %define v_grep_result_failed  L(192)
    mov rbx, rdi
    mov rax, [rbx + OPH.call]
    mov r15, [rax + TOOLCALL.arena]
    lea rdi, [v_grep_result_lines]
    mov esi, 200
    call mem_zero
    mov rdi, [rbx + SEA.status]
    call exit_of
    mov [v_grep_result_code], rax
    cmp qword [rbx + SEA.limited], 0
    jne .fine
    test eax, eax
    jz .fine
    cmp eax, 1
    je .fine
    mov qword [v_grep_result_failed], 1
    cmp eax, 2
    jne .error
    cmp qword [rbx + SEA.count], 0
    jne .fine
.error:
    mov rdi, rbx
    LSTR rsi, rdx, "ripgrep"
    mov rcx, [v_grep_result_code]
    call failed
    jmp .free
.fine:
    cmp qword [rbx + SEA.count], 0
    jne .format
    mov rdi, r15
    LSTR rsi, rdx, "No matches found"
    call tool_text_result
    jmp .free
.format:
    mov r12, [rbx + SEA.matches + BUF.ptr]
    mov r13, r12
    add r13, [rbx + SEA.matches + BUF.len]
.match:
    cmp r12, r13
    jae .formatted
    cmp qword [v_grep_result_lines + BUF.len], MAX_OUT
    ja .formatted
    ; the name shown
    mov rax, [r12 + MATCH.path + STR.ptr]
    mov rdx, [r12 + MATCH.path + STR.len]
    cmp qword [rbx + SEA.is_dir], 0
    je .base
    mov rdi, rax
    mov rsi, rdx
    mov rdx, [rbx + SEA.dir + STR.ptr]
    mov rcx, [rbx + SEA.dir + STR.len]
    call str_starts
    test eax, eax
    jz .base_again
    mov rcx, [rbx + SEA.dir + STR.len]
    mov rax, [rbx + SEA.dir + STR.ptr]
    cmp byte [rax + rcx - 1], '/'
    je .relative
    mov rax, [r12 + MATCH.path + STR.ptr]
    cmp rcx, [r12 + MATCH.path + STR.len]
    jae .base_again
    cmp byte [rax + rcx], '/'
    jne .base_again
    inc rcx
.relative:
    mov rax, [r12 + MATCH.path + STR.ptr]
    add rax, rcx
    mov rdx, [r12 + MATCH.path + STR.len]
    sub rdx, rcx
    jz .base_again
    jmp .named
.base_again:
    mov rax, [r12 + MATCH.path + STR.ptr]
    mov rdx, [r12 + MATCH.path + STR.len]
.base:
    mov rdi, rax
    mov rsi, rdx
    call path_base
.named:
    mov [v_grep_result_name], rax
    mov [v_grep_result_nlen], rdx
    cvtsi2sd xmm0, qword [r12 + MATCH.line]
    movsd [v_grep_result_n], xmm0
    movsd xmm1, [rbx + SEA.context]
    xorpd xmm2, xmm2
    ucomisd xmm1, xmm2
    jne .from_file
    cmp qword [r12 + MATCH.text + STR.ptr], 0
    je .from_file
    ; the line as ripgrep gave it
    mov rsi, [r12 + MATCH.text + STR.ptr]
    mov rdx, [r12 + MATCH.text + STR.len]
.event_line:
    mov qword [v_grep_result_one + BUF.len], 0
    mov r14, rsi
    mov [v_grep_result_i], rdx
    xor ecx, ecx
.no_cr:
    cmp rcx, [v_grep_result_i]
    jae .event_trim
    cmp byte [r14 + rcx], 13
    je .skip_cr
    lea rdi, [v_grep_result_one]
    movzx esi, byte [r14 + rcx]
    push rcx
    push rcx
    call buf_byte
    pop rcx
    pop rcx
.skip_cr:
    inc rcx
    jmp .no_cr
.event_trim:
    mov rdx, [v_grep_result_one + BUF.len]
    test rdx, rdx
    jz .event_emit
    mov rsi, [v_grep_result_one + BUF.ptr]
    cmp byte [rsi + rdx - 1], 10
    jne .event_emit
    dec rdx
.event_emit:
    mov rsi, [v_grep_result_one + BUF.ptr]
    movsd xmm0, [v_grep_result_n]
    movsd [v_grep_result_i], xmm0
    call .emit
    jmp .next_match
.from_file:
    mov rax, [v_grep_result_cached]
    test rax, rax
    jz .load
    mov rdi, [rax + STR.ptr]
    mov rsi, [rax + STR.len]
    mov rdx, [r12 + MATCH.path + STR.ptr]
    mov rcx, [r12 + MATCH.path + STR.len]
    call str_eq
    test eax, eax
    jnz .loaded
.load:
    lea rax, [r12 + MATCH.path]
    mov [v_grep_result_cached], rax
    mov rdi, [r12 + MATCH.path + STR.ptr]
    mov rsi, [r12 + MATCH.path + STR.len]
    lea rdx, [v_grep_result_file]
    call load_lines
    mov [v_grep_result_state], rax
    cmp eax, 1
    jne .loaded
    mov r14, [v_grep_result_file + BUF.ptr]
    mov ecx, 1
    xor eax, eax
.count_lines:
    cmp rax, [v_grep_result_file + BUF.len]
    jae .counted
    cmp byte [r14 + rax], 10
    jne .count_next
    inc rcx
.count_next:
    inc rax
    jmp .count_lines
.counted:
    mov [v_grep_result_total], rcx
.loaded:
    cmp qword [v_grep_result_state], 1
    je .context
    cmp qword [v_grep_result_state], 2
    jne .unable
    mov rsi, [r12 + MATCH.text + STR.ptr]
    mov rdx, [r12 + MATCH.text + STR.len]
    test rsi, rsi
    jnz .event_line
.unable:
    movsd xmm0, [v_grep_result_n]
    movsd [v_grep_result_i], xmm0
    LSTR rsi, rdx, "(unable to read file)"
    call .emit
    jmp .next_match
.context:
    movsd xmm0, [v_grep_result_n]
    subsd xmm0, [rbx + SEA.context]
    mov rax, __float64__(1.0)
    movq xmm1, rax
    maxsd xmm0, xmm1
    movsd [v_grep_result_i], xmm0
    movsd xmm0, [v_grep_result_n]
    addsd xmm0, [rbx + SEA.context]
    cvtsi2sd xmm1, qword [v_grep_result_total]
    minsd xmm0, xmm1
    movsd [v_grep_result_hi], xmm0
.around:
    movsd xmm0, [v_grep_result_i]
    comisd xmm0, [v_grep_result_hi]
    ja .next_match
    xor r14d, r14d                  ; text
    xor edx, edx
    cvttsd2si rax, xmm0
    cvtsi2sd xmm1, rax
    ucomisd xmm0, xmm1
    jne .have_text
    ; line `rax` of the file
    mov r14, [v_grep_result_file + BUF.ptr]
    xor ecx, ecx
    mov r8, 1
.seek:
    cmp r8, rax
    je .at
    cmp rcx, [v_grep_result_file + BUF.len]
    jae .at
    cmp byte [r14 + rcx], 10
    jne .seek_next
    inc r8
.seek_next:
    inc rcx
    jmp .seek
.at:
    add r14, rcx
    mov rdx, rcx
.until:
    cmp rdx, [v_grep_result_file + BUF.len]
    jae .cut_line
    mov rax, [v_grep_result_file + BUF.ptr]
    cmp byte [rax + rdx], 10
    je .cut_line
    inc rdx
    jmp .until
.cut_line:
    sub rdx, rcx
.have_text:
    mov rsi, r14
    call .emit
    movsd xmm0, [v_grep_result_i]
    mov rax, __float64__(1.0)
    movq xmm1, rax
    addsd xmm0, xmm1
    movsd [v_grep_result_i], xmm0
    jmp .around
.next_match:
    add r12, MATCH_size
    jmp .match
.formatted:
    mov rdi, r15
    call json_new_obj
    mov [v_grep_result_details], rax
    cmp qword [rbx + SEA.limited], 0
    je .not_limited
    mov rdi, r15
    mov rsi, [v_grep_result_details]
    LSTR rdx, rcx, "matchLimitReached"
    mov r8, [rbx + SEA.limit]
    call put_f64
.not_limited:
    cmp qword [v_grep_result_cut], 0
    je .notices
    JSETB r15, [v_grep_result_details], "linesTruncated", 1
.notices:
    cmp qword [v_grep_result_failed], 0
    je .limit_note
    lea rdi, [v_grep_result_notes]
    LSTR rsi, rdx, "Some paths could not be searched: "
    call buf_append
    mov qword [v_grep_result_one + BUF.len], 0
    mov rdi, rbx
    lea rsi, [v_grep_result_one]
    call stderr_text
    mov rdi, [v_grep_result_one + BUF.ptr]
    mov rsi, [v_grep_result_one + BUF.len]
    mov edx, 10
    call str_find_byte
    mov r14, rax
    test rax, rax
    jns .first_line
    mov r14, [v_grep_result_one + BUF.len]
.first_line:
    test r14, r14
    jz .unknown
    mov rsi, [v_grep_result_one + BUF.ptr]
    cmp byte [rsi + r14 - 1], 13
    jne .append_line
    dec r14
.append_line:
    lea rdi, [v_grep_result_notes]
    mov rdx, r14
    call buf_append
    jmp .limit_note
.unknown:
    lea rdi, [v_grep_result_notes]
    LSTR rsi, rdx, "unknown error"
    call buf_append
.limit_note:
    cmp qword [rbx + SEA.limited], 0
    je .output
    lea rdi, [v_grep_result_notes]
    mov rsi, [rbx + SEA.limit]
    LSTR rdx, rcx, " matches limit reached. Use limit="
    LSTR r8, r9, " for more, or refine pattern"
    call limit_notice
.output:
    mov rdi, r15
    lea rsi, [v_grep_result_lines]
    mov rdx, [v_grep_result_count]
    mov rcx, [v_grep_result_details]
    lea r8, [v_grep_result_notes]
    call output
.free:
    mov r12, rax
    lea rdi, [v_grep_result_lines]
    call buf_free
    lea rdi, [v_grep_result_notes]
    call buf_free
    lea rdi, [v_grep_result_file]
    call buf_free
    lea rdi, [v_grep_result_one]
    call buf_free
    mov rax, r12
    LEAVE

; .emit: one output line for line .i; in rsi, rdx = its text
.emit:
    push r14
    push rsi
    push rdx
    cmp qword [v_grep_result_count], 0
    je .emit_first
    lea rdi, [v_grep_result_lines]
    mov esi, 10
    call buf_byte
.emit_first:
    movsd xmm0, [v_grep_result_i]
    xor eax, eax
    ucomisd xmm0, [v_grep_result_n]
    sete al
    mov r14d, ':'
    mov ecx, '-'
    test eax, eax
    cmovz r14d, ecx
    lea rdi, [v_grep_result_lines]
    mov rsi, [v_grep_result_name]
    mov rdx, [v_grep_result_nlen]
    call .append_name
    lea rdi, [v_grep_result_lines]
    mov esi, r14d
    call buf_byte
    lea rdi, [v_grep_result_lines]
    movsd xmm0, [v_grep_result_i]
    call buf_f64
    lea rdi, [v_grep_result_lines]
    mov esi, r14d
    call buf_byte
    lea rdi, [v_grep_result_lines]
    mov esi, ' '
    call buf_byte
    mov rdx, [rsp]
    mov rsi, [rsp + 8]
    lea rdi, [v_grep_result_lines]
    call tool_add_output
    or [v_grep_result_cut], rax
    inc qword [v_grep_result_count]
    pop rdx
    pop rsi
    pop r14
    ret
.append_name:
    sub rsp, 8
    call utf8_lossy
    add rsp, 8
    ret
