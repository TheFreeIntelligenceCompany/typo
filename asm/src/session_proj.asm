; What a session says: the messages the model sees (session_message.rs), the statistics of
; get_session_stats and the list of messages a fork may start from.
%include "inc/typo.inc"
%include "src/session.inc"
API sproj_sources

section .text

; sproj_user_text: the text of a message's content: a string, or the text of its text parts.
; in  rdi = message node or 0, rsi = BUF*
FUNC sproj_user_text
    push rbx
    push r12
    sub rsp, 8
    mov r12, rsi
    JGET rdi, "content"
    test rax, rax
    jz .out
    cmp byte [rax + JN.type], JT_STR
    jne .parts
    mov rdi, r12
    mov rsi, [rax + JN.ptr]
    mov rdx, [rax + JN.len]
    call buf_append
    jmp .out
.parts:
    mov rdi, rax
    call json_first
    mov rbx, rax
.part:
    test rbx, rbx
    jz .out
    mov rdi, rbx
    LSTR rsi, rdx, "text"
    call sutil_type_is
    test eax, eax
    jz .step
    JSTR rbx, "text"
    test rax, rax
    jz .step
    mov rdi, r12
    mov rsi, rax
    call buf_append
.step:
    mov rbx, [rbx + JN.next]
    jmp .part
.out:
    add rsp, 8
    pop r12
    pop rbx
    ret

; copy_field: copy a member under the same name when the source has it.
; in  rdi = ARENA*, rsi = target object, rdx = source object, rcx, r8 = key (static text)
PRIV copy_field
    ENTER
    mov rbx, rdi
    mov r12, rsi
    mov r13, rcx
    mov r14, r8
    mov rdi, rdx
    mov rsi, rcx
    mov rdx, r8
    call json_get
    test rax, rax
    jz .out
    mov rdi, rbx
    mov rsi, rax
    call json_clone
    mov r8, rax
    mov rdi, rbx
    mov rsi, r12
    mov rdx, r13
    mov rcx, r14
    call json_set
.out:
    LEAVE

%macro COPY 1                       ; rbx = arena, r12 = target, r13 = source
    mov rdi, rbx
    mov rsi, r12
    mov rdx, r13
    LSTR rcx, r8, %1
    call copy_field
%endmacro

%macro SETTEXT 2                    ; rbx = arena, r12 = target
    mov rdi, rbx
    mov rsi, r12
    LSTR r8, r9, %2
    LSTR rdx, rcx, %1
    call json_set_str
%endmacro

; sproj_context: the messages the model sees.
; in  rdi = ARENA* for the result, rsi = BUF* of entry pointers, leaf first
; out rax = array node
section .bss
alignb 8
sproj_sources: resq 1               ; BUF* that gets one entry pointer per message, or 0
section .text

PRIV context
    ENTER 128
    %define .list   L(0)            ; BUF of entry pointers, root first, after compaction
    %define .edits  L(24)           ; object: entry id -> replacement
    %define .result L(32)
    %define .path   L(40)
    %define .count  L(48)
    %define .check  L(56)           ; index of the checkpoint
    %define .first  L(64)
    %define .i      L(72)
    %define .repl   L(80)
    %define .entry  L(88)
    mov rbx, rdi
    mov rax, [rsi + BUF.ptr]
    mov [.path], rax
    mov rax, [rsi + BUF.len]
    shr rax, 3
    mov [.count], rax
    xor eax, eax
    mov [.list], rax
    mov [.list + 8], rax
    mov [.list + 16], rax
    ; path[i] in root order is at .path[count - 1 - i]
    xor r14d, r14d                  ; leaf-first position of the last compaction
.find:
    cmp r14, [.count]
    jae .all
    mov rax, [.path]
    mov rdi, [rax + r14 * 8]
    LSTR rsi, rdx, "compaction"
    call sutil_type_is
    test eax, eax
    jnz .compaction
    inc r14
    jmp .find
.compaction:
    mov rax, [.path]
    mov r15, [rax + r14 * 8]
    mov [.check], r14
    mov [.entry], r15
    call .push_r15
    ; the first kept entry, searched from the root
    JGET r15, "firstKeptEntryId"
    mov r12, rax
    mov r13, [.count]
    dec r13
.seek:
    cmp r13, [.check]
    jle .kept                       ; not found: nothing before the checkpoint
    mov rax, [.path]
    mov r15, [rax + r13 * 8]
    JGET r15, "id"
    mov rdi, rax
    mov rsi, r12
    mov rax, rdi
    or rax, rsi
    jz .found_first
    test rdi, rdi
    jz .seek_next
    test rsi, rsi
    jz .seek_next
    call json_eq
    test eax, eax
    jnz .found_first
.seek_next:
    dec r13
    jmp .seek
.found_first:
.keep:
    cmp r13, [.check]
    jle .kept
    mov rax, [.path]
    mov r15, [rax + r13 * 8]
    JGET r15, "message"
    mov rdi, rax
    LSTR rsi, rdx, "role"
    LSTR rcx, r8, "system"
    call sutil_is
    test eax, eax
    jnz .keep_next
    call .push_r15
.keep_next:
    dec r13
    jmp .keep
.kept:
    mov r13, [.check]
.after:
    test r13, r13
    jz .listed
    dec r13
    mov rax, [.path]
    mov r15, [rax + r13 * 8]
    call .push_r15
    jmp .after
.all:
    mov r13, [.count]
    jmp .after
.listed:
    mov rdi, rbx
    call json_new_obj
    mov [.edits], rax
    xor r14d, r14d
.edit:
    cmp r14, [.list + BUF.len]
    jae .project
    mov rax, [.list + BUF.ptr]
    mov r15, [rax + r14]
    add r14, 8
    mov rdi, r15
    LSTR rsi, rdx, "context_edit"
    call sutil_type_is
    test eax, eax
    jz .edit
    JSTR r15, "targetId"
    test rax, rax
    jz .edit
    mov r12, rax
    mov r13, rdx
    JGET r15, "replacement"
    test rax, rax
    jz .edit_null
    mov rdi, rbx
    mov rsi, rax
    call json_clone
    jmp .edit_put
.edit_null:
    mov rdi, rbx
    call json_new_null
.edit_put:
    mov r8, rax
    mov rdi, rbx
    mov rsi, [.edits]
    mov rdx, r12
    mov rcx, r13
    call json_set
    jmp .edit
.project:
    mov rdi, rbx
    call json_new_arr
    mov [.result], rax
    mov qword [.i], 0
.message:
    mov rax, [.i]
    cmp rax, [.list + BUF.len]
    jae .done
    mov rcx, [.list + BUF.ptr]
    mov r15, [rcx + rax]
    mov [.entry], r15
    add qword [.i], 8
    mov qword [.repl], 0
    JSTR r15, "id"
    test rax, rax
    jz .shape
    mov rdi, [.edits]
    mov rsi, rax
    call json_get
    mov [.repl], rax
    test rax, rax
    jz .shape
    cmp byte [rax + JN.type], JT_NULL
    je .message
.shape:
    mov r13, [.entry]
    mov rdi, r13
    LSTR rsi, rdx, "message"
    call sutil_type_is
    test eax, eax
    jz .not_message
    JGET r13, "message"
    test rax, rax
    jz .null_message
    mov rdi, rbx
    mov rsi, rax
    call json_clone
    mov r12, rax
    JGET r12, "content"
    test rax, rax
    jz .fill
    cmp byte [rax + JN.type], JT_NULL
    jne .edit_apply
.fill:
    JSTR r12, "role"
    test rax, rax
    jz .edit_apply
    mov r14, rax
    mov r15, rdx
    STREQ r14, r15, "system"
    jz .fill_list
    SETTEXT "content", ""
    jmp .edit_apply
.fill_list:
    STREQ r14, r15, "user"
    jnz .empty_list
    STREQ r14, r15, "assistant"
    jnz .empty_list
    STREQ r14, r15, "toolResult"
    jz .edit_apply
.empty_list:
    mov rdi, rbx
    call json_new_arr
    mov r8, rax
    mov rdi, rbx
    mov rsi, r12
    LSTR rdx, rcx, "content"
    call json_set
    jmp .edit_apply
.null_message:
    mov rdi, rbx
    call json_new_null
    mov r12, rax
    jmp .edit_apply
.not_message:
    mov rdi, r13
    LSTR rsi, rdx, "custom_message"
    call sutil_type_is
    test eax, eax
    jz .not_custom
    mov rdi, rbx
    call json_new_obj
    mov r12, rax
    SETTEXT "role", "custom"
    JGET r13, "content"
    test rax, rax
    jz .custom_empty
    cmp byte [rax + JN.type], JT_NULL
    je .custom_empty
    mov rdi, rbx
    mov rsi, rax
    call json_clone
    jmp .custom_content
.custom_empty:
    mov rdi, rbx
    call json_new_arr
.custom_content:
    mov r8, rax
    mov rdi, rbx
    mov rsi, r12
    LSTR rdx, rcx, "content"
    call json_set
    COPY "customType"
    COPY "display"
    COPY "details"
    jmp .stamp
.not_custom:
    mov rdi, r13
    LSTR rsi, rdx, "compaction"
    call sutil_type_is
    test eax, eax
    jz .not_compaction
    cmp qword [.i], 8
    jne .message                    ; only the first entry of the context
    JGET r13, "systemMessage"
    mov r14, rax
    mov rdi, rax
    LSTR rsi, rdx, "role"
    LSTR rcx, r8, "system"
    call sutil_is
    test eax, eax
    jz .summary
    mov rdi, rbx
    mov rsi, r14
    call json_clone
    mov rsi, rax
    mov rdi, [.result]
    call json_push
    call .source
.summary:
    mov rdi, rbx
    call json_new_obj
    mov r12, rax
    SETTEXT "role", "compactionSummary"
    mov rdi, rbx
    mov rsi, r12
    mov rdx, r13
    LSTR rcx, r8, "summary"
    call copy_or_null
    COPY "tokensBefore"
    jmp .stamp
.not_compaction:
    mov rdi, r13
    LSTR rsi, rdx, "branch_summary"
    call sutil_type_is
    test eax, eax
    jz .message
    JSTR r13, "summary"
    test rax, rax
    jz .message
    test rdx, rdx
    jz .message
    mov rdi, rbx
    call json_new_obj
    mov r12, rax
    SETTEXT "role", "branchSummary"
    COPY "summary"
    COPY "fromId"
.stamp:
    ; these carry the entry's time
    JSTR r13, "timestamp"
    test rax, rax
    jz .no_time
    mov rdi, rax
    mov rsi, rdx
    call sstore_timestamp_parse
    test edx, edx
    jz .no_time
    mov rdi, rbx
    mov rsi, rax
    call json_new_i64
    jmp .put_time
.no_time:
    mov rdi, rbx
    call json_new_null
.put_time:
    mov r8, rax
    mov rdi, rbx
    mov rsi, r12
    LSTR rdx, rcx, "timestamp"
    call json_set
.edit_apply:
    cmp qword [.repl], 0
    je .push
    JSTR r12, "role"
    test rax, rax
    jz .push
    mov r14, rax
    mov r15, rdx
    xor r13d, r13d                  ; 1: a string replacement becomes a text block
    STREQ r14, r15, "user"
    jnz .replace
    STREQ r14, r15, "custom"
    jnz .replace
    mov r13d, 1
    STREQ r14, r15, "assistant"
    jnz .replace
    STREQ r14, r15, "toolResult"
    jz .push
.replace:
    JGET qword [.repl], "content"
    test rax, rax
    jz .push
    mov r14, rax
    test r13d, r13d
    jz .as_is
    cmp byte [rax + JN.type], JT_STR
    jne .as_is
    mov rdi, rbx
    call json_new_obj
    mov r13, rax
    mov rdi, rbx
    mov rsi, rax
    LSTR r8, r9, "text"
    LSTR rdx, rcx, "type"
    call json_set_str
    mov rdi, rbx
    mov rsi, r13
    mov r8, [r14 + JN.ptr]
    mov r9, [r14 + JN.len]
    LSTR rdx, rcx, "text"
    call json_set_str
    mov rdi, rbx
    call json_new_arr
    mov r14, rax
    mov rdi, rax
    mov rsi, r13
    call json_push
    jmp .set_content
.as_is:
    mov rdi, rbx
    mov rsi, r14
    call json_clone
    mov r14, rax
.set_content:
    mov rdi, rbx
    mov rsi, r12
    mov r8, r14
    LSTR rdx, rcx, "content"
    call json_set
.push:
    mov rdi, [.result]
    mov rsi, r12
    call json_push
    call .source
    jmp .message
.done:
    lea rdi, [.list]
    call buf_free
    mov rax, [.result]
    LEAVE
; note which entry the message just pushed came from, for whoever asked
.source:
    mov rdi, [sproj_sources]
    test rdi, rdi
    jz .noted
    sub rsp, 8
    lea rsi, [.entry]
    mov edx, 8
    call buf_append
    add rsp, 8
.noted:
    ret

.push_r15:
    sub rsp, 24
    mov [rsp], r15
    lea rdi, [rbp - __frame + 0]
    mov rsi, rsp
    mov edx, 8
    call buf_append
    add rsp, 24
    ret
%undef .list
%undef .edits
%undef .result
%undef .path
%undef .count
%undef .check
%undef .first
%undef .i
%undef .repl
%undef .entry

; copy_or_null: as copy_field, but a missing member becomes null.
PRIV copy_or_null
    ENTER
    mov rbx, rdi
    mov r12, rsi
    mov r13, rcx
    mov r14, r8
    mov rdi, rdx
    mov rsi, rcx
    mov rdx, r8
    call json_get
    test rax, rax
    jz .null
    mov rdi, rbx
    mov rsi, rax
    call json_clone
    jmp .put
.null:
    mov rdi, rbx
    call json_new_null
.put:
    mov r8, rax
    mov rdi, rbx
    mov rsi, r12
    mov rdx, r13
    mov rcx, r14
    call json_set
    LEAVE

; leaf_path: entries of the current branch, leaf first.  in rdi = BUF* (zeroed)
PRIV leaf_path
    mov rdx, rdi
    mov rdi, [g_sess]
    mov rsi, [rdi + SESS.leaf]
    jmp sstore_path

; sess_context: in rdi = ARENA*      out rax = array node of the messages the model sees
FUNC sess_context
    ENTER 32
    mov rbx, rdi
    xor eax, eax
    mov [L(0)], rax
    mov [L(8)], rax
    mov [L(16)], rax
    lea rdi, [L(0)]
    call leaf_path
    mov rdi, rbx
    lea rsi, [L(0)]
    call context
    mov r12, rax
    lea rdi, [L(0)]
    call buf_free
    mov rax, r12
    LEAVE

; sess_branch: in rdi = ARENA*       out rax = array node, root to leaf
FUNC sess_branch
    ENTER 32
    mov rbx, rdi
    xor eax, eax
    mov [L(0)], rax
    mov [L(8)], rax
    mov [L(16)], rax
    lea rdi, [L(0)]
    call leaf_path
    mov rdi, rbx
    call json_new_arr
    mov r12, rax
    mov r13, [L(BUF.len)]
.next:
    test r13, r13
    jz .done
    sub r13, 8
    mov rax, [L(BUF.ptr)]
    mov rdi, rbx
    mov rsi, [rax + r13]
    call json_clone
    mov rdi, r12
    mov rsi, rax
    call json_push
    jmp .next
.done:
    lea rdi, [L(0)]
    call buf_free
    mov rax, r12
    LEAVE

; sess_fork_messages: what a fork may start from.
; in  rdi = ARENA*      out rax = array of {entryId, text}
FUNC sess_fork_messages
    ENTER 32
    mov rbx, rdi
    call json_new_arr
    mov r12, rax
    xor eax, eax
    mov [L(0)], rax
    mov [L(8)], rax
    mov [L(16)], rax
    mov rax, [g_sess]
    mov rdi, [rax + SESS.entries]
    call json_first
    mov r13, rax
.next:
    test r13, r13
    jz .done
    mov rdi, r13
    LSTR rsi, rdx, "message"
    call sutil_type_is
    test eax, eax
    jz .step
    JGET r13, "message"
    mov r14, rax
    mov rdi, rax
    LSTR rsi, rdx, "role"
    LSTR rcx, r8, "user"
    call sutil_is
    test eax, eax
    jz .step
    JSTR r13, "id"
    test rax, rax
    jz .step
    mov qword [L(BUF.len)], 0
    mov rdi, r14
    lea rsi, [L(0)]
    call sproj_user_text
    cmp qword [L(BUF.len)], 0
    je .step
    mov rdi, rbx
    call json_new_obj
    mov r15, rax
    JGET r13, "id"
    mov rdi, rbx
    mov rsi, rax
    call json_clone
    mov r8, rax
    mov rdi, rbx
    mov rsi, r15
    LSTR rdx, rcx, "entryId"
    call json_set
    mov rdi, rbx
    lea rsi, [L(0)]
    call buf_dup
    mov r8, rax
    mov r9, rdx
    mov rdi, rbx
    mov rsi, r15
    LSTR rdx, rcx, "text"
    call json_set_str
    mov rdi, r12
    mov rsi, r15
    call json_push
.step:
    mov r13, [r13 + JN.next]
    jmp .next
.done:
    lea rdi, [L(0)]
    call buf_free
    mov rax, r12
    LEAVE

; ---- statistics ----

; usage_field: a count as an unsigned number.  in rdi = usage, rsi, rdx = key  out rax
PRIV usage_count
    sub rsp, 8
    call json_get
    mov rdi, rax
    call json_i64
    test edx, edx
    jz .zero
    test rax, rax
    jns .out
.zero:
    xor eax, eax
.out:
    add rsp, 8
    ret

; sess_stats: in rdi = ARENA*    out rax = node as get_session_stats (no contextUsage)
FUNC sess_stats
    ENTER 128
    %define .n(i)   L(8 * i)        ; total, user, assistant, calls, results
    %define .t(i)   L(48 + 8 * i)   ; input, output, cacheRead, cacheWrite
    %define .cost   L(80)
    %define .result L(88)
    mov rbx, rdi
    xor eax, eax
    mov ecx, 12
    lea rdi, [L(0)]
    rep stosq
    mov rax, [g_sess]
    mov rdi, [rax + SESS.entries]
    call json_first
    mov r12, rax
.entry:
    test r12, r12
    jz .report
    mov rdi, r12
    LSTR rsi, rdx, "message"
    call sutil_type_is
    test eax, eax
    jz .other
    JGET r12, "message"
    mov r13, rax
    inc qword [.n(0)]
    mov rdi, rax
    LSTR rsi, rdx, "role"
    call sutil_get_str
    mov r14, rax
    mov r15, rdx
    STREQ r14, r15, "user"
    jz .assistant
    inc qword [.n(1)]
    jmp .step
.assistant:
    STREQ r14, r15, "assistant"
    jz .result_role
    inc qword [.n(2)]
    JGET r13, "content"
    test rax, rax
    jz .message_usage
    mov rdi, rax
    call json_first
    mov r14, rax
.block:
    test r14, r14
    jz .message_usage
    mov rdi, r14
    LSTR rsi, rdx, "toolCall"
    call sutil_type_is
    add [.n(3)], rax
    mov r14, [r14 + JN.next]
    jmp .block
.result_role:
    STREQ r14, r15, "toolResult"
    jz .step
    inc qword [.n(4)]
.message_usage:
    JGET r13, "usage"
    mov r13, rax
    jmp .usage
.other:
    mov rdi, r12
    LSTR rsi, rdx, "usage"
    call sutil_type_is
    test eax, eax
    jnz .entry_usage
    mov rdi, r12
    LSTR rsi, rdx, "branch_summary"
    call sutil_type_is
    test eax, eax
    jnz .entry_usage
    mov rdi, r12
    LSTR rsi, rdx, "compaction"
    call sutil_type_is
    test eax, eax
    jz .step
.entry_usage:
    JGET r12, "usage"
    mov r13, rax
.usage:
    test r13, r13
    jz .step
%macro TOKENS 2
    mov rdi, r13
    LSTR rsi, rdx, %1
    call usage_count
    add [.t(%2)], rax
    jnc %%ok
    mov qword [.t(%2)], -1
%%ok:
%endmacro
    TOKENS "input", 0
    TOKENS "output", 1
    TOKENS "cacheRead", 2
    TOKENS "cacheWrite", 3
    JGET r13, "cost"
    mov rdi, rax
    LSTR rsi, rdx, "total"
    call json_get
    mov rdi, rax
    call json_f64
    test eax, eax
    jz .step
    addsd xmm0, [.cost]
    movsd [.cost], xmm0
.step:
    mov r12, [r12 + JN.next]
    jmp .entry
.report:
    mov rdi, rbx
    call json_new_obj
    mov [.result], rax
    call sess_id
    mov r8, rax
    mov r9, rdx
    mov rdi, rbx
    mov rsi, [.result]
    LSTR rdx, rcx, "sessionId"
    call json_set_str
%macro PUT 3                        ; object, key, value
    mov rdi, rbx
    mov rsi, %1
    mov r8, %3
    LSTR rdx, rcx, %2
    call json_set_i64
%endmacro
    PUT [.result], "totalMessages", [.n(0)]
    PUT [.result], "userMessages", [.n(1)]
    PUT [.result], "assistantMessages", [.n(2)]
    PUT [.result], "toolCalls", [.n(3)]
    PUT [.result], "toolResults", [.n(4)]
    mov rdi, rbx
    call json_new_obj
    mov r12, rax
    PUT r12, "input", [.t(0)]
    PUT r12, "output", [.t(1)]
    PUT r12, "cacheRead", [.t(2)]
    PUT r12, "cacheWrite", [.t(3)]
    mov r13, [.t(0)]
    add r13, [.t(1)]
    jc .saturate
    add r13, [.t(2)]
    jc .saturate
    add r13, [.t(3)]
    jnc .total
.saturate:
    mov r13, -1
.total:
    PUT r12, "total", r13
    mov rdi, rbx
    mov rsi, [.result]
    mov r8, r12
    LSTR rdx, rcx, "tokens"
    call json_set
    mov rdi, rbx
    movsd xmm0, [.cost]
    call json_new_f64
    mov r8, rax
    mov rdi, rbx
    mov rsi, [.result]
    LSTR rdx, rcx, "cost"
    call json_set
    call sess_file
    test rax, rax
    jz .done
    mov r8, rax
    mov r9, rdx
    mov rdi, rbx
    mov rsi, [.result]
    LSTR rdx, rcx, "sessionFile"
    call json_set_str
.done:
    mov rax, [.result]
    LEAVE
%undef .n
%undef .t
%undef .cost
%undef .result
