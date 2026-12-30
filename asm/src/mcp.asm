; typo mcp: add, remove, list, logout and serve (../src/mcp.rs, mcp/list.rs). Signing in
; (login) and the bus bridge are not written; they say so.
%include "inc/typo.inc"
%include "src/mcp.inc"

; rows of the option table of add / remove / list
OPT_URL      equ 0
OPT_ENV      equ 1
OPT_CWD      equ 2
OPT_HEADER   equ 3
OPT_BEARER   equ 4
OPT_CLIENTID equ 5
OPT_SECRET   equ 6
OPT_PORT     equ 7
OPT_CNAME    equ 8
OPT_EXPOSURE equ 9
OPT_DESC     equ 10
OPT_TIMEOUT  equ 11
OPT_LOCAL    equ 12             ; flags from here on
OPT_JSON     equ 13
OPT_COUNT    equ 14

HTTP_ONLY    equ (1 << OPT_HEADER) | (1 << OPT_BEARER) | (1 << OPT_CLIENTID) | (1 << OPT_SECRET) | (1 << OPT_PORT) | (1 << OPT_CNAME)
STDIO_ONLY   equ (1 << OPT_ENV) | (1 << OPT_CWD)
ADD_ALLOWED  equ (1 << OPT_URL) | STDIO_ONLY | HTTP_ONLY | (1 << OPT_EXPOSURE) | (1 << OPT_DESC) | (1 << OPT_LOCAL)

section .rodata
help_mcp:
    db "Usage:", 10
    db "  typo mcp add <server> [options] -- <command> [args...]", 10
    db "  typo mcp add <server> [options] --url <url>", 10
    db "  typo mcp remove <server> [-l]", 10
    db "  typo mcp list [--json]", 10
    db "  typo mcp login <server> [--timeout <seconds>]", 10
    db "  typo mcp logout <server>", 10
    db "  typo mcp serve [options]", 10
    db "  typo mcp bus-bridge", 10
    db 10
    db "Configure and check MCP servers and sign in to OAuth servers without starting a session.", 10
    db "Reads ~/.typo/agent/mcp.json and, in trusted projects, .pi/mcp.json.", 10
    db 10
    db "Commands:", 10
    db "  add <server>            Add or replace a server in mcp.json", 10
    db "  remove <server>         Remove a server from mcp.json", 10
    db "  list                    Show state, tools, and errors (exits 1 on failure)", 10
    db "  login <server>          Sign in through the browser", 10
    db "  logout <server>         Delete the stored OAuth credentials", 10
    db "  serve [options]         Run Typo as a general-purpose inbound stdio MCP server", 10
    db "  bus-bridge              Run authenticated stdio MCP server bridging external harnesses to Typo's Tree Bus", 10
    db 10
    db "Options for add and remove:", 10
    db "  -l, --local             Use .pi/mcp.json in the current project instead of the global file", 10
    db 10
    db "Options for add:", 10
    db "  --url <url>             Streamable HTTP server URL (instead of a command; may be", 10
    db "                          left out before an http:// or https:// address)", 10
    db "  --env <KEY=VALUE>       Environment variable for a stdio server (repeatable)", 10
    db "  --cwd <dir>             Working directory for a stdio server", 10
    db "  --header <KEY=VALUE>    HTTP header (repeatable)", 10
    db "  --bearer-token-env-var <NAME>", 10
    db '                          Send "Authorization: Bearer ${NAME}"', 10
    db "  --oauth-client-id <id>  Pre-registered OAuth client id", 10
    db "  --oauth-client-secret <secret>", 10
    db "                          OAuth client secret (may be ${NAME} or !command)", 10
    db "  --oauth-callback-port <port>", 10
    db "                          Fixed OAuth callback port", 10
    db "  --oauth-client-name <name>", 10
    db "                          Client name sent when registering with the OAuth server", 10
    db "  --exposure <mode>       codemode (default), deferred, direct, or hidden", 10
    db "  --description <text>    What the server offers, shown in the system prompt", 10
    db 10
    db "Other options:", 10
    db "  --json                  Print the list as JSON", 10
    db "  --timeout <seconds>     How long login waits for the browser (default: 300)", 10
help_mcp_len equ $ - help_mcp

%macro ONAME 1
    [section .rodata.own]
%%s: db %1
%%e:
    __SECT__
    dq %%s, %%e - %%s
%endmacro
align 8
option_names:
    ONAME "url"
    ONAME "env"
    ONAME "cwd"
    ONAME "header"
    ONAME "bearer-token-env-var"
    ONAME "oauth-client-id"
    ONAME "oauth-client-secret"
    ONAME "oauth-callback-port"
    ONAME "oauth-client-name"
    ONAME "exposure"
    ONAME "description"
    ONAME "timeout"
    ONAME "local"
    ONAME "json"
s_hint: db 'Use "typo mcp --help" for usage.'
s_hint_len equ $ - s_hint

section .bss
alignb 8
o_pos:      resb BUF_size           ; STR rows
o_values:   resb BUF_size           ; rows of {option, ptr, len}
o_seen:     resq 1                  ; bit set of the options given
servers:    resb BUF_size           ; SRV*
errors:     resb BUF_size           ; STR
pending:    resq 1                  ; servers still connecting
all_done:   resq 1
note:       resq 2
cwd:        resq 2
out:        resb BUF_size
tmp:        resb BUF_size

section .text

; fail: print g_err (rax = the code) and give exit code 1
PRIV fail
    mov rdi, rax
    jmp err_report

; say: print the text buffer out followed by a newline
PRIV say
    push rbx
    mov rdi, [out + BUF.ptr]
    mov rsi, [out + BUF.len]
    call out_line
    mov qword [out + BUF.len], 0
    pop rbx
    ret

; value: the last value of an option.  in edi = OPT_*     out rax, rdx, or 0, 0
PRIV value
    xor eax, eax
    xor edx, edx
    mov rsi, [o_values + BUF.ptr]
    mov rcx, [o_values + BUF.len]
    add rcx, rsi
.next:
    cmp rsi, rcx
    jae .out
    cmp [rsi], rdi
    jne .step
    mov rax, [rsi + 8]
    mov rdx, [rsi + 16]
.step:
    add rsi, 24
    jmp .next
.out:
    ret

; positional: in rdi = index    out rax, rdx, or 0, 0
PRIV positional
    xor eax, eax
    xor edx, edx
    shl rdi, 4
    cmp rdi, [o_pos + BUF.len]
    jae .out
    mov rax, [o_pos + BUF.ptr]
    mov rdx, [rax + rdi + 8]
    mov rax, [rax + rdi]
.out:
    ret

; options: split arguments into positional words and options.
; in  rdi = STR array, rsi = count, rdx = bit set of allowed options, rcx = positional
;     words after which everything is positional      out rax = 0 / -E_MSG
PRIV options
    ENTER 32
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    mov r14, rcx
    mov qword [o_pos + BUF.len], 0
    mov qword [o_values + BUF.len], 0
    mov qword [o_seen], 0
    xor r15d, r15d              ; index
.next:
    cmp r15, r12
    jae .good
    mov rax, r15
    shl rax, 4
    mov rsi, [rbx + rax]
    mov rdx, [rbx + rax + 8]
    mov [L(0)], rsi
    mov [L(8)], rdx
    inc r15
    STREQ [L(0)], [L(8)], "--"
    jnz .rest
    mov rax, [o_pos + BUF.len]
    shr rax, 4
    cmp rax, r14
    jae .last
    STREQ [L(0)], [L(8)], "-l"
    jz .long
    mov qword [L(16)], OPT_LOCAL
    jmp .known
.long:
    mov rdi, [L(0)]
    mov rsi, [L(8)]
    LSTR rdx, rcx, "--"
    call str_starts
    test eax, eax
    jz .word
    mov qword [L(16)], 0
.name:
    mov rax, [L(16)]
    cmp rax, OPT_COUNT
    jae .unknown
    shl rax, 4
    lea rcx, [option_names]
    mov rdi, [L(0)]
    add rdi, 2
    mov rsi, [L(8)]
    sub rsi, 2
    mov rdx, [rcx + rax]
    mov rcx, [rcx + rax + 8]
    call str_eq
    test eax, eax
    jnz .known
    inc qword [L(16)]
    jmp .name
.known:
    mov rcx, [L(16)]
    bt r13, rcx
    jnc .unknown
    bts qword [o_seen], rcx
    mov [L(16)], rcx
    xor eax, eax
    mov [L(24)], rax
    lea rsi, [no_value]
    xor edx, edx
    cmp rcx, OPT_LOCAL
    jae .store
    cmp r15, r12
    jae .needs
    mov rax, r15
    shl rax, 4
    mov rsi, [rbx + rax]
    mov rdx, [rbx + rax + 8]
    inc r15
.store:
    mov [L(0)], rsi
    mov [L(8)], rdx
    lea rdi, [o_values]
    lea rsi, [L(16)]
    mov edx, 8
    call buf_append
    lea rdi, [o_values]
    mov rsi, [L(0)]
    mov rdx, [L(8)]
    call buf_str
    jmp .next
.word:
    lea rdi, [o_pos]
    mov rsi, [L(0)]
    mov rdx, [L(8)]
    call buf_str
    jmp .next
.last:                          ; the limit is reached: this and the rest are positional
    dec r15
.rest:
    cmp r15, r12
    jae .good
    mov rax, r15
    shl rax, 4
    lea rdi, [o_pos]
    mov rsi, [rbx + rax]
    mov rdx, [rbx + rax + 8]
    call buf_str
    inc r15
    jmp .rest
.good:
    xor eax, eax
    LEAVE
.unknown:
    ERRF `Unknown option %s.\n%s`, qword [L(0)], qword [L(8)], s_hint_addr, s_hint_len
    LEAVE
.needs:
    ERRF "%s needs a value.", qword [L(0)], qword [L(8)]
    LEAVE
s_hint_addr equ s_hint

section .rodata
no_value: db 0
section .text

; usage: "Usage: typo mcp <text>" and the hint       in rdi, rsi = text     out rax
PRIV usage
    ENTER
    mov r12, rdi
    mov r13, rsi
    ERRF `Usage: typo mcp %s\n%s`, r12, r13, s_hint_addr, s_hint_len
    LEAVE

; one_name: exactly one non-empty word     in rdi, rsi = usage   out rax, rdx / rax = -E_MSG
PRIV one_name
    ENTER
    cmp qword [o_pos + BUF.len], STR_size
    jne .bad
    mov rax, [o_pos + BUF.ptr]
    cmp qword [rax + 8], 0
    je .bad
    mov rdx, [rax + 8]
    mov rax, [rax]
    LEAVE
.bad:
    call usage
    LEAVE

; pairs: the KEY=VALUE words of a repeatable option as an object
; in  rdi = OPT_*     out rax = node (0 when none), or -E_MSG
PRIV pairs
    ENTER 48
    mov r12, rdi
    mov qword [L(0)], 0
    mov rbx, [o_values + BUF.ptr]
.next:
    mov rax, [o_values + BUF.ptr]
    add rax, [o_values + BUF.len]
    cmp rbx, rax
    jae .done
    cmp [rbx], r12
    jne .step
    mov r13, [rbx + 8]
    mov r14, [rbx + 16]
    mov rdi, r13
    mov rsi, r14
    mov dl, '='
    call str_find_byte
    cmp rax, 0
    jle .bad
    mov r15, rax
    cmp qword [L(0)], 0
    jne .put
    lea rdi, [arena_perm]
    call json_new_obj
    mov [L(0)], rax
.put:
    lea rdi, [arena_perm]
    mov rsi, [L(0)]
    mov rdx, r13
    mov rcx, r15
    lea r8, [r13 + r15 + 1]
    mov r9, r14
    sub r9, r15
    dec r9
    call json_set_str
.step:
    add rbx, 24
    jmp .next
.done:
    mov rax, [L(0)]
    LEAVE
.bad:
    mov rax, r12
    shl rax, 4
    lea rcx, [option_names]
    mov r8, [rcx + rax]
    mov r9, [rcx + rax + 8]
    ERRF '--%s expects KEY=VALUE, got "%s".', r8, r9, r13, r14
    LEAVE

; is_web: does the text start with http:// or https:// ?  in rdi, rsi   out eax
PRIV is_web
    ENTER
    mov r12, rdi
    mov r13, rsi
    LSTR rdx, rcx, "http://"
    call str_starts
    test eax, eax
    jnz .out
    mov rdi, r12
    mov rsi, r13
    LSTR rdx, rcx, "https://"
    call str_starts
.out:
    LEAVE

; dir_of: the folder of the file add / remove change, in arena_perm
; in  rdi = 1 for the project    out rax, rdx, or rax = -E_MSG
PRIV dir_of
    ENTER
    test rdi, rdi
    jz .agent
    lea rdi, [arena_perm]
    mov rsi, [cwd]
    mov rdx, [cwd + 8]
    call mcf_project_dir
    LEAVE
.agent:
    call env_agent_dir
    test rax, rax
    js .out
    ; a relative override is below the current folder
    cmp byte [rax], '/'
    je .out
    mov rcx, rax
    mov r8, rdx
    lea rdi, [arena_perm]
    mov rsi, [cwd]
    mov rdx, [cwd + 8]
    call path_join
.out:
    LEAVE

; load_one: the servers of one file, discarding its errors
; in  rdi, rsi = dir, rdx = scope      (into servers, which it empties first)
PRIV load_one
    ENTER BUF_size + 8
    mov r12, rdi
    mov r13, rsi
    mov r14, rdx
    mov qword [servers + BUF.len], 0
    mov qword [errors + BUF.len], 0
    lea rdi, [arena_perm]
    mov rsi, r12
    mov rdx, r13
    mov rcx, r14
    lea r8, [servers]
    lea r9, [errors]
    call mcf_load
    LEAVE

; find_server: a server of the list by its exact name.  in rdi, rsi = name  out rax / 0
PRIV find_server
    ENTER
    mov r12, rdi
    mov r13, rsi
    xor ebx, ebx
.next:
    cmp rbx, [servers + BUF.len]
    jae .none
    mov rax, [servers + BUF.ptr]
    mov r14, [rax + rbx]
    mov rdi, [r14 + SRV.name]
    mov rsi, [r14 + SRV.name + 8]
    mov rdx, r12
    mov rcx, r13
    call str_eq
    test eax, eax
    jnz .found
    add rbx, 8
    jmp .next
.found:
    mov rax, r14
    LEAVE
.none:
    xor eax, eax
    LEAVE

section .rodata
scope_global: db "global", 0
scope_project: db "project", 0
section .text

; ---- add and remove ----

; build_config: the entry of `mcp add`.  in rdi = url or 0, rsi = length, rdx = index of
; the first command word       out rax = node, rdx = 1 when a sign-in may be needed
PRIV build_config
    ENTER 64
    mov r12, rdi
    mov r13, rsi
    mov r14, rdx
    mov qword [L(8)], 0         ; may need login
    lea rdi, [arena_perm]
    call json_new_obj
    mov rbx, rax
    test r12, r12
    jz .stdio
    lea rdi, [arena_perm]
    JSETS rdi, rbx, "url", r12, r13
    mov rdi, OPT_HEADER
    call pairs
    test rax, rax
    js .out
    mov r15, rax
    mov edi, OPT_BEARER
    call value
    test rax, rax
    jz .authz
    mov qword [tmp + BUF.len], 0
    mov r12, rax
    mov r13, rdx
    lea rdi, [tmp]
    BFMT rdi, "Bearer ${%s}", r12, r13
    lea rdi, [arena_perm]
    lea rsi, [tmp]
    call buf_dup
    mov r12, rax
    mov r13, rdx
    test r15, r15
    jnz .set_bearer
    lea rdi, [arena_perm]
    call json_new_obj
    mov r15, rax
.set_bearer:
    lea rdi, [arena_perm]
    JSETS rdi, r15, "Authorization", r12, r13
.authz:
    mov qword [L(8)], 1
    test r15, r15
    jz .oauth
    mov rdi, r15
    call json_first
    mov r12, rax
.h:
    test r12, r12
    jz .put_headers
    mov rdi, [r12 + JN.key]
    mov rsi, [r12 + JN.klen]
    LSTR rdx, rcx, "authorization"
    call str_eq_ci
    test eax, eax
    jz .hn
    mov qword [L(8)], 0
.hn:
    mov r12, [r12 + JN.next]
    jmp .h
.put_headers:
    lea rdi, [arena_perm]
    JSETN rdi, rbx, "headers", r15
.oauth:
    mov qword [L(16)], 0        ; the oauth object
    lea r15, [oauth_fields]
.field:
    cmp qword [r15], 0
    je .port
    mov rdi, [r15]
    call value
    test rax, rax
    jz .fnext
    mov r12, rax
    mov r13, rdx
    call .object
    mov r8, r12
    mov r9, r13
    lea rdi, [arena_perm]
    mov rsi, [L(16)]
    mov rdx, [r15 + 8]
    mov rcx, [r15 + 16]
    call json_set_str
.fnext:
    add r15, 24
    jmp .field
.port:
    mov edi, OPT_PORT
    call value
    test rax, rax
    jz .shared
    mov rdi, rax
    mov rsi, rdx
    call str_trim
    mov r12, rax
    mov r13, rdx
    mov rdi, rax
    mov rsi, rdx
    call str_to_f64
    test edx, edx
    jz .null
    lea rdi, [arena_perm]
    call json_new_f64
    jmp .set_port
.null:
    lea rdi, [arena_perm]
    call json_new_null
.set_port:
    mov r12, rax
    call .object
    lea rdi, [arena_perm]
    JSETN rdi, [L(16)], "callbackPort", r12
    jmp .shared
.object:                        ; make "oauth" when first needed
    cmp qword [L(16)], 0
    jne .have
    sub rsp, 8
    lea rdi, [arena_perm]
    call json_new_obj
    mov [L(16)], rax
    lea rdi, [arena_perm]
    JSETN rdi, rbx, "oauth", rax
    add rsp, 8
.have:
    ret
.stdio:
    mov rdi, r14
    call positional
    lea rdi, [arena_perm]
    mov r8, rax
    mov r9, rdx
    mov rsi, rbx
    LSTR rdx, rcx, "command"
    call json_set_str
    inc r14
    mov rdi, r14
    call positional
    test rax, rax
    jz .env
    lea rdi, [arena_perm]
    call json_new_arr
    mov r15, rax
.arg:
    mov rdi, r14
    call positional
    test rax, rax
    jz .args_done
    lea rdi, [arena_perm]
    mov rsi, rax
    call json_new_str
    mov rdi, r15
    mov rsi, rax
    call json_push
    inc r14
    jmp .arg
.args_done:
    lea rdi, [arena_perm]
    JSETN rdi, rbx, "args", r15
.env:
    mov edi, OPT_ENV
    call pairs
    test rax, rax
    js .out
    jz .cwd
    mov r15, rax
    lea rdi, [arena_perm]
    JSETN rdi, rbx, "env", r15
.cwd:
    mov edi, OPT_CWD
    call value
    test rax, rax
    jz .shared
    lea rdi, [arena_perm]
    mov r8, rax
    mov r9, rdx
    mov rsi, rbx
    LSTR rdx, rcx, "cwd"
    call json_set_str
.shared:
    mov edi, OPT_EXPOSURE
    call value
    test rax, rax
    jz .desc
    lea rdi, [arena_perm]
    mov r8, rax
    mov r9, rdx
    mov rsi, rbx
    LSTR rdx, rcx, "exposure"
    call json_set_str
.desc:
    mov edi, OPT_DESC
    call value
    test rax, rax
    jz .built
    lea rdi, [arena_perm]
    mov r8, rax
    mov r9, rdx
    mov rsi, rbx
    LSTR rdx, rcx, "description"
    call json_set_str
.built:
    mov rax, rbx
    mov rdx, [L(8)]
.out:
    LEAVE

section .rodata
%macro OFIELD 2
    [section .rodata.own]
%%s: db %2
%%e:
    __SECT__
    dq %1, %%s, %%e - %%s
%endmacro
align 8
oauth_fields:
    OFIELD OPT_CLIENTID, "clientId"
    OFIELD OPT_SECRET, "clientSecret"
    OFIELD OPT_CNAME, "clientName"
    dq 0
section .text

; indent_of: the leading blanks of the first indented line, at most 10; else two blanks.
; in  rdi, rsi = text     out rax, rdx
PRIV indent_of
    xor r8d, r8d                ; line start
.line:
    cmp r8, rsi
    jae .none
    mov rcx, r8
.blank:
    cmp rcx, rsi
    jae .none
    mov al, [rdi + rcx]
    cmp al, ' '
    je .b
    cmp al, 9
    jne .after
.b:
    inc rcx
    jmp .blank
.after:
    cmp rcx, r8
    je .skip
    cmp al, 10
    je .skip
    cmp al, 13
    je .skip
    lea rax, [rdi + r8]
    mov rdx, rcx
    sub rdx, r8
    cmp rdx, 10
    jbe .out
    mov edx, 10
.out:
    ret
.skip:
    cmp rcx, rsi
    jae .none
    cmp byte [rdi + rcx], 10
    je .nl
    inc rcx
    jmp .skip
.nl:
    lea r8, [rcx + 1]
    jmp .line
.none:
    lea rax, [two]
    mov edx, 2
    ret
section .rodata
two: db "  "
section .text

; reindent: append pretty JSON made with two blanks per level with another indent
; in  rdi = BUF* to, rsi, rdx = JSON, rcx, r8 = indent
PRIV reindent
    ENTER 32
    mov rbx, rdi
    mov r12, rsi
    lea r13, [rsi + rdx]
    mov r14, rcx
    mov [L(0)], r8
.line:
    cmp r12, r13
    jae .done
    xor r15d, r15d
.count:
    lea rax, [r12 + r15]
    cmp rax, r13
    jae .emit
    cmp byte [rax], ' '
    jne .emit
    inc r15
    jmp .count
.emit:
    add r12, r15
    shr r15, 1
.ind:
    test r15, r15
    jz .body
    mov rdi, rbx
    mov rsi, r14
    mov rdx, [L(0)]
    call buf_append
    dec r15
    jmp .ind
.body:
    mov rdi, r12
    mov rsi, r13
    sub rsi, r12
    mov dl, 10
    call str_find_byte
    test rax, rax
    js .last
    inc rax
    mov [L(8)], rax
    jmp .copy
.last:
    mov rax, r13
    sub rax, r12
    mov [L(8)], rax
.copy:
    mov rdi, rbx
    mov rsi, r12
    mov rdx, [L(8)]
    call buf_append
    add r12, [L(8)]
    jmp .line
.done:
    LEAVE

; edit: change one server of <dir>/mcp.json under its lock.
; in  rdi = dir, rsi = dir length, rdx, rcx = name, r8 = config node or 0 to remove, r9 = local
; out rax = 0 and the sentence in out, or -E_MSG
PRIV edit
    ENTER 176
    mov [L(0)], rdi
    mov [L(8)], rsi
    mov [L(16)], rdx            ; name
    mov [L(24)], rcx
    mov [L(32)], r8             ; config
    mov [L(40)], r9             ; local
    mov r8, rsi
    mov rsi, rdi
    mov rdx, r8
    lea rdi, [arena_perm]
    LSTR rcx, r8, "mcp.json"
    call path_join
    mov [L(48)], rax            ; path
    mov [L(56)], rdx
    cmp qword [L(32)], 0
    jne .write
    mov rdi, rax
    mov rsi, rdx
    call file_exists
    test eax, eax
    jz .missing
    jmp .lock
.write:
    mov rdi, [L(0)]
    mov rsi, [L(8)]
    mov edx, 0o777
    call dir_make_all
    test rax, rax
    js .update_failed
.lock:
    mov rdi, [L(48)]
    mov rsi, [L(56)]
    mov edx, 180
    mov ecx, 10000
    call sutil_lock
    test rax, rax
    js .update_failed
    mov [L(64)], rax            ; lock
    mov [L(72)], rdx
    lea rax, [two]
    mov [L(80)], rax            ; indent
    mov qword [L(88)], 2
    mov qword [L(96)], 0o600    ; mode of a new file
    lea rdi, [arena_perm]
    mov rsi, [L(48)]
    mov rdx, [L(56)]
    mov rcx, 64 << 20
    call file_read
    test rax, rax
    jns .read
    cmp rax, -ENOENT
    jne .fail_unlock
    lea rdi, [arena_perm]
    call json_new_obj
    mov rbx, rax
    jmp .have
.read:
    mov r14, rax
    mov r15, rdx
    ; a byte order mark is skipped
    cmp rdx, 3
    jb .indent
    cmp word [rax], 0xbbef
    jne .indent
    cmp byte [rax + 2], 0xbf
    jne .indent
    add r14, 3
    sub r15, 3
.indent:
    mov rdi, r14
    mov rsi, r15
    call indent_of
    mov [L(80)], rax
    mov [L(88)], rdx
    lea rdi, [arena_perm]
    mov rsi, r14
    mov rdx, r15
    call json_parse
    test rax, rax
    js .fail_unlock
    mov rbx, rax
    sub rsp, STAT_size
    mov rdi, [L(48)]
    mov rsi, [L(56)]
    mov rdx, rsp
    call file_stat
    test rax, rax
    js .nostat
    mov eax, [rsp + STAT.mode]
    and eax, 0o7777
    mov [L(96)], rax
.nostat:
    add rsp, STAT_size
.have:
    mov rdi, rbx
    call json_type
    cmp eax, JT_OBJ
    jne .shape
    JGET rbx, "mcpServers"
    mov r12, rax                ; the servers object or 0
    test rax, rax
    jz .absent
    cmp byte [rax + JN.type], JT_OBJ
    jne .shape
.absent:
    mov rdi, r12
    mov rsi, [L(16)]
    mov rdx, [L(24)]
    call json_get
    mov r13, rax                ; existing entry
    cmp qword [L(32)], 0
    je .remove
    test r13, r13
    jnz .set
    ; another spelling of the same tool names
    mov rdi, r12
    call json_first
    mov r14, rax
.clash:
    test r14, r14
    jz .set
    mov rdi, [r14 + JN.key]
    mov rsi, [r14 + JN.klen]
    mov rdx, [L(16)]
    mov rcx, [L(24)]
    call mcf_same_tools_name
    test eax, eax
    jnz .clashes
    mov r14, [r14 + JN.next]
    jmp .clash
.clashes:
    mov r12, [r14 + JN.key]
    mov r13, [r14 + JN.klen]
    mov r14, [L(48)]
    mov r15, [L(56)]
    mov qword [tmp + BUF.len], 0
    lea rdi, [tmp]
    BFMT rdi, `Could not update %s: Server "%s" conflicts with "%s": their tools would have the same names. Choose another name.`, r14, r15, qword [L(16)], qword [L(24)], r12, r13
    jmp .fail_text
.set:
    test r12, r12
    jnz .put
    lea rdi, [arena_perm]
    call json_new_obj
    mov r12, rax
    lea rdi, [arena_perm]
    JSETN rdi, rbx, "mcpServers", rax
.put:
    lea rdi, [arena_perm]
    mov rsi, r12
    mov rdx, [L(16)]
    mov rcx, [L(24)]
    mov r8, [L(32)]
    call json_set
    jmp .save
.remove:
    test r13, r13
    jz .not_here
    mov rdi, r12
    mov rsi, [L(16)]
    mov rdx, [L(24)]
    call json_remove
.save:
    mov qword [tmp + BUF.len], 0
    lea rdi, [tmp]
    mov rsi, rbx
    mov edx, 2
    call json_write_pretty
    test rax, rax
    js .fail_unlock
    mov qword [out + BUF.len], 0
    lea rdi, [out]
    mov rsi, [tmp + BUF.ptr]
    mov rdx, [tmp + BUF.len]
    mov rcx, [L(80)]
    mov r8, [L(88)]
    call reindent
    lea rdi, [out]
    mov sil, 10
    call buf_byte
    mov rdi, [L(48)]
    mov rsi, [L(56)]
    mov rdx, [out + BUF.ptr]
    mov rcx, [out + BUF.len]
    mov r8, [L(96)]
    call file_write_atomic
    mov qword [out + BUF.len], 0
    test rax, rax
    js .fail_unlock
    call .unlock
    ; "<action> <scope> MCP server "name" <in|from> <path>."
    cmp qword [L(32)], 0
    je .removed
    LSTR r12, r14, "Added"
    test r13, r13
    jz .action
    LSTR r12, r14, "Replaced"
.action:
    LSTR r15, rbx, "in"
    jmp .sentence
.removed:
    LSTR r12, r14, "Removed"
    LSTR r15, rbx, "from"
.sentence:
    LSTR rax, rcx, "global"
    cmp qword [L(40)], 0
    je .scoped
    LSTR rax, rcx, "project"
.scoped:
    mov [L(104)], rax
    mov [L(112)], rcx
    lea rdi, [out]
    BFMT rdi, `%s %s MCP server "%s" %s %s.`, r12, r14, qword [L(104)], qword [L(112)], qword [L(16)], qword [L(24)], r15, rbx, qword [L(48)], qword [L(56)]
    xor eax, eax
    jmp .out
.shape:
    mov r14, [L(48)]
    mov r15, [L(56)]
    mov qword [tmp + BUF.len], 0
    lea rdi, [tmp]
    BFMT rdi, `Could not update %s: expected an object with an "mcpServers" object`, r14, r15
.fail_text:
    call .unlock
    mov r12, [tmp + BUF.ptr]
    mov r13, [tmp + BUF.len]
    ERRF "%s", r12, r13
    jmp .out
.fail_unlock:
    mov r12, rax
    call .unlock
    mov rax, r12
.update_failed:
    mov rdi, rax
    call err_text
    mov r12, rax
    mov r13, rdx
    ERRF "Could not update %s: %s", qword [L(48)], qword [L(56)], r12, r13
    jmp .out
.not_here:
    call .unlock
.missing:
    ; is it in the other file?
    mov rdi, [L(40)]
    xor edi, 1
    call dir_of
    test rax, rax
    js .out
    lea r14, [scope_project]
    cmp qword [L(40)], 0
    je .other
    lea r14, [scope_global]
.other:
    mov rdi, rax
    mov rsi, rdx
    mov rdx, r14
    call load_one
    mov rdi, [L(16)]
    mov rsi, [L(24)]
    call find_server
    mov r15, rax
    mov qword [tmp + BUF.len], 0
    LSTR r12, r13, "global"
    cmp qword [L(40)], 0
    je .m1
    LSTR r12, r13, "project"
.m1:
    lea rdi, [tmp]
    BFMT rdi, `No %s MCP server named "%s" in %s.`, r12, r13, qword [L(16)], qword [L(24)], qword [L(48)], qword [L(56)]
    test r15, r15
    jz .m2
    LSTR r12, r13, "use --local"
    cmp qword [L(40)], 0
    je .m3
    LSTR r12, r13, "omit --local"
.m3:
    mov r14, [r15 + SRV.source]
    mov r15, [r15 + SRV.source + 8]
    lea rdi, [tmp]
    BFMT rdi, " It is defined in %s; %s.", r14, r15, r12, r13
.m2:
    mov r12, [tmp + BUF.ptr]
    mov r13, [tmp + BUF.len]
    ERRF "%s", r12, r13
.out:
    LEAVE
.unlock:
    sub rsp, 8
    mov rdi, [L(64)]
    mov rsi, [L(72)]
    call sutil_unlock
    add rsp, 8
    ret

; cmd_add: `mcp add`.  in rdi = STR array, rsi = count     out eax = exit code
PRIV cmd_add
    ENTER 128
    mov rbx, rdi
    mov r12, rsi
    mov edx, ADD_ALLOWED
    mov ecx, 2
    call options
    test rax, rax
    js .fail
    ; an address where the command would be is the URL, and options may follow it
    mov qword [L(0)], 0         ; bare URL
    bt qword [o_seen], OPT_URL
    jc .parsed
    mov edi, 1
    call positional
    test rax, rax
    jz .parsed
    mov rdi, rax
    mov rsi, rdx
    call is_web
    test eax, eax
    jz .parsed
    mov qword [L(0)], 1
    mov rdi, rbx
    mov rsi, r12
    mov edx, ADD_ALLOWED
    mov rcx, -1
    call options
    test rax, rax
    js .fail
.parsed:
    xor edi, edi
    call positional
    test rax, rax
    jz .usage
    mov r13, rax                ; name
    mov r14, rdx
    mov edi, OPT_URL
    call value
    mov [L(8)], rax             ; url
    mov [L(16)], rdx
    mov r15, [o_pos + BUF.len]
    shr r15, 4
    dec r15                     ; command words
    cmp qword [L(0)], 0
    je .check
    cmp r15, 1
    jne .check
    mov edi, 1
    call positional
    mov [L(8)], rax
    mov [L(16)], rdx
    xor r15d, r15d
.check:
    test r14, r14
    jz .usage
    cmp qword [L(8)], 0
    setne al
    test r15, r15
    setz cl
    cmp al, cl
    jne .usage
    cmp qword [L(0)], 0
    je .misplaced
    test r15, r15
    jnz .usage
.misplaced:
    mov eax, HTTP_ONLY
    LSTR r8, r9, "HTTP servers (--url)"
    cmp qword [L(8)], 0
    je .which
    mov eax, STDIO_ONLY
    LSTR r8, r9, "stdio servers"
.which:
    and rax, [o_seen]
    jz .build
    ; the first in the table order
    bsf rax, rax
    shl rax, 4
    lea rcx, [option_names]
    mov r10, [rcx + rax]
    mov r11, [rcx + rax + 8]
    ERRF "--%s only applies to %s.", r10, r11, r8, r9
    jmp .fail
.build:
    mov rdi, [L(8)]
    mov rsi, [L(16)]
    mov edx, 1
    call build_config
    test rax, rax
    js .fail
    mov [L(24)], rax            ; config
    mov [L(32)], rdx            ; may need login
    lea rcx, [scope_global]
    bt qword [o_seen], OPT_LOCAL
    jnc .validate
    lea rcx, [scope_project]
.validate:
    mov rdi, r13
    mov rsi, r14
    mov rdx, rax
    call mcf_validate
    test rax, rax
    js .fail
    JSTR [L(24)], "exposure"
    STREQ rax, rdx, "codemode-deferred"
    jz .stored
    lea rdi, [arena_perm]
    mov rsi, [L(24)]
    LSTR rdx, rcx, "exposure"
    LSTR r8, r9, "codemode"
    call json_set_str
.stored:
    mov qword [L(40)], 0        ; local
    bt qword [o_seen], OPT_LOCAL
    adc qword [L(40)], 0
    ; the other file must not use the same tool names under another spelling
    mov rdi, [L(40)]
    xor edi, 1
    call dir_of
    test rax, rax
    js .fail
    lea rcx, [scope_project]
    cmp qword [L(40)], 0
    je .load
    lea rcx, [scope_global]
.load:
    mov rdi, rax
    mov rsi, rdx
    mov rdx, rcx
    call load_one
    xor ebx, ebx
.clash:
    cmp rbx, [servers + BUF.len]
    jae .edit
    mov rax, [servers + BUF.ptr]
    mov r15, [rax + rbx]
    add rbx, 8
    mov rdi, [r15 + SRV.name]
    mov rsi, [r15 + SRV.name + 8]
    mov rdx, r13
    mov rcx, r14
    call str_eq
    test eax, eax
    jnz .clash
    mov rdi, [r15 + SRV.name]
    mov rsi, [r15 + SRV.name + 8]
    mov rdx, r13
    mov rcx, r14
    call mcf_same_tools_name
    test eax, eax
    jz .clash
    mov r8, [r15 + SRV.name]
    mov r9, [r15 + SRV.name + 8]
    ERRF 'Server "%s" conflicts with "%s": their tools would have the same names. Choose another name.', r13, r14, r8, r9
    jmp .fail
.edit:
    mov rdi, [L(40)]
    call dir_of
    test rax, rax
    js .fail
    mov rdi, rax
    mov rsi, rdx
    mov rdx, r13
    mov rcx, r14
    mov r8, [L(24)]
    mov r9, [L(40)]
    call edit
    test rax, rax
    js .fail
    call say
    cmp qword [L(40)], 0
    je .login
    ; an untrusted project keeps its file unread
    lea rdi, [arena_perm]
    mov rsi, [cwd]
    mov rdx, [cwd + 8]
    call mcf_trusted
    cmp eax, 1
    je .login
    mov rdi, 1
    call dir_of
    mov r8, rax
    mov r9, rdx
    lea rdi, [out]
    BFMT rdi, "The project is not trusted, so %s/mcp.json is ignored until you start typo in the project and trust it.", r8, r9
    call say
.login:
    cmp qword [L(32)], 0
    je .check_line
    lea rdi, [out]
    BFMT rdi, "If it requires sign-in: typo mcp login %s", r13, r14
    call say
.check_line:
    lea rdi, [out]
    LSTR rsi, rdx, "Check it with: typo mcp list"
    call buf_append
    call say
    xor eax, eax
    LEAVE
.usage:
    ERRF `Usage: typo mcp add <server> [options] (--url <url> | -- <command> [args...])\n%s`, s_hint_addr, s_hint_len
.fail:
    call fail
    LEAVE

; cmd_remove: `mcp remove`.  in rdi = STR array, rsi = count    out eax = exit code
PRIV cmd_remove
    ENTER 16
    mov edx, 1 << OPT_LOCAL
    mov rcx, -1
    call options
    test rax, rax
    js .fail
    LSTR rdi, rsi, "remove <server> [-l]"
    call one_name
    test rax, rax
    js .fail
    mov r13, rax
    mov r14, rdx
    xor r15d, r15d
    bt qword [o_seen], OPT_LOCAL
    adc r15, 0
    mov rdi, r15
    call dir_of
    test rax, rax
    js .fail
    mov rdi, rax
    mov rsi, rdx
    mov rdx, r13
    mov rcx, r14
    xor r8d, r8d
    mov r9, r15
    call edit
    test rax, rax
    js .fail
    call say
    xor eax, eax
    LEAVE
.fail:
    call fail
    LEAVE

; ---- the configured servers ----

; configured: global and, in a trusted project, project servers; `note` says when a
; project file is ignored      out rax = 0 / -E_MSG
PRIV configured
    ENTER 16
    mov qword [servers + BUF.len], 0
    mov qword [errors + BUF.len], 0
    mov qword [note], 0
    lea rdi, [arena_perm]
    mov rsi, [cwd]
    mov rdx, [cwd + 8]
    call mcf_trusted
    test rax, rax
    js .out
    mov r12, rax
    xor edi, edi
    call dir_of
    test rax, rax
    js .out
    lea rdi, [arena_perm]
    mov rsi, rax
    lea rcx, [scope_global]
    lea r8, [servers]
    lea r9, [errors]
    call mcf_load
    mov edi, 1
    call dir_of
    mov r13, rax
    mov r14, rdx
    test r12, r12
    jz .untrusted
    lea rdi, [arena_perm]
    mov rsi, r13
    mov rdx, r14
    lea rcx, [scope_project]
    lea r8, [servers]
    lea r9, [errors]
    call mcf_load
    jmp .good
.untrusted:
    lea rdi, [arena_perm]
    mov rsi, r13
    mov rdx, r14
    LSTR rcx, r8, "mcp.json"
    call path_join
    mov r13, rax
    mov r14, rdx
    mov rdi, rax
    mov rsi, rdx
    call file_exists
    test eax, eax
    jz .good
    mov qword [tmp + BUF.len], 0
    lea rdi, [tmp]
    BFMT rdi, "%s is ignored because the project is not trusted. Start typo in the project to trust it.", r13, r14
    lea rdi, [arena_perm]
    lea rsi, [tmp]
    call buf_dup
    mov [note], rax
    mov [note + 8], rdx
.good:
    xor eax, eax
.out:
    LEAVE

; cmd_logout: `mcp logout`.  in rdi = STR array, rsi = count    out eax = exit code
PRIV cmd_logout
    ENTER BUF_size + 40
    xor edx, edx
    mov rcx, -1
    call options
    test rax, rax
    js .fail
    LSTR rdi, rsi, "logout <server>"
    call one_name
    test rax, rax
    js .fail
    mov r13, rax
    mov r14, rdx
    call configured
    test rax, rax
    js .fail
    mov rdi, r13
    mov rsi, r14
    call find_server
    test rax, rax
    jz .unknown
    mov r15, rax
    ; only HTTP servers without an Authorization header use OAuth
    JGET [r15 + SRV.cfg], "auth"
    test rax, rax
    jnz .nooauth
    JSTR [r15 + SRV.cfg], "url"
    test rax, rax
    jz .nooauth
    mov [L(0)], rax
    mov [L(8)], rdx
    JGET [r15 + SRV.cfg], "headers"
    mov rdi, rax
    call json_first
    mov rbx, rax
.header:
    test rbx, rbx
    jz .oauth
    mov rdi, [rbx + JN.key]
    mov rsi, [rbx + JN.klen]
    LSTR rdx, rcx, "authorization"
    call str_eq_ci
    test eax, eax
    jnz .nooauth
    mov rbx, [rbx + JN.next]
    jmp .header
.oauth:
    ; key "mcp__<name>|<url>", legacy "<url>"
    xor eax, eax
    mov [L(16)], rax
    mov [L(24)], rax
    mov [L(32)], rax
    mov qword [tmp + BUF.len], 0
    lea rdi, [tmp]
    mov rsi, [L(0)]
    mov rdx, [L(8)]
    call mcf_url_norm
    lea rdi, [arena_perm]
    lea rsi, [tmp]
    call buf_dup
    mov [L(0)], rax             ; legacy key
    mov [L(8)], rdx
    mov qword [tmp + BUF.len], 0
    lea rdi, [tmp]
    BFMT rdi, "mcp__%s|%s", r13, r14, qword [L(0)], qword [L(8)]
    ; "-" in the name is "_" in the key
    mov rsi, [tmp + BUF.ptr]
    add rsi, 5
    mov rcx, r14
.dash:
    test rcx, rcx
    jz .dashed
    cmp byte [rsi], '-'
    jne .d
    mov byte [rsi], '_'
.d:
    inc rsi
    dec rcx
    jmp .dash
.dashed:
    lea rdi, [arena_perm]
    lea rsi, [tmp]
    call buf_dup
    mov [L(16)], rax            ; key
    mov [L(24)], rdx
    mov qword [L(32)], 0        ; found
    ; look before writing: a missing file stays missing
    call env_agent_dir
    test rax, rax
    js .fail
    mov rsi, rax
    lea rdi, [arena_perm]
    LSTR rcx, r8, "mcp-auth.json"
    call path_join
    lea rdi, [arena_perm]
    mov rsi, rax
    call sutil_json_file
    cmp rax, -ENOENT
    je .none
    test rax, rax
    js .fail
    mov rbx, rax
    mov rdi, rax
    mov rsi, [L(16)]
    mov rdx, [L(24)]
    call json_get
    test rax, rax
    jnz .remove
    mov rdi, rbx
    mov rsi, [L(0)]
    mov rdx, [L(8)]
    call json_get
    test rax, rax
    jz .none
.remove:
    LSTR rdi, rsi, "mcp-auth.json"
    lea rdx, [forget]
    lea rcx, [L(0)]
    call scfg_update_json
    test rax, rax
    js .fail
    cmp qword [L(32)], 0
    je .none
    lea rdi, [out]
    BFMT rdi, `Signed out of MCP server "%s".`, r13, r14
    call say
    xor eax, eax
    LEAVE
.none:
    lea rdi, [out]
    BFMT rdi, `No stored credentials for MCP server "%s".`, r13, r14
    call say
    xor eax, eax
    LEAVE
.nooauth:
    ERRF 'MCP server "%s" does not use OAuth. Only HTTP servers without an Authorization header do.', r13, r14
    jmp .fail
.unknown:
    mov qword [tmp + BUF.len], 0
    lea rdi, [tmp]
    BFMT rdi, `No MCP server named "%s".`, r13, r14
    cmp qword [note], 0
    je .configured
    lea rdi, [tmp]
    BFMT rdi, " %s", qword [note], qword [note + 8]
.configured:
    lea rdi, [tmp]
    LSTR rsi, rdx, " Configured: "
    call buf_append
    xor ebx, ebx
.name:
    cmp rbx, [servers + BUF.len]
    jae .named
    test rbx, rbx
    jz .first
    lea rdi, [tmp]
    LSTR rsi, rdx, ", "
    call buf_append
.first:
    mov rax, [servers + BUF.ptr]
    mov r15, [rax + rbx]
    lea rdi, [tmp]
    mov rsi, [r15 + SRV.name]
    mov rdx, [r15 + SRV.name + 8]
    call buf_append
    add rbx, 8
    jmp .name
.named:
    test rbx, rbx
    jnz .dot
    lea rdi, [tmp]
    LSTR rsi, rdx, "none"
    call buf_append
.dot:
    lea rdi, [tmp]
    mov sil, '.'
    call buf_byte
    mov r12, [tmp + BUF.ptr]
    mov r13, [tmp + BUF.len]
    ERRF "%s", r12, r13
.fail:
    call fail
    LEAVE

; forget: callback of scfg_update_json.  in rdi = document, rsi = ARENA*, rdx = {legacy,
; len, key, len, found}
PRIV forget
    push rbx
    push r12
    push r13
    mov rbx, rdi
    mov r12, rdx
    mov rsi, [r12 + 16]
    mov rdx, [r12 + 24]
    call json_remove
    test rax, rax
    jnz .found
    mov rdi, rbx
    mov rsi, [r12]
    mov rdx, [r12 + 8]
    call json_remove
    test rax, rax
    jz .absent
.found:
    mov qword [r12 + 32], 1
    xor eax, eax
    jmp .out
.absent:
    mov eax, 1
.out:
    pop r13
    pop r12
    pop rbx
    ret

; ---- list ----

PRIV listed_one                     ; (rdi = context, rsi = SRV*)
    dec qword [pending]
    jnz .out
    mov qword [all_done], 1
.out:
    ret

; printable: append text without control characters (newline and tab stay) and without
; characters that reverse text.  in rdi = BUF*, rsi, rdx = text
PRIV printable
    ENTER
    mov rbx, rdi
    mov r12, rsi
    lea r13, [rsi + rdx]
.next:
    cmp r12, r13
    jae .done
    mov rdi, r12
    mov rsi, r13
    call utf8_decode
    add r12, rdx
    mov r14d, eax
    cmp eax, 10
    je .put
    cmp eax, 9
    je .put
    cmp eax, 32
    jb .next
    lea ecx, [rax - 127]
    cmp ecx, 33
    jb .next
    lea ecx, [rax - 0x202a]
    cmp ecx, 5
    jb .next
    lea ecx, [rax - 0x2066]
    cmp ecx, 4
    jb .next
.put:
    mov rdi, rbx
    mov esi, r14d
    call buf_char
    jmp .next
.done:
    LEAVE

; visible_count: how many entries are not for MCP apps.  in rdi = array or 0   out rax
PRIV visible_count
    ENTER
    xor r12d, r12d
    call json_first
    mov rbx, rax
.next:
    test rbx, rbx
    jz .done
    mov rdi, rbx
    call mcr_visible
    add r12, rax
    mov rbx, [rbx + JN.next]
    jmp .next
.done:
    mov rax, r12
    LEAVE

; report: what `mcp list` says of one server, as a JSON object.  in rdi = SRV*   out rax
PRIV report
    ENTER 64
    mov rbx, rdi
    lea rdi, [arena_perm]
    call json_new_obj
    mov r12, rax
    lea rdi, [arena_perm]
    JSETS rdi, r12, "name", [rbx + SRV.name], [rbx + SRV.name + 8]
    mov rdi, [rbx + SRV.scope]
    call str_len
    mov r13, rax
    lea rdi, [arena_perm]
    JSETS rdi, r12, "scope", [rbx + SRV.scope], r13
    lea rdi, [arena_perm]
    JSETS rdi, r12, "source", [rbx + SRV.source], [rbx + SRV.source + 8]
    mov rdi, [rbx + SRV.cfg]
    LSTR rsi, rdx, "enabled"
    call json_get
    mov rdi, rax
    mov esi, 1
    call json_bool
    mov r13d, eax
    mov [L(0)], rax
    lea rdi, [arena_perm]
    JSETB rdi, r12, "enabled", [L(0)]
    JSTR [rbx + SRV.cfg], "exposure"
    test rax, rax
    jz .default
    STREQ rax, rdx, "codemode-deferred"
    jnz .default
    JSTR [rbx + SRV.cfg], "exposure"
    jmp .exposure
.default:
    JSTR [rbx + SRV.cfg], "exposure"
    test rax, rax
    jz .code
    mov r14, rax
    mov r15, rdx
    STREQ r14, r15, "codemode-deferred"
    mov rax, r14
    mov rdx, r15
    jz .exposure
.code:
    LSTR rax, rdx, "codemode"
.exposure:
    mov r8, rax
    mov r9, rdx
    lea rdi, [arena_perm]
    mov rsi, r12
    LSTR rdx, rcx, "exposure"
    call json_set_str
    ; transport: the URL, or the command line
    mov qword [tmp + BUF.len], 0
    JSTR [rbx + SRV.cfg], "url"
    test rax, rax
    jnz .url
    JSTR [rbx + SRV.cfg], "command"
    lea rdi, [tmp]
    mov rsi, rax
    call buf_append
    JGET [rbx + SRV.cfg], "args"
    mov rdi, rax
    call json_first
    mov r14, rax
.arg:
    test r14, r14
    jz .transport
    lea rdi, [tmp]
    mov sil, ' '
    call buf_byte
    lea rdi, [tmp]
    mov rsi, [r14 + JN.ptr]
    mov rdx, [r14 + JN.len]
    call buf_append
    mov r14, [r14 + JN.next]
    jmp .arg
.url:
    lea rdi, [tmp]
    mov rsi, rax
    call buf_append
.transport:
    lea rdi, [arena_perm]
    lea rsi, [tmp]
    call buf_dup
    mov r8, rax
    mov r9, rdx
    lea rdi, [arena_perm]
    mov rsi, r12
    LSTR rdx, rcx, "transport"
    call json_set_str
    LSTR r14, r15, "disabled"
    test r13d, r13d
    jz .state
    LSTR r14, r15, "failed"
    cmp qword [rbx + SRV.state], ST_AUTH
    jne .ready
    LSTR r14, r15, "needs-auth"
.ready:
    cmp qword [rbx + SRV.state], ST_READY
    jne .state
    LSTR r14, r15, "connected"
.state:
    mov [L(8)], r14
    mov [L(16)], r15
    lea rdi, [arena_perm]
    JSETS rdi, r12, "state", [L(8)], [L(16)]
    lea rdi, [arena_perm]
    call json_new_arr
    mov r14, rax
    lea rdi, [arena_perm]
    JSETN rdi, r12, "tools", r14
    test r13d, r13d
    jz .out
    cmp qword [rbx + SRV.state], ST_READY
    jne .failed
    mov qword [L(24)], 0        ; toolExposure object
    mov rdi, [rbx + SRV.tools]
    call json_first
    mov r15, rax
.tool:
    test r15, r15
    jz .resources
    JSTR r15, "name"
    mov [L(8)], rax
    mov [L(16)], rdx
    lea rdi, [arena_perm]
    mov rsi, rax
    call json_new_str
    mov rdi, r14
    mov rsi, rax
    call json_push
    mov rdi, [rbx + SRV.cfg]
    mov rsi, [L(8)]
    mov rdx, [L(16)]
    call mcf_exposure
    mov edi, eax
    call mcf_exposure_name
    mov [L(32)], rax
    mov [L(40)], rdx
    JSTR r12, "exposure"
    mov rdi, rax
    mov rsi, rdx
    mov rdx, [L(32)]
    mov rcx, [L(40)]
    call str_eq
    test eax, eax
    jnz .tnext
    cmp qword [L(24)], 0
    jne .have_map
    lea rdi, [arena_perm]
    call json_new_obj
    mov [L(24)], rax
    lea rdi, [arena_perm]
    JSETN rdi, r12, "toolExposure", [L(24)]
.have_map:
    lea rdi, [arena_perm]
    mov r8, [L(32)]
    mov r9, [L(40)]
    mov rsi, [L(24)]
    mov rdx, [L(8)]
    mov rcx, [L(16)]
    call json_set_str
.tnext:
    mov r15, [r15 + JN.next]
    jmp .tool
.resources:
    JGET [rbx + SRV.caps], "resources"
    test rax, rax
    jz .out
    mov rdi, rbx
    LSTR rsi, rdx, "resources/list"
    LSTR rcx, r8, "resources"
    lea r9, [arena_perm]
    call mcc_pages
    mov rdi, rax
    call visible_count
    mov [L(8)], rax
    lea rdi, [arena_perm]
    JSETI rdi, r12, "resources", [L(8)]
    mov rdi, rbx
    LSTR rsi, rdx, "resources/templates/list"
    LSTR rcx, r8, "resourceTemplates"
    lea r9, [arena_perm]
    call mcc_pages
    mov rdi, rax
    call visible_count
    mov [L(8)], rax
    lea rdi, [arena_perm]
    JSETI rdi, r12, "resourceTemplates", [L(8)]
    jmp .out
.failed:
    cmp qword [rbx + SRV.state], ST_AUTH
    je .out
    mov rdi, rbx
    call mcc_err_text
    mov r8, rax
    mov r9, rdx
    lea rdi, [arena_perm]
    mov rsi, r12
    LSTR rdx, rcx, "error"
    call json_set_str
.out:
    mov rax, r12
    LEAVE

; needs_node: is a codemode exposure among the report's?  in rdi = report   out eax
PRIV needs_node
    ENTER
    mov rbx, rdi
    JGET rbx, "enabled"
    mov rdi, rax
    xor esi, esi
    call json_bool
    test eax, eax
    jz .no
    JSTR rbx, "exposure"
    STREQ rax, rdx, "codemode"
    jnz .yes
    JGET rbx, "toolExposure"
    mov rdi, rax
    call json_first
    mov r12, rax
.next:
    test r12, r12
    jz .no
    JIS r12, "codemode"
    test eax, eax
    jnz .yes
    mov r12, [r12 + JN.next]
    jmp .next
.yes:
    mov eax, 1
    LEAVE
.no:
    xor eax, eax
    LEAVE

; line: printable text of a node member into out.  in rdi = report, rsi, rdx = member
PRIV line
    ENTER
    call json_get_str
    lea rdi, [out]
    mov rsi, rax
    call printable
    LEAVE

; print_report: the lines of one server.  in rdi = report node
PRIV print_report
    ENTER 64
    mov rbx, rdi
    JGET rbx, "tools"
    mov r12, rax
    mov rdi, rax
    call json_len
    mov r13, rax                ; number of tools
    mov rdi, rbx
    LSTR rsi, rdx, "name"
    call line
    lea rdi, [out]
    LSTR rsi, rdx, ": "
    call buf_append
    JSTR rbx, "state"
    mov r14, rax
    mov r15, rdx
    STREQ r14, r15, "connected"
    jz .auth
    lea rdi, [out]
    LSTR rsi, rdx, "s"
    cmp r13, 1
    jne .plural
    xor edx, edx
.plural:
    BFMT rdi, "connected, %u tool%s", r13, rsi, rdx
    jmp .info
.auth:
    STREQ r14, r15, "needs-auth"
    jz .as_is
    lea rdi, [out]
    LSTR rsi, rdx, "needs sign-in"
    call buf_append
    jmp .info
.as_is:
    lea rdi, [out]
    mov rsi, r14
    mov rdx, r15
    call buf_append
.info:
    JSTR rbx, "exposure"
    mov r14, rax
    mov r15, rdx
    JSTR rbx, "scope"
    lea rdi, [out]
    mov rsi, rax
    BFMT rdi, ` (%s, %s)\n  `, r14, r15, rsi, rdx
    mov rdi, rbx
    LSTR rsi, rdx, "transport"
    call line
    call say
    test r13, r13
    jz .resources
    lea rdi, [out]
    LSTR rsi, rdx, "  tools: "
    call buf_append
    mov rdi, r12
    call json_first
    mov r12, rax
.tool:
    test r12, r12
    jz .tools_done
    lea rdi, [out]
    mov rsi, [r12 + JN.ptr]
    mov rdx, [r12 + JN.len]
    call printable
    JGET rbx, "toolExposure"
    mov rdi, rax
    mov rsi, [r12 + JN.ptr]
    mov rdx, [r12 + JN.len]
    call json_get_str
    test rax, rax
    jz .sep
    lea rdi, [out]
    mov rsi, rax
    BFMT rdi, " [%s]", rsi, rdx
.sep:
    mov r12, [r12 + JN.next]
    test r12, r12
    jz .tools_done
    lea rdi, [out]
    LSTR rsi, rdx, ", "
    call buf_append
    jmp .tool
.tools_done:
    call say
.resources:
    JGET rbx, "resources"
    test rax, rax
    jz .needs
    mov rdi, rax
    call json_i64
    mov r12, rax
    JGET rbx, "resourceTemplates"
    mov rdi, rax
    call json_i64
    mov r13, rax
    lea rdi, [out]
    BFMT rdi, "  resources: %u, URI templates: %u", r12, r13
    call say
.needs:
    JSTR rbx, "state"
    STREQ rax, rdx, "needs-auth"
    jz .error
    lea rdi, [out]
    LSTR rsi, rdx, "  sign in with: typo mcp login "
    call buf_append
    mov rdi, rbx
    LSTR rsi, rdx, "name"
    call line
    call say
.error:
    JSTR rbx, "error"
    test rax, rax
    jz .warning
    mov qword [tmp + BUF.len], 0
    lea rdi, [tmp]
    mov rsi, rax
    call printable
    lea rdi, [out]
    LSTR rsi, rdx, "  "
    call buf_append
    mov r12, [tmp + BUF.ptr]
    mov r13, r12
    add r13, [tmp + BUF.len]
.char:
    cmp r12, r13
    jae .error_done
    movzx r14d, byte [r12]
    inc r12
    lea rdi, [out]
    mov esi, r14d
    call buf_byte
    cmp r14d, 10
    jne .char
    lea rdi, [out]
    LSTR rsi, rdx, "  "
    call buf_append
    jmp .char
.error_done:
    call say
.warning:
    JSTR rbx, "warning"
    test rax, rax
    jz .out
    lea rdi, [out]
    LSTR rsi, rdx, "  "
    call buf_append
    mov rdi, rbx
    LSTR rsi, rdx, "warning"
    call line
    call say
.out:
    LEAVE

; cmd_list: `mcp list`.  in rdi = STR array, rsi = count     out eax = exit code
PRIV cmd_list
    ENTER 64
    mov edx, 1 << OPT_JSON
    mov rcx, -1
    call options
    test rax, rax
    js .fail
    cmp qword [o_pos + BUF.len], 0
    je .load
    LSTR rdi, rsi, "list [--json]"
    call usage
    jmp .fail
.load:
    mov r15, [o_seen]           ; --json
    call configured
    test rax, rax
    js .fail
    ; connect every enabled server at once
    mov qword [pending], 0
    mov qword [all_done], 0
    xor ebx, ebx
.start:
    cmp rbx, [servers + BUF.len]
    jae .wait
    mov rax, [servers + BUF.ptr]
    mov r12, [rax + rbx]
    add rbx, 8
    JGET [r12 + SRV.cfg], "enabled"
    mov rdi, rax
    mov esi, 1
    call json_bool
    test eax, eax
    jz .start
    inc qword [pending]
    mov rdi, r12
    mov rsi, [cwd]
    mov rdx, [cwd + 8]
    lea rcx, [listed_one]
    xor r8d, r8d
    call mcc_connect
    jmp .start
.wait:
    cmp qword [pending], 0
    je .report
    lea rdi, [all_done]
    call loop_run_until
.report:
    lea rdi, [arena_perm]
    call json_new_arr
    mov r14, rax                ; reports
    mov qword [L(0)], 0         ; failed
    cmp qword [errors + BUF.len], 0
    je .reports
    mov qword [L(0)], 1
.reports:
    xor ebx, ebx
.one:
    cmp rbx, [servers + BUF.len]
    jae .node
    mov rax, [servers + BUF.ptr]
    mov rdi, [rax + rbx]
    add rbx, 8
    call report
    mov r12, rax
    mov rdi, r14
    mov rsi, rax
    call json_push
    JGET r12, "enabled"
    mov rdi, rax
    xor esi, esi
    call json_bool
    test eax, eax
    jz .one
    JSTR r12, "state"
    STREQ rax, rdx, "connected"
    jnz .one
    mov qword [L(0)], 1
    jmp .one
.node:
    lea rdi, [arena_perm]
    LSTR rsi, rdx, "node"
    call proc_which
    cmp rax, -ENOENT
    jne .print
    mov rdi, r14
    call json_first
    mov r12, rax
.warn:
    test r12, r12
    jz .print
    mov rdi, r12
    call needs_node
    test eax, eax
    jz .wnext
    lea rdi, [arena_perm]
    LSTR r8, r9, "Its tools run in codemode, which needs Node.js: there is no `node` on PATH. Install Node.js, or add the server again with --exposure direct."
    mov rsi, r12
    LSTR rdx, rcx, "warning"
    call json_set_str
.wnext:
    mov r12, [r12 + JN.next]
    jmp .warn
.print:
    bt r15, OPT_JSON
    jnc .text
    lea rdi, [arena_perm]
    call json_new_obj
    mov r12, rax
    lea rdi, [arena_perm]
    JSETN rdi, r12, "servers", r14
    lea rdi, [arena_perm]
    call json_new_arr
    mov r14, rax
    xor ebx, ebx
.err:
    cmp rbx, [errors + BUF.len]
    jae .errs
    mov rax, [errors + BUF.ptr]
    lea rdi, [arena_perm]
    mov rsi, [rax + rbx]
    mov rdx, [rax + rbx + 8]
    call json_new_str
    mov rdi, r14
    mov rsi, rax
    call json_push
    add rbx, STR_size
    jmp .err
.errs:
    lea rdi, [arena_perm]
    JSETN rdi, r12, "errors", r14
    cmp qword [note], 0
    je .json
    lea rdi, [arena_perm]
    JSETS rdi, r12, "note", [note], [note + 8]
.json:
    lea rdi, [out]
    mov rsi, r12
    mov edx, 2
    call json_write_pretty
    call say
    jmp .exit
.text:
    cmp qword [servers + BUF.len], 0
    jne .each
    cmp qword [errors + BUF.len], 0
    jne .each
    lea rdi, [out]
    LSTR rsi, rdx, "No MCP servers yet. Add one with: typo mcp add <name> -- <command>"
    call buf_append
    call say
.each:
    mov rdi, r14
    call json_first
    mov r12, rax
.r:
    test r12, r12
    jz .config_errors
    mov rdi, r12
    call print_report
    mov r12, [r12 + JN.next]
    jmp .r
.config_errors:
    xor ebx, ebx
.ce:
    cmp rbx, [errors + BUF.len]
    jae .note
    lea rdi, [out]
    LSTR rsi, rdx, "config error: "
    call buf_append
    mov rax, [errors + BUF.ptr]
    lea rdi, [out]
    mov rsi, [rax + rbx]
    mov rdx, [rax + rbx + 8]
    call printable
    call say
    add rbx, STR_size
    jmp .ce
.note:
    cmp qword [note], 0
    je .exit
    lea rdi, [out]
    mov rsi, [note]
    mov rdx, [note + 8]
    call buf_append
    call say
.exit:
    lea rdi, [servers]
    call mcc_close_all
    mov rax, [L(0)]
    LEAVE
.fail:
    call fail
    LEAVE

; ---- typo mcp ----

; mcp_cli: in rdi = STR array of the words after "mcp", rsi = count    out eax = exit code
FUNC mcp_cli
    ENTER 16
    mov rbx, rdi
    mov r12, rsi
    test rsi, rsi
    jz .help
    STREQ [rbx], [rbx + 8], "serve"
    jz .not_serve
    lea rdi, [rbx + 16]
    lea rsi, [r12 - 1]
    call mcs_serve
    LEAVE
.not_serve:
    STREQ [rbx], [rbx + 8], "help"
    jnz .help
    xor r13d, r13d
.flag:
    cmp r13, r12
    jae .command
    mov rax, r13
    shl rax, 4
    mov r14, [rbx + rax]
    mov r15, [rbx + rax + 8]
    STREQ r14, r15, "-h"
    jnz .help
    STREQ r14, r15, "--help"
    jnz .help
    inc r13
    jmp .flag
.command:
    lea rdi, [arena_perm]
    call sys_cwd
    test rax, rax
    js .fail
    mov [cwd], rax
    mov [cwd + 8], rdx
    mov r13, [rbx]
    mov r14, [rbx + 8]
    lea rdi, [rbx + 16]
    lea rsi, [r12 - 1]
    mov [L(0)], rdi
    mov [L(8)], rsi
    lea r15, [verbs]
.verb:
    cmp qword [r15], 0
    je .unknown
    mov rdi, r13
    mov rsi, r14
    mov rdx, [r15]
    mov rcx, [r15 + 8]
    call str_eq
    test eax, eax
    jnz .run
    add r15, 24
    jmp .verb
.run:
    mov rdi, [L(0)]
    mov rsi, [L(8)]
    call [r15 + 16]
    LEAVE
.unknown:
    ERRF `Unknown mcp command "%s".\n%s`, r13, r14, s_hint_addr, s_hint_len
.fail:
    call fail
    LEAVE
.help:
    lea rdi, [help_mcp]
    mov esi, help_mcp_len
    call out_write
    xor eax, eax
    LEAVE

; login and bus-bridge are not written: say so, never pretend
PRIV cmd_login
    ERRF "typo mcp login is not implemented in the assembly build yet. Sign in with the Rust build of typo; this build then uses the stored token until it expires."
    jmp fail
PRIV cmd_bridge
    ERRF "typo mcp bus-bridge is not implemented in the assembly build yet"
    jmp fail

section .rodata
%macro VERB 2
    [section .rodata.own]
%%s: db %1
%%e:
    __SECT__
    dq %%s, %%e - %%s, %2
%endmacro
align 8
verbs:
    VERB "list", cmd_list
    VERB "login", cmd_login
    VERB "logout", cmd_logout
    VERB "add", cmd_add
    VERB "remove", cmd_remove
    VERB "bus-bridge", cmd_bridge
    dq 0
