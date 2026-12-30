; Small helpers of the session module: JSON tests, path text, the directory lock that Pi
; and the Rust version use around configuration files.
%include "inc/typo.inc"
%include "src/session.inc"

section .text

; sutil_truthy: is a node true the way JavaScript sees it?  in rdi = node or 0  out eax
FUNC sutil_truthy
    test rdi, rdi
    jz .no
    movzx eax, byte [rdi + JN.type]
    cmp eax, JT_NULL
    je .no
    cmp eax, JT_BOOL
    je .bool
    cmp eax, JT_STR
    je .str
    cmp eax, JT_NUM
    je .num
.yes:
    mov eax, 1
    ret
.bool:
    movzx eax, byte [rdi + JN.flag]
    ret
.str:
    cmp qword [rdi + JN.len], 0
    jne .yes
.no:
    xor eax, eax
    ret
.num:
    sub rsp, 8
    call json_f64
    add rsp, 8
    xorpd xmm1, xmm1
    ucomisd xmm0, xmm1
    je .no
    jmp .yes

; sutil_dump: a node as compact JSON text.
; in  rdi = ARENA*, rsi = node or 0     out rax, rdx = text
FUNC sutil_dump
    ENTER BUF_size + 8
    mov rbx, rdi
    mov r12, rsi
    xor eax, eax
    mov [L(BUF.ptr)], rax
    mov [L(BUF.len)], rax
    mov [L(BUF.cap)], rax
    lea rdi, [L(0)]
    mov rsi, r12
    call json_write
    mov rdi, rbx
    lea rsi, [L(0)]
    call buf_dup
    mov r13, rax
    mov r14, rdx
    lea rdi, [L(0)]
    call buf_free
    mov rax, r13
    mov rdx, r14
    LEAVE

; sutil_is: is the member `key` of an object a string equal to a text?
; in  rdi = object or 0, rsi, rdx = key, rcx, r8 = text     out eax = 1 / 0
FUNC sutil_is
    push rcx
    push r8
    sub rsp, 8
    call json_get
    add rsp, 8
    pop rdx
    pop rsi
    mov rdi, rax
    jmp json_is

; sutil_type_is: is object["type"] this text?  in rdi = object or 0, rsi, rdx = text
FUNC sutil_type_is
    mov rcx, rsi
    mov r8, rdx
    LSTR rsi, rdx, "type"
    jmp sutil_is

; sutil_get_str: text of a member, empty (not 0) when it is missing or not text.
; in  rdi = object or 0, rsi, rdx = key     out rax, rdx
FUNC sutil_get_str
    sub rsp, 8
    call json_get_str
    add rsp, 8
    test rax, rax
    jnz .out
    LSTR rax, rdx, ""
.out:
    ret

; sutil_join: path_join into the permanent arena.
; in  rdi, rsi = base, rdx, rcx = name      out rax, rdx = path
FUNC sutil_join
    mov r8, rcx
    mov rcx, rdx
    mov rdx, rsi
    mov rsi, rdi
    lea rdi, [arena_perm]
    jmp path_join

; sutil_abs: a path made absolute against a folder, "." and ".." removed by text.
; in  rdi = ARENA*, rsi, rdx = folder, rcx, r8 = path       out rax, rdx
FUNC sutil_abs
    jmp path_resolve

; sutil_concat: two texts joined, NUL-terminated.
; in  rdi = ARENA*, rsi, rdx = first, rcx, r8 = second      out rax, rdx
FUNC sutil_concat
    ENTER
    mov rbx, rsi
    mov r12, rdx
    mov r13, rcx
    mov r14, r8
    lea rsi, [r12 + r14 + 1]
    call arena_alloc
    mov r15, rax
    mov rdi, rax
    mov rsi, rbx
    mov rdx, r12
    call mem_copy
    lea rdi, [r15 + r12]
    mov rsi, r13
    mov rdx, r14
    call mem_copy
    lea rdx, [r12 + r14]
    mov byte [r15 + rdx], 0
    mov rax, r15
    LEAVE

; sutil_replace_byte: in  rdi, rsi = writable text, dl = old, cl = new
FUNC sutil_replace_byte
    test rsi, rsi
    jz .out
.next:
    cmp [rdi], dl
    jne .keep
    mov [rdi], cl
.keep:
    inc rdi
    dec rsi
    jnz .next
.out:
    ret

; sutil_hex8: four random bytes as eight hex digits.  in rdi = 8-byte output  out rax = 0 / err
FUNC sutil_hex8
    push rbx
    sub rsp, 16
    mov rbx, rdi
    mov rdi, rsp
    mov esi, 4
    call sys_random
    JERR .out
    xor ecx, ecx
    lea r8, [hex_digits]
.byte:
    movzx eax, byte [rsp + rcx]
    mov edx, eax
    shr eax, 4
    and edx, 15
    mov al, [r8 + rax]
    mov dl, [r8 + rdx]
    mov [rbx + rcx * 2], al
    mov [rbx + rcx * 2 + 1], dl
    inc ecx
    cmp ecx, 4
    jb .byte
    xor eax, eax
.out:
    add rsp, 16
    pop rbx
    ret

; sutil_json_file: read and parse a JSON file that must be a regular file under 64 MiB.
; in  rdi = ARENA*, rsi, rdx = path     out rax = node; negative as file_read / json_parse
FUNC sutil_json_file
    ENTER
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    mov rcx, 64 << 20
    call file_read
    JERR .out
    mov rsi, rax
    cmp rdx, 3
    jb .parse
    cmp word [rax], 0xbbef
    jne .parse
    cmp byte [rax + 2], 0xbf
    jne .parse
    add rsi, 3
    sub rdx, 3
.parse:
    mov rdi, rbx
    call json_parse
.out:
    LEAVE

; sutil_lock: take the lock that proper-lockfile takes: an empty folder `<file>.lock`.
; in  rdi, rsi = file path, rdx = milliseconds to wait, rcx = age after which a lock is stale
; out rax = NUL-terminated lock path, rdx = length (give it to sutil_unlock); negative error
FUNC sutil_lock
    ENTER STAT_size + 16
    mov [L(STAT_size)], rdx
    mov [L(STAT_size + 8)], rcx
    mov rbx, rsi
    mov rsi, rdi
    mov rdx, rbx
    lea rdi, [arena_perm]
    LSTR rcx, r8, ".lock"
    call sutil_concat
    mov r12, rax
    mov r13, rdx
    call time_mono_ms
    mov r14, rax
.try:
    mov rdi, r12
    mov rsi, r13
    mov edx, 0o777
    call dir_make
    test rax, rax
    jns .got
    cmp rax, -EEXIST
    jne .out
    mov rdi, r12
    mov rsi, r13
    lea rdx, [L(0)]
    call file_stat
    cmp rax, -ENOENT
    je .try
    call time_now_ms
    imul rcx, [L(STAT_size) - STAT_size + STAT.mtime], 1000
    sub rax, rcx
    cmp rax, [L(STAT_size + 8)]
    jle .wait
    mov rdi, r12
    mov rsi, r13
    call dir_remove
    test rax, rax
    jns .try
.wait:
    call time_mono_ms
    sub rax, r14
    cmp rax, [L(STAT_size)]
    jae .timeout
    mov edi, 20
    call time_sleep_ms
    jmp .try
.timeout:
    sub r13, 5
    ERRF "Timed out waiting for the %s lock", r12, r13
    jmp .out
.got:
    mov rax, r12
    mov rdx, r13
.out:
    LEAVE

; sutil_unlock: in  rdi, rsi = lock path from sutil_lock
FUNC sutil_unlock
    jmp dir_remove
