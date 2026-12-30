; The event loop: file descriptors, timers, child processes, signals and deferred calls,
; all on one thread.
;
; Callbacks run one at a time and may add or remove anything, themselves included. They
; must not block, and may in rare cases (a nested loop_run_until) run for an fd that has
; nothing left to read, so use non-blocking fds where that matters. State lives behind the `context` value that is handed back to them.
;
;   loop_fd_add(fd, events, callback, context)     callback(context, events, fd)
;   loop_timer_add(ms, callback, context)          callback(context, timer id)
;   loop_child_add(pid, callback, context)         callback(context, wait status, pid)
;   loop_signal_add(signal, callback, context)     callback(context, signal)
;   loop_defer(callback, context)                  callback(context)
;   loop_run()  loop_stop(code)  loop_run_until(address)
%include "inc/typo.inc"

SIGCHLD equ 17
EVENTS_MAX equ 64

struc FDE                           ; one row per file descriptor
    .cb      resq 1                 ; 0 = not in use
    .ctx     resq 1
    .events  resd 1
    .gen     resd 1                 ; changes when the row is reused
    .always  resq 1                 ; a regular file: epoll refuses it, it is always ready
endstruc
struc TIMER
    .due     resq 1
    .cb      resq 1                 ; 0 = deleted
    .ctx     resq 1
    .id      resq 1
endstruc
struc CHILD
    .pid     resq 1                 ; 0 = done
    .cb      resq 1
    .ctx     resq 1
endstruc

section .bss
alignb 16
epoll_fd:    resq 1                 ; fd + 1, 0 before the first use
signal_fd:   resq 1                 ; fd + 1
signal_mask: resq 1
signal_cb:   resq 65 * 2            ; callback, context by signal number
fds:         resb BUF_size          ; FDE rows
always_n:    resq 1                 ; always-ready rows that are not paused
timers:      resb BUF_size          ; TIMER rows
timer_next:  resq 1                 ; last id given out
children:    resb BUF_size          ; CHILD rows
deferred:    resb BUF_size          ; callback, context pairs
stop_flag:   resq 1
stop_code:   resq 1
events_buf:  resb EVENTS_MAX * 12

section .text

; epoll: in nothing  out eax = the epoll fd, made on first use; ends the program when the
; kernel refuses one
PRIV epoll
    mov rax, [epoll_fd]
    test rax, rax
    jz .make
    dec rax
    ret
.make:
    mov edi, 0o2000000              ; EPOLL_CLOEXEC
    SYSCALL SYS_epoll_create1
    JERR loop_broken
    lea rcx, [rax + 1]
    mov [epoll_fd], rcx
    ret

; loop_broken: in rax = -errno. Never returns.
PRIV loop_broken
    mov rdi, rax
    call err_report
    mov edi, 1
    jmp sys_exit

; fd_row: in edi = fd  out rax = its FDE; the table grows as needed. keeps rdi
PRIV fd_row
    push rdi
    mov eax, edi
    inc rax
    shl rax, 5                      ; FDE_size
    cmp rax, [fds + BUF.len]
    jbe .have
    push rax
    mov rdx, rax
    sub rdx, [fds + BUF.len]
    lea rdi, [fds]
    xor esi, esi
    sub rsp, 8
    call buf_fill
    add rsp, 8
    pop rax
.have:
    add rax, [fds + BUF.ptr]
    sub rax, FDE_size
    pop rdi
    ret
%if FDE_size != 32
%error "fd_row shifts by 5"
%endif

; loop_fd_add: watch a file descriptor (level-triggered). A row that is there is replaced.
; Regular files, which epoll refuses, count as always ready.
; in  edi = fd, esi = events (EPOLLIN 1, EPOLLOUT 4; errors and hangups always come),
;     rdx = callback(rdi = context, esi = events, edx = fd), rcx = context
; out rax = 0 / -errno
FUNC loop_fd_add
    push rbx
    push r12
    push r13
    push r14
    push r15
    mov r15d, edi
    mov r12d, esi
    mov r13, rdx
    mov r14, rcx
    test edi, edi
    js .bad
    call loop_fd_del                ; a stale row, if any
    mov edi, r15d
    call fd_row
    mov rbx, rax
    mov [rbx + FDE.events], r12d
    mov [rbx + FDE.ctx], r14
    inc dword [rbx + FDE.gen]
    mov esi, 1                      ; EPOLL_CTL_ADD
    call control
    cmp rax, -EPERM
    je .regular
    JERR .out
    mov [rbx + FDE.cb], r13
    xor eax, eax
.out:
    pop r15
    pop r14
    pop r13
    pop r12
    pop rbx
    ret
.regular:
    mov qword [rbx + FDE.always], 1
    mov [rbx + FDE.cb], r13
    test r12d, 5
    jz .paused
    inc qword [always_n]
.paused:
    xor eax, eax
    jmp .out
.bad:
    mov rax, -EBADF
    jmp .out

; control: epoll_ctl for r15d with the events and generation of the row rbx.
; in  esi = operation       out rax = 0 / -errno
PRIV control
    push rsi
    call epoll
    pop rsi
    sub rsp, 24
    mov ecx, [rbx + FDE.events]
    mov [rsp], ecx
    mov [rsp + 4], r15d
    mov ecx, [rbx + FDE.gen]
    mov [rsp + 8], ecx
    mov edi, eax
    mov edx, r15d
    mov r10, rsp
    SYSCALL SYS_epoll_ctl
    add rsp, 24
    ret

; loop_fd_mod: change the events of a watched file descriptor. 0 pauses it, except that
; errors and hangups still come.  in edi = fd, esi = events  out rax = 0 / -errno
FUNC loop_fd_mod
    push rbx
    push r15
    sub rsp, 8
    mov r15d, edi
    mov ebx, esi
    call row_of
    test rax, rax
    jz .bad
    xchg rbx, rax
    mov ecx, [rbx + FDE.events]
    mov [rbx + FDE.events], eax
    cmp qword [rbx + FDE.always], 0
    je .epoll
    xor edx, edx                    ; keep the count of files that are ready to use
    test ecx, 5
    setnz dl
    sub [always_n], rdx
    test eax, 5
    setnz dl
    add [always_n], rdx
    xor eax, eax
    jmp .out
.epoll:
    mov esi, 3                      ; EPOLL_CTL_MOD
    call control
.out:
    add rsp, 8
    pop r15
    pop rbx
    ret
.bad:
    mov rax, -ENOENT
    jmp .out

; row_of: in edi = fd  out rax = its row when it is watched, else 0
PRIV row_of
    mov eax, edi
    shl rax, 5
    cmp rax, [fds + BUF.len]
    jae .none
    add rax, [fds + BUF.ptr]
    cmp qword [rax + FDE.cb], 0
    je .none
    ret
.none:
    xor eax, eax
    ret

; loop_fd_del: stop watching. Call this before closing the fd. Events that were already
; collected for it are dropped.  in edi = fd  out rax = 0 / -ENOENT
FUNC loop_fd_del
    push rbx
    push r15
    sub rsp, 8
    mov r15d, edi
    call row_of
    test rax, rax
    jz .none
    mov rbx, rax
    mov qword [rbx + FDE.cb], 0
    cmp qword [rbx + FDE.always], 0
    je .epoll
    mov qword [rbx + FDE.always], 0
    test dword [rbx + FDE.events], 5
    jz .done
    dec qword [always_n]
    jmp .done
.epoll:
    mov esi, 2                      ; EPOLL_CTL_DEL; fails harmlessly on a closed fd
    call control
.done:
    xor eax, eax
.out:
    add rsp, 8
    pop r15
    pop rbx
    ret
.none:
    mov rax, -ENOENT
    jmp .out

; loop_timer_add: call a function once after a delay.
; in  rdi = milliseconds (0 = next round), rsi = callback(rdi = context, rsi = timer id),
;     rdx = context
; out rax = timer id (> 0)
FUNC loop_timer_add
    push rdx                        ; .id slot is filled below; the row is built on the stack
    push rsi
    push rdi
    call time_mono_ms
    pop rdi
    pop rsi
    pop rdx
    add rax, rdi
    jnc .due
    mov rax, -1
.due:
    inc qword [timer_next]
    push qword [timer_next]
    push rdx
    push rsi
    push rax
    lea rdi, [timers]
    mov rsi, rsp
    mov edx, TIMER_size
    sub rsp, 8
    call buf_append
    add rsp, 40
    mov rax, [timer_next]
    ret

; loop_timer_del: forget a timer. An id that fired or never was is ignored.
; in  rdi = timer id
FUNC loop_timer_del
    mov rcx, [timers + BUF.ptr]
    mov rdx, rcx
    add rdx, [timers + BUF.len]
.next:
    cmp rcx, rdx
    jae .out
    cmp [rcx + TIMER.id], rdi
    je .found
    add rcx, TIMER_size
    jmp .next
.found:
    mov qword [rcx + TIMER.cb], 0
.out:
    ret

; loop_defer: call a function in the next round, before waiting. Use it to leave a deep
; call chain or to finish something after the current callback.
; in  rdi = callback(rdi = context), rsi = context
FUNC loop_defer
    push rsi
    push rdi
    mov rsi, rsp
    lea rdi, [deferred]
    mov edx, 16
    sub rsp, 8
    call buf_append
    add rsp, 24
    ret

; loop_child_add: call a function when a child ends; the child is collected here, so do
; not wait for it elsewhere. It may already have ended.
; in  edi = pid, rsi = callback(rdi = context, esi = wait status, edx = pid), rdx = context
FUNC loop_child_add
    mov edi, edi
    push rdx
    push rsi
    push rdi
    mov rsi, rsp
    lea rdi, [children]
    mov edx, CHILD_size
    call buf_append
    add rsp, 24
    sub rsp, 8
    mov edi, SIGCHLD
    call watch_signal
    lea rdi, [check_children]       ; it may have ended before SIGCHLD was watched
    xor esi, esi
    call loop_defer
    add rsp, 8
    ret

; loop_child_del: forget a child without waiting for it.  in edi = pid
FUNC loop_child_del
    mov edi, edi
    mov rcx, [children + BUF.ptr]
    mov rdx, rcx
    add rdx, [children + BUF.len]
.next:
    cmp rcx, rdx
    jae .out
    cmp [rcx + CHILD.pid], rdi
    je .found
    add rcx, CHILD_size
    jmp .next
.found:
    mov qword [rcx + CHILD.pid], 0
.out:
    ret

; check_children: collect every watched child that has ended.
PRIV check_children
    push rbx
    push r12
    push r13
    push r14
    sub rsp, 8
    xor ebx, ebx
.next:
    cmp rbx, [children + BUF.len]
    jae .sweep
    mov r12, [children + BUF.ptr]   ; callbacks may move the table
    add r12, rbx
    add rbx, CHILD_size
    mov r13, [r12 + CHILD.pid]
    test r13, r13
    jz .next
    mov edi, r13d
    call proc_try_wait
    test rax, rax
    jz .next
    jns .ended
    xor edx, edx                    ; collected elsewhere: the status is lost
.ended:
    mov qword [r12 + CHILD.pid], 0
    mov rdi, [r12 + CHILD.ctx]
    mov esi, edx
    mov edx, r13d
    call [r12 + CHILD.cb]
    jmp .next
.sweep:                             ; close the gaps
    mov rcx, [children + BUF.ptr]
    mov rdx, rcx
    mov r8, rcx
    add r8, [children + BUF.len]
.row:
    cmp rcx, r8
    jae .done
    cmp qword [rcx + CHILD.pid], 0
    je .skip
    movdqu xmm0, [rcx]
    mov rax, [rcx + 16]
    movdqu [rdx], xmm0
    mov [rdx + 16], rax
    add rdx, CHILD_size
.skip:
    add rcx, CHILD_size
    jmp .row
.done:
    sub rdx, [children + BUF.ptr]
    mov [children + BUF.len], rdx
    add rsp, 8
    pop r14
    pop r13
    pop r12
    pop rbx
    ret

; loop_signal_add: call a function when a signal arrives, instead of its default action.
; in  edi = signal, rsi = callback(rdi = context, esi = signal), rdx = context
; out rax = 0 / -EINVAL
FUNC loop_signal_add
    cmp edi, 64
    ja .bad
    test edi, edi
    jz .bad
    mov eax, edi
    shl rax, 4
    lea rcx, [signal_cb]
    mov [rcx + rax], rsi
    mov [rcx + rax + 8], rdx
    sub rsp, 8
    call watch_signal
    add rsp, 8
    xor eax, eax
    ret
.bad:
    mov rax, -EINVAL
    ret

; loop_signal_del: give a signal its former meaning back.  in edi = signal
FUNC loop_signal_del
    cmp edi, 64
    ja .out
    push rdi
    mov eax, edi
    shl rax, 4
    lea rcx, [signal_cb]
    mov qword [rcx + rax], 0
    lea ecx, [rdi - 1]
    btr [signal_mask], rcx
    call signal_update
    pop rcx
    dec ecx
    mov eax, 1
    shl rax, cl
    push rax
    mov edi, 1                      ; SIG_UNBLOCK
    mov rsi, rsp
    xor edx, edx
    mov r10d, 8
    SYSCALL SYS_rt_sigprocmask
    pop rax
.out:
    ret

; watch_signal: block a signal and read it from the signalfd.  in edi = signal
PRIV watch_signal
    lea ecx, [rdi - 1]
    bts [signal_mask], rcx
    jc .out
    sub rsp, 8
    xor edi, edi                    ; SIG_BLOCK
    lea rsi, [signal_mask]
    xor edx, edx
    mov r10d, 8
    SYSCALL SYS_rt_sigprocmask
    call signal_update
    add rsp, 8
.out:
    ret

; signal_update: tell the signalfd about a new mask, making it on first use.
PRIV signal_update
    mov rdi, [signal_fd]
    dec rdi                         ; -1 makes a new one
    lea rsi, [signal_mask]
    mov edx, 8
    mov r10d, 0o2004000             ; SFD_CLOEXEC | SFD_NONBLOCK
    SYSCALL SYS_signalfd4
    JERR loop_broken
    cmp qword [signal_fd], 0
    jne .out
    lea rcx, [rax + 1]
    mov [signal_fd], rcx
    mov edi, eax
    mov esi, 1
    lea rdx, [signals_ready]
    xor ecx, ecx
    sub rsp, 8
    call loop_fd_add
    add rsp, 8
    JERR loop_broken
.out:
    ret

; signals_ready: the signalfd has something to read.
PRIV signals_ready
    push rbx
    sub rsp, 128                    ; struct signalfd_siginfo
.next:
    mov rdi, [signal_fd]
    dec edi
    mov rsi, rsp
    mov edx, 128
    call sys_read
    cmp rax, 128
    jne .out
    mov esi, [rsp]
    cmp esi, SIGCHLD
    jne .own
    call check_children
    mov esi, SIGCHLD
.own:
    mov eax, esi
    shl rax, 4
    lea rcx, [signal_cb]
    add rcx, rax
    mov rax, [rcx]
    test rax, rax
    jz .next
    mov rdi, [rcx + 8]
    call rax
    jmp .next
.out:
    add rsp, 128
    pop rbx
    ret

; loop_stop: make the innermost loop_run return after the current callback.
; in  rdi = the value it returns
FUNC loop_stop
    mov [stop_code], rdi
    mov qword [stop_flag], 1
    ret

; loop_run: handle events until loop_stop.  out rax = the value given to loop_stop
FUNC loop_run
    sub rsp, 8
.next:
    cmp qword [stop_flag], 0
    jne .out
    mov rdi, -1
    call loop_once
    jmp .next
.out:
    mov qword [stop_flag], 0
    mov rax, [stop_code]
    add rsp, 8
    ret

; loop_run_until: handle events until a qword is not 0, for a caller that needs an answer
; before it can go on. Other callbacks keep running, so guard against re-entry.
; in  rdi = address of the qword
; out rax = its value; 0 when loop_stop ended the wait (the outer loop_run still stops)
FUNC loop_run_until
    push rbx
    mov rbx, rdi
.next:
    mov rax, [rbx]
    test rax, rax
    jnz .out
    cmp qword [stop_flag], 0
    jne .out
    mov rdi, -1
    call loop_once
    jmp .next
.out:
    pop rbx
    ret

; loop_once: one round: deferred calls, then wait for events, then due timers. A round that
; ran a deferred call only polls: its caller may be waiting for what that call did.
; in  rdi = longest wait in milliseconds, -1 for no limit
FUNC loop_once
    ENTER 16
    mov r12, rdi
    ; deferred calls: as many as there are now, so that one that defers itself again does
    ; not keep the loop here. Each is taken off the queue before it runs, which lets a
    ; nested loop go on with the rest.
    mov rbx, [deferred + BUF.len]
    mov r15, rbx                    ; what ran may be what the caller waits for
.deferred:
    cmp qword [stop_flag], 0
    jne .out
    test rbx, rbx
    jz .timeout
    cmp qword [deferred + BUF.len], 0
    je .timeout
    sub rbx, 16
    mov rcx, [deferred + BUF.ptr]
    mov r13, [rcx]
    mov r14, [rcx + 8]
    lea rdi, [deferred]
    mov esi, 16
    call buf_consume
    mov rdi, r14
    call r13
    jmp .deferred
.timeout:
    test r15, r15
    jnz .no_wait
    cmp qword [always_n], 0
    jne .no_wait
    cmp qword [deferred + BUF.len], 0
    jne .no_wait
    mov rbx, -1                     ; soonest due time
    mov rcx, [timers + BUF.ptr]
    mov rdx, rcx
    add rdx, [timers + BUF.len]
.timer:
    cmp rcx, rdx
    jae .timer_done
    cmp qword [rcx + TIMER.cb], 0
    je .timer_next
    mov rax, [rcx + TIMER.due]
    cmp rax, rbx
    cmovb rbx, rax
.timer_next:
    add rcx, TIMER_size
    jmp .timer
.timer_done:
    cmp rbx, -1
    je .wait
    call time_mono_ms
    sub rbx, rax
    jbe .no_wait
    cmp r12, rbx                    ; -1 is the largest unsigned value
    cmova r12, rbx
    jmp .wait
.no_wait:
    xor r12d, r12d
.wait:
    mov eax, 0x7fffffff
    cmp r12, rax
    jb .milliseconds
    cmp r12, -1
    cmovne r12, rax
.milliseconds:
    call epoll
    mov edi, eax
    lea rsi, [events_buf]
    mov edx, EVENTS_MAX
    mov r10d, r12d
    SYSCALL SYS_epoll_wait
    test rax, rax
    js .no_events
    ; copy the events, so that a nested loop can use the buffer
    lea r13, [rax + rax * 2]
    shl r13, 2                      ; 12 bytes each
    lea rax, [r13 + 15]
    and rax, -16
    sub rsp, rax
    mov rdi, rsp
    lea rsi, [events_buf]
    mov rcx, r13
    rep movsb
    mov r14, rsp
    add r13, rsp
.event:
    cmp r14, r13
    jae .no_events
    mov edi, [r14 + 4]
    call row_of
    test rax, rax
    jz .event_next
    mov ecx, [rax + FDE.gen]
    cmp ecx, [r14 + 8]
    jne .event_next                 ; an event of the fd's former owner
    mov rdi, [rax + FDE.ctx]
    mov esi, [r14]
    mov edx, [r14 + 4]
    call [rax + FDE.cb]
    cmp qword [stop_flag], 0
    jne .out
.event_next:
    add r14, 12
    jmp .event
.no_events:
    cmp qword [always_n], 0
    je .due
    xor ebx, ebx
.always:
    mov rax, rbx
    shl rax, 5
    cmp rax, [fds + BUF.len]
    jae .due
    add rax, [fds + BUF.ptr]
    cmp qword [rax + FDE.always], 0
    je .always_next
    mov esi, [rax + FDE.events]
    and esi, 5                      ; EPOLLIN | EPOLLOUT
    jz .always_next
    mov rdi, [rax + FDE.ctx]
    mov edx, ebx
    call [rax + FDE.cb]
    cmp qword [stop_flag], 0
    jne .out
.always_next:
    inc rbx
    jmp .always
.due:
    cmp qword [timers + BUF.len], 0
    je .out
    call time_mono_ms
    mov r13, rax
    mov r14, [timer_next]           ; timers added from here on wait for the next round
    xor ebx, ebx
.fire:
    cmp rbx, [timers + BUF.len]
    jae .sweep
    mov rcx, [timers + BUF.ptr]
    add rcx, rbx
    add rbx, TIMER_size
    mov rax, [rcx + TIMER.cb]
    test rax, rax
    jz .fire
    cmp [rcx + TIMER.due], r13
    ja .fire
    mov rsi, [rcx + TIMER.id]
    cmp rsi, r14
    ja .fire
    mov qword [rcx + TIMER.cb], 0
    mov rdi, [rcx + TIMER.ctx]
    call rax
    cmp qword [stop_flag], 0
    je .fire
.sweep:
    mov rcx, [timers + BUF.ptr]
    mov rdx, rcx
    mov r8, rcx
    add r8, [timers + BUF.len]
.row:
    cmp rcx, r8
    jae .swept
    cmp qword [rcx + TIMER.cb], 0
    je .skip
    movdqu xmm0, [rcx]
    movdqu xmm1, [rcx + 16]
    movdqu [rdx], xmm0
    movdqu [rdx + 16], xmm1
    add rdx, TIMER_size
.skip:
    add rcx, TIMER_size
    jmp .row
.swept:
    sub rdx, [timers + BUF.ptr]
    mov [timers + BUF.len], rdx
.out:
    LEAVE
