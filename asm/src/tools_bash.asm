; The bash tool (shell.rs). The command runs in its own process group with no input and
; one pipe for both outputs. The last 2000 lines or 50 KiB are shown; longer output is
; also written to a file, whose path is given.
%include "src/tools.inc"

DEFAULT_TIMEOUT equ 600
TICK_MS    equ 10
DRAIN_MS   equ 100
THROTTLE_MS equ 100
HALF       equ 512 * 1024
CLD_STOPPED equ 5
WNOHANG    equ 1
WSTOPPED   equ 2
WEXITED    equ 4
WNOWAIT    equ 0x01000000
SIGTTIN    equ 21
SIGTTOU    equ 22

; why a command was stopped
STOP_NONE    equ 0
STOP_TIMEOUT equ 1
STOP_CANCEL  equ 2
STOP_TTY     equ 3

struc BASH
    .head      resb OPH_size
    .pid       resq 1
    .fd        resq 1           ; -1 once closed
    .seconds   resq 1           ; the timeout, f64
    .deadline  resq 1
    .started   resq 1
    .exited    resq 1
    .exit_at   resq 1
    .read_at   resq 1
    .stopped   resq 1           ; STOP_*
    .timer     resq 1
    .dirty     resq 1
    .sent_at   resq 1           ; when the last update went out, 0 before the first
    .cap       resb CAP_size    ; what it printed
endstruc

struc SNAP
    .out       resb STR_size
    .truncated resq 1
    .by_lines  resq 1
    .lines     resq 1           ; total
    .out_lines resq 1
    .out_bytes resq 1
    .partial   resq 1
endstruc

section .text

; put_env: proc_env_set for a variable given by NUL-terminated name and value.
; in  rdi = arena, rsi = environment, rdx = name, rcx = value (0 removes)  out rax = env
PRIV put_env
    ENTER 16
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    mov r14, rcx
    mov rdi, rdx
    call str_len
    mov r15, rax
    xor r9d, r9d
    test r14, r14
    jz .set
    mov rdi, r14
    call str_len
    mov r9, rax
.set:
    mov rdi, rbx
    mov rsi, r12
    mov rdx, r13
    mov rcx, r15
    mov r8, r14
    call proc_env_set
    LEAVE

section .rodata
unset_names:
    db "TYPO_BUS_SOCKET", 0
    db "TYPO_BUS_TOKEN", 0
    db "TYPO_SUBAGENT_API_KEY", 0
    db "TYPO_SUBAGENT_ASK", 0
    db "TYPO_SUBAGENT_ALLOW_EDITS", 0
    db "TYPO_SUBAGENT_DETACHED", 0
    db "TYPO_SUBAGENT_CONVERSATIONS", 0
    db "TYPO_SUBAGENT_RESULT_FILE", 0
    db "TIMP_BUYER_PRIVATE_KEY", 0
    db "TIMP_READER_PRIVATE_KEY", 0
    db "TIMP_PROXY_TOKEN", 0
    db "TIMP_API_KEY", 0, 0

section .text

; dir_in_path: is this folder an entry of PATH?  in rdi, rsi = PATH, rdx, rcx = folder
PRIV dir_in_path
    ENTER 16
    mov r12, rdi
    lea r13, [rdi + rsi]
    mov r14, rdx
    mov r15, rcx
.entry:
    mov rbx, r12
.end:
    cmp rbx, r13
    jae .compare
    cmp byte [rbx], ':'
    je .compare
    inc rbx
    jmp .end
.compare:
    mov rdi, r12
    mov rsi, rbx
    sub rsi, r12
    mov rdx, r14
    mov rcx, r15
    call str_eq
    test eax, eax
    jnz .out
    cmp rbx, r13
    jae .no
    lea r12, [rbx + 1]
    jmp .entry
.no:
    xor eax, eax
.out:
    LEAVE

; tool_path: PATH with <agent dir>/bin before it and this program's folder after it.
; in  rdi = arena     out rax = NUL-terminated value
PRIV tool_path
    ENTER 64
    %define v_tool_path_path L(0)            ; BUF
    mov rbx, rdi
    lea rdi, [v_tool_path_path]
    mov esi, 24
    call mem_zero
    LSTR rdi, rsi, "PATH"
    call env_get
    mov r12, rax
    mov r13, rdx
    call env_agent_dir
    test rax, rax
    js .no_agent
    test rdx, rdx
    jz .no_agent
    lea rdi, [v_tool_path_path]
    mov rsi, rax
    call buf_append
    lea rdi, [v_tool_path_path]
    LSTR rsi, rdx, "/bin"
    call buf_append
    mov rdi, r12
    mov rsi, r13
    mov rdx, [v_tool_path_path + BUF.ptr]
    mov rcx, [v_tool_path_path + BUF.len]
    call dir_in_path
    test eax, eax
    jz .prepend
    mov qword [v_tool_path_path + BUF.len], 0
    jmp .no_agent
.prepend:
    test r13, r13
    jz .joined
    lea rdi, [v_tool_path_path]
    mov esi, ':'
    call buf_byte
.no_agent:
    lea rdi, [v_tool_path_path]
    mov rsi, r12
    mov rdx, r13
    call buf_append
.joined:
    mov rdi, rbx
    LSTR rsi, rdx, "/proc/self/exe"
    call file_readlink
    test rax, rax
    js .done
    mov rdi, rax
    mov rsi, rdx
    call path_dir
    mov r14, rax
    mov r15, rdx
    mov rdi, [v_tool_path_path + BUF.ptr]
    mov rsi, [v_tool_path_path + BUF.len]
    mov rdx, rax
    mov rcx, r15
    call dir_in_path
    test eax, eax
    jnz .done
    cmp qword [v_tool_path_path + BUF.len], 0
    je .first
    lea rdi, [v_tool_path_path]
    mov esi, ':'
    call buf_byte
.first:
    lea rdi, [v_tool_path_path]
    mov rsi, r14
    mov rdx, r15
    call buf_append
.done:
    mov rdi, rbx
    lea rsi, [v_tool_path_path]
    call buf_dup
    mov r12, rax
    lea rdi, [v_tool_path_path]
    call buf_free
    mov rax, r12
    LEAVE

; text_setting: a setting that is a non-empty string.  in rdi = key, rsi = length
; out rax, rdx = text, or 0
PRIV text_setting
    sub rsp, 8
    call tool_setting
    test rax, rax
    jz .none
    mov rdi, rax
    call json_str
    test rdx, rdx
    jnz .out
.none:
    xor eax, eax
    xor edx, edx
.out:
    add rsp, 8
    ret

; tool_bash_start: in rdi = TOOLCALL*, rsi = arguments
; out rax = handle while it runs, 0 when the result was given
FUNC tool_bash_start
    ENTER SPAWN_size + 176
    %define v_tool_bash_start_spawn   L(0)
    %define v_tool_bash_start_args    L(SPAWN_size)
    %define v_tool_bash_start_script  L(SPAWN_size + 8)
    %define v_tool_bash_start_shell   L(SPAWN_size + 16)
    %define v_tool_bash_start_env     L(SPAWN_size + 24)
    %define v_tool_bash_start_argv    L(SPAWN_size + 32)     ; 4 qwords
    %define v_tool_bash_start_seconds L(SPAWN_size + 64)
    %define v_tool_bash_start_tmp     L(SPAWN_size + 72)     ; BUF
    mov r12, rdi
    mov [v_tool_bash_start_args], rsi
    mov esi, OP_BASH
    mov edx, BASH_size
    call tool_op_new
    mov rbx, rax
    mov qword [rbx + BASH.fd], -1
    mov r15, [r12 + TOOLCALL.arena]
    lea rdi, [rbx + BASH.cap]
    mov rsi, r15
    call cap_init
    lea rdi, [v_tool_bash_start_tmp]
    mov esi, 24
    call mem_zero
    JGET [v_tool_bash_start_args], "background"
    mov rdi, rax
    test rax, rax
    jz .foreground
    xor esi, esi
    call json_bool
    test eax, eax
    jz .foreground
    mov rdi, r12
    mov rsi, [v_tool_bash_start_args]
    call agents_shell_bash
    test rax, rax
    js .fail
    mov rdi, rbx
    mov rsi, rax
    xor edx, edx
    call tool_op_finish
    xor eax, eax
    LEAVE
.foreground:
    JGET [v_tool_bash_start_args], "timeout"
    test rax, rax
    jz .setting
    cmp byte [rax + JN.type], JT_NUM
    je .number
.setting:
    LSTR rdi, rsi, "shellToolTimeoutSeconds"
    call tool_setting
    test rax, rax
    jz .default
    cmp byte [rax + JN.type], JT_NUM
    jne .default
.number:
    mov rdi, rax
    call json_f64
    jmp .check
.default:
    mov eax, DEFAULT_TIMEOUT
    cvtsi2sd xmm0, rax
.check:
    movsd [v_tool_bash_start_seconds], xmm0
    movsd [rbx + BASH.seconds], xmm0
    xorpd xmm1, xmm1
    comisd xmm0, xmm1
    jbe .not_finite                 ; also not a number
    mov rax, 0x7ff0000000000000
    movq xmm1, rax
    comisd xmm0, xmm1
    jae .not_finite
    mov rax, __float64__(1000.0)
    movq xmm1, rax
    mulsd xmm0, xmm1
    mov rax, __float64__(2147483647.0)
    movq xmm1, rax
    comisd xmm0, xmm1
    ja .too_long
    mov rax, __float64__(1.0)
    movq xmm1, rax
    maxsd xmm0, xmm1
    cvttsd2si rax, xmm0
    mov [rbx + BASH.deadline], rax          ; milliseconds, for now
    lea rdi, [v_tool_bash_start_spawn]
    mov esi, SPAWN_size
    call mem_zero
    JSTR [v_tool_bash_start_args], "command"
    mov rsi, rax
    mov rdi, r12
    lea rcx, [v_tool_bash_start_spawn]
    call tool_bash_prepare
    test rax, rax
    js .fail
    mov qword [v_tool_bash_start_spawn + SPAWN.flags], SP_PIPE_OUT | SP_MERGE_ERR | SP_NULL_IN | SP_GROUP | SP_LISTED | SP_NONBLOCK
    call time_mono_ms
    mov [rbx + BASH.started], rax
    add [rbx + BASH.deadline], rax
    mov [rbx + BASH.read_at], rax
    lea rdi, [v_tool_bash_start_spawn]
    call proc_spawn
    test rax, rax
    js .spawn_failed
    mov [rbx + BASH.pid], rax
    mov rax, [v_tool_bash_start_spawn + SPAWN.out_fd]
    mov [rbx + BASH.fd], rax
    mov rdi, rax
    mov esi, 1
    lea rdx, [on_data]
    mov rcx, rbx
    call loop_fd_add
    mov rdi, rbx
    call arm
    lea rdi, [v_tool_bash_start_tmp]
    call buf_free
    mov rax, [rbx + OPH.id]
    LEAVE
.not_finite:
    ERRF "Invalid timeout: must be a finite number of seconds"
    jmp .fail
.too_long:
    ERRF "Invalid timeout: maximum is 2147483.647 seconds"
    jmp .fail
.spawn_failed:
    mov rdi, rax
    call err_text
    mov rdi, rax
    mov rsi, rdx
    mov r13, rdx
    mov rdi, r15
    mov rsi, rax
    call arena_dup
    ERRF "%s", rax, rdx
.fail:
    mov r13, rax
    lea rdi, [v_tool_bash_start_tmp]
    call buf_free
    mov rdi, rbx
    mov rsi, r13
    mov edx, 1
    call tool_op_finish
    xor eax, eax
    LEAVE

; tool_bash_prepare: the shell, script, environment and folder of a command, as bash and
; background commands run it. Fills .path, .argv, .envp and .cwd of a zeroed SPAWN.
; A TOOLCALL without a name stands for a command of the user; only .arena and .cwd are read.
; in  rdi = TOOLCALL*, rsi, rdx = command, rcx = SPAWN*     out rax = 0 / -E_MSG
FUNC tool_bash_prepare
    ENTER 80
    %define v_shell  L(0)
    %define v_env    L(8)
    %define v_script L(16)
    %define v_argvp  L(24)
    %define v_spawn  L(32)
    %define v_tmp    L(40)          ; BUF
    mov r12, rdi
    mov r13, rsi
    mov r14, rdx
    mov [v_spawn], rcx
    mov r15, [r12 + TOOLCALL.arena]
    lea rdi, [v_tmp]
    mov esi, 24
    call mem_zero
    ; the shell
    LSTR rdi, rsi, "shellPath"
    call text_setting
    test rax, rax
    jz .default_shell
    mov rdi, r15
    mov rsi, rax
    call path_from_input
    test rax, rax
    js .out
    mov [v_shell], rax
    mov rbx, rdx
    mov rdi, rax
    mov rsi, rdx
    call file_exists
    test eax, eax
    jnz .have_shell
    ERRF "Custom shell path not found: %s", qword [v_shell], rbx
    jmp .out
.default_shell:
    ZSTR rax, "/bin/bash"
    mov [v_shell], rax
    LSTR rdi, rsi, "/bin/bash"
    call file_exists
    test eax, eax
    jnz .have_shell
    mov rdi, r15
    LSTR rsi, rdx, "bash"
    call proc_which
    test rax, rax
    jns .found_shell
    ZSTR rax, "sh"
.found_shell:
    mov [v_shell], rax
.have_shell:
    LSTR rdi, rsi, "shellCommandPrefix"
    call text_setting
    test rax, rax
    jz .no_prefix
    lea rdi, [v_tmp]
    mov rsi, rax
    call buf_append
    lea rdi, [v_tmp]
    mov esi, 10
    call buf_byte
.no_prefix:
    lea rdi, [v_tmp]
    mov rsi, r13
    mov rdx, r14
    call buf_append
    mov rdi, r15
    lea rsi, [v_tmp]
    call buf_dup
    mov [v_script], rax
    ; the folder
    mov rdi, [r12 + TOOLCALL.cwd + STR.ptr]
    mov rsi, [r12 + TOOLCALL.cwd + STR.len]
    test rsi, rsi
    jz .environment
    call file_exists
    test eax, eax
    jnz .environment
    ERRF `Working directory does not exist: %s\nCannot execute bash commands.`, qword [r12 + TOOLCALL.cwd + STR.ptr], qword [r12 + TOOLCALL.cwd + STR.len]
    jmp .out
.environment:
    mov rdi, [v_tmp + BUF.ptr]
    mov rsi, [v_tmp + BUF.len]
    call tool_nul
    test rax, rax
    js .out
    call proc_child_env
    mov [v_env], rax
    cmp qword [r12 + TOOLCALL.name + STR.ptr], 0
    je .scrub                       ; the user's own command: an editor may open
    mov rsi, rax
    mov rdi, r15
    ZSTR rdx, "GIT_EDITOR"
    ZSTR rcx, "true"
    call put_env
    mov [v_env], rax
.scrub:
    lea r13, [unset_names]
.unset:
    cmp byte [r13], 0
    je .unset_done
    mov rdi, r15
    mov rsi, [v_env]
    mov rdx, r13
    xor ecx, ecx
    call put_env
    mov [v_env], rax
    mov rdi, r13
    call str_len
    lea r13, [r13 + rax + 1]
    jmp .unset
.unset_done:
    mov rdi, r15
    call tool_path
    mov rcx, rax
    mov rdi, r15
    mov rsi, [v_env]
    ZSTR rdx, "PATH"
    call put_env
    mov [v_env], rax
    mov rbx, [v_spawn]
    mov rdi, r15
    mov esi, 32
    call arena_alloc
    mov [v_argvp], rax
    mov rdx, rax
    mov rax, [v_shell]
    mov [rdx], rax
    ZSTR rcx, "-c"
    mov [rdx + 8], rcx
    mov rcx, [v_script]
    mov [rdx + 16], rcx
    mov qword [rdx + 24], 0
    cmp byte [rax], '/'
    jne .lookup                     ; a bare name is looked up in PATH
    mov [rbx + SPAWN.path], rax
.lookup:
    mov rax, [v_argvp]
    mov [rbx + SPAWN.argv], rax
    mov rax, [v_env]
    mov [rbx + SPAWN.envp], rax
    cmp qword [r12 + TOOLCALL.cwd + STR.len], 0
    je .no_cwd
    mov rdi, r15
    mov rsi, [r12 + TOOLCALL.cwd + STR.ptr]
    mov rdx, [r12 + TOOLCALL.cwd + STR.len]
    call arena_dup
    mov [rbx + SPAWN.cwd], rax
.no_cwd:
    xor eax, eax
.out:
    mov r13, rax
    lea rdi, [v_tmp]
    call buf_free
    mov rax, r13
    LEAVE

; arm: run tick in a moment.  in rdi = BASH*
PRIV arm
    push rbx
    mov rbx, rdi
    mov edi, TICK_MS
    lea rsi, [tick]
    mov rdx, rbx
    call loop_timer_add
    mov [rbx + BASH.timer], rax
    pop rbx
    ret

; close_output: stop reading.  in rdi = BASH*
PRIV close_output
    push rbx
    mov rbx, rdi
    cmp qword [rbx + BASH.fd], 0
    jl .out
    mov rdi, [rbx + BASH.fd]
    call loop_fd_del
    mov rdi, [rbx + BASH.fd]
    call sys_close
    mov qword [rbx + BASH.fd], -1
.out:
    pop rbx
    ret

; partial_tail: how many bytes at the end begin a character that is not whole yet.
; in  rdi = text, rsi = length      out rax
PRIV partial_tail
    mov ecx, 1                      ; bytes back
.back:
    cmp rcx, rsi
    ja .none
    cmp ecx, 3
    ja .none
    mov rax, rsi
    sub rax, rcx
    movzx edx, byte [rdi + rax]
    mov r8d, edx
    and r8d, 0xC0
    cmp r8d, 0x80
    jne .lead
    inc ecx
    jmp .back
.lead:
    cmp edx, 0xC2
    jb .none
    cmp edx, 0xF4
    ja .none
    mov r8d, 2                      ; bytes the character needs
    cmp edx, 0xE0
    jb .need
    mov r8d, 3
    cmp edx, 0xF0
    jb .need
    mov r8d, 4
.need:
    cmp ecx, r8d
    jae .none
    cmp ecx, 1
    je .held
    movzx r9d, byte [rdi + rax + 1] ; some leads allow only part of the second bytes
    cmp edx, 0xE0
    jne .ed
    cmp r9d, 0xA0
    jb .none
.ed:
    cmp edx, 0xED
    jne .f0
    cmp r9d, 0x9F
    ja .none
.f0:
    cmp edx, 0xF0
    jne .f4
    cmp r9d, 0x90
    jb .none
.f4:
    cmp edx, 0xF4
    jne .held
    cmp r9d, 0x8F
    ja .none
.held:
    mov eax, ecx
    ret
.none:
    xor eax, eax
    ret

; log_write: add to the log; a log that misses output must not be offered as the full one.
; in  rdi = CAP*, rsi, rdx = bytes
PRIV log_write
    push rbx
    mov rbx, rdi
    cmp qword [rbx + CAP.log_fd], 0
    jl .out
    mov rdi, [rbx + CAP.log_fd]
    call sys_write_all
    test rax, rax
    jns .out
    mov rdi, rbx
    call log_drop
.out:
    pop rbx
    ret

PRIV log_drop
    push rbx
    mov rbx, rdi
    mov rdi, [rbx + CAP.log_fd]
    call sys_close
    mov rdi, [rbx + CAP.log_path]
    mov rsi, [rbx + CAP.log_len]
    call file_unlink
    mov qword [rbx + CAP.log_fd], -1
    mov qword [rbx + CAP.log_path], 0
    mov qword [rbx + CAP.log_gone], 1
    pop rbx
    ret

; log_open: create the log and put what came so far in it.  in rdi = CAP*
PRIV log_open
    ENTER 64
    %define v_log_open_path   L(0)          ; BUF
    %define v_log_open_random L(24)         ; 12 bytes
    mov rbx, rdi
    lea rdi, [v_log_open_path]
    mov esi, 24
    call mem_zero
    LSTR rdi, rsi, "TMPDIR"
    call env_get
    test rdx, rdx
    jnz .dir
    LSTR rax, rdx, "/tmp"
.dir:
    lea rdi, [v_log_open_path]
    mov rsi, rax
    call buf_append
    lea rdi, [v_log_open_path]
    LSTR rsi, rdx, "/typo-bash-"
    call buf_append
    lea rdi, [v_log_open_random]
    mov esi, 12
    call sys_random
    lea rdi, [v_log_open_path]
    lea rsi, [v_log_open_random]
    mov edx, 12
    call hex_encode
    lea rdi, [v_log_open_path]
    LSTR rsi, rdx, ".log"
    call buf_append
    mov rdi, [v_log_open_path + BUF.ptr]
    mov rsi, [v_log_open_path + BUF.len]
    mov edx, O_WRONLY | O_CREAT | O_EXCL
    mov ecx, 0o600
    call sys_open
    test rax, rax
    js .failed
    mov [rbx + CAP.log_fd], rax
    mov rdi, [rbx + CAP.arena]
    lea rsi, [v_log_open_path]
    call buf_dup
    mov [rbx + CAP.log_path], rax
    mov [rbx + CAP.log_len], rdx
    ; a tool's log has the bytes as they came, a user command's the text without escapes
    lea rcx, [rbx + CAP.raw]
    lea rax, [rbx + CAP.tail]
    cmp qword [rbx + CAP.user], 0
    cmovne rcx, rax
    mov rdi, rbx
    mov rsi, [rcx + BUF.ptr]
    mov rdx, [rcx + BUF.len]
    call log_write
    jmp .out
.failed:
    mov qword [rbx + CAP.log_gone], 1
.out:
    lea rdi, [v_log_open_path]
    call buf_free
    lea rdi, [rbx + CAP.raw]
    call buf_free
    LEAVE

; cap_init: in rdi = zeroed CAP*, rsi = ARENA* for the path of its log
PRIV cap_init
    mov [rdi + CAP.arena], rsi
    mov qword [rdi + CAP.log_fd], -1
    ret

; cap_free: close the log and give the buffers back.  in rdi = CAP*
PRIV cap_free
    push rbx
    mov rbx, rdi
    mov rdi, [rbx + CAP.log_fd]
    test rdi, rdi
    js .no_log
    call sys_close
    mov qword [rbx + CAP.log_fd], -1
.no_log:
    lea rdi, [rbx + CAP.raw]
    call buf_free
    lea rdi, [rbx + CAP.carry]
    call buf_free
    lea rdi, [rbx + CAP.tail]
    call buf_free
    lea rdi, [rbx + CAP.text]
    call buf_free
    pop rbx
    ret

; states of strip, as AnsiState in shell.rs
ESC_TEXT    equ 0
ESC_START   equ 1
ESC_CHARSET equ 2                   ; after ESC ( ; one more after ESC )
ESC_CSI     equ 4
ESC_OSC     equ 5
ESC_OSC_ESC equ 6

; strip: add text without escape sequences and control characters to CAP.text; tabs and
; newlines stay. A sequence may continue in the next call.
; in  rdi = CAP*, rsi, rdx = valid UTF-8
PRIV strip
    ENTER 16
    mov rbx, rdi
    mov r12, rsi
    lea r13, [rsi + rdx]
.next:
    cmp r12, r13
    jae .out
    mov r15d, [rbx + CAP.esc]
    test r15d, r15d
    jnz .one
    mov r14, r12                    ; a run of plain characters
.run:
    mov al, [r12]
    cmp al, 0xC2                    ; may begin a C1 control
    je .cut
    cmp al, 0xEF                    ; may begin an interlinear mark
    je .cut
    cmp al, 32
    jae .plain
    cmp al, 9
    jb .cut
    cmp al, 10
    ja .cut
.plain:
    inc r12
    cmp r12, r13
    jb .run
.cut:
    mov rdx, r12
    sub rdx, r14
    jz .one
    lea rdi, [rbx + CAP.text]
    mov rsi, r14
    call buf_append
    jmp .next
.one:
    mov rdi, r12
    mov rsi, r13
    call utf8_decode
    add r12, rdx
    mov r14d, eax                   ; the character
    cmp r15d, ESC_CSI
    je .csi
    ja .osc
    test r15d, r15d
    jz .text
    cmp r15d, ESC_START
    jne .final
    mov ecx, ESC_CSI
    cmp eax, '['
    je .state
    inc ecx                         ; ESC_OSC
    cmp eax, ']'
    je .state
    mov ecx, ESC_CHARSET
    cmp eax, '('
    je .state
    inc ecx
    cmp eax, ')'
    je .state
.final:                             ; does this character end the sequence?
    cmp r14d, 128
    jae .no_end
    LSTR rdi, rsi, "0123456789ABCDEFGHIJKLMNOPRSTZcfghijklmnqrstuy=><~"
    mov edx, r14d
    call str_find_byte
    test rax, rax
    jns .to_text
.no_end:
    cmp r15d, ESC_START
    je .text
    lea esi, [r15 - ESC_CHARSET + '(']
    lea rdi, [rbx + CAP.text]
    call buf_byte
.text:
    mov ecx, ESC_START
    cmp r14d, 27
    je .state
    mov ecx, ESC_CSI
    cmp r14d, 0x9b
    je .state
    lea eax, [r14 - 0xfff9]
    cmp eax, 2
    jbe .to_text
    cmp r14d, 32
    jae .put
    lea eax, [r14 - 9]
    cmp eax, 1
    ja .to_text
.put:
    lea rdi, [rbx + CAP.text]
    mov esi, r14d
    call buf_char
.to_text:
    xor ecx, ecx
.state:
    mov [rbx + CAP.esc], ecx
    jmp .next
.csi:
    sub eax, '@'
    cmp eax, '~' - '@'
    jbe .to_text
    jmp .next
.osc:
    cmp eax, 7
    je .to_text
    cmp eax, 0x9c
    je .to_text
    cmp eax, 10                     ; a title or link never spans lines
    je .text
    mov ecx, ESC_OSC_ESC
    cmp eax, 27
    je .state
    cmp eax, '\'
    jne .in_osc
    cmp r15d, ecx
    je .to_text
.in_osc:
    mov ecx, ESC_OSC
    jmp .state
.out:
    LEAVE

; take: account for bytes just read; none (rdx = 0) is the end.
; in  rdi = CAP*, rsi, rdx = bytes    out rax, rdx = their text, valid until the next call
PRIV take
    ENTER 64
    %define v_take_text  L(0)           ; BUF
    %define v_take_bytes L(24)
    %define v_take_len   L(32)
    %define v_take_end   L(40)
    mov rbx, rdi
    mov [v_take_bytes], rsi
    mov [v_take_len], rdx
    lea rdi, [v_take_text]
    mov esi, 24
    call mem_zero
    lea rdi, [rbx + CAP.carry]
    mov rsi, [v_take_bytes]
    mov rdx, [v_take_len]
    call buf_append
    mov r12, [rbx + CAP.carry + BUF.len]
    cmp qword [v_take_len], 0
    jne .hold
    cmp qword [rbx + CAP.user], 0
    je .decode                      ; the end: what is held cannot be completed
    jmp .decoded
.hold:
    mov rdi, [rbx + CAP.carry + BUF.ptr]
    mov rsi, r12
    call partial_tail
    sub r12, rax
.decode:
    test r12, r12
    jz .decoded
    lea rdi, [v_take_text]
    mov rsi, [rbx + CAP.carry + BUF.ptr]
    mov rdx, r12
    call utf8_lossy
    lea rdi, [rbx + CAP.carry]
    mov rsi, r12
    call buf_consume
.decoded:
    mov r12, [v_take_text + BUF.ptr]
    mov r13, [v_take_text + BUF.len]
    cmp qword [rbx + CAP.began], 0
    jne .logging
    test r13, r13
    jz .logging
    mov qword [rbx + CAP.began], 1
    cmp r13, 3
    jb .logging
    cmp word [r12], 0xBBEF
    jne .logging
    cmp byte [r12 + 2], 0xBF
    jne .logging
    add r12, 3
    sub r13, 3
.logging:
    cmp qword [rbx + CAP.user], 0
    je .tool
    mov rax, [v_take_len]
    add [rbx + CAP.rawlen], rax
    mov qword [rbx + CAP.text + BUF.len], 0
    mov rdi, rbx
    mov rsi, r12
    mov rdx, r13
    call strip
    mov r12, [rbx + CAP.text + BUF.ptr]
    mov r13, [rbx + CAP.text + BUF.len]
    jmp .counting
.tool:
    cmp qword [rbx + CAP.log_fd], 0
    jge .to_log
    cmp qword [rbx + CAP.log_gone], 0
    jne .counting
    lea rdi, [rbx + CAP.raw]
    mov rsi, [v_take_bytes]
    mov rdx, [v_take_len]
    call buf_append
    jmp .counting
.to_log:
    mov rdi, rbx
    mov rsi, [v_take_bytes]
    mov rdx, [v_take_len]
    call log_write
.counting:
    test r13, r13
    jz .limit
    add [rbx + CAP.total], r13
    xor ecx, ecx
    xor eax, eax
.newline:
    cmp rcx, r13
    jae .counted
    cmp byte [r12 + rcx], 10
    sete dl
    movzx edx, dl
    add rax, rdx
    inc rcx
    jmp .newline
.counted:
    add [rbx + CAP.newlines], rax
    ; a final newline ends the last line; it does not start an empty one
    mov r14, r13
    cmp byte [r12 + r13 - 1], 10
    jne .body
    dec r14
.body:
    mov rdi, r12
    mov rsi, r14
    mov edx, 10
    call str_rfind_byte
    test rax, rax
    js .same_line
    sub r14, rax
    dec r14
    mov [rbx + CAP.last], r14
    jmp .ended
.same_line:
    cmp qword [rbx + CAP.ended], 0
    je .longer
    mov qword [rbx + CAP.last], 0
.longer:
    add [rbx + CAP.last], r14
.ended:
    xor eax, eax
    cmp byte [r12 + r13 - 1], 10
    sete al
    mov [rbx + CAP.ended], rax
.limit:
    cmp qword [rbx + CAP.log_fd], 0
    jge .tail
    cmp qword [rbx + CAP.log_gone], 0
    jne .tail
    cmp qword [rbx + CAP.total], MAX_OUT
    ja .open
    cmp qword [rbx + CAP.rawlen], MAX_OUT
    ja .open
    mov rax, [rbx + CAP.newlines]
    mov rcx, [rbx + CAP.ended]
    xor rcx, 1
    add rax, rcx
    cmp rax, MAX_LINES
    jbe .tail
.open:
    mov rdi, rbx
    call log_open
.tail:
    test r13, r13
    jz .done
    cmp qword [rbx + CAP.user], 0
    je .keep
    mov rdi, rbx
    mov rsi, r12
    mov rdx, r13
    call log_write
.keep:
    lea rdi, [rbx + CAP.tail]
    mov rsi, r12
    mov rdx, r13
    call buf_append
    ; keep the byte before the window and an optional trailing newline
    mov rsi, [rbx + CAP.tail + BUF.len]
    sub rsi, MAX_OUT + 2
    jbe .done
    lea rdi, [rbx + CAP.tail]
    call buf_consume
.done:
    lea rdi, [v_take_text]
    call buf_free
    mov rax, r12
    mov rdx, r13
    LEAVE

; snapshot: what is shown of the output now.  in rdi = CAP*, rsi = SNAP* (filled; .out
; points into the tail)
PRIV snapshot
    ENTER 16
    mov rbx, rdi
    mov r12, rsi
    mov rdi, rsi
    mov esi, SNAP_size
    call mem_zero
    mov rax, [rbx + CAP.newlines]
    cmp qword [rbx + CAP.total], 0
    je .lines
    mov rcx, [rbx + CAP.ended]
    xor rcx, 1
    add rax, rcx
.lines:
    mov [r12 + SNAP.lines], rax
    mov r13, [rbx + CAP.tail + BUF.ptr]
    mov r14, [rbx + CAP.tail + BUF.len]
    cmp qword [rbx + CAP.total], MAX_OUT
    ja .truncated
    cmp rax, MAX_LINES
    ja .truncated
    mov [r12 + SNAP.out + STR.ptr], r13
    mov [r12 + SNAP.out + STR.len], r14
    mov [r12 + SNAP.out_bytes], r14
    LEAVE
.truncated:
    mov qword [r12 + SNAP.truncated], 1
    test r14, r14
    jz .shown
    cmp byte [r13 + r14 - 1], 10
    jne .start
    dec r14
.start:
    xor r15d, r15d                  ; start
    cmp r14, MAX_OUT
    jbe .by_count
    lea r15, [r14 - MAX_OUT]
    cmp byte [r13 + r15 - 1], 10
    je .by_count
    lea rdi, [r13 + r15]
    mov rsi, r14
    sub rsi, r15
    mov edx, 10
    call str_find_byte
    test rax, rax
    js .partial
    lea r15, [r15 + rax + 1]
    jmp .by_count
.partial:
    mov qword [r12 + SNAP.partial], 1
.continuation:
    cmp r15, r14
    jae .by_count
    mov al, [r13 + r15]
    and al, 0xC0
    cmp al, 0x80
    jne .by_count
    inc r15
    jmp .continuation
.by_count:                          ; at most 2000 lines: after the 2000th newline back
    mov rcx, r14
    xor edx, edx
.back:
    cmp rcx, r15
    jbe .cut
    cmp byte [r13 + rcx - 1], 10
    jne .earlier
    inc edx
    cmp edx, MAX_LINES
    jne .earlier
    mov r15, rcx
    jmp .cut
.earlier:
    dec rcx
    jmp .back
.cut:
    add r13, r15
    sub r14, r15
.shown:
    mov [r12 + SNAP.out + STR.ptr], r13
    mov [r12 + SNAP.out + STR.len], r14
    mov [r12 + SNAP.out_bytes], r14
    mov eax, 1
    xor ecx, ecx
.count:
    cmp rcx, r14
    jae .counted
    cmp byte [r13 + rcx], 10
    sete dl
    movzx edx, dl
    add rax, rdx
    inc rcx
    jmp .count
.counted:
    mov [r12 + SNAP.out_lines], rax
    cmp rax, MAX_LINES
    je .by_lines
    cmp rax, [r12 + SNAP.lines]
    jne .out
    cmp qword [r12 + SNAP.partial], 0
    jne .out
.by_lines:
    mov qword [r12 + SNAP.by_lines], 1
.out:
    LEAVE

; details_of: {truncation?, fullOutputPath?}
; in  rdi = arena, rsi = CAP*, rdx = SNAP*     out rax = node
PRIV details_of
    ENTER 16
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    call json_new_obj
    mov r14, rax
    cmp qword [r13 + SNAP.truncated], 0
    je .path
    mov rdi, rbx
    call json_new_obj
    mov r15, rax
    mov rdi, rbx
    mov rsi, [r13 + SNAP.out + STR.ptr]
    mov rdx, [r13 + SNAP.out + STR.len]
    call arena_dup
    JSETS rbx, r15, "content", rax, rdx
    JSETB rbx, r15, "truncated", 1
    LSTR rax, rdx, "lines"
    cmp qword [r13 + SNAP.by_lines], 0
    jne .by
    LSTR rax, rdx, "bytes"
.by:
    JSETS rbx, r15, "truncatedBy", rax, rdx
    JSETI rbx, r15, "totalLines", [r13 + SNAP.lines]
    JSETI rbx, r15, "totalBytes", [r12 + CAP.total]
    JSETI rbx, r15, "outputLines", [r13 + SNAP.out_lines]
    JSETI rbx, r15, "outputBytes", [r13 + SNAP.out_bytes]
    JSETB rbx, r15, "lastLinePartial", [r13 + SNAP.partial]
    JSETB rbx, r15, "firstLineExceedsLimit", 0
    JSETI rbx, r15, "maxLines", MAX_LINES
    JSETI rbx, r15, "maxBytes", MAX_OUT
    JSETN rbx, r14, "truncation", r15
.path:
    cmp qword [r12 + CAP.log_path], 0
    je .out
    JSETS rbx, r14, "fullOutputPath", [r12 + CAP.log_path], [r12 + CAP.log_len]
.out:
    mov rax, r14
    LEAVE

; send_update: show the output so far to the caller, at most every 100 ms.
; in  rdi = BASH*, esi = 1 to send now
PRIV send_update
    ENTER 112
    %define v_send_update_snap  L(0)
    %define v_send_update_mark  L(64)
    %define v_send_update_mark2 L(72)
    %define v_send_update_now   L(80)
    mov rbx, rdi
    mov r12d, esi
    cmp qword [rbx + BASH.dirty], 0
    je .out
    mov r13, [rbx + BASH.head + OPH.call]
    cmp qword [r13 + TOOLCALL.update], 0
    je .out
    call time_mono_ms
    mov [v_send_update_now], rax
    test r12d, r12d
    jnz .send
    cmp qword [rbx + BASH.sent_at], 0
    je .send
    sub rax, [rbx + BASH.sent_at]
    cmp rax, THROTTLE_MS
    jb .out
.send:
    lea rdi, [arena_tmp]
    call arena_mark
    mov [v_send_update_mark], rax
    mov [v_send_update_mark2], rdx
    lea rdi, [rbx + BASH.cap]
    lea rsi, [v_send_update_snap]
    call snapshot
    lea rdi, [arena_tmp]
    mov rsi, [v_send_update_snap + SNAP.out + STR.ptr]
    mov rdx, [v_send_update_snap + SNAP.out + STR.len]
    call tool_text_result
    mov r14, rax
    lea rdi, [arena_tmp]
    lea rsi, [rbx + BASH.cap]
    lea rdx, [v_send_update_snap]
    call details_of
    JSETN &arena_tmp, r14, "details", rax
    mov rdi, [r13 + TOOLCALL.ctx]
    mov rsi, r14
    call [r13 + TOOLCALL.update]
    mov rax, [v_send_update_now]
    mov [rbx + BASH.sent_at], rax
    mov qword [rbx + BASH.dirty], 0
    lea rdi, [arena_tmp]
    mov rsi, [v_send_update_mark]
    mov rdx, [v_send_update_mark2]
    call arena_release
.out:
    LEAVE

; took: account for bytes of the pipe, none at the end.  in rdi = BASH*, rsi, rdx = bytes
PRIV took
    push rbx
    mov rbx, rdi
    lea rdi, [rbx + BASH.cap]
    call take
    test rdx, rdx
    jz .out
    mov qword [rbx + BASH.dirty], 1
.out:
    pop rbx
    ret

; read_once: read what is there.  in rdi = BASH*   out eax = 1 when something was read
PRIV read_once
    ENTER 16
    mov rbx, rdi
    cmp qword [rbx + BASH.fd], 0
    jl .none
    mov rdi, 65536
    call mem_map
    mov r12, rax
    mov rdi, [rbx + BASH.fd]
    mov rsi, rax
    mov edx, 65536
    call sys_read
    mov r13, rax
    cmp rax, -EAGAIN
    je .nothing
    cmp rax, -EINTR
    je .nothing
    test rax, rax
    jle .ended
    mov rdi, rbx
    mov rsi, r12
    mov rdx, r13
    call took
    call time_mono_ms
    mov [rbx + BASH.read_at], rax
    mov r14d, 1
    jmp .unmap
.ended:
    mov rdi, rbx
    xor edx, edx
    call took
    mov rdi, rbx
    call close_output
.nothing:
    xor r14d, r14d
.unmap:
    mov rdi, r12
    mov rsi, 65536
    call mem_unmap
    mov eax, r14d
    LEAVE
.none:
    xor eax, eax
    LEAVE

PRIV on_data
    push rbx
    mov rbx, rdi
    call read_once
    mov rdi, rbx
    xor esi, esi
    call send_update
    pop rbx
    ret

; wait_state: ask about the child without collecting it.
; in  rdi = pid, esi = options, rdx = 128 bytes     out eax = si_code, or 0
PRIV wait_state
    push rbx
    mov rbx, rdx
    mov r10d, esi
    or r10d, WNOHANG | WNOWAIT
    mov rsi, rdi
    mov edi, 1                      ; P_PID
    mov qword [rbx + 16], 0
    xor r8d, r8d
    SYSCALL SYS_waitid
    test rax, rax
    js .none
    cmp dword [rbx + 16], 0         ; si_pid
    je .none
    mov eax, [rbx + 8]
    pop rbx
    ret
.none:
    xor eax, eax
    pop rbx
    ret

; kill_all: end the command and everything it started.  in rdi = BASH*
PRIV kill_all
    push rbx
    mov rbx, rdi
    mov rdi, [rbx + BASH.pid]
    mov esi, SIGKILL
    call proc_kill_group
    cmp qword [rbx + BASH.exited], 0
    jne .out
    mov rdi, [rbx + BASH.pid]
    mov esi, SIGKILL
    call proc_kill
.out:
    pop rbx
    ret

; tick: has the command ended, run too long, or been cancelled?  in rdi = BASH*
PRIV tick
    ENTER 144
    mov rbx, rdi
    mov qword [rbx + BASH.timer], 0
    cmp qword [rbx + BASH.exited], 0
    jne .exited
    mov rdi, [rbx + BASH.pid]
    mov esi, WEXITED
    lea rdx, [L(0)]
    call wait_state
    test eax, eax
    jz .exited
    cmp eax, CLD_STOPPED
    jae .exited
    mov qword [rbx + BASH.exited], 1
    call time_mono_ms
    mov [rbx + BASH.exit_at], rax
.exited:
    call time_mono_ms
    mov r12, rax
    cmp qword [rbx + BASH.stopped], STOP_NONE
    jne .stopping
    ; finished: the shell has ended and so has its output, or has been quiet a moment
    cmp qword [rbx + BASH.exited], 0
    je .running
    cmp qword [rbx + BASH.head + OPH.cancel], 0
    jne .cancel
    cmp qword [rbx + BASH.fd], 0
    jl .finish
    mov rax, [rbx + BASH.exit_at]
    cmp rax, [rbx + BASH.read_at]
    cmovb rax, [rbx + BASH.read_at]
    mov rcx, r12
    sub rcx, rax
    cmp rcx, DRAIN_MS
    jge .finish
.running:
    cmp qword [rbx + BASH.head + OPH.cancel], 0
    jne .cancel
    cmp r12, [rbx + BASH.deadline]
    jae .timeout
    cmp qword [rbx + BASH.exited], 0
    jne .again
    mov rdi, [rbx + BASH.pid]
    mov esi, WSTOPPED
    lea rdx, [L(0)]
    call wait_state
    cmp eax, CLD_STOPPED
    jne .again
    mov eax, [L(24)]                ; si_status: the signal
    cmp eax, SIGTTIN
    je .tty
    cmp eax, SIGTTOU
    jne .again
.tty:
    mov qword [rbx + BASH.stopped], STOP_TTY
    jmp .stop
.cancel:
    mov qword [rbx + BASH.stopped], STOP_CANCEL
    jmp .stop
.timeout:
    mov qword [rbx + BASH.stopped], STOP_TIMEOUT
.stop:
    mov rdi, rbx
    call kill_all
    jmp .again
.stopping:
    cmp qword [rbx + BASH.exited], 0
    je .again
    mov rax, r12
    sub rax, [rbx + BASH.exit_at]
    cmp rax, DRAIN_MS
    jge .finish
    cmp qword [rbx + BASH.fd], 0
    jl .finish
.again:
    mov rdi, rbx
    xor esi, esi
    call send_update
    mov rdi, rbx
    call arm
    LEAVE
.finish:
    mov rdi, rbx
    call finish
    LEAVE

; tool_bash_cancel: in rdi = BASH*. The next tick stops the command.
FUNC tool_bash_cancel
    ret

; append_display: the output as the model reads it, with a note on what was left out.
; in  rdi = BUF*, rsi = CAP*, rdx = SNAP*, rcx, r8 = text for no output
PRIV append_display
    ENTER 16
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    mov rsi, [r13 + SNAP.out + STR.ptr]
    mov rdx, [r13 + SNAP.out + STR.len]
    test rdx, rdx
    jnz .output
    mov rsi, rcx
    mov rdx, r8
.output:
    mov rdi, rbx
    call buf_append
    cmp qword [r13 + SNAP.truncated], 0
    je .done
    mov rdi, rbx
    LSTR rsi, rdx, 10, 10, "[Showing "
    call buf_append
    cmp qword [r13 + SNAP.partial], 0
    je .lines
    mov rdi, rbx
    LSTR rsi, rdx, "last "
    call buf_append
    mov rdi, rbx
    mov rsi, [r13 + SNAP.out_bytes]
    call tool_append_size
    mov rdi, rbx
    LSTR rsi, rdx, " of line "
    call buf_append
    mov rdi, rbx
    mov rsi, [r13 + SNAP.lines]
    call buf_u64
    mov rdi, rbx
    LSTR rsi, rdx, " (line is "
    call buf_append
    mov rdi, rbx
    mov rsi, [r12 + CAP.last]
    call tool_append_size
    mov rdi, rbx
    mov esi, ')'
    call buf_byte
    jmp .path
.lines:
    mov rdi, rbx
    LSTR rsi, rdx, "lines "
    call buf_append
    mov rdi, rbx
    mov rsi, [r13 + SNAP.lines]
    inc rsi
    sub rsi, [r13 + SNAP.out_lines]
    call buf_u64
    mov rdi, rbx
    mov esi, '-'
    call buf_byte
    mov rdi, rbx
    mov rsi, [r13 + SNAP.lines]
    call buf_u64
    mov rdi, rbx
    LSTR rsi, rdx, " of "
    call buf_append
    mov rdi, rbx
    mov rsi, [r13 + SNAP.lines]
    call buf_u64
    cmp qword [r13 + SNAP.by_lines], 0
    jne .path
    mov rdi, rbx
    LSTR rsi, rdx, " (50.0KB limit)"
    call buf_append
.path:
    cmp qword [r12 + CAP.log_path], 0
    je .close
    mov rdi, rbx
    LSTR rsi, rdx, ". Full output: "
    call buf_append
    mov rdi, rbx
    mov rsi, [r12 + CAP.log_path]
    mov rdx, [r12 + CAP.log_len]
    call buf_append
.close:
    mov rdi, rbx
    mov esi, ']'
    call buf_byte
.done:
    LEAVE

; decode: append bytes as text, a byte order mark left out.  in rdi = BUF*, rsi, rdx
PRIV decode
    cmp rdx, 3
    jb .go
    cmp word [rsi], 0xBBEF
    jne .go
    cmp byte [rsi + 2], 0xBF
    jne .go
    add rsi, 3
    sub rdx, 3
.go:
    jmp utf8_lossy

; structured: {output, truncated, full_output_path?} for code that reads the result: the
; whole output up to 1 MiB, its two ends beyond that.
; in  rdi = arena, rsi = CAP*, rdx = SNAP*     out rax = node or -E_MSG
PRIV structured
    ENTER 144
    %define v_structured_text  L(0)           ; BUF
    %define v_structured_st    L(24)          ; STAT (144 > rest)
    mov r15, rdi
    mov rbx, rsi
    mov r12, rdx
    sub rsp, STAT_size + 32
    lea rdi, [v_structured_text]
    mov esi, 24
    call mem_zero
    mov rdi, r15
    call json_new_obj
    mov r13, rax
    cmp qword [rbx + CAP.log_path], 0
    jne .file
    mov rdi, r15
    mov rsi, [r12 + SNAP.out + STR.ptr]
    mov rdx, [r12 + SNAP.out + STR.len]
    call arena_dup
    JSETS r15, r13, "output", rax, rdx
    JSETB r15, r13, "truncated", [r12 + SNAP.truncated]
    jmp .done
.file:
    mov rdi, [rbx + CAP.log_path]
    mov rsi, [rbx + CAP.log_len]
    mov edx, O_RDONLY
    xor ecx, ecx
    call sys_open
    test rax, rax
    js .failed
    mov r14, rax                    ; fd
    mov edi, eax
    mov rsi, rsp
    SYSCALL SYS_fstat
    mov rax, [rsp + STAT.size]
    mov [rsp + STAT_size], rax      ; length
    cmp rax, 2 * HALF
    ja .large
    mov edi, r14d
    lea rsi, [rbx + CAP.raw]
    xor edx, edx
    call fd_read_all
    lea rdi, [v_structured_text]
    mov rsi, [rbx + CAP.raw + BUF.ptr]
    mov rdx, [rbx + CAP.raw + BUF.len]
    call decode
    xor r12d, r12d                  ; not truncated
    jmp .close
.large:
    ; the first half MiB, without a character cut in two, and the last
    mov rdi, HALF
    call mem_map
    mov r12, rax
    mov qword [rsp + STAT_size + 8], 0
.head:
    mov rax, [rsp + STAT_size + 8]
    cmp rax, HALF
    jae .headed
    mov edi, r14d
    lea rsi, [r12 + rax]
    mov edx, HALF
    sub rdx, rax
    call sys_read
    test rax, rax
    jle .headed
    add [rsp + STAT_size + 8], rax
    jmp .head
.headed:
    mov rdi, r12
    mov rsi, HALF
    call partial_tail
    mov rdx, HALF
    sub rdx, rax
    lea rdi, [v_structured_text]
    mov rsi, r12
    call decode
    lea rdi, [v_structured_text]
    LSTR rsi, rdx, 10, 10, "[... "
    call buf_append
    lea rdi, [v_structured_text]
    mov rsi, [rsp + STAT_size]
    sub rsi, 2 * HALF
    call buf_u64
    lea rdi, [v_structured_text]
    LSTR rsi, rdx, " bytes omitted ...]", 10, 10
    call buf_append
    mov edi, r14d
    mov rsi, -HALF
    mov edx, 2                      ; SEEK_END
    SYSCALL SYS_lseek
    mov qword [rsp + STAT_size + 8], 0
.last:
    mov rax, [rsp + STAT_size + 8]
    cmp rax, HALF
    jae .lasted
    mov edi, r14d
    lea rsi, [r12 + rax]
    mov edx, HALF
    sub rdx, rax
    call sys_read
    test rax, rax
    jle .lasted
    add [rsp + STAT_size + 8], rax
    jmp .last
.lasted:
    xor ecx, ecx
.skip:
    cmp rcx, [rsp + STAT_size + 8]
    jae .skipped
    mov al, [r12 + rcx]
    and al, 0xC0
    cmp al, 0x80
    jne .skipped
    inc rcx
    jmp .skip
.skipped:
    lea rdi, [v_structured_text]
    lea rsi, [r12 + rcx]
    mov rdx, [rsp + STAT_size + 8]
    sub rdx, rcx
    call decode
    mov rdi, r12
    mov rsi, HALF
    call mem_unmap
    mov r12d, 1
.close:
    mov edi, r14d
    call sys_close
    mov rdi, r15
    lea rsi, [v_structured_text]
    call buf_dup
    JSETS r15, r13, "output", rax, rdx
    JSETB r15, r13, "truncated", r12
    test r12, r12
    jz .done
    JSETS r15, r13, "full_output_path", [rbx + CAP.log_path], [rbx + CAP.log_len]
.done:
    lea rdi, [v_structured_text]
    call buf_free
    mov rax, r13
    LEAVE
.failed:
    mov rdi, rax
    ZSTR rsi, "open"
    mov rdx, [rbx + CAP.log_path]
    mov rcx, [rbx + CAP.log_len]
    call tool_fs_error
    mov r13, rax
    lea rdi, [v_structured_text]
    call buf_free
    mov rax, r13
    LEAVE

; finish: collect the command and give its result.  in rdi = BASH*
PRIV finish
    ENTER 176
    %define v_finish_snap    L(0)
    %define v_finish_text    L(64)        ; BUF
    %define v_finish_code    L(88)
    %define v_finish_wall    L(96)
    %define v_finish_result  L(104)
    %define v_finish_struct  L(112)
    %define v_finish_error   L(120)
    mov rbx, rdi
    cmp qword [rbx + BASH.timer], 0
    je .no_timer
    mov rdi, [rbx + BASH.timer]
    call loop_timer_del
.no_timer:
    ; what is already in the pipe still counts
    mov r12d, 64
.drain:
    mov rdi, rbx
    call read_once
    test eax, eax
    jz .drained
    dec r12d
    jnz .drain
.drained:
    cmp qword [rbx + BASH.fd], 0
    jl .closed
    mov rdi, rbx                    ; a background process still holds it: the end is here
    xor edx, edx
    call took
    mov rdi, rbx
    call close_output
.closed:
    mov edi, [rbx + BASH.pid]
    call proc_wait
    mov edi, edx
    call proc_exit_code
    mov [v_finish_code], rax
    mov edi, [rbx + BASH.pid]
    call proc_unlist
    mov rdi, rbx
    mov esi, 1
    call send_update
    lea rdi, [rbx + BASH.cap]
    lea rsi, [v_finish_snap]
    call snapshot
    mov r15, [rbx + BASH.head + OPH.call]
    mov r14, [r15 + TOOLCALL.arena]
    xor eax, eax
    mov [v_finish_text], rax
    mov [v_finish_text + 8], rax
    mov [v_finish_text + 16], rax
    ; a command that was stopped is an error: its output, then why
    mov r13, [rbx + BASH.stopped]
    test r13, r13
    jz .ended
    cmp qword [rbx + BASH.head + OPH.cancel], 0
    je .stopped
    mov r13d, STOP_CANCEL
.stopped:
    lea rdi, [v_finish_text]
    lea rsi, [rbx + BASH.cap]
    lea rdx, [v_finish_snap]
    xor ecx, ecx
    xor r8d, r8d
    call append_display
    lea rdi, [v_finish_text]
    LSTR rsi, rdx, 10, 10
    call buf_append
    cmp r13, STOP_TIMEOUT
    je .why_timeout
    cmp r13, STOP_TTY
    je .why_tty
    lea rdi, [v_finish_text]
    LSTR rsi, rdx, "Command aborted"
    call buf_append
    jmp .why
.why_tty:
    lea rdi, [v_finish_text]
    LSTR rsi, rdx, "The command was stopped because it asked for input in the terminal, which only you can give. Run it in another terminal, or use an option that does not ask."
    call buf_append
    jmp .why
.why_timeout:
    lea rdi, [v_finish_text]
    LSTR rsi, rdx, "Command timed out after "
    call buf_append
    lea rdi, [v_finish_text]
    movsd xmm0, [rbx + BASH.seconds]
    call buf_f64
    lea rdi, [v_finish_text]
    LSTR rsi, rdx, " seconds"
    call buf_append
.why:
    mov rdi, [v_finish_text + BUF.ptr]
    mov rsi, [v_finish_text + BUF.len]
    call str_trim
    mov rsi, rax
    mov rdi, r14
    call arena_dup
    ERRF "%s", rax, rdx
    mov r12, rax
    mov r13d, 1
    jmp .give
.ended:
    ; the command may have removed its own log, as `rm /tmp/*.log` does
    cmp qword [rbx + BASH.cap + CAP.log_path], 0
    je .logged
    mov rdi, [rbx + BASH.cap + CAP.log_path]
    mov rsi, [rbx + BASH.cap + CAP.log_len]
    call file_kind
    cmp eax, S_IFREG
    je .logged
    mov qword [rbx + BASH.cap + CAP.log_path], 0
.logged:
    lea rdi, [v_finish_text]
    lea rsi, [rbx + BASH.cap]
    lea rdx, [v_finish_snap]
    LSTR rcx, r8, "(no output)"
    call append_display
    call time_mono_ms
    sub rax, [rbx + BASH.started]
    add rax, 50                     ; tenths of a second, rounded
    xor edx, edx
    mov ecx, 100
    div rcx
    cvtsi2sd xmm0, rax
    mov rax, __float64__(10.0)
    movq xmm1, rax
    divsd xmm0, xmm1
    movsd [v_finish_wall], xmm0
    mov rdi, r14
    lea rsi, [rbx + BASH.cap]
    lea rdx, [v_finish_snap]
    call structured
    test rax, rax
    js .broken
    mov [v_finish_struct], rax
    JSETI r14, [v_finish_struct], "exit_code", [v_finish_code]
    mov rdi, r14
    movsd xmm0, [v_finish_wall]
    call json_new_f64
    JSETN r14, [v_finish_struct], "wall_time_seconds", rax
    cmp qword [v_finish_code], 0
    je .text_done
    lea rdi, [v_finish_text]
    LSTR rsi, rdx, 10, 10, "Command exited with code "
    call buf_append
    lea rdi, [v_finish_text]
    mov rsi, [v_finish_code]
    call buf_u64
.text_done:
    mov rdi, r14
    mov rsi, [v_finish_text + BUF.ptr]
    mov rdx, [v_finish_text + BUF.len]
    call tool_text_result
    mov [v_finish_result], rax
    JSETN r14, [v_finish_result], "structuredContent", [v_finish_struct]
    xor r13d, r13d
    cmp qword [v_finish_code], 0
    je .with_details
    JSETB r14, [v_finish_result], "isError", 1
    mov r13d, 1
.with_details:
    cmp qword [v_finish_snap + SNAP.truncated], 0
    je .result_done
    mov rdi, r14
    lea rsi, [rbx + BASH.cap]
    lea rdx, [v_finish_snap]
    call details_of
    JSETN r14, [v_finish_result], "details", rax
.result_done:
    mov r12, [v_finish_result]
    jmp .give
.broken:
    mov r12, rax
    mov r13d, 1
.give:
    lea rdi, [rbx + BASH.cap]
    call cap_free
    lea rdi, [v_finish_text]
    call buf_free
    mov rdi, rbx
    mov rsi, r12
    mov edx, r13d
    call tool_op_finish
    LEAVE

; ---- commands of the user: !command and RPC bash (user_bash.rs) ----

; tool_shell_run: start a command.  in rdi = zeroed USHELL* with .arena, .on_text, .on_done,
; .ctx and .cwd, rsi, rdx = command     out rax = 0 / negative
FUNC tool_shell_run
    ENTER SPAWN_size + TOOLCALL_size + 16
    %define v_run_spawn L(0)
    %define v_run_call  L(SPAWN_size)
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    mov qword [rbx + USHELL.fd], -1
    lea rdi, [rbx + USHELL.cap]
    mov qword [rdi + CAP.user], 1
    mov rsi, [rbx + USHELL.arena]
    call cap_init
    lea rdi, [v_run_spawn]
    mov esi, SPAWN_size + TOOLCALL_size
    call mem_zero
    mov rax, [rbx + USHELL.arena]
    mov [v_run_call + TOOLCALL.arena], rax
    movups xmm0, [rbx + USHELL.cwd]
    movups [v_run_call + TOOLCALL.cwd], xmm0
    lea rdi, [v_run_call]
    mov rsi, r12
    mov rdx, r13
    lea rcx, [v_run_spawn]
    call tool_bash_prepare
    test rax, rax
    js .out
    mov qword [v_run_spawn + SPAWN.flags], SP_PIPE_OUT | SP_MERGE_ERR | SP_NULL_IN | SP_GROUP | SP_LISTED | SP_NONBLOCK
    lea rdi, [v_run_spawn]
    call proc_spawn
    test rax, rax
    js .out
    mov [rbx + USHELL.pid], rax
    mov rdi, [v_run_spawn + SPAWN.out_fd]
    mov [rbx + USHELL.fd], rdi
    mov esi, 1
    lea rdx, [shell_data]
    mov rcx, rbx
    call loop_fd_add
    mov r12, rax
    test rax, rax
    js .unwatched
    mov edi, [rbx + USHELL.pid]
    lea rsi, [shell_exited]
    mov rdx, rbx
    call loop_child_add
    xor eax, eax
.out:
    LEAVE
.unwatched:
    mov rdi, rbx
    call tool_shell_drop
    mov rax, r12
    LEAVE

; tool_shell_kill: in rdi = USHELL*
FUNC tool_shell_kill
    mov qword [rdi + USHELL.cancel], 1
    mov edi, [rdi + USHELL.pid]
    mov esi, SIGKILL
    jmp proc_kill_group

; tool_shell_drop: in rdi = USHELL*
FUNC tool_shell_drop
    push rbx
    mov rbx, rdi
    call tool_shell_kill
    cmp qword [rbx + USHELL.exited], 0
    jne .collected
    mov edi, [rbx + USHELL.pid]
    call loop_child_del
    mov edi, [rbx + USHELL.pid]
    call proc_wait
    mov edi, [rbx + USHELL.pid]
    call proc_unlist
.collected:
    mov rdi, rbx
    call shell_close
    lea rdi, [rbx + USHELL.cap]
    call cap_free
    pop rbx
    ret

; shell_close: stop reading and waiting.  in rdi = USHELL*
PRIV shell_close
    push rbx
    mov rbx, rdi
    mov rdi, [rbx + USHELL.timer]
    test rdi, rdi
    jz .no_timer
    call loop_timer_del
    mov qword [rbx + USHELL.timer], 0
.no_timer:
    cmp qword [rbx + USHELL.fd], 0
    jl .out
    mov edi, [rbx + USHELL.fd]
    call loop_fd_del
    mov edi, [rbx + USHELL.fd]
    call sys_close
    mov qword [rbx + USHELL.fd], -1
.out:
    pop rbx
    ret

; shell_read: one read of the pipe.  in rdi = USHELL*
; out rax = bytes read, -EAGAIN when there is nothing yet, else the end
PRIV shell_read
    ENTER
    mov rbx, rdi
    lea rdi, [shell_chunk]
    mov r13, rdi
    mov rsi, rdi
    mov edi, [rbx + USHELL.fd]
    mov edx, 65536
    call sys_read
    mov r12, rax
    test rax, rax
    jle .out
    lea rdi, [rbx + USHELL.cap]
    mov rsi, r13
    mov rdx, r12
    call take
    mov rsi, rax
    mov rdi, [rbx + USHELL.ctx]
    call [rbx + USHELL.on_text]
    cmp qword [rbx + USHELL.exited], 0
    je .out
    call time_mono_ms
    mov [rbx + USHELL.last_at], rax
.out:
    mov rax, r12
    LEAVE

PRIV shell_data                     ; rdi = USHELL*, esi = events, edx = fd
    push rbx
    mov rbx, rdi
    call shell_read
    test rax, rax
    jg .out
    cmp rax, -EAGAIN
    je .out
    mov rdi, rbx
    call shell_close
    cmp qword [rbx + USHELL.exited], 0
    je .out
    mov rdi, [rbx + USHELL.ctx]
    mov rax, [rbx + USHELL.on_done]
    pop rbx
    jmp rax
.out:
    pop rbx
    ret

PRIV shell_exited                   ; rdi = USHELL*, esi = status
    push rbx
    mov rbx, rdi
    mov [rbx + USHELL.status], rsi
    mov qword [rbx + USHELL.exited], 1
    call time_mono_ms
    mov [rbx + USHELL.last_at], rax
    mov rdi, rbx
    call shell_settle
    pop rbx
    ret

PRIV shell_tick                     ; rdi = USHELL*
    mov qword [rdi + USHELL.timer], 0
    cmp qword [rdi + USHELL.cancel], 0
    je shell_settle
    mov qword [rdi + USHELL.last_at], 0     ; stopped: it had its moment
    ; fall through
; shell_settle: a background process may hold the pipe: the output ends when that has been
; quiet for a moment, or after one moment when the command was stopped.
; in  rdi = USHELL*
shell_settle:
    ENTER
    mov rbx, rdi
    cmp qword [rbx + USHELL.fd], 0
    jl .done
    call time_mono_ms
    sub rax, [rbx + USHELL.last_at]
    mov edi, DRAIN_MS
    sub rdi, rax
    jg .wait
    mov rdi, rbx                    ; what came while the loop was busy still counts
    call shell_read
    test rax, rax
    jle .close
    mov edi, DRAIN_MS
    cmp qword [rbx + USHELL.cancel], 0
    je .wait
.close:
    mov rdi, rbx
    call shell_close
.done:
    mov rdi, [rbx + USHELL.ctx]
    call [rbx + USHELL.on_done]
    LEAVE
.wait:
    lea rsi, [shell_tick]
    mov rdx, rbx
    call loop_timer_add
    mov [rbx + USHELL.timer], rax
    LEAVE

; tool_shell_message: the bashExecution message of an ended command, and the data an RPC
; client gets. Values of the vault are replaced in the message, which the model reads.
; in  rdi = USHELL*, rsi, rdx = command, ecx = excludeFromContext or -1
; out rax = message, rdx = data; both in .arena
FUNC tool_shell_message
    ENTER SNAP_size + 16
    %define v_msg_snap L(0)
    mov rbx, rdi
    mov r12, [rbx + USHELL.arena]
    mov r15d, ecx
    mov [L(SNAP_size)], rsi
    mov [L(SNAP_size + 8)], rdx
    lea rdi, [rbx + USHELL.cap]
    lea rsi, [v_msg_snap]
    call snapshot
    mov rdi, r12
    call json_new_obj
    mov r13, rax                    ; data
    mov rdi, r12
    mov rsi, [v_msg_snap + SNAP.out + STR.ptr]
    mov rdx, [v_msg_snap + SNAP.out + STR.len]
    call arena_dup
    JSETS r12, r13, "output", rax, rdx
    JSETB r12, r13, "truncated", [v_msg_snap + SNAP.truncated]
    cmp qword [rbx + USHELL.cap + CAP.log_path], 0
    je .no_log
    JSETS r12, r13, "fullOutputPath", [rbx + USHELL.cap + CAP.log_path], [rbx + USHELL.cap + CAP.log_len]
.no_log:
    JSETB r12, r13, "cancelled", [rbx + USHELL.cancel]
    cmp qword [rbx + USHELL.cancel], 0
    jne .message
    mov edi, [rbx + USHELL.status]
    call proc_exit_code
    mov r14d, eax
    JSETI r12, r13, "exitCode", r14
.message:
    mov rdi, r12
    call json_new_obj
    mov r14, rax
    LSTR rax, rdx, "bashExecution"
    JSETS r12, r14, "role", rax, rdx
    mov rdi, r12
    mov rsi, [L(SNAP_size)]
    mov rdx, [L(SNAP_size + 8)]
    call arena_dup
    JSETS r12, r14, "command", rax, rdx
    call time_now_ms
    JSETI r12, r14, "timestamp", rax
    lea rbx, [rbx + USHELL.cap]
    mov [L(SNAP_size)], rbx
    lea rbx, [message_keys]
.key:
    movzx edx, byte [rbx]
    test edx, edx
    jz .keys_done
    mov rdi, r13
    lea rsi, [rbx + 1]
    call json_get
    test rax, rax
    jz .next
    mov rdi, r12
    mov rsi, rax
    call json_clone
    mov r8, rax
    mov rdi, r12
    mov rsi, r14
    lea rdx, [rbx + 1]
    movzx ecx, byte [rbx]
    call json_set
.next:
    movzx eax, byte [rbx]
    lea rbx, [rbx + rax + 1]
    jmp .key
.keys_done:
    JSTR r14, "output"
    mov rdi, r12
    mov rsi, rax
    call pol_redact
    test rax, rax
    jz .clean
    JSETS r12, r14, "output", rax, rdx
.clean:
    test r15d, r15d
    js .out
    JSETB r12, r14, "excludeFromContext", r15
.out:
    mov rdi, [L(SNAP_size)]
    call cap_free
    mov rax, r14
    mov rdx, r13
    LEAVE

section .rodata
message_keys: db 6, "output", 8, "exitCode", 9, "cancelled", 9, "truncated", 14, "fullOutputPath", 0

section .bss
shell_chunk: resb 65536
