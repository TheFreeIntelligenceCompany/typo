; The system prompt: system_prompt.rs, package_docs.rs (docs_section_body) and
; resources.rs (discover, read_text) in ../src. Its sections are kept apart, as in the
; session file: preamble, tools, rules, docs, addendum, project_context, skills, cwd.
%include "src/agent.inc"

PROMPT_LIMIT equ 16 * 1024 * 1024   ; most bytes read of one prompt or context file

section .rodata
preamble_text:
    db "You are an expert coding assistant operating inside Typo, a coding agent harness. "
    db "You help users by reading files, running commands, editing code, and writing new files.", 10, 10
    db "- Read the relevant code before changing it. Keep the existing interface and style, and follow explicit format requirements literally.", 10
    db "- Ask the user only when the decision is theirs to make. Otherwise pick a sensible default and say what you chose.", 10
    db "- Before spawning subagents or starting a multi-file edit batch, give the user a one-sentence heads-up on what you are about to do, and pass a short plain-English `description` on bash calls.", 10
    db "- For bulk work, process inputs on disk in one pass with a single process, and try a slow transformation on a small copy first.", 10
    db "- If a required runtime is missing, use a temporary standalone one when practical.", 10
    db "- Check each requirement with the smallest conclusive test: run the program or its tests on a small example and one edge case. "
    db "Run stress tests only when asked. Report anything you could not run.", 10
    db "- Stop once the request is done and checked."
preamble_len equ $ - preamble_text

docs_text:
    db "Typo guide (built in, always matches this version): run `typo guide` for the topics, or `typo guide <topic>` for tools, mcp, skills, secrets, subagents, hooks, schedule, statusline, permissions or automation. Use it when asked how to extend or configure Typo.", 10
    db "Secrets: never ask the user to paste a password, token or API key into the chat, and never write one into a file, command line or config. Run `typo guide secrets` first: the user pastes it into the vault (`typo secret set NAME`), or you write a script that reads it from the clipboard and sends it straight to where it belongs."
docs_len equ $ - docs_text

; builtin_prompt: name, snippet, guidelines (lines separated by 10)
%macro TEXTS 1+
    [section .rodata.prompts]
%%s: db %1
%%e:
    __SECT__
    dq %%s, %%e - %%s
%endmacro
align 8
builtins:
    TEXTS "read"
    TEXTS "Read file contents"
    TEXTS "Use read to examine files instead of cat or sed."
    TEXTS "bash"
    TEXTS "Execute bash commands (ls, grep, find, etc.)"
    TEXTS "You can inspect PI_* environment variables for current model and session details."
    TEXTS "edit"
    TEXTS "Make precise file edits with exact text replacement, including multiple disjoint edits in one call"
    TEXTS "Use edit for precise changes (edits[].oldText must match exactly)", 10, "When changing multiple separate locations in one file, use one edit call with multiple entries in edits[] instead of multiple edit calls", 10, "Each edits[].oldText is matched against the original file, not after earlier edits are applied. Do not emit overlapping or nested edits. Merge nearby changes into one edit.", 10, "Keep edits[].oldText as small as possible while still being unique in the file. Do not pad with large unchanged regions."
    TEXTS "write"
    TEXTS "Create or overwrite files"
    TEXTS "Use write only for new files or complete rewrites."
    TEXTS "grep"
    TEXTS "Search file contents for patterns (respects .gitignore)"
    TEXTS ""
    TEXTS "find"
    TEXTS "Find files by glob pattern (respects .gitignore)"
    TEXTS ""
    TEXTS "ls"
    TEXTS "List directory contents"
    TEXTS ""
    TEXTS "powershell"
    TEXTS "Execute PowerShell commands"
    TEXTS "You can inspect PI_* environment variables for current model and session details."
    TEXTS "background_shell"
    TEXTS "Run long commands in the background without blocking, or check/wait/stop them"
    TEXTS 'Use background_shell(action: "start", command, label) for slow builds, test suites, or dev servers so you can keep working while they run; check progress with status/wait/stop.'
    dq 0

context_names:
    TEXTS "AGENTS.override.md"
    TEXTS "AGENTS.md"
    TEXTS "AGENTS.MD"
    TEXTS "CLAUDE.md"
    TEXTS "CLAUDE.MD"
    dq 0

section .bss
alignb 8
p_arena:    resq 1                  ; ARENA* of the build in progress
p_sections: resq 1
p_text:     resb BUF_size           ; the section being written
p_rules:    resb BUF_size
p_seen:     resb BUF_size           ; STR rows: rules already given
p_agent:    resb STR_size           ; the configuration folder
p_trusted:  resb 1

section .text

; put: add a section <name>\n body \n</name>, unless the body is empty.
; in  rdi, rsi = name, rdx, rcx = body (not inside p_text)
PRIV put
    ENTER 64
    mov r12, rdi
    mov r13, rsi
    mov r14, rdx
    mov r15, rcx
    test r15, r15
    jz .out
    xor eax, eax
    mov [L(0)], rax
    mov [L(8)], rax
    mov [L(16)], rax
    lea rbx, [L(0)]
    BFMT rbx, "<%s>", r12, r13
    lea rdi, [L(0)]
    mov esi, 10
    call buf_byte
    lea rdi, [L(0)]
    mov rsi, r14
    mov rdx, r15
    call buf_append
    lea rbx, [L(0)]
    BFMT rbx, "%c</%s>", 10, r12, r13
    mov rdi, [p_arena]
    lea rsi, [L(0)]
    call buf_dup
    mov r8, rax
    mov r9, rdx
    mov rdi, [p_arena]
    mov rsi, [p_sections]
    mov rdx, r12
    mov rcx, r13
    call json_set_str
    lea rdi, [L(0)]
    call buf_free
.out:
    LEAVE

; add_rule: trimmed and given once, as "- rule" lines in p_rules.
; in  rdi, rsi = rule (kept)
PRIV add_rule
    ENTER
    call str_trim_js
    mov r12, rax
    mov r13, rdx
    test rdx, rdx
    jz .out
    xor ebx, ebx
.seen:
    cmp rbx, [p_seen + BUF.len]
    jae .new
    mov rax, [p_seen + BUF.ptr]
    mov rdi, [rax + rbx + STR.ptr]
    mov rsi, [rax + rbx + STR.len]
    mov rdx, r12
    mov rcx, r13
    call str_eq
    test eax, eax
    jnz .out
    add rbx, STR_size
    jmp .seen
.new:
    lea rdi, [p_seen]
    mov rsi, r12
    mov rdx, r13
    call buf_str
    cmp qword [p_rules + BUF.len], 0
    je .first
    lea rdi, [p_rules]
    mov esi, 10
    call buf_byte
.first:
    lea rdi, [p_rules]
    LSTR rsi, rdx, "- "
    call buf_append
    lea rdi, [p_rules]
    mov rsi, r12
    mov rdx, r13
    call buf_append
.out:
    LEAVE

%macro RULE 1+
    LSTR rdi, rsi, %1
    call add_rule
%endmacro

; has_tool: is a name among the declared tools?  in rdi, rsi = name  out eax
PRIV has_tool
    ENTER
    mov r12, rdi
    mov r13, rsi
    mov rdi, [ag_defs]
    call json_first
    mov rbx, rax
.next:
    test rbx, rbx
    jz .no
    JSTR rbx, "name"
    mov rdi, rax
    mov rsi, rdx
    mov rdx, r12
    mov rcx, r13
    call str_eq
    test eax, eax
    jnz .out
    mov rbx, [rbx + JN.next]
    jmp .next
.no:
    xor eax, eax
.out:
    LEAVE

%macro HAS 1
    LSTR rdi, rsi, %1
    call has_tool
%endmacro

; tools_and_rules: system_prompt.rs tool_sections
PRIV tools_and_rules
    ENTER 64
    lea rdi, [p_text]
    call buf_reset
    lea rdi, [p_rules]
    call buf_reset
    mov qword [p_seen + BUF.len], 0
    HAS "bash"
    mov r12d, eax
    HAS "powershell"
    mov r13d, eax
    mov eax, r12d
    or eax, r13d
    jz .each
    HAS "grep"
    mov r14d, eax
    HAS "find"
    or r14d, eax
    HAS "ls"
    or r14d, eax
    jnz .long
    test r12d, r12d
    jz .power
    test r13d, r13d
    jz .bash
    RULE "Use bash or PowerShell for file operations like listing, searching, and finding files"
    jmp .long
.power:
    RULE "Use PowerShell for file operations like listing, searching, and finding files"
    jmp .long
.bash:
    RULE "Use bash for file operations like ls, rg, find"
.long:
    RULE "Allow long-running installs and builds to finish. If a command times out, check for partial changes and restore a consistent state before proceeding."
.each:
    mov rdi, [ag_defs]
    call json_first
    mov rbx, rax
.tool:
    test rbx, rbx
    jz .listed
    JSTR rbx, "name"
    mov r12, rax
    mov r13, rdx
    mov rbx, [rbx + JN.next]
    lea r14, [builtins]
.find:
    cmp qword [r14], 0
    je .tool
    mov rdi, [r14]
    mov rsi, [r14 + 8]
    mov rdx, r12
    mov rcx, r13
    call str_eq
    test eax, eax
    jnz .found
    add r14, 48
    jmp .find
.found:
    cmp qword [p_text + BUF.len], 0
    je .line
    lea rdi, [p_text]
    mov esi, 10
    call buf_byte
.line:
    lea r15, [p_text]
    BFMT r15, "- %s: %s", r12, r13, qword [r14 + 16], qword [r14 + 24]
    mov r12, [r14 + 32]             ; guidelines
    mov r13, [r14 + 40]
.guide:
    test r13, r13
    jz .tool
    mov rdi, r12
    mov rsi, r13
    mov dl, 10
    call str_find_byte
    mov r14, rax
    test rax, rax
    jns .one
    mov r14, r13
.one:
    mov rdi, r12
    mov rsi, r14
    call add_rule
    cmp r14, r13
    jae .tool
    lea r12, [r12 + r14 + 1]
    sub r13, r14
    dec r13
    jmp .guide
.listed:
    cmp qword [p_text + BUF.len], 0
    jne .some
    lea rdi, [p_text]
    LSTR rsi, rdx, "(none)"
    call buf_append
.some:
    lea rdi, [p_text]
    LSTR rsi, rdx, 10, 10, "In addition to the tools above, you may have access to other custom tools depending on the project."
    call buf_append
    LSTR rdi, rsi, "tools"
    mov rdx, [p_text + BUF.ptr]
    mov rcx, [p_text + BUF.len]
    call put
    RULE "Be concise in your responses"
    RULE "Show file paths clearly when working with files"
    RULE "When you fix a bug, look for the same pattern in related and sibling code and fix it there too before you finish"
    RULE "When you write or change text a user will read (error messages, help, prompts), make it actionable: say what went wrong and what the user can do next, with a concrete example when one helps"
    RULE "In your final message, claim only what you verified"
    LSTR rdi, rsi, "rules"
    mov rdx, [p_rules + BUF.ptr]
    mov rcx, [p_rules + BUF.len]
    call put
    LEAVE

; read_text: a text file, without a byte order mark, invalid UTF-8 replaced. A warning
; says why it could not be read.
; in  rdi, rsi = path       out rax, rdx = text in p_arena; 0, 0 on failure
PRIV read_text
    ENTER 64
    mov r12, rdi
    mov r13, rsi
    mov rdi, [p_arena]
    mov rsi, r12
    mov rdx, r13
    mov ecx, PROMPT_LIMIT
    call file_read
    test rax, rax
    js .fail
    mov r14, rax
    mov r15, rdx
    cmp r15, 3
    jb .decode
    movzx eax, word [r14]
    cmp eax, 0xbbef
    jne .decode
    cmp byte [r14 + 2], 0xbf
    jne .decode
    add r14, 3
    sub r15, 3
.decode:
    mov rdi, r14
    mov rsi, r15
    call utf8_check
    cmp rax, r15
    je .fine
    xor eax, eax
    mov [L(0)], rax
    mov [L(8)], rax
    mov [L(16)], rax
    lea rdi, [L(0)]
    mov rsi, r14
    mov rdx, r15
    call utf8_lossy
    mov rdi, [p_arena]
    lea rsi, [L(0)]
    call buf_dup
    mov r14, rax
    mov r15, rdx
    lea rdi, [L(0)]
    call buf_free
.fine:
    mov rax, r14
    mov rdx, r15
    LEAVE
.fail:
    mov rdi, rax
    call err_text
    mov r14, rax
    mov r15, rdx
    ERRLN "Warning: Could not read %s: %s", r12, r13, r14, r15
    xor eax, eax
    xor edx, edx
    LEAVE

; is_file: in rdi, rsi = path   out eax
PRIV is_file
    sub rsp, 8
    call file_kind
    cmp eax, S_IFREG
    sete al
    movzx eax, al
    add rsp, 8
    ret

; join: in rdi, rsi = folder, rdx, rcx = name     out rax, rdx = path in p_arena
PRIV join
    mov r8, rcx
    mov rcx, rdx
    mov rdx, rsi
    mov rsi, rdi
    mov rdi, [p_arena]
    jmp path_join

; discover: <cwd>/.pi/NAME in a trusted project, else <agent>/NAME.
; in  rdi, rsi = name       out rax, rdx = text; 0, 0 when neither is a file
PRIV discover
    ENTER
    mov r12, rdi
    mov r13, rsi
    cmp byte [p_trusted], 0
    je .global
    mov rdi, [ag_cwd + STR.ptr]
    mov rsi, [ag_cwd + STR.len]
    LSTR rdx, rcx, ".pi"
    call join
    mov rdi, rax
    mov rsi, rdx
    mov rdx, r12
    mov rcx, r13
    call join
    mov r14, rax
    mov r15, rdx
    mov rdi, rax
    mov rsi, rdx
    call is_file
    test eax, eax
    jnz .read
.global:
    xor eax, eax
    xor edx, edx
    cmp qword [p_agent + STR.ptr], 0
    je .out
    mov rdi, [p_agent + STR.ptr]
    mov rsi, [p_agent + STR.len]
    mov rdx, r12
    mov rcx, r13
    call join
    mov r14, rax
    mov r15, rdx
    mov rdi, rax
    mov rsi, rdx
    call is_file
    test eax, eax
    jz .none
.read:
    mov rdi, r14
    mov rsi, r15
    call read_text
    jmp .out
.none:
    xor eax, eax
    xor edx, edx
.out:
    LEAVE

; resolve: the content of the file a value names, else the value itself.
; in  rdi, rsi = value      out rax, rdx
PRIV resolve
    ENTER
    mov r12, rdi
    mov r13, rsi
    mov rdi, [ag_cwd + STR.ptr]
    mov rsi, [ag_cwd + STR.len]
    mov rdx, r12
    mov rcx, r13
    call join
    mov r14, rax
    mov r15, rdx
    mov rdi, rax
    mov rsi, rdx
    call is_file
    test eax, eax
    jz .literal
    mov rdi, r14
    mov rsi, r15
    call read_text
    test rax, rax
    jnz .out
.literal:
    mov rax, r12
    mov rdx, r13
.out:
    LEAVE

; context_path: the first instruction file of a folder.
; in  rdi, rsi = folder     out rax, rdx = path; 0, 0 when it has none
PRIV context_path
    ENTER
    mov r12, rdi
    mov r13, rsi
    lea rbx, [context_names]
.next:
    cmp qword [rbx], 0
    je .none
    mov rdi, r12
    mov rsi, r13
    mov rdx, [rbx]
    mov rcx, [rbx + 8]
    call join
    mov r14, rax
    mov r15, rdx
    mov rdi, rax
    mov rsi, rdx
    call is_file
    test eax, eax
    jnz .found
    add rbx, 16
    jmp .next
.found:
    mov rax, r14
    mov rdx, r15
    LEAVE
.none:
    xor eax, eax
    xor edx, edx
    LEAVE

; leads_out: does a project's instruction file link to a file outside the project that is
; not Markdown? Warns when it does.
; in  rdi, rsi = path, rdx, rcx = folder     out eax
PRIV leads_out
    ENTER 64
    mov r12, rdi
    mov r13, rsi
    mov [L(0)], rdx
    mov [L(8)], rcx
    mov rdi, [p_arena]
    mov rsi, r12
    mov rdx, r13
    call path_canonical
    test rax, rax
    js .yes_quiet
    mov r14, rax
    mov r15, rdx
    mov rdi, rax
    mov rsi, rdx
    LSTR rdx, rcx, ".md"
    cmp rsi, 3
    jb .inside
    lea rdi, [rdi + rsi - 3]
    mov esi, 3
    call str_eq_ci
    test eax, eax
    jnz .no
.inside:
    mov rdi, [p_arena]
    mov rsi, [L(0)]
    mov rdx, [L(8)]
    call path_canonical
    test rax, rax
    js .warn
    mov [L(16)], rax
    mov [L(24)], rdx
    ; inside: the folder, then a slash (or the folder is "/")
    mov rdi, r14
    mov rsi, r15
    mov rdx, rax
    mov rcx, [L(24)]
    call str_starts
    test eax, eax
    jz .warn
    mov rcx, [L(24)]
    cmp rcx, 1
    je .no
    cmp rcx, r15
    je .no
    cmp byte [r14 + rcx], '/'
    je .no
.warn:
    ERRLN "Warning: %s was not read: it links to a file outside this project that is not Markdown", r12, r13
.yes_quiet:
    mov eax, 1
    LEAVE
.no:
    xor eax, eax
    LEAVE

; shadowed: in a linked worktree nested in its main tree, the path of the main tree's copy
; of the instruction file, which must not be read as well.
; out rax, rdx = path; 0, 0 when nothing is shadowed
PRIV shadowed
    ENTER 96
    ; the nearest folder with .git
    mov r12, [ag_cwd + STR.ptr]
    mov r13, [ag_cwd + STR.len]
.up:
    mov rdi, r12
    mov rsi, r13
    LSTR rdx, rcx, ".git"
    call join
    mov r14, rax
    mov r15, rdx
    mov rdi, rax
    mov rsi, rdx
    call file_exists
    test eax, eax
    jnz .root
    mov rdi, r12
    mov rsi, r13
    call path_dir
    test rdx, rdx
    jz .none
    cmp rdx, r13
    je .none
    mov r12, rax
    mov r13, rdx
    jmp .up
.root:
    ; .git must be a file "gitdir: X"
    mov rdi, r14
    mov rsi, r15
    call is_file
    test eax, eax
    jz .none
    mov rdi, r14
    mov rsi, r15
    call read_text
    test rax, rax
    jz .none
    mov rdi, rax
    mov rsi, rdx
    call str_trim
    mov r14, rax
    mov r15, rdx
    mov rdi, rax
    mov rsi, rdx
    LSTR rdx, rcx, "gitdir: "
    call str_starts
    test eax, eax
    jz .none
    mov rdi, r12
    mov rsi, r13
    lea rdx, [r14 + 8]
    lea rcx, [r15 - 8]
    call join
    mov [L(0)], rax                 ; gitdir
    mov [L(8)], rdx
    mov rdi, rax
    mov rsi, rdx
    LSTR rdx, rcx, "commondir"
    call join
    mov r14, rax
    mov r15, rdx
    mov rdi, rax
    mov rsi, rdx
    call is_file
    test eax, eax
    jz .none
    mov rdi, r14
    mov rsi, r15
    call read_text
    test rax, rax
    jz .none
    mov rdi, rax
    mov rsi, rdx
    call str_trim
    mov rcx, rdx
    mov rdx, rax
    mov rdi, [L(0)]
    mov rsi, [L(8)]
    call join
    mov rsi, rax
    mov rdi, [p_arena]
    call path_canonical
    test rax, rax
    js .none
    mov [L(16)], rax                ; common
    mov [L(24)], rdx
    mov rdi, rax
    mov rsi, rdx
    call path_dir
    mov [L(32)], rax                ; main
    mov [L(40)], rdx
    ; the root must lie inside main and differ from it
    cmp r13, rdx
    jbe .none
    mov rdi, r12
    mov rsi, r13
    mov rcx, rdx
    mov rdx, rax
    call str_starts
    test eax, eax
    jz .none
    mov rcx, [L(40)]
    cmp byte [r12 + rcx], '/'
    jne .none
    ; main/.git must be the common folder
    mov rdi, [L(32)]
    mov rsi, [L(40)]
    LSTR rdx, rcx, ".git"
    call join
    mov rsi, rax
    mov rdi, [p_arena]
    call path_canonical
    test rax, rax
    js .none
    mov rdi, rax
    mov rsi, rdx
    mov rdx, [L(16)]
    mov rcx, [L(24)]
    call str_eq
    test eax, eax
    jz .none
    mov rdi, r12
    mov rsi, r13
    call context_path
    test rax, rax
    jz .none
    mov rdi, rax
    mov rsi, rdx
    call path_base
    mov rcx, rdx
    mov rdx, rax
    mov rdi, [L(32)]
    mov rsi, [L(40)]
    call join
    LEAVE
.none:
    xor eax, eax
    xor edx, edx
    LEAVE

; context_file: add the instruction file of one folder to p_text.
; in  rdi, rsi = folder, edx = 1 for the configuration folder
;     rcx = shadowed path or 0, r8 = its length
PRIV context_file
    ENTER 64
    mov r12, rdi
    mov r13, rsi
    mov [L(0)], rdx
    mov [L(8)], rcx
    mov [L(16)], r8
    call context_path
    test rax, rax
    jz .out
    mov r14, rax
    mov r15, rdx
    cmp qword [L(8)], 0
    je .unshadowed
    mov rdi, rax
    mov rsi, rdx
    mov rdx, [L(8)]
    mov rcx, [L(16)]
    call str_eq
    test eax, eax
    jnz .out
.unshadowed:
    ; the configuration folder may also be an ancestor: read it once
    cmp qword [L(0)], 0
    jne .trusted
    cmp qword [p_agent + STR.ptr], 0
    je .check
    mov rdi, r12
    mov rsi, r13
    mov rdx, [p_agent + STR.ptr]
    mov rcx, [p_agent + STR.len]
    call str_eq
    test eax, eax
    jnz .out
.check:
    cmp byte [p_trusted], 0
    jne .trusted
    mov rdi, r14
    mov rsi, r15
    mov rdx, r12
    mov rcx, r13
    call leads_out
    test eax, eax
    jnz .out
.trusted:
    mov rdi, r14
    mov rsi, r15
    call read_text
    test rax, rax
    jz .out
    mov r12, rax
    mov r13, rdx
    cmp qword [p_text + BUF.len], 0
    jne .more
    lea rdi, [p_text]
    LSTR rsi, rdx, "Project-specific instructions and guidelines:", 10, 10
    call buf_append
    jmp .add
.more:
    lea rdi, [p_text]
    LSTR rsi, rdx, 10, 10
    call buf_append
.add:
    lea rbx, [p_text]
    BFMT rbx, '<project_instructions path="%s">%c%s%c</project_instructions>', r14, r15, 10, r12, r13, 10
.out:
    LEAVE

; inline_skill: a built-in or project skill is always listed.  in rdi = skill  out eax
PRIV inline_skill
    ENTER
    JGET rdi, "sourceInfo"
    mov r12, rax
    JSTR r12, "scope"
    STREQ rax, rdx, "project"
    jnz .out
    JSTR r12, "source"
    mov r13, rax
    mov r14, rdx
    STREQ r13, r14, "project"
    jnz .out
    STREQ r13, r14, "builtin"
.out:
    LEAVE

; xml: append a member of a skill to p_text, escaped.  in rdi = node
PRIV xml
    ENTER
    call json_str
    test rax, rax
    jz .out
    mov r12, rax
    mov r13, rdx
    xor ebx, ebx
.next:
    cmp rbx, r13
    jae .out
    movzx r14d, byte [r12 + rbx]
    inc rbx
    lea rdi, [p_text]
    cmp r14d, '&'
    je .amp
    cmp r14d, '<'
    je .lt
    cmp r14d, '>'
    je .gt
    cmp r14d, '"'
    je .quot
    cmp r14d, 39
    je .apos
    mov esi, r14d
    call buf_byte
    jmp .next
.amp:
    LSTR rsi, rdx, "&amp;"
    jmp .put
.lt:
    LSTR rsi, rdx, "&lt;"
    jmp .put
.gt:
    LSTR rsi, rdx, "&gt;"
    jmp .put
.quot:
    LSTR rsi, rdx, "&quot;"
    jmp .put
.apos:
    LSTR rsi, rdx, "&apos;"
.put:
    call buf_append
    jmp .next
.out:
    LEAVE

%macro SAY 1+
    lea rdi, [p_text]
    LSTR rsi, rdx, %1
    call buf_append
%endmacro

; skills: skills.rs section(): the skills the model may load, from the packages module.
; Above 15 of them only built-in and project skills are listed.
PRIV skills
    ENTER 48
    HAS "read"
    mov r15d, 1                     ; the read tool
    test eax, eax
    jnz .load
    HAS "bash"
    xor r15d, r15d
    test eax, eax
    jz .out
.load:
    mov rdi, [p_arena]
    mov rsi, [ag_args]
    call pkg_skills
    test rax, rax
    jle .out
    mov r12, rax
    ; count the visible ones, and those that could be left to a search
    xor r13d, r13d                  ; visible
    xor r14d, r14d                  ; not always listed
    mov rdi, r12
    call json_first
    mov rbx, rax
.count:
    test rbx, rbx
    jz .counted
    JGET rbx, "disableModelInvocation"
    mov rdi, rax
    xor esi, esi
    call json_bool
    test eax, eax
    jnz .count_next
    inc r13
    mov rdi, rbx
    call inline_skill
    test eax, eax
    jnz .count_next
    inc r14
.count_next:
    mov rbx, [rbx + JN.next]
    jmp .count
.counted:
    test r13, r13
    jz .out
    xor eax, eax
    cmp r13, 15
    jbe .search_known
    test r14, r14
    setnz al
.search_known:
    mov [L(0)], rax                 ; 1: list only some
    test rax, rax
    jnz .intro
    xor r14d, r14d
.intro:
    lea rdi, [p_text]
    call buf_reset
    SAY "The following skills provide specialized instructions for specific tasks.", 10, "Use "
    test r15d, r15d
    jz .bash
    SAY "the read tool"
    jmp .tool_said
.bash:
    SAY "bash"
.tool_said:
    SAY " to load a skill's file when the task matches its description"
    cmp qword [L(0)], 0
    je .sentence
    SAY ", or call `search_skills` to find skills from the installed catalog"
.sentence:
    SAY ".", 10, "When a skill file references a relative path, resolve it against the skill directory (parent of SKILL.md / dirname of the path) and use that absolute path in tool commands.", 10, 10, "<available_skills>", 10
    mov qword [L(8)], 0             ; entries written
    mov rdi, r12
    call json_first
    mov rbx, rax
.entry:
    test rbx, rbx
    jz .listed
    JGET rbx, "disableModelInvocation"
    mov rdi, rax
    xor esi, esi
    call json_bool
    test eax, eax
    jnz .entry_next
    cmp qword [L(0)], 0
    je .write
    mov rdi, rbx
    call inline_skill
    test eax, eax
    jz .entry_next
.write:
    cmp qword [L(8)], 0
    je .first
    SAY 10
.first:
    inc qword [L(8)]
    SAY "  <skill>", 10, "    <name>"
    JGET rbx, "name"
    mov rdi, rax
    call xml
    SAY "</name>", 10, "    <description>"
    JGET rbx, "description"
    mov rdi, rax
    call xml
    SAY "</description>", 10, "    <location>"
    JGET rbx, "filePath"
    mov rdi, rax
    call xml
    SAY "</location>", 10, "  </skill>"
.entry_next:
    mov rbx, [rbx + JN.next]
    jmp .entry
.listed:
    cmp qword [L(0)], 0
    je .close
    cmp qword [L(8)], 0
    je .catalog
    SAY 10
.catalog:
    lea rbx, [p_text]
    BFMT rbx, '  <skill_catalog count="%u">%u additional global skills are installed (not listed to save context). Call `search_skills(query: "...")` when a task may benefit from a specialized skill, or the user can invoke `/skill:<name>` directly.</skill_catalog>', r14, r14
.close:
    SAY 10, "</available_skills>"
    ; put() takes a body outside p_text
    mov rdi, [p_arena]
    mov rsi, [p_text + BUF.ptr]
    mov rdx, [p_text + BUF.len]
    call arena_dup
    mov rcx, rdx
    mov rdx, rax
    LSTR rdi, rsi, "skills"
    call put
.out:
    LEAVE

; project_context: the configuration folder, then every folder from the root to the cwd
PRIV project_context
    ENTER 64
    lea rdi, [p_text]
    call buf_reset
    call shadowed
    mov [L(0)], rax
    mov [L(8)], rdx
    cmp qword [p_agent + STR.ptr], 0
    je .walk
    mov rdi, [p_agent + STR.ptr]
    mov rsi, [p_agent + STR.len]
    mov edx, 1
    mov rcx, [L(0)]
    mov r8, [L(8)]
    call context_file
.walk:
    mov r12, [ag_cwd + STR.ptr]
    mov r13, [ag_cwd + STR.len]
    ; "/" first, then the prefix before each later slash, then the whole path
    mov rdi, r12
    mov esi, 1
    xor edx, edx
    mov rcx, [L(0)]
    mov r8, [L(8)]
    call context_file
    mov r14, 1
.prefix:
    cmp r14, r13
    jae .done
    inc r14
    cmp r14, r13
    je .take
    cmp byte [r12 + r14], '/'
    jne .prefix
.take:
    mov rdi, r12
    mov rsi, r14
    xor edx, edx
    mov rcx, [L(0)]
    mov r8, [L(8)]
    call context_file
    jmp .prefix
.done:
    LSTR rdi, rsi, "project_context"
    mov rdx, [p_text + BUF.ptr]
    mov rcx, [p_text + BUF.len]
    call put
    LEAVE

; ag_sections: build the sections of the system prompt.
; in  rdi = ARENA*          out rax = object node
FUNC ag_sections
    ENTER 96
    mov [p_arena], rdi
    call json_new_obj
    mov [p_sections], rax
    mov byte [p_trusted], 0
    call cfg_trusted
    cmp eax, 1
    jne .untrusted
    mov byte [p_trusted], 1
.untrusted:
    xor eax, eax
    mov [p_agent + STR.ptr], rax
    call env_agent_dir
    test rax, rax
    js .no_agent
    mov [p_agent + STR.ptr], rax
    mov [p_agent + STR.len], rdx
.no_agent:
    mov r12, [ag_args]
    ; --system-prompt, else SYSTEM.md
    mov rax, [r12 + ARGS.system_prompt + STR.ptr]
    test rax, rax
    jz .discover
    mov rdi, rax
    mov rsi, [r12 + ARGS.system_prompt + STR.len]
    call resolve
    jmp .custom
.discover:
    LSTR rdi, rsi, "SYSTEM.md"
    call discover
.custom:
    test rax, rax
    jz .default
    test rdx, rdx
    jz .default
    mov r8, rax
    mov r9, rdx
    mov rdi, [p_arena]
    mov rsi, [p_sections]
    LSTR rdx, rcx, "preamble"
    call json_set_str
    jmp .addendum
.default:
    mov r8, preamble_len
    mov rdi, [p_arena]
    mov rsi, [p_sections]
    LSTR rdx, rcx, "preamble"
    lea r8, [preamble_text]
    mov r9d, preamble_len
    call json_set_str
    call tools_and_rules
    LSTR rdi, rsi, "docs"
    lea rdx, [docs_text]
    mov ecx, docs_len
    call put
.addendum:
    cmp qword [r12 + ARGS.append_system_prompt + BUF.len], 0
    jne .append
    LSTR rdi, rsi, "APPEND_SYSTEM.md"
    call discover
    mov rcx, rdx
    mov rdx, rax
    jmp .put_addendum
.append:
    lea rdi, [p_text]
    call buf_reset
    xor ebx, ebx
.value:
    cmp rbx, [r12 + ARGS.append_system_prompt + BUF.len]
    jae .joined
    mov rax, [r12 + ARGS.append_system_prompt + BUF.ptr]
    mov rdi, [rax + rbx + STR.ptr]
    mov rsi, [rax + rbx + STR.len]
    add rbx, STR_size
    test rsi, rsi
    jz .value
    call resolve
    mov r13, rax
    mov r14, rdx
    cmp qword [p_text + BUF.len], 0
    je .first
    lea rdi, [p_text]
    LSTR rsi, rdx, 10, 10
    call buf_append
.first:
    lea rdi, [p_text]
    mov rsi, r13
    mov rdx, r14
    call buf_append
    jmp .value
.joined:
    mov rdx, [p_text + BUF.ptr]
    mov rcx, [p_text + BUF.len]
.put_addendum:
    LSTR rdi, rsi, "addendum"
    call put
    cmp byte [r12 + ARGS.no_context_files], 0
    jne .cwd
    call project_context
.cwd:
    call skills
    LSTR rdi, rsi, "cwd"
    mov rdx, [ag_cwd + STR.ptr]
    mov rcx, [ag_cwd + STR.len]
    call put
    mov rdi, [p_arena]
    mov rsi, [p_sections]
    call mcp_section
    mov rax, [p_sections]
    LEAVE
