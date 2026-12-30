; Print and json modes: run_args in ../src/lib.rs after the agent is loaded, and input.rs
; (prompts, @file attachments).
%include "src/agent.inc"

LIMIT equ 16 * 1024 * 1024          ; most bytes of stdin or of one attachment

section .bss
alignb 8
o_line:     resb BUF_size           ; one event line
o_stdin:    resb BUF_size
o_first:    resb BUF_size           ; stdin, then files, then the first message
o_files:    resb BUF_size
o_images:   resq 1
o_prompts:  resb BUF_size           ; STR rows
o_signal:   resq 1
o_piped:    resb BUF_size           ; stdin as it comes
o_ended:    resq 1                  ; stdin is read, or a signal stopped that
o_failed:   resq 1                  ; the error that ended it
o_asked:    resq 1

section .text

; ag_line: write a node as one JSON line on stdout.  in rdi = node
FUNC ag_line
    ENTER
    mov r12, rdi
    mov qword [o_line + BUF.len], 0
    lea rdi, [o_line]
    mov rsi, r12
    call json_write
    lea rdi, [o_line]
    mov esi, 10
    call buf_byte
    mov rdi, [o_line + BUF.ptr]
    mov rsi, [o_line + BUF.len]
    call out_write
    LEAVE

PRIV on_event                       ; rdi = context, rsi = event
    mov rdi, rsi
    jmp ag_line

PRIV on_signal                      ; rdi = context, esi = signal
    sub rsp, 8
    movsxd rax, esi
    cmp qword [o_signal], 0
    jne .abort
    mov [o_signal], rax
    mov qword [o_ended], 1
.abort:
    call agent_abort
    add rsp, 8
    ret

; watch_signals: stop the run on SIGHUP, SIGINT and SIGTERM.
PRIV watch_signals
    push rbx
    lea rbx, [stop_signals]
.next:
    movzx edi, byte [rbx]
    test edi, edi
    jz .out
    lea rsi, [on_signal]
    xor edx, edx
    call loop_signal_add
    inc rbx
    jmp .next
.out:
    pop rbx
    ret

; release_signals: let them end the process, for reads that may block outside the loop.
PRIV release_signals
    push rbx
    lea rbx, [stop_signals]
.next:
    movzx edi, byte [rbx]
    test edi, edi
    jz .out
    call loop_signal_del
    inc rbx
    jmp .next
.out:
    pop rbx
    ret

section .rodata
stop_signals: db 1, 2, 15, 0        ; SIGHUP, SIGINT, SIGTERM
section .text

; stdin_ready: one read of stdin
PRIV stdin_ready
    ENTER
    lea rdi, [o_piped]
    mov esi, 65536
    call buf_reserve
    mov rsi, [o_piped + BUF.ptr]
    add rsi, [o_piped + BUF.len]
    xor edi, edi
    mov edx, 65536
    call sys_read
    cmp rax, -EAGAIN
    je .out
    test rax, rax
    js .failed
    jz .ended
    add [o_piped + BUF.len], rax
    cmp qword [o_piped + BUF.len], LIMIT
    jbe .out
    mov rax, -E_TOOBIG
.failed:
    mov [o_failed], rax
.ended:
    mov qword [o_ended], 1
.out:
    LEAVE

; read_stdin: what was piped in, trimmed as JavaScript trims. Read on the loop, so that a
; signal ends the wait for a writer that never closes the pipe.  out rax, rdx
PRIV read_stdin
    ENTER
    xor edi, edi
    call sys_isatty
    test eax, eax
    jnz .none
    xor edi, edi
    mov esi, 1                      ; EPOLLIN
    lea rdx, [stdin_ready]
    xor ecx, ecx
    call loop_fd_add
    mov r12, rax
    test rax, rax
    js .bad
    lea rdi, [o_ended]
    call loop_run_until
    xor edi, edi
    call loop_fd_del
    cmp qword [o_signal], 0
    jne .none
    mov r12, [o_failed]
    lea rdi, [o_stdin]
    mov rsi, [o_piped + BUF.ptr]
    mov rdx, [o_piped + BUF.len]
    call utf8_lossy
    lea rdi, [o_piped]
    call buf_free
    test r12, r12
    js .bad
    mov rdi, [o_stdin + BUF.ptr]
    mov rsi, [o_stdin + BUF.len]
    test rsi, rsi
    jz .none
    call str_trim_js
    LEAVE
.bad:
    mov rdi, r12
    call err_report
.none:
    xor eax, eax
    xor edx, edx
    LEAVE

; attach: one @file argument: an image block, or its text in o_files.
; in  rdi, rsi = name       out rax = 0, or -1 after printing why
PRIV attach
    ENTER 32
    mov r12, rdi
    mov r13, rsi
    lea rdi, [arena_perm]
    mov rsi, r12
    mov rdx, r13
    call path_from_input
    test rax, rax
    js .error
    lea rdi, [arena_perm]
    mov rsi, [ag_cwd + STR.ptr]
    mov rcx, rax
    mov r8, rdx
    mov rdx, [ag_cwd + STR.len]
    call path_resolve
    mov r12, rax
    mov r13, rdx
    lea rdi, [arena_perm]
    mov rsi, r12
    mov rdx, r13
    mov rcx, [ag_model]
    call media_image_block
    test rax, rax
    jle .text
    mov r14, rax
    mov rdi, [o_images]
    mov rsi, r14
    call json_push
    lea rbx, [o_files]
    BFMT rbx, '<file name="%s"></file>%c', r12, r13, 10
    jmp .ok
.text:
    lea rdi, [arena_perm]
    mov rsi, r12
    mov rdx, r13
    mov ecx, LIMIT
    call file_read
    cmp rax, -ENOENT
    je .missing
    cmp rax, -E_TOOBIG
    je .big
    test rax, rax
    js .unreadable
    mov r14, rax
    mov r15, rdx
    test rdx, rdx
    jz .ok
    mov rdi, rax
    mov rsi, rdx
    xor edx, edx
    call str_find_byte
    test rax, rax
    jns .binary
    cmp r15, 3
    jb .add
    cmp word [r14], 0xbbef
    jne .add
    cmp byte [r14 + 2], 0xbf
    jne .add
    add r14, 3
    sub r15, 3
.add:
    lea rbx, [o_files]
    BFMT rbx, '<file name="%s">%c', r12, r13, 10
    lea rdi, [o_files]
    mov rsi, r14
    mov rdx, r15
    call utf8_lossy
    lea rbx, [o_files]
    BFMT rbx, "%c</file>%c", 10, 10
.ok:
    xor eax, eax
    LEAVE
.missing:
    ERRLN "Error: File not found: %s", r12, r13
    jmp .fail
.big:
    ERRLN "Error: %s is larger than 16 MiB and cannot be attached", r12, r13
    jmp .fail
.binary:
    ERRLN "Error: %s is a binary file, and only text and PNG, JPEG, GIF, WebP or BMP images can be attached", r12, r13
    jmp .fail
.unreadable:
    mov rdi, rax
    call err_text
    mov r14, rax
    mov r15, rdx
    ERRLN "Error: Could not read file %s: %s", r12, r13, r14, r15
    jmp .fail
.error:
    mov rdi, rax
    call err_report
.fail:
    mov rax, -1
    LEAVE

; gather: the prompts of this run.  out rax = 0 / -1
PRIV gather
    ENTER
    mov r12, [ag_args]
    lea rdi, [arena_perm]
    call json_new_arr
    mov [o_images], rax
    call read_stdin
    mov r14, rax
    mov r15, rdx
    xor ebx, ebx
    cmp qword [o_signal], 0
    jne .ok
    cmp qword [r12 + ARGS.file_args + BUF.len], 0
    je .files_done
    call release_signals
.file:
    cmp rbx, [r12 + ARGS.file_args + BUF.len]
    jae .files_read
    mov rax, [r12 + ARGS.file_args + BUF.ptr]
    mov rdi, [rax + rbx + STR.ptr]
    mov rsi, [rax + rbx + STR.len]
    add rbx, STR_size
    call attach
    test rax, rax
    js .out
    jmp .file
.files_read:
    call watch_signals
.files_done:
    test r15, r15
    jz .add_files
    lea rdi, [o_first]
    mov rsi, r14
    mov rdx, r15
    call buf_append
.add_files:
    lea rdi, [o_first]
    mov rsi, [o_files + BUF.ptr]
    mov rdx, [o_files + BUF.len]
    call buf_append
    cmp qword [r12 + ARGS.messages + BUF.len], 0
    je .first
    mov rax, [r12 + ARGS.messages + BUF.ptr]
    lea rdi, [o_first]
    mov rsi, [rax + STR.ptr]
    mov rdx, [rax + STR.len]
    call buf_append
.first:
    cmp qword [o_first + BUF.len], 0
    je .rest
    lea rdi, [o_prompts]
    mov rsi, [o_first + BUF.ptr]
    mov rdx, [o_first + BUF.len]
    call buf_str
.rest:
    mov ebx, STR_size
.more:
    cmp rbx, [r12 + ARGS.messages + BUF.len]
    jae .ok
    mov rax, [r12 + ARGS.messages + BUF.ptr]
    lea rdi, [o_prompts]
    mov rsi, [rax + rbx + STR.ptr]
    mov rdx, [rax + rbx + STR.len]
    add rbx, STR_size
    call buf_str
    jmp .more
.ok:
    xor eax, eax
.out:
    LEAVE

; agent_prompts: the prompts of the command line, the @files in the first one, for the
; terminal.  Call it after agent_init and before the terminal takes over stdin and signals.
; out rax = BUF* of STR rows, rdx = images array; rax = -1 after printing why not
FUNC agent_prompts
    ENTER
    call gather
    mov r12, rax
    call release_signals
    mov rax, r12
    test rax, rax
    js .out
    lea rax, [o_prompts]
    mov rdx, [o_images]
.out:
    LEAVE

; last_message: the last message the model would see that is not a system message.
; out rax = node or 0
PRIV last_message
    ENTER
    lea rdi, [arena_perm]
    call ag_context
    mov rdi, rax
    call json_first
    mov rbx, rax
    xor r12d, r12d
.next:
    test rbx, rbx
    jz .out
    JSTR rbx, "role"
    STREQ rax, rdx, "system"
    jnz .skip
    mov r12, rbx
.skip:
    mov rbx, [rbx + JN.next]
    jmp .next
.out:
    mov rax, r12
    LEAVE

; unreachable: the words the chat uses when curl could not connect, else the error as it
; is; json mode keeps the provider's words.  in rdi = the assistant message, esi = json
PRIV explain
    ENTER 32
    mov r12, rdi
    mov [L(0)], rsi
    JSTR r12, "errorMessage"
    test rax, rax
    jz .reason
    test rdx, rdx
    jz .reason
    mov r13, rax
    mov r14, rdx
    cmp qword [L(0)], 0
    jne .plain
    mov rdi, rax
    mov rsi, rdx
    LSTR rdx, rcx, "curl: (7) "
    call str_starts
    test eax, eax
    jnz .connect
    mov rdi, r13
    mov rsi, r14
    LSTR rdx, rcx, "curl: (6) "
    call str_starts
    test eax, eax
    jz .plain
.connect:
    mov rdi, [ag_model]
    test rdi, rdi
    jz .plain
    JSTR [ag_model], "baseUrl"
    test rax, rax
    jz .plain
    ; host:port between "://" and the next slash
    mov r15, rax
    mov rbx, rdx
    mov rdi, rax
    mov rsi, rdx
    LSTR rdx, rcx, "://"
    call str_find
    test rax, rax
    js .plain
    add rax, 3
    add r15, rax
    sub rbx, rax
    mov rdi, r15
    mov rsi, rbx
    mov dl, '/'
    call str_find_byte
    test rax, rax
    js .host
    mov rbx, rax
.host:
    JSTR r12, "provider"
    mov r13, rax
    mov r14, rdx
    ERRLN "Could not reach %s (%s). Start it, or change its address in /provider.", r13, r14, r15, rbx
    LEAVE
.plain:
    ERRLN "%s", r13, r14
    LEAVE
.reason:
    JSTR r12, "stopReason"
    mov r13, rax
    mov r14, rdx
    ERRLN "Request %s", r13, r14
    LEAVE

; print_text: the text blocks of a reply, one per line.  in rdi = message; out eax = count
PRIV print_text
    ENTER
    xor r12d, r12d
    mov r13d, esi                   ; 1 to print them
    JGET rdi, "content"
    mov rdi, rax
    call json_first
    mov rbx, rax
.next:
    test rbx, rbx
    jz .out
    JSTR rbx, "type"
    STREQ rax, rdx, "text"
    jz .skip
    JSTR rbx, "text"
    test rax, rax
    jz .skip
    inc r12
    test r13d, r13d
    jz .skip
    mov rdi, rax
    mov rsi, rdx
    call out_line
.skip:
    mov rbx, [rbx + JN.next]
    jmp .next
.out:
    mov eax, r12d
    LEAVE

; outcome: the exit code, after printing what text mode prints.  in edi = 1 in json mode
PRIV outcome
    ENTER
    mov r12d, edi
    cmp qword [ag_failure + STR.ptr], 0
    je .saved
    ERRLN "%s", qword [ag_failure + STR.ptr], qword [ag_failure + STR.len]
    jmp .fail
.saved:
    cmp qword [ag_spent], 0
    je .ran
    mov eax, 3
    jmp .out
.ran:
    test r12d, r12d
    jz .look
    cmp qword [o_asked], 0
    je .ok
.look:
    call last_message
    test rax, rax
    jz .ok
    mov r13, rax
    JSTR r13, "role"
    STREQ rax, rdx, "assistant"
    jz .ok
    JSTR r13, "stopReason"
    mov r14, rax
    mov r15, rdx
    STREQ r14, r15, "error"
    jnz .failed
    STREQ r14, r15, "aborted"
    jnz .failed
    xor ebx, ebx
    STREQ r14, r15, "length"
    jz .print
    mov ebx, 1
    mov rdi, r13
    xor esi, esi
    call print_text
    test eax, eax
    jnz .print
    ERRLN "Stopped: the model reached its output limit before it answered. Try a lower thinking level or a smaller task."
    jmp .fail
.print:
    test r12d, r12d
    jnz .ok
    mov rdi, r13
    mov esi, 1
    call print_text
    test ebx, ebx
    jz .ok
    cmp qword [o_asked], 0
    je .ok
    ERRLN "The model reached its output limit, so the answer above may be incomplete. Try a lower thinking level or a smaller task."
.ok:
    xor eax, eax
    jmp .out
.failed:
    mov rdi, r13
    mov esi, r12d
    call explain
.fail:
    mov eax, 1
.out:
    LEAVE

; agent_run_print: text and json modes.  in rdi = ARGS*     out eax = exit code
FUNC agent_run_print
    ENTER 48
    mov r12, rdi
    call agent_init
    test rax, rax
    js .report
    xor r13d, r13d                  ; json mode
    STREQ [r12 + ARGS.mode + STR.ptr], [r12 + ARGS.mode + STR.len], "json"
    jz .signals
    mov r13d, 1
.signals:
    call watch_signals
    call gather
    test rax, rax
    js .fail
    cmp qword [o_signal], 0
    jne .done
    test r13d, r13d
    jz .prompts
    call sess_header
    test rax, rax
    jle .subscribe
    mov rdi, rax
    call ag_line
.subscribe:
    lea rdi, [on_event]
    xor esi, esi
    call agent_subscribe
.prompts:
    mov rax, [o_prompts + BUF.len]
    mov [o_asked], rax
    xor ebx, ebx
.prompt:
    cmp rbx, [o_prompts + BUF.len]
    jae .done
    cmp qword [o_signal], 0
    jne .done
    cmp qword [ag_spent], 0
    jne .done
    cmp qword [ag_failure + STR.ptr], 0
    jne .done
    mov r14, [o_prompts + BUF.ptr]
    add r14, rbx
    mov rdi, [r14 + STR.ptr]
    mov rsi, [r14 + STR.len]
    call ag_terminal_only
    test rax, rax
    jz .send
    ERRLN "/%s works only in the interactive terminal", rax, rdx
    jmp .fail
.send:
    mov rdi, [r14 + STR.ptr]
    mov rsi, [r14 + STR.len]
    xor edx, edx
    test rbx, rbx
    jnz .images
    mov rax, [o_images]
    cmp qword [rax + JN.len], 0
    je .images
    mov rdx, rax
.images:
    add rbx, STR_size
    call agent_prompt
    test rax, rax
    js .report
    lea rdi, [ag_idle]
    call loop_run_until
    jmp .prompt
.done:
    cmp qword [o_signal], 0
    je .outcome
    mov eax, [o_signal]
    add eax, 128
    jmp .out
.outcome:
    mov edi, r13d
    call outcome
    jmp .out
.report:
    mov rdi, rax
    call err_report
.fail:
    mov eax, 1
.out:
    LEAVE

section .rodata
; the slash commands of the terminal (editor_completion.rs BUILTINS), each between spaces
builtins:
    db " settings provider card theme help drive hive remote d agents undo secret-shield spend-bonus-credits"
    db " jobs preview model tree thinking favourites favorites scoped-models export import share bug copy name"
    db " session status wallet timp proof keeper copy-code rename tools todos panel tasks subagents workflow wf"
    db " codemode shells todo goal loop permissions peers fast freehand agent mode coordinator doc aside"
    db " tutorial journal sound changelog hotkeys fork clone trust login logout new clear compact resume"
    db " reload hooks reload-app exit context skills extensions cost price shortcuts keys quit free usage"
    db " buy-credits dashboard tos privacy-policy close-other-session invite referrals redeem feedback"
    db " whats-new update "
builtins_len equ $ - builtins

section .text

; ag_terminal_only: is a prompt a command only the terminal interface runs?
; in  rdi, rsi = prompt     out rax, rdx = its name; 0, 0 when it is not
FUNC ag_terminal_only
    ENTER 80
    test rsi, rsi
    jz .no
    cmp byte [rdi], '/'
    jne .no
    lea r12, [rdi + 1]
    lea r13, [rsi - 1]
    xor ebx, ebx
.name:
    cmp rbx, r13
    jae .found
    movzx eax, byte [r12 + rbx]
    cmp eax, ' '
    je .found
    cmp eax, 9
    jb .more
    cmp eax, 13
    jbe .found
.more:
    inc rbx
    cmp rbx, 40
    jbe .name
    jmp .no
.found:
    test rbx, rbx
    jz .no
    ; search for " name "
    mov byte [L(0)], ' '
    lea rdi, [L(1)]
    mov rsi, r12
    mov rdx, rbx
    call mem_copy
    mov byte [L(1) + rbx], ' '
    lea rdi, [builtins]
    mov esi, builtins_len
    lea rdx, [L(0)]
    lea rcx, [rbx + 2]
    call str_find
    test rax, rax
    js .no
    mov rax, r12
    mov rdx, rbx
    LEAVE
.no:
    xor eax, eax
    xor edx, edx
    LEAVE
