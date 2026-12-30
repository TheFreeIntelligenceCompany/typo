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
    .total     resq 1           ; bytes of decoded text
    .newlines  resq 1
    .ended     resq 1           ; the text ends with a newline
    .last      resq 1           ; bytes of the last line
    .began     resq 1           ; some text was decoded
    .log_fd    resq 1           ; -1 without a log
    .log_path  resq 1           ; NUL-terminated, or 0
    .log_len   resq 1
    .log_gone  resq 1           ; a write failed: no log any more
    .dirty     resq 1
    .sent_at   resq 1           ; when the last update went out, 0 before the first
    .raw       resb BUF_size    ; all bytes until a log takes them
    .carry     resb BUF_size    ; bytes not yet decoded
    .tail      resb BUF_size    ; the end of the decoded text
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
    mov qword [rbx + BASH.log_fd], -1
    mov r15, [r12 + TOOLCALL.arena]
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
    mov rsi, rax
    mov rdi, r15
    ZSTR rdx, "GIT_EDITOR"
    ZSTR rcx, "true"
    call put_env
    mov [v_env], rax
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
; in  rdi = BASH*, rsi, rdx = bytes
PRIV log_write
    push rbx
    mov rbx, rdi
    cmp qword [rbx + BASH.log_fd], 0
    jl .out
    mov rdi, [rbx + BASH.log_fd]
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
    mov rdi, [rbx + BASH.log_fd]
    call sys_close
    mov rdi, [rbx + BASH.log_path]
    mov rsi, [rbx + BASH.log_len]
    call file_unlink
    mov qword [rbx + BASH.log_fd], -1
    mov qword [rbx + BASH.log_path], 0
    mov qword [rbx + BASH.log_gone], 1
    pop rbx
    ret

; log_open: create the log and put everything read so far in it.  in rdi = BASH*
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
    mov [rbx + BASH.log_fd], rax
    mov rax, [rbx + BASH.head + OPH.call]
    mov rdi, [rax + TOOLCALL.arena]
    lea rsi, [v_log_open_path]
    call buf_dup
    mov [rbx + BASH.log_path], rax
    mov [rbx + BASH.log_len], rdx
    mov rdi, rbx
    mov rsi, [rbx + BASH.raw + BUF.ptr]
    mov rdx, [rbx + BASH.raw + BUF.len]
    call log_write
    jmp .out
.failed:
    mov qword [rbx + BASH.log_gone], 1
.out:
    lea rdi, [v_log_open_path]
    call buf_free
    lea rdi, [rbx + BASH.raw]
    call buf_free
    LEAVE

; take: account for bytes just read; none (rdx = 0) is the end.
; in  rdi = BASH*, rsi, rdx = bytes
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
    lea rdi, [rbx + BASH.carry]
    mov rsi, [v_take_bytes]
    mov rdx, [v_take_len]
    call buf_append
    mov r12, [rbx + BASH.carry + BUF.len]
    cmp qword [v_take_len], 0
    je .decode                      ; the end: what is held cannot be completed
    mov rdi, [rbx + BASH.carry + BUF.ptr]
    mov rsi, r12
    call partial_tail
    sub r12, rax
.decode:
    test r12, r12
    jz .decoded
    lea rdi, [v_take_text]
    mov rsi, [rbx + BASH.carry + BUF.ptr]
    mov rdx, r12
    call utf8_lossy
    lea rdi, [rbx + BASH.carry]
    mov rsi, r12
    call buf_consume
.decoded:
    mov r12, [v_take_text + BUF.ptr]
    mov r13, [v_take_text + BUF.len]
    cmp qword [rbx + BASH.began], 0
    jne .logging
    test r13, r13
    jz .logging
    mov qword [rbx + BASH.began], 1
    cmp r13, 3
    jb .logging
    cmp word [r12], 0xBBEF
    jne .logging
    cmp byte [r12 + 2], 0xBF
    jne .logging
    add r12, 3
    sub r13, 3
.logging:
    cmp qword [rbx + BASH.log_fd], 0
    jge .to_log
    cmp qword [rbx + BASH.log_gone], 0
    jne .counting
    lea rdi, [rbx + BASH.raw]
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
    add [rbx + BASH.total], r13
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
    add [rbx + BASH.newlines], rax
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
    mov [rbx + BASH.last], r14
    jmp .ended
.same_line:
    cmp qword [rbx + BASH.ended], 0
    je .longer
    mov qword [rbx + BASH.last], 0
.longer:
    add [rbx + BASH.last], r14
.ended:
    xor eax, eax
    cmp byte [r12 + r13 - 1], 10
    sete al
    mov [rbx + BASH.ended], rax
.limit:
    cmp qword [rbx + BASH.log_fd], 0
    jge .tail
    cmp qword [rbx + BASH.log_gone], 0
    jne .tail
    cmp qword [rbx + BASH.total], MAX_OUT
    ja .open
    mov rax, [rbx + BASH.newlines]
    mov rcx, [rbx + BASH.ended]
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
    lea rdi, [rbx + BASH.tail]
    mov rsi, r12
    mov rdx, r13
    call buf_append
    ; keep the byte before the window and an optional trailing newline
    mov rsi, [rbx + BASH.tail + BUF.len]
    sub rsi, MAX_OUT + 2
    jbe .dirty
    lea rdi, [rbx + BASH.tail]
    call buf_consume
.dirty:
    mov qword [rbx + BASH.dirty], 1
.done:
    lea rdi, [v_take_text]
    call buf_free
    LEAVE

; snapshot: what is shown of the output now.  in rdi = BASH*, rsi = SNAP* (filled; .out
; points into the tail)
PRIV snapshot
    ENTER 16
    mov rbx, rdi
    mov r12, rsi
    mov rdi, rsi
    mov esi, SNAP_size
    call mem_zero
    mov rax, [rbx + BASH.newlines]
    cmp qword [rbx + BASH.total], 0
    je .lines
    mov rcx, [rbx + BASH.ended]
    xor rcx, 1
    add rax, rcx
.lines:
    mov [r12 + SNAP.lines], rax
    mov r13, [rbx + BASH.tail + BUF.ptr]
    mov r14, [rbx + BASH.tail + BUF.len]
    cmp qword [rbx + BASH.total], MAX_OUT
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
; in  rdi = arena, rsi = BASH*, rdx = SNAP*     out rax = node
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
    JSETI rbx, r15, "totalBytes", [r12 + BASH.total]
    JSETI rbx, r15, "outputLines", [r13 + SNAP.out_lines]
    JSETI rbx, r15, "outputBytes", [r13 + SNAP.out_bytes]
    JSETB rbx, r15, "lastLinePartial", [r13 + SNAP.partial]
    JSETB rbx, r15, "firstLineExceedsLimit", 0
    JSETI rbx, r15, "maxLines", MAX_LINES
    JSETI rbx, r15, "maxBytes", MAX_OUT
    JSETN rbx, r14, "truncation", r15
.path:
    cmp qword [r12 + BASH.log_path], 0
    je .out
    JSETS rbx, r14, "fullOutputPath", [r12 + BASH.log_path], [r12 + BASH.log_len]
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
    mov rdi, rbx
    lea rsi, [v_send_update_snap]
    call snapshot
    lea rdi, [arena_tmp]
    mov rsi, [v_send_update_snap + SNAP.out + STR.ptr]
    mov rdx, [v_send_update_snap + SNAP.out + STR.len]
    call tool_text_result
    mov r14, rax
    lea rdi, [arena_tmp]
    mov rsi, rbx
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
    call take
    call time_mono_ms
    mov [rbx + BASH.read_at], rax
    mov r14d, 1
    jmp .unmap
.ended:
    mov rdi, rbx
    mov rsi, r12
    xor edx, edx
    call take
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
; in  rdi = BUF*, rsi = BASH*, rdx = SNAP*, rcx, r8 = text for no output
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
    mov rsi, [r12 + BASH.last]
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
    cmp qword [r12 + BASH.log_path], 0
    je .close
    mov rdi, rbx
    LSTR rsi, rdx, ". Full output: "
    call buf_append
    mov rdi, rbx
    mov rsi, [r12 + BASH.log_path]
    mov rdx, [r12 + BASH.log_len]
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
; in  rdi = arena, rsi = BASH*, rdx = SNAP*     out rax = node or -E_MSG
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
    cmp qword [rbx + BASH.log_path], 0
    jne .file
    mov rdi, r15
    mov rsi, [r12 + SNAP.out + STR.ptr]
    mov rdx, [r12 + SNAP.out + STR.len]
    call arena_dup
    JSETS r15, r13, "output", rax, rdx
    JSETB r15, r13, "truncated", [r12 + SNAP.truncated]
    jmp .done
.file:
    mov rdi, [rbx + BASH.log_path]
    mov rsi, [rbx + BASH.log_len]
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
    lea rsi, [rbx + BASH.raw]
    xor edx, edx
    call fd_read_all
    lea rdi, [v_structured_text]
    mov rsi, [rbx + BASH.raw + BUF.ptr]
    mov rdx, [rbx + BASH.raw + BUF.len]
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
    JSETS r15, r13, "full_output_path", [rbx + BASH.log_path], [rbx + BASH.log_len]
.done:
    lea rdi, [v_structured_text]
    call buf_free
    mov rax, r13
    LEAVE
.failed:
    mov rdi, rax
    ZSTR rsi, "open"
    mov rdx, [rbx + BASH.log_path]
    mov rcx, [rbx + BASH.log_len]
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
    xor esi, esi
    xor edx, edx
    call take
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
    mov rdi, rbx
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
    mov rsi, rbx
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
    cmp qword [rbx + BASH.log_path], 0
    je .logged
    mov rdi, [rbx + BASH.log_path]
    mov rsi, [rbx + BASH.log_len]
    call file_kind
    cmp eax, S_IFREG
    je .logged
    mov qword [rbx + BASH.log_path], 0
.logged:
    lea rdi, [v_finish_text]
    mov rsi, rbx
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
    mov rsi, rbx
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
    mov rsi, rbx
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
    cmp qword [rbx + BASH.log_fd], 0
    jl .no_log
    mov rdi, [rbx + BASH.log_fd]
    call sys_close
.no_log:
    lea rdi, [v_finish_text]
    call buf_free
    lea rdi, [rbx + BASH.raw]
    call buf_free
    lea rdi, [rbx + BASH.carry]
    call buf_free
    lea rdi, [rbx + BASH.tail]
    call buf_free
    mov rdi, rbx
    mov rsi, r12
    mov edx, r13d
    call tool_op_finish
    LEAVE
