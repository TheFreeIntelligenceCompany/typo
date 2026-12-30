; Module "agents": background shells (background_shells.rs). Each runs in its own process
; group with a pipe per stream, read on the event loop into a bounded list of lines.
%include "src/agents.inc"

MAX_LINES_KEPT equ 2000
MAX_LINE       equ 16 * 1024
MAX_HELD       equ 1024 * 1024
MAX_RETURN     equ 50 * 1024
TICK_MS        equ 80
SIG_TERM       equ 15
SIG_KILL       equ 9

; one pending `wait` action
struc SHW
    .next    resq 1
    .sh      resq 1
    .call    resq 1
    .deadline resq 1
    .tail    resq 1
    .cancel  resq 1
endstruc

section .bss
alignb 8
sh_list:    resq 1                  ; newest first
sh_next:    resq 1                  ; last number given
sh_waits:   resq 1
sh_timer:   resq 1                  ; armed timer id or 0
sh_exit_on: resq 1
sh_out:     resb BUF_size           ; scratch for results
sh_chunk:   resb 32768

section .text

; sh_spawn: start a command in the background.
; in  rdi = TOOLCALL*, rsi, rdx = command, rcx, r8 = label (rcx = 0: from the command),
;     r9 = timeout in ms or 0
; out rax = SH* / negative
FUNC sh_spawn
    ENTER SPAWN_size + 64
    %define spawn  L(0)
    %define label  L(SPAWN_size)
    %define llen   L(SPAWN_size + 8)
    %define tmo    L(SPAWN_size + 16)
    mov r12, rdi
    mov r13, rsi
    mov r14, rdx
    mov [label], rcx
    mov [llen], r8
    mov [tmo], r9
    lea rdi, [spawn]
    mov esi, SPAWN_size
    call mem_zero
    mov rdi, r12
    mov rsi, r13
    mov rdx, r14
    lea rcx, [spawn]
    call tool_bash_prepare
    test rax, rax
    js .out
    mov qword [spawn + SPAWN.flags], SP_PIPE_OUT | SP_PIPE_ERR | SP_NULL_IN | SP_GROUP | SP_LISTED | SP_NONBLOCK
    lea rdi, [spawn]
    call proc_spawn
    test rax, rax
    js .spawn_failed
    lea rdi, [arena_perm]
    mov esi, SH_size
    call arena_zalloc
    mov rbx, rax
    mov rax, [spawn + SPAWN.pid]
    mov [rbx + SH.pid], rax
    mov rax, [spawn + SPAWN.out_fd]
    mov [rbx + SH.fd], rax
    mov rax, [spawn + SPAWN.err_fd]
    mov [rbx + SH.fd + 8], rax
    inc qword [sh_next]
    mov rax, [sh_next]
    mov [rbx + SH.num], rax
    lea rdi, [arena_perm]
    mov rsi, r13
    mov rdx, r14
    call arena_dup
    mov [rbx + SH.cmd], rax
    mov [rbx + SH.cmd + 8], rdx
    ; the label: the given one, trimmed, or the first line of the command
    mov rdi, [label]
    test rdi, rdi
    jz .default
    mov rsi, [llen]
    call str_trim
    test rdx, rdx
    jnz .have_label
.default:
    mov rdi, r13
    mov rsi, r14
    mov dl, 10
    call str_find_byte
    mov rsi, r14
    test rax, rax
    cmovns rsi, rax
    mov rdi, r13
    call str_trim
    mov r15, rax
    mov r13, rdx
    mov rdi, rax
    mov rsi, rdx
    call utf8_count
    mov r14, rax
    ; the first 48 characters
    xor ecx, ecx
    xor edx, edx
.count:
    cmp rcx, r13
    jae .counted
    mov al, [r15 + rcx]
    and al, 0xc0
    cmp al, 0x80
    je .cont
    cmp edx, 48
    je .counted
    inc edx
.cont:
    inc rcx
    jmp .count
.counted:
    mov r13, rcx
    mov qword [sh_out + BUF.len], 0
    lea rdi, [sh_out]
    mov rsi, r15
    mov rdx, r13
    call buf_append
    cmp r14, 48
    jbe .short
    lea rdi, [sh_out]
    LSTR rsi, rdx, "…"
    call buf_append
.short:
    cmp qword [sh_out + BUF.len], 0
    jne .made
    lea rdi, [sh_out]
    LSTR rsi, rdx, "Background command"
    call buf_append
.made:
    mov rax, [sh_out + BUF.ptr]
    mov rdx, [sh_out + BUF.len]
.have_label:
    mov rsi, rax
    lea rdi, [arena_perm]
    call arena_dup
    mov rdi, rax
    mov rsi, rdx
    call sh_clean                   ; in place: it only shortens
    mov [rbx + SH.label], rax
    mov [rbx + SH.label + 8], rdx
    call time_mono_ms
    mov [rbx + SH.start], rax
    mov rcx, [tmo]
    mov [rbx + SH.timeout], rcx
    test rcx, rcx
    jz .no_deadline
    add rax, rcx
    mov [rbx + SH.deadline], rax
.no_deadline:
    mov rax, [sh_list]
    mov [rbx + SH.next], rax
    mov [sh_list], rbx
    xor r13d, r13d
.watch:
    mov rdi, [rbx + SH.fd + r13 * 8]
    mov esi, 1
    lea rdx, [sh_on_fd]
    mov rcx, rbx
    call loop_fd_add
    inc r13d
    cmp r13d, 2
    jb .watch
    cmp qword [sh_exit_on], 0
    jne .hooked
    mov qword [sh_exit_on], 1
    lea rdi, [sh_at_exit]
    call exit_add
.hooked:
    call sh_arm
    mov rax, rbx
    jmp .out
.spawn_failed:
    mov rdi, rax
    call err_text
    ERRF "Failed to spawn background shell: %s", rax, rdx
.out:
    LEAVE
    %undef spawn
    %undef label
    %undef llen
    %undef tmo

; sh_clean: drop escape sequences and control characters (tab stays), in place.
; in  rdi, rsi = UTF-8     out rax = rdi, rdx = new length
FUNC sh_clean
    mov r8, rdi                     ; read
    mov r9, rdi                     ; write
    lea r10, [rdi + rsi]
    mov r11, rdi
.next:
    cmp r8, r10
    jae .done
    movzx eax, byte [r8]
    inc r8
    cmp al, 27
    je .esc
    cmp al, 0xc2
    je .c1
    cmp al, 9
    je .keep
    cmp al, 32
    jb .next
    cmp al, 127
    je .next
.keep:
    mov [r9], al
    inc r9
    jmp .next
.c1:                                ; U+0080..U+009F are C2 80..9F
    cmp r8, r10
    jae .keep
    movzx ecx, byte [r8]
    cmp cl, 0xa0
    jae .keep
    inc r8
    cmp cl, 0x9b
    je .csi
    cmp cl, 0x90
    je .string
    cmp cl, 0x98
    je .string
    cmp cl, 0x9d
    jae .string                     ; 9D..9F (cl < A0)
    jmp .next
.esc:
    cmp r8, r10
    jae .next
    mov al, [r8]
    cmp al, '['
    je .esc_csi
    cmp al, ']'
    je .esc_str
    cmp al, 'P'
    je .esc_str
    cmp al, 'X'
    je .esc_str
    cmp al, '^'
    je .esc_str
    cmp al, '_'
    je .esc_str
.inter:                             ; a short sequence such as ESC = or ESC ( B
    cmp r8, r10
    jae .next
    mov al, [r8]
    sub al, ' '
    cmp al, '/' - ' '
    ja .final
    inc r8
    jmp .inter
.final:
    mov al, [r8]
    sub al, '0'
    cmp al, '~' - '0'
    ja .next
    inc r8
    jmp .next
.esc_csi:
    inc r8
.csi:
    cmp r8, r10
    jae .next
    mov al, [r8]
    inc r8
    sub al, '@'
    cmp al, '~' - '@'
    ja .csi
    jmp .next
.esc_str:
    inc r8
.string:                            ; up to BEL, ST (C2 9C) or ESC \
    cmp r8, r10
    jae .next
    mov al, [r8]
    inc r8
    cmp al, 7
    je .next
    cmp r8, r10
    jae .next
    cmp al, 0xc2
    jne .not_st
    cmp byte [r8], 0x9c
    je .skip_one
.not_st:
    cmp al, 27
    jne .string
    cmp byte [r8], '\'
    jne .string
.skip_one:
    inc r8
    jmp .next
.done:
    mov rax, r11
    mov rdx, r9
    sub rdx, r11
    ret

; sh_push: one finished line of stream r13 of shell rbx: cut, made valid, cleaned, kept.
PRIV sh_push
    ENTER 48
    %define tmp  L(0)               ; BUF
    %define drop L(24)
    lea rdi, [tmp]
    mov esi, BUF_size
    call mem_zero
    imul r14, r13, BUF_size
    lea r14, [rbx + SH.part + r14]
    xor r15d, r15d                  ; where the kept part starts
    mov rax, [r14 + BUF.len]
    sub rax, MAX_LINE
    jbe .start
    mov r15, rax
.start:
    ; do not begin inside a character
    mov rax, r15
    or rax, [rbx + SH.cut + r13 * 8]
    jz .text
    mov rcx, 3
.skip:
    cmp r15, [r14 + BUF.len]
    jae .text
    mov rax, [r14 + BUF.ptr]
    mov al, [rax + r15]
    and al, 0xc0
    cmp al, 0x80
    jne .text
    inc r15
    dec rcx
    jnz .skip
.text:
    mov rax, [rbx + SH.cut + r13 * 8]
    add rax, r15
    mov [drop], rax
    test rax, rax
    jz .body
    lea r12, [tmp]
    BFMT r12, "[… %u bytes cut] ", qword [drop]
.body:
    mov rsi, [r14 + BUF.ptr]
    add rsi, r15
    mov rdx, [r14 + BUF.len]
    sub rdx, r15
    lea rdi, [tmp]
    call utf8_lossy
    mov rdi, [tmp + BUF.ptr]
    mov rsi, [tmp + BUF.len]
    call sh_clean
    mov r15, rdx
    lea rdi, [rbx + SH.lines]
    mov rsi, rax
    call buf_append
    lea rdi, [rbx + SH.lines]
    mov esi, 10
    call buf_byte
    inc qword [rbx + SH.nlines]
    inc qword [rbx + SH.total]
    mov qword [r14 + BUF.len], 0
    mov qword [rbx + SH.cut + r13 * 8], 0
.trim:
    cmp qword [rbx + SH.nlines], MAX_LINES_KEPT
    ja .drop
    mov rax, [rbx + SH.lines + BUF.len]
    sub rax, [rbx + SH.head]
    sub rax, [rbx + SH.nlines]
    cmp rax, MAX_HELD
    jbe .compact
.drop:
    mov rdi, [rbx + SH.lines + BUF.ptr]
    add rdi, [rbx + SH.head]
    mov rsi, [rbx + SH.lines + BUF.len]
    sub rsi, [rbx + SH.head]
    mov dl, 10
    call str_find_byte
    inc rax
    add [rbx + SH.head], rax
    dec qword [rbx + SH.nlines]
    jmp .trim
.compact:
    mov rsi, [rbx + SH.head]
    cmp rsi, MAX_HELD
    jb .done
    lea rdi, [rbx + SH.lines]
    call buf_consume
    mov qword [rbx + SH.head], 0
.done:
    lea rdi, [tmp]
    call buf_free
    LEAVE
    %undef tmp
    %undef drop

; sh_feed: bytes of stream r13 of shell rbx.  in r14 = bytes, r15 = count
PRIV sh_feed
    ENTER
    imul rax, r13, BUF_size
    lea r12, [rbx + SH.part + rax]
.next:
    test r15, r15
    jz .out
    mov rdi, r14
    mov rsi, r15
    mov dl, 10
    call str_find_byte
    mov rcx, r15
    test rax, rax
    js .add
    mov rcx, rax
.add:
    push rcx
    push rax
    mov rdi, r12
    mov rsi, r14
    mov rdx, rcx
    call buf_append
    mov rax, [r12 + BUF.len]
    cmp rax, 2 * MAX_LINE
    jbe .short
    sub rax, MAX_LINE
    add [rbx + SH.cut + r13 * 8], rax
    mov rdi, r12
    mov rsi, rax
    call buf_consume
.short:
    pop rax
    pop rcx
    add r14, rcx
    sub r15, rcx
    test rax, rax
    js .next
    inc r14
    dec r15
    call sh_push
    jmp .next
.out:
    LEAVE

; sh_read: read what stream r13 of shell rbx holds; at its end the last line is kept and
; the pipe closed.
PRIV sh_read
    push r14
    push r15
    sub rsp, 8
.more:
    mov rdi, [rbx + SH.fd + r13 * 8]
    cmp rdi, 0
    jl .out
    lea rsi, [sh_chunk]
    mov edx, 32768
    call sys_read
    cmp rax, -11                    ; EAGAIN: no more for now
    je .out
    test rax, rax
    jle .end
    lea r14, [sh_chunk]
    mov r15, rax
    call sh_feed
    ; one chunk a round, so that a fast writer does not hold the loop
    jmp .out
.end:
    call sh_close
.out:
    add rsp, 8
    pop r15
    pop r14
    ret

; sh_close: keep an unfinished last line and close stream r13 of shell rbx
PRIV sh_close
    sub rsp, 8
    mov rdi, [rbx + SH.fd + r13 * 8]
    cmp rdi, 0
    jl .out
    imul rax, r13, BUF_size
    cmp qword [rbx + SH.part + rax + BUF.len], 0
    je .closed
    call sh_push
.closed:
    mov rdi, [rbx + SH.fd + r13 * 8]
    call loop_fd_del
    mov rdi, [rbx + SH.fd + r13 * 8]
    call sys_close
    mov qword [rbx + SH.fd + r13 * 8], -1
.out:
    add rsp, 8
    ret

; loop callback: in rdi = SH*, edx = fd
PRIV sh_on_fd
    push rbx
    push r13
    sub rsp, 8
    mov rbx, rdi
    xor r13d, r13d
    cmp edx, [rbx + SH.fd]
    je .read
    inc r13d
.read:
    call sh_read
    call sh_arm
    add rsp, 8
    pop r13
    pop rbx
    ret

PRIV sh_arm
    cmp qword [sh_timer], 0
    jne .out
    sub rsp, 8
    mov edi, TICK_MS
    lea rsi, [sh_tick]
    xor edx, edx
    call loop_timer_add
    mov [sh_timer], rax
    add rsp, 8
.out:
    ret

; sh_end_group: TERM, a moment, KILL, and collect the shell (rbx)
PRIV sh_end_group
    sub rsp, 8
    cmp qword [rbx + SH.pid], 0
    je .out
    mov edi, [rbx + SH.pid]
    mov esi, SIG_TERM
    call proc_kill_group
    mov edi, 50
    call time_sleep_ms
    mov edi, [rbx + SH.pid]
    mov esi, SIG_KILL
    call proc_kill_group
    mov edi, [rbx + SH.pid]
    call proc_wait
    mov qword [rbx + SH.pid], 0
.out:
    add rsp, 8
    ret

; sh_finish: rbx ends with status edi
PRIV sh_finish
    push rbx
    mov [rbx + SH.status], rdi
    call time_mono_ms
    mov [rbx + SH.end], rax
    pop rbx
    ret

; sh_kill: stop a running shell (rbx), keeping what it had written. edi = new status
PRIV sh_kill
    push r12
    push r13
    push r14
    mov r12, rdi
    call sh_end_group
    xor r13d, r13d
.drain:
    mov r14d, 64                    ; what is still in the pipe; a detached child may go on
.again:
    call sh_read
    dec r14d
    jz .close
    cmp qword [rbx + SH.fd + r13 * 8], 0
    jge .again
.close:
    call sh_close
    inc r13d
    cmp r13d, 2
    jb .drain
    mov rdi, r12
    call sh_finish
    pop r14
    pop r13
    pop r12
    ret

; timer: deadlines, ends and pending waits
PRIV sh_tick
    ENTER
    mov qword [sh_timer], 0
    xor r12d, r12d                  ; anything still to watch
    mov rbx, [sh_list]
.next:
    test rbx, rbx
    jz .waits
    cmp qword [rbx + SH.status], SH_RUNNING
    jne .step
    cmp qword [rbx + SH.deadline], 0
    je .alive
    call time_mono_ms
    cmp rax, [rbx + SH.deadline]
    jb .alive
    mov edi, SH_FAILED
    call sh_kill
    jmp .step
.alive:
    ; while the output is held the shell stays unreaped, so that stop reaches the group
    mov rax, [rbx + SH.fd]
    and rax, [rbx + SH.fd + 8]
    cmp rax, -1
    jne .busy
    mov edi, [rbx + SH.pid]
    call proc_try_wait
    cmp rax, 0
    je .busy
    jl .lost
    mov edi, edx
    call proc_exit_code
    mov [rbx + SH.code], rax
.lost:
    mov qword [rbx + SH.pid], 0
    mov edi, SH_EXITED
    call sh_finish
    jmp .step
.busy:
    mov r12d, 1
.step:
    mov rbx, [rbx + SH.next]
    jmp .next
.waits:
    lea r13, [sh_waits]             ; link to the current one
.wait:
    mov r14, [r13]
    test r14, r14
    jz .armed
    mov rbx, [r14 + SHW.sh]
    cmp qword [rbx + SH.status], SH_RUNNING
    jne .ready
    cmp qword [r14 + SHW.cancel], 0
    jne .ready
    call time_mono_ms
    cmp rax, [r14 + SHW.deadline]
    jae .ready
    mov r12d, 1
    lea r13, [r14 + SHW.next]
    jmp .wait
.ready:
    mov rax, [r14 + SHW.next]
    mov [r13], rax
    mov rdi, r14
    call sh_wait_done
    jmp .wait                       ; done may have changed the list
.armed:
    test r12d, r12d
    jz .out
    call sh_arm
.out:
    LEAVE

; ---- words ----

; sh_status: append the status label of rbx to the BUF r12
PRIV sh_status
    sub rsp, 8
    mov rax, [rbx + SH.status]
    cmp rax, SH_EXITED
    je .exited
    cmp rax, SH_STOPPED
    je .stopped
    cmp rax, SH_FAILED
    je .failed
    LSTR rsi, rdx, "running"
    jmp .put
.stopped:
    LSTR rsi, rdx, "stopped"
    jmp .put
.failed:
    mov rax, [rbx + SH.timeout]
    xor edx, edx
    mov ecx, 1000
    div rcx
    mov r8, rax
    mov r9, rdx
    BFMT r12, "failed (timed out after %u.%03us)", r8, r9
    jmp .out
.exited:
    cmp qword [rbx + SH.code], 0
    jne .code
    LSTR rsi, rdx, "done (exit 0)"
    jmp .put
.code:
    BFMT r12, "exited (%d)", qword [rbx + SH.code]
    jmp .out
.put:
    mov rdi, r12
    call buf_append
.out:
    add rsp, 8
    ret

; sh_runtime: append "10s", "7m 21s" or "1h 04m" for rbx to the BUF r12
PRIV sh_runtime
    push r13
    push r14
    push r15
    mov r13, [rbx + SH.end]
    cmp qword [rbx + SH.status], SH_RUNNING
    jne .ended
    call time_mono_ms
    mov r13, rax
.ended:
    mov rax, r13
    sub rax, [rbx + SH.start]
    xor edx, edx
    mov ecx, 1000
    div rcx
    cmp rax, 60
    jae .min
    mov r13, rax
    BFMT r12, "%us", r13
    jmp .out
.min:
    xor edx, edx
    mov ecx, 60
    div rcx
    mov r13, rax                    ; minutes
    mov r14, rdx                    ; seconds
    cmp rax, 60
    jae .hour
    BFMT r12, "%um %02us", r13, r14
    jmp .out
.hour:
    xor edx, edx
    div rcx
    mov r13, rax
    mov r14, rdx
    BFMT r12, "%uh %02um", r13, r14
.out:
    pop r15
    pop r14
    pop r13
    ret

; sh_detail: the text of status and wait into the BUF r12.  in rbx = SH*, rdi = lines asked
PRIV sh_detail
    ENTER 32
    %define shown L(0)
    %define from  L(8)
    ; clamp 1..200
    mov r13, rdi
    mov eax, 1
    test r13, r13
    cmovz r13, rax
    mov eax, 200
    cmp r13, rax
    cmova r13, rax
    BFMT r12, "Shell sh-%u (%s) — status: ", qword [rbx + SH.num], qword [rbx + SH.label], qword [rbx + SH.label + 8]
    call sh_status
    mov rdi, r12
    LSTR rsi, rdx, " · elapsed: "
    call buf_append
    call sh_runtime
    BFMT r12, ` · total lines: %u\nCommand: %s\n\nLast `, qword [rbx + SH.total], qword [rbx + SH.cmd], qword [rbx + SH.cmd + 8]
    ; skip all but the last r13 lines
    mov r14, [rbx + SH.lines + BUF.ptr]
    add r14, [rbx + SH.head]
    mov r15, [rbx + SH.lines + BUF.len]
    sub r15, [rbx + SH.head]        ; bytes, the last newline included
    mov rax, [rbx + SH.nlines]
    mov rcx, rax
    cmp rax, r13
    cmova rcx, r13
    mov [shown], rcx
    sub rax, rcx
    mov r13, rax                    ; lines to skip
.skip:
    test r13, r13
    jz .skipped
    mov rdi, r14
    mov rsi, r15
    mov dl, 10
    call str_find_byte
    inc rax
    add r14, rax
    sub r15, rax
    dec r13
    jmp .skip
.skipped:
    xor r13d, r13d                  ; cut
    test r15, r15
    jz .head
    dec r15                         ; no newline after the last line
    cmp r15, MAX_RETURN
    jbe .head
    mov r13d, 1
    mov rax, r15
    sub rax, MAX_RETURN
.boundary:
    mov cl, [r14 + rax]
    and cl, 0xc0
    cmp cl, 0x80
    jne .at
    inc rax
    jmp .boundary
.at:
    add r14, rax
    sub r15, rax
    ; start at a whole line unless the last one alone is too long
    mov rdi, r14
    mov rsi, r15
    mov dl, 10
    call str_find_byte
    test rax, rax
    js .recount
    inc rax
    add r14, rax
    sub r15, rax
.recount:
    mov eax, 1
    xor ecx, ecx
.lines:
    cmp rcx, r15
    jae .counted
    cmp byte [r14 + rcx], 10
    jne .no
    inc rax
.no:
    inc rcx
    jmp .lines
.counted:
    mov [shown], rax
.head:
    BFMT r12, `%u line(s):\n`, qword [shown]
    test r13, r13
    jz .tail
    mov rdi, r12
    LSTR rsi, rdx, `[Output cut to the last 50.0KB]\n`
    call buf_append
.tail:
    cmp qword [rbx + SH.nlines], 0
    jne .body
    LSTR r14, r15, "(no output yet)"
.body:
    mov rdi, r12
    mov rsi, r14
    mov rdx, r15
    call buf_append
    LEAVE
    %undef shown
    %undef from

; sh_reply: finish a call with the text in sh_out and {shellId, status}.
; in  rbx = SH*, r15 = TOOLCALL*       out rax = result node
PRIV sh_reply
    ENTER 32
    mov r12, [r15 + TOOLCALL.arena]
    mov rdi, r12
    mov rsi, [sh_out + BUF.ptr]
    mov rdx, [sh_out + BUF.len]
    call ag_result                  ; rax = result, rdx = details
    mov r13, rax
    mov r14, rdx
    call sh_id_member
    mov qword [sh_out + BUF.len], 0
    push r12
    lea r12, [sh_out]
    call sh_status
    pop r12
    mov rdi, r12
    mov rsi, [sh_out + BUF.ptr]
    mov rdx, [sh_out + BUF.len]
    call arena_dup
    mov [L(0)], rax
    mov [L(8)], rdx
    JSETS r12, r14, "status", [L(0)], [L(8)]
    mov rax, r13
    LEAVE

; sh_id_member: r14.shellId = "sh-N" of rbx, in the arena r12
PRIV sh_id_member
    ENTER 32
    lea rdi, [L(0)]
    mov esi, BUF_size
    call mem_zero
    lea r13, [L(0)]
    BFMT r13, "sh-%u", qword [rbx + SH.num]
    mov rdi, r12
    mov rsi, [L(0)]
    mov rdx, [L(8)]
    call arena_dup
    mov r13, rax
    mov r15, rdx
    lea rdi, [L(0)]
    call buf_free
    JSETS r12, r14, "shellId", r13, r15
    LEAVE

; sh_find: in rdi, rsi = "sh-N"      out rax = SH* or 0
PRIV sh_find
    push rbx
    cmp rsi, 4
    jb .no
    cmp word [rdi], "sh"
    jne .no
    cmp byte [rdi + 2], '-'
    jne .no
    add rdi, 3
    sub rsi, 3
    cmp byte [rdi], '0'
    je .no
    call str_to_u64
    test edx, edx
    jz .no
    mov rbx, [sh_list]
.next:
    test rbx, rbx
    jz .out
    cmp [rbx + SH.num], rax
    je .out
    mov rbx, [rbx + SH.next]
    jmp .next
.no:
    xor ebx, ebx
.out:
    mov rax, rbx
    pop rbx
    ret

; sh_started_result: the answer of a started command.
; in  rdi = TOOLCALL*, rsi = SH*, edx = 1 for bash with background: true
; out rax = result node
FUNC sh_started_result
    ENTER 16
    mov r15, rdi
    mov rbx, rsi
    mov r13d, edx
    mov qword [sh_out + BUF.len], 0
    lea r12, [sh_out]
    BFMT r12, "Started background command sh-%u (%s) — status: running. ", qword [rbx + SH.num], qword [rbx + SH.label], qword [rbx + SH.label + 8]
    test r13d, r13d
    jz .tool
    BFMT r12, "If you have the background_shell tool, read its output, wait for it or stop it with id sh-%u.", qword [rbx + SH.num]
    jmp .made
.tool:
    BFMT r12, `The user can inspect it with /shells.\n(Note for the assistant only, do not repeat it: carry on with other work; this tool's status, wait and stop actions take id sh-%u.)`, qword [rbx + SH.num]
.made:
    mov r12, [r15 + TOOLCALL.arena]
    mov rdi, r12
    mov rsi, [sh_out + BUF.ptr]
    mov rdx, [sh_out + BUF.len]
    call ag_result
    mov [L(0)], rax
    mov r14, rdx
    call sh_id_member
    JSETS r12, r14, "label", [rbx + SH.label], [rbx + SH.label + 8]
    test r13d, r13d
    jz .status
    JSETB r12, r14, "background", 1
    jmp .done
.status:
    LSTR r8, r9, "running"
    JSETS r12, r14, "status", r8, r9
.done:
    mov rax, [L(0)]
    LEAVE

; ---- the tool ----

; sh_tool: the background_shell tool.  in rdi = TOOLCALL*
; out rax = handle of a pending wait, 0 when .done was called, or -E_MSG
FUNC sh_tool
    ENTER 64
    mov r15, rdi
    mov rdi, [r15 + TOOLCALL.args]
    LSTR rsi, rdx, "action"
    call ag_arg_str
    mov r12, rax
    mov r13, rdx
    ; lower case
    mov rdi, [r15 + TOOLCALL.arena]
    mov rsi, rax
    call arena_dup
    mov r12, rax
    xor ecx, ecx
.lower:
    cmp rcx, r13
    jae .lowered
    mov al, [r12 + rcx]
    sub al, 'A'
    cmp al, 25
    ja .next_ch
    add byte [r12 + rcx], 32
.next_ch:
    inc rcx
    jmp .lower
.lowered:
    STREQ r12, r13, "start"
    jnz .start
    STREQ r12, r13, "list"
    jnz .list
    STREQ r12, r13, "status"
    jnz .status
    STREQ r12, r13, "wait"
    jnz .wait
    STREQ r12, r13, "stop"
    jnz .stop
    ERRF "Unknown background_shell action `%s` (expected start, list, status, wait, or stop)", r12, r13
    jmp .out

.start:
    mov rdi, [r15 + TOOLCALL.args]
    LSTR rsi, rdx, "command"
    call ag_arg_str
    test rdx, rdx
    jz .no_command
    mov r12, rax
    mov r13, rdx
    JSTR [r15 + TOOLCALL.args], "label"
    mov rcx, rax
    mov r8, rdx
    mov rdi, r15
    mov rsi, r12
    mov rdx, r13
    xor r9d, r9d
    call sh_spawn
    test rax, rax
    js .out
    mov rdi, r15
    mov rsi, rax
    xor edx, edx
    call sh_started_result
    jmp .done
.no_command:
    ERRF 'background_shell(action: "start") requires a non-empty `command`'
    jmp .out

.list:
    mov qword [sh_out + BUF.len], 0
    lea r12, [sh_out]
    xor r14d, r14d
    mov rbx, [sh_list]
.count:
    test rbx, rbx
    jz .counted
    inc r14
    mov rbx, [rbx + SH.next]
    jmp .count
.counted:
    test r14, r14
    jnz .some
    mov rdi, r12
    LSTR rsi, rdx, "No background commands have been started in this session."
    call buf_append
    jmp .listed
.some:
    BFMT r12, `Background commands (%u):\n`, r14
    mov rbx, [sh_list]
.row:
    test rbx, rbx
    jz .listed
    BFMT r12, "- sh-%u [", qword [rbx + SH.num]
    call sh_status
    BFMT r12, "] %s (", qword [rbx + SH.label], qword [rbx + SH.label + 8]
    call sh_runtime
    BFMT r12, `) · %u lines — %s\n`, qword [rbx + SH.total], qword [rbx + SH.cmd], qword [rbx + SH.cmd + 8]
    mov rbx, [rbx + SH.next]
    jmp .row
.listed:
    mov rdi, [r15 + TOOLCALL.arena]
    mov rsi, [sh_out + BUF.ptr]
    mov rdx, [sh_out + BUF.len]
    call ag_result
    mov r13, rax
    JSETI [r15 + TOOLCALL.arena], rdx, "count", r14
    mov rax, r13
    jmp .done

.status:
    LSTR r12, r13, "status"
    mov r14d, 40
    call .lookup
    test rax, rax
    js .out
    mov qword [sh_out + BUF.len], 0
    lea r12, [sh_out]
    mov rdi, r14
    call sh_detail
    call sh_reply
    jmp .done

.wait:
    LSTR r12, r13, "wait"
    mov r14d, 60
    call .lookup
    test rax, rax
    js .out
    mov rdi, [r15 + TOOLCALL.args]
    LSTR rsi, rdx, "timeout_secs"
    mov ecx, 60
    call ag_arg_u64
    mov ecx, 1
    test rax, rax
    cmovz rax, rcx
    mov ecx, 600
    cmp rax, rcx
    cmova rax, rcx
    imul r13, rax, 1000
    mov rdi, [r15 + TOOLCALL.arena]
    mov esi, SHW_size
    call arena_zalloc
    mov r12, rax
    mov [r12 + SHW.sh], rbx
    mov [r12 + SHW.call], r15
    mov [r12 + SHW.tail], r14
    call time_mono_ms
    add rax, r13
    mov [r12 + SHW.deadline], rax
    mov rax, [sh_waits]
    mov [r12 + SHW.next], rax
    mov [sh_waits], r12
    call sh_arm
    mov rax, r12
    jmp .out

.stop:
    LSTR r12, r13, "stop"
    call .lookup
    test rax, rax
    js .out
    xor r14d, r14d
    cmp qword [rbx + SH.status], SH_RUNNING
    jne .not_running
    mov edi, SH_STOPPED
    call sh_kill
    mov r14d, 1
.not_running:
    mov qword [sh_out + BUF.len], 0
    lea r12, [sh_out]
    test r14d, r14d
    jz .was
    BFMT r12, "Stopped background command sh-%u.", qword [rbx + SH.num]
    jmp .stopped
.was:
    BFMT r12, "Background command sh-%u was not running.", qword [rbx + SH.num]
.stopped:
    mov rdi, [r15 + TOOLCALL.arena]
    mov rsi, [sh_out + BUF.ptr]
    mov rdx, [sh_out + BUF.len]
    call ag_result
    mov [L(0)], rax
    mov [L(8)], r14
    mov r14, rdx
    mov r12, [r15 + TOOLCALL.arena]
    call sh_id_member
    JSETB r12, r14, "stopped", [L(8)]
    mov rax, [L(0)]

.done:                              ; rax = result node
    mov rsi, rax
    mov rdi, [r15 + TOOLCALL.ctx]
    xor edx, edx
    call [r15 + TOOLCALL.done]
    xor eax, eax
.out:
    LEAVE

; in r12, r13 = action, r14 = default tail     out rbx = SH*, r14 = tail lines, rax
.lookup:
    sub rsp, 8
    mov rdi, [r15 + TOOLCALL.args]
    LSTR rsi, rdx, "tail_lines"
    mov rcx, r14
    call ag_arg_u64
    mov r14, rax
    mov rdi, [r15 + TOOLCALL.args]
    LSTR rsi, rdx, "id"
    call ag_arg_str
    test rdx, rdx
    jz .no_id
    mov [rsp], rax
    push rdx
    push rax
    mov rdi, rax
    mov rsi, rdx
    call sh_find
    mov rbx, rax
    pop rdi
    pop rsi
    test rbx, rbx
    jnz .found
    ERRF "Background command `%s` not found.", rdi, rsi
    jmp .back
.no_id:
    ERRF 'background_shell(action: "%s") requires `id`', r12, r13
    jmp .back
.found:
    xor eax, eax
.back:
    add rsp, 8
    ret

; a wait is over: in rdi = SHW*
PRIV sh_wait_done
    ENTER
    mov r14, rdi
    mov rbx, [r14 + SHW.sh]
    mov r15, [r14 + SHW.call]
    mov qword [sh_out + BUF.len], 0
    lea r12, [sh_out]
    mov rdi, [r14 + SHW.tail]
    call sh_detail
    cmp qword [rbx + SH.status], SH_RUNNING
    jne .reply
    LSTR rsi, rdx, `\n(Wait timed out — shell is still running in the background.)`
    cmp qword [r14 + SHW.cancel], 0
    je .note
    LSTR rsi, rdx, `\n(Wait cancelled — shell is still running in the background.)`
.note:
    mov rdi, r12
    call buf_append
.reply:
    call sh_reply
    mov rsi, rax
    mov rdi, [r15 + TOOLCALL.ctx]
    xor edx, edx
    call [r15 + TOOLCALL.done]
    LEAVE

; sh_cancel: in rdi = handle of a pending wait; done follows
FUNC sh_cancel
    mov qword [rdi + SHW.cancel], 1
    jmp sh_arm

; sh_command: /shells [start <cmd> | stop <id> | list].  in rdi, rsi = arguments,
; rdx = BUF* for the answer        out rax = 0 / -E_MSG
FUNC sh_command
    ENTER TOOLCALL_size + ARENA_size + 32
    %define call_  L(0)
    %define arena_ L(TOOLCALL_size)
    mov r12, rdx
    call str_trim
    mov r13, rax
    mov r14, rdx
    mov rdi, r13
    mov rsi, r14
    LSTR rdx, rcx, "start "
    call str_starts
    mov r15d, 6
    test eax, eax
    jnz .start
    mov rdi, r13
    mov rsi, r14
    LSTR rdx, rcx, "run "
    call str_starts
    mov r15d, 4
    test eax, eax
    jnz .start
    mov rdi, r13
    mov rsi, r14
    LSTR rdx, rcx, "stop "
    call str_starts
    mov r15d, 5
    test eax, eax
    jnz .stop
    mov rdi, r13
    mov rsi, r14
    LSTR rdx, rcx, "kill "
    call str_starts
    test eax, eax
    jnz .stop
    ; the list, oldest... newest first, as the manager lists them
    mov rbx, [sh_list]
    test rbx, rbx
    jnz .row
    mov rdi, r12
    LSTR rsi, rdx, "No background commands yet. Start one with /shells start <command>."
    call buf_append
    jmp .ok
.row:
    BFMT r12, "%u  [", qword [rbx + SH.num]
    call sh_status
    mov rdi, r12
    LSTR rsi, rdx, "]  "
    call buf_append
    call sh_runtime
    BFMT r12, "  %s  (%u line", qword [rbx + SH.label], qword [rbx + SH.label + 8], qword [rbx + SH.total]
    cmp qword [rbx + SH.total], 1
    je .one
    mov rdi, r12
    mov esi, 's'
    call buf_byte
.one:
    mov rdi, r12
    mov esi, ')'
    call buf_byte
    mov rbx, [rbx + SH.next]
    test rbx, rbx
    jz .ok
    mov rdi, r12
    mov esi, 10
    call buf_byte
    jmp .row

.start:
    lea rdi, [r13 + r15]
    mov rsi, r14
    sub rsi, r15
    call str_trim
    mov r13, rax
    mov r14, rdx
    lea rdi, [call_]
    mov esi, TOOLCALL_size + ARENA_size
    call mem_zero
    lea rax, [arena_]
    mov [call_ + TOOLCALL.arena], rax
    call sess_cwd
    mov [call_ + TOOLCALL.cwd], rax
    mov [call_ + TOOLCALL.cwd + 8], rdx
    lea rdi, [call_]
    mov rsi, r13
    mov rdx, r14
    xor ecx, ecx
    xor r9d, r9d
    call sh_spawn
    mov rbx, rax
    lea rdi, [arena_]
    call arena_free
    mov rax, rbx
    test rbx, rbx
    js .out
    BFMT r12, "Started background command %u: %s. /shells shows or stops it.", qword [rbx + SH.num], qword [rbx + SH.label], qword [rbx + SH.label + 8]
    jmp .ok

.stop:
    lea rdi, [r13 + r15]
    mov rsi, r14
    sub rsi, r15
    call str_trim
    mov r13, rax
    mov r14, rdx
    mov rdi, rax
    mov rsi, rdx
    LSTR rdx, rcx, "all"
    call str_eq_ci
    test eax, eax
    jz .number
    call sh_stop_all
    mov rdi, r12
    LSTR rsi, rdx, "Stopped all background commands."
    call buf_append
    jmp .ok
.number:
    cmp r14, 3
    jb .digits
    cmp word [r13], "sh"
    jne .digits
    cmp byte [r13 + 2], '-'
    jne .digits
    add r13, 3
    sub r14, 3
.digits:
    cmp byte [r13], '0'
    je .none
    mov rdi, r13
    mov rsi, r14
    call str_to_u64
    test edx, edx
    jz .none
    mov rbx, [sh_list]
.find:
    test rbx, rbx
    jz .none
    cmp [rbx + SH.num], rax
    je .found
    mov rbx, [rbx + SH.next]
    jmp .find
.found:
    cmp qword [rbx + SH.status], SH_RUNNING
    jne .none
    mov edi, SH_STOPPED
    call sh_kill
    LSTR r15, rbx, "Stopped background command %s."
    jmp .say
.none:
    LSTR r15, rbx, "No background command %s is running."
.say:                               ; the arguments may lie in the answer's own buffer
    mov qword [sh_out + BUF.len], 0
    push r14
    push r13
    lea rdi, [sh_out]
    mov rsi, r15
    mov rdx, rsp
    call buf_fmt
    add rsp, 16
    mov rdi, r12
    mov rsi, [sh_out + BUF.ptr]
    mov rdx, [sh_out + BUF.len]
    call buf_append
.ok:
    xor eax, eax
.out:
    LEAVE
    %undef call_
    %undef arena_

PRIV sh_stop_all
    ENTER
    mov rbx, [sh_list]
.next:
    test rbx, rbx
    jz .out
    cmp qword [rbx + SH.status], SH_RUNNING
    jne .step
    mov edi, SH_STOPPED
    call sh_kill
.step:
    mov rbx, [rbx + SH.next]
    jmp .next
.out:
    LEAVE

; exit hook: stop what still runs, and say so (oldest first, as Rust does)
PRIV sh_at_exit
    ENTER 32
    lea rdi, [L(0)]
    mov esi, BUF_size
    call mem_zero
    lea r12, [L(0)]
    mov r13, [sh_next]
.num:
    test r13, r13
    jz .out
    mov rbx, [sh_list]
.find:
    test rbx, rbx
    jz .skip
    cmp [rbx + SH.num], r13
    je .found
    mov rbx, [rbx + SH.next]
    jmp .find
.skip:
    dec r13
    jmp .num
.found:
    cmp qword [rbx + SH.status], SH_RUNNING
    jne .skip
    mov qword [L(8)], 0
    BFMT r12, "Stopped background command %u (%s) because typo is exiting.", qword [rbx + SH.num], qword [rbx + SH.label], qword [rbx + SH.label + 8]
    mov edi, SH_STOPPED
    call sh_kill
    ERRLN "%s", qword [L(0)], qword [L(8)]
    jmp .skip
.out:
    LEAVE
