; Child processes: finding, starting, waiting, stopping, and running one to its end.
;
; A child starts with the signal mask and SIGPIPE action a program expects, and with only
; the file descriptors it was given: everything else typo opens is close-on-exec.
%include "inc/typo.inc"

O_RDONLY  equ 0
O_CLOEXEC equ 0o2000000
O_NONBLOCK equ 0o4000
SIGKILL   equ 9
SIGPIPE   equ 13
CAPTURE_MAX equ 16 * 1024 * 1024

section .bss
alignb 16
listed:     resb BUF_size           ; pids (qwords) whose groups end with typo
child_env:  resq 1                  ; what proc_child_env returns
denied:     resq 1                  ; the last proc_which met a program it may not run

section .text

; proc_child_env: environment for child processes: ours plus AI_AGENT=pi and
; PI_CODING_AGENT=true, and whatever proc_env_add added.
; out rax = NULL-ended array of NUL-terminated "NAME=value"
FUNC proc_child_env
    mov rax, [child_env]
    test rax, rax
    jz .make
    ret
.make:
    sub rsp, 8
    mov rax, [g_envp]
    mov [child_env], rax
    LSTR rdi, rsi, "AI_AGENT"
    LSTR rdx, rcx, "pi"
    call proc_env_add
    LSTR rdi, rsi, "PI_CODING_AGENT"
    LSTR rdx, rcx, "true"
    call proc_env_add
    mov rax, [child_env]
    add rsp, 8
    ret

; proc_env_add: set a variable for every child process started from now on (offline
; flags, httpProxy).  in rdi, rsi = name, rdx, rcx = value
FUNC proc_env_add
    push rdi
    push rsi
    push rdx
    push rcx
    sub rsp, 8
    call proc_child_env             ; makes it on first use
    add rsp, 8
    pop r9
    pop r8
    pop rcx
    pop rdx
    mov rsi, rax
    lea rdi, [arena_perm]
    sub rsp, 8
    call proc_env_set
    add rsp, 8
    mov [child_env], rax
    ret

; proc_env_set: copy of an environment with one variable set or removed.
; in  rdi = ARENA*, rsi = environment, rdx, rcx = name, r8, r9 = value (r8 = 0 removes)
; out rax = new environment (the texts of the other variables are shared)
FUNC proc_env_set
    ENTER 48
    mov [L(0)], rdi
    mov r12, rsi
    mov r13, rdx
    mov r14, rcx
    mov [L(8)], r8
    mov [L(16)], r9
    xor ecx, ecx
.count:
    cmp qword [r12 + rcx * 8], 0
    lea rcx, [rcx + 1]
    jne .count
    lea rsi, [rcx * 8 + 8]
    call arena_alloc
    mov [L(24)], rax
    mov r15, rax
.each:
    mov rbx, [r12]
    test rbx, rbx
    jz .add
    add r12, 8
    mov rdi, rbx                    ; skip "NAME=" of the variable itself
    xor ecx, ecx
.compare:
    cmp rcx, r14
    jae .name
    mov al, [rbx + rcx]
    cmp al, [r13 + rcx]
    jne .keep
    inc rcx
    jmp .compare
.name:
    cmp byte [rbx + rcx], '='
    je .each
.keep:
    mov [r15], rbx
    add r15, 8
    jmp .each
.add:
    cmp qword [L(8)], 0
    je .end
    mov rdi, [L(0)]
    mov rsi, r14
    add rsi, [L(16)]
    add rsi, 2
    call arena_alloc
    mov rbx, rax
    mov [r15], rax
    add r15, 8
    mov rdi, rax
    mov rsi, r13
    mov rdx, r14
    call mem_copy
    lea rdi, [rbx + r14]
    mov byte [rdi], '='
    inc rdi
    mov rsi, [L(8)]
    mov rdx, [L(16)]
    lea r12, [rdi + rdx]
    call mem_copy
    mov byte [r12], 0
.end:
    mov qword [r15], 0
    mov rax, [L(24)]
    LEAVE

; proc_which: find a program. A name with a slash is only checked; others are looked up
; in $PATH.
; in  rdi = ARENA*, rsi, rdx = name         out rax = NUL-terminated path, rdx = length;
;     rax = -ENOENT
FUNC proc_which
    ENTER 16
    mov qword [denied], 0
    mov [L(0)], rdi
    mov r12, rsi
    mov r13, rdx
    test rdx, rdx
    jz .none
    mov rdi, rsi
    mov rsi, rdx
    mov edx, '/'
    call str_find_byte
    test rax, rax
    js .search
    mov rdi, r12
    mov rsi, r13
    call is_program
    test eax, eax
    jz .none
    mov rdi, [L(0)]
    mov rsi, r12
    mov rdx, r13
    call arena_dup
    LEAVE
.search:
    LSTR rdi, rsi, "PATH"
    call env_get
    test rdx, rdx
    jnz .path
    LSTR rax, rdx, "/bin:/usr/bin"
.path:
    mov r14, rax
    mov r15, rdx
.dir:
    mov rdi, r14
    mov rsi, r15
    mov edx, ':'
    call str_find_byte
    mov rbx, rax
    test rax, rax
    cmovs rbx, r15
    mov rdi, [L(0)]
    mov rsi, r14
    mov rdx, rbx
    test rbx, rbx
    jnz .join
    LSTR rsi, rdx, "."
.join:
    mov rcx, r12
    mov r8, r13
    call path_join
    push rdx
    push rax
    mov rdi, rax
    mov rsi, rdx
    call is_program
    mov ecx, eax
    pop rax
    pop rdx
    test ecx, ecx
    jnz .out
    inc rbx                         ; past the colon
    cmp rbx, r15
    ja .none
    add r14, rbx
    sub r15, rbx
    jmp .dir
.none:
    mov rax, -ENOENT
.out:
    LEAVE

; is_program: a regular file that may be executed.  in rdi, rsi = path  out eax = 1 / 0
; Notes in `denied` that something is there which may not be executed or looked at.
PRIV is_program
    push rdi
    push rsi
    sub rsp, 8
    mov edx, 1                      ; X_OK
    call file_access
    add rsp, 8
    pop rsi
    pop rdi
    cmp rax, -EACCES
    je .denied
    test rax, rax
    jnz .no
    sub rsp, 8
    call file_kind
    add rsp, 8
    cmp eax, S_IFREG
    jne .denied                     ; a folder
    mov eax, 1
    ret
.denied:
    mov qword [denied], 1
.no:
    xor eax, eax
    ret

; proc_spawn: start a program.
; in  rdi = SPAWN*          out rax = pid, also in .pid; -errno when it could not be
;     started, a missing program or folder included. The pipe ends in .in_fd, .out_fd and
;     .err_fd belong to the caller; on an error none is left open.
FUNC proc_spawn
    ENTER 96
    %define .child_in  L(0)         ; the fds the child gets
    %define .child_out L(8)
    %define .child_err L(16)
    %define .pipe      L(24)
    %define .path      L(32)
    %define .envp      L(40)
    %define .error     L(48)
    %define .mark      L(56)
    %define .mark2     L(64)
    mov rbx, rdi
    mov rax, -1
    mov [rbx + SPAWN.pid], rax
    mov [rbx + SPAWN.in_fd], rax
    mov [rbx + SPAWN.out_fd], rax
    mov [rbx + SPAWN.err_fd], rax
    mov [.child_in], rax
    mov [.child_out], rax
    mov [.child_err], rax
    mov qword [.error], 0
    lea rdi, [arena_tmp]
    call arena_mark
    mov [.mark], rax
    mov [.mark2], rdx
    ; program and environment
    mov rax, [rbx + SPAWN.path]
    test rax, rax
    jnz .have_path
    mov rax, [rbx + SPAWN.argv]
    mov rdi, [rax]
    call str_len
    mov rcx, [rbx + SPAWN.argv]
    mov rsi, [rcx]
    mov rdx, rax
    lea rdi, [arena_tmp]
    call proc_which
    mov r12, rax
    test rax, rax
    jns .have_path
    mov rcx, -EACCES                ; as execvp says when it was not just missing
    cmp qword [denied], 0
    cmovne r12, rcx
    mov rax, r12
    JERR .fail
.have_path:
    mov [.path], rax
    mov rax, [rbx + SPAWN.envp]
    test rax, rax
    jnz .have_env
    call proc_child_env
.have_env:
    mov [.envp], rax
    ; standard input
    mov r13, [rbx + SPAWN.flags]
    test r13d, SP_NULL_IN
    jz .in_pipe
    LSTR rdi, rsi, "/dev/null"
    call file_open_read
    mov r12, rax
    JERR .fail
    mov [.child_in], rax
    jmp .stdout
.in_pipe:
    test r13d, SP_PIPE_IN
    jz .stdout
    call .make_pipe
    mov eax, [.pipe]
    mov [.child_in], rax
    mov eax, [.pipe + 4]
    mov [rbx + SPAWN.in_fd], rax
    call .nonblock
.stdout:
    test r13d, SP_PIPE_OUT
    jz .stderr
    call .make_pipe
    mov eax, [.pipe + 4]
    mov [.child_out], rax
    mov eax, [.pipe]
    mov [rbx + SPAWN.out_fd], rax
    call .nonblock
.stderr:
    test r13d, SP_PIPE_ERR
    jz .start
    call .make_pipe
    mov eax, [.pipe + 4]
    mov [.child_err], rax
    mov eax, [.pipe]
    mov [rbx + SPAWN.err_fd], rax
    call .nonblock
.start:
    ; what the child uses for 0, 1 and 2, in r12, r14, r15
    mov r12, [.child_in]
    test r12, r12
    jns .r_in
    mov r12, [rbx + SPAWN.in]
.r_in:
    mov r14, [.child_out]
    test r14, r14
    jns .r_out
    mov r14, [rbx + SPAWN.out]
    mov eax, 1
    test r14, r14
    cmovz r14, rax
.r_out:
    mov r15, [.child_err]
    test r15, r15
    jns .r_err
    mov r15, [rbx + SPAWN.err]
    mov eax, 2
    test r15, r15
    cmovz r15, rax
    test r13d, SP_MERGE_ERR
    cmovnz r15, r14
.r_err:
    SYSCALL SYS_vfork
    test rax, rax
    jnz .parent

    ; ---- the child. It borrows our memory until it execs, so it writes only below rsp
    ; and into .error. Its file descriptors and signal actions are its own.
    test r13d, SP_SESSION
    jz .c_group
    SYSCALL SYS_setsid
    jmp .c_std
.c_group:
    test r13d, SP_GROUP
    jz .c_std
    xor edi, edi
    xor esi, esi
    SYSCALL SYS_setpgid
.c_std:
    ; move every source out of the way of the targets first
    mov edi, r12d
    call .c_high
    mov r12d, eax
    mov edi, r14d
    call .c_high
    mov r14d, eax
    mov edi, r15d
    call .c_high
    mov r15d, eax
    mov rcx, [rbx + SPAWN.nextra]
    test rcx, rcx
    jz .c_dup
    mov r8, [rbx + SPAWN.extra]
    mov r9, rcx
    ; the moved copies are kept on the stack
.c_extra_high:
    mov edi, [r8 + 8]
    push r8
    push r9
    call .c_high
    pop r9
    pop r8
    push rax
    add r8, 16
    dec r9
    jnz .c_extra_high
.c_dup:
    mov edi, r12d
    xor esi, esi
    call .c_dup2
    mov edi, r14d
    mov esi, 1
    call .c_dup2
    mov edi, r15d
    mov esi, 2
    call .c_dup2
    mov r9, [rbx + SPAWN.nextra]
    mov r8, r9
    shl r8, 4
    add r8, [rbx + SPAWN.extra]
.c_extra:
    test r9, r9
    jz .c_cwd
    sub r8, 16                      ; last one pushed comes first
    dec r9
    pop rdi
    mov esi, [r8]
    call .c_dup2
    jmp .c_extra
.c_cwd:
    mov rdi, [rbx + SPAWN.cwd]
    test rdi, rdi
    jz .c_signals
    SYSCALL SYS_chdir
    JERR .c_fail
.c_signals:
    ; SIGPIPE back to its default, nothing blocked
    xor eax, eax
    push rax
    push rax
    push rax
    push rax
    mov edi, SIGPIPE
    mov rsi, rsp
    xor edx, edx
    mov r10d, 8
    SYSCALL SYS_rt_sigaction
    mov edi, 2                      ; SIG_SETMASK
    mov rsi, rsp
    xor edx, edx
    mov r10d, 8
    SYSCALL SYS_rt_sigprocmask
    mov rdi, [.path]
    mov rsi, [rbx + SPAWN.argv]
    mov rdx, [.envp]
    SYSCALL SYS_execve
.c_fail:
    mov [.error], rax
    mov edi, 127
    SYSCALL SYS_exit
    hlt
.c_high:                            ; copy edi to an fd >= 64, close-on-exec, into eax
    mov esi, 1030                   ; F_DUPFD_CLOEXEC
    mov edx, 64
    SYSCALL SYS_fcntl
    test rax, rax
    js .c_fail
    ret
.c_dup2:                            ; dup2 clears close-on-exec
    SYSCALL SYS_dup2
    test rax, rax
    js .c_fail
    ret

    ; ---- the parent goes on once the child has started the program or given up
.parent:
    mov r12, rax
    JERR .fail
    mov rax, [.error]
    test rax, rax
    jz .started
    mov edi, r12d                   ; collect the child that could not start
    mov r12, rax
    call proc_wait
    jmp .fail
.started:
    mov [rbx + SPAWN.pid], r12
    test r13d, SP_LISTED
    jz .close
    mov edi, r12d
    call proc_list
.close:                             ; the child's ends
    call .close_child
    lea rdi, [arena_tmp]
    mov rsi, [.mark]
    mov rdx, [.mark2]
    call arena_release
    mov rax, r12
    LEAVE
.fail:
    call .close_child
    mov rdi, [rbx + SPAWN.in_fd]
    call .close_one
    mov rdi, [rbx + SPAWN.out_fd]
    call .close_one
    mov rdi, [rbx + SPAWN.err_fd]
    call .close_one
    mov rax, -1
    mov [rbx + SPAWN.in_fd], rax
    mov [rbx + SPAWN.out_fd], rax
    mov [rbx + SPAWN.err_fd], rax
    lea rdi, [arena_tmp]
    mov rsi, [.mark]
    mov rdx, [.mark2]
    call arena_release
    mov rax, r12
    LEAVE
.close_child:
    mov rdi, [.child_in]
    call .close_one
    mov rdi, [.child_out]
    call .close_one
    mov rdi, [.child_err]
.close_one:
    test rdi, rdi
    js .no_fd
    call sys_close
.no_fd:
    ret
.make_pipe:
    lea rdi, [.pipe]
    mov esi, O_CLOEXEC
    SYSCALL SYS_pipe2
    test rax, rax
    js .pipe_failed
    ret
.pipe_failed:
    pop rcx
    mov r12, rax
    jmp .fail
.nonblock:                          ; eax = our end
    test r13d, SP_NONBLOCK
    jz .no_fd
    mov edi, eax
    mov esi, 4                      ; F_SETFL; a new pipe has no other flags
    mov edx, O_NONBLOCK
    SYSCALL SYS_fcntl
    ret

; proc_list / proc_unlist: remember or forget a process group that sys_exit must end.
; proc_wait and proc_try_wait forget a child when they collect it.  in edi = pid
FUNC proc_list
    mov edi, edi
    push rdi
    call proc_unlist
    mov rsi, rsp
    lea rdi, [listed]
    mov edx, 8
    call buf_append
    pop rdi
    ret
FUNC proc_unlist
    mov rcx, [listed + BUF.ptr]
    mov rdx, [listed + BUF.len]
    mov edi, edi
    add rdx, rcx
.next:
    cmp rcx, rdx
    jae .out
    cmp [rcx], rdi
    je .found
    add rcx, 8
    jmp .next
.found:                             ; the last one takes its place
    mov rax, [rdx - 8]
    mov [rcx], rax
    sub qword [listed + BUF.len], 8
.out:
    ret

; proc_end_listed: SIGKILL the group of every listed child (sys_exit calls this).
FUNC proc_end_listed
    push rbx
.next:
    mov rbx, [listed + BUF.len]
    test rbx, rbx
    jz .out
    sub rbx, 8
    mov [listed + BUF.len], rbx
    mov rcx, [listed + BUF.ptr]
    mov edi, [rcx + rbx]
    mov esi, SIGKILL
    call proc_kill_group
    jmp .next
.out:
    pop rbx
    ret

; proc_kill: signal one process.  in edi = pid, esi = signal  out rax = 0 / -errno
FUNC proc_kill
    cmp edi, 1                      ; 0 and -1 would reach other processes
    jle .bad
    SYSCALL SYS_kill
    ret
.bad:
    mov rax, -ESRCH
    ret

; proc_kill_group: signal a process group led by a child started with SP_GROUP.
; in  edi = pid of its leader, esi = signal     out rax = 0 / -errno
FUNC proc_kill_group
    cmp edi, 1
    jle .bad
    neg edi
    movsxd rdi, edi
    SYSCALL SYS_kill
    ret
.bad:
    mov rax, -ESRCH
    ret

; proc_try_wait: has a child ended? Collects it when it has.
; in  edi = pid     out rax = 1 and rdx = wait status; 0 while it runs; -errno
FUNC proc_try_wait
    mov edx, 1                      ; WNOHANG
    jmp wait_for
; proc_wait: wait until a child ends and collect it; blocks.  in / out as proc_try_wait
FUNC proc_wait
    xor edx, edx
PRIV wait_for
    push rbx
    sub rsp, 16
    mov ebx, edi
    mov [rsp + 8], edx
.again:
    mov edi, ebx
    mov rsi, rsp
    mov edx, [rsp + 8]
    xor r10d, r10d
    mov dword [rsp], 0
    SYSCALL SYS_wait4
    cmp rax, -EINTR
    je .again
    test rax, rax
    jle .out
    mov edi, ebx
    call proc_unlist
    mov eax, 1
    mov edx, [rsp]
.out:
    add rsp, 16
    pop rbx
    ret

; proc_exit_code: exit code from a wait status; 128 + signal when a signal ended it.
; in  edi = wait status     out eax = code, edx = the signal or 0
FUNC proc_exit_code
    mov edx, edi
    and edx, 0x7f
    jnz .signal
    mov eax, edi
    shr eax, 8
    and eax, 0xff
    ret
.signal:
    lea eax, [rdx + 128]
    ret

; proc_capture: run a program to its end, feeding it text and collecting its output. This
; blocks: use it for short commands, and proc_spawn with the loop for everything else.
; The child leads its own process group. A background process that it leaves behind
; holding its output does not hold up the caller.
; in  rdi = CAPTURE*
; out rax = 0 once the program ended, whatever its exit code (.status); -E_TIMEOUT when it
;     had to be killed; -errno when it could not be started
FUNC proc_capture
    ENTER SPAWN_size + 64
    %define .spawn    L(0)
    %define .polls    L(SPAWN_size)         ; 4 struct pollfd: stdin, stdout, stderr, pidfd
    %define .deadline L(SPAWN_size + 32)
    %define .sent     L(SPAWN_size + 40)
    %define .ended    L(SPAWN_size + 48)
    mov rbx, rdi
    lea rdi, [.spawn]
    mov esi, SPAWN_size
    call mem_zero
    mov rax, [rbx + CAPTURE.argv]
    mov [L(SPAWN.argv)], rax
    mov rax, [rbx + CAPTURE.envp]
    mov [L(SPAWN.envp)], rax
    mov rax, [rbx + CAPTURE.cwd]
    mov [L(SPAWN.cwd)], rax
    mov eax, SP_PIPE_OUT | SP_PIPE_ERR | SP_GROUP | SP_LISTED | SP_NONBLOCK
    mov ecx, SP_NULL_IN
    mov edx, SP_PIPE_IN
    cmp qword [rbx + CAPTURE.in_len], 0
    cmovne ecx, edx
    or eax, ecx
    mov [L(SPAWN.flags)], rax
    xor eax, eax
    mov [rbx + CAPTURE.status], rax
    mov [rbx + CAPTURE.over], rax
    mov [.sent], rax
    mov [.ended], rax
    cmp qword [rbx + CAPTURE.max], 0
    jne .limited
    mov qword [rbx + CAPTURE.max], CAPTURE_MAX
.limited:
    mov qword [.deadline], -1
    mov r12, [rbx + CAPTURE.timeout]
    test r12, r12
    jz .spawn_it
    call time_mono_ms
    add r12, rax
    mov [.deadline], r12
.spawn_it:
    lea rdi, [.spawn]
    call proc_spawn
    JERR .out
    mov r12, rax                    ; pid
    lea r13, [.polls]
    mov eax, [L(SPAWN.in_fd)]
    mov [r13], eax
    mov dword [r13 + 4], 4          ; POLLOUT
    mov eax, [L(SPAWN.out_fd)]
    mov [r13 + 8], eax
    mov dword [r13 + 12], 1         ; POLLIN
    mov eax, [L(SPAWN.err_fd)]
    mov [r13 + 16], eax
    mov dword [r13 + 20], 1
    mov edi, r12d
    xor esi, esi
    SYSCALL SYS_pidfd_open
    mov ecx, -1
    test rax, rax
    cmovs eax, ecx                  ; an old kernel: look every 10 ms instead
    mov [r13 + 24], eax
    mov dword [r13 + 28], 1
.wait:
    mov r14, -1                     ; poll timeout
    cmp dword [r13 + 24], -1
    jne .deadline_left
    mov r14d, 10
.deadline_left:
    mov r15, [.deadline]
    cmp r15, -1
    je .poll
    call time_mono_ms
    sub r15, rax
    jle .overrun
    cmp r14, r15                    ; -1 (no limit) is the largest unsigned value
    cmova r14, r15
.poll:
    mov rdi, r13
    mov esi, 4
    mov rdx, r14
    SYSCALL SYS_poll
    cmp rax, -EINTR
    je .wait
    call .pump
    mov edi, r12d
    call proc_try_wait
    test rax, rax
    jz .wait
    js .collected                   ; someone else collected it: status 0
    mov [rbx + CAPTURE.status], rdx
.collected:
    call .pump                      ; what is left in the pipes
    xor r14d, r14d
    jmp .close
.overrun:
    mov edi, r12d
    mov esi, SIGKILL
    call proc_kill_group
    mov edi, r12d
    call proc_wait
    mov [rbx + CAPTURE.status], rdx
    mov r14, -E_TIMEOUT
.close:
    xor r15d, r15d
.close_next:
    mov edi, [r13 + r15 * 8]
    test edi, edi
    js .closed
    call sys_close
.closed:
    inc r15d
    cmp r15d, 4
    jb .close_next
    mov rax, r14
.out:
    LEAVE

.pump:                              ; move what can be moved without waiting
    sub rsp, 8
    mov edi, [r13]
    test edi, edi
    js .pump_out
    mov rsi, [rbx + CAPTURE.in]
    mov rdx, [rbx + CAPTURE.in_len]
    add rsi, [.sent]
    sub rdx, [.sent]
    jz .in_done
    call sys_write
    cmp rax, -EAGAIN
    je .pump_out
    test rax, rax
    js .in_done                     ; it stopped reading: not an error
    add [.sent], rax
    mov rax, [.sent]
    cmp rax, [rbx + CAPTURE.in_len]
    jb .pump_out
.in_done:
    mov edi, [r13]
    call sys_close
    mov dword [r13], -1
.pump_out:
    lea r15, [r13 + 8]
    mov r14, [rbx + CAPTURE.out]
    call .drain
    mov rcx, [.ended]
    or [rbx + CAPTURE.over], rcx
    lea r15, [r13 + 16]
    mov r14, [rbx + CAPTURE.err]
    call .drain
    add rsp, 8
    ret
.drain:                             ; r15 = pollfd, r14 = BUF* or 0; .ended = 1 when cut
    mov qword [.ended], 0
.drain_more:
    mov edi, [r15]
    test edi, edi
    js .drain_out
    lea rsi, [drain_space]
    mov edx, DRAIN_SIZE
    sub rsp, 8
    call sys_read
    add rsp, 8
    cmp rax, -EAGAIN
    je .drain_out
    test rax, rax
    jle .drain_end
    test r14, r14
    jz .drain_more
    mov rdx, [rbx + CAPTURE.max]
    sub rdx, [r14 + BUF.len]
    jb .drain_cut
    cmp rax, rdx
    jbe .drain_all
.drain_cut:
    mov qword [.ended], 1
    test rdx, rdx
    js .drain_more
    jmp .drain_add
.drain_all:
    mov rdx, rax
.drain_add:
    mov rdi, r14
    lea rsi, [drain_space]
    sub rsp, 8
    call buf_append
    add rsp, 8
    jmp .drain_more
.drain_end:
    mov edi, [r15]
    mov dword [r15], -1
    sub rsp, 8
    call sys_close
    add rsp, 8
.drain_out:
    ret

DRAIN_SIZE equ 16384
section .bss
drain_space: resb DRAIN_SIZE
