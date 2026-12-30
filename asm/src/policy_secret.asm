; Module "policy": `typo secret`, the private vault for tokens and passwords
; (secret_command.rs): the command, `${NAME}` lookups and the redaction of tool output.
%include "src/policy.inc"
API pol_secret_name, pol_secret_lookup, pol_redact

TCGETS  equ 0x5401
TCSETS  equ 0x5402
TCSETSF equ 0x5404
SECRET_O_RDWR equ 2
T_ISIG   equ 0x1
T_ICANON equ 0x2
T_ECHO   equ 0x8
T_IEXTEN equ 0x8000
T_LFLAG  equ 12
T_CC     equ 17
VTIME    equ 5
VMIN     equ 6

section .bss
alignb 16
sec_arena:  resb ARENA_size         ; the vault as read, and what is made from it
sec_out:    resb BUF_size
sec_line:   resb BUF_size           ; the value being typed or read
termios:    resb 64
saved:      resb 64
lockfd:     resq 1

section .rodata
help:
    db "Usage:", 10
    db "  typo secret set <NAME> [--clipboard | --stdin] [--keep-clipboard]", 10
    db "  typo secret list [--json]", 10
    db "  typo secret rm <NAME>", 10
    db "  typo secret get <NAME> [--show]", 10
    db "  typo secret run <NAME | ENV=NAME>... -- <command> [args...]", 10
    db "  typo secret path", 10, 10
    db "Keep tokens and passwords out of chats, shell history and config files.", 10, 10
    db "Commands:", 10
    db "  set       Store a value. Without a flag it reads a hidden prompt on the terminal. --stdin reads", 10
    db "            standard input; --clipboard reads the clipboard and then clears it (--keep-clipboard", 10
    db "            leaves it). The value is never printed.", 10
    db "  list      Show names, lengths and update times. Never values.", 10
    db "  rm        Delete a value.", 10
    db "  get       Print a value to a pipe or file, for `!typo secret get NAME` in config. It refuses a", 10
    db "            terminal unless --show is given.", 10
    db "  run       Run a command with secrets in its environment: `NAME` as $NAME, or `ENV=NAME` as $ENV.", 10
    db "  path      Print the vault file's location.", 10, 10
    db "Names are letters, digits and underscores. In `mcp.json` and `models.json`, ${NAME} falls back to", 10
    db "the vault when the environment variable is not set."
help_len equ $ - help

align 8
%macro PROG 3-4 0
    [section .rodata.str]
    %%a: db %1, 0
    %%b: db %2, 0
    %%c: db %3, 0
  %ifnidn %4, 0
    %%d: db %4, 0
  %endif
    __SECT__
  align 8
    %%argv: dq %%a, %%b, %%c
  %ifnidn %4, 0
    dq %%d
  %endif
    dq 0
%endmacro
; the clipboard tools, each a NULL-ended argv; readers, then clearers with a flag that says
; whether empty standard input is needed
paste_wl:    dq s_wlpaste, s_nonewline, 0
paste_xclip: dq s_xclip, s_selection, s_clipboard, s_o, 0
paste_xsel:  dq s_xsel, s_lclipboard, s_output, 0
copy_wl:     dq s_wlcopy, s_clear, 0
copy_xclip:  dq s_xclip, s_selection, s_clipboard, s_i, 0
copy_xsel:   dq s_xsel, s_lclipboard, s_lclear, 0
readers:     dq paste_wl, paste_xclip, paste_xsel, 0
clearers:    dq copy_wl, copy_xclip, copy_xsel, 0
s_wlpaste:    db "wl-paste", 0
s_nonewline:  db "--no-newline", 0
s_xclip:      db "xclip", 0
s_selection:  db "-selection", 0
s_clipboard:  db "clipboard", 0
s_o:          db "-o", 0
s_i:          db "-i", 0
s_xsel:       db "xsel", 0
s_lclipboard: db "--clipboard", 0
s_output:     db "--output", 0
s_wlcopy:     db "wl-copy", 0
s_clear:      db "--clear", 0
s_lclear:     db "--clear", 0
s_devtty:     db "/dev/tty", 0

section .text

; pol_secret_name: a name an environment variable may have?  in rdi, rsi      out eax
FUNC pol_secret_name
    xor eax, eax
    lea rdx, [rsi - 1]
    cmp rdx, 63
    ja .out
    xor ecx, ecx
.next:
    mov dl, [rdi + rcx]
    cmp dl, '_'
    je .ok
    mov r8b, dl
    or r8b, 0x20
    sub r8b, 'a'
    cmp r8b, 26
    jb .ok
    test rcx, rcx
    jz .out
    sub dl, '0'
    cmp dl, 10
    jae .out
.ok:
    inc rcx
    cmp rcx, rsi
    jb .next
    mov eax, 1
.out:
    ret

; vault_path: out rax, rdx = <agent folder>/<name> (rdi, rsi), or rax = -E
PRIV vault_path
    ENTER
    mov r12, rdi
    mov r13, rsi
    call env_agent_dir
    test rax, rax
    js .out
    mov rsi, rax
    lea rdi, [sec_arena]
    mov rcx, r12
    mov r8, r13
    call path_join
.out:
    LEAVE

; load: the vault.  out rax = an object, or -E_MSG
PRIV load
    ENTER STAT_size + 16
    LSTR rdi, rsi, "secrets.json"
    call vault_path
    test rax, rax
    js .out
    mov r12, rax
    mov r13, rdx
    lea rdi, [sec_arena]
    mov rsi, rax
    mov rcx, 64 << 20
    call file_read
    test rax, rax
    jns .read
    cmp rax, -ENOENT
    je .empty
    mov rdi, rax
    call err_text
    ERRF "Cannot read %s: %s", r12, r13, rax, rdx
    jmp .out
.read:
    mov r14, rax
    mov r15, rdx
    mov rdi, rax
    mov rsi, rdx
    call utf8_check
    cmp rax, r15
    je .text
    ERRF "Cannot read %s: stream did not contain valid UTF-8", r12, r13
    jmp .out
.text:
    mov rdi, r14
    mov rsi, r15
    call str_trim_js
    test rdx, rdx
    jz .empty
    lea rdi, [sec_arena]
    mov rsi, r14
    mov rdx, r15
    call json_parse
    test rax, rax
    jns .parsed
    mov rdi, rax
    call err_text
    ERRF "Cannot read %s: %s", r12, r13, rax, rdx
    jmp .out
.parsed:
    cmp byte [rax + JN.type], JT_OBJ
    je .out
    ERRF "%s must contain a JSON object", r12, r13
    jmp .out
.empty:
    lea rdi, [sec_arena]
    call json_new_obj
.out:
    LEAVE

; value_of: the value stored under a name.  in rdi = vault, rsi, rdx = name
; out rax, rdx = the text, 0 when there is none or it is empty
PRIV value_of
    sub rsp, 8
    call json_get
    mov rdi, rax
    LSTR rsi, rdx, "value"
    call json_get
    mov rdi, rax
    call json_str
    test rdx, rdx
    jnz .out
    xor eax, eax
.out:
    add rsp, 8
    ret

; pol_secret_lookup: a secret for `${NAME}` in configuration.
; in  rdi = ARENA* for the result, rsi, rdx = name      out rax, rdx = value, or rax = 0
FUNC pol_secret_lookup
    ENTER
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    mov rdi, rsi
    mov rsi, rdx
    call pol_secret_name
    test eax, eax
    jz .none
    lea rdi, [sec_arena]
    call arena_reset
    call load
    test rax, rax
    js .none
    mov rdi, rax
    mov rsi, r12
    mov rdx, r13
    call value_of
    test rax, rax
    jz .none
    mov rdi, rbx
    mov rsi, rax
    call arena_dup
    LEAVE
.none:
    xor eax, eax
    xor edx, edx
    LEAVE

; pol_redact: every value of the vault in a text, of 8 characters and more, becomes
; "[secret NAME]".
; in  rdi = ARENA* for the result, rsi, rdx = text
; out rax, rdx = the new text, or rax = 0 when there was nothing to replace
FUNC pol_redact
    ENTER 80
%define ARN L(0)
%define TEXT L(8)
%define LEN L(16)
%define MARKS L(24)          ; per position {length of the longest match, its entry}
%define FOUND L(32)
%define VAL L(40)
%define VLEN L(48)
%define STEP L(56)
    mov [ARN], rdi
    mov [TEXT], rsi
    mov [LEN], rdx
    mov qword [MARKS], 0
    test rdx, rdx
    jz .none
    lea rdi, [sec_arena]
    call arena_reset
    call load
    test rax, rax
    js .none
    mov rdi, rax
    call json_first
    mov rbx, rax                    ; entry
.entry:
    test rbx, rbx
    jz .scanned
    mov rdi, rbx
    LSTR rsi, rdx, "value"
    call json_get
    mov rdi, rax
    call json_str
    test rax, rax
    jz .next
    mov [VAL], rax
    mov [VLEN], rdx
    mov rdi, rax
    mov rsi, rdx
    call utf8_count
    cmp rax, 8
    jb .next
    ; how far the next search starts
    mov rax, [VAL]
    movzx eax, byte [rax]
    mov ecx, 1
    cmp al, 0xc0
    jb .stepped
    inc ecx
    cmp al, 0xe0
    jb .stepped
    inc ecx
    cmp al, 0xf0
    jb .stepped
    inc ecx
.stepped:
    mov [STEP], rcx
    xor r12d, r12d                  ; from
.find:
    cmp r12, [LEN]
    jae .next
    mov rdi, [TEXT]
    add rdi, r12
    mov rsi, [LEN]
    sub rsi, r12
    mov rdx, [VAL]
    mov rcx, [VLEN]
    call str_find
    test rax, rax
    js .next
    add r12, rax                    ; at
    cmp qword [MARKS], 0
    jne .mark
    lea rdi, [sec_arena]
    mov rsi, [LEN]
    shl rsi, 4
    call arena_zalloc
    mov [MARKS], rax
.mark:
    mov rax, r12
    shl rax, 4
    add rax, [MARKS]
    mov rcx, [VLEN]
    cmp rcx, [rax]
    jbe .found
    mov [rax], rcx
    mov [rax + 8], rbx
.found:
    add r12, [STEP]
    jmp .find
.next:
    mov rbx, [rbx + JN.next]
    jmp .entry
.scanned:
    cmp qword [MARKS], 0
    je .none
    mov qword [sec_out + BUF.len], 0
    xor r12d, r12d                  ; position
    xor r13d, r13d                  ; copied up to
    xor r14d, r14d                  ; end of the run, 0 none
    xor r15d, r15d                  ; longest match of the run
    xor ebx, ebx                    ; its entry
.walk:
    test r14, r14
    jz .starts
    cmp r12, r14
    jb .starts
    call .emit                      ; the run has ended
.starts:
    cmp r12, [LEN]
    jae .last
    mov rax, r12
    shl rax, 4
    add rax, [MARKS]
    mov rcx, [rax]
    test rcx, rcx
    jz .step
    lea rdx, [r12 + rcx]            ; its end
    test r14, r14
    jnz .extend
    ; a new run: the text before it
    mov [VAL], rcx
    mov [VLEN], rdx
    mov r15, [rax + 8]
    lea rdi, [sec_out]
    mov rsi, [TEXT]
    add rsi, r13
    mov rdx, r12
    sub rdx, r13
    call buf_append
    mov rbx, r15
    mov r15, [VAL]
    mov r14, [VLEN]
    jmp .step
.extend:
    cmp rdx, r14
    cmovb rdx, r14
    mov r14, rdx
    cmp rcx, r15
    jbe .step
    mov r15, rcx
    mov rbx, [rax + 8]
.step:
    inc r12
    jmp .walk
.emit:
    sub rsp, 8
    lea rdi, [sec_out]
    LSTR rsi, rdx, "[secret "
    call buf_append
    lea rdi, [sec_out]
    mov rsi, [rbx + JN.key]
    mov rdx, [rbx + JN.klen]
    call buf_append
    lea rdi, [sec_out]
    mov esi, ']'
    call buf_byte
    mov r13, r14
    xor r14d, r14d
    add rsp, 8
    ret
.last:
    test r14, r14
    jz .tail
    call .emit
.tail:
    lea rdi, [sec_out]
    mov rsi, [TEXT]
    add rsi, r13
    mov rdx, [LEN]
    sub rdx, r13
    call buf_append
    mov rdi, [ARN]
    lea rsi, [sec_out]
    call buf_dup
    LEAVE
.none:
    xor eax, eax
    xor edx, edx
    LEAVE
%undef ARN
%undef TEXT
%undef LEN
%undef MARKS
%undef FOUND
%undef VAL
%undef VLEN
%undef STEP

; change_lock: make the agent folder and lock the vault.  out rax = 0 / -E_MSG
PRIV change_lock
    ENTER
    call env_agent_dir
    test rax, rax
    js .io
    mov rdi, rax
    mov rsi, rdx
    mov edx, 0o777
    call dir_make_all
    test rax, rax
    js .io
    LSTR rdi, rsi, ".secrets.lock"
    call vault_path
    mov rdi, rax
    mov rsi, rdx
    xor edx, edx
    mov ecx, 1
    call file_lock
    test rax, rax
    js .io
    mov [lockfd], rax
    xor eax, eax
    LEAVE
.io:
    mov rdi, rax
    call err_text
    ERRF "%s", rax, rdx
    LEAVE

; save: write the vault.  in rdi = object     out rax = 0 / -E_MSG
PRIV save
    ENTER
    mov rbx, rdi
    mov qword [sec_out + BUF.len], 0
    lea rdi, [sec_out]
    mov rsi, rbx
    mov edx, 2
    call json_write_pretty
    LSTR rdi, rsi, "secrets.json"
    call vault_path
    mov rdi, rax
    mov rsi, rdx
    mov rdx, [sec_out + BUF.ptr]
    mov rcx, [sec_out + BUF.len]
    xor r8d, r8d
    call file_write_atomic
    test rax, rax
    jns .out
    cmp rax, -E_MSG
    je .out
    mov rdi, rax
    call err_text
    ERRF "%s", rax, rdx
.out:
    mov rbx, rax
    mov edi, [lockfd]
    call sys_close
    mov rax, rbx
    LEAVE

; say: a line on stdout.  in rdi, rsi
PRIV say
    jmp out_line

; fail: a message with the help after it.  in rdi, rsi = the first line      out eax = 1
PRIV with_help
    ENTER
    LSTR rdx, rcx, ""
    ERRLN "%s", rdi, rsi
    ERRLN ""
    mov edi, 2
    lea rsi, [help]
    mov edx, help_len
    call sys_write_all
    mov edi, 2
    LSTR rsi, rdx, 10
    call sys_write_all
    mov eax, 1
    LEAVE

; ---- reading a value ----

; read_hidden: a line from the terminal with echo off, into [sec_line].
; in  rdi, rsi = prompt     out rax = 0 / -E_MSG
PRIV read_hidden
    ENTER 4096 + 64
%define PROMPT L(4096)
%define PLEN L(4104)
%define FD L(4112)
%define RESULT L(4120)
%define GOT L(4128)
%define AT L(4136)
    mov [PROMPT], rdi
    mov [PLEN], rsi
    LSTR rdi, rsi, "/dev/tty"
    mov edx, SECRET_O_RDWR
    xor ecx, ecx
    call sys_open
    test rax, rax
    js .io
    mov [FD], rax
    mov edi, eax
    mov esi, TCGETS
    lea rdx, [saved]
    SYSCALL SYS_ioctl
    test rax, rax
    js .io
    lea rdi, [termios]
    lea rsi, [saved]
    mov edx, 64
    call mem_copy
    and dword [termios + T_LFLAG], ~(T_ECHO | T_ISIG | T_ICANON | T_IEXTEN)
    mov byte [termios + T_CC + VMIN], 1
    mov byte [termios + T_CC + VTIME], 0
    mov edi, [FD]
    mov esi, TCSETSF
    lea rdx, [termios]
    SYSCALL SYS_ioctl
    test rax, rax
    js .io
    mov edi, [FD]
    mov rsi, [PROMPT]
    mov rdx, [PLEN]
    call sys_write_all
    mov qword [sec_line + BUF.len], 0
    mov qword [RESULT], 0
.read:
    mov edi, [FD]
    lea rsi, [L(0)]
    mov edx, 4096
    call sys_read
    test rax, rax
    js .failed
    jz .done
    mov [GOT], rax
    mov qword [AT], 0
.byte:
    mov rcx, [AT]
    cmp rcx, [GOT]
    jae .read
    inc qword [AT]
    movzx eax, byte [L(rcx)]
    cmp al, 3
    je .cancel
    cmp al, 4
    je .done
    cmp al, 13
    je .enter
    cmp al, 10
    je .enter
    cmp al, 21
    je .kill
    cmp al, 8
    je .erase
    cmp al, 127
    je .erase
    lea rdi, [sec_line]
    mov esi, eax
    call buf_byte
    jmp .byte
.kill:
    mov qword [sec_line + BUF.len], 0
    jmp .byte
.erase:                             ; one character, which may be several bytes
    mov rcx, [sec_line + BUF.len]
    test rcx, rcx
    jz .byte
    dec rcx
    mov [sec_line + BUF.len], rcx
    mov rax, [sec_line + BUF.ptr]
    mov al, [rax + rcx]
    and al, 0xc0
    cmp al, 0x80
    je .erase
    jmp .byte
.cancel:
    ERRF "Cancelled."
    mov [RESULT], rax
    jmp .done
.enter:
    ; does anything but line endings follow? all of a paste is taken from the terminal
    xor ebx, ebx
    mov rcx, [AT]
.rest:
    cmp rcx, [GOT]
    jae .drain
    mov al, [L(rcx)]
    inc rcx
    cmp al, 13
    je .rest
    cmp al, 10
    je .rest
    mov ebx, 1
    jmp .rest
.drain:
    mov byte [termios + T_CC + VMIN], 0
    mov byte [termios + T_CC + VTIME], 1
    mov edi, [FD]
    mov esi, TCSETS
    lea rdx, [termios]
    SYSCALL SYS_ioctl
.more:
    mov edi, [FD]
    lea rsi, [L(0)]
    mov edx, 4096
    call sys_read
    test rax, rax
    js .failed
    jz .quiet
    xor ecx, ecx
.scan:
    mov dl, [L(rcx)]
    cmp dl, 13
    je .eol
    cmp dl, 10
    je .eol
    mov ebx, 1
.eol:
    inc rcx
    cmp rcx, rax
    jb .scan
    jmp .more
.quiet:
    test ebx, ebx
    jz .done
    ERRF "The pasted value has more than one line, so nothing was stored. Pipe it in with --stdin, or copy it and use --clipboard."
    mov [RESULT], rax
    jmp .done
.failed:
    mov rdi, rax
    call err_text
    ERRF "%s", rax, rdx
    mov [RESULT], rax
.done:
    mov edi, [FD]
    mov esi, TCSETSF
    lea rdx, [saved]
    SYSCALL SYS_ioctl
    mov edi, [FD]
    LSTR rsi, rdx, 10
    call sys_write_all
    mov edi, [FD]
    call sys_close
    cmp qword [RESULT], 0
    jne .out
    mov rdi, [sec_line + BUF.ptr]
    mov rsi, [sec_line + BUF.len]
    call utf8_check
    cmp rax, [sec_line + BUF.len]
    je .out
    ERRF "The value is not valid text"
    mov [RESULT], rax
.out:
    mov rax, [RESULT]
    LEAVE
.io:
    mov rdi, rax
    call err_text
    ERRF "%s", rax, rdx
    LEAVE
%undef PROMPT
%undef PLEN
%undef FD
%undef RESULT
%undef GOT
%undef AT

; clipboard_read: into [sec_line].  out rax = 0 / -E_MSG
PRIV clipboard_read
    ENTER CAPTURE_size + 16
    lea rbx, [readers]
.next:
    mov r12, [rbx]
    test r12, r12
    jz .none
    add rbx, 8
    lea rdi, [L(0)]
    mov esi, CAPTURE_size
    call mem_zero
    mov [L(0) + CAPTURE.argv], r12
    mov qword [sec_line + BUF.len], 0
    lea rax, [sec_line]
    mov [L(0) + CAPTURE.out], rax
    lea rdi, [L(0)]
    call proc_capture
    test rax, rax
    jnz .next
    cmp qword [L(0) + CAPTURE.status], 0
    jne .next
    mov rdi, [sec_line + BUF.ptr]
    mov rsi, [sec_line + BUF.len]
    call utf8_check
    cmp rax, [sec_line + BUF.len]
    je .ok
    ERRF "The clipboard does not hold text"
    LEAVE
.ok:
    xor eax, eax
    LEAVE
.none:
    ERRF "Could not read the clipboard: no clipboard tool worked (pbpaste, wl-paste, xclip, xsel or PowerShell)."
    LEAVE

; clipboard_clear: out eax = 1 when a tool did it
PRIV clipboard_clear
    ENTER CAPTURE_size + 16
    lea rbx, [clearers]
.next:
    mov r12, [rbx]
    xor eax, eax
    test r12, r12
    jz .out
    add rbx, 8
    lea rdi, [L(0)]
    mov esi, CAPTURE_size
    call mem_zero
    mov [L(0) + CAPTURE.argv], r12
    lea rdi, [L(0)]
    call proc_capture
    test rax, rax
    jnz .next
    cmp qword [L(0) + CAPTURE.status], 0
    jne .next
    mov eax, 1
.out:
    LEAVE

; ---- the commands ----
; each: rbx = arguments (STR), r12 = how many are left; out eax = exit code, or rax = -E

%macro ARG_IS 2                     ; index, text: ZF clear when the argument is the text
    mov rax, %1
    shl rax, 4
    STREQ [rbx + rax], [rbx + rax + 8], %2
%endmacro

PRIV cmd_set
    ENTER 64
%define NAME L(0)
%define NLEN L(8)
%define CLIP L(16)
%define STDIN L(24)
%define KEEP L(32)
    xor eax, eax
    mov [NAME], rax
    mov [CLIP], rax
    mov [STDIN], rax
    mov [KEEP], rax
    xor r13d, r13d
.arg:
    cmp r13, r12
    jae .parsed
    mov rax, r13
    shl rax, 4
    mov r14, [rbx + rax]
    mov r15, [rbx + rax + 8]
    inc r13
    ISWORD r14, r15, "--clipboard"
    jz .stdin
    mov qword [CLIP], 1
    jmp .arg
.stdin:
    ISWORD r14, r15, "--stdin"
    jz .keep
    mov qword [STDIN], 1
    jmp .arg
.keep:
    ISWORD r14, r15, "--keep-clipboard"
    jz .flag
    mov qword [KEEP], 1
    jmp .arg
.flag:
    test r15, r15
    jz .value
    cmp byte [r14], '-'
    jne .value
    LSTR rdi, rsi, "Unknown option "
    CAT rdi, rsi, r14, r15, qword 0, qword 0
    mov rdi, rax
    mov rsi, rdx
    call with_help
    LEAVE
.value:
    cmp qword [NAME], 0
    jne .two
    mov [NAME], r14
    mov [NLEN], r15
    jmp .arg
.two:
    LSTR rdi, rsi, "Expected one name"
    call with_help
    LEAVE
.parsed:
    cmp qword [NAME], 0
    jne .named
    ERRF "Missing secret name"
    LEAVE
.named:
    mov rdi, [NAME]
    mov rsi, [NLEN]
    call pol_secret_name
    test eax, eax
    jnz .valid
    ERRF "A secret name is letters, digits and underscores, starting with a letter or underscore."
    LEAVE
.valid:
    cmp qword [CLIP], 0
    je .one
    cmp qword [STDIN], 0
    je .clip
    ERRF "Use either --clipboard or --stdin"
    LEAVE
.clip:
    call clipboard_read
    jmp .got
.one:
    cmp qword [STDIN], 0
    je .tty
.pipe:
    mov qword [sec_line + BUF.len], 0
    xor edi, edi
    lea rsi, [sec_line]
    xor edx, edx
    call fd_read_all
    test rax, rax
    js .readfail
    mov rdi, [sec_line + BUF.ptr]
    mov rsi, [sec_line + BUF.len]
    call utf8_check
    cmp rax, [sec_line + BUF.len]
    je .value_read
    ERRF "stream did not contain valid UTF-8"
    LEAVE
.readfail:
    mov rdi, rax
    call err_text
    ERRF "%s", rax, rdx
    LEAVE
.tty:
    xor edi, edi
    call sys_isatty
    test eax, eax
    jnz .prompt
    ERRF "Nothing to read from. Pass --stdin or --clipboard, or run this in a terminal."
    LEAVE
.prompt:
    mov qword [sec_out + BUF.len], 0
    lea r13, [sec_out]
    BFMT r13, "Paste the value for %s (input is hidden): ", qword [NAME], qword [NLEN]
    mov rdi, [sec_out + BUF.ptr]
    mov rsi, [sec_out + BUF.len]
    call read_hidden
.got:
    test rax, rax
    js .out
.value_read:
    ; one trailing newline comes from `echo` or the Enter key; others are content
    mov rax, [sec_line + BUF.ptr]
    mov rcx, [sec_line + BUF.len]
    test rcx, rcx
    jz .empty
    cmp byte [rax + rcx - 1], 10
    jne .stored
    dec rcx
    test rcx, rcx
    jz .trimmed
    cmp byte [rax + rcx - 1], 13
    jne .trimmed
    dec rcx
.trimmed:
    mov [sec_line + BUF.len], rcx
    test rcx, rcx
    jz .empty
.stored:
    mov rdi, [sec_line + BUF.ptr]
    mov rsi, [sec_line + BUF.len]
    call utf8_count
    mov r13, rax                    ; characters
    call change_lock
    test rax, rax
    js .out
    call load
    test rax, rax
    js .out
    mov r14, rax                    ; vault
    lea rdi, [sec_arena]
    call json_new_obj
    mov r15, rax
    lea rdi, [sec_arena]
    mov rsi, [sec_line + BUF.ptr]
    mov rdx, [sec_line + BUF.len]
    call arena_dup
    lea rdi, [sec_arena]
    JSETS rdi, r15, "value", rax, rdx
    call time_now_ms
    lea rdi, [sec_arena]
    JSETI rdi, r15, "updatedAt", rax
    lea rdi, [sec_arena]
    mov rsi, r14
    mov rdx, [NAME]
    mov rcx, [NLEN]
    mov r8, r15
    call json_set
    mov rdi, r14
    call save
    test rax, rax
    js .out
    ; the typed value does not stay in memory
    mov rdi, [sec_line + BUF.ptr]
    mov rsi, [sec_line + BUF.len]
    call mem_zero
    mov qword [sec_out + BUF.len], 0
    lea r15, [sec_out]
    BFMT r15, "Stored %s (%u characters)", qword [NAME], qword [NLEN], r13
    cmp qword [CLIP], 0
    je .dot
    cmp qword [KEEP], 0
    jne .dot
    call clipboard_clear
    test eax, eax
    jz .yourself
    BFMT r15, " from the clipboard. The clipboard was cleared."
    jmp .print
.yourself:
    BFMT r15, " from the clipboard. Clear the clipboard yourself."
    jmp .print
.dot:
    BFMT r15, "."
.print:
    mov rdi, [sec_out + BUF.ptr]
    mov rsi, [sec_out + BUF.len]
    call say
    xor eax, eax
.out:
    LEAVE
.empty:
    ERRF "The value is empty, so nothing was stored."
    LEAVE
%undef NAME
%undef NLEN
%undef CLIP
%undef STDIN
%undef KEEP

; by name, in byte order
PRIV compare_keys
    mov r8, [rdi]
    mov r9, [rsi]
    mov rdi, [r8 + JN.key]
    mov rsi, [r8 + JN.klen]
    mov rdx, [r9 + JN.key]
    mov rcx, [r9 + JN.klen]
    jmp str_cmp

PRIV cmd_list
    ENTER 64
%define JSONOUT L(0)
%define ROWS L(8)            ; BUF of node pointers
%define I L(32)
    xor eax, eax
    mov [JSONOUT], rax
    mov [ROWS], rax
    mov [ROWS + 8], rax
    mov [ROWS + 16], rax
    mov [I], rax
    xor r13d, r13d
.arg:
    cmp r13, r12
    jae .loaded
    ARG_IS r13, "--json"
    jz .nope
    mov qword [JSONOUT], 1
.nope:
    inc r13
    jmp .arg
.loaded:
    call load
    test rax, rax
    js .out
    mov rdi, rax
    call json_first
    mov r14, rax
.collect:
    test r14, r14
    jz .sort
    mov [L(40)], r14
    lea rdi, [ROWS]
    lea rsi, [L(40)]
    mov edx, 8
    call buf_append
    mov r14, [r14 + JN.next]
    jmp .collect
.sort:
    mov rdi, [ROWS]
    mov rsi, [ROWS + 8]
    shr rsi, 3
    mov edx, 8
    lea rcx, [compare_keys]
    xor r8d, r8d
    call mem_sort
    mov qword [sec_out + BUF.len], 0
    lea r15, [sec_out]
    cmp qword [JSONOUT], 0
    je .plain
    BFMT r15, "["
    jmp .rows
.plain:
    cmp qword [ROWS + 8], 0
    jne .rows
    LSTR rdi, rsi, "No secrets stored. Add one with: typo secret set NAME"
    call say
    jmp .freed
.rows:
    mov rax, [I]
    cmp rax, [ROWS + 8]
    jae .printed
    add qword [I], 8
    add rax, [ROWS]
    mov r14, [rax]                  ; entry
    xor r13d, r13d                  ; characters
    mov rdi, r14
    LSTR rsi, rdx, "value"
    call json_get
    mov rdi, rax
    call json_str
    test rax, rax
    jz .length
    mov rdi, rax
    mov rsi, rdx
    call utf8_count
    mov r13, rax
.length:
    mov rdi, r14
    LSTR rsi, rdx, "updatedAt"
    call json_get
    mov rdi, rax
    call json_i64
    test edx, edx
    jz .zero
    test rax, rax
    jns .dated
.zero:
    xor eax, eax
.dated:
    mov r12, rax                    ; time
    cmp qword [JSONOUT], 0
    je .line
    cmp qword [I], 8
    je .first
    lea rdi, [sec_out]
    mov esi, ','
    call buf_byte
.first:
    BFMT r15, '{"name":'
    lea rdi, [sec_out]
    mov rsi, [r14 + JN.key]
    mov rdx, [r14 + JN.klen]
    call json_write_str
    BFMT r15, ',"length":%u,"updatedAt":%u}', r13, r12
    jmp .rows
.line:
    cmp qword [I], 8
    je .same
    lea rdi, [sec_out]
    mov esi, 10
    call buf_byte
.same:
    BFMT r15, "%s  %u characters  updated ", qword [r14 + JN.key], qword [r14 + JN.klen], r13
    mov rdi, r12
    call date
    jmp .rows
.printed:
    cmp qword [JSONOUT], 0
    je .write
    BFMT r15, "]"
.write:
    mov rdi, [sec_out + BUF.ptr]
    mov rsi, [sec_out + BUF.len]
    call say
.freed:
    lea rdi, [ROWS]
    call buf_free
    xor eax, eax
.out:
    LEAVE
%undef JSONOUT
%undef ROWS
%undef I

; date: append "2026-12-02 08:26Z" to [sec_out].  in rdi = milliseconds since 1970
PRIV date
    ENTER 48
    mov rax, rdi
    xor edx, edx
    mov ecx, 1000
    div rcx
    xor edx, edx
    mov ecx, 86400
    div rcx                         ; rax = days, rdx = seconds of the day
    mov r12, rax
    mov rax, rdx
    xor edx, edx
    mov ecx, 3600
    div rcx
    mov r13, rax                    ; hour
    mov rax, rdx
    xor edx, edx
    mov ecx, 60
    div rcx
    mov r14, rax                    ; minute
    ; civil_from_days
    lea rax, [r12 + 719468]
    xor edx, edx
    mov ecx, 146097
    div rcx
    mov r15, rax                    ; era
    mov rbx, rdx                    ; day of era
    mov rax, rbx
    xor edx, edx
    mov ecx, 1460
    div rcx
    mov r8, rax
    mov rax, rbx
    xor edx, edx
    mov ecx, 36524
    div rcx
    mov r9, rax
    mov rax, rbx
    xor edx, edx
    mov ecx, 146096
    div rcx
    mov r10, rax
    mov rax, rbx
    sub rax, r8
    add rax, r9
    sub rax, r10
    xor edx, edx
    mov ecx, 365
    div rcx                         ; year of era
    mov r12, rax
    imul r8, rax, 365
    mov rax, r12
    shr rax, 2
    add r8, rax
    mov rax, r12
    xor edx, edx
    mov ecx, 100
    div rcx
    sub r8, rax
    sub rbx, r8                     ; day of year
    imul rax, rbx, 5
    add rax, 2
    xor edx, edx
    mov ecx, 153
    div rcx
    mov r9, rax                     ; month from March
    imul rax, rax, 153
    add rax, 2
    xor edx, edx
    mov ecx, 5
    div rcx
    sub rbx, rax
    inc rbx                         ; day
    lea rax, [r9 + 3]
    cmp r9, 10
    jb .month
    lea rax, [r9 - 9]
.month:
    imul r15, r15, 400
    add r15, r12                    ; year
    cmp rax, 2
    ja .year
    inc r15
.year:
    mov [L(0)], rax
    lea r12, [sec_out]
    BFMT r12, "%04u-%02u-%02u %02u:%02uZ", r15, qword [L(0)], rbx, r13, r14
    LEAVE

PRIV cmd_rm
    ENTER
    cmp r12, 1
    je .one
    LSTR rdi, rsi, "Expected one name"
    call with_help
    LEAVE
.one:
    call change_lock
    test rax, rax
    js .out
    call load
    test rax, rax
    js .out
    mov r14, rax
    mov rdi, rax
    mov rsi, [rbx]
    mov rdx, [rbx + 8]
    call json_remove
    mov r15, rax
    mov rdi, r14
    call save
    test rax, rax
    js .out
    mov rdi, r15
    call json_type
    cmp eax, JT_OBJ
    jne .missing
    mov qword [sec_out + BUF.len], 0
    lea r15, [sec_out]
    BFMT r15, "Removed %s.", qword [rbx], qword [rbx + 8]
    mov rdi, [sec_out + BUF.ptr]
    mov rsi, [sec_out + BUF.len]
    call say
    xor eax, eax
    LEAVE
.missing:
    ERRLN "No secret named %s.", qword [rbx], qword [rbx + 8]
    mov eax, 1
.out:
    LEAVE

PRIV cmd_get
    ENTER
    xor r13d, r13d                  ; index
    xor r14d, r14d                  ; names
    xor r15d, r15d                  ; --show
.arg:
    cmp r13, r12
    jae .parsed
    ARG_IS r13, "--show"
    jz .name
    mov r15d, 1
    inc r13
    jmp .arg
.name:
    mov rax, r13
    shl rax, 4
    mov [L_name], rax
    inc r14
    inc r13
    jmp .arg
.parsed:
    cmp r14, 1
    je .one
    LSTR rdi, rsi, "Expected one name"
    call with_help
    LEAVE
.one:
    mov edi, 1
    call sys_isatty
    test eax, eax
    jz .look
    test r15, r15
    jnz .look
    ERRF "Refusing to print a secret to the terminal. Pipe it, or pass --show."
    LEAVE
.look:
    add rbx, [L_name]
    mov rdi, [rbx]
    mov rsi, [rbx + 8]
    call pol_secret_name
    test eax, eax
    jz .none
    call load
    test rax, rax
    js .none
    mov rdi, rax
    mov rsi, [rbx]
    mov rdx, [rbx + 8]
    call value_of
    test rax, rax
    jz .none
    mov edi, 1
    mov rsi, rax
    call sys_write_all
    xor eax, eax
    LEAVE
.none:
    ERRLN "No secret named %s.", qword [rbx], qword [rbx + 8]
    mov eax, 1
    LEAVE

section .bss
L_name:  resq 1
section .text

PRIV cmd_run
    ENTER SPAWN_size + 64
%define SP L(0)
%define SPLIT L(SPAWN_size)
%define ENV L(SPAWN_size + 8)
%define I L(SPAWN_size + 16)
%define ARGV L(SPAWN_size + 24)
    xor r13d, r13d
.find:
    cmp r13, r12
    jae .nosplit
    ARG_IS r13, "--"
    jnz .split
    inc r13
    jmp .find
.nosplit:
    ERRF "Put -- before the command"
    LEAVE
.split:
    mov [SPLIT], r13
    lea rax, [r13 + 1]
    cmp rax, r12
    jb .program
    ERRF "Missing the command to run"
    LEAVE
.program:
    test r13, r13
    jnz .names
    ERRF "Name at least one secret before --"
    LEAVE
.names:
    mov rax, [g_envp]
    mov [ENV], rax
    mov qword [I], 0
.spec:
    mov rax, [I]
    cmp rax, [SPLIT]
    jae .spawn
    inc qword [I]
    shl rax, 4
    mov r14, [rbx + rax]            ; spec
    mov r15, [rbx + rax + 8]
    ; ENV=NAME, else both are the whole of it
    mov rdi, r14
    mov rsi, r15
    mov dl, '='
    call str_find_byte
    mov r8, r14                     ; variable
    mov r9, r15
    mov r10, r14                    ; name
    mov r11, r15
    test rax, rax
    js .check
    mov r9, rax
    lea r10, [r14 + rax + 1]
    mov r11, r15
    sub r11, rax
    dec r11
.check:
    push r8
    push r9
    push r10
    push r11
    mov rdi, r8
    mov rsi, r9
    call pol_secret_name
    test eax, eax
    jz .badspec
    mov rdi, [rsp + 8]
    mov rsi, [rsp]
    call pol_secret_name
    test eax, eax
    jz .badspec
    lea rdi, [arena_perm]
    mov rsi, [rsp + 8]              ; name
    mov rdx, [rsp]
    call pol_secret_lookup
    test rax, rax
    jz .missing
    ; proc_env_set: rdi = arena, rsi = environment, rdx, rcx = name, r8, r9 = value
    mov r8, rax
    mov r9, rdx
    mov rdx, [rsp + 24]             ; variable
    mov rcx, [rsp + 16]
    add rsp, 32
    lea rdi, [arena_perm]
    mov rsi, [ENV]
    call proc_env_set
    mov [ENV], rax
    jmp .spec
.badspec:
    add rsp, 32
    ERRF "`%s` is not NAME or ENV=NAME", r14, r15
    LEAVE
.missing:
    mov r10, [rsp + 8]
    mov r11, [rsp]
    add rsp, 32
    ERRF "No secret named %s. Add it with: typo secret set %s", r10, r11, r10, r11
    LEAVE
.spawn:
    lea rdi, [SP]
    mov esi, SPAWN_size
    call mem_zero
    ; argv
    mov r13, [SPLIT]
    inc r13                         ; program
    mov rax, r12
    sub rax, r13
    lea rsi, [rax * 8 + 8]
    lea rdi, [arena_perm]
    call arena_zalloc
    mov [ARGV], rax
    mov r14, rax
.argv:
    cmp r13, r12
    jae .made
    mov rax, r13
    shl rax, 4
    lea rdi, [arena_perm]
    mov rsi, [rbx + rax]
    mov rdx, [rbx + rax + 8]
    call arena_dup
    mov [r14], rax
    add r14, 8
    inc r13
    jmp .argv
.made:
    mov rax, [ARGV]
    mov [SP + SPAWN.argv], rax
    mov rax, [ENV]
    mov [SP + SPAWN.envp], rax
    mov qword [SP + SPAWN.out], 1
    mov qword [SP + SPAWN.err], 2
    lea rdi, [SP]
    call proc_spawn
    test rax, rax
    jns .wait
    mov rdi, rax
    call err_text
    mov rcx, [SPLIT]
    inc rcx
    shl rcx, 4
    ERRF "Could not run %s: %s", qword [rbx + rcx], qword [rbx + rcx + 8], rax, rdx
    LEAVE
.wait:
    mov edi, eax
    call proc_wait
    test rax, rax
    js .failed
    mov eax, edx
    test al, 0x7f
    jz .exited
    and eax, 0x7f
    add eax, 128
    movzx eax, al
    LEAVE
.exited:
    shr eax, 8
    and eax, 0xff
    LEAVE
.failed:
    mov eax, 1
    LEAVE
%undef SP
%undef SPLIT
%undef ENV
%undef I
%undef ARGV

; policy_secret_cli: typo secret.  in rdi = arguments (STR), rsi = count     out eax = code
FUNC policy_secret_cli
    ENTER
    mov rbx, rdi
    mov r12, rsi
    test rsi, rsi
    jz .help
    mov r13, [rbx]
    mov r14, [rbx + 8]
    add rbx, STR_size
    dec r12
    ISWORD r13, r14, "-h|--help|help"
    jnz .help
    ISWORD r13, r14, "set"
    jz .list
    call cmd_set
    jmp .done
.list:
    ISWORD r13, r14, "list|ls"
    jz .rm
    call cmd_list
    jmp .done
.rm:
    ISWORD r13, r14, "rm|remove|delete"
    jz .get
    call cmd_rm
    jmp .done
.get:
    ISWORD r13, r14, "get"
    jz .run
    call cmd_get
    jmp .done
.run:
    ISWORD r13, r14, "run"
    jz .path
    call cmd_run
    jmp .done
.path:
    ISWORD r13, r14, "path"
    jz .unknown
    LSTR rdi, rsi, "secrets.json"
    call vault_path
    test rax, rax
    js .done
    mov rdi, rax
    mov rsi, rdx
    call say
    xor eax, eax
    jmp .done
.unknown:
    LSTR rdi, rsi, "Unknown secret command `"
    LSTR rax, rdx, "`"
    CAT rdi, rsi, r13, r14, rax, rdx
    mov rdi, rax
    mov rsi, rdx
    call with_help
    LEAVE
.help:
    mov edi, 1
    lea rsi, [help]
    mov edx, help_len
    call sys_write_all
    mov edi, 1
    LSTR rsi, rdx, 10
    call sys_write_all
    xor eax, eax
    LEAVE
.done:
    test rax, rax
    jns .out
    mov rdi, rax
    call err_report
.out:
    LEAVE
