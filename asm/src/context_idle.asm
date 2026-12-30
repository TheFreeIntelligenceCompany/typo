; Idle compaction (idle_compaction.rs, idle_handoff.rs): after a turn in the terminal, one
; chance to shorten the context just before the provider's cache of it expires, with a note
; made here and no model call.
%include "src/context.inc"
%include "src/agent.inc"
API sutil_is, pj_branch

SUMMARY_LIMIT  equ 6000
DOCUMENT_LIMIT equ 40000
MESSAGE_LIMIT  equ 4000
CONCISE_LIMIT  equ 1800

section .rodata
sensitive:
    db "api_key", 0, "api-key", 0, "apikey", 0, "password", 0, "client_secret", 0
    db "client-secret", 0, "access_token", 0, "refresh_token", 0, "authorization:", 0
    db "bearer ", 0, "ghp_", 0, "github_pat_", 0, "sk-proj-", 0, "sk-ant-", 0, "sk_live_", 0
    db "sk_test_", 0, "sk-or-", 0, "xoxb-", 0, 0

section .bss
alignb 8
i_summary:  resb BUF_size
i_doc:      resb BUF_size
i_line:     resb BUF_size
i_clean:    resb BUF_size
i_save:     resb BUF_size
i_raw:      resb BUF_size
i_note:     resb BUF_size
i_timer:    resq 1
i_expires:  resq 1
i_leaf:     resb BUF_size           ; the leaf the plan was made for

section .text

; bounded: keep the head and the tail of a text that is too long.  in rdi = BUF*, rsi = limit
PRIV bounded
    ENTER 16
    mov r12, rdi
    mov r13, rsi
    cmp [r12 + BUF.len], rsi
    jbe .out
    LSTR rax, rdx, 10, "[Middle details omitted to keep this handoff bounded.]", 10
    mov [L(0)], rax
    mov [L(8)], rdx
    mov rbx, r13
    sub rbx, rdx
    mov r14, rbx
    shr r14, 1                      ; head
    mov rsi, [r12 + BUF.ptr]
.head:
    test r14, r14
    jz .tail
    mov al, [rsi + r14]
    and al, 0xC0
    cmp al, 0x80
    jne .tail
    dec r14
    jmp .head
.tail:
    sub rbx, r14
    mov r15, [r12 + BUF.len]
    sub r15, rbx                    ; tail start
.forward:
    cmp r15, [r12 + BUF.len]
    jae .build
    mov al, [rsi + r15]
    and al, 0xC0
    cmp al, 0x80
    jne .build
    inc r15
    jmp .forward
.build:
    mov qword [i_raw + BUF.len], 0
    lea rdi, [i_raw]
    mov rsi, [r12 + BUF.ptr]
    mov rdx, r14
    call buf_append
    lea rdi, [i_raw]
    mov rsi, [L(0)]
    mov rdx, [L(8)]
    call buf_append
    lea rdi, [i_raw]
    mov rsi, [r12 + BUF.ptr]
    add rsi, r15
    mov rdx, [r12 + BUF.len]
    sub rdx, r15
    call buf_append
    mov qword [r12 + BUF.len], 0
    mov rdi, r12
    mov rsi, [i_raw + BUF.ptr]
    mov rdx, [i_raw + BUF.len]
    call buf_append
.out:
    LEAVE

; looks_sensitive: in rdi, rsi = line     out eax
PRIV looks_sensitive
    ENTER
    mov qword [i_raw + BUF.len], 0
    mov rdx, rsi
    mov rsi, rdi
    lea rdi, [i_raw]
    call str_lower
    lea rbx, [sensitive]
.word:
    cmp byte [rbx], 0
    je .no
    mov rdi, rbx
    call str_len
    mov r12, rax
    mov rdi, [i_raw + BUF.ptr]
    mov rsi, [i_raw + BUF.len]
    mov rdx, rbx
    mov rcx, rax
    call str_find
    test rax, rax
    jns .yes
    lea rbx, [rbx + r12 + 1]
    jmp .word
.yes:
    mov eax, 1
    LEAVE
.no:
    xor eax, eax
    LEAVE

; clean: a text without control sequences or lines that look like credentials, lines
; trimmed and bounded, into i_clean.  in rdi, rsi = text, rdx = limit
PRIV clean
    ENTER 16
    mov r14, rdx
    mov qword [i_line + BUF.len], 0
    mov rdx, rsi
    mov rsi, rdi
    lea rdi, [i_line]
    call buf_append
    mov rdi, [i_line + BUF.ptr]
    mov rsi, [i_line + BUF.len]
    test rsi, rsi
    jz .stripped
    call str_strip_controls
.stripped:
    mov r12, [i_line + BUF.ptr]
    mov r13, rax                    ; length
    test r13, r13
    jnz .have
    xor r13d, r13d
.have:
    mov qword [i_clean + BUF.len], 0
    xor ebx, ebx                    ; position
    xor r15d, r15d                  ; lines
.line:
    cmp rbx, r13
    jae .done
    lea rdi, [r12 + rbx]
    mov rsi, r13
    sub rsi, rbx
    mov edx, 10
    call str_find_byte
    mov rcx, r13
    sub rcx, rbx
    test rax, rax
    js .whole
    mov rcx, rax
.whole:
    mov [L(0)], rcx
    test r15, r15
    jz .first
    lea rdi, [i_clean]
    mov esi, 10
    call buf_byte
.first:
    inc r15
    lea rdi, [r12 + rbx]
    mov rsi, [L(0)]
    call looks_sensitive
    test eax, eax
    jz .plain
    lea rdi, [i_clean]
    LSTR rsi, rdx, "[Sensitive line omitted]"
    call buf_append
    jmp .next
.plain:
    lea rdi, [r12 + rbx]
    mov rsi, [L(0)]
    call str_trim
    lea rdi, [i_clean]
    mov rsi, rax
    call buf_append
.next:
    add rbx, [L(0)]
    inc rbx
    jmp .line
.done:
    lea rdi, [i_clean]
    mov rsi, r14
    call bounded
    LEAVE

; safe: append i_clean to a buffer with Markdown marks escaped and lines joined
; in  rdi = BUF*
PRIV safe
    ENTER
    mov r12, rdi
    xor ebx, ebx
.next:
    cmp rbx, [i_clean + BUF.len]
    jae .out
    mov rax, [i_clean + BUF.ptr]
    movzx r13d, byte [rax + rbx]
    inc rbx
    cmp r13d, 10
    jne .char
    mov rdi, r12
    LSTR rsi, rdx, " ↵ "
    call buf_append
    jmp .next
.char:
    mov rdi, r13
    LSTR rsi, rdx, "\`*_[]<>|"
    xor ecx, ecx
.special:
    cmp rcx, rdx
    jae .put
    cmp dil, [rsi + rcx]
    je .escape
    inc rcx
    jmp .special
.escape:
    mov rdi, r12
    mov esi, '\'
    call buf_byte
.put:
    mov rdi, r12
    mov rsi, r13
    call buf_byte
    jmp .next
.out:
    LEAVE

; label: a short name, cleaned and escaped.  in rdi = BUF*, rsi, rdx = text, rcx = limit
PRIV label
    ENTER
    mov r12, rdi
    mov rdi, rsi
    mov rsi, rdx
    mov rdx, rcx
    call clean
    mov rdi, r12
    call safe
    LEAVE

; texts: the text blocks of a message joined by newlines, into i_note.  in rdi = message
PRIV texts
    ENTER
    mov qword [i_note + BUF.len], 0
    JGET rdi, "content"
    mov r12, rax
    mov rdi, rax
    call json_str
    test rax, rax
    jz .blocks
    lea rdi, [i_note]
    mov rsi, rax
    call buf_append
    jmp .out
.blocks:
    mov rdi, r12
    call json_first
    mov rbx, rax
    xor r13d, r13d
.block:
    test rbx, rbx
    jz .out
    JSTR rbx, "type"
    mov rdi, rax
    mov rsi, rdx
    STREQ rdi, rsi, "text"
    jz .next
    JSTR rbx, "text"
    test rax, rax
    jz .next
    mov r14, rax
    mov r15, rdx
    test r13, r13
    jz .first
    lea rdi, [i_note]
    mov esi, 10
    call buf_byte
.first:
    inc r13
    lea rdi, [i_note]
    mov rsi, r14
    mov rdx, r15
    call buf_append
.next:
    mov rbx, [rbx + JN.next]
    jmp .block
.out:
    LEAVE

; start_line: "- [id] " once for a row.  in rdi = out BUF*, rsi = entry, rdx = 1 when it is
; the first line of the row
PRIV start_line
    ENTER
    mov r12, rdi
    mov r13, rsi
    mov r14, rdx
    LSTR rsi, rdx, "- "
    call buf_append
    test r14, r14
    jz .out
    JSTR r13, "id"
    test rax, rax
    jz .out
    test rdx, rdx
    jz .out
    mov r13, rax
    mov r14, rdx
    ; the line's own text waits in i_clean: keep it
    mov qword [i_save + BUF.len], 0
    lea rdi, [i_save]
    mov rsi, [i_clean + BUF.ptr]
    mov rdx, [i_clean + BUF.len]
    call buf_append
    mov rdi, r12
    mov esi, '['
    call buf_byte
    mov rdi, r12
    mov rsi, r13
    mov rdx, r14
    mov ecx, 120
    call label
    mov rdi, r12
    LSTR rsi, rdx, "] "
    call buf_append
    mov qword [i_clean + BUF.len], 0
    lea rdi, [i_clean]
    mov rsi, [i_save + BUF.ptr]
    mov rdx, [i_save + BUF.len]
    call buf_append
.out:
    LEAVE

; describe: the lines of one row (describe_row).
; in  rdi = out BUF*, rsi = message, rdx = its entry, rcx = text limit
PRIV describe
    ENTER 64
    mov r12, rdi
    mov r13, rsi
    mov [L(0)], rdx                 ; entry
    mov [L(8)], rcx                 ; limit
    mov qword [L(16)], 1            ; first line
    JSTR r13, "role"
    test rax, rax
    jz .out
    mov r14, rax
    mov r15, rdx
%macro LINE 0
    mov rdi, r12
    mov rsi, [L(0)]
    mov rdx, [L(16)]
    call start_line
    mov qword [L(16)], 0
%endmacro
%macro PUTL 1
    mov rdi, r12
    LSTR rsi, rdx, %1
    call buf_append
%endmacro
%macro END 0
    mov rdi, r12
    mov esi, 10
    call buf_byte
%endmacro
    STREQ r14, r15, "bashExecution"
    jnz .bash
    STREQ r14, r15, "user"
    jnz .user
    STREQ r14, r15, "assistant"
    jnz .assistant
    STREQ r14, r15, "toolResult"
    jnz .result
    STREQ r14, r15, "compactionSummary"
    jnz .checkpoint
    STREQ r14, r15, "branchSummary"
    jnz .branch
    STREQ r14, r15, "custom"
    jz .out
    mov rdi, r13
    call texts
    LSTR rax, rdx, "Session note: "
    jmp .text_line
.user:
    mov rdi, r13
    call texts
    LSTR rax, rdx, "User: "
    jmp .text_line
.checkpoint:
    LSTR rax, rdx, "Earlier checkpoint: "
    jmp .summary
.branch:
    LSTR rax, rdx, "Branch summary: "
.summary:
    mov [L(24)], rax
    mov [L(32)], rdx
    mov qword [i_note + BUF.len], 0
    JSTR r13, "summary"
    lea rdi, [i_note]
    mov rsi, rax
    test rax, rax
    jz .labelled
    call buf_append
    jmp .labelled
.text_line:
    mov [L(24)], rax
    mov [L(32)], rdx
.labelled:
    mov rdi, [i_note + BUF.ptr]
    mov rsi, [i_note + BUF.len]
    mov rdx, [L(8)]
    call clean
    mov rdi, [i_clean + BUF.ptr]
    mov rsi, [i_clean + BUF.len]
    call str_trim
    test rdx, rdx
    jz .after_text
    LINE
    mov rdi, r12
    mov rsi, [L(24)]
    mov rdx, [L(32)]
    call buf_append
    mov rdi, r12
    call safe
    END
.after_text:
    STREQ r14, r15, "assistant"
    jz .out
    JGET r13, "content"
    mov rdi, rax
    call json_first
    mov rbx, rax
.call:
    test rbx, rbx
    jz .stopped
    JSTR rbx, "type"
    mov rdi, rax
    mov rsi, rdx
    STREQ rdi, rsi, "toolCall"
    jz .call_next
    LINE
    PUTL "Assistant attempted tool "
    JSTR rbx, "name"
    test rax, rax
    jnz .named
    LSTR rax, rdx, "tool"
.named:
    mov rdi, r12
    mov rsi, rax
    mov ecx, 120
    call label
    JGET rbx, "arguments"
    mov [L(40)], rax
%macro PATHKEY 1
    JSTR qword [L(40)], %1
    test rax, rax
    jnz .path
%endmacro
    PATHKEY "path"
    PATHKEY "filePath"
    PATHKEY "file_path"
    PATHKEY "filename"
    jmp .call_end
.path:
    mov rdi, rax
    mov rsi, rdx
    mov edx, 500
    call clean
    cmp qword [i_clean + BUF.len], 0
    je .call_end
    PUTL " for "
    mov rdi, r12
    call safe
.call_end:
    END
.call_next:
    mov rbx, [rbx + JN.next]
    jmp .call
.stopped:
    JSTR r13, "stopReason"
    test rax, rax
    jz .out
    mov r14, rax
    mov r15, rdx
    STREQ r14, r15, "error"
    jnz .ended
    STREQ r14, r15, "aborted"
    jz .out
.ended:
    LINE
    PUTL "Assistant turn ended with "
    mov rdi, r12
    mov rsi, r14
    mov rdx, r15
    call buf_append
    END
    jmp .out
.assistant:
    mov rdi, r13
    call texts
    LSTR rax, rdx, "Assistant: "
    jmp .text_line
.result:
    LINE
    PUTL "Tool "
    JSTR r13, "toolName"
    test rax, rax
    jnz .tool_named
    LSTR rax, rdx, "tool"
.tool_named:
    mov rdi, r12
    mov rsi, rax
    mov ecx, 120
    call label
    JGET r13, "isError"
    mov rdi, rax
    xor esi, esi
    call json_bool
    test eax, eax
    jz .fine
    PUTL " reported an error"
    jmp .result_end
.fine:
    PUTL " returned a result"
.result_end:
    END
    jmp .out
.bash:
    JGET r13, "excludeFromContext"
    mov rdi, rax
    xor esi, esi
    call json_bool
    test eax, eax
    jnz .out
    LINE
    PUTL "Shell command ran"
    JGET r13, "cancelled"
    mov rdi, rax
    xor esi, esi
    call json_bool
    test eax, eax
    jz .code
    PUTL " and was cancelled"
    jmp .truncated
.code:
    JGET r13, "exitCode"
    mov rdi, rax
    call json_i64
    test edx, edx
    jz .truncated
    test rax, rax
    jnz .failed
    PUTL " and succeeded"
    jmp .truncated
.failed:
    mov rbx, rax
    PUTL " and exited with code "
    mov rdi, r12
    mov rsi, rbx
    call buf_i64
.truncated:
    JGET r13, "truncated"
    mov rdi, rax
    xor esi, esi
    call json_bool
    test eax, eax
    jz .saved
    PUTL ". Output was truncated"
.saved:
    JSTR r13, "fullOutputPath"
    test rax, rax
    jz .bash_end
    mov rdi, rax
    mov rsi, rdx
    mov edx, 500
    call clean
    PUTL ". Full output saved at "
    mov rdi, r12
    call safe
.bash_end:
    END
.out:
    LEAVE

; rows: "## heading" and the lines of a range of rows.
; in  rdi = out BUF*, rsi = BUF* of row indices, rdx = first, rcx = end, r8, r9 = heading
; (with its newlines), plus the limit in i_limit
PRIV rows
    ENTER 32
    mov r12, rdi
    mov r13, rsi
    mov r14, rdx
    mov r15, rcx
    cmp r14, r15
    jae .out
    mov rsi, r8
    mov rdx, r9
    call buf_append
.row:
    cmp r14, r15
    jae .out
    mov rax, [r13 + BUF.ptr]
    mov rdi, [rax + r14 * 8]
    inc r14
    call cc_row                     ; rax = message, rdx = entry
    mov rsi, rax
    mov rdi, r12
    mov rcx, [i_limit]
    call describe
    jmp .row
.out:
    LEAVE

section .bss
i_limit:    resq 1
section .text

PRIV previous_section               ; in rdi = out BUF*
    ENTER
    mov r12, rdi
    LSTR rsi, rdx, 10, "## Previous checkpoint", 10
    call buf_append
    mov rdi, r12
    mov rsi, [i_clean + BUF.ptr]
    mov rdx, [i_clean + BUF.len]
    call buf_append
    mov rdi, r12
    mov esi, 10
    call buf_byte
    LEAVE

; strip_head: drop a leading heading and the white space after it
; in  rdi, rsi = text, rdx, rcx = heading     out rax, rdx
PRIV strip_head
    ENTER
    mov r12, rdi
    mov r13, rsi
    mov r14, rcx
    call str_starts
    test eax, eax
    jz .same
    add r12, r14
    sub r13, r14
.same:
    mov rdi, r12
    mov rsi, r13
    call str_trim
    LEAVE

; ci_handoff: the short note for the model and the long one for the user (idle_handoff.rs).
; in  rdi = BUF* of row indices, rsi = cut, rdx, rcx = previous summary or 0, r8 = ARENA*
; out rax, rdx = summary; rcx, r8 = work log
FUNC ci_handoff
    ENTER 64
    mov r12, rdi
    mov r13, rsi
    mov r14, rdx
    mov r15, rcx
    mov [L(0)], r8
    mov qword [i_summary + BUF.len], 0
    mov qword [i_doc + BUF.len], 0
    lea rdi, [i_summary]
    LSTR rsi, rdx, "Carry-forward summary of earlier work:", 10
    call buf_append
    lea rdi, [i_doc]
    LSTR rsi, rdx, "# Work so far", 10, 10
    call buf_append
    mov qword [L(8)], 0             ; had a previous checkpoint
    test r14, r14
    jz .rows
    mov rdi, r14
    mov rsi, r15
    call str_trim
    test rdx, rdx
    jz .rows
    mov qword [L(8)], 1
    ; a checkpoint is Markdown already: its own headings go, so they do not pile up
    mov rdi, rax
    mov rsi, rdx
    LSTR rdx, rcx, "Carry-forward summary of earlier work:"
    call strip_head
    mov rdi, rax
    mov rsi, rdx
    LSTR rdx, rcx, "## Previous checkpoint"
    call strip_head
    mov rdi, rax
    mov rsi, rdx
    mov edx, MESSAGE_LIMIT
    call clean
    lea rdi, [i_summary]
    call previous_section
    lea rdi, [i_doc]
    call previous_section
.rows:
    mov rbx, [r12 + BUF.len]
    shr rbx, 3                      ; all rows
    test rbx, rbx
    jnz .some
    lea rdi, [i_summary]
    LSTR rsi, rdx, "No earlier conversation is available.", 10
    call buf_append
    lea rdi, [i_doc]
    LSTR rsi, rdx, "No earlier conversation is available.", 10
    call buf_append
    jmp .bound
.some:
    mov qword [i_limit], CONCISE_LIMIT
    lea rdi, [i_summary]
    mov rsi, r12
    xor edx, edx
    mov rcx, r13
    LSTR r8, r9, 10, "## Earlier conversation", 10
    call rows
    mov qword [i_limit], MESSAGE_LIMIT
    lea rdi, [i_doc]
    mov rsi, r12
    xor edx, edx
    mov rcx, r13
    LSTR r8, r9, 10, "## Earlier conversation", 10
    call rows
    lea rdi, [i_doc]
    mov rsi, r12
    mov rdx, r13
    mov rcx, rbx
    LSTR r8, r9, 10, "## Recent retained messages", 10
    call rows
.bound:
    lea rdi, [i_summary]
    mov esi, SUMMARY_LIMIT
    call bounded
    lea rdi, [i_doc]
    mov esi, DOCUMENT_LIMIT
    call bounded
    mov rdi, [L(0)]
    lea rsi, [i_summary]
    call buf_dup
    mov [L(16)], rax
    mov [L(24)], rdx
    mov rdi, [L(0)]
    lea rsi, [i_doc]
    call buf_dup
    mov rcx, rax
    mov r8, rdx
    mov rax, [L(16)]
    mov rdx, [L(24)]
    LEAVE

; ci_save: write the work log and name it at the end of the summary.
; in  rdi = STR* summary (replaced), rsi = STR* document, rdx = ARENA*
; out rax = node with the path, or negative
FUNC ci_save
    ENTER 80
    mov r12, rdi
    mov r13, rsi
    mov r14, rdx
    call env_agent_dir
    test rax, rax
    js .out
    mov qword [i_line + BUF.len], 0
    lea rdi, [i_line]
    mov rsi, rax
    call buf_append
    lea rdi, [i_line]
    LSTR rsi, rdx, "/handoffs"
    call buf_append
    mov rdi, [i_line + BUF.ptr]
    mov rsi, [i_line + BUF.len]
    mov edx, 0o700
    call dir_make_all
    test rax, rax
    js .out
    call time_now_ms
    mov rbx, rax
    lea rdi, [L(16)]
    call uuid_v4
    test rax, rax
    js .out
    mov qword [i_note + BUF.len], 0
    lea rax, [i_note]
    lea rcx, [L(16)]
    BFMT rax, "%u-%s.md", rbx, rcx, 36
    lea rax, [i_line]
    BFMT rax, "/%s", qword [i_note + BUF.ptr], qword [i_note + BUF.len]
    mov rdi, [i_line + BUF.ptr]
    mov rsi, [i_line + BUF.len]
    mov rdx, [r13 + STR.ptr]
    mov rcx, [r13 + STR.len]
    mov r8d, 0o600
    call file_create
    test rax, rax
    js .out
    mov qword [i_clean + BUF.len], 0
    lea rdi, [i_clean]
    mov rsi, [r12 + STR.ptr]
    mov rdx, [r12 + STR.len]
    call buf_append
    lea rax, [i_clean]
    BFMT rax, "%c%cLocal work log in the Typo agent directory: handoffs/%s", 10, 10, qword [i_note + BUF.ptr], qword [i_note + BUF.len]
    mov rdi, r14
    lea rsi, [i_clean]
    call buf_dup
    mov [r12 + STR.ptr], rax
    mov [r12 + STR.len], rdx
    mov rdi, r14
    mov rsi, [i_line + BUF.ptr]
    mov rdx, [i_line + BUF.len]
    call json_new_str_copy
.out:
    LEAVE

; ---- the opportunity after a turn ----

; setting_off: is a setting false?  in rdi, rsi = key     out eax = 1
PRIV setting_off
    ENTER
    mov rdx, rsi
    mov rsi, rdi
    mov rdi, [ag_settings]
    call json_get
    mov r12, rax
    mov rdi, rax
    call json_type
    cmp eax, JT_BOOL
    jne .no
    cmp byte [r12 + JN.flag], 0
    jne .no
    mov eax, 1
    LEAVE
.no:
    xor eax, eax
    LEAVE

; lifetime: how long the provider keeps the cache, in ms.  in rdi = model     out rax
PRIV lifetime
    ENTER
    mov r12, rdi
    LSTR rdi, rsi, "PI_CACHE_RETENTION"
    call env_get
    mov r13d, 0                     ; long
    test rax, rax
    jz .field
    mov rdi, rax
    mov rsi, rdx
    STREQ rdi, rsi, "long"
    jz .field
    JGET r12, "compat"
    mov rdi, rax
    LSTR rsi, rdx, "supportsLongCacheRetention"
    call json_get
    mov rdi, rax
    mov esi, 1
    call json_bool
    mov r13d, eax
.field:
    JGET r12, "promptCache"
    mov rbx, rax
    LSTR r14, r15, "short"
    test r13d, r13d
    jz .read
    LSTR r14, r15, "long"
.read:
    mov rdi, rbx
    mov rsi, r14
    mov rdx, r15
    call json_get
    mov rdi, rax
    call json_i64
    test edx, edx
    jz .none
    imul rax, rax, 1000
    LEAVE
.none:
    xor eax, eax
    LEAVE

; ci_arm: called when a run has settled in the terminal: plan an idle compaction
FUNC ci_arm
    ENTER 32
    cmp qword [i_timer], 0
    je .clear
    mov rdi, [i_timer]
    call loop_timer_del
    mov qword [i_timer], 0
.clear:
    mov rdi, [ag_args]
    call args_interactive
    test eax, eax
    jz .out
    cmp byte [ag_auto_compact], 0
    je .out
    LSTR rdi, rsi, "idleCompaction"
    call setting_off
    test eax, eax
    jnz .out
    mov r12, [ag_model]
    test r12, r12
    jz .out
    call sess_file
    test rax, rax
    jle .out
    ; the last entry that is part of the context must be a good reply that used the cache
    call cc_project
    mov rbx, [pj_branch + BUF.len]
    shr rbx, 3
.back:
    test rbx, rbx
    jz .out
    dec rbx
    mov rax, [pj_branch + BUF.ptr]
    mov r13, [rax + rbx * 8]
%macro KIND 1
    mov rdi, r13
    LSTR rsi, rdx, "type"
    LSTR rcx, r8, %1
    call sutil_is
    test eax, eax
    jnz .found
%endmacro
    KIND "compaction"
    KIND "message"
    KIND "context_edit"
    KIND "branch_summary"
    jmp .back
.found:
    JGET r13, "message"
    mov r14, rax                    ; the reply
    JSTR r14, "role"
    mov rdi, rax
    mov rsi, rdx
    STREQ rdi, rsi, "assistant"
    jz .out
    JSTR r14, "stopReason"
    mov rdi, rax
    mov rsi, rdx
    STREQ rdi, rsi, "stop"
    jz .out
    JGET r14, "model"
    mov r15, rax
    JGET r12, "id"
    mov rdi, rax
    mov rsi, r15
    call json_eq
    test eax, eax
    jz .out
    JGET r14, "provider"
    mov r15, rax
    JGET r12, "provider"
    mov rdi, rax
    mov rsi, r15
    call json_eq
    test eax, eax
    jz .out
    JGET r14, "usage"
    mov r15, rax
    xor ebx, ebx
%macro CACHED 1
    JGET r15, %1
    mov rdi, rax
    call json_i64
    test edx, edx
    jz %%no
    test rax, rax
    jle %%no
    mov ebx, 1
%%no:
%endmacro
    CACHED "cacheRead"
    CACHED "cacheWrite"
    test ebx, ebx
    jz .out
    ; with warming only while idle, only a provider that reports its cache is planned for
    JSTR qword [ag_settings], "cacheWarming"
    test rax, rax
    jz .window
    mov rdi, rax
    mov rsi, rdx
    STREQ rdi, rsi, "idle"
    jz .window
    JGET r14, "cacheSeconds"
    test rax, rax
    jz .out
.window:
    JGET r14, "cacheSeconds"
    mov rdi, rax
    call json_i64
    test edx, edx
    jz .catalog
    imul r15, rax, 1000
    jmp .sent
.catalog:
    mov rdi, r12
    call lifetime
    mov r15, rax                    ; ttl
.sent:
    cmp r15, 10000
    jbe .out
    JGET r14, "cacheSentAt"
    mov rdi, rax
    call json_i64
    test edx, edx
    jnz .have_sent
    JGET r14, "timestamp"
    mov rdi, rax
    call json_i64
    test edx, edx
    jz .out
.have_sent:
    mov rbx, rax                    ; sent
    ; due after nine tenths of the lifetime, and at least ten seconds before it ends
    imul rax, r15, 9
    xor edx, edx
    mov ecx, 10
    div rcx
    lea rcx, [r15 - 10000]
    cmp rax, rcx
    cmova rax, rcx
    mov ecx, 1
    test rax, rax
    cmovz rax, rcx
    add rax, rbx                    ; due
    mov r13, rax
    add rbx, r15                    ; expires
    mov [i_expires], rbx
    call time_now_ms
    mov r14, rax
    lea rcx, [rbx - 10000]
    cmp r14, rcx
    jg .out
    ; and the user has been quiet for a minute
    lea rax, [r14 + 60000]
    cmp rax, r13
    cmovl rax, r13
    sub rax, r14
    mov r15, rax
    call sess_leaf
    test rax, rax
    jz .out
    mov qword [i_leaf + BUF.len], 0
    mov rsi, rax
    lea rdi, [i_leaf]
    call json_write
    mov rdi, r15
    lea rsi, [idle]
    xor edx, edx
    call loop_timer_add
    test rax, rax
    js .out
    mov [i_timer], rax
.out:
    LEAVE

; idle: the timer: compact when nothing happened since the plan
PRIV idle
    ENTER
    mov qword [i_timer], 0
    call agent_busy
    test eax, eax
    jnz .out
    call cc_busy
    test eax, eax
    jnz .out
    call time_now_ms
    mov rcx, [i_expires]
    sub rcx, 10000
    cmp rax, rcx
    jg .out
    call sess_leaf
    test rax, rax
    jz .out
    mov r12, rax
    mov qword [i_note + BUF.len], 0
    lea rdi, [i_note]
    mov rsi, r12
    call json_write
    mov rdi, [i_note + BUF.ptr]
    mov rsi, [i_note + BUF.len]
    mov rdx, [i_leaf + BUF.ptr]
    mov rcx, [i_leaf + BUF.len]
    call str_eq
    test eax, eax
    jz .out
    call pol_over_limit
    test eax, eax
    jnz .out
    mov qword [cc_will], 0
    LSTR rdi, rsi, "idle"
    xor edx, edx
    xor ecx, ecx
    xor r8d, r8d
    xor r9d, r9d
    call cc_start
.out:
    LEAVE
