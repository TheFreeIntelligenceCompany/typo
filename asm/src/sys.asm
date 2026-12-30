; Checked system calls: files, folders, locks, time, environment, exit.
;
; Paths are pointer + length. They may be up to 4095 bytes and must not contain a NUL
; (-ENAMETOOLONG, -EINVAL). Every file descriptor is opened close-on-exec.
; Results are >= 0, or a negative errno.
%include "inc/typo.inc"

PATH_MAX  equ 4096
O_RDONLY  equ 0
O_WRONLY  equ 1
O_RDWR    equ 2
O_CREAT   equ 0o100
O_EXCL    equ 0o200
O_TRUNC   equ 0o1000
O_APPEND  equ 0o2000
O_DIRECTORY equ 0o200000
O_NOFOLLOW equ 0o400000
O_CLOEXEC equ 0o2000000
O_PATH    equ 0o10000000
AT_FDCWD  equ -100

section .bss
alignb 16
g_argc:     resq 1                  ; as given by the kernel
g_argv:     resq 1
g_envp:     resq 1
EXIT_MAX    equ 16
exit_count: resq 1
exit_hooks: resq EXIT_MAX

section .text

; zpath: NUL-terminated copy of a path.
; in  rdi = 4096-byte output, rsi, rdx = path       out rax = 0 / -errno
PRIV zpath
    cmp rdx, PATH_MAX
    jae .long
    push rdi
    push rsi
    push rdx
    mov rdi, rsi
    mov rsi, rdx
    xor edx, edx
    call str_find_byte
    pop rdx
    pop rsi
    pop rdi
    test rax, rax
    jns .nul
    mov byte [rdi + rdx], 0
    sub rsp, 8
    call mem_copy
    add rsp, 8
    xor eax, eax
    ret
.long:
    mov rax, -ENAMETOOLONG
    ret
.nul:
    mov rax, -EINVAL
    ret

; ---------------------------------------------------------------------------
; Reading and writing
; ---------------------------------------------------------------------------

; sys_read: one read, repeated on EINTR.
; in  edi = fd, rsi = buffer, rdx = size        out rax = bytes, 0 at the end, -errno
FUNC sys_read
    SYSCALL SYS_read
    cmp rax, -EINTR
    je sys_read
    ret

; sys_write: one write, repeated on EINTR.
; in  edi = fd, rsi = pointer, rdx = length     out rax = bytes written, or -errno
FUNC sys_write
    SYSCALL SYS_write
    cmp rax, -EINTR
    je sys_write
    ret

; sys_write_all: write everything, waiting when a non-blocking fd is full.
; in  edi = fd, rsi = pointer, rdx = length     out rax = 0 / -errno
FUNC sys_write_all
    push rbx
    push r12
    push r13
    sub rsp, 16
    mov ebx, edi
    mov r12, rsi
    mov r13, rdx
.loop:
    test r13, r13
    jz .done
    mov edi, ebx
    mov rsi, r12
    mov rdx, r13
    SYSCALL SYS_write
    test rax, rax
    js .error
    add r12, rax
    sub r13, rax
    jmp .loop
.error:
    cmp rax, -EINTR
    je .loop
    cmp rax, -EAGAIN
    jne .out
    mov edi, ebx
    mov esi, 4                      ; POLLOUT
    mov rdx, -1
    call sys_poll1
    test rax, rax
    jns .loop
    jmp .out
.done:
    xor eax, eax
.out:
    add rsp, 16
    pop r13
    pop r12
    pop rbx
    ret

; sys_poll1: wait for one fd.
; in  edi = fd, esi = poll events (1 POLLIN, 4 POLLOUT), rdx = milliseconds, -1 forever
; out rax = revents, 0 on timeout, -errno
FUNC sys_poll1
    sub rsp, 24
    mov [rsp], edi
    movzx esi, si
    mov [rsp + 4], esi              ; events, revents = 0
    mov [rsp + 8], rdx
.again:
    mov rdi, rsp
    mov esi, 1
    mov rdx, [rsp + 8]
    SYSCALL SYS_poll
    cmp rax, -EINTR
    je .again
    test rax, rax
    jle .out
    movzx eax, word [rsp + 6]
.out:
    add rsp, 24
    ret

; out_write: write to stdout. A reader that went away ends the program quietly with
; code 0, as `typo ... | head -1` does in the Rust version.
; in  rdi, rsi = text       out rax = 0 / -errno
FUNC out_write
    mov rdx, rsi
    mov rsi, rdi
    mov edi, 1
    sub rsp, 8
    call sys_write_all
    add rsp, 8
    cmp rax, -EPIPE
    jne .out
    xor edi, edi
    jmp sys_exit
.out:
    ret

; out_line: write text and a newline to stdout in one write.  in rdi, rsi = text
FUNC out_line
    push rbx
    sub rsp, BUF_size + 8
    mov rdx, rsi
    mov rsi, rdi
    xor eax, eax
    mov [rsp + BUF.ptr], rax
    mov [rsp + BUF.len], rax
    mov [rsp + BUF.cap], rax
    mov rdi, rsp
    call buf_append
    mov rdi, rsp
    mov esi, 10
    call buf_byte
    mov rdi, [rsp + BUF.ptr]
    mov rsi, [rsp + BUF.len]
    call out_write
    mov rbx, rax
    mov rdi, rsp
    call buf_free
    mov rax, rbx
    add rsp, BUF_size + 8
    pop rbx
    ret

; fd_read_all: append everything up to the end of a file, pipe or terminal.
; in  edi = fd, rsi = BUF*, rdx = most bytes to accept (0 = no limit)
; out rax = bytes added, -E_TOOBIG or -errno
FUNC fd_read_all
    ENTER 16
    mov ebx, edi
    mov r12, rsi
    mov r13, rdx
    xor r14d, r14d
.loop:
    mov rdi, r12
    mov esi, 16384
    mov rcx, [r12 + BUF.cap]
    sub rcx, [r12 + BUF.len]
    cmp rcx, 4096
    jae .room                       ; a file read whole fits without growing again
    call buf_reserve
.room:
    mov rsi, [r12 + BUF.ptr]
    mov rdx, [r12 + BUF.cap]
    sub rdx, [r12 + BUF.len]
    add rsi, [r12 + BUF.len]
    mov edi, ebx
    call sys_read
    test rax, rax
    js .again
    jz .end
    add [r12 + BUF.len], rax
    add r14, rax
    test r13, r13
    jz .loop
    cmp r14, r13
    jbe .loop
    mov rax, -E_TOOBIG
    LEAVE
.again:
    cmp rax, -EAGAIN
    jne .out
    mov edi, ebx
    mov esi, 1
    mov rdx, -1
    call sys_poll1
    test rax, rax
    jns .loop
.out:
    LEAVE
.end:
    mov rax, r14
    LEAVE

; ---------------------------------------------------------------------------
; Files
; ---------------------------------------------------------------------------

; sys_open: open a file, close-on-exec.
; in  rdi, rsi = path, edx = flags (O_* numbers), ecx = mode for new files
; out rax = fd / -errno
FUNC sys_open
    ENTER PATH_MAX
    mov ebx, edx
    mov r12d, ecx
    mov rdx, rsi
    mov rsi, rdi
    lea rdi, [L(0)]
    call zpath
    JERR .out
.again:
    mov edi, AT_FDCWD
    lea rsi, [L(0)]
    mov edx, ebx
    or edx, O_CLOEXEC
    mov r10d, r12d
    SYSCALL SYS_openat
    cmp rax, -EINTR
    je .again
.out:
    LEAVE

; sys_close: close a file descriptor.  in edi = fd  out rax = 0 / -errno
FUNC sys_close
    SYSCALL SYS_close               ; not repeated on EINTR: Linux has closed it by then
    ret

; file_open_read: open for reading.  in rdi, rsi = path  out rax = fd / -errno
FUNC file_open_read
    xor edx, edx
    xor ecx, ecx
    jmp sys_open

; file_read: read a whole file into an arena, with a NUL after it.
; in  rdi = ARENA*, rsi, rdx = path, rcx = most bytes to accept (0 = no limit)
; out rax = pointer, rdx = length; or rax = -errno, -E_TOOBIG, -EISDIR
FUNC file_read
    ENTER BUF_size + STAT_size + 16
    mov [L(BUF_size + STAT_size)], rdi
    mov r12, rcx
    mov rdi, rsi
    mov rsi, rdx
    call file_open_read
    JERR .out
    mov ebx, eax
    xor eax, eax
    mov [L(BUF.ptr)], rax
    mov [L(BUF.len)], rax
    mov [L(BUF.cap)], rax
    mov edi, ebx
    lea rsi, [L(BUF_size)]
    SYSCALL SYS_fstat
    mov r13, rax
    JERR .close
    mov eax, [L(BUF_size + STAT.mode)]
    and eax, S_IFMT
    mov r13, -EISDIR
    cmp eax, S_IFDIR
    je .close
    cmp eax, S_IFREG
    jne .stream
    ; read a regular file straight into the arena when its size is known
    mov r14, [L(BUF_size + STAT.size)]
    test r14, r14
    jz .stream                      ; /proc files report 0
    mov r13, -E_TOOBIG
    test r12, r12
    jz .fits
    cmp r14, r12
    ja .close
.fits:
    mov rdi, [L(BUF_size + STAT_size)]
    lea rsi, [r14 + 1]
    call arena_alloc
    mov r15, rax
    xor r13d, r13d
.fill:
    mov rdx, r14
    sub rdx, r13
    jz .direct
    mov edi, ebx
    lea rsi, [r15 + r13]
    call sys_read
    test rax, rax
    js .direct_error
    jz .direct
    add r13, rax
    jmp .fill
.direct:                            ; what the file held when we looked at it
    mov edi, ebx
    call sys_close
    mov byte [r15 + r13], 0
    mov rax, r15
    mov rdx, r13
    LEAVE
.direct_error:
    mov r13, rax
    jmp .close
.stream:
    mov edi, ebx
    lea rsi, [L(0)]
    mov rdx, r12
    call fd_read_all
    mov r13, rax
    test rax, rax
    js .free
    mov rdi, [L(BUF_size + STAT_size)]
    lea rsi, [L(0)]
    call buf_dup
    mov r13, rax
    mov r14, rdx
.free:
    lea rdi, [L(0)]
    call buf_free
.close:
    mov edi, ebx
    call sys_close
    mov rax, r13
    mov rdx, r14
.out:
    LEAVE

; file_stat / file_lstat: look at a file; lstat does not follow a symbolic link.
; in  rdi, rsi = path, rdx = STAT*      out rax = 0 / -errno
FUNC file_lstat
    mov ecx, 0x100                  ; AT_SYMLINK_NOFOLLOW
    jmp stat_at
FUNC file_stat
    xor ecx, ecx
PRIV stat_at
    ENTER PATH_MAX
    mov rbx, rdx
    mov r12d, ecx
    mov rdx, rsi
    mov rsi, rdi
    lea rdi, [L(0)]
    call zpath
    JERR .out
    mov edi, AT_FDCWD
    lea rsi, [L(0)]
    mov rdx, rbx
    mov r10d, r12d
    SYSCALL SYS_newfstatat
.out:
    LEAVE

; file_kind: what a path leads to, following links.
; in  rdi, rsi = path       out eax = S_IFREG, S_IFDIR, ...; 0 when it cannot be looked at
FUNC file_kind
    push rbx
    sub rsp, STAT_size
    mov rdx, rsp
    call file_stat
    mov ecx, [rsp + STAT.mode]
    and ecx, S_IFMT
    test rax, rax
    mov eax, 0
    cmovz eax, ecx
    add rsp, STAT_size
    pop rbx
    ret

; file_exists: in rdi, rsi = path  out eax = 1 when it leads to something, else 0
FUNC file_exists
    sub rsp, 8
    call file_kind
    add rsp, 8
    test eax, eax
    setnz al
    movzx eax, al
    ret

; path_canonical: real path with every symbolic link followed. The file must exist.
; in  rdi = ARENA*, rsi, rdx = path     out rax, rdx = absolute path; rax = -errno
FUNC path_canonical
    ENTER PATH_MAX + 64
    mov rbx, rdi
    mov rdi, rsi
    mov rsi, rdx
    mov edx, O_PATH
    xor ecx, ecx
    call sys_open
    JERR .out
    mov r12d, eax
    lea rdi, [L(PATH_MAX + 32)]
    mov esi, eax
    call u64_text
    lea r13, [L(PATH_MAX)]          ; "/proc/self/fd/" + number + NUL
    mov r14, '/proc/se'
    mov [r13], r14
    mov r14, 'lf/fd/'
    mov [r13 + 8], r14
    mov byte [r13 + 14 + rdx], 0
    lea rdi, [r13 + 14]
    mov rsi, rax
    call mem_copy
    mov rdi, r13
    lea rsi, [L(0)]
    mov edx, PATH_MAX
    SYSCALL SYS_readlink
    mov r14, rax
    mov edi, r12d
    call sys_close
    mov rax, r14
    JERR .out
    cmp rax, PATH_MAX
    jae .long
    mov rdi, rbx
    lea rsi, [L(0)]
    mov rdx, rax
    call arena_dup
.out:
    LEAVE
.long:
    mov rax, -ENAMETOOLONG
    LEAVE

; file_readlink: target of a symbolic link.
; in  rdi = ARENA*, rsi, rdx = path     out rax, rdx = target; rax = -errno
FUNC file_readlink
    ENTER PATH_MAX * 2
    mov rbx, rdi
    lea rdi, [L(0)]
    call zpath
    JERR .out
    lea rdi, [L(0)]
    lea rsi, [L(PATH_MAX)]
    mov edx, PATH_MAX
    SYSCALL SYS_readlink
    JERR .out
    mov rdi, rbx
    lea rsi, [L(PATH_MAX)]
    mov rdx, rax
    call arena_dup
.out:
    LEAVE

; file_write_atomic: replace a file so that no reader sees half of it. The text goes to a
; temporary file beside it, is synced and renamed over it. A symbolic link stays a link
; and its target is written; a link to a missing file is an error.
; in  rdi, rsi = path, rdx, rcx = contents, r8 = mode (0 means 0600)
; out rax = 0, -errno or -E_MSG
FUNC file_write_atomic
    ENTER 64 + STAT_size
    %define .path  L(0)
    %define .plen  L(8)
    %define .data  L(16)
    %define .dlen  L(24)
    %define .mode  L(32)
    %define .mark  L(40)
    %define .mark2 L(48)
    mov [.path], rdi
    mov [.plen], rsi
    mov [.data], rdx
    mov [.dlen], rcx
    mov eax, 0o600
    test r8, r8
    cmovz r8, rax
    mov [.mode], r8
    lea rdi, [arena_tmp]
    call arena_mark
    mov [.mark], rax
    mov [.mark2], rdx
    lea rdi, [arena_tmp]
    mov rsi, [.path]
    mov rdx, [.plen]
    call path_canonical
    test rax, rax
    jns .target
    cmp rax, -ENOENT
    jne .out
    mov rdi, [.path]
    mov rsi, [.plen]
    lea rdx, [L(64)]
    call file_lstat
    test rax, rax
    js .new                         ; nothing there yet
    mov rcx, [.path]
    mov rdx, [.plen]
    ERRF "%s is a link to a missing file; create the file or remove the link", rcx, rdx
    jmp .out
.target:
    mov [.path], rax
    mov [.plen], rdx
.new:
    ; temporary name: path + ".tmp." + pid
    SYSCALL SYS_getpid
    mov r12, rax
    lea rdi, [arena_tmp]
    mov rsi, [.plen]
    add rsi, 32
    call arena_alloc
    mov rbx, rax
    mov rdi, rax
    mov rsi, [.path]
    mov rdx, [.plen]
    call mem_copy
    mov r13, [.plen]
    mov dword [rbx + r13], '.tmp'
    mov byte [rbx + r13 + 4], '.'
    add r13, 5
    sub rsp, 32
    mov rdi, rsp
    mov rsi, r12
    call u64_text
    lea rdi, [rbx + r13]
    add r13, rdx
    mov rsi, rax
    call mem_copy
    add rsp, 32
    mov rdi, rbx
    mov rsi, r13
    mov edx, O_WRONLY | O_CREAT | O_TRUNC | O_NOFOLLOW
    mov ecx, [.mode]
    call sys_open
    JERR .out
    mov r12d, eax
    mov edi, eax
    mov rsi, [.mode]                ; a leftover file may have another mode
    SYSCALL SYS_fchmod
    JERR .fail
    mov edi, r12d
    mov rsi, [.data]
    mov rdx, [.dlen]
    call sys_write_all
    JERR .fail
    mov edi, r12d
    SYSCALL SYS_fsync
    JERR .fail
    mov edi, r12d
    call sys_close
    mov r12d, -1
    JERR .fail
    mov rdi, rbx
    mov rsi, r13
    mov rdx, [.path]
    mov rcx, [.plen]
    call file_rename
    test rax, rax
    jns .out
.fail:
    mov r14, rax
    cmp r12d, 0
    jl .remove
    mov edi, r12d
    call sys_close
.remove:
    mov rdi, rbx
    mov rsi, r13
    call file_unlink
    mov rax, r14
.out:
    mov rbx, rax
    lea rdi, [arena_tmp]
    mov rsi, [.mark]
    mov rdx, [.mark2]
    call arena_release
    mov rax, rbx
    LEAVE

; file_create: make a file that must not exist yet. It appears complete or not at all.
; in  rdi, rsi = path, rdx, rcx = contents, r8 = mode (0 means 0600)
; out rax = 0, -EEXIST or -errno
FUNC file_create
    ENTER 64
    mov [L(0)], rdi
    mov [L(8)], rsi
    mov r12, rdx
    mov r13, rcx
    mov eax, 0o600
    test r8, r8
    cmovz r8, rax
    mov r14, r8
    lea rdi, [arena_tmp]
    call arena_mark
    mov [L(16)], rax
    mov [L(24)], rdx
    lea rdi, [L(32)]
    mov esi, 8
    call sys_random
    JERR .out
    ; path + "." + 16 hex digits
    lea rdi, [arena_tmp]
    mov rsi, [L(8)]
    add rsi, 24
    call arena_alloc
    mov rbx, rax
    mov rdi, rax
    mov rsi, [L(0)]
    mov rdx, [L(8)]
    call mem_copy
    mov r15, [L(8)]
    mov byte [rbx + r15], '.'
    inc r15
    lea rdi, [L(40)]
    mov rsi, [L(32)]
    call u64_hex
    lea rdi, [rbx + r15]
    add r15, rdx
    mov rsi, rax
    call mem_copy
    mov rdi, rbx
    mov rsi, r15
    mov edx, O_WRONLY | O_CREAT | O_EXCL | O_NOFOLLOW
    mov ecx, r14d
    call sys_open
    JERR .out
    mov r14, rax
    mov edi, eax
    mov rsi, r12
    mov rdx, r13
    call sys_write_all
    mov r12, rax
    mov edi, r14d
    call sys_close
    test r12, r12
    js .remove
    mov rdi, rbx
    mov rsi, r15
    mov rdx, [L(0)]
    mov rcx, [L(8)]
    call file_link                  ; unlike rename, refuses to replace a file
    mov r12, rax
.remove:
    mov rdi, rbx
    mov rsi, r15
    call file_unlink
    mov rax, r12
.out:
    mov rbx, rax
    lea rdi, [arena_tmp]
    mov rsi, [L(16)]
    mov rdx, [L(24)]
    call arena_release
    mov rax, rbx
    LEAVE

; file_append: add bytes at the end of a file with one write where the kernel allows it,
; creating the file when needed.
; in  rdi, rsi = path, rdx, rcx = contents, r8 = mode for a new file
; out rax = 0 / -errno
FUNC file_append
    push rbx
    push r12
    push r13
    mov r12, rdx
    mov r13, rcx
    mov edx, O_WRONLY | O_CREAT | O_APPEND
    mov ecx, r8d
    call sys_open
    JERR .out
    mov ebx, eax
    mov edi, eax
    mov rsi, r12
    mov rdx, r13
    call sys_write_all
    mov r12, rax
    mov edi, ebx
    call sys_close
    test r12, r12
    cmovnz rax, r12
.out:
    pop r13
    pop r12
    pop rbx
    ret

; file_temp: make a private (0600) file with an unpredictable name in $TMPDIR or /tmp.
; in  rdi = ARENA* for the name, rsi, rdx = name prefix, rcx, r8 = contents
; out rax = open read-write fd (at offset 0), rdx = NUL-terminated path; rax = -errno
FUNC file_temp
    ENTER 96
    mov [L(0)], rdi
    mov [L(8)], rsi
    mov [L(16)], rdx
    mov [L(24)], rcx
    mov [L(32)], r8
    LSTR rdi, rsi, "TMPDIR"
    call env_get
    test rdx, rdx
    jnz .dir
    LSTR rax, rdx, "/tmp"
.dir:
    mov r12, rax
    mov r13, rdx
    lea rdi, [L(40)]                ; 16 random bytes
    mov esi, 16
    call sys_random
    JERR .out
    mov rdi, [L(0)]
    mov rsi, r13
    add rsi, [L(16)]
    add rsi, 64
    call arena_alloc
    mov rbx, rax                    ; the name, written through a fixed-size BUF
    mov [L(56)], rax
    mov qword [L(64)], 0
    mov rcx, r13
    add rcx, [L(16)]
    add rcx, 64
    mov [L(72)], rcx
    lea r14, [L(56)]
    mov rcx, [L(8)]
    mov rdx, [L(16)]
    BFMT r14, "%s/%s-", r12, r13, rcx, rdx
    mov rdi, r14
    lea rsi, [L(40)]
    mov edx, 16
    call hex_encode
    mov rdi, r14
    call buf_z
    mov rdi, rbx
    mov rsi, [L(64)]
    mov edx, O_RDWR | O_CREAT | O_EXCL | O_NOFOLLOW
    mov ecx, 0o600
    call sys_open
    JERR .out
    mov r12d, eax
    mov edi, eax
    mov rsi, [L(24)]
    mov rdx, [L(32)]
    call sys_write_all
    JERR .fail
    mov edi, r12d
    xor esi, esi
    xor edx, edx
    SYSCALL SYS_lseek
    JERR .fail
    mov eax, r12d
    mov rdx, rbx
.out:
    LEAVE
.fail:
    mov r13, rax
    mov edi, r12d
    call sys_close
    mov rdi, rbx
    mov rsi, [L(64)]
    call file_unlink
    mov rax, r13
    LEAVE

; path_call1: a system call that takes one path and one number.
; in  rdi, rsi = path, edx = number, ecx = syscall      out rax = 0 / -errno
PRIV path_call1
    ENTER PATH_MAX
    mov ebx, edx
    mov r12d, ecx
    mov rdx, rsi
    mov rsi, rdi
    lea rdi, [L(0)]
    call zpath
    JERR .out
    lea rdi, [L(0)]
    mov esi, ebx
    mov eax, r12d
    syscall
.out:
    LEAVE

; file_unlink: remove a file or link.  in rdi, rsi = path  out rax = 0 / -errno
FUNC file_unlink
    mov ecx, SYS_unlink
    jmp path_call1

; dir_remove: remove an empty folder.  in rdi, rsi = path  out rax = 0 / -errno
FUNC dir_remove
    mov ecx, SYS_rmdir
    jmp path_call1

; file_chmod: in rdi, rsi = path, edx = mode  out rax = 0 / -errno
FUNC file_chmod
    mov ecx, SYS_chmod
    jmp path_call1

; dir_make: make one folder.  in rdi, rsi = path, edx = mode  out rax = 0 / -errno
FUNC dir_make
    mov ecx, SYS_mkdir
    jmp path_call1

; file_access: may the real user do this?
; in  rdi, rsi = path, edx = 4 read | 2 write | 1 execute, 0 exists  out rax = 0 / -errno
FUNC file_access
    mov ecx, SYS_access
    jmp path_call1

; sys_chdir: change the working folder.  in rdi, rsi = path  out rax = 0 / -errno
FUNC sys_chdir
    mov ecx, SYS_chdir
    jmp path_call1

; path_call2: a system call that takes two paths.
; in  rdi, rsi = first, rdx, rcx = second, r8d = syscall        out rax = 0 / -errno
PRIV path_call2
    ENTER PATH_MAX * 2
    mov rbx, rdx
    mov r12, rcx
    mov r13d, r8d
    mov rdx, rsi
    mov rsi, rdi
    lea rdi, [L(0)]
    call zpath
    JERR .out
    lea rdi, [L(PATH_MAX)]
    mov rsi, rbx
    mov rdx, r12
    call zpath
    JERR .out
    lea rdi, [L(0)]
    lea rsi, [L(PATH_MAX)]
    mov eax, r13d
    syscall
.out:
    LEAVE

; file_rename: in rdi, rsi = from, rdx, rcx = to  out rax = 0 / -errno
FUNC file_rename
    mov r8d, SYS_rename
    jmp path_call2

; file_symlink: in rdi, rsi = target, rdx, rcx = new link  out rax = 0 / -errno
FUNC file_symlink
    mov r8d, SYS_symlink
    jmp path_call2

; file_link: hard link; fails when the new name exists.
; in  rdi, rsi = existing, rdx, rcx = new       out rax = 0 / -errno
FUNC file_link
    mov r8d, SYS_link
    jmp path_call2

; dir_make_all: make a folder and its missing parents.
; in  rdi, rsi = path, edx = mode               out rax = 0 / -errno
FUNC dir_make_all
    ENTER
    mov r12, rdi
    mov r13, rsi
    mov r14d, edx
    call dir_make
    test rax, rax
    jz .out
    cmp rax, -EEXIST
    je .exists
    cmp rax, -ENOENT
    jne .out
    mov rdi, r12
    mov rsi, r13
.strip:                             ; without trailing slashes, or a parent repeats the path
    cmp rsi, 1
    jbe .parent
    cmp byte [rdi + rsi - 1], '/'
    jne .parent
    dec rsi
    jmp .strip
.parent:
    call path_dir
    test rdx, rdx
    jz .none
    cmp rdx, r13
    jae .none
    mov rdi, rax
    mov rsi, rdx
    mov edx, r14d
    call dir_make_all
    JERR .out
    mov rdi, r12
    mov rsi, r13
    mov edx, r14d
    call dir_make
    cmp rax, -EEXIST
    jne .out
.exists:
    mov rdi, r12
    mov rsi, r13
    call file_kind
    cmp eax, S_IFDIR
    mov eax, 0
    je .out
    mov rax, -EEXIST
    jmp .out
.none:
    mov rax, -ENOENT
.out:
    LEAVE

; dir_list: names in a folder, without "." and "..", ordered by their bytes.
; in  rdi = ARENA*, rsi, rdx = path
; out rax = array of DIRENT, rdx = count; rax = -errno
FUNC dir_list
    ENTER BUF_size * 2 + 16
    mov rbx, rdi
    mov rdi, rsi
    mov rsi, rdx
    lea r14, [L(0)]                 ; raw records
    lea r15, [L(BUF_size)]          ; rows
    xor eax, eax
    mov [r14 + BUF.ptr], rax
    mov [r14 + BUF.len], rax
    mov [r14 + BUF.cap], rax
    mov [r15 + BUF.ptr], rax
    mov [r15 + BUF.len], rax
    mov [r15 + BUF.cap], rax
    mov edx, O_DIRECTORY
    xor ecx, ecx
    call sys_open
    JERR .out
    mov r12d, eax
.more:
    mov rdi, r14
    mov esi, 32768
    call buf_reserve
    mov rsi, rax
    mov rdx, [r14 + BUF.cap]
    sub rdx, [r14 + BUF.len]
    cmp rdx, 1 << 20
    mov eax, 1 << 20
    cmova rdx, rax
    mov edi, r12d
    SYSCALL SYS_getdents64
    test rax, rax
    jle .read
    add [r14 + BUF.len], rax
    jmp .more
.read:
    mov r13, rax
    mov edi, r12d
    call sys_close
    test r13, r13
    js .free
    xor r12d, r12d
.record:
    cmp r12, [r14 + BUF.len]
    jae .sort
    mov rcx, [r14 + BUF.ptr]
    add rcx, r12
    movzx eax, word [rcx + 16]      ; d_reclen
    add r12, rax
    lea rsi, [rcx + 19]             ; d_name
    cmp byte [rsi], '.'
    jne .keep
    cmp byte [rsi + 1], 0
    je .record
    cmp word [rsi + 1], '.'         ; ".." and its NUL
    je .record
.keep:
    movzx r13d, byte [rcx + 18]     ; d_type
    push rsi
    sub rsp, 8
    mov rdi, rsi
    call str_len
    add rsp, 8
    pop rsi
    mov rdx, rax
    mov rdi, rbx
    call arena_dup
    push r13
    push rdx
    push rax
    mov rdi, r15
    mov rsi, rsp
    mov edx, DIRENT_size
    sub rsp, 8
    call buf_append
    add rsp, 32
    jmp .record
.sort:
    mov rdi, [r15 + BUF.ptr]
    mov rax, [r15 + BUF.len]
    xor edx, edx
    mov ecx, DIRENT_size
    div rcx
    mov r12, rax
    mov rsi, rax
    mov edx, DIRENT_size
    lea rcx, [str_order]
    xor r8d, r8d
    call mem_sort
    mov rdi, rbx
    mov rsi, [r15 + BUF.len]
    call arena_alloc
    mov r13, rax
    mov rdi, rax
    mov rsi, [r15 + BUF.ptr]
    mov rdx, [r15 + BUF.len]
    call mem_copy
.free:
    mov rdi, r14
    call buf_free
    mov rdi, r15
    call buf_free
    mov rax, r13
    mov rdx, r12
.out:
    LEAVE

; str_order: compare function for mem_sort over rows that begin with a STR.
; in  rdi, rsi = rows       out eax as str_cmp
FUNC str_order
    mov rdx, [rsi + STR.ptr]
    mov rcx, [rsi + STR.len]
    mov rsi, [rdi + STR.len]
    mov rdi, [rdi + STR.ptr]
    jmp str_cmp

; file_lock: take a flock on a lock file, made with mode 0600 when missing.
; in  rdi, rsi = path, edx = 0 exclusive, 1 shared; ecx = 1 wait, 0 give up at once
; out rax = fd that holds the lock (sys_close releases it), -EAGAIN when another process
;     holds it, -errno
FUNC file_lock
    push rbx
    push r12
    push r13
    mov ebx, 2                      ; LOCK_EX
    test edx, edx
    jz .kind
    mov ebx, 1                      ; LOCK_SH
.kind:
    test ecx, ecx
    jnz .open
    or ebx, 4                       ; LOCK_NB
.open:
    mov edx, O_WRONLY | O_CREAT
    mov ecx, 0o600
    call sys_open
    JERR .out
    mov r12d, eax
.again:
    mov edi, r12d
    mov esi, ebx
    SYSCALL SYS_flock
    cmp rax, -EINTR
    je .again
    test rax, rax
    js .fail
    mov eax, r12d
.out:
    pop r13
    pop r12
    pop rbx
    ret
.fail:
    mov r13, rax
    mov edi, r12d
    call sys_close
    mov rax, r13
    jmp .out

; sys_isatty: is this fd a terminal?  in edi = fd  out eax = 1 / 0
FUNC sys_isatty
    sub rsp, 72
    mov esi, 0x5401                 ; TCGETS
    mov rdx, rsp
    SYSCALL SYS_ioctl
    add rsp, 72
    test rax, rax
    setz al
    movzx eax, al
    ret

; sys_term_size: size of the terminal on stdout, then stdin, then stderr; COLUMNS and
; LINES are not looked at.  out rax = columns, rdx = rows; 0, 0 when there is none
FUNC sys_term_size
    push rbx
    sub rsp, 16
    xor ebx, ebx
.next:
    lea rcx, [term_fds]
    movzx edi, byte [rcx + rbx]
    mov esi, 0x5413                 ; TIOCGWINSZ
    mov rdx, rsp
    SYSCALL SYS_ioctl
    test rax, rax
    js .skip
    movzx eax, word [rsp + 2]
    movzx edx, word [rsp]
    test eax, eax
    jz .skip
    test edx, edx
    jnz .out
.skip:
    inc ebx
    cmp ebx, 3
    jb .next
    xor eax, eax
    xor edx, edx
.out:
    add rsp, 16
    pop rbx
    ret

; sys_random: fill memory from the kernel's random source.
; in  rdi = address, rsi = length               out rax = 0 / -errno
FUNC sys_random
.loop:
    test rsi, rsi
    jz .done
    xor edx, edx
    SYSCALL SYS_getrandom
    test rax, rax
    js .error
    add rdi, rax
    sub rsi, rax
    jmp .loop
.error:
    cmp rax, -EINTR
    je .loop
    ret
.done:
    xor eax, eax
    ret

; sys_cwd: the working folder.
; in  rdi = ARENA*      out rax, rdx = path; rax = -errno (-ENOENT when it was removed)
FUNC sys_cwd
    ENTER PATH_MAX
    mov rbx, rdi
    lea rdi, [L(0)]
    mov esi, PATH_MAX
    SYSCALL SYS_getcwd
    JERR .out
    cmp byte [L(0)], '/'            ; "(unreachable)..." outside the root
    mov ecx, -ENOENT
    jne .gone
    lea rdx, [rax - 1]              ; without the NUL
    mov rdi, rbx
    lea rsi, [L(0)]
    call arena_dup
.out:
    LEAVE
.gone:
    movsxd rax, ecx
    LEAVE

; ---------------------------------------------------------------------------
; Environment
; ---------------------------------------------------------------------------

; env_get: value of an environment variable.
; in  rdi, rsi = name       out rax, rdx = value (NUL-terminated); 0, 0 when it is not set
; A variable that is set to nothing gives a non-zero pointer and length 0.
FUNC env_get
    mov r8, [g_envp]
.next:
    mov r9, [r8]
    test r9, r9
    jz .none
    add r8, 8
    xor ecx, ecx
.compare:
    cmp rcx, rsi
    jae .name_done
    mov al, [r9 + rcx]
    cmp al, [rdi + rcx]
    jne .next                       ; also stops at the NUL of a shorter entry
    inc rcx
    jmp .compare
.name_done:
    cmp byte [r9 + rcx], '='
    jne .next
    lea rdi, [r9 + rcx + 1]
    sub rsp, 8
    call str_len
    add rsp, 8
    mov rdx, rax
    mov rax, rdi
    ret
.none:
    xor eax, eax
    xor edx, edx
    ret

; env_home: the home folder: $HOME when it is not empty, else the entry of the user in
; /etc/passwd.  out rax, rdx = path; 0, 0 when unknown
FUNC env_home
    LSTR rdi, rsi, "HOME"
    sub rsp, 8
    call env_get
    add rsp, 8
    test rdx, rdx
    jz .passwd
    ret
.passwd:
    ENTER 32
    lea rdi, [arena_perm]
    LSTR rsi, rdx, "/etc/passwd"
    xor ecx, ecx
    call file_read
    JERR .none
    mov r12, rax
    lea r13, [rax + rdx]
    SYSCALL SYS_getuid
    mov r14, rax
.line:                              ; name:password:uid:gid:gecos:home:shell
    cmp r12, r13
    jae .none
    mov rdi, r12
    mov rsi, r13
    sub rsi, r12
    mov edx, 10
    call str_find_byte
    test rax, rax
    jns .line_len
    mov rax, r13
    sub rax, r12
.line_len:
    lea r15, [r12 + rax]            ; end of the line
    xor ebx, ebx                    ; field number
.field:
    mov rdi, r12
    mov rsi, r15
    sub rsi, r12
    mov edx, ':'
    call str_find_byte
    test rax, rax
    js .skip
    cmp ebx, 2
    jne .not_uid
    mov rdi, r12
    mov rsi, rax
    lea r12, [r12 + rax + 1]
    call str_to_u64
    test edx, edx
    jz .skip
    cmp rax, r14
    jne .skip
    inc ebx
    jmp .field
.not_uid:
    cmp ebx, 5
    je .home
    lea r12, [r12 + rax + 1]
    inc ebx
    jmp .field
.skip:
    lea r12, [r15 + 1]
    jmp .line
.home:
    mov rdx, rax
    mov rax, r12
    mov byte [rax + rdx], 0
    test rdx, rdx
    jz .none
    LEAVE
.none:
    xor eax, eax
    xor edx, edx
    LEAVE

; env_agent_dir: the configuration folder: $TYPO_AGENT_DIR, $PI_CODING_AGENT_DIR, or
; ~/.typo/agent. It is not created here.
; out rax, rdx = path (kept for the life of the process); rax = -E_MSG
FUNC env_agent_dir
    mov rax, [agent_dir]
    mov rdx, [agent_dir + 8]
    test rax, rax
    jz .find
    ret
.find:
    ENTER 16
    LSTR rdi, rsi, "TYPO_AGENT_DIR"
    call env_get
    test rdx, rdx
    jnz .given
    LSTR rdi, rsi, "PI_CODING_AGENT_DIR"
    call env_get
    test rdx, rdx
    jnz .given
    call env_home
    test rax, rax
    jz .missing
    mov rsi, rax
    lea rdi, [arena_perm]
    LSTR rcx, r8, ".typo/agent"
    call path_join
    jmp .keep
.given:
    mov rsi, rax
    lea rdi, [arena_perm]
    call path_from_input
    JERR .out
.keep:
    mov [agent_dir], rax
    mov [agent_dir + 8], rdx
.out:
    LEAVE
.missing:
    ERRF "Missing agent directory"
    LEAVE

section .bss
agent_dir: resq 2
section .text

; ---------------------------------------------------------------------------
; Time
; ---------------------------------------------------------------------------

; time_now_ms: milliseconds since 1970.  out rax
FUNC time_now_ms
    xor edi, edi                    ; CLOCK_REALTIME
    jmp clock_ms

; time_mono_ms: milliseconds of a clock that never jumps, for durations.  out rax
FUNC time_mono_ms
    mov edi, 1                      ; CLOCK_MONOTONIC
PRIV clock_ms
    sub rsp, 24
    mov rsi, rsp
    SYSCALL SYS_clock_gettime
    mov rax, [rsp + 8]
    xor edx, edx
    mov ecx, 1000000
    div rcx
    imul rcx, [rsp], 1000
    add rax, rcx
    add rsp, 24
    ret

; time_sleep_ms: wait. Only for code that does not run on the event loop.  in rdi = ms
FUNC time_sleep_ms
    sub rsp, 24
    mov rax, rdi
    xor edx, edx
    mov ecx, 1000
    div rcx
    mov [rsp], rax
    imul rdx, rdx, 1000000
    mov [rsp + 8], rdx
.again:
    mov rdi, rsp
    mov rsi, rsp
    SYSCALL SYS_nanosleep
    cmp rax, -EINTR
    je .again
    add rsp, 24
    ret

; time_civil: calendar date and time in UTC (Hinnant's algorithm).
; in  rdi = milliseconds since 1970 (signed), rsi = CIVIL*
FUNC time_civil
    push rbx
    push r12
    mov rbx, rsi
    mov rax, rdi
    cqo
    mov rcx, 86400000
    idiv rcx
    test rdx, rdx
    jns .floor
    add rdx, rcx
    dec rax
.floor:
    mov r8, rax                     ; days
    mov rax, rdx                    ; ms of the day
    xor edx, edx
    mov ecx, 1000
    div rcx
    mov [rbx + CIVIL.ms], rdx
    xor edx, edx
    mov ecx, 60
    div rcx
    mov [rbx + CIVIL.second], rdx
    xor edx, edx
    div rcx
    mov [rbx + CIVIL.minute], rdx
    mov [rbx + CIVIL.hour], rax
    lea rax, [r8 + 4]               ; 1970-01-01 was a Thursday
    cqo
    mov ecx, 7
    idiv rcx
    test rdx, rdx
    jns .weekday
    add rdx, rcx
.weekday:
    mov [rbx + CIVIL.weekday], rdx
    lea rax, [r8 + 719468]
    cqo
    mov ecx, 146097
    idiv rcx
    test rdx, rdx
    jns .era
    add rdx, rcx
    dec rax
.era:
    mov r9, rax                     ; era
    mov r10, rdx                    ; day of era
    ; year of era = (doe - doe/1460 + doe/36524 - doe/146096) / 365
    mov r11, r10
    mov rax, r10
    xor edx, edx
    mov ecx, 1460
    div rcx
    sub r11, rax
    mov rax, r10
    xor edx, edx
    mov ecx, 36524
    div rcx
    add r11, rax
    mov rax, r10
    xor edx, edx
    mov ecx, 146096
    div rcx
    sub r11, rax
    mov rax, r11
    xor edx, edx
    mov ecx, 365
    div rcx
    mov r11, rax                    ; year of era
    ; day of year = doe - (365 yoe + yoe/4 - yoe/100)
    imul r12, r11, 365
    sub r10, r12
    mov rax, r11
    shr rax, 2
    sub r10, rax
    mov rax, r11
    xor edx, edx
    mov ecx, 100
    div rcx
    add r10, rax
    ; month part = (5 doy + 2) / 153
    lea rax, [r10 + r10 * 4 + 2]
    xor edx, edx
    mov ecx, 153
    div rcx
    mov r8, rax
    imul rax, rax, 153
    add rax, 2
    xor edx, edx
    mov ecx, 5
    div rcx
    sub r10, rax
    inc r10
    mov [rbx + CIVIL.day], r10
    lea rax, [r8 + 3]
    cmp r8, 10
    jb .month
    sub rax, 12
.month:
    mov [rbx + CIVIL.month], rax
    imul r9, r9, 400
    add r9, r11
    cmp rax, 2
    ja .year
    inc r9
.year:
    mov [rbx + CIVIL.year], r9
    pop r12
    pop rbx
    ret

; time_from_civil: milliseconds since 1970 of a UTC date. Fields are not range-checked,
; so hour 24 or day 0 roll over.
; in  rdi = CIVIL*      out rax = milliseconds (signed)
FUNC time_from_civil
    push rbx
    mov r8, [rdi + CIVIL.year]
    mov r9, [rdi + CIVIL.month]
    cmp r9, 2
    ja .shift
    dec r8
    add r9, 12
.shift:
    sub r9, 3                       ; March = 0
    mov rax, r8
    cqo
    mov ecx, 400
    idiv rcx
    test rdx, rdx
    jns .era
    add rdx, rcx
    dec rax
.era:
    mov r10, rax                    ; era
    mov r11, rdx                    ; year of era
    imul rax, r9, 153
    add rax, 2
    cqo
    mov ecx, 5
    idiv rcx
    mov rbx, rax                    ; days before the month
    add rbx, [rdi + CIVIL.day]
    dec rbx
    imul rax, r11, 365
    add rbx, rax
    mov rax, r11
    shr rax, 2
    add rbx, rax
    mov rax, r11
    xor edx, edx
    mov ecx, 100
    div rcx
    sub rbx, rax
    imul r10, r10, 146097
    lea rax, [rbx + r10 - 719468]
    imul rax, rax, 24
    add rax, [rdi + CIVIL.hour]
    imul rax, rax, 60
    add rax, [rdi + CIVIL.minute]
    imul rax, rax, 60
    add rax, [rdi + CIVIL.second]
    imul rax, rax, 1000
    add rax, [rdi + CIVIL.ms]
    pop rbx
    ret

; put_digits: in r8 = output, rax = value, ecx = digits  out r8 advanced
PRIV put_digits
    push rcx
    mov r9d, 10
    lea r10, [r8 + rcx]
    mov r8, r10
.loop:
    xor edx, edx
    div r9
    add dl, '0'
    dec r10
    mov [r10], dl
    dec ecx
    jnz .loop
    pop rcx
    ret

; time_iso: "2026-12-30T05:36:00.123Z", the format of session files.
; in  rdi = milliseconds since 1970, rsi = 24-byte output   out rax = output, rdx = 24
FUNC time_iso
    push rbx
    sub rsp, CIVIL_size
    mov rbx, rsi
    mov rsi, rsp
    call time_civil
    mov r8, rbx
    mov rax, [rsp + CIVIL.year]
    mov ecx, 4
    call put_digits
    mov byte [r8], '-'
    inc r8
    mov rax, [rsp + CIVIL.month]
    mov ecx, 2
    call put_digits
    mov byte [r8], '-'
    inc r8
    mov rax, [rsp + CIVIL.day]
    call put_digits
    mov byte [r8], 'T'
    inc r8
    mov rax, [rsp + CIVIL.hour]
    call put_digits
    mov byte [r8], ':'
    inc r8
    mov rax, [rsp + CIVIL.minute]
    call put_digits
    mov byte [r8], ':'
    inc r8
    mov rax, [rsp + CIVIL.second]
    call put_digits
    mov byte [r8], '.'
    inc r8
    mov rax, [rsp + CIVIL.ms]
    mov ecx, 3
    call put_digits
    mov byte [r8], 'Z'
    mov rax, rbx
    mov edx, 24
    add rsp, CIVIL_size
    pop rbx
    ret

; uuid_v7: time-ordered id, as the Rust version uses for sessions.
; uuid_v4: random id.
; in  rdi = 36-byte output      out rax = output, rdx = 36; rax = -errno
FUNC uuid_v4
    mov esi, 0x40
    jmp uuid_make
FUNC uuid_v7
    mov esi, 0x70
PRIV uuid_make
    push rbx
    push r12
    sub rsp, 24
    mov rbx, rdi
    mov r12d, esi
    mov rdi, rsp
    mov esi, 16
    call sys_random
    JERR .out
    cmp r12d, 0x70
    jne .version
    call time_now_ms
    shl rax, 16
    bswap rax                       ; six big-endian bytes of the time
    mov [rsp], eax
    shr rax, 32
    mov [rsp + 4], ax
.version:
    mov al, [rsp + 6]
    and al, 15
    or al, r12b
    mov [rsp + 6], al
    mov al, [rsp + 8]
    and al, 63
    or al, 128
    mov [rsp + 8], al
    xor ecx, ecx
    mov rdi, rbx
    lea r8, [hex_digits]
.byte:
    cmp ecx, 4
    je .dash
    cmp ecx, 6
    je .dash
    cmp ecx, 8
    je .dash
    cmp ecx, 10
    jne .hex
.dash:
    mov byte [rdi], '-'
    inc rdi
.hex:
    movzx eax, byte [rsp + rcx]
    mov edx, eax
    shr edx, 4
    and eax, 15
    mov dl, [r8 + rdx]
    mov al, [r8 + rax]
    mov [rdi], dl
    mov [rdi + 1], al
    add rdi, 2
    inc ecx
    cmp ecx, 16
    jb .byte
    mov rax, rbx
    mov edx, 36
.out:
    add rsp, 24
    pop r12
    pop rbx
    ret

; ---------------------------------------------------------------------------
; Leaving
; ---------------------------------------------------------------------------

; exit_add: call a function when the program leaves through sys_exit, last added first.
; Restore the terminal and remove temporary files here.  in rdi = function
; out rax = 0, or -ENOSPC when EXIT_MAX are registered
FUNC exit_add
    mov rcx, [exit_count]
    cmp rcx, EXIT_MAX
    jae .full
    lea rdx, [exit_hooks]
    mov [rdx + rcx * 8], rdi
    inc qword [exit_count]
    xor eax, eax
    ret
.full:
    mov rax, -ENOSPC
    ret

; sys_exit: run the exit functions, end listed child processes and leave. Never returns.
; Callable from any stack alignment.  in edi = exit code
FUNC sys_exit
    and rsp, -16
    mov ebx, edi
.next:
    mov rcx, [exit_count]
    test rcx, rcx
    jz .leave
    dec rcx
    mov [exit_count], rcx           ; first, so that a hook that exits does not run again
    lea rdx, [exit_hooks]
    call [rdx + rcx * 8]
    jmp .next
.leave:
    call proc_end_listed
    mov edi, ebx
    SYSCALL SYS_exit_group
    hlt

section .rodata
term_fds: db 1, 0, 2
