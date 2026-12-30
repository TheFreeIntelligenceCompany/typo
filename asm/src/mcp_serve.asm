; typo mcp serve: Typo as an MCP server over stdio, newline-delimited JSON-RPC
; (../src/mcp/server.rs). stdin is watched by the event loop, so pings and cancellations
; get through while a call runs; calls are carried out one at a time in arrival order.
;
; Not in this build, and therefore not offered: typo_classify, typo_todo, goal mode and a
; per-call read_only. A call that asks for one is refused.
%include "inc/typo.inc"
%include "src/mcp.inc"
%include "src/session.inc"
%include "src/agent.inc"

EOF_GRACE  equ 2000
LINE_LIMIT equ 64 * 1024 * 1024

; one queued request: sizes, then the id as written and the request line
struc QUEUED
    .total     resq 1           ; of the whole record, a multiple of 8
    .idlen     resq 1           ; 0 = a notification
    .linelen   resq 1
    .cancelled resq 1
endstruc

; a live conversation of this server
struc LIVE
    .id   resb STR_size
    .path resb STR_size         ; "" when nothing is saved
endstruc

section .rodata
serve_help:
    db "Usage:", 10
    db "  typo mcp serve [options]", 10, 10
    db "Expose Typo as a general-purpose Model Context Protocol (MCP) server over stdio", 10
    db "(newline-delimited JSON-RPC 2.0).", 10, 10
    db "Options:", 10
    db "  --cwd <dir>               Workspace root directory (default: current directory)", 10
    db "  --provider <name>         Default LLM provider for `typo_prompt`", 10
    db "  --model <id>              Default LLM model for `typo_prompt`", 10
    db "  --thinking <level>        Default reasoning level (off|minimal|low|medium|high|xhigh|max)", 10
    db "  --permission-mode <mode>  Permission layer: unrestricted, ask, auto, or read-only", 10
    db "  --read-only               Shorthand for --permission-mode read-only (hides write/edit/bash)", 10
    db "  --subagents               Enable native Typo subagents inside `typo_prompt`", 10
    db "  --tools <list>            Comma-separated allowlist of MCP tools to expose", 10
    db "  --no-extensions           Disable JS/TS extensions for lower memory/startup", 10
    db "  --offline                 Skip background catalog network refreshes", 10
    db "  --approve                 Trust project-local .pi/ resources", 10
    db "  --no-approve              Do not trust project-local .pi/ resources"
serve_help_len equ $ - serve_help

init_head: db '{"protocolVersion":"'
init_head_len equ $ - init_head
init_tail:
    db '","capabilities":{"tools":{"listChanged":false},"resources":{"subscribe":false,"listChanged":false},'
    db '"prompts":{"listChanged":false},"logging":{},"completions":{}},"serverInfo":{"name":"typo","version":"'
    db TYPO_VERSION
    db '"},"instructions":"Typo coding-agent MCP server. Use `typo_prompt` for multi-turn agentic coding/research tasks and '
    db '`read`/`grep`/`find`/`ls`/`write`/`edit`/`bash` for direct workspace operations (governed by Typo', "'", 's permission policy)."}'
init_tail_len equ $ - init_tail

def_prompt:
    db '{"name":"typo_prompt","description":"Run an autonomous Typo coding-agent turn in the configured workspace. '
    db 'Supports persistent multi-turn conversations via `session_id` and model overrides.",'
    db '"inputSchema":{"type":"object","properties":{'
    db '"prompt":{"type":"string","description":"Instruction or question for Typo."},'
    db '"session_id":{"type":"string","description":"Optional ID of a conversation to continue: the `sessionId` of an earlier result. Omit to start a new one."},'
    db '"sessionId":{"type":"string","description":"Same as `session_id`."},'
    db '"model":{"type":"string","description":"Optional model override (`provider/id` or model id)."},'
    db '"thinking":{"type":"string","description":"Optional reasoning level (`off`, `low`, `medium`, `high`, `xhigh`, `max`)."}},'
    db '"required":["prompt"]}}'
def_prompt_len equ $ - def_prompt
def_sessions:
    db '{"name":"typo_sessions","description":"List saved Pi v3 sessions for this workspace or read the projected messages of a specific session.",'
    db '"inputSchema":{"type":"object","properties":{'
    db '"action":{"type":"string","enum":["list","read"],"description":"Operation (default: list)."},'
    db '"session_id":{"type":"string","description":"Session ID or path (required for `read`)."},'
    db '"all_workspaces":{"type":"boolean","description":"Include sessions from all directories when listing."}}}}'
def_sessions_len equ $ - def_sessions
def_models:
    db '{"name":"typo_models","description":"List available authenticated LLM and System-1 classifier models configured in Typo.",'
    db '"inputSchema":{"type":"object","properties":{'
    db '"kind":{"type":"string","enum":["all","chat","classifier"],"description":"Model category filter (default: all)."}}}}'
def_models_len equ $ - def_models

templates_json:
    db '{"resourceTemplates":[{"uriTemplate":"typo://session/{session_id}","name":"Typo Session Transcript",'
    db '"description":"Projected Pi v3 messages for a specific Typo session ID.","mimeType":"application/json"}]}'
templates_json_len equ $ - templates_json
resources_json:
    db '[{"uri":"typo://sessions","name":"Workspace Sessions","description":"Index of live and saved Pi v3 sessions for the current workspace","mimeType":"application/json"},'
    db '{"uri":"typo://models","name":"Available Models","description":"Authenticated LLM and System-1 classifier models configured in Typo","mimeType":"application/json"},'
    db '{"uri":"typo://permissions","name":"Permissions Policy","description":"Effective 3-layer permissions mode and rule summary","mimeType":"text/plain"}]'
resources_json_len equ $ - resources_json
prompts_json:
    db '{"prompts":[{"name":"typo_goal","description":"Run an autonomous, verified goal-completion loop with task tracking",'
    db '"arguments":[{"name":"objective","description":"Concrete goal to achieve and verify","required":true}]}]}'
prompts_json_len equ $ - prompts_json

goal_head: db "[Goal Mode Active]", 10, "Objective: "
goal_head_len equ $ - goal_head
goal_tail:
    db 10, 10, "Work autonomously until this goal is genuinely achieved and verified:", 10
    db '1. Break the objective into concrete tasks using the `todo` tool (`action: "set"`).', 10
    db "2. Execute each task thoroughly and update statuses as you go.", 10
    db '3. Before finishing, run real verification (tests, commands, or checks) for every completed task and mark each `status: "done", verified: true` with a brief verification `note`.', 10
    db "4. Only conclude once every task is verified complete (or clearly marked `blocked` with an explanation)."
goal_tail_len equ $ - goal_tail

%macro NAME 1
    [section .rodata.names]
%%s: db %1
%%e:
    __SECT__
    dq %%s, %%e - %%s
%endmacro

; rows of STR; the first five are this server's own, the rest are the coding tools
align 8
tool_rows:
    NAME "typo_prompt"
    NAME "typo_classify"
    NAME "typo_todo"
    NAME "typo_sessions"
    NAME "typo_models"
coding_rows:
    NAME "read"
    NAME "grep"
    NAME "find"
    NAME "ls"
    NAME "write"
    NAME "edit"
    NAME "bash"
rows_end:
CODING equ (rows_end - coding_rows) / 16
ROWS   equ (rows_end - tool_rows) / 16

version_rows:
    NAME "2025-11-25"
    NAME "2025-06-18"
    NAME "2025-03-26"
    NAME "2024-11-05"
versions_end:

level_rows:
    NAME "debug"
    NAME "info"
    NAME "notice"
    NAME "warning"
    NAME "error"
    NAME "critical"
    NAME "alert"
    NAME "emergency"
levels_end:

thinking_rows:
    NAME "off"
    NAME "minimal"
    NAME "low"
    NAME "medium"
    NAME "high"
    NAME "xhigh"
    NAME "max"
thinking_end:

signals: db 1, 2, 15, 0         ; SIGHUP, SIGINT, SIGTERM

section .bss
alignb 8
sv_args:     resq 1             ; ARGS*
sv_cwd:      resq 2
sv_mode:     resq 2             ; the permission mode in force
sv_allow:    resq 2             ; --tools list, 0 = every tool
sv_allowed:  resq 1             ; --tools was given
sv_argv:     resb BUF_size      ; STR rows handed to args_parse
sv_in:       resb BUF_size
sv_queue:    resb BUF_size      ; QUEUED records
sv_eof:      resq 1
sv_gone:     resq 1             ; stdout cannot be written
sv_signal:   resq 1
sv_stop:     resq 1             ; cancel everything (signal, grace over, gone)
sv_cancel:   resq 1             ; cancel the running request
sv_current:  resq 2             ; the id of the running request as written
sv_token:    resq 1             ; progress token node of the running prompt
sv_step:     resq 1
sv_done:     resq 1             ; a direct tool call has ended
sv_result:   resq 1
sv_error:    resq 1
sv_session:  resq 1             ; sess_open ran
sv_agent:    resq 1             ; agent_init ran
sv_fresh:    resq 1             ; the open session has not been used
sv_live:     resb BUF_size      ; LIVE rows
sv_out:      resb BUF_size
sv_text:     resb BUF_size
sv_tmp:      resb BUF_size
sv_arena:    resb ARENA_size    ; the running request
sv_reader:   resb ARENA_size    ; lines as they arrive
sv_events:   resb ARENA_size

section .text

; ---- small helpers ----

; in_rows: is a text one of these STR rows?  in rdi, rsi = text, rdx = first, rcx = end
; out eax
PRIV in_rows
    ENTER
    mov r12, rdi
    mov r13, rsi
    mov rbx, rdx
    mov r14, rcx
.next:
    xor eax, eax
    cmp rbx, r14
    jae .out
    mov rdi, r12
    mov rsi, r13
    mov rdx, [rbx]
    mov rcx, [rbx + 8]
    add rbx, 16
    call str_eq
    test eax, eax
    jz .next
.out:
    LEAVE

; text_reset / text_add / text_json: the work buffer sv_text
PRIV text_reset
    mov qword [sv_text + BUF.len], 0
    ret
PRIV text_add                    ; rsi, rdx = text
    mov rdx, rsi
    mov rsi, rdi
    lea rdi, [sv_text]
    jmp buf_append
PRIV text_json                   ; rdi = node
    mov rsi, rdi
    lea rdi, [sv_text]
    jmp json_write

; parse: a JSON text of ours into the request arena.  in rdi, rsi     out rax = node
PRIV parse
    mov rdx, rsi
    mov rsi, rdi
    lea rdi, [sv_arena]
    jmp json_parse_copy

PRIV new_obj
    lea rdi, [sv_arena]
    jmp json_new_obj
PRIV new_arr
    lea rdi, [sv_arena]
    jmp json_new_arr

; send: write sv_out as one line. A client that is gone ends the server.
PRIV send
    sub rsp, 8
    cmp qword [sv_gone], 0
    jne .out
    mov rdi, [sv_out + BUF.ptr]
    mov rsi, [sv_out + BUF.len]
    call out_line
    test rax, rax
    jns .out
    mov qword [sv_gone], 1
    mov qword [sv_stop], 1
    mov qword [sv_cancel], 1
.out:
    add rsp, 8
    ret

; frame_head: begin {"jsonrpc":"2.0","id":ID, in sv_out.  in rdi, rsi = id as written
PRIV frame_head
    ENTER
    mov r12, rdi
    mov r13, rsi
    mov qword [sv_out + BUF.len], 0
    lea rdi, [sv_out]
    LSTR rsi, rdx, '{"jsonrpc":"2.0","id":'
    call buf_append
    test r13, r13
    jz .null
    lea rdi, [sv_out]
    mov rsi, r12
    mov rdx, r13
    call buf_append
    LEAVE
.null:
    lea rdi, [sv_out]
    LSTR rsi, rdx, "null"
    call buf_append
    LEAVE

; reply_text: answer the running request with a result already written as JSON.
; in  rdi, rsi = result text
PRIV reply_text
    ENTER
    mov r12, rdi
    mov r13, rsi
    mov rdi, [sv_current]
    mov rsi, [sv_current + 8]
    test rsi, rsi
    jz .out                     ; a notification gets no answer
    cmp qword [sv_cancel], 0
    jne .out                    ; nor does a cancelled request
    call frame_head
    lea rdi, [sv_out]
    LSTR rsi, rdx, ',"result":'
    call buf_append
    lea rdi, [sv_out]
    mov rsi, r12
    mov rdx, r13
    call buf_append
    lea rdi, [sv_out]
    mov esi, '}'
    call buf_byte
    call send
.out:
    LEAVE

; reply: answer with a result node.  in rdi = node
PRIV reply
    ENTER
    mov rbx, rdi
    mov qword [sv_tmp + BUF.len], 0
    lea rdi, [sv_tmp]
    mov rsi, rbx
    call json_write
    mov rdi, [sv_tmp + BUF.ptr]
    mov rsi, [sv_tmp + BUF.len]
    call reply_text
    LEAVE

; reply_wrapped: answer {"KEY":node}.  in rdi = node, rsi, rdx = key
PRIV reply_wrapped
    ENTER
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    call new_obj
    mov r14, rax
    lea rdi, [sv_arena]
    mov rsi, rax
    mov rdx, r12
    mov rcx, r13
    mov r8, rbx
    call json_set
    mov rdi, r14
    call reply
    LEAVE

; reply_error: in edi = code, rsi, rdx = message
PRIV reply_error
    ENTER
    movsxd r14, edi
    mov r12, rsi
    mov r13, rdx
    cmp qword [sv_current + 8], 0
    je .out
    cmp qword [sv_cancel], 0
    jne .out
    mov rdi, [sv_current]
    mov rsi, [sv_current + 8]
    call frame_head
    mov rdi, r14
    mov rsi, r12
    mov rdx, r13
    call error_tail
.out:
    LEAVE

; error_tail: append ,"error":{...}} to sv_out and send.  in rdi = code, rsi, rdx = message
PRIV error_tail
    ENTER
    mov r14, rdi
    mov r12, rsi
    mov r13, rdx
    lea rdi, [sv_out]
    LSTR rsi, rdx, ',"error":{"code":'
    call buf_append
    lea rdi, [sv_out]
    mov rsi, r14
    call buf_i64
    lea rdi, [sv_out]
    LSTR rsi, rdx, ',"message":'
    call buf_append
    lea rdi, [sv_out]
    mov rsi, r12
    mov rdx, r13
    call json_write_str
    lea rdi, [sv_out]
    LSTR rsi, rdx, "}}"
    call buf_append
    call send
    LEAVE

; say_error: an error about a line that is no request.  in edi = code, rsi, rdx = message
PRIV say_error
    ENTER
    movsxd r14, edi
    mov r12, rsi
    mov r13, rdx
    xor edi, edi
    xor esi, esi
    call frame_head
    mov rdi, r14
    mov rsi, r12
    mov rdx, r13
    call error_tail
    LEAVE

; tool_result: a CallToolResult.  in rdi, rsi = text, rdx = structured content (node),
; rcx = 1 for an error
PRIV tool_result
    ENTER 16
    mov r12, rdi
    mov r13, rsi
    mov r14, rdx
    mov r15, rcx
    call text_reset
    LSTR rdi, rsi, '{"content":[{"type":"text","text":'
    call text_add
    lea rdi, [sv_text]
    mov rsi, r12
    mov rdx, r13
    call json_write_str
    LSTR rdi, rsi, "}]"
    call text_add
    test r15, r15
    jnz .error
    LSTR rdi, rsi, ',"structuredContent":'
    call text_add
    mov rdi, r14
    call text_json
    LSTR rdi, rsi, ',"isError":false}'
    call text_add
    jmp .send
.error:
    LSTR rdi, rsi, ',"isError":true}'
    call text_add
.send:
    mov rdi, [sv_text + BUF.ptr]
    mov rsi, [sv_text + BUF.len]
    call reply_text
    LEAVE

PRIV tool_err                    ; rdi, rsi = text
    mov rdx, 0
    mov rcx, 1
    jmp tool_result

PRIV tool_code                   ; rdi = -E_MSG
    sub rsp, 8
    call err_text
    mov rdi, rax
    mov rsi, rdx
    add rsp, 8
    jmp tool_err

; tool_data: a result whose text is its structured content written out.  in rdi = node
PRIV tool_data
    ENTER
    mov r12, rdi
    mov qword [sv_tmp + BUF.len], 0
    lea rdi, [sv_tmp]
    mov rsi, r12
    call json_write
    mov rdi, [sv_tmp + BUF.ptr]
    mov rsi, [sv_tmp + BUF.len]
    mov rdx, r12
    xor ecx, ecx
    call tool_result
    LEAVE

; ---- options ----

; push_arg: add a word for args_parse.  in rdi, rsi = text
PRIV push_arg
    ENTER 16
    mov [L(0)], rdi
    mov [L(8)], rsi
    lea rdi, [sv_argv]
    lea rsi, [L(0)]
    mov edx, 16
    call buf_append
    LEAVE

; options: read the words after "serve".  in rdi = STR array, rsi = count
; out rax = 0 go on, 1 help was printed, negative error
PRIV options
    ENTER 48
    mov rbx, rdi
    mov r12, rsi
    shl r12, 4
    add r12, rdi
    mov r14, rdi
.scan:                          ; -h anywhere wins
    cmp r14, r12
    jae .start
    STREQ [r14], [r14 + 8], "-h"
    jnz .help
    STREQ [r14], [r14 + 8], "--help"
    jnz .help
    add r14, 16
    jmp .scan
.help:
    lea rdi, [serve_help]
    mov esi, serve_help_len
    call out_line
    mov eax, 1
    LEAVE
.start:
%macro ARG 1
    LSTR rdi, rsi, %1
    call push_arg
%endmacro
    ARG "--mode"
    ARG "rpc"
    ARG "--no-extensions"
.next:
    cmp rbx, r12
    jae .parse
    mov r14, [rbx]
    mov r15, [rbx + 8]
    add rbx, 16
%macro OPTION 2
    STREQ r14, r15, %1
    jnz %2
%endmacro
    OPTION "--cwd", .cwd
    OPTION "--provider", .provider
    OPTION "--model", .model
    OPTION "--thinking", .thinking
    OPTION "--permission-mode", .mode
    OPTION "--read-only", .read_only
    OPTION "--subagents", .subagents
    OPTION "--tools", .tools
    OPTION "--no-extensions", .next
    OPTION "--extensions", .next
    OPTION "--offline", .offline
    OPTION "--no-session", .no_session
    OPTION "--approve", .approve
    OPTION "-a", .approve
    OPTION "--no-approve", .refuse
    OPTION "-na", .refuse
    ERRF "Unknown option `%s` for `typo mcp serve`. Run `typo mcp serve --help`.", r14, r15
    LEAVE
.cwd:
    cmp rbx, r12
    jae .no_cwd
    mov r14, [rbx]
    mov r15, [rbx + 8]
    add rbx, 16
    mov rdi, r14
    mov rsi, r15
    call sys_chdir
    test rax, rax
    jns .next
    ERRF "--cwd directory does not exist: %s", r14, r15
    LEAVE
.no_cwd:
    ERRF "--cwd requires a directory path"
    LEAVE
%macro VALUED 3
%1:
    cmp rbx, r12
    jae %%missing
    ARG %2
    mov rdi, [rbx]
    mov rsi, [rbx + 8]
    add rbx, 16
    call push_arg
    jmp .next
%%missing:
    ERRF %3
    LEAVE
%endmacro
    VALUED .provider, "--provider", "--provider requires a value"
    VALUED .model, "--model", "--model requires a value"
    VALUED .thinking, "--thinking", "--thinking requires a value"
.mode:
    cmp rbx, r12
    jae .no_mode
    mov r14, [rbx]
    mov r15, [rbx + 8]
    add rbx, 16
    mov rdi, r14
    mov rsi, r15
    call args_permission_mode
    test rax, rax
    jz .bad_mode
    mov [sv_mode], rax
    mov [sv_mode + 8], rdx
    jmp .next
.no_mode:
    ERRF "--permission-mode requires unrestricted, ask, auto, or read-only"
    LEAVE
.bad_mode:
    ERRF "Invalid --permission-mode `%s`", r14, r15
    LEAVE
.read_only:
    LSTR rax, rdx, "read-only"
    mov [sv_mode], rax
    mov [sv_mode + 8], rdx
    jmp .next
.subagents:
    ARG "--subagents"
    jmp .next
.tools:
    cmp rbx, r12
    jae .no_tools
    mov rax, [rbx]
    mov [sv_allow], rax
    mov rax, [rbx + 8]
    mov [sv_allow + 8], rax
    mov qword [sv_allowed], 1
    add rbx, 16
    jmp .next
.no_tools:
    ERRF "--tools requires a comma-separated list"
    LEAVE
.offline:
    ARG "--offline"
    jmp .next
.no_session:
    ARG "--no-session"
    jmp .next
.approve:
    ARG "--approve"
    jmp .next
.refuse:
    ARG "--no-approve"
    jmp .next
.parse:
    cmp qword [sv_mode + 8], 0
    je .parsed
    ARG "--permission-mode"
    mov rdi, [sv_mode]
    mov rsi, [sv_mode + 8]
    call push_arg
.parsed:
    mov rdi, [sv_argv + BUF.ptr]
    mov rsi, [sv_argv + BUF.len]
    shr rsi, 4
    call args_parse
    mov [sv_args], rax
    cmp qword [sv_allowed], 0
    je .good
    call unknown_tools
.good:
    xor eax, eax
    LEAVE

; listed: is a name in the --tools list?  in rdi, rsi     out eax
PRIV listed
    ENTER 32
    mov r12, rdi
    mov r13, rsi
    mov rbx, [sv_allow]
    mov r14, [sv_allow + 8]
.next:
    mov rdi, rbx
    mov rsi, r14
    mov edx, ','
    call str_find_byte
    mov r15, rax
    test rax, rax
    jns .part
    mov r15, r14
.part:
    mov rdi, rbx
    mov rsi, r15
    call str_trim
    mov rdi, rax
    mov rsi, rdx
    mov rdx, r12
    mov rcx, r13
    call str_eq
    test eax, eax
    jnz .out
    cmp r15, r14
    jae .no
    lea rbx, [rbx + r15 + 1]
    sub r14, r15
    dec r14
    jmp .next
.no:
    xor eax, eax
.out:
    LEAVE

; unknown_tools: warn about names of --tools that are no tool, sorted as the Rust program
PRIV unknown_tools
    ENTER 64
    %define .found L(0)          ; BUF of STR
    xor eax, eax
    mov [.found + BUF.ptr], rax
    mov [.found + BUF.len], rax
    mov [.found + BUF.cap], rax
    mov rbx, [sv_allow]
    mov r14, [sv_allow + 8]
.next:
    mov rdi, rbx
    mov rsi, r14
    mov edx, ','
    call str_find_byte
    mov r15, rax
    test rax, rax
    jns .part
    mov r15, r14
.part:
    mov rdi, rbx
    mov rsi, r15
    call str_trim
    mov [L(32)], rax
    mov [L(40)], rdx
    test rdx, rdx
    jz .step
    mov rdi, rax
    mov rsi, rdx
    lea rdx, [tool_rows]
    lea rcx, [rows_end]
    call in_rows
    test eax, eax
    jnz .step
    xor r12d, r12d
.same:
    cmp r12, [.found + BUF.len]
    jae .new
    mov rax, [.found + BUF.ptr]
    mov rdi, [rax + r12]
    mov rsi, [rax + r12 + 8]
    add r12, 16
    mov rdx, [L(32)]
    mov rcx, [L(40)]
    call str_eq
    test eax, eax
    jnz .step
    jmp .same
.new:
    lea rdi, [.found]
    lea rsi, [L(32)]
    mov edx, 16
    call buf_append
.step:
    cmp r15, r14
    jae .sort
    lea rbx, [rbx + r15 + 1]
    sub r14, r15
    dec r14
    jmp .next
.sort:
    cmp qword [.found + BUF.len], 0
    je .out
    mov rdi, [.found + BUF.ptr]
    mov rsi, [.found + BUF.len]
    shr rsi, 4
    cmp rsi, 2
    jb .print
    mov edx, 16
    lea rcx, [by_text]
    xor r8d, r8d
    call mem_sort
.print:
    call text_reset
    LSTR rdi, rsi, "Warning: --tools names no tool: "
    call text_add
    xor r12d, r12d
.name:
    cmp r12, [.found + BUF.len]
    jae .said
    test r12, r12
    jz .first
    LSTR rdi, rsi, ", "
    call text_add
.first:
    mov rax, [.found + BUF.ptr]
    mov rdi, [rax + r12]
    mov rsi, [rax + r12 + 8]
    add r12, 16
    call text_add
    jmp .name
.said:
    ERRLN "%s", qword [sv_text + BUF.ptr], qword [sv_text + BUF.len]
.out:
    lea rdi, [.found]
    call buf_free
    LEAVE
    %undef .found

PRIV by_text                     ; rdi, rsi = STR*
    mov rax, rsi
    mov rsi, [rdi + 8]
    mov rdi, [rdi]
    mov rdx, [rax]
    mov rcx, [rax + 8]
    jmp str_cmp

; exposed: may a tool of this name be used?  in rdi, rsi     out eax
PRIV exposed
    ENTER
    mov r12, rdi
    mov r13, rsi
    STREQ [sv_mode], [sv_mode + 8], "read-only"
    jz .allow
    STREQ r12, r13, "write"
    jnz .no
    STREQ r12, r13, "edit"
    jnz .no
    STREQ r12, r13, "bash"
    jnz .no
.allow:
    mov eax, 1
    cmp qword [sv_allowed], 0
    je .out
    mov rdi, r12
    mov rsi, r13
    call listed
    jmp .out
.no:
    xor eax, eax
.out:
    LEAVE

; ---- reading ----

PRIV on_stdin                    ; rdi = context, esi = events, edx = fd
    ENTER
    lea rdi, [sv_in]
    mov esi, 65536
    call buf_reserve
    mov rsi, rax
    xor edi, edi
    mov edx, 65536
    call sys_read
    cmp rax, -EAGAIN
    je .out
    test rax, rax
    jle .end
    add [sv_in + BUF.len], rax
    xor edi, edi
    call lines
    cmp qword [sv_in + BUF.len], LINE_LIMIT
    jbe .out
    ERRLN "Error: a JSON-RPC line is longer than 64 MiB"
.end:
    mov edi, 1
    call lines
    mov qword [sv_eof], 1
    xor edi, edi
    call loop_fd_del
    mov edi, EOF_GRACE
    lea rsi, [grace_over]
    xor edx, edx
    call loop_timer_add
.out:
    LEAVE

PRIV grace_over
    mov qword [sv_stop], 1
    mov qword [sv_cancel], 1
    ret

PRIV on_signal                   ; rdi = context, esi = signal
    cmp qword [sv_signal], 0
    jne .again
    mov eax, esi
    mov [sv_signal], rax
    mov qword [sv_stop], 1
    mov qword [sv_cancel], 1
    ret
.again:
    sub rsp, 8
    lea edi, [rsi + 128]
    call sys_exit

; lines: take the whole lines of sv_in.  in edi = 1 to take a last line without newline
PRIV lines
    ENTER
    mov r15d, edi
.next:
    mov rdi, [sv_in + BUF.ptr]
    mov rsi, [sv_in + BUF.len]
    test rsi, rsi
    jz .out
    mov edx, 10
    call str_find_byte
    test rax, rax
    js .partial
    mov rbx, rax
    mov rdi, [sv_in + BUF.ptr]
    mov rsi, rbx
    call line
    lea rdi, [sv_in]
    lea rsi, [rbx + 1]
    call buf_consume
    jmp .next
.partial:
    test r15d, r15d
    jz .out
    mov rdi, [sv_in + BUF.ptr]
    mov rsi, [sv_in + BUF.len]
    call line
    mov qword [sv_in + BUF.len], 0
.out:
    LEAVE

; line: one line from the client.  in rdi, rsi
PRIV line
    ENTER 32
    mov qword [L(0) + BUF.ptr], 0
    mov qword [L(0) + BUF.len], 0
    mov qword [L(0) + BUF.cap], 0
    mov rdx, rsi
    mov rsi, rdi
    lea rdi, [L(0)]
    call utf8_lossy
    mov rdi, [L(0) + BUF.ptr]
    mov rsi, [L(0) + BUF.len]
    call str_trim
    test rdx, rdx
    jz .out
    mov rsi, rax
    lea rdi, [sv_reader]
    call json_parse
    test rax, rax
    js .bad
    mov r12, rax
    mov rdi, rax
    call json_type
    cmp eax, JT_ARR
    jne .one
    mov rdi, r12
    call json_len
    test rax, rax
    jz .one
    mov rdi, r12
    call json_first
    mov r12, rax
.member:
    test r12, r12
    jz .out
    mov rdi, r12
    call message
    mov r12, [r12 + JN.next]
    jmp .member
.one:
    mov rdi, r12
    call message
    jmp .out
.bad:
    mov edi, -32700
    LSTR rsi, rdx, "Parse error"
    call say_error
.out:
    lea rdi, [L(0)]
    call buf_free
    lea rdi, [sv_reader]
    call arena_reset
    LEAVE

; id_text: the id of a message as written, in sv_reader; 0, 0 for none or null.
; in  rdi = id node or 0      out rax, rdx
PRIV id_text
    ENTER 32
    mov rbx, rdi
    xor eax, eax
    xor edx, edx
    test rbx, rbx
    jz .out
    mov rdi, rbx
    call json_type
    cmp eax, JT_NULL
    je .none
    mov qword [L(0) + BUF.ptr], 0
    mov qword [L(0) + BUF.len], 0
    mov qword [L(0) + BUF.cap], 0
    lea rdi, [L(0)]
    mov rsi, rbx
    call json_write
    lea rdi, [sv_reader]
    mov rsi, [L(0) + BUF.ptr]
    mov rdx, [L(0) + BUF.len]
    call arena_dup
    mov r12, rax
    mov r13, rdx
    lea rdi, [L(0)]
    call buf_free
    mov rax, r12
    mov rdx, r13
    jmp .out
.none:
    xor eax, eax
    xor edx, edx
.out:
    LEAVE

; message: one message: cancellations and pings are dealt with now, the rest is queued.
; in  rdi = node
PRIV message
    ENTER 48
    mov rbx, rdi
    call json_type
    cmp eax, JT_OBJ
    jne .not_object
    JGET rbx, "method"
    mov r12, rax
    mov rdi, rax
    test rax, rax
    jz .other
    LSTR rsi, rdx, "notifications/cancelled"
    call json_is
    test eax, eax
    jnz .cancel
.other:
    JGET rbx, "id"
    mov rdi, rax
    call id_text
    mov r13, rax
    mov r14, rdx
    test r14, r14
    jz .queue
    test r12, r12
    jz .queue
    mov rdi, r12
    LSTR rsi, rdx, "ping"
    call json_is
    test eax, eax
    jz .queue
    mov rdi, r13
    mov rsi, r14
    call frame_head
    lea rdi, [sv_out]
    LSTR rsi, rdx, ',"result":{}}'
    call buf_append
    call send
    LEAVE
.queue:
    mov qword [L(0) + BUF.ptr], 0
    mov qword [L(0) + BUF.len], 0
    mov qword [L(0) + BUF.cap], 0
    lea rdi, [L(0)]
    mov rsi, rbx
    call json_write
    mov r15, [L(0) + BUF.len]
    lea rax, [r14 + r15 + QUEUED_size + 7]
    and rax, -8
    mov r12, rax                    ; record size
    lea rdi, [sv_queue]
    mov rsi, rax
    call buf_reserve
    mov [rax + QUEUED.total], r12
    mov [rax + QUEUED.idlen], r14
    mov [rax + QUEUED.linelen], r15
    mov qword [rax + QUEUED.cancelled], 0
    add [sv_queue + BUF.len], r12
    mov rbx, rax
    lea rdi, [rax + QUEUED_size]
    mov rsi, r13
    mov rdx, r14
    call mem_copy
    lea rdi, [rbx + QUEUED_size + r14]
    mov rsi, [L(0) + BUF.ptr]
    mov rdx, r15
    call mem_copy
    lea rdi, [L(0)]
    call buf_free
    LEAVE
.cancel:
    JGET rbx, "params"
    mov rdi, rax
    LSTR rsi, rdx, "requestId"
    call json_get
    mov rdi, rax
    call id_text
    test rdx, rdx
    jz .out
    mov r13, rax
    mov r14, rdx
    mov rdi, rax
    mov rsi, rdx
    mov rdx, [sv_current]
    mov rcx, [sv_current + 8]
    call str_eq
    test eax, eax
    jz .waiting
    mov qword [sv_cancel], 1
.waiting:
    xor r15d, r15d
.scan:
    cmp r15, [sv_queue + BUF.len]
    jae .out
    mov rbx, [sv_queue + BUF.ptr]
    add rbx, r15
    add r15, [rbx + QUEUED.total]
    lea rdi, [rbx + QUEUED_size]
    mov rsi, [rbx + QUEUED.idlen]
    mov rdx, r13
    mov rcx, r14
    call str_eq
    test eax, eax
    jz .scan
    mov qword [rbx + QUEUED.cancelled], 1
    jmp .scan
.not_object:
    mov edi, -32600
    LSTR rsi, rdx, "Invalid Request: expected JSON object"
    call say_error
.out:
    LEAVE

; ---- tools/list ----

; push_def: add one of our own definitions when exposed.  in rdi = array, rsi, rdx = JSON
PRIV push_def
    ENTER
    mov rbx, rdi
    mov rdi, rsi
    mov rsi, rdx
    call parse
    mov r12, rax
    JSTR r12, "name"
    mov rdi, rax
    mov rsi, rdx
    call exposed
    test eax, eax
    jz .out
    mov rdi, rbx
    mov rsi, r12
    call json_push
.out:
    LEAVE

PRIV do_list_tools
    ENTER
    call new_arr
    mov rbx, rax
%macro DEF 1
    mov rdi, rbx
    lea rsi, [%1]
    mov edx, %1 %+ _len
    call push_def
%endmacro
    DEF def_prompt
    DEF def_sessions
    DEF def_models
    lea rdi, [sv_arena]
    lea rsi, [coding_rows]
    mov edx, CODING
    call tool_definitions
    mov rdi, rax
    call json_first
    mov r12, rax
.next:
    test r12, r12
    jz .done
    mov r13, r12
    mov r12, [r12 + JN.next]
    JSTR r13, "name"
    mov r14, rax
    mov r15, rdx
    mov rdi, rax
    mov rsi, rdx
    call exposed
    test eax, eax
    jz .next
    lea rdi, [sv_arena]
    JGET r13, "parameters"
    mov rsi, rax
    lea rdi, [sv_arena]
    call json_clone
    mov [sv_result], rax
    STREQ r14, r15, "bash"
    jz .schema
    ; nothing here reads or stops a background job
    JGET [sv_result], "properties"
    mov [sv_error], rax
    mov rdi, rax
    LSTR rsi, rdx, "background"
    call json_remove
    mov rdi, [sv_error]
    LSTR rsi, rdx, "label"
    call json_remove
.schema:
    call new_obj
    mov r14, rax
    JSTR r13, "name"
    mov r8, rax
    mov r9, rdx
    lea rdi, [sv_arena]
    mov rsi, r14
    LSTR rdx, rcx, "name"
    call json_set_str
    JSTR r13, "description"
    mov r8, rax
    mov r9, rdx
    lea rdi, [sv_arena]
    mov rsi, r14
    LSTR rdx, rcx, "description"
    call json_set_str
    lea rdi, [sv_arena]
    mov rsi, r14
    LSTR rdx, rcx, "inputSchema"
    mov r8, [sv_result]
    call json_set
    mov rdi, rbx
    mov rsi, r14
    call json_push
    jmp .next
.done:
    mov rdi, rbx
    LSTR rsi, rdx, "tools"
    call reply_wrapped
    LEAVE

; ---- direct tools ----

PRIV direct_done                 ; rdi = context, rsi = result node, edx = 1 for an error
    mov qword [sv_done], 1
    mov [sv_result], rsi
    mov eax, edx
    mov [sv_error], rax
    ret

; reads_only: a tool that cannot change anything.  in rdi, rsi = name     out eax
PRIV reads_only
    lea rdx, [coding_rows]
    lea rcx, [coding_rows + 4 * 16]
    jmp in_rows

; rules_exist: are there permissions.json or hooks, which this build cannot enforce?
; out eax
PRIV rules_exist
    ENTER TOOLCALL_size
    lea rbx, [L(0)]
    mov rdi, rbx
    mov esi, TOOLCALL_size
    call mem_zero
    mov rax, [sv_cwd]
    mov [rbx + TOOLCALL.cwd + STR.ptr], rax
    mov rax, [sv_cwd + 8]
    mov [rbx + TOOLCALL.cwd + STR.len], rax
    mov r12, [sv_args]
    mov r13, [r12 + ARGS.permission_mode + STR.ptr]
    mov r14, [r12 + ARGS.permission_mode + STR.len]
    LSTR rax, rdx, "unrestricted"
    mov [r12 + ARGS.permission_mode + STR.ptr], rax
    mov [r12 + ARGS.permission_mode + STR.len], rdx
    mov rdi, r12
    mov rsi, rbx
    call agent_permits
    mov [r12 + ARGS.permission_mode + STR.ptr], r13
    mov [r12 + ARGS.permission_mode + STR.len], r14
    cmp rax, 2
    sete al
    movzx eax, al
    LEAVE

; allowed: may a direct call run?  in rbx = TOOLCALL*
; out eax = 1, or 0 after the refusal was sent
PRIV allowed
    ENTER 32
    mov rdi, [sv_args]
    mov rsi, rbx
    call agent_permits
    test rax, rax
    jz .yes
    js .denied
    cmp rax, 1
    je .ask
    ; no policy engine: the mode alone decides only when there is no permissions.json or hook
    call rules_exist
    test eax, eax
    jnz .refuse
    mov rdi, [rbx + TOOLCALL.name + STR.ptr]
    mov rsi, [rbx + TOOLCALL.name + STR.len]
    call reads_only
    test eax, eax
    jnz .yes
    STREQ [sv_mode], [sv_mode + 8], "ask"
    jz .refuse
    LSTR r12, r13, "Ask mode is on: Typo asks before edits and commands."
    call text_reset
    LSTR rdi, rsi, "Tool `"
    call text_add
    mov rdi, [rbx + TOOLCALL.name + STR.ptr]
    mov rsi, [rbx + TOOLCALL.name + STR.len]
    call text_add
    LSTR rdi, rsi, "` blocked in headless MCP mode: "
    call text_add
    mov rdi, r12
    mov rsi, r13
    call text_add
    jmp .said
.refuse:
    call text_reset
    LSTR rdi, rsi, "Tool `"
    call text_add
    mov rdi, [rbx + TOOLCALL.name + STR.ptr]
    mov rsi, [rbx + TOOLCALL.name + STR.len]
    call text_add
    LSTR rdi, rsi, "` blocked in headless MCP mode: the assembly build cannot enforce this permission mode, permissions.json or hooks yet."
    call text_add
    jmp .said
.ask:
    call text_reset
    LSTR rdi, rsi, "Tool `"
    call text_add
    mov rdi, [rbx + TOOLCALL.name + STR.ptr]
    mov rsi, [rbx + TOOLCALL.name + STR.len]
    call text_add
    LSTR rdi, rsi, "` blocked in headless MCP mode: it needs the user's approval."
    call text_add
.said:
    ; tool_err builds its own text in sv_text: copy this one first
    lea rdi, [sv_arena]
    mov rsi, [sv_text + BUF.ptr]
    mov rdx, [sv_text + BUF.len]
    call arena_dup
    mov rdi, rax
    mov rsi, rdx
    call tool_err
    xor eax, eax
    LEAVE
.denied:
    mov rdi, rax
    call tool_code
    xor eax, eax
    LEAVE
.yes:
    mov eax, 1
    LEAVE

; do_direct: a coding tool.  in rdi, rsi = name, rdx = arguments node
PRIV do_direct
    ENTER TOOLCALL_size + 32
    mov r12, rdi
    mov r13, rsi
    mov r14, rdx
    lea rbx, [L(0)]
    mov rdi, rbx
    mov esi, TOOLCALL_size
    call mem_zero
    lea rax, [sv_arena]
    mov [rbx + TOOLCALL.arena], rax
    LSTR rax, rdx, "mcp"
    mov [rbx + TOOLCALL.id + STR.ptr], rax
    mov [rbx + TOOLCALL.id + STR.len], rdx
    mov [rbx + TOOLCALL.name + STR.ptr], r12
    mov [rbx + TOOLCALL.name + STR.len], r13
    mov [rbx + TOOLCALL.args], r14
    mov rax, [sv_cwd]
    mov [rbx + TOOLCALL.cwd + STR.ptr], rax
    mov rax, [sv_cwd + 8]
    mov [rbx + TOOLCALL.cwd + STR.len], rax
    lea rax, [direct_done]
    mov [rbx + TOOLCALL.done], rax
    call allowed
    test eax, eax
    jz .out
    STREQ r12, r13, "bash"
    jz .start
    JGET r14, "background"
    mov rdi, rax
    call json_bool
    cmp eax, 1
    jne .start
    LSTR rdi, rsi, "`typo mcp serve` cannot run background commands: nothing here can read or stop them. Run the command without `background`."
    call tool_err
    jmp .out
.start:
    mov qword [sv_done], 0
    mov rdi, rbx
    call tool_start
    mov r15, rax
    xor r14d, r14d                  ; told to stop
.wait:
    cmp qword [sv_done], 0
    jne .ended
    cmp qword [sv_cancel], 0
    je .sleep
    test r14d, r14d
    jnz .sleep
    mov r14d, 1
    mov rdi, r15
    call tool_cancel
    jmp .wait
.sleep:
    mov rdi, -1
    call loop_once
    jmp .wait
.ended:
    ; the text blocks joined by newlines
    mov qword [sv_tmp + BUF.len], 0
    JGET [sv_result], "content"
    mov rdi, rax
    call json_first
    mov r12, rax
    xor r14d, r14d
.block:
    test r12, r12
    jz .joined
    mov r13, r12
    mov r12, [r12 + JN.next]
    JGET r13, "type"
    mov rdi, rax
    LSTR rsi, rdx, "text"
    call json_is
    test eax, eax
    jz .block
    test r14d, r14d
    jz .first
    lea rdi, [sv_tmp]
    mov esi, 10
    call buf_byte
.first:
    mov r14d, 1
    JSTR r13, "text"
    test rax, rax
    jz .block
    mov rsi, rax
    lea rdi, [sv_tmp]
    call buf_append
    jmp .block
.joined:
    lea rdi, [sv_arena]
    mov rsi, [sv_tmp + BUF.ptr]
    mov rdx, [sv_tmp + BUF.len]
    call arena_dup
    mov r12, rax
    mov r13, rdx
    JGET [sv_result], "details"
    mov rdi, r12
    mov rsi, r13
    mov rdx, rax
    mov rcx, [sv_error]
    call tool_result
.out:
    LEAVE

; ---- sessions ----

; ensure_session: the session store of this folder.  out rax = 0 / -E_MSG
PRIV ensure_session
    ENTER
    xor eax, eax
    cmp qword [sv_session], 0
    jne .out
    mov rdi, [sv_args]
    call sess_open
    test rax, rax
    js .out
    mov qword [sv_session], 1
    mov qword [sv_fresh], 1
    xor eax, eax
.out:
    LEAVE

; ensure_agent: the agent of this server.  out rax = 0 / -E_MSG
PRIV ensure_agent
    ENTER
    call ensure_session
    test rax, rax
    js .out
    xor eax, eax
    cmp qword [sv_agent], 0
    jne .out
    mov rdi, [sv_args]
    call agent_init
    test rax, rax
    js .out
    lea rdi, [on_event]
    xor esi, esi
    call agent_subscribe
    mov qword [sv_agent], 1
    xor eax, eax
.out:
    LEAVE

; live_find: the LIVE row of an id.  in rdi, rsi     out rax = LIVE* or 0
PRIV live_find
    ENTER
    mov r12, rdi
    mov r13, rsi
    xor ebx, ebx
.next:
    xor eax, eax
    cmp rbx, [sv_live + BUF.len]
    jae .out
    mov r14, [sv_live + BUF.ptr]
    add r14, rbx
    add rbx, LIVE_size
    mov rdi, [r14 + LIVE.id]
    mov rsi, [r14 + LIVE.id + 8]
    mov rdx, r12
    mov rcx, r13
    call str_eq
    test eax, eax
    jz .next
    mov rax, r14
.out:
    LEAVE

; live_add: remember the open session as a conversation of this server
PRIV live_add
    ENTER LIVE_size
    call sess_id
    mov r12, rax
    mov r13, rdx
    mov rdi, rax
    mov rsi, rdx
    call live_find
    test rax, rax
    jnz .out
    lea rdi, [arena_perm]
    mov rsi, r12
    mov rdx, r13
    call arena_dup
    mov [L(LIVE.id)], rax
    mov [L(LIVE.id + 8)], rdx
    mov qword [L(LIVE.path)], 0
    mov qword [L(LIVE.path + 8)], 0
    call sess_file
    test rax, rax
    jz .add
    mov rsi, rax
    lea rdi, [arena_perm]
    call arena_dup
    mov [L(LIVE.path)], rax
    mov [L(LIVE.path + 8)], rdx
.add:
    lea rdi, [sv_live]
    lea rsi, [L(0)]
    mov edx, LIVE_size
    call buf_append
.out:
    LEAVE

; is_current: is this id the open session's?  in rdi, rsi     out eax
PRIV is_current
    ENTER
    xor eax, eax
    cmp qword [sv_session], 0
    je .out
    mov r12, rdi
    mov r13, rsi
    call sess_id
    mov rdi, rax
    mov rsi, rdx
    mov rdx, r12
    mov rcx, r13
    call str_eq
.out:
    LEAVE

; saved: the saved session list, newest first.  in edx = 1 for all folders
; out rax = array node in sv_arena, or -E_MSG
PRIV saved
    lea rdi, [sv_arena]
    mov rsi, [sv_args]
    jmp sess_list

; saved_find: the path of a saved session by id or start of it, of this folder first.
; in  rdi, rsi = id     out rax, rdx = path; 0 none; negative error
PRIV saved_find
    ENTER 32
    mov r12, rdi
    mov r13, rsi
    cmp qword [sv_session], 0
    je .none
    xor r15d, r15d                  ; all folders
.folders:
    mov edx, r15d
    call saved
    test rax, rax
    js .out
    mov [L(0)], rax
    xor r14d, r14d                  ; 0: the whole id, 1: its start
.kind:
    mov rdi, [L(0)]
    call json_first
    mov rbx, rax
.next:
    test rbx, rbx
    jz .kinds
    JSTR rbx, "id"
    mov rdi, rax
    mov rsi, rdx
    mov rdx, r12
    mov rcx, r13
    test r14d, r14d
    jnz .prefix
    call str_eq
    jmp .tested
.prefix:
    call str_starts
.tested:
    test eax, eax
    jnz .found
    mov rbx, [rbx + JN.next]
    jmp .next
.kinds:
    inc r14d
    cmp r14d, 2
    jb .kind
    inc r15d
    cmp r15d, 2
    jb .folders
.none:
    xor eax, eax
    xor edx, edx
    jmp .out
.found:
    JSTR rbx, "path"
.out:
    LEAVE

; requested: `session_id` or `sessionId` of the arguments, trimmed.  in rdi = arguments
; out rax, rdx = id; rdx = 0 none; rax = -1 when it is not a string
PRIV requested
    ENTER
    mov rbx, rdi
    JGET rbx, "session_id"
    mov r12, rax
    mov rdi, rax
    test rax, rax
    jz .other
    call json_type
    cmp eax, JT_NULL
    jne .have
.other:
    JGET rbx, "sessionId"
    mov r12, rax
.have:
    xor eax, eax
    xor edx, edx
    test r12, r12
    jz .out
    mov rdi, r12
    call json_type
    cmp eax, JT_NULL
    je .none
    cmp eax, JT_STR
    jne .bad
    mov rdi, r12
    call json_str
    mov rdi, rax
    mov rsi, rdx
    call str_trim
    jmp .out
.none:
    xor eax, eax
    xor edx, edx
    jmp .out
.bad:
    mov rax, -1
    mov edx, 1
.out:
    LEAVE

; own_copy: a node of the request's own to put into a reply: a copy, or null.
; in  rax = node or 0     out rax
PRIV own_copy
    sub rsp, 8
    lea rdi, [sv_arena]
    mov rsi, rax
    test rax, rax
    jz .null
    call json_clone
    add rsp, 8
    ret
.null:
    call json_new_null
    add rsp, 8
    ret

; ---- typo_prompt ----

PRIV on_event                    ; rdi = context, rsi = event node
    ENTER 32
    mov rbx, rsi
    cmp qword [sv_token], 0
    je .out
    JSTR rbx, "type"
    mov r12, rax
    mov r13, rdx
    xor r14d, r14d
    STREQ r12, r13, "turn_end"
    jnz .turn
    STREQ r12, r13, "tool_execution_start"
    jz .end
    LSTR r14, r15, "Running tool "
    jmp .tool
.end:
    STREQ r12, r13, "tool_execution_end"
    jz .out
    LSTR r14, r15, "Completed tool "
.tool:
    JSTR rbx, "toolName"
    mov r12, rax
    mov r13, rdx
    test rax, rax
    jnz .named
    LSTR r12, r13, "tool"
.named:
    mov qword [sv_tmp + BUF.len], 0
    lea rdi, [sv_tmp]
    mov rsi, r14
    mov rdx, r15
    call buf_append
    lea rdi, [sv_tmp]
    mov rsi, r12
    mov rdx, r13
    call buf_append
    mov r12, [sv_tmp + BUF.ptr]
    mov r13, [sv_tmp + BUF.len]
    jmp .note
.turn:
    LSTR r12, r13, "Turn completed"
.note:
    inc qword [sv_step]
    mov qword [sv_out + BUF.len], 0
    lea rdi, [sv_out]
    LSTR rsi, rdx, '{"jsonrpc":"2.0","method":"notifications/progress","params":{"progressToken":'
    call buf_append
    lea rdi, [sv_out]
    mov rsi, [sv_token]
    call json_write
    lea rdi, [sv_out]
    LSTR rsi, rdx, ',"progress":'
    call buf_append
    lea rdi, [sv_out]
    mov rsi, [sv_step]
    call buf_u64
    lea rdi, [sv_out]
    LSTR rsi, rdx, ',"message":'
    call buf_append
    lea rdi, [sv_out]
    mov rsi, r12
    mov rdx, r13
    call json_write_str
    lea rdi, [sv_out]
    LSTR rsi, rdx, "}}"
    call buf_append
    call send
.out:
    LEAVE

; choose_model: switch to `provider/id` or a model id.  in rdi, rsi     out eax = 1, or 0
; after the refusal was sent
PRIV choose_model
    ENTER 48
    mov r12, rdi
    mov r13, rsi
    mov edx, '/'
    call str_find_byte
    mov r14, rax
    lea rdi, [sv_arena]
    mov esi, 1
    call cfg_models
    test rax, rax
    js .code
    mov rdi, rax
    call json_first
    mov rbx, rax
.next:
    test rbx, rbx
    jz .missing
    JSTR rbx, "id"
    mov rdi, rax
    mov rsi, rdx
    test r14, r14
    js .by_id
    lea rdx, [r12 + r14 + 1]
    mov rcx, r13
    sub rcx, r14
    dec rcx
    call str_eq
    test eax, eax
    jz .step
    JSTR rbx, "provider"
    mov rdi, rax
    mov rsi, rdx
    mov rdx, r12
    mov rcx, r14
    call str_eq
    test eax, eax
    jz .step
    jmp .found
.by_id:
    mov rdx, r12
    mov rcx, r13
    call str_eq
    test eax, eax
    jnz .found
.step:
    mov rbx, [rbx + JN.next]
    jmp .next
.found:
    mov rdi, rbx
    call agent_set_model
    test rax, rax
    js .code
    mov eax, 1
    LEAVE
.missing:
    call text_reset
    LSTR rdi, rsi, "Model `"
    call text_add
    mov rdi, r12
    mov rsi, r13
    call text_add
    LSTR rdi, rsi, "` not found in available catalog"
    call text_add
    lea rdi, [sv_arena]
    mov rsi, [sv_text + BUF.ptr]
    mov rdx, [sv_text + BUF.len]
    call arena_dup
    mov rdi, rax
    mov rsi, rdx
    call tool_err
    xor eax, eax
    LEAVE
.code:
    mov rdi, rax
    call tool_code
    xor eax, eax
    LEAVE

; refuse_with: tool_err of "head" + text + "tail".  in rdi, rsi = head, rdx, rcx = text,
; r8, r9 = tail
PRIV refuse_with
    ENTER 32
    mov r12, rdx
    mov r13, rcx
    mov r14, r8
    mov r15, r9
    mov [L(0)], rdi
    mov [L(8)], rsi
    call text_reset
    mov rdi, [L(0)]
    mov rsi, [L(8)]
    call text_add
    mov rdi, r12
    mov rsi, r13
    call text_add
    mov rdi, r14
    mov rsi, r15
    call text_add
    lea rdi, [sv_arena]
    mov rsi, [sv_text + BUF.ptr]
    mov rdx, [sv_text + BUF.len]
    call arena_dup
    mov rdi, rax
    mov rsi, rdx
    call tool_err
    LEAVE

; open_conversation: make the asked conversation the open session.  in rdi, rsi = id or
; rsi = 0 for a new one     out eax = 1, or 0 after the refusal was sent
PRIV open_conversation
    ENTER 32
    mov r12, rdi
    mov r13, rsi
    call ensure_session
    test rax, rax
    js .code
    test r13, r13
    jnz .continue
    cmp qword [sv_fresh], 0
    jne .use
    call ensure_agent
    test rax, rax
    js .code
    xor edi, edi
    xor esi, esi
    call sess_new
    test rax, rax
    js .code
    call agent_session_changed
    jmp .use
.continue:
    mov rdi, r12
    mov rsi, r13
    call is_current
    test eax, eax
    jz .elsewhere
    mov rdi, r12
    mov rsi, r13
    call live_find
    test rax, rax
    jz .saved
    jmp .use
.elsewhere:
    mov rdi, r12
    mov rsi, r13
    call live_find
    test rax, rax
    jz .saved
    mov r14, [rax + LIVE.path]
    mov r15, [rax + LIVE.path + 8]
    mov rax, [sv_args]
    cmp byte [rax + ARGS.no_session], 0
    jne .gone
    test r15, r15
    jz .gone
    jmp .switch
.saved:
    mov rax, [sv_args]
    cmp byte [rax + ARGS.no_session], 0
    jne .gone
    mov rdi, r12
    mov rsi, r13
    call saved_find
    test rax, rax
    js .code
    jz .gone
    mov r14, rax
    mov r15, rdx
.switch:
    call ensure_agent
    test rax, rax
    js .code
    mov rdi, r14
    mov rsi, r15
    call sess_switch
    test rax, rax
    js .code
    call agent_session_changed
.use:
    call ensure_agent
    test rax, rax
    js .code
    mov qword [sv_fresh], 0
    call live_add
    mov eax, 1
    LEAVE
.gone:
    LSTR rdi, rsi, "Failed to initialize Typo session: No saved session has the id `"
    mov rdx, r12
    mov rcx, r13
    LSTR r8, r9, "`. Omit `session_id` to start a new conversation."
    call refuse_with
    xor eax, eax
    LEAVE
.code:
    mov rdi, rax
    call tool_code
    xor eax, eax
    LEAVE

; valid_id: letters, digits, '.', '_', '-', starting and ending with a letter or digit.
; in  rdi, rsi     out eax
PRIV valid_id
    xor eax, eax
    test rsi, rsi
    jz .out
    xor ecx, ecx
.next:
    movzx edx, byte [rdi + rcx]
    mov r8d, edx
    or r8d, 0x20
    sub r8d, 'a'
    cmp r8d, 26
    jb .ok
    mov r8d, edx
    sub r8d, '0'
    cmp r8d, 10
    jb .ok
    test rcx, rcx
    jz .no
    lea r9, [rcx + 1]
    cmp r9, rsi
    je .no
    cmp dl, '.'
    je .ok
    cmp dl, '_'
    je .ok
    cmp dl, '-'
    jne .no
.ok:
    inc rcx
    cmp rcx, rsi
    jb .next
    mov eax, 1
.out:
    ret
.no:
    xor eax, eax
    ret

; do_prompt: typo_prompt.  in rdi = arguments, rsi = progress token or 0
PRIV do_prompt
    ENTER 96
    mov rbx, rdi
    mov [L(64)], rsi
    JSTR rbx, "prompt"
    mov rdi, rax
    mov rsi, rdx
    test rax, rax
    jz .no_prompt
    call str_trim
    test rdx, rdx
    jz .no_prompt
    mov [L(0)], rax
    mov [L(8)], rdx
    mov rdi, rbx
    call requested
    cmp rax, -1
    je .not_text
    mov [L(16)], rax
    mov [L(24)], rdx
    JGET rbx, "read_only"
    mov rdi, rax
    call json_bool
    cmp eax, 1
    je .read_only
    JGET rbx, "goal_max_continuations"
    mov rdi, rax
    call json_i64
    test edx, edx
    jz .no_goal
    test rax, rax
    jg .goal
.no_goal:
    ; `set_thinking` clamps to the model, which would hide a misspelt level
    JSTR rbx, "thinking"
    mov rdi, rax
    mov rsi, rdx
    xor r14d, r14d
    xor r15d, r15d
    test rax, rax
    jz .session
    call str_trim
    mov r14, rax
    mov r15, rdx
.session:
    cmp qword [L(24)], 0
    je .open
    mov rdi, [L(16)]
    mov rsi, [L(24)]
    call valid_id
    test eax, eax
    jz .bad_id
.open:
    mov rdi, [L(16)]
    mov rsi, [L(24)]
    call open_conversation
    test eax, eax
    jz .out
    JSTR rbx, "model"
    mov rdi, rax
    mov rsi, rdx
    test rax, rax
    jz .level
    call str_trim
    test rdx, rdx
    jz .level
    mov rdi, rax
    mov rsi, rdx
    call choose_model
    test eax, eax
    jz .out
.level:
    test r15, r15
    jz .run
    mov rdi, r14
    mov rsi, r15
    lea rdx, [thinking_rows]
    lea rcx, [thinking_end]
    call in_rows
    test eax, eax
    jz .bad_level
    mov rdi, r14
    mov rsi, r15
    call agent_set_thinking
    test rax, rax
    js .code
.run:
    mov qword [sv_step], 0
    mov rax, [L(64)]
    mov [sv_token], rax
    mov rdi, [L(0)]
    mov rsi, [L(8)]
    xor edx, edx
    call agent_prompt
    test rax, rax
    js .failed
    xor r14d, r14d                  ; told to stop
.wait:
    call agent_busy
    test eax, eax
    jz .ran
    cmp qword [sv_cancel], 0
    je .sleep
    test r14d, r14d
    jnz .sleep
    mov r14d, 1
    call agent_abort
    jmp .wait
.sleep:
    mov rdi, -1
    call loop_once
    jmp .wait
.ran:
    mov qword [sv_token], 0
    call live_add
    lea rdi, [sv_arena]
    call sess_context
    mov rdi, rax
    call json_first
    mov rbx, rax
    xor r12d, r12d                  ; the last assistant message
.message:
    test rbx, rbx
    jz .last
    JGET rbx, "role"
    mov rdi, rax
    LSTR rsi, rdx, "assistant"
    call json_is
    test eax, eax
    cmovnz r12, rbx
    mov rbx, [rbx + JN.next]
    jmp .message
.last:
    test r12, r12
    jz .silent
    JSTR r12, "stopReason"
    mov r13, rax
    mov r14, rdx
    test rax, rax
    jnz .stop
    LSTR r13, r14, "stop"
.stop:
    STREQ r13, r14, "error"
    jnz .stopped
    STREQ r13, r14, "aborted"
    jnz .stopped
    ; the reply is the text blocks
    mov qword [sv_tmp + BUF.len], 0
    JGET r12, "content"
    mov rdi, rax
    call json_first
    mov rbx, rax
.block:
    test rbx, rbx
    jz .texts
    JGET rbx, "type"
    mov rdi, rax
    LSTR rsi, rdx, "text"
    call json_is
    test eax, eax
    jz .skip
    JSTR rbx, "text"
    test rax, rax
    jz .skip
    mov rsi, rax
    lea rdi, [sv_tmp]
    call buf_append
.skip:
    mov rbx, [rbx + JN.next]
    jmp .block
.texts:
    lea rdi, [sv_arena]
    mov rsi, [sv_tmp + BUF.ptr]
    mov rdx, [sv_tmp + BUF.len]
    call arena_dup
    mov [L(32)], rax
    mov [L(40)], rdx
    call new_obj
    mov r15, rax
    call sess_id
    mov r8, rax
    mov r9, rdx
    lea rdi, [sv_arena]
    mov rsi, r15
    LSTR rdx, rcx, "sessionId"
    call json_set_str
    lea rdi, [sv_arena]
    mov rsi, r15
    LSTR rdx, rcx, "text"
    mov r8, [L(32)]
    mov r9, [L(40)]
    call json_set_str
    lea rdi, [sv_arena]
    mov rsi, r15
    LSTR rdx, rcx, "stopReason"
    mov r8, r13
    mov r9, r14
    call json_set_str
%macro COPY 1
    JGET r12, %1
    call own_copy
    mov r8, rax
    lea rdi, [sv_arena]
    mov rsi, r15
    LSTR rdx, rcx, %1
    call json_set
%endmacro
    COPY "durationMs"
    COPY "finishedAt"
    COPY "usage"
    mov rdi, [L(32)]
    mov rsi, [L(40)]
    mov rdx, r15
    xor ecx, ecx
    call tool_result
    jmp .out
.stopped:
    JSTR r12, "errorMessage"
    mov rdi, rax
    mov rsi, rdx
    test rdx, rdx
    jnz .err
.silent:
    LSTR rdi, rsi, "Assistant request failed"
.err:
    call tool_err
    jmp .out
.failed:
    mov qword [sv_token], 0
.code:
    mov rdi, rax
    call tool_code
    jmp .out
.no_prompt:
    LSTR rdi, rsi, "typo_prompt requires a non-empty `prompt` string"
    jmp .err
.not_text:
    LSTR rdi, rsi, "`session_id` must be a string"
    jmp .err
.read_only:
    LSTR rdi, rsi, "`read_only` cannot be enforced by the assembly build yet, so the turn was not started."
    jmp .err
.goal:
    LSTR rdi, rsi, "`goal_max_continuations` is not supported by the assembly build yet, so the turn was not started."
    jmp .err
.bad_id:
    LSTR rdi, rsi, "Session id must be non-empty, contain only alphanumeric characters, '-', '_', and '.', and start and end with an alphanumeric character"
    jmp .err
.bad_level:
    LSTR rdi, rsi, "Unknown thinking level `"
    mov rdx, r14
    mov rcx, r15
    LSTR r8, r9, "`"
    call refuse_with
.out:
    LEAVE

; ---- typo_sessions, typo_models and the resources ----

; put_str: set a member of an object in sv_arena to a text.  in rdi = object, rsi, rdx =
; key, rcx, r8 = text
PRIV put_str
    mov r9, r8
    mov r8, rcx
    mov rcx, rdx
    mov rdx, rsi
    mov rsi, rdi
    lea rdi, [sv_arena]
    jmp json_set_str

; copy_str: the member of one object in another.  in rdi = to, rsi = from, rdx, rcx = key
PRIV copy_str
    ENTER
    mov r12, rdi
    mov r13, rsi
    mov r14, rdx
    mov r15, rcx
    mov rdi, rsi
    mov rsi, rdx
    mov rdx, rcx
    call json_get_str
    test rax, rax
    jz .out
    mov rdi, r12
    mov rcx, rax
    mov r8, rdx
    mov rsi, r14
    mov rdx, r15
    call put_str
.out:
    LEAVE

; sessions_index: {sessions: [...]}.  in edi = 1 for all folders     out rax = node
PRIV sessions_index
    ENTER 48
    mov [L(0)], rdi
    call new_arr
    mov r14, rax
    call ensure_session
    test rax, rax
    js .wrap
    mov rdx, [L(0)]
    call saved
    test rax, rax
    jns .have
    call new_arr
.have:
    mov [L(8)], rax                 ; saved
    xor ebx, ebx
.live:
    cmp rbx, [sv_live + BUF.len]
    jae .stored
    mov r12, [sv_live + BUF.ptr]
    add r12, rbx
    add rbx, LIVE_size
    call new_obj
    mov r13, rax
    mov rdi, rax
    LSTR rsi, rdx, "id"
    mov rcx, [r12 + LIVE.id]
    mov r8, [r12 + LIVE.id + 8]
    call put_str
    mov rdi, r13
    LSTR rsi, rdx, "cwd"
    mov rcx, [sv_cwd]
    mov r8, [sv_cwd + 8]
    call put_str
    mov rdi, [r12 + LIVE.id]
    mov rsi, [r12 + LIVE.id + 8]
    call is_current
    test eax, eax
    jz .stored_name
    call sess_name
    mov rcx, rax
    mov r8, rdx
    jmp .named
.stored_name:
    mov rdi, [L(8)]
    mov rsi, [r12 + LIVE.id]
    mov rdx, [r12 + LIVE.id + 8]
    call entry_of
    xor ecx, ecx
    xor r8d, r8d
    test rax, rax
    jz .named
    JSTR rax, "name"
    mov rcx, rax
    mov r8, rdx
.named:
    mov rdi, r13
    LSTR rsi, rdx, "name"
    call put_str
    lea rdi, [sv_arena]
    mov rsi, r13
    LSTR rdx, rcx, "active"
    mov r8d, 1
    call json_set_bool
    mov rdi, r14
    mov rsi, r13
    call json_push
    jmp .live
.stored:
    mov rdi, [L(8)]
    call json_first
    mov rbx, rax
.next:
    test rbx, rbx
    jz .wrap
    mov r12, rbx
    mov rbx, [rbx + JN.next]
    JSTR r12, "id"
    mov rdi, rax
    mov rsi, rdx
    call live_find
    test rax, rax
    jnz .next
    call new_obj
    mov r13, rax
%macro KEEP 1
    mov rdi, r13
    mov rsi, r12
    LSTR rdx, rcx, %1
    call copy_str
%endmacro
    KEEP "id"
    KEEP "cwd"
    KEEP "name"
    KEEP "firstMessage"
    KEEP "path"
    lea rdi, [sv_arena]
    mov rsi, r13
    LSTR rdx, rcx, "active"
    xor r8d, r8d
    call json_set_bool
    mov rdi, r14
    mov rsi, r13
    call json_push
    jmp .next
.wrap:
    call new_obj
    mov r12, rax
    lea rdi, [sv_arena]
    mov rsi, rax
    LSTR rdx, rcx, "sessions"
    mov r8, r14
    call json_set
    mov rax, r12
    LEAVE

; entry_of: the list entry with an id.  in rdi = array, rsi, rdx = id     out rax or 0
PRIV entry_of
    ENTER
    mov r12, rsi
    mov r13, rdx
    call json_first
    mov rbx, rax
.next:
    test rbx, rbx
    jz .out
    JSTR rbx, "id"
    mov rdi, rax
    mov rsi, rdx
    mov rdx, r12
    mov rcx, r13
    call str_eq
    test eax, eax
    jnz .out
    mov rbx, [rbx + JN.next]
    jmp .next
.out:
    mov rax, rbx
    LEAVE

; transcript: {sessionId, messages} of a session by id or path, read without changing it.
; in  rdi, rsi = id     out rax, rdx = JSON text in sv_arena; rax = negative error
PRIV transcript
    ENTER 96
    mov r12, rdi
    mov r13, rsi
    call ensure_session
    test rax, rax
    js .out
    mov rdi, r12
    mov rsi, r13
    call is_current
    test eax, eax
    jz .stored
    lea rdi, [sv_arena]
    call sess_context
    mov rdi, rax
    mov rsi, r12
    mov rdx, r13
    call transcript_text
    jmp .out
.stored:
    mov rdi, r12
    mov rsi, r13
    call file_kind
    mov r14, r12
    mov r15, r13
    cmp eax, S_IFREG
    je .load
    mov rdi, r12
    mov rsi, r13
    call saved_find
    test rax, rax
    js .out
    jz .missing
    mov r14, rax
    mov r15, rdx
.load:
    mov rdi, r14
    mov rsi, r15
    mov edx, 1                      ; only read: no repair, no upgrade
    call sstore_load
    test rax, rax
    js .out
    mov rbx, rax
    mov rax, [g_sess]
    mov [L(0)], rax
    mov [g_sess], rbx
    call sess_id
    mov rsi, rax
    lea rdi, [sv_arena]
    call arena_dup
    mov r14, rax
    mov r15, rdx
    lea rdi, [sv_arena]
    call sess_context
    mov rdi, rax
    mov rsi, r14
    mov rdx, r15
    call transcript_text            ; copies everything while the session is there
    mov r12, rax
    mov r13, rdx
    mov rax, [L(0)]
    mov [g_sess], rax
    mov rdi, rbx
    call sstore_free
    mov rax, r12
    mov rdx, r13
    jmp .out
.missing:
    call text_reset
    LSTR rdi, rsi, "Session `"
    call text_add
    mov rdi, r12
    mov rsi, r13
    call text_add
    LSTR rdi, rsi, "` not found"
    call text_add
    lea rdi, [sv_text]
    call buf_z
    ERRF "%s", qword [sv_text + BUF.ptr], qword [sv_text + BUF.len]
.out:
    LEAVE

; transcript_text: {sessionId, messages} written out.  in rdi = messages, rsi, rdx = id
; out rax, rdx = text in sv_arena
PRIV transcript_text
    ENTER
    mov r12, rdi
    mov r13, rsi
    mov r14, rdx
    call new_obj
    mov rbx, rax
    mov rdi, rax
    LSTR rsi, rdx, "sessionId"
    mov rcx, r13
    mov r8, r14
    call put_str
    lea rdi, [sv_arena]
    mov rsi, rbx
    LSTR rdx, rcx, "messages"
    mov r8, r12
    call json_set
    mov qword [sv_tmp + BUF.len], 0
    lea rdi, [sv_tmp]
    mov rsi, rbx
    call json_write
    lea rdi, [sv_arena]
    mov rsi, [sv_tmp + BUF.ptr]
    mov rdx, [sv_tmp + BUF.len]
    call arena_dup
    LEAVE

; models: {chat: [...], classifiers: []}.  in rdi, rsi = kind     out rax = node
PRIV models
    ENTER 16
    mov r12, rdi
    mov r13, rsi
    call new_arr
    mov r14, rax
    STREQ r12, r13, "all"
    jnz .chat
    STREQ r12, r13, "chat"
    jz .wrap
.chat:
    ; settings and models.json are read with the session
    call ensure_session
    test rax, rax
    js .wrap
    lea rdi, [sv_arena]
    mov esi, 1
    call cfg_models
    test rax, rax
    js .wrap
    mov rdi, rax
    call json_first
    mov rbx, rax
.next:
    test rbx, rbx
    jz .wrap
    mov r12, rbx
    mov rbx, [rbx + JN.next]
    call new_obj
    mov r13, rax
%macro MEMBER 1
    JGET r12, %1
    call own_copy
    mov r8, rax
    lea rdi, [sv_arena]
    mov rsi, r13
    LSTR rdx, rcx, %1
    call json_set
%endmacro
    MEMBER "provider"
    MEMBER "id"
    MEMBER "name"
    MEMBER "contextWindow"
    MEMBER "reasoning"
    mov rdi, r14
    mov rsi, r13
    call json_push
    jmp .next
.wrap:
    call new_obj
    mov rbx, rax
    lea rdi, [sv_arena]
    mov rsi, rax
    LSTR rdx, rcx, "chat"
    mov r8, r14
    call json_set
    call new_arr
    mov r8, rax
    lea rdi, [sv_arena]
    mov rsi, rbx
    LSTR rdx, rcx, "classifiers"
    call json_set
    mov rax, rbx
    LEAVE

; mode_label: the screen name of the mode in force.  out rax, rdx
PRIV mode_label
    ENTER
    STREQ [sv_mode], [sv_mode + 8], "ask"
    jnz .ask
    STREQ [sv_mode], [sv_mode + 8], "auto"
    jnz .auto
    STREQ [sv_mode], [sv_mode + 8], "read-only"
    jnz .read_only
    LSTR rax, rdx, "Run freely (unrestricted)"
    LEAVE
.ask:
    LSTR rax, rdx, "Ask me first (ask)"
    LEAVE
.auto:
    LSTR rax, rdx, "Ask when risky (auto)"
    LEAVE
.read_only:
    LSTR rax, rdx, "Look only (read-only)"
    LEAVE

; contents: reply {"contents":[{uri, mimeType, text}]}.  in rdi, rsi = uri, rdx, rcx =
; mime type, r8, r9 = text
PRIV contents
    ENTER 64
    mov [L(0)], rdi
    mov [L(8)], rsi
    mov [L(16)], rdx
    mov [L(24)], rcx
    mov [L(32)], r8
    mov [L(40)], r9
    call text_reset
    LSTR rdi, rsi, '{"contents":[{"uri":'
    call text_add
    lea rdi, [sv_text]
    mov rsi, [L(0)]
    mov rdx, [L(8)]
    call json_write_str
    LSTR rdi, rsi, ',"mimeType":'
    call text_add
    lea rdi, [sv_text]
    mov rsi, [L(16)]
    mov rdx, [L(24)]
    call json_write_str
    LSTR rdi, rsi, ',"text":'
    call text_add
    lea rdi, [sv_text]
    mov rsi, [L(32)]
    mov rdx, [L(40)]
    call json_write_str
    LSTR rdi, rsi, "}]}"
    call text_add
    mov rdi, [sv_text + BUF.ptr]
    mov rsi, [sv_text + BUF.len]
    call reply_text
    LEAVE

; written: a node as text in sv_arena.  in rdi = node     out rax, rdx
PRIV written
    ENTER
    mov rbx, rdi
    mov qword [sv_tmp + BUF.len], 0
    lea rdi, [sv_tmp]
    mov rsi, rbx
    call json_write
    lea rdi, [sv_arena]
    mov rsi, [sv_tmp + BUF.ptr]
    mov rdx, [sv_tmp + BUF.len]
    call arena_dup
    LEAVE

PRIV do_read_resource            ; rdi = params or 0
    ENTER 16
    JSTR rdi, "uri"
    mov r12, rax
    mov r13, rdx
    test rax, rax
    jnz .have
    LSTR r12, r13, ""
.have:
    STREQ r12, r13, "typo://sessions"
    jz .models
    xor edi, edi
    call sessions_index
    mov rdi, rax
    call written
    jmp .json
.models:
    STREQ r12, r13, "typo://models"
    jz .permissions
    LSTR rdi, rsi, "all"
    call models
    mov rdi, rax
    call written
.json:
    mov r8, rax
    mov r9, rdx
    mov rdi, r12
    mov rsi, r13
    LSTR rdx, rcx, "application/json"
    call contents
    LEAVE
.permissions:
    STREQ r12, r13, "typo://permissions"
    jz .session
    call mode_label
    mov r14, rax
    mov r15, rdx
    mov qword [sv_tmp + BUF.len], 0
%macro PUT 2
    mov rsi, %1
    mov rdx, %2
    lea rdi, [sv_tmp]
    call buf_append
%endmacro
    LSTR rsi, rdx, "Permission mode: "
    PUT rsi, rdx
    PUT r14, r15
    call rules_exist
    test eax, eax
    jnz .unenforced
    LSTR rsi, rdx, {10, "Classifier model: auto (first available classifier) (threshold 85%)", 10, "Rules: 0 deny, 0 allow, 0 ask", 10, "Allowed until you exit: nothing."}
    PUT rsi, rdx
    jmp .summary
.unenforced:
    LSTR rsi, rdx, {10, "permissions.json or hooks are configured. The assembly build cannot enforce them yet, so direct tools are refused."}
    PUT rsi, rdx
.summary:
    lea rdi, [sv_arena]
    mov rsi, [sv_tmp + BUF.ptr]
    mov rdx, [sv_tmp + BUF.len]
    call arena_dup
    mov r8, rax
    mov r9, rdx
    mov rdi, r12
    mov rsi, r13
    LSTR rdx, rcx, "text/plain"
    call contents
    LEAVE
.session:
    mov rdi, r12
    mov rsi, r13
    LSTR rdx, rcx, "typo://session/"
    call str_starts
    test eax, eax
    jz .unknown
    lea rdi, [r12 + 15]
    lea rsi, [r13 - 15]
    call transcript
    test rax, rax
    js .failed
    jmp .json
.failed:
    mov rdi, rax
    call err_text
    mov rsi, rax
    mov edi, -32602
    call reply_error
    LEAVE
.unknown:
    call text_reset
    LSTR rdi, rsi, "Unknown Typo MCP resource URI: `"
    call text_add
    mov rdi, r12
    mov rsi, r13
    call text_add
    LSTR rdi, rsi, "`"
    call text_add
    mov edi, -32602
    mov rsi, [sv_text + BUF.ptr]
    mov rdx, [sv_text + BUF.len]
    call reply_error
    LEAVE

PRIV do_list_resources
    ENTER
    lea rdi, [resources_json]
    mov esi, resources_json_len
    call parse
    mov r14, rax
    xor ebx, ebx
.live:
    cmp rbx, [sv_live + BUF.len]
    jae .done
    mov r12, [sv_live + BUF.ptr]
    add r12, rbx
    add rbx, LIVE_size
    call new_obj
    mov r13, rax
%macro JOINED 2
    mov qword [sv_tmp + BUF.len], 0
    LSTR rsi, rdx, %2
    PUT rsi, rdx
    PUT qword [r12 + LIVE.id], qword [r12 + LIVE.id + 8]
    lea rdi, [sv_arena]
    mov rsi, [sv_tmp + BUF.ptr]
    mov rdx, [sv_tmp + BUF.len]
    call arena_dup
    mov rcx, rax
    mov r8, rdx
    mov rdi, r13
    LSTR rsi, rdx, %1
    call put_str
%endmacro
    JOINED "uri", "typo://session/"
    JOINED "name", "Session "
    mov rdi, r13
    LSTR rsi, rdx, "description"
    LSTR rcx, r8, "Projected conversation transcript for this live Typo session"
    call put_str
    mov rdi, r13
    LSTR rsi, rdx, "mimeType"
    LSTR rcx, r8, "application/json"
    call put_str
    mov rdi, r14
    mov rsi, r13
    call json_push
    jmp .live
.done:
    mov rdi, r14
    LSTR rsi, rdx, "resources"
    call reply_wrapped
    LEAVE

PRIV do_get_prompt               ; rdi = params or 0
    ENTER
    mov rbx, rdi
    JSTR rbx, "name"
    mov r12, rax
    mov r13, rdx
    test rax, rax
    jnz .named
    LSTR r12, r13, ""
.named:
    STREQ r12, r13, "typo_goal"
    jz .unknown
    JGET rbx, "arguments"
    mov rdi, rax
    LSTR rsi, rdx, "objective"
    call json_get_str
    test rax, rax
    jz .no_objective
    mov rdi, rax
    mov rsi, rdx
    call str_trim
    test rdx, rdx
    jz .no_objective
    mov r12, rax
    mov r13, rdx
    mov qword [sv_tmp + BUF.len], 0
    lea rsi, [goal_head]
    PUT rsi, goal_head_len
    PUT r12, r13
    lea rsi, [goal_tail]
    PUT rsi, goal_tail_len
    call text_reset
    LSTR rdi, rsi, '{"description":"Verified goal-completion workflow","messages":[{"role":"user","content":{"type":"text","text":'
    call text_add
    lea rdi, [sv_text]
    mov rsi, [sv_tmp + BUF.ptr]
    mov rdx, [sv_tmp + BUF.len]
    call json_write_str
    LSTR rdi, rsi, "}}]}"
    call text_add
    mov rdi, [sv_text + BUF.ptr]
    mov rsi, [sv_text + BUF.len]
    call reply_text
    LEAVE
.no_objective:
    mov edi, -32602
    LSTR rsi, rdx, "Prompt `typo_goal` requires an `objective` argument"
    call reply_error
    LEAVE
.unknown:
    call text_reset
    LSTR rdi, rsi, "Unknown MCP prompt `"
    call text_add
    mov rdi, r12
    mov rsi, r13
    call text_add
    LSTR rdi, rsi, "`"
    call text_add
    mov edi, -32602
    mov rsi, [sv_text + BUF.ptr]
    mov rdx, [sv_text + BUF.len]
    call reply_error
    LEAVE

; do_complete: session ids that start with what was typed.  in rdi = params or 0
PRIV do_complete
    ENTER 32
    mov rbx, rdi
    JGET rbx, "argument"
    mov rdi, rax
    LSTR rsi, rdx, "value"
    call json_get_str
    mov r12, rax
    mov r13, rdx
    test rax, rax
    jnz .have
    LSTR r12, r13, ""
.have:
    call new_arr
    mov r14, rax
    JGET rbx, "ref"
    mov rdi, rax
    LSTR rsi, rdx, "type"
    call json_get_str
    test rax, rax
    jz .wrap
    mov rdi, rax
    mov rsi, rdx
    LSTR rdx, rcx, "ref/resource"
    call str_eq
    test eax, eax
    jz .wrap
%macro OFFER 0
    mov rdi, [L(0)]
    mov rsi, [L(8)]
    mov rdx, r12
    mov rcx, r13
    call str_starts
    test eax, eax
    jz %%skip
    lea rdi, [sv_arena]
    mov rsi, [L(0)]
    mov rdx, [L(8)]
    call json_new_str_copy
    mov rsi, rax
    mov rdi, r14
    call json_push
%%skip:
%endmacro
    xor ebx, ebx
.live:
    cmp rbx, [sv_live + BUF.len]
    jae .stored
    mov rax, [sv_live + BUF.ptr]
    mov rcx, [rax + rbx + LIVE.id]
    mov [L(0)], rcx
    mov rcx, [rax + rbx + LIVE.id + 8]
    mov [L(8)], rcx
    add rbx, LIVE_size
    OFFER
    jmp .live
.stored:
    call ensure_session
    test rax, rax
    js .wrap
    xor edx, edx
    call saved
    test rax, rax
    js .wrap
    mov rdi, rax
    call json_first
    mov rbx, rax
.next:
    test rbx, rbx
    jz .wrap
    mov r15, rbx
    mov rbx, [rbx + JN.next]
    JSTR r15, "id"
    mov [L(0)], rax
    mov [L(8)], rdx
    mov rdi, rax
    mov rsi, rdx
    call live_find
    test rax, rax
    jnz .next
    OFFER
    jmp .next
.wrap:
    call new_obj
    mov rbx, rax
    lea rdi, [sv_arena]
    mov rsi, rax
    LSTR rdx, rcx, "values"
    mov r8, r14
    call json_set
    mov rdi, r14
    call json_len
    mov r8, rax
    lea rdi, [sv_arena]
    mov rsi, rbx
    LSTR rdx, rcx, "total"
    call json_set_i64
    lea rdi, [sv_arena]
    mov rsi, rbx
    LSTR rdx, rcx, "hasMore"
    xor r8d, r8d
    call json_set_bool
    mov rdi, rbx
    LSTR rsi, rdx, "completion"
    call reply_wrapped
    LEAVE

; ---- tools/call ----

PRIV do_sessions                 ; rdi = arguments
    ENTER
    mov rbx, rdi
    JSTR rbx, "action"
    test rax, rax
    jz .list
    mov rsi, rdx
    mov rdi, rax
    LSTR rdx, rcx, "read"
    call str_eq
    test eax, eax
    jz .list
    mov rdi, rbx
    call requested
    cmp rax, -1
    je .required
    test rdx, rdx
    jz .required
    mov rdi, rax
    mov rsi, rdx
    call transcript
    test rax, rax
    js .failed
    mov r12, rax
    mov r13, rdx
    mov rdi, rax
    mov rsi, rdx
    call parse
    mov rdx, rax
    mov rdi, r12
    mov rsi, r13
    xor ecx, ecx
    call tool_result
    LEAVE
.failed:
    mov rdi, rax
    call tool_code
    LEAVE
.required:
    LSTR rdi, rsi, 'typo_sessions(action="read") requires `session_id`'
    call tool_err
    LEAVE
.list:
    xor r12d, r12d
    JGET rbx, "all_workspaces"
    mov rdi, rax
    call json_bool
    cmp eax, 1
    sete r12b
    mov edi, r12d
    call sessions_index
    mov rdi, rax
    call tool_data
    LEAVE

PRIV do_call                     ; rdi = params or 0
    ENTER 32
    mov rbx, rdi
    JSTR rbx, "name"
    mov r12, rax
    mov r13, rdx
    test rax, rax
    jnz .named
    LSTR r12, r13, ""
.named:
    JGET rbx, "arguments"
    mov r14, rax
    mov rdi, rax
    test rax, rax
    jz .empty
    call json_type
    cmp eax, JT_OBJ
    je .args
.empty:
    call new_obj
    mov r14, rax
.args:
    mov rdi, r12
    mov rsi, r13
    call exposed
    test eax, eax
    jnz .run
    LSTR rdi, rsi, "Tool `"
    mov rdx, r12
    mov rcx, r13
    ; the tail names the mode
    mov qword [sv_tmp + BUF.len], 0
    push rdi
    push rsi
    push rdx
    push rcx
    LSTR rsi, rdx, "` is not enabled on this Typo MCP server (permission mode: "
    PUT rsi, rdx
    PUT qword [sv_mode], qword [sv_mode + 8]
    LSTR rsi, rdx, ")."
    PUT rsi, rdx
    pop rcx
    pop rdx
    pop rsi
    pop rdi
    mov r8, [sv_tmp + BUF.ptr]
    mov r9, [sv_tmp + BUF.len]
    call refuse_with
    LEAVE
.run:
    STREQ r12, r13, "typo_prompt"
    jz .sessions
    xor esi, esi
    JGET rbx, "_meta"
    mov rdi, rax
    LSTR rsi, rdx, "progressToken"
    call json_get
    mov rsi, rax
    test rax, rax
    jz .prompt
    mov r15, rax
    mov rdi, rax
    call json_type
    mov rsi, r15
    cmp eax, JT_NULL
    jne .prompt
    xor esi, esi
.prompt:
    mov rdi, r14
    call do_prompt
    LEAVE
.sessions:
    STREQ r12, r13, "typo_sessions"
    jz .models
    mov rdi, r14
    call do_sessions
    LEAVE
.models:
    STREQ r12, r13, "typo_models"
    jz .coding
    JSTR r14, "kind"
    mov rdi, rax
    mov rsi, rdx
    test rax, rax
    jnz .kind
    LSTR rdi, rsi, "all"
.kind:
    call models
    mov rdi, rax
    call tool_data
    LEAVE
.coding:
    mov rdi, r12
    mov rsi, r13
    lea rdx, [coding_rows]
    lea rcx, [rows_end]
    call in_rows
    test eax, eax
    jz .missing
    mov rdi, r12
    mov rsi, r13
    mov rdx, r14
    call do_direct
    LEAVE
.missing:
    mov rdi, r12
    mov rsi, r13
    lea rdx, [tool_rows]
    lea rcx, [coding_rows]
    call in_rows
    test eax, eax
    jz .unknown
    LSTR rdi, rsi, "`"
    mov rdx, r12
    mov rcx, r13
    LSTR r8, r9, "` is not available in the assembly build."
    call refuse_with
    LEAVE
.unknown:
    LSTR rdi, rsi, "Unknown MCP tool `"
    mov rdx, r12
    mov rcx, r13
    LSTR r8, r9, "`"
    call refuse_with
    LEAVE

; ---- one request ----

; handle: rdi = the request
PRIV handle
    ENTER 32
    mov rbx, rdi
    JGET rbx, "method"
    test rax, rax
    jz .no_method
    mov rdi, rax
    call json_str
    mov r12, rax
    mov r13, rdx
    test rax, rax
    jz .no_method
    mov rdi, r12
    mov rsi, r13
    LSTR rdx, rcx, "notifications/"
    call str_starts
    test eax, eax
    jnz .out
    JGET rbx, "params"
    mov r14, rax
%macro METHOD 2
    STREQ r12, r13, %1
    jnz %2
%endmacro
    METHOD "initialize", .initialize
    METHOD "ping", .ping
    METHOD "logging/setLevel", .level
    METHOD "tools/list", .tools
    METHOD "tools/call", .call
    METHOD "resources/list", .resources
    METHOD "resources/templates/list", .templates
    METHOD "resources/read", .read
    METHOD "prompts/list", .prompts
    METHOD "prompts/get", .get
    METHOD "completion/complete", .complete
    call text_reset
    LSTR rdi, rsi, "Method not found: "
    call text_add
    mov rdi, r12
    mov rsi, r13
    call text_add
    mov edi, -32601
    mov rsi, [sv_text + BUF.ptr]
    mov rdx, [sv_text + BUF.len]
    call reply_error
    jmp .out
.no_method:
    ; a response to something we never asked is ignored
    JGET rbx, "method"
    test rax, rax
    jnz .invalid
    JGET rbx, "result"
    mov r12, rax
    JGET rbx, "error"
    or rax, r12
    jz .invalid
    cmp qword [sv_current + 8], 0
    jne .out
.invalid:
    cmp qword [sv_current + 8], 0
    jne .numbered
    xor edi, edi
    xor esi, esi
    call frame_head
    mov edi, -32600
    LSTR rsi, rdx, "Invalid Request: missing method"
    movsxd rdi, edi
    call error_tail
    jmp .out
.numbered:
    mov edi, -32600
    LSTR rsi, rdx, "Invalid Request: missing method"
    call reply_error
    jmp .out
.initialize:
    mov rdi, r14
    LSTR rsi, rdx, "protocolVersion"
    call json_get_str
    mov r12, rax
    mov r13, rdx
    test rax, rax
    jz .latest
    mov rdi, rax
    mov rsi, rdx
    lea rdx, [version_rows]
    lea rcx, [versions_end]
    call in_rows
    test eax, eax
    jnz .version
.latest:
    mov r12, [version_rows]
    mov r13, [version_rows + 8]
.version:
    mov qword [sv_tmp + BUF.len], 0
    lea rsi, [init_head]
    PUT rsi, init_head_len
    PUT r12, r13
    lea rsi, [init_tail]
    PUT rsi, init_tail_len
    mov rdi, [sv_tmp + BUF.ptr]
    mov rsi, [sv_tmp + BUF.len]
    call reply_text
    jmp .out
.ping:
    LSTR rdi, rsi, "{}"
    call reply_text
    jmp .out
.level:
    mov rdi, r14
    LSTR rsi, rdx, "level"
    call json_get_str
    mov r12, rax
    mov r13, rdx
    test rax, rax
    jnz .given
    LSTR r12, r13, ""
.given:
    mov rdi, r12
    mov rsi, r13
    lea rdx, [level_rows]
    lea rcx, [levels_end]
    call in_rows
    test eax, eax
    jnz .ping
    call text_reset
    LSTR rdi, rsi, "Invalid logging level `"
    call text_add
    mov rdi, r12
    mov rsi, r13
    call text_add
    LSTR rdi, rsi, "`"
    call text_add
    mov edi, -32602
    mov rsi, [sv_text + BUF.ptr]
    mov rdx, [sv_text + BUF.len]
    call reply_error
    jmp .out
.tools:
    call do_list_tools
    jmp .out
.call:
    mov rdi, r14
    call do_call
    jmp .out
.resources:
    call do_list_resources
    jmp .out
.templates:
    lea rdi, [templates_json]
    mov esi, templates_json_len
    call reply_text
    jmp .out
.read:
    mov rdi, r14
    call do_read_resource
    jmp .out
.prompts:
    lea rdi, [prompts_json]
    mov esi, prompts_json_len
    call reply_text
    jmp .out
.get:
    mov rdi, r14
    call do_get_prompt
    jmp .out
.complete:
    mov rdi, r14
    call do_complete
.out:
    LEAVE

; next_request: take the first queued request and carry it out
PRIV next_request
    ENTER 32
    mov rbx, [sv_queue + BUF.ptr]
    mov r12, [rbx + QUEUED.total]
    mov r13, [rbx + QUEUED.idlen]
    mov r14, [rbx + QUEUED.cancelled]
    ; the queue can grow and move while the request runs
    lea rdi, [sv_arena]
    lea rsi, [rbx + QUEUED_size]
    mov rdx, r13
    call arena_dup
    mov [sv_current], rax
    mov [sv_current + 8], r13
    lea rdi, [sv_arena]
    lea rsi, [rbx + QUEUED_size + r13]
    mov rdx, [rbx + QUEUED.linelen]
    call json_parse_copy
    mov r15, rax
    lea rdi, [sv_queue]
    mov rsi, r12
    call buf_consume
    mov [sv_cancel], r14
    cmp qword [sv_stop], 0
    je .go
    mov qword [sv_cancel], 1
.go:
    cmp qword [sv_cancel], 0
    jne .done
    test r15, r15
    js .done
    mov rdi, r15
    call handle
.done:
    mov qword [sv_current], 0
    mov qword [sv_current + 8], 0
    lea rdi, [sv_arena]
    call arena_reset
    LEAVE

; ---- the server ----

; the mode in force: the option, else settings.json, else unrestricted
PRIV find_mode
    ENTER
    cmp qword [sv_mode + 8], 0
    jne .out
    call cfg_settings
    mov rdi, rax
    LSTR rsi, rdx, "permissionMode"
    call json_get_str
    test rax, rax
    jz .default
    mov rdi, rax
    mov rsi, rdx
    call args_permission_mode
    test rax, rax
    jz .default
    jmp .set
.default:
    LSTR rax, rdx, "unrestricted"
.set:
    mov [sv_mode], rax
    mov [sv_mode + 8], rdx
.out:
    LEAVE

; mcs_serve: in rdi = STR array of the words after "serve", rsi = count    out eax
FUNC mcs_serve
    ENTER
    call options
    test rax, rax
    js .report
    jnz .done
    lea rdi, [arena_perm]
    call sys_cwd
    test rax, rax
    js .report
    mov [sv_cwd], rax
    mov [sv_cwd + 8], rdx
    call smig_startup
    call scfg_init_auth
    mov rdi, [sv_args]
    mov rsi, [sv_cwd]
    mov rdx, [sv_cwd + 8]
    call cfg_load
    test rax, rax
    js .report
    call find_mode
    lea rbx, [signals]
.signal:
    movzx edi, byte [rbx]
    lea rsi, [on_signal]
    xor edx, edx
    call loop_signal_add
    inc rbx
    cmp byte [rbx], 0
    jne .signal
    xor edi, edi
    mov esi, 1
    lea rdx, [on_stdin]
    xor ecx, ecx
    call loop_fd_add
    test rax, rax
    js .report
.serve:
    cmp qword [sv_signal], 0
    jne .stopped
    cmp qword [sv_gone], 0
    jne .stopped
    ; take in what has arrived, so that a cancellation is seen before its request starts
    xor edi, edi
    cmp qword [sv_queue + BUF.len], 0
    jne .poll
    cmp qword [sv_eof], 0
    jne .stopped
    mov rdi, -1
.poll:
    call loop_once
    cmp qword [sv_queue + BUF.len], 0
    je .serve
    cmp qword [sv_signal], 0
    jne .stopped
    call next_request
    jmp .serve
.stopped:
    mov rax, [sv_signal]
    test rax, rax
    jz .done_ok
    lea edi, [rax + 128]
    call sys_exit
.done_ok:
    xor edi, edi
    call sys_exit
.done:
    xor eax, eax
    LEAVE
.report:
    mov rdi, rax
    call err_report
    mov eax, 1
    LEAVE
