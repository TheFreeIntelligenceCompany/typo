; Compaction (compaction.rs checkpoint and summaries, compact_with in agent.rs): find where to
; cut, ask the model for a summary of what goes, append the checkpoint to the session. The plan
; is made at once; only the requests for the summaries are spread over the event loop.
%include "src/context.inc"
%include "src/agent.inc"
API ag_wire, pj_branch, sutil_is, cc_reason_is

struc ROW
    .msg   resq 1                   ; projected message
    .entry resq 1                   ; index of its entry in the branch
endstruc

section .rodata
EMBED system_txt, "../assets/compaction/system.txt"
EMBED summary_txt, "../assets/compaction/summary.txt"
EMBED update_txt, "../assets/compaction/update.txt"
EMBED prefix_txt, "../assets/compaction/prefix.txt"

section .bss
alignb 8
cc_running:  resq 1
cc_aborted:  resq 1
cc_started:  resq 1
cc_will:     resq 1                 ; a retry of the failed request follows
cc_reason:   resb STR_size
cc_cb:       resq 1
cc_cbctx:    resq 1
cc_result:   resq 1
cc_handle:   resq 1
cc_timer:    resq 1
cc_attempt:  resq 1
cc_phase:    resq 1                 ; 0 history, 1 turn prefix
cc_hold:     resq 1
cc_limit:    resq 1
cc_usage:    resq 1                 ; node
; the plan
p_hist:      resb STR_size          ; prompt for the history, length 0: nothing to summarise
p_pref:      resb STR_size          ; prompt for the start of a split turn
p_summary:   resb STR_size          ; the summary so far
p_kept:      resb STR_size          ; id of the first entry that stays
p_before:    resq 1
p_reserve:   resq 1
p_read:      resq 1                 ; array of paths
p_modified:  resq 1
p_doc:       resb STR_size          ; idle: the work log
cc_error:    resb BUF_size          ; why the last compaction failed
cc_req:      resb PROVREQ_size
cc_auth:     resb AUTH_size
cc_arena:    resb ARENA_size        ; the plan and the result
cc_rarena:   resb ARENA_size        ; one request
; the projection of the session, rebuilt by cc_project
pj_arena:    resb ARENA_size
pj_branch:   resb BUF_size          ; entry nodes, root first
pj_rows:     resb BUF_size          ; ROW
pj_src:      resb BUF_size          ; entry pointers as the session gives them
t_a:         resb BUF_size
t_b:         resb BUF_size
t_c:         resb BUF_size

section .text

%macro QGET 2                       ; reg = qword index %2 of BUF %1
    mov rax, [%1 + BUF.ptr]
    mov rax, [rax + %2 * 8]
%endmacro
%macro QPUSH 2                      ; append qword %2 to BUF %1
    sub rsp, 16
    mov rax, %2
    mov [rsp], rax
    lea rdi, [%1]
    mov rsi, rsp
    mov edx, 8
    call buf_append
    add rsp, 16
%endmacro

; type_is: in rdi = node, rsi, rdx = text   out eax = 1 when its "type" is the text
PRIV type_is
    ENTER
    mov r12, rsi
    mov r13, rdx
    JSTR rdi, "type"
    mov rdi, rax
    mov rsi, rdx
    mov rdx, r12
    mov rcx, r13
    call str_eq
    LEAVE

%macro TYPE_IS 2                    ; ZF clear when the node's type is %2
    mov rdi, %1
    LSTR rsi, rdx, %2
    call type_is
    test eax, eax
%endmacro

; role_of: in rdi = message   out eax = 1 user, 2 assistant, 3 toolResult, 4 system,
; 5 custom, 6 bashExecution, 7 branchSummary, 8 compactionSummary, 0 other
PRIV role_of
    ENTER
    JSTR rdi, "role"
    mov r12, rax
    mov r13, rdx
    xor eax, eax
    test r12, r12
    jz .out
%assign i 1
%macro ROLE 1
    STREQ r12, r13, %1
    mov eax, i
    jnz .out
%assign i i+1
%endmacro
    ROLE "user"
    ROLE "assistant"
    ROLE "toolResult"
    ROLE "system"
    ROLE "custom"
    ROLE "bashExecution"
    ROLE "branchSummary"
    ROLE "compactionSummary"
    xor eax, eax
.out:
    LEAVE

; cc_project: the branch and the messages it projects to, each with the entry it came from.
; out rax = number of rows
FUNC cc_project
    ENTER 16
    lea rdi, [pj_arena]
    call arena_reset
    mov qword [pj_branch + BUF.len], 0
    mov qword [pj_rows + BUF.len], 0
    mov qword [pj_src + BUF.len], 0
    lea rdi, [pj_arena]
    call sess_branch
    mov rdi, rax
    call json_first
    mov rbx, rax
.entry:
    test rbx, rbx
    jz .project
    QPUSH pj_branch, rbx
    mov rbx, [rbx + JN.next]
    jmp .entry
.project:
    lea rax, [pj_src]
    mov [sproj_sources], rax
    lea rdi, [pj_arena]
    call sess_context
    mov qword [sproj_sources], 0
    mov r15, [pj_branch + BUF.len]
    shr r15, 3                      ; entries
    mov rdi, rax
    call json_first
    mov rbx, rax
    xor r14d, r14d                  ; row
    xor r13d, r13d                  ; where the last source was found
.row:
    test rbx, rbx
    jz .done
    mov rax, r14
    shl rax, 3
    cmp rax, [pj_src + BUF.len]
    jae .done
    QGET pj_src, r14
    JSTR rax, "id"
    mov [L(0)], rax
    mov [L(8)], rdx
    ; sources are in branch order, but for the checkpoint that comes first
    xor r12d, r12d                  ; tried
.find:
    cmp r12, r15
    jae .found
    cmp r13, r15
    jb .at
    xor r13d, r13d
.at:
    QGET pj_branch, r13
    JSTR rax, "id"
    mov rdi, rax
    mov rsi, rdx
    mov rdx, [L(0)]
    mov rcx, [L(8)]
    call str_eq
    test eax, eax
    jnz .found
    inc r13
    inc r12
    jmp .find
.found:
    mov [L(0)], rbx
    mov [L(8)], r13
    lea rdi, [pj_rows]
    lea rsi, [L(0)]
    mov edx, ROW_size
    call buf_append
    inc r14
    mov rbx, [rbx + JN.next]
    jmp .row
.done:
    mov rax, [pj_rows + BUF.len]
    shr rax, 4
    LEAVE

; row: in rdi = index   out rax = message, rdx = index of its entry
PRIV row
    shl rdi, 4
    add rdi, [pj_rows + BUF.ptr]
    mov rax, [rdi + ROW.msg]
    mov rdx, [rdi + ROW.entry]
    ret

PRIV entry_at
    QGET pj_branch, rdi
    ret

; cc_row: in rdi = row index   out rax = message, rdx = its entry
FUNC cc_row
    call row
    mov rdi, rdx
    mov rdx, rax
    call entry_at
    xchg rax, rdx
    ret

; usage_total: context tokens a reply reports.  in rdi = message   out rax
PRIV usage_total
    ENTER
    JGET rdi, "usage"
    mov r12, rax
    JGET r12, "totalTokens"
    mov rdi, rax
    call json_i64
    test edx, edx
    jz .sum
    test rax, rax
    jg .out
.sum:
    xor r13d, r13d
%macro PART 1
    JGET r12, %1
    mov rdi, rax
    call json_i64
    test edx, edx
    jz %%skip
    add r13, rax
%%skip:
%endmacro
    PART "input"
    PART "output"
    PART "cacheRead"
    PART "cacheWrite"
    mov rax, r13
.out:
    LEAVE

; cc_tokens: what the context of the projection weighs (projected_usage).  cc_project first.
; out rax = tokens, rdx = flags: 1 no reply since the last checkpoint, 2 the figure comes
; from before it
FUNC cc_tokens
    ENTER 64
    ; the last entry that changed what is sent, and the last checkpoint
    mov qword [L(0)], -1            ; invalidated at
    mov qword [L(8)], -1            ; compaction at
    mov r15, [pj_branch + BUF.len]
    shr r15, 3
    xor ebx, ebx
.scan:
    cmp rbx, r15
    jae .latest
    mov rdi, rbx
    call entry_at
    mov r12, rax
    TYPE_IS r12, "compaction"
    jz .edit
    mov [L(8)], rbx
    mov [L(0)], rbx
    jmp .scan_next
.edit:
    TYPE_IS r12, "context_edit"
    jz .scan_next
    mov [L(0)], rbx
.scan_next:
    inc rbx
    jmp .scan
.latest:
    mov r14, [pj_rows + BUF.len]
    shr r14, 4                      ; rows
    mov rbx, r14
    mov qword [L(16)], -1           ; row of the latest reply with usage
    mov qword [L(24)], 0            ; its usage
.back:
    test rbx, rbx
    jz .flags
    dec rbx
    mov rdi, rbx
    call row
    mov r12, rax
    mov rdi, rax
    call role_of
    cmp eax, 2
    jne .back
    JSTR r12, "stopReason"
    mov r13, rax
    mov [L(32)], rdx
    test rax, rax
    jz .usable
    STREQ r13, [L(32)], "aborted"
    jnz .back
    STREQ r13, [L(32)], "error"
    jnz .back
.usable:
    mov rdi, r12
    call usage_total
    test rax, rax
    jle .back
    mov [L(16)], rbx
    mov [L(24)], rax
.flags:
    mov qword [L(40)], 0
    mov rax, [L(16)]
    mov rcx, [L(8)]
    cmp rcx, -1
    je .count
    mov qword [L(40)], 1            ; no source: awaiting
    cmp rax, -1
    je .count
    mov rdi, rax
    call row
    cmp rdx, [L(8)]
    jg .fresh
    mov qword [L(40)], 3
    jmp .count
.fresh:
    mov qword [L(40)], 0
.count:
    mov rax, [L(16)]
    cmp rax, -1
    je .estimate
    mov rdi, rax
    call row
    cmp rdx, [L(0)]
    jle .estimate
    mov r13, [L(24)]                ; the provider's figure, and what came after
    mov rbx, [L(16)]
    inc rbx
.after:
    cmp rbx, r14
    jae .done
    mov rdi, rbx
    call row
    mov rdi, rax
    call cb_msg_tokens
    add r13, rax
    inc rbx
    jmp .after
.estimate:
    xor r13d, r13d
    xor ebx, ebx
    xor r12d, r12d                  ; system tokens
.each:
    cmp rbx, r14
    jae .system
    mov rdi, rbx
    call row
    mov r15, rax
    mov rdi, rax
    call role_of
    mov [L(48)], rax
    mov rdi, r15
    call cb_msg_tokens
    cmp qword [L(48)], 4
    jne .plain
    add r12, rax
    jmp .each_next
.plain:
    add r13, rax
.each_next:
    inc rbx
    jmp .each
.system:
    add r13, r12
.done:
    mov rax, r13
    mov rdx, [L(40)]
    LEAVE

; ---- the conversation as text ----

; text_of: the texts (or thoughts) of a message.  in rdi = message, rsi = BUF*, rdx, rcx =
; block type, r8, r9 = member.  A string content counts as text.
PRIV text_of
    ENTER 32
    mov r12, rsi
    mov [L(0)], rdx
    mov [L(8)], rcx
    mov [L(16)], r8
    mov [L(24)], r9
    JGET rdi, "content"
    mov r13, rax
    mov rdi, rax
    call json_str
    test rax, rax
    jz .blocks
    mov rsi, [L(8)]
    cmp rsi, 4                      ; only "text" takes a plain string
    jne .out
    mov rsi, rax
    mov rdi, r12
    call buf_append
    jmp .out
.blocks:
    mov rdi, r13
    call json_first
    mov rbx, rax
.block:
    test rbx, rbx
    jz .out
    JSTR rbx, "type"
    mov rdi, rax
    mov rsi, rdx
    mov rdx, [L(0)]
    mov rcx, [L(8)]
    call str_eq
    test eax, eax
    jz .next
    mov rdi, rbx
    mov rsi, [L(16)]
    mov rdx, [L(24)]
    call json_get_str
    test rax, rax
    jz .next
    mov rdi, r12
    mov rsi, rax
    call buf_append
.next:
    mov rbx, [rbx + JN.next]
    jmp .block
.out:
    LEAVE

; add_part: "[label]: text" after a blank line.  in rdi = BUF*, rsi, rdx = label,
; rcx, r8 = text
PRIV add_part
    ENTER
    mov r12, rdi
    mov r13, rsi
    mov r14, rdx
    mov r15, rcx
    mov rbx, r8
    cmp qword [r12 + BUF.len], 0
    je .first
    mov rdi, r12
    LSTR rsi, rdx, 10, 10
    call buf_append
.first:
    BFMT r12, "[%s]: ", r13, r14
    mov rdi, r12
    mov rsi, r15
    mov rdx, rbx
    call buf_append
    LEAVE

; cut_utf16: how many bytes hold the first rdx UTF-16 units.  in rdi, rsi = text, rdx
; out rax = bytes, rdx = units beyond them
PRIV cut_utf16
    xor eax, eax                    ; bytes kept
    xor ecx, ecx                    ; position
    xor r8d, r8d                    ; units
    xor r9d, r9d                    ; units beyond
.next:
    cmp rcx, rsi
    jae .done
    movzx r10d, byte [rdi + rcx]
    mov r11d, 1
    mov eax, eax
    cmp r10d, 0xC0
    jb .one
    mov r11d, 2
    cmp r10d, 0xE0
    jb .wide
    mov r11d, 3
    cmp r10d, 0xF0
    jb .wide
    mov r11d, 4
    add r8, 1
.wide:
.one:
    add r8, 1
    add rcx, r11
    cmp r8, rdx
    ja .beyond
    mov rax, rcx
    jmp .next
.beyond:
    mov r9, r8
    sub r9, rdx
    jmp .next
.done:
    mov rdx, r9
    ret

; serialize: serialize_conversation over some rows, into `out`.
; in  rdi = BUF* of row indices, rsi = first, rdx = end, rcx = BUF* out
PRIV serialize
    ENTER 64
    mov [L(0)], rdi
    mov r15, rsi
    mov [L(8)], rdx
    mov r14, rcx
.row:
    cmp r15, [L(8)]
    jae .out
    mov rax, [L(0)]
    mov rax, [rax + BUF.ptr]
    mov rdi, [rax + r15 * 8]
    inc r15
    call row
    mov r12, rax
    mov rdi, rax
    call role_of
    mov r13d, eax
    mov qword [t_a + BUF.len], 0
    cmp eax, 1
    je .user
    cmp eax, 2
    je .assistant
    cmp eax, 3
    je .tool
    cmp eax, 5
    jb .row
    ; custom, bash and summaries reach the model as user messages
    lea rdi, [pj_arena]
    call json_new_arr
    mov rbx, rax
    lea rdi, [pj_arena]
    mov rsi, r12
    call json_clone
    mov rdi, rbx
    mov rsi, rax
    call json_push
    mov rdi, rbx
    call ag_wire
    mov rdi, rax
    call json_first
    test rax, rax
    jz .row
    mov r12, rax
.user:
    mov rdi, r12
    lea rsi, [t_a]
    LSTR rdx, rcx, "text"
    LSTR r8, r9, "text"
    call text_of
    cmp qword [t_a + BUF.len], 0
    je .row
    mov rdi, r14
    LSTR rsi, rdx, "User"
    mov rcx, [t_a + BUF.ptr]
    mov r8, [t_a + BUF.len]
    call add_part
    jmp .row
.tool:
    mov rdi, r12
    lea rsi, [t_a]
    LSTR rdx, rcx, "text"
    LSTR r8, r9, "text"
    call text_of
    cmp qword [t_a + BUF.len], 0
    je .row
    mov rdi, [t_a + BUF.ptr]
    mov rsi, [t_a + BUF.len]
    mov edx, 2000
    call cut_utf16
    test rdx, rdx
    jz .short
    mov [t_a + BUF.len], rax
    mov rbx, rdx
    lea rax, [t_a]
    BFMT rax, "%c%c[... %u more characters truncated]", 10, 10, rbx
.short:
    mov rdi, r14
    LSTR rsi, rdx, "Tool result"
    mov rcx, [t_a + BUF.ptr]
    mov r8, [t_a + BUF.len]
    call add_part
    jmp .row
.assistant:
    JSTR r12, "stopReason"
    mov rbx, rax
    mov [L(16)], rdx
    test rax, rax
    jz .said
    STREQ rbx, [L(16)], "aborted"
    jnz .row
    STREQ rbx, [L(16)], "error"
    jnz .row
.said:
    mov rdi, r12
    lea rsi, [t_a]
    LSTR rdx, rcx, "thinking"
    LSTR r8, r9, "thinking"
    call text_of
    cmp qword [t_a + BUF.len], 0
    je .no_thought
    mov rdi, r14
    LSTR rsi, rdx, "Assistant thinking"
    mov rcx, [t_a + BUF.ptr]
    mov r8, [t_a + BUF.len]
    call add_part
.no_thought:
    mov qword [t_a + BUF.len], 0
    mov rdi, r12
    lea rsi, [t_a]
    LSTR rdx, rcx, "text"
    LSTR r8, r9, "text"
    call text_of
    cmp qword [t_a + BUF.len], 0
    je .calls
    mov rdi, r14
    LSTR rsi, rdx, "Assistant"
    mov rcx, [t_a + BUF.ptr]
    mov r8, [t_a + BUF.len]
    call add_part
.calls:
    mov qword [t_a + BUF.len], 0
    JGET r12, "content"
    mov rdi, rax
    call json_first
    mov rbx, rax
.call:
    test rbx, rbx
    jz .called
    TYPE_IS rbx, "toolCall"
    jz .call_next
    cmp qword [t_a + BUF.len], 0
    je .first_call
    lea rdi, [t_a]
    LSTR rsi, rdx, "; "
    call buf_append
.first_call:
    JSTR rbx, "name"
    lea rdi, [t_a]
    mov rsi, rax
    call buf_append
    lea rdi, [t_a]
    mov esi, '('
    call buf_byte
    JGET rbx, "arguments"
    mov rdi, rax
    call json_first
    mov r13, rax
    mov qword [L(24)], 0
.arg:
    test r13, r13
    jz .closed
    cmp qword [L(24)], 0
    je .first_arg
    lea rdi, [t_a]
    LSTR rsi, rdx, ", "
    call buf_append
.first_arg:
    inc qword [L(24)]
    lea rdi, [t_a]
    mov rsi, [r13 + JN.key]
    mov rdx, [r13 + JN.klen]
    call buf_append
    lea rdi, [t_a]
    mov esi, '='
    call buf_byte
    lea rdi, [t_a]
    mov rsi, r13
    call json_write
    mov r13, [r13 + JN.next]
    jmp .arg
.closed:
    lea rdi, [t_a]
    mov esi, ')'
    call buf_byte
.call_next:
    mov rbx, [rbx + JN.next]
    jmp .call
.called:
    cmp qword [t_a + BUF.len], 0
    je .row
    mov rdi, r14
    LSTR rsi, rdx, "Assistant tool calls"
    mov rcx, [t_a + BUF.ptr]
    mov r8, [t_a + BUF.len]
    call add_part
    jmp .row
.out:
    LEAVE

; ---- the plan ----

; keep_pairs: move a cut back so that no tool result loses its call.
; in  rdi = BUF* of row indices, rsi = count, rdx = cut      out rax = cut
PRIV keep_pairs
    ENTER 64
    mov [L(0)], rdi
    mov r15, rsi                    ; i + 1
    mov r14, rdx                    ; cut
    mov qword [t_c + BUF.len], 0    ; {id ptr, id len, index} of results not yet matched
.row:
    test r15, r15
    jz .done
    dec r15
    cmp r15, r14
    jae .look
    cmp qword [t_c + BUF.len], 0
    je .done
.look:
    mov rax, [L(0)]
    mov rax, [rax + BUF.ptr]
    mov rdi, [rax + r15 * 8]
    call row
    mov r12, rax
    mov rdi, rax
    call role_of
    cmp eax, 3
    je .result
    cmp eax, 2
    jne .row
    JGET r12, "content"
    mov rdi, rax
    call json_first
    mov rbx, rax
.call:
    test rbx, rbx
    jz .row
    TYPE_IS rbx, "toolCall"
    jz .call_next
    JSTR rbx, "id"
    test rax, rax
    jz .call_next
    mov [L(8)], rax
    mov [L(16)], rdx
    xor r13d, r13d
.match:
    cmp r13, [t_c + BUF.len]
    jae .call_next
    mov rax, [t_c + BUF.ptr]
    mov rdi, [rax + r13]
    mov rsi, [rax + r13 + 8]
    mov rdx, [L(8)]
    mov rcx, [L(16)]
    call str_eq
    test eax, eax
    jz .no_match
    mov rax, [t_c + BUF.ptr]
    cmp [rax + r13 + 16], r14
    jb .forget
    cmp r15, r14
    cmovb r14, r15
.forget:
    mov qword [rax + r13 + 8], -1   ; never matches again
    jmp .call_next
.no_match:
    add r13, 24
    jmp .match
.call_next:
    mov rbx, [rbx + JN.next]
    jmp .call
.result:
    JSTR r12, "toolCallId"
    test rax, rax
    jz .row
    mov [L(8)], rax
    mov [L(16)], rdx
    mov [L(24)], r15
    lea rdi, [t_c]
    lea rsi, [L(8)]
    mov edx, 24
    call buf_append
    jmp .row
.done:
    mov rax, r14
    LEAVE

; role_in: is a row's role one of a set?  in rdi = row index in BUF rsi, edx = bit mask
PRIV role_in
    ENTER
    mov r12d, edx
    mov rax, [rsi + BUF.ptr]
    mov rdi, [rax + rdi * 8]
    call row
    mov rdi, rax
    call role_of
    bt r12d, eax
    setc al
    movzx eax, al
    LEAVE

STARTS    equ (1 << 1) | (1 << 5) | (1 << 6) | (1 << 7) | (1 << 8)   ; a turn starts
CUTTABLE  equ STARTS | (1 << 2)

; add_path: remember a path once.  in rdi = JSON array in cc_arena, rsi = path node
PRIV add_path
    ENTER 16
    mov r12, rdi
    mov rdi, rsi
    call json_str
    test rax, rax
    jz .out
    test rdx, rdx
    jz .out
    mov r13, rax
    mov r14, rdx
    mov rdi, r12
    call json_first
    mov rbx, rax
.have:
    test rbx, rbx
    jz .add
    mov rdi, rbx
    call json_str
    mov rdi, rax
    mov rsi, rdx
    mov rdx, r13
    mov rcx, r14
    call str_eq
    test eax, eax
    jnz .out
    mov rbx, [rbx + JN.next]
    jmp .have
.add:
    lea rdi, [cc_arena]
    mov rsi, r13
    mov rdx, r14
    call json_new_str_copy
    mov rdi, r12
    mov rsi, rax
    call json_push
.out:
    LEAVE

; add_call: note the file a tool call touched.  in rdi = {name, arguments}
PRIV add_call
    ENTER
    mov r12, rdi
    JGET r12, "arguments"
    mov rdi, rax
    LSTR rsi, rdx, "path"
    call json_get
    mov r13, rax
    test rax, rax
    jz .out
    JSTR r12, "name"
    mov r14, rax
    mov r15, rdx
    test rax, rax
    jz .out
    STREQ r14, r15, "read"
    jnz .read
    STREQ r14, r15, "write"
    jnz .changed
    STREQ r14, r15, "edit"
    jz .out
.changed:
    mov rdi, [p_modified]
    mov rsi, r13
    call add_path
    jmp .out
.read:
    mov rdi, [p_read]
    mov rsi, r13
    call add_path
.out:
    LEAVE

PRIV path_order
    ENTER
    mov r12, rsi
    mov rdi, [rdi]
    call json_str
    mov rbx, rax
    mov r13, rdx
    mov rdi, [r12]
    call json_str
    mov rcx, rdx
    mov rdx, rax
    mov rdi, rbx
    mov rsi, r13
    call str_cmp
    LEAVE

; sorted: an array of strings in byte order.  in rdi = array node
PRIV sorted
    ENTER
    mov r12, rdi
    mov qword [t_c + BUF.len], 0
    mov rdi, r12
    call json_first
    mov rbx, rax
.gather:
    test rbx, rbx
    jz .sort
    QPUSH t_c, rbx
    mov rbx, [rbx + JN.next]
    jmp .gather
.sort:
    mov r13, [t_c + BUF.len]
    shr r13, 3
    cmp r13, 2
    jb .out
    mov rdi, [t_c + BUF.ptr]
    mov rsi, r13
    mov edx, 8
    lea rcx, [path_order]
    xor r8d, r8d
    call mem_sort
    mov qword [r12 + JN.ptr], 0
    mov qword [r12 + JN.tail], 0
    mov qword [r12 + JN.len], 0
    xor ebx, ebx
.link:
    cmp rbx, r13
    jae .out
    QGET t_c, rbx
    mov qword [rax + JN.next], 0
    mov rdi, r12
    mov rsi, rax
    call json_push
    inc rbx
    jmp .link
.out:
    LEAVE

; keep_text: copy a BUF into the plan.  in rdi = STR*, rsi = BUF*
PRIV keep_text
    ENTER
    mov r12, rdi
    lea rdi, [cc_arena]
    call buf_dup
    mov [r12 + STR.ptr], rax
    mov [r12 + STR.len], rdx
    LEAVE

; fail: record why.  in rdi, rsi = text      out rax = -1
PRIV fail
    ENTER
    mov r12, rdi
    mov r13, rsi
    mov qword [cc_error + BUF.len], 0
    lea rdi, [cc_error]
    mov rsi, r12
    mov rdx, r13
    call buf_append
    mov rax, -1
    LEAVE

%macro FAILP 1
    LSTR rdi, rsi, %1
    call fail
    jmp .out
%endmacro

; prompt: build one summary prompt.  in rdi = BUF* of row indices, rsi = first, rdx = end,
; rcx = 0 history / 1 turn prefix, r8, r9 = previous summary (history), t_b = instructions
PRIV prompt
    ENTER 64
    mov [L(0)], rdi
    mov [L(8)], rsi
    mov [L(16)], rdx
    mov r15, rcx
    mov r12, r8
    mov r13, r9
    mov qword [t_c + BUF.len], 0
    lea r14, [t_c]
    test r15, r15
    jnz .prefix_head
    mov rdi, r14
    LSTR rsi, rdx, "<conversation>", 10
    call buf_append
    jmp .body
.prefix_head:
    mov rdi, r14
    LSTR rsi, rdx, "# Conversation", 10
    call buf_append
.body:
    mov qword [L(24)], 0            ; the transcript goes into its own buffer
    mov qword [L(32)], 0
    mov qword [L(40)], 0
    mov rdi, [L(0)]
    mov rsi, [L(8)]
    mov rdx, [L(16)]
    lea rcx, [L(24)]
    call serialize
    mov rdi, r14
    mov rsi, [L(24)]
    mov rdx, [L(32)]
    call buf_append
    lea rdi, [L(24)]
    call buf_free
    test r15, r15
    jnz .prefix
    mov rdi, r14
    LSTR rsi, rdx, 10, "</conversation>", 10, 10
    call buf_append
    test r12, r12
    jz .fresh
    BFMT r14, "<previous-summary>%c%s%c</previous-summary>%c%cThe messages above are NEW conversation messages to incorporate into the existing summary provided in <previous-summary> tags.%c%c", 10, r12, r13, 10, 10, 10, 10, 10
    lea rdi, [update_txt]
    mov esi, update_txt_len
    jmp .asset
.fresh:
    lea rdi, [summary_txt]
    mov esi, summary_txt_len
    jmp .asset
.prefix:
    mov rdi, r14
    LSTR rsi, rdx, 10, 10, "# Instructions", 10
    call buf_append
    lea rdi, [prefix_txt]
    mov esi, prefix_txt_len
.asset:
    call str_trim_js
    mov rdi, r14
    mov rsi, rax
    call buf_append
    cmp qword [t_b + BUF.len], 0
    je .out
    mov rdi, r14
    LSTR rsi, rdx, 10, 10, "Additional focus: "
    call buf_append
    mov rdi, r14
    mov rsi, [t_b + BUF.ptr]
    mov rdx, [t_b + BUF.len]
    call buf_append
.out:
    LEAVE

; plan: decide what to summarise (compaction.rs checkpoint). t_b holds the instructions.
; in  edi = 1 for an idle compaction      out rax = 0 / -1 with cc_error set
PRIV plan
    ENTER 176
    %define .idle    L(0)
    %define .n       L(8)           ; entries
    %define .rows    L(16)          ; BUF: row indices of the messages that count (24 bytes)
    %define .nrows   L(40)
    %define .cut     L(48)
    %define .tokens  L(56)
    %define .keep    L(64)
    %define .prev    L(72)          ; entry of the previous checkpoint, or 0
    %define .closed  L(80)
    %define .kept    L(88)          ; index of the first entry that stays
    %define .orig    L(96)
    %define .moved   L(104)
    %define .prefix  L(112)
    %define .raw     L(120)
    %define .ctx     L(128)         ; BUF: branch indices in context order (24 bytes)
    %define .summed  L(152)
    mov [.idle], rdi
    xor eax, eax
    mov [.rows], rax
    mov [.rows + 8], rax
    mov [.rows + 16], rax
    mov [.ctx], rax
    mov [.ctx + 8], rax
    mov [.ctx + 16], rax
    mov [p_hist + STR.len], rax
    mov [p_pref + STR.len], rax
    mov [p_doc + STR.len], rax
    mov [.prev], rax
    mov [.moved], rax
    mov [.closed], rax
    mov [.summed], rax
    lea rdi, [cc_arena]
    call arena_reset
    call cc_project
    mov r15, [pj_branch + BUF.len]
    shr r15, 3
    mov [.n], r15
    test r15, r15
    jz .small
    lea rdi, [r15 - 1]
    call entry_at
    mov r12, rax
    TYPE_IS r12, "compaction"
    jz .not_done
    FAILP "Already compacted"
.not_done:
    mov rdi, [ag_model]
    call cb_resolve
    test rax, rax
    jns .resolved
    mov rdi, rax
    call err_text
    mov rdi, rax
    mov rsi, rdx
    call fail
    jmp .out
.resolved:
    mov rax, [cb_policy + POLICY.keep]
    mov [.keep], rax
    mov rax, [cb_policy + POLICY.reserve]
    mov [p_reserve], rax
    call cc_tokens
    mov [p_before], rax
    ; the previous checkpoint and the rows that count
    mov r15, [pj_rows + BUF.len]
    shr r15, 4
    xor ebx, ebx
    test r15, r15
    jz .small
    xor edi, edi
    call row
    mov rdi, rdx
    call entry_at
    mov r12, rax
    TYPE_IS r12, "compaction"
    jz .rows_loop
    mov [.prev], r12
.lead:                              ; skip what the checkpoint itself projects
    cmp rbx, r15
    jae .rows_done
    mov rdi, rbx
    call row
    mov rdi, rdx
    call entry_at
    mov r12, rax
    TYPE_IS r12, "compaction"
    jz .rows_loop
    inc rbx
    jmp .lead
.rows_loop:
    cmp rbx, r15
    jae .rows_done
    mov rdi, rbx
    call row
    mov r12, rax
    mov rdi, rax
    call role_of
    cmp eax, 4
    je .rows_next
    cmp qword [.idle], 0
    je .take
    cmp eax, 6
    jne .take
    JGET r12, "excludeFromContext"
    mov rdi, rax
    xor esi, esi
    call json_bool
    test eax, eax
    jnz .rows_next
.take:
    mov [.summed], rbx
    lea rdi, [.rows]
    lea rsi, [.summed]
    mov edx, 8
    call buf_append
.rows_next:
    inc rbx
    jmp .rows_loop
.rows_done:
    mov r15, [.rows + BUF.len]
    shr r15, 3
    mov [.nrows], r15
    ; the first place to cut, then the one that keeps enough
    xor ebx, ebx
.first:
    cmp rbx, r15
    jae .small
    mov rdi, rbx
    lea rsi, [.rows]
    mov edx, CUTTABLE
    call role_in
    test eax, eax
    jnz .have_first
    inc rbx
    jmp .first
.have_first:
    mov [.cut], rbx
    xor r14d, r14d                  ; tokens from the end
    mov rbx, r15
.walk:
    test rbx, rbx
    jz .walked
    dec rbx
    mov rax, [.rows + BUF.ptr]
    mov rdi, [rax + rbx * 8]
    call row
    mov rdi, rax
    call cb_msg_tokens
    test rax, rax
    jz .walk
    add r14, rax
    cmp r14, [.keep]
    jb .walk
    ; the first candidate from here on, else the last one
    mov r13, rbx
.from:
    cmp r13, r15
    jae .last
    mov rdi, r13
    lea rsi, [.rows]
    mov edx, CUTTABLE
    call role_in
    test eax, eax
    jnz .found
    inc r13
    jmp .from
.last:
    mov r13, r15
.back_last:
    dec r13
    mov rdi, r13
    lea rsi, [.rows]
    mov edx, CUTTABLE
    call role_in
    test eax, eax
    jz .back_last
.found:
    mov [.cut], r13
.walked:
    mov [.tokens], r14
    lea rdi, [.rows]
    mov rsi, r15
    mov rdx, [.cut]
    call keep_pairs
    mov [.cut], rax
    ; an oversized last message can be summarised when only failed attempts follow it
    mov rax, [.rows + BUF.ptr]
    mov rcx, [.cut]
    mov rdi, [rax + rcx * 8]
    call row
    mov [.raw], rdx
    mov [.kept], rdx
    mov rax, [.cut]
    mov [.orig], rax
    mov rax, [.tokens]
    cmp rax, [.keep]
    jb .boundary
    mov rax, [.cut]
    inc rax
    cmp rax, [.nrows]
    jne .boundary
    call .is_closed
    test eax, eax
    jz .boundary
    mov qword [.closed], 1
    mov rax, [.raw]
    inc rax
    mov [.kept], rax
    inc qword [.cut]
.boundary:
    ; the context order: the checkpoint, what it kept, what came after
    mov qword [.summed], -1         ; index of the last checkpoint
    xor ebx, ebx
.cp:
    cmp rbx, [.n]
    jae .cp_done
    mov rdi, rbx
    call entry_at
    mov r12, rax
    TYPE_IS r12, "compaction"
    jz .cp_next
    mov [.summed], rbx
.cp_next:
    inc rbx
    jmp .cp
.cp_done:
    mov r14, [.summed]
    xor r13d, r13d                  ; next index to take
    cmp r14, -1
    je .take_all
    mov rbx, r14
    call .ctx_push
    mov rdi, r14
    call entry_at
    JSTR rax, "firstKeptEntryId"
    mov r15, rax
    mov r12, rdx
    xor ebx, ebx
.first_kept:
    cmp rbx, r14
    jae .kept_range
    mov rdi, rbx
    call entry_at
    JSTR rax, "id"
    mov rdi, rax
    mov rsi, rdx
    mov rdx, r15
    mov rcx, r12
    call str_eq
    test eax, eax
    jnz .kept_range
    inc rbx
    jmp .first_kept
.kept_range:
    cmp rbx, r14
    jae .after_cp
    mov rdi, rbx
    call entry_at
    mov r12, rax
    TYPE_IS r12, "message"
    jz .kept_push
    JGET r12, "message"
    mov rdi, rax
    call role_of
    cmp eax, 4
    je .kept_next
.kept_push:
    call .ctx_push
.kept_next:
    inc rbx
    jmp .kept_range
.after_cp:
    lea r13, [r14 + 1]
.take_all:
    cmp r13, [.n]
    jae .scan_back
    mov rbx, r13
    call .ctx_push
    inc r13
    jmp .take_all
.scan_back:
    ; step back over entries that add nothing to the context
    mov r14, [.ctx + BUF.len]
    shr r14, 3
    xor ebx, ebx
.pos:
    cmp rbx, r14
    jae .bounded
    mov rax, [.ctx + BUF.ptr]
    mov rax, [rax + rbx * 8]
    cmp rax, [.kept]
    je .at_pos
    inc rbx
    jmp .pos
.at_pos:
    xor r15d, r15d                  ; boundary
    cmp qword [.prev], 0
    je .step
    mov r15d, 1
.step:
    cmp rbx, r15
    jbe .stepped
    mov rax, [.ctx + BUF.ptr]
    mov r13, [rax + rbx * 8 - 8]
    mov rdi, r13
    call entry_at
    mov r12, rax
    TYPE_IS r12, "compaction"
    jnz .stepped
    ; does it project a message?
    xor r12d, r12d
.visible:
    mov rax, [pj_rows + BUF.len]
    shr rax, 4
    cmp r12, rax
    jae .invisible
    mov rdi, r12
    call row
    cmp rdx, r13
    je .stepped
    inc r12
    jmp .visible
.invisible:
    dec rbx
    mov qword [.moved], 1
    jmp .step
.stepped:
    cmp qword [.moved], 0
    je .bounded
    mov rax, [.ctx + BUF.ptr]
    mov rax, [rax + rbx * 8]
    mov [.kept], rax
.bounded:
    cmp qword [.cut], 0
    je .small
    cmp qword [.idle], 0
    je .worth
    xor ebx, ebx
    xor r14d, r14d
.weigh:
    cmp rbx, [.cut]
    jae .weighed
    mov rax, [.rows + BUF.ptr]
    mov rdi, [rax + rbx * 8]
    call row
    mov rdi, rax
    call cb_msg_tokens
    add r14, rax
    inc rbx
    jmp .weigh
.weighed:
    cmp r14, 4096
    jb .small
.worth:
    ; where the turn that is split begins
    mov rax, [.cut]
    mov [.prefix], rax
    cmp qword [.closed], 0
    jne .split
    cmp rax, [.nrows]
    jae .moved_check
    mov rdi, rax
    lea rsi, [.rows]
    mov edx, 1 << 2
    call role_in
    test eax, eax
    jz .moved_check
.split:
    mov rbx, [.cut]
    call .turn_start
.moved_check:
    cmp qword [.moved], 0
    je .ids
    cmp qword [.closed], 0
    jne .ids
    mov rbx, [.orig]
    call .turn_start
.ids:
    mov rdi, [.kept]
    call entry_at
    JSTR rax, "id"
    mov r12, rax
    mov r13, rdx
    mov qword [t_c + BUF.len], 0
    lea rdi, [t_c]
    mov rsi, r12
    mov rdx, r13
    call buf_append
    lea rdi, [p_kept]
    lea rsi, [t_c]
    call keep_text
    ; which files the summarised part read and changed
    lea rdi, [cc_arena]
    call json_new_arr
    mov [p_read], rax
    lea rdi, [cc_arena]
    call json_new_arr
    mov [p_modified], rax
    mov r12, [.prev]
    test r12, r12
    jz .calls
    JGET r12, "fromHook"
    mov rdi, rax
    xor esi, esi
    call json_bool
    test eax, eax
    jnz .calls
    JGET r12, "details"
    mov r13, rax
%macro PREVIOUS 2
    JGET r13, %1
    mov rdi, rax
    call json_first
    mov rbx, rax
%%path:
    test rbx, rbx
    jz %%done
    mov rdi, [%2]
    mov rsi, rbx
    call add_path
    mov rbx, [rbx + JN.next]
    jmp %%path
%%done:
%endmacro
    PREVIOUS "readFiles", p_read
    PREVIOUS "modifiedFiles", p_modified
.calls:
    xor r14d, r14d
.message:
    cmp r14, [.cut]
    jae .files_done
    mov rax, [.rows + BUF.ptr]
    mov rdi, [rax + r14 * 8]
    inc r14
    call row
    mov r12, rax
    mov rdi, rax
    call role_of
    cmp eax, 3
    je .nested
    cmp eax, 2
    jne .message
    ; calls of a cut-off or failed reply never ran
    JSTR r12, "stopReason"
    mov r13, rax
    mov r15, rdx
    test rax, rax
    jz .ran
    STREQ r13, r15, "length"
    jnz .message
    STREQ r13, r15, "error"
    jnz .message
    STREQ r13, r15, "aborted"
    jnz .message
.ran:
    JGET r12, "content"
    mov rdi, rax
    call json_first
    mov rbx, rax
.block:
    test rbx, rbx
    jz .message
    TYPE_IS rbx, "toolCall"
    jz .block_next
    mov rdi, rbx
    call add_call
.block_next:
    mov rbx, [rbx + JN.next]
    jmp .block
.nested:
    JGET r12, "nestedCalls"
    mov rdi, rax
    LSTR rsi, rdx, "calls"
    call json_get
    mov rdi, rax
    call json_first
    mov rbx, rax
.nest:
    test rbx, rbx
    jz .message
    mov rdi, rbx
    call add_call
    mov rbx, [rbx + JN.next]
    jmp .nest
.files_done:
    ; what was changed is not also listed as read
    mov rdi, [p_read]
    call json_first
    mov rbx, rax
    lea rdi, [cc_arena]
    call json_new_arr
    mov r15, rax
.read:
    test rbx, rbx
    jz .read_done
    mov r14, [rbx + JN.next]
    mov rdi, rbx
    call json_str
    mov r12, rax
    mov r13, rdx
    mov rdi, [p_modified]
    call json_first
    mov [.summed], rax
.in_modified:
    cmp qword [.summed], 0
    je .only_read
    mov rdi, [.summed]
    call json_str
    mov rdi, rax
    mov rsi, rdx
    mov rdx, r12
    mov rcx, r13
    call str_eq
    test eax, eax
    jnz .read_next
    mov rax, [.summed]
    mov rax, [rax + JN.next]
    mov [.summed], rax
    jmp .in_modified
.only_read:
    mov qword [rbx + JN.next], 0
    mov rdi, r15
    mov rsi, rbx
    call json_push
.read_next:
    mov rbx, r14
    jmp .read
.read_done:
    mov [p_read], r15
    mov rdi, r15
    call sorted
    mov rdi, [p_modified]
    call sorted
    ; the summary of before
    xor r12d, r12d
    xor r13d, r13d
    cmp qword [.prev], 0
    je .previous_read
    JSTR qword [.prev], "summary"
    mov r12, rax
    mov r13, rdx
.previous_read:
    cmp qword [.idle], 0
    je .prompts
    lea rdi, [.rows]
    mov rsi, [.cut]
    mov rdx, r12
    mov rcx, r13
    lea r8, [cc_arena]
    call ci_handoff                 ; rax, rdx = summary; rcx, r8 = work log
    mov [p_summary + STR.ptr], rax
    mov [p_summary + STR.len], rdx
    mov [p_doc + STR.ptr], rcx
    mov [p_doc + STR.len], r8
    jmp .done
.prompts:
    mov qword [t_c + BUF.len], 0
    lea rdi, [t_c]
    mov rsi, r12
    mov rdx, r13
    test r12, r12
    jnz .have_previous
    LSTR rsi, rdx, "No prior history."
.have_previous:
    call buf_append
    lea rdi, [p_summary]
    lea rsi, [t_c]
    call keep_text
    cmp qword [.prefix], 0
    je .turn
    lea rdi, [.rows]
    xor esi, esi
    mov rdx, [.prefix]
    xor ecx, ecx
    mov r8, r12
    mov r9, r13
    call prompt
    lea rdi, [p_hist]
    lea rsi, [t_c]
    call keep_text
.turn:
    mov rax, [.prefix]
    cmp rax, [.cut]
    jae .done
    lea rdi, [.rows]
    mov rsi, rax
    mov rdx, [.cut]
    mov ecx, 1
    mov qword [t_b + BUF.len], 0    ; the focus is for the history only
    xor r8d, r8d
    call prompt
    lea rdi, [p_pref]
    lea rsi, [t_c]
    call keep_text
.done:
    xor eax, eax
    jmp .out
.small:
    FAILP "Nothing to compact (session too small)"
.out:
    mov r12, rax
    lea rdi, [.rows]
    call buf_free
    lea rdi, [.ctx]
    call buf_free
    mov rax, r12
    LEAVE

; (inside plan's frame)
.ctx_push:                          ; rbx = branch index
    sub rsp, 24
    mov [rsp], rbx
    lea rdi, [.ctx]
    mov rsi, rsp
    mov edx, 8
    call buf_append
    add rsp, 24
    ret
.turn_start:                        ; rbx: the prefix starts at the last turn start before it
    sub rsp, 8
.ts:
    test rbx, rbx
    jz .ts_done
    dec rbx
    mov rdi, rbx
    lea rsi, [.rows]
    mov edx, STARTS
    call role_in
    test eax, eax
    jz .ts
    mov [.prefix], rbx
.ts_done:
    add rsp, 8
    ret
; .is_closed: every entry after the cut is an omitted failed attempt or about one
.is_closed:
    sub rsp, 8
    mov qword [t_c + BUF.len], 0    ; {ptr, len} of omitted ids
    mov rbx, [.raw]
.omit:
    inc rbx
    cmp rbx, [.n]
    jae .omitted
    mov rdi, rbx
    call entry_at
    mov r12, rax
    TYPE_IS r12, "context_edit"
    jz .omit
    JGET r12, "replacement"
    test rax, rax
    jz .omit_it
    cmp byte [rax + JN.type], JT_NULL
    jne .omit
.omit_it:
    JSTR r12, "targetId"
    test rax, rax
    jz .omit
    mov r13, rax
    mov r14, rdx
    lea rdi, [t_c]
    mov rsi, rsp
    mov [rsp], r13
    mov edx, 8
    call buf_append
    mov [rsp], r14
    lea rdi, [t_c]
    mov rsi, rsp
    mov edx, 8
    call buf_append
    jmp .omit
.omitted:
    xor r15d, r15d                  ; an omitted assistant was seen
    mov rbx, [.raw]
.check:
    inc rbx
    cmp rbx, [.n]
    jae .checked
    mov rdi, rbx
    call entry_at
    mov r12, rax
    TYPE_IS r12, "compaction"
    jnz .open
    TYPE_IS r12, "context_edit"
    jz .not_edit
    JGET r12, "replacement"
    test rax, rax
    jz .check
    cmp byte [rax + JN.type], JT_NULL
    je .check
    JSTR r12, "targetId"
    call .is_omitted
    test eax, eax
    jnz .check
    jmp .open
.not_edit:
    TYPE_IS r12, "message"
    jnz .projected
    TYPE_IS r12, "custom_message"
    jnz .projected
    TYPE_IS r12, "branch_summary"
    jz .check
.projected:
    JSTR r12, "id"
    call .is_omitted
    test eax, eax
    jz .open
    JGET r12, "message"
    test rax, rax
    jz .check
    mov rdi, rax
    call role_of
    cmp eax, 2
    jne .check
    mov r15d, 1
    jmp .check
.checked:
    mov eax, r15d
    add rsp, 8
    ret
.open:
    xor eax, eax
    add rsp, 8
    ret
.is_omitted:                        ; rax, rdx = id
    push r13
    push r14
    push rbx
    mov r13, rax
    mov r14, rdx
    xor ebx, ebx
    test r13, r13
    jz .io_no
.io:
    cmp rbx, [t_c + BUF.len]
    jae .io_no
    mov rax, [t_c + BUF.ptr]
    mov rdi, [rax + rbx]
    mov rsi, [rax + rbx + 8]
    mov rdx, r13
    mov rcx, r14
    call str_eq
    test eax, eax
    jnz .io_out
    add rbx, 16
    jmp .io
.io_no:
    xor eax, eax
.io_out:
    pop rbx
    pop r14
    pop r13
    ret

; ---- events ----

; reason_event: a new event {type, reason}.  in rdi, rsi = type   out rax = node
PRIV reason_event
    ENTER
    call ag_event
    mov r12, rax
    lea rdi, [a_evt]
    JSETS rdi, r12, "reason", [cc_reason + STR.ptr], [cc_reason + STR.len]
    mov rax, r12
    LEAVE

; cc_reason_is: in rdi, rsi = reason      out eax = 1 when the running compaction has it
FUNC cc_reason_is
    mov rdx, [cc_reason + STR.ptr]
    mov rcx, [cc_reason + STR.len]
    jmp str_eq

PRIV emit_start
    ENTER
    mov qword [cc_started], 1
    LSTR rdi, rsi, "compaction_start"
    call reason_event
    mov rdi, rax
    call ag_emit
    LEAVE

; call_back: deferred, so that whoever asked has returned
PRIV call_back
    ENTER
    mov rax, [cc_cb]
    test rax, rax
    jz .out
    mov rdi, [cc_cbctx]
    mov rsi, [cc_result]
    call rax
.out:
    LEAVE

; finish: end the compaction.  in rdi = result node or 0 (cc_error then says why)
PRIV finish
    ENTER 16
    mov r12, rdi
    mov [cc_result], rdi
    mov qword [cc_running], 0
    mov qword [cc_handle], 0
    cmp qword [cc_hold], 0
    je .released
    lea rdi, [cc_hold]
    call sess_unhold
.released:
    cmp qword [cc_started], 0
    je .told
    LSTR rdi, rsi, "compaction_end"
    call reason_event
    mov r13, rax
    xor r14d, r14d                  ; aborted
    test r12, r12
    jnz .flags
    mov r14, [cc_aborted]
.flags:
    lea rdi, [a_evt]
    JSETB rdi, r13, "aborted", r14
    xor r15d, r15d
    test r12, r12
    setnz r15b
    and r15, [cc_will]
    lea rdi, [a_evt]
    JSETB rdi, r13, "willRetry", r15
    test r12, r12
    jz .failed
    mov rdi, r12
    call ag_clone
    lea rdi, [a_evt]
    JSETN rdi, r13, "result", rax
    jmp .send
.failed:
    test r14, r14
    jnz .send
    mov qword [t_a + BUF.len], 0
    lea rbx, [t_a]
    STREQ [cc_reason + STR.ptr], [cc_reason + STR.len], "overflow"
    jz .not_overflow
    mov rdi, rbx
    LSTR rsi, rdx, "Context overflow recovery failed: "
    jmp .prefixed
.not_overflow:
    STREQ [cc_reason + STR.ptr], [cc_reason + STR.len], "threshold"
    jz .plain
    mov rdi, rbx
    LSTR rsi, rdx, "Auto-compaction failed: "
    jmp .prefixed
.plain:
    mov rdi, rbx
    LSTR rsi, rdx, "Compaction failed: "
.prefixed:
    call buf_append
    mov rdi, rbx
    mov rsi, [cc_error + BUF.ptr]
    mov rdx, [cc_error + BUF.len]
    call buf_append
    lea rdi, [a_evt]
    mov rsi, r13
    LSTR rdx, rcx, "errorMessage"
    mov r8, [t_a + BUF.ptr]
    mov r9, [t_a + BUF.len]
    call json_set_str
.send:
    mov rdi, r13
    call ag_emit
.told:
    lea rdi, [call_back]
    xor esi, esi
    call loop_defer
    LEAVE

PRIV finish_failed                  ; in rdi, rsi = why
    sub rsp, 8
    call fail
    xor edi, edi
    call finish
    add rsp, 8
    ret

; ---- the requests ----

; send: ask for the summary of the current phase. Also the retry timer's callback.
PRIV send
    ENTER 32
    mov qword [cc_timer], 0
    lea rdi, [cc_rarena]
    call arena_reset
    lea rdi, [cc_req]
    mov esi, PROVREQ_size
    call mem_zero
    lea rdi, [cc_auth]
    mov esi, AUTH_size
    call mem_zero
    mov r15, [ag_model]
    ; the reply limit: four fifths of the reserve for the history, half for a split turn,
    ; within what the model can give
    mov rax, [p_reserve]
    lea r12, [p_hist]
    cmp qword [cc_phase], 0
    je .history
    lea r12, [p_pref]
    shr rax, 1
    jmp .limited
.history:
    shl rax, 2
    xor edx, edx
    mov ecx, 5
    div rcx
.limited:
    test rax, rax
    jnz .positive
    mov eax, 1
.positive:
    mov r13, [cb_policy + POLICY.maxtok]
    cmp rax, r13
    cmova rax, r13
    mov [cc_limit], rax
    lea rdi, [system_txt]
    mov esi, system_txt_len
    call str_trim_js
    mov [cc_req + PROVREQ.system + STR.ptr], rax
    mov [cc_req + PROVREQ.system + STR.len], rdx
    ; shorten a prompt that would not fit the window
    mov rdi, [r12 + STR.ptr]
    mov rsi, [r12 + STR.len]
    call fit_prompt
    mov r12, rax
    mov r13, rdx
    lea rdi, [cc_rarena]
    call json_new_obj
    mov r14, rax
    lea rdi, [cc_rarena]
    KSTR rdi, r14, "role", "user"
    lea rdi, [cc_rarena]
    call json_new_arr
    mov rbx, rax
    lea rdi, [cc_rarena]
    JSETN rdi, r14, "content", rbx
    lea rdi, [cc_rarena]
    call json_new_obj
    mov [L(0)], rax
    mov rdi, rbx
    mov rsi, rax
    call json_push
    mov rbx, [L(0)]
    lea rdi, [cc_rarena]
    KSTR rdi, rbx, "type", "text"
    lea rdi, [cc_rarena]
    JSETS rdi, rbx, "text", r12, r13
    lea rdi, [cc_rarena]
    call json_new_arr
    mov rbx, rax
    mov rdi, rax
    mov rsi, r14
    call json_push
    mov [cc_req + PROVREQ.messages], rbx
    lea rax, [cc_rarena]
    mov [cc_req + PROVREQ.arena], rax
    mov [cc_req + PROVREQ.model], r15
    lea rax, [cc_auth]
    mov [cc_req + PROVREQ.auth], rax
    call agent_thinking
    mov [cc_req + PROVREQ.thinking + STR.ptr], rax
    mov [cc_req + PROVREQ.thinking + STR.len], rdx
    mov r12, [ag_args]
    mov rax, [r12 + ARGS.service_tier + STR.ptr]
    mov [cc_req + PROVREQ.service_tier + STR.ptr], rax
    mov rax, [r12 + ARGS.service_tier + STR.len]
    mov [cc_req + PROVREQ.service_tier + STR.len], rax
    mov rax, [cc_limit]
    mov [cc_req + PROVREQ.max_tokens], rax
    ; no images and nothing left in the cache for a request that is made once
    lea rdi, [cc_rarena]
    call json_new_obj
    mov rbx, rax
    lea rdi, [cc_rarena]
    KSTR rdi, rbx, "cacheRetention", "none"
    lea rdi, [cc_rarena]
    JSETB rdi, rbx, "blockImages", 1
    mov [cc_req + PROVREQ.options], rbx
    lea rax, [on_reply]
    mov [cc_req + PROVREQ.cb], rax
    mov rdi, r15
    lea rsi, [cc_auth]
    lea rdx, [cc_rarena]
    call cfg_auth
    test rax, rax
    js .failed
    lea rdi, [cc_req]
    call prov_start
    test rax, rax
    jle .failed
    mov [cc_handle], rax
    LEAVE
.failed:
    mov rdi, rax
    call err_text
    mov rdi, rax
    mov rsi, rdx
    call label_failed
    LEAVE

; label: in rdi = BUF*: append the name of the current summary
PRIV label
    LSTR rsi, rdx, "Summarization"
    cmp qword [cc_phase], 0
    je buf_append
    LSTR rsi, rdx, "Turn prefix summarization"
    jmp buf_append

; label_failed: "<label> failed: <why>".  in rdi, rsi = why
PRIV label_failed
    ENTER
    mov r12, rdi
    mov r13, rsi
    mov qword [t_b + BUF.len], 0
    lea rdi, [t_b]
    call label
    lea rax, [t_b]
    BFMT rax, " failed: %s", r12, r13
    mov rdi, [t_b + BUF.ptr]
    mov rsi, [t_b + BUF.len]
    call finish_failed
    LEAVE

PRIV label_says                     ; "<label> <rest>".  in rdi, rsi = rest
    ENTER
    mov r12, rdi
    mov r13, rsi
    mov qword [t_b + BUF.len], 0
    lea rdi, [t_b]
    call label
    lea rdi, [t_b]
    mov rsi, r12
    mov rdx, r13
    call buf_append
    mov rdi, [t_b + BUF.ptr]
    mov rsi, [t_b + BUF.len]
    call finish_failed
    LEAVE

; fit_prompt: trim the middle of a prompt that would not fit the window
; (fit_summarization_prompt).  in rdi, rsi = prompt      out rax, rdx
PRIV fit_prompt
    ENTER 64
    mov r12, rdi
    mov r13, rsi
    mov r14, [cb_policy + POLICY.window]
    test r14, r14
    jz .whole
    mov rdi, [cc_req + PROVREQ.system + STR.ptr]
    mov rsi, [cc_req + PROVREQ.system + STR.len]
    call cb_chars
    add rax, 3
    shr rax, 2
    add rax, 32
    add rax, [cc_limit]
    mov rcx, r14
    shr rcx, 4
    mov edx, 1024
    cmp rcx, rdx
    cmova rcx, rdx
    add rax, rcx
    sub r14, rax
    jbe .floor
    cmp r14, 256
    jae .bytes
.floor:
    mov r14d, 256
.bytes:
    add r14, r14                    ; max bytes
    cmp r13, r14
    jbe .whole
    mov qword [t_a + BUF.len], 0
    ; keep the head and the tail of the conversation; the rest of the prompt is whole
    mov rdi, r12
    mov rsi, r13
    LSTR rdx, rcx, "<conversation>", 10
    call str_find
    test rax, rax
    js .generic
    lea r15, [rax + 15]             ; body start
    mov rdi, r12
    mov rsi, r13
    LSTR rdx, rcx, 10, "</conversation>"
    call str_find
    test rax, rax
    js .generic
    mov rbx, rax                    ; body end
    cmp rbx, r15
    jbe .generic
    mov rax, r13
    sub rax, rbx
    add rax, r15                    ; overhead
    mov rcx, rax
    add rcx, 128
    cmp r14, rcx
    jbe .generic
    sub r14, rax                    ; available for the body
    xor edx, edx
    mov rax, r14
    mov ecx, 3
    div rcx
    mov [L(0)], rax                 ; head
    sub r14, rax
    sub r14, 76
    jns .tail_ok
    xor r14d, r14d
.tail_ok:
    mov rax, r15
    add rax, [L(0)]
    call .floor_boundary
    lea rdi, [t_a]
    mov rsi, r12
    mov rdx, rax
    call buf_append
    lea rdi, [t_a]
    LSTR rsi, rdx, 10, 10, "[... earlier middle conversation trimmed to fit summarization context window ...]", 10, 10
    call buf_append
    mov rax, rbx
    sub rax, r14
    cmp rax, r15
    cmovb rax, r15
    call .ceil_boundary
    lea rsi, [r12 + rax]
    mov rdx, r13
    sub rdx, rax
    lea rdi, [t_a]
    call buf_append
    jmp .done
.generic:
    mov rbx, r14
    shr rbx, 1                      ; half
    mov rax, rbx
    call .floor_boundary
    lea rdi, [t_a]
    mov rsi, r12
    mov rdx, rax
    call buf_append
    lea rdi, [t_a]
    LSTR rsi, rdx, 10, 10, "[... middle trimmed to fit summarization context window ...]", 10, 10
    call buf_append
    mov rax, r13
    sub rax, rbx
    call .ceil_boundary
    lea rsi, [r12 + rax]
    mov rdx, r13
    sub rdx, rax
    lea rdi, [t_a]
    call buf_append
.done:
    mov rax, [t_a + BUF.ptr]
    mov rdx, [t_a + BUF.len]
    LEAVE
.whole:
    mov rax, r12
    mov rdx, r13
    LEAVE
.floor_boundary:                    ; rax = offset, moved back to a character boundary
    cmp rax, r13
    jae .fb_end
    mov cl, [r12 + rax]
    and cl, 0xC0
    cmp cl, 0x80
    jne .fb_done
    dec rax
    jmp .floor_boundary
.fb_end:
    mov rax, r13
.fb_done:
    ret
.ceil_boundary:
    cmp rax, r13
    jae .cb_done
    mov cl, [r12 + rax]
    and cl, 0xC0
    cmp cl, 0x80
    jne .cb_done
    inc rax
    jmp .ceil_boundary
.cb_done:
    ret

; add_usage: add a reply's counts and costs to cc_usage.  in rdi = usage node
PRIV add_usage
    ENTER 16
    mov r12, rdi
    cmp qword [cc_usage], 0
    jne .add
    test r12, r12
    jz .out
    lea rdi, [cc_arena]
    mov rsi, r12
    call json_clone
    mov [cc_usage], rax
    jmp .out
.add:
    mov rdi, r12
    call json_first
    mov rbx, rax
.member:
    test rbx, rbx
    jz .cost
    mov rdi, rbx
    call json_i64
    test edx, edx
    jz .next
    mov r13, rax
    mov rdi, [cc_usage]
    mov rsi, [rbx + JN.key]
    mov rdx, [rbx + JN.klen]
    call json_get
    mov rdi, rax
    call json_i64
    test edx, edx
    jz .set
    add r13, rax
.set:
    lea rdi, [cc_arena]
    mov rsi, [cc_usage]
    mov rdx, [rbx + JN.key]
    mov rcx, [rbx + JN.klen]
    mov r8, r13
    call json_set_i64
.next:
    mov rbx, [rbx + JN.next]
    jmp .member
.cost:
    JGET [cc_usage], "cost"
    test rax, rax
    jz .out
    mov r14, rax
    JGET r12, "cost"
    mov rdi, rax
    call json_first
    mov rbx, rax
.money:
    test rbx, rbx
    jz .out
    mov rdi, r14
    mov rsi, [rbx + JN.key]
    mov rdx, [rbx + JN.klen]
    call json_get
    mov rdi, rax
    call json_f64
    movsd [L(0)], xmm0
    mov rdi, rbx
    call json_f64
    addsd xmm0, [L(0)]
    lea rdi, [cc_arena]
    mov rsi, r14
    mov rdx, [rbx + JN.key]
    mov rcx, [rbx + JN.klen]
    call json_set_f64
    mov rbx, [rbx + JN.next]
    jmp .money
.out:
    LEAVE

; on_reply: the provider's callback for a summary.  in rdi = context, rsi = event
PRIV on_reply
    ENTER 16
    mov r12, rsi
    cmp qword [cc_handle], 0
    je .out
    JSTR r12, "type"
    mov r13, rax
    mov r14, rdx
    STREQ r13, r14, "done"
    jnz .last
    STREQ r13, r14, "error"
    jz .out
.last:
    JGET r12, "message"
    mov r15, rax
    test rax, rax
    jnz .got
    mov rdi, [cc_handle]
    call prov_message
    mov r15, rax
.got:
    mov qword [cc_handle], 0
    lea rdi, [cc_arena]
    mov rsi, r15
    call json_clone
    mov [L(0)], rax
    lea rdi, [reply_done]
    mov rsi, [L(0)]
    call loop_defer
.out:
    LEAVE

; reply_done: a summary arrived or failed.  in rdi = assistant message (cc_arena)
PRIV reply_done
    ENTER 32
    mov r12, rdi
    cmp qword [cc_running], 0
    je .out
    cmp qword [cc_aborted], 0
    jne .cancelled
    JSTR r12, "stopReason"
    mov r13, rax
    mov r14, rdx
    test rax, rax
    jz .odd
    STREQ r13, r14, "error"
    jnz .error
    STREQ r13, r14, "aborted"
    jnz .cancelled
    cmp qword [cc_attempt], 0
    je .settled
    EV "summarization_retry_finished"
    mov rdi, rax
    call ag_emit
.settled:
    STREQ r13, r14, "length"
    jz .not_cut
    LSTR rdi, rsi, " failed: generation hit the token cap and the summary is incomplete"
    call label_says
    jmp .out
.not_cut:
    JGET r12, "content"
    mov rdi, rax
    call json_first
    mov rbx, rax
    mov qword [t_a + BUF.len], 0
.block:
    test rbx, rbx
    jz .read
    JSTR rbx, "type"
    mov r15, rax
    mov [L(0)], rdx
    test rax, rax
    jz .next
    STREQ r15, [L(0)], "toolCall"
    jz .not_call
    LSTR rdi, rsi, " attempted to call a tool"
    call label_says
    jmp .out
.not_call:
    STREQ r15, [L(0)], "text"
    jz .next
    JSTR rbx, "text"
    test rax, rax
    jz .next
    lea rdi, [t_a]
    mov rsi, rax
    call buf_append
.next:
    mov rbx, [rbx + JN.next]
    jmp .block
.read:
    STREQ r13, r14, "stop"
    jnz .good
    STREQ r13, r14, "end"
    jnz .good
    mov rdi, r13
    mov rsi, r14
    call label_failed
    jmp .out
.good:
    ; the history replaces the summary so far; a split turn's start is added to it
    mov qword [t_b + BUF.len], 0
    cmp qword [cc_phase], 0
    je .replace
    lea rdi, [t_b]
    mov rsi, [p_summary + STR.ptr]
    mov rdx, [p_summary + STR.len]
    call buf_append
    lea rdi, [t_b]
    LSTR rsi, rdx, 10, 10, "---", 10, 10, "**Turn Context (split turn):**", 10, 10
    call buf_append
.replace:
    lea rdi, [t_b]
    mov rsi, [t_a + BUF.ptr]
    mov rdx, [t_a + BUF.len]
    call buf_append
    lea rdi, [p_summary]
    lea rsi, [t_b]
    call keep_text
    ; the usage of a split turn's summary is added to zero when there was no history
    cmp qword [cc_phase], 0
    je .count
    cmp qword [p_hist + STR.len], 0
    jne .count
    call zero_usage
.count:
    JGET r12, "usage"
    mov rdi, rax
    call add_usage
    cmp qword [cc_phase], 0
    jne .complete
    cmp qword [p_pref + STR.len], 0
    je .complete
    mov qword [cc_phase], 1
    mov qword [cc_attempt], 0
    call send
    jmp .out
.complete:
    call commit
    jmp .out
.error:
    cmp byte [ag_auto_retry], 0
    je .give_up
    mov rdi, r12
    mov rsi, [cc_attempt]
    inc rsi
    call ctx_retry
    test rax, rax
    js .give_up
    mov r15, rax
    mov rbx, rdx                    ; tries
    inc qword [cc_attempt]
    EV "summarization_retry_scheduled"
    mov r13, rax
    lea rdi, [a_evt]
    JSETI rdi, r13, "attempt", [cc_attempt]
    lea rdi, [a_evt]
    JSETI rdi, r13, "maxAttempts", rbx
    lea rdi, [a_evt]
    JSETI rdi, r13, "delayMs", r15
    JGET r12, "errorMessage"
    mov rdi, rax
    call ag_clone
    lea rdi, [a_evt]
    JSETN rdi, r13, "errorMessage", rax
    mov rdi, r13
    call ag_emit
    mov rdi, r15
    lea rsi, [retry]
    xor edx, edx
    call loop_timer_add
    mov [cc_timer], rax
    jmp .out
.give_up:
    cmp qword [cc_attempt], 0
    je .said
    EV "summarization_retry_finished"
    mov rdi, rax
    call ag_emit
.said:
    JSTR r12, "errorMessage"
    mov rdi, rax
    mov rsi, rdx
    call label_failed
    jmp .out
.odd:
    LSTR rdi, rsi, "the reply had no stop reason"
    call label_failed
    jmp .out
.cancelled:
    LSTR rdi, rsi, "Compaction cancelled"
    call finish_failed
.out:
    LEAVE

PRIV retry
    ENTER
    mov qword [cc_timer], 0
    ; the member order of the Rust version: source, reason, type
    EV "summarization_retry_attempt_start"   ; resets a_evt
    lea rdi, [a_evt]
    call json_new_obj
    mov r12, rax
    EVS r12, "source", "compaction"
    lea rdi, [a_evt]
    JSETS rdi, r12, "reason", [cc_reason + STR.ptr], [cc_reason + STR.len]
    EVS r12, "type", "summarization_retry_attempt_start"
    mov rdi, r12
    call ag_emit
    call send
    LEAVE

; zero_usage: cc_usage = a usage of nothing
PRIV zero_usage
    ENTER
    lea rdi, [cc_arena]
    LSTR rsi, rdx, '{"input":0,"output":0,"cacheRead":0,"cacheWrite":0,"reasoning":0,"totalTokens":0,"cost":{"input":0,"output":0,"cacheRead":0,"cacheWrite":0,"total":0}}'
    call json_parse
    mov [cc_usage], rax
    LEAVE

; ---- the checkpoint ----

; file_list: "<tag>\n a \n b\n</tag>".  in rdi = BUF*, rsi, rdx = tag, rcx = array
PRIV file_list
    ENTER
    mov r12, rdi
    mov r13, rsi
    mov r14, rdx
    mov rdi, rcx
    call json_first
    mov rbx, rax
    test rax, rax
    jz .out
    BFMT r12, "%c%c<%s>", 10, 10, r13, r14
.path:
    test rbx, rbx
    jz .close
    mov rdi, r12
    mov esi, 10
    call buf_byte
    mov rdi, rbx
    call json_str
    mov rdi, r12
    mov rsi, rax
    call buf_append
    mov rbx, [rbx + JN.next]
    jmp .path
.close:
    BFMT r12, "%c</%s>", 10, r13, r14
.out:
    LEAVE

; commit: append the checkpoint to the session and report it.
PRIV commit
    ENTER 64
    cmp qword [p_doc + STR.len], 0
    jne .logged
    mov qword [t_a + BUF.len], 0
    lea rdi, [t_a]
    mov rsi, [p_summary + STR.ptr]
    mov rdx, [p_summary + STR.len]
    call buf_append
    lea rdi, [t_a]
    LSTR rsi, rdx, "read-files"
    mov rcx, [p_read]
    call file_list
    lea rdi, [t_a]
    LSTR rsi, rdx, "modified-files"
    mov rcx, [p_modified]
    call file_list
    lea rdi, [p_summary]
    lea rsi, [t_a]
    call keep_text
    jmp .make
.logged:
    ; save the work log before the context is made smaller
    lea rdi, [p_summary]
    lea rsi, [p_doc]
    lea rdx, [cc_arena]
    call ci_save                    ; rax = path node or -E_MSG; extends the summary
    test rax, rax
    jns .saved
    mov rdi, rax
    call err_text
    mov rdi, rax
    mov rsi, rdx
    call finish_failed
    jmp .out
.saved:
    mov [L(40)], rax
.make:
    lea rdi, [cc_arena]
    call json_new_obj
    mov r12, rax                    ; the result
    lea rdi, [cc_arena]
    JSETS rdi, r12, "summary", [p_summary + STR.ptr], [p_summary + STR.len]
    lea rdi, [cc_arena]
    JSETS rdi, r12, "firstKeptEntryId", [p_kept + STR.ptr], [p_kept + STR.len]
    lea rdi, [cc_arena]
    JSETI rdi, r12, "tokensBefore", [p_before]
    cmp qword [p_doc + STR.len], 0
    jne .details
    cmp qword [cc_usage], 0
    jne .usage
    call zero_usage
.usage:
    lea rdi, [cc_arena]
    JSETN rdi, r12, "usage", [cc_usage]
.details:
    lea rdi, [cc_arena]
    call json_new_obj
    mov r13, rax
    lea rdi, [cc_arena]
    JSETN rdi, r13, "readFiles", [p_read]
    lea rdi, [cc_arena]
    JSETN rdi, r13, "modifiedFiles", [p_modified]
    cmp qword [p_doc + STR.len], 0
    je .no_log
    lea rdi, [cc_arena]
    JSETN rdi, r13, "workDocument", [L(40)]
.no_log:
    lea rdi, [cc_arena]
    JSETN rdi, r12, "details", r13
    ; the session entry: the result, when, and the system prompt as it stood
    lea rdi, [cc_arena]
    mov rsi, r12
    call json_clone
    mov r14, rax
    lea rdi, [cc_arena]
    KSTR rdi, r14, "type", "compaction"
    call time_now_ms
    mov rbx, rax
    mov rdi, rax
    lea rsi, [L(0)]
    call time_iso
    lea rdi, [cc_arena]
    lea rsi, [L(0)]
    mov edx, 24
    call json_new_str_copy
    lea rdi, [cc_arena]
    JSETN rdi, r14, "timestamp", rax
    lea rdi, [cc_arena]
    call ag_context
    lea rdi, [cc_arena]
    mov rsi, rax
    mov rdx, rbx
    call ca_system
    test rax, rax
    jz .no_system
    lea rdi, [cc_arena]
    JSETN rdi, r14, "systemMessage", rax
.no_system:
    lea rdi, [cc_arena]
    JSETB rdi, r14, "fromHook", 0
    mov rdi, r14
    call cw_cancel
    mov rdi, r14
    call sess_append
    test rax, rax
    js .unsaved
    ; what the next request will carry
    lea rdi, [cc_arena]
    call ag_context
    mov r13, rax
    mov rdi, rax
    call json_first
    mov rbx, rax
    xor r15d, r15d
.after:
    test rbx, rbx
    jz .measured
    mov rdi, rbx
    call cb_msg_tokens
    add r15, rax
    mov rbx, [rbx + JN.next]
    jmp .after
.measured:
    mov qword [cb_policy + POLICY.telemetry], 0
    lea rdi, [cc_arena]
    mov rsi, r13
    mov rdx, 0
    mov rcx, [ag_defs]
    mov r8, r15
    call cb_fit_messages
    shr rdx, 2
    sub r15, rdx
    lea rdi, [cc_arena]
    JSETI rdi, r12, "estimatedTokensAfter", r15
    mov rdi, r12
    call finish
    jmp .out
.unsaved:
    mov rdi, rax
    call err_text
    mov rdi, rax
    mov rsi, rdx
    call finish_failed
.out:
    LEAVE

; ---- the outside ----

; cc_start: start a compaction.
; in  rdi, rsi = reason (kept), rdx, rcx = instructions or 0, r8 = callback(rdi = context,
;     rsi = result node or 0), r9 = context; cc_will says whether a retry follows
; out rax = 0: the callback runs from the loop; or negative: one is running
FUNC cc_start
    ENTER 16
    cmp qword [cc_running], 0
    jne .busy
    mov [cc_reason + STR.ptr], rdi
    mov [cc_reason + STR.len], rsi
    mov [cc_cb], r8
    mov [cc_cbctx], r9
    mov r12, rdx
    mov r13, rcx
    mov qword [cc_running], 1
    mov qword [cc_aborted], 0
    mov qword [cc_started], 0
    mov qword [cc_attempt], 0
    mov qword [cc_phase], 0
    mov qword [cc_usage], 0
    mov qword [cc_handle], 0
    mov qword [cc_timer], 0
    mov qword [cc_error + BUF.len], 0
    mov qword [t_b + BUF.len], 0
    test r12, r12
    jz .no_focus
    lea rdi, [t_b]
    mov rsi, r12
    mov rdx, r13
    call buf_append
.no_focus:
    ; a manual compaction announces itself before it looks
    STREQ [cc_reason + STR.ptr], [cc_reason + STR.len], "manual"
    jz .hold
    call emit_start
.hold:
    call agent_busy
    test eax, eax
    jnz .plan
    call sess_hold
    test rax, rax
    js .held
    mov [cc_hold], rax
.plan:
    STREQ [cc_reason + STR.ptr], [cc_reason + STR.len], "idle"
    setnz al
    movzx edi, al
    call plan
    test rax, rax
    js .nothing
    cmp qword [cc_started], 0
    jne .announced
    call emit_start
.announced:
    cmp qword [cc_aborted], 0
    jne .cancelled
    cmp qword [p_doc + STR.len], 0
    jne .local
    cmp qword [ag_model], 0
    je .no_model
    cmp qword [p_hist + STR.len], 0
    jne .send
    mov qword [cc_phase], 1
    cmp qword [p_pref + STR.len], 0
    je .local
.send:
    call send
    jmp .ok
.local:
    call commit
    jmp .ok
.cancelled:
    LSTR rdi, rsi, "Compaction cancelled"
    call finish_failed
    jmp .ok
.no_model:
    LSTR rdi, rsi, "No model selected"
    call finish_failed
    jmp .ok
.held:
    mov rdi, rax
    call err_text
    mov rdi, rax
    mov rsi, rdx
    call finish_failed
    jmp .ok
.nothing:
    xor edi, edi
    call finish
.ok:
    xor eax, eax
    LEAVE
.busy:
    mov rax, -E_MSG
    LEAVE

; cc_busy: out eax = 1 while a compaction runs
FUNC cc_busy
    mov eax, [cc_running]
    ret

; cc_cancel: stop the running compaction, if any; its end is still reported
FUNC cc_cancel
    ENTER
    cmp qword [cc_running], 0
    je .out
    mov qword [cc_aborted], 1
    cmp qword [cc_handle], 0
    je .timer
    mov rdi, [cc_handle]
    call prov_cancel
    jmp .out
.timer:
    cmp qword [cc_timer], 0
    je .out
    mov rdi, [cc_timer]
    call loop_timer_del
    mov qword [cc_timer], 0
    LSTR rdi, rsi, "Compaction cancelled"
    call finish_failed
.out:
    LEAVE
