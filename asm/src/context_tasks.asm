; The todo list, goal mode and the tool family they share with the scheduler
; (tasks_loop.rs; the /todo and /goal texts of interactive.rs).
%include "src/context.inc"
%include "src/agent.inc"
API cj_command, cj_tool, sutil_is

DEFAULT_GOAL_MAX equ 8

section .rodata
EMBED context_tools, "src/context_tools.json"

section .bss
alignb 8
st_text:    resb BUF_size           ; a status word, lower case
td_arena:   resb ARENA_size * 2
td_cur:     resq 1                  ; which arena holds the list
td_items:   resq 1                  ; array of {id, title, status, verified, note?}
td_before:  resq 1                  ; titles listed before the goal began
td_cancel:  resb STR_size           ; objective of a cancelled goal not yet told
td_next:    resq 1                  ; last generated number
td_stale:   resq 1                  ; reload from the session before use
td_loaded:  resq 1
g_on:       resq 1
g_max:      resq 1
g_used:     resq 1
g_asked:    resq 1
g_stopped:  resq 1
g_objective: resb STR_size
g_arena:    resb ARENA_size
ct_arena:   resb ARENA_size         ; tool results and messages
ct_out:     resb BUF_size
ct_text:    resb BUF_size
ct_set:     resb TOOLSET_size

section .text

%macro FAILT 1
    LSTR rdi, rsi, %1
    call say_error
    jmp .out
%endmacro

PRIV arena_of                       ; in rdi = 0/1   out rax = that arena
    imul rax, rdi, ARENA_size
    lea rdx, [td_arena]
    add rax, rdx
    ret

PRIV cur_arena
    mov rdi, [td_cur]
    jmp arena_of

PRIV other_arena
    mov rdi, [td_cur]
    xor rdi, 1
    jmp arena_of

PRIV say_error                      ; in rdi, rsi = text    ct_out = it, rcx = 1
    push r12
    push r13
    sub rsp, 8
    mov r12, rdi
    mov r13, rsi
    mov qword [ct_out + BUF.len], 0
    lea rdi, [ct_out]
    mov rsi, r12
    mov rdx, r13
    call buf_append
    mov ecx, 1
    add rsp, 8
    pop r13
    pop r12
    ret

; str_member: a trimmed, non-empty string member.  in rdi = node, rsi, rdx = key
; out rax, rdx = text; rax = 0 when absent or empty
PRIV str_member
    sub rsp, 8
    call json_get_str
    test rax, rax
    jz .out
    mov rdi, rax
    mov rsi, rdx
    call str_trim
    test rdx, rdx
    jnz .out
    xor eax, eax
.out:
    add rsp, 8
    ret

%macro SMEMBER 2
    mov rdi, %1
    LSTR rsi, rdx, %2
    call str_member
%endmacro

; number_id: "t<N>" -> N.  in rdi, rsi = id     out rax = N, edx = 1
PRIV number_id
    cmp rsi, 2
    jb .no
    cmp byte [rdi], 't'
    jne .no
    inc rdi
    dec rsi
    jmp str_to_u64
.no:
    xor edx, edx
    ret

; status_of: in rdi, rsi = text     out rax = 0..3, or -1
PRIV status_of
    ENTER
    mov r12, rdi
    mov r13, rsi
    call str_trim
    mov r12, rax
    mov r13, rdx
    mov qword [st_text + BUF.len], 0
    lea rdi, [st_text]
    mov rsi, r12
    mov rdx, r13
    call str_lower
    mov r12, [st_text + BUF.ptr]
    mov r13, [st_text + BUF.len]
%macro IS 2
    STREQ r12, r13, %1
    mov eax, %2
    jnz .out
%endmacro
    IS "pending", 0
    IS "todo", 0
    IS "open", 0
    IS "in_progress", 1
    IS "in-progress", 1
    IS "active", 1
    IS "working", 1
    IS "done", 2
    IS "completed", 2
    IS "complete", 2
    IS "blocked", 3
    mov rax, -1
.out:
    LEAVE

PRIV status_name                    ; in edi = 0..3    out rax, rdx
    LSTR rax, rdx, "pending"
    cmp edi, 1
    jb .out
    LSTR rax, rdx, "in_progress"
    je .out
    LSTR rax, rdx, "done"
    cmp edi, 2
    je .out
    LSTR rax, rdx, "blocked"
.out:
    ret

PRIV item_status                    ; in rdi = item    out rax = 0..3
    ENTER
    JSTR rdi, "status"
    mov rdi, rax
    mov rsi, rdx
    call status_of
    LEAVE

PRIV item_verified                  ; in rdi = item    out eax
    ENTER
    JGET rdi, "verified"
    mov rdi, rax
    xor esi, esi
    call json_bool
    LEAVE

; bad_status: "Invalid todo status `x` (expected ...)".  in rdi, rsi = the given text
PRIV bad_status
    ENTER
    mov r12, rdi
    mov r13, rsi
    call str_trim
    mov r12, rax
    mov r13, rdx
    mov qword [ct_text + BUF.len], 0
    lea rdi, [ct_text]
    mov rsi, r12
    mov rdx, r13
    call str_lower
    mov qword [ct_out + BUF.len], 0
    lea rax, [ct_out]
    BFMT rax, "Invalid todo status `%s` (expected pending, in_progress, done, or blocked)", qword [ct_text + BUF.ptr], qword [ct_text + BUF.len]
    mov ecx, 1
    LEAVE

; item_from: a normalized item.  in rdi = ARENA*, rsi = source, rdx, rcx = fallback id
; out rax = item, or 0 with the reason in ct_out
PRIV item_from
    ENTER 64
    mov r12, rdi
    mov r13, rsi
    mov [L(0)], rdx
    mov [L(8)], rcx
    JSTR r13, "title"
    test rax, rax
    jnz .title
    JSTR r13, "text"
.title:
    test rax, rax
    jz .untitled
    mov rdi, rax
    mov rsi, rdx
    call str_trim
    test rdx, rdx
    jz .untitled
    mov r14, rax
    mov r15, rdx
    SMEMBER r13, "id"
    test rax, rax
    jnz .id
    JGET r13, "id"
    mov rdi, rax
    call json_i64
    test edx, edx
    jz .fallback
    test rax, rax
    js .fallback
    mov [L(16)], rax
    mov qword [ct_text + BUF.len], 0
    lea rdi, [ct_text]
    mov rsi, rax
    call buf_u64
    mov rax, [ct_text + BUF.ptr]
    mov rdx, [ct_text + BUF.len]
    jmp .id
.fallback:
    mov rax, [L(0)]
    mov rdx, [L(8)]
.id:
    mov rdi, r12
    mov rsi, rax
    call arena_dup
    mov [L(0)], rax
    mov [L(8)], rdx
    mov qword [L(16)], 0            ; status
    JSTR r13, "status"
    test rax, rax
    jz .status
    mov [L(24)], rax
    mov [L(32)], rdx
    mov rdi, rax
    mov rsi, rdx
    call status_of
    test rax, rax
    js .bad
    mov [L(16)], rax
.status:
    mov rdi, r12
    call json_new_obj
    mov rbx, rax
    JSETS r12, rbx, "id", [L(0)], [L(8)]
    mov rdi, r12
    mov rsi, r14
    mov rdx, r15
    call arena_dup
    mov r14, rax
    JSETS r12, rbx, "title", r14, r15
    mov rdi, [L(16)]
    call status_name
    mov r14, rax
    mov r15, rdx
    JSETS r12, rbx, "status", r14, r15
    JGET r13, "verified"
    mov rdi, rax
    xor esi, esi
    call json_bool
    mov r14d, eax
    JSETB r12, rbx, "verified", r14
    SMEMBER r13, "note"
    test rax, rax
    jz .done
    mov rdi, r12
    mov rsi, rax
    call arena_dup
    mov r14, rax
    mov r15, rdx
    JSETS r12, rbx, "note", r14, r15
.done:
    mov rax, rbx
    LEAVE
.bad:
    mov rdi, [L(24)]
    mov rsi, [L(32)]
    call bad_status
    xor eax, eax
    LEAVE
.untitled:
    LSTR rdi, rsi, "Todo item requires a non-empty `title`"
    call say_error
    xor eax, eax
    LEAVE

; find_id: the item with exactly this id.  in rdi = array, rsi, rdx = id
; out rax = item or 0
PRIV find_id
    ENTER
    mov r13, rsi
    mov r14, rdx
    call json_first
    mov rbx, rax
.item:
    test rbx, rbx
    jz .out
    JSTR rbx, "id"
    mov rdi, rax
    mov rsi, rdx
    mov rdx, r13
    mov rcx, r14
    call str_eq
    test eax, eax
    jnz .out
    mov rbx, [rbx + JN.next]
    jmp .item
.out:
    mov rax, rbx
    LEAVE

; generated: "t<n>" into ct_text.  in rdi = n     out rax, rdx
PRIV generated
    ENTER
    mov r12, rdi
    mov qword [ct_text + BUF.len], 0
    lea rdi, [ct_text]
    mov esi, 't'
    call buf_byte
    lea rdi, [ct_text]
    mov rsi, r12
    call buf_u64
    mov rax, [ct_text + BUF.ptr]
    mov rdx, [ct_text + BUF.len]
    LEAVE

; fresh_id: the next free generated id, counting td_next up.  in rdi = items  out rax, rdx
PRIV fresh_id
    ENTER
    mov r12, rdi
.next:
    inc qword [td_next]
    mov rdi, [td_next]
    call generated
    mov r13, rax
    mov r14, rdx
    mov rdi, r12
    mov rsi, rax
    call find_id
    test rax, rax
    jnz .next
    mov rax, r13
    mov rdx, r14
    LEAVE

; bump: keep td_next past a "t<n>" id.  in rdi = item
PRIV bump
    ENTER
    JSTR rdi, "id"
    mov rdi, rax
    mov rsi, rdx
    call number_id
    test edx, edx
    jz .out
    cmp rax, [td_next]
    jbe .out
    mov [td_next], rax
.out:
    LEAVE

; summary: format_summary into ct_out.  in rdi = items
PRIV summary
    ENTER 32
    mov r12, rdi
    mov qword [ct_out + BUF.len], 0
    call json_len
    mov r13, rax
    test rax, rax
    jnz .count
    lea rdi, [ct_out]
    LSTR rsi, rdx, "No todos yet."
    call buf_append
    jmp .out
.count:
    mov rdi, r12
    call json_first
    mov rbx, rax
    xor r14d, r14d
.done_count:
    test rbx, rbx
    jz .head
    mov rdi, rbx
    call item_status
    cmp rax, 2
    sete al
    movzx eax, al
    add r14, rax
    mov rbx, [rbx + JN.next]
    jmp .done_count
.head:
    lea rax, [ct_out]
    BFMT rax, "Todos (%u/%u done):", r14, r13
    mov rdi, r12
    call json_first
    mov rbx, rax
.line:
    test rbx, rbx
    jz .out
    mov rdi, rbx
    call item_status
    mov r14, rax
    LSTR r12, r13, 10, "  ○ ["
    cmp r14, 1
    jb .icon
    LSTR r12, r13, 10, "  ● ["
    je .icon
    LSTR r12, r13, 10, "  ✓ ["
    cmp r14, 2
    je .icon
    LSTR r12, r13, 10, "  ✕ ["
.icon:
    lea rdi, [ct_out]
    mov rsi, r12
    mov rdx, r13
    call buf_append
    JSTR rbx, "id"
    mov r12, rax
    mov r13, rdx
    JSTR rbx, "title"
    mov [L(0)], rax
    mov [L(8)], rdx
    lea rax, [ct_out]
    BFMT rax, "%s] %s", r12, r13, qword [L(0)], qword [L(8)]
    cmp r14, 2
    jne .note
    mov rdi, rbx
    call item_verified
    test eax, eax
    jz .note
    lea rdi, [ct_out]
    LSTR rsi, rdx, " [verified]"
    call buf_append
.note:
    JSTR rbx, "note"
    test rax, rax
    jz .next
    mov r12, rax
    mov r13, rdx
    lea rax, [ct_out]
    BFMT rax, " — %s", r12, r13
.next:
    mov rbx, [rbx + JN.next]
    jmp .line
.out:
    LEAVE

; ---- the state ----

PRIV reset_list                     ; an empty list in the current arena
    ENTER
    call cur_arena
    mov r12, rax
    mov rdi, rax
    call arena_reset
    mov rdi, r12
    call json_new_arr
    mov [td_items], rax
    mov rdi, r12
    call json_new_arr
    mov [td_before], rax
    mov qword [td_cancel + STR.len], 0
    mov qword [td_next], 0
    LEAVE

; ct_restore: the list of the current branch: its latest saved copy
FUNC ct_restore
    ENTER 16
    cmp qword [td_loaded], 0
    je .load
    cmp qword [td_stale], 0
    je .out
.load:
    mov qword [td_loaded], 1
    mov qword [td_stale], 0
    call reset_list
    lea rdi, [ct_arena]
    call arena_reset
    lea rdi, [ct_arena]
    call sess_branch
    mov rdi, rax
    call json_first
    mov rbx, rax
    xor r12d, r12d
.entry:
    test rbx, rbx
    jz .found
    mov rdi, rbx
    LSTR rsi, rdx, "type"
    LSTR rcx, r8, "custom"
    call sutil_is
    test eax, eax
    jz .next
    mov rdi, rbx
    LSTR rsi, rdx, "customType"
    LSTR rcx, r8, "typo.todos"
    call sutil_is
    test eax, eax
    jz .next
    JGET rbx, "data"
    mov r12, rax
.next:
    mov rbx, [rbx + JN.next]
    jmp .entry
.found:
    test r12, r12
    jz .out
    call cur_arena
    mov r15, rax
    SMEMBER r12, "cancelledGoal"
    test rax, rax
    jz .items
    mov rdi, r15
    mov rsi, rax
    call arena_dup
    mov [td_cancel + STR.ptr], rax
    mov [td_cancel + STR.len], rdx
.items:
    JGET r12, "items"
    mov rdi, rax
    call json_first
    mov rbx, rax
.item:
    test rbx, rbx
    jz .out
    mov rdi, [td_items]
    call json_len
    lea rdi, [rax + 1]
    call generated
    mov rcx, rdx
    mov rdx, rax
    mov rdi, r15
    mov rsi, rbx
    call item_from
    test rax, rax
    jz .skip
    mov r14, rax
    mov rdi, rax
    call bump
    mov rdi, [td_items]
    mov rsi, r14
    call json_push
.skip:
    mov rbx, [rbx + JN.next]
    jmp .item
.out:
    LEAVE

FUNC ctx_session_changed
    mov qword [td_stale], 1
    ret

; save: append the list to the session
PRIV save
    ENTER
    lea rdi, [ct_arena]
    call json_new_obj
    mov r12, rax
    lea rdi, [ct_arena]
    KSTR rdi, r12, "type", "custom"
    lea rdi, [ct_arena]
    KSTR rdi, r12, "customType", "typo.todos"
    lea rdi, [ct_arena]
    call json_new_obj
    mov r13, rax
    lea rdi, [ct_arena]
    JSETN rdi, r12, "data", r13
    lea rdi, [ct_arena]
    mov rsi, [td_items]
    call json_clone
    lea rdi, [ct_arena]
    JSETN rdi, r13, "items", rax
    cmp qword [td_cancel + STR.len], 0
    je .append
    lea rdi, [ct_arena]
    JSETS rdi, r13, "cancelledGoal", [td_cancel + STR.ptr], [td_cancel + STR.len]
.append:
    mov rdi, r12
    call sess_append
    ; our own entry does not make the list stale
    mov qword [td_stale], 0
    LEAVE

; todo_id: the `id` argument of update, toggle and remove, resolved to an item.
; in  rdi = items, rsi = args, rdx, rcx = action     out rax = item, or 0 with ct_out set
PRIV todo_id
    ENTER 48
    mov r12, rdi
    mov r13, rsi
    mov [L(0)], rdx
    mov [L(8)], rcx
    SMEMBER r13, "id"
    test rax, rax
    jnz .given
    JGET r13, "id"
    mov rdi, rax
    call json_i64
    test edx, edx
    jz .required
    test rax, rax
    js .required
    mov qword [ct_text + BUF.len], 0
    lea rdi, [ct_text]
    mov rsi, rax
    call buf_u64
    mov rax, [ct_text + BUF.ptr]
    mov rdx, [ct_text + BUF.len]
.given:
    lea rdi, [ct_arena]
    mov rsi, rax
    call arena_dup
    mov r14, rax
    mov r15, rdx
    mov rdi, r12
    mov rsi, r14
    mov rdx, r15
    call find_id
    test rax, rax
    jnz .out
    ; a bare number also addresses a generated id
    mov rdi, r14
    mov rsi, r15
    call str_to_u64
    test edx, edx
    jz .missing
    mov rdi, rax
    call generated
    mov rdi, r12
    mov rsi, rax
    call find_id
    test rax, rax
    jnz .out
.missing:
    mov qword [ct_out + BUF.len], 0
    lea rax, [ct_out]
    BFMT rax, "Todo item `%s` not found", r14, r15
    jmp .none
.required:
    mov qword [ct_out + BUF.len], 0
    lea rax, [ct_out]
    BFMT rax, 'todo(action="%s") requires `id`', qword [L(0)], qword [L(8)]
.none:
    xor eax, eax
.out:
    LEAVE

; ct_todo: run one todo call (TodoList::execute) and save what it changed.
; in  rdi = arguments     out rax, rdx = text, rcx = 1 for an error
FUNC ct_todo
    ENTER 96
    mov r12, rdi
    lea rdi, [ct_arena]
    call arena_reset
    call ct_restore
    ; the action, trimmed and lower case
    JSTR r12, "action"
    test rax, rax
    jnz .action
    LSTR rax, rdx, "list"
.action:
    mov rdi, rax
    mov rsi, rdx
    call str_trim
    mov r14, rax
    mov r15, rdx
    mov qword [ct_text + BUF.len], 0
    lea rdi, [ct_text]
    mov rsi, r14
    mov rdx, r15
    call str_lower
    lea rdi, [ct_arena]
    lea rsi, [ct_text]
    call buf_dup
    mov r14, rax
    mov r15, rdx
    STREQ r14, r15, "list"
    jz .mutate
    mov rdi, [td_items]
    call summary
    jmp .ok
.mutate:
    ; work on a copy, so that a failed call changes nothing
    call other_arena
    mov rbx, rax
    mov rdi, rax
    call arena_reset
    mov rdi, rbx
    mov rsi, [td_items]
    call json_clone
    mov r13, rax                    ; items
    mov rax, [td_next]
    mov [L(0)], rax                 ; to go back to
    STREQ r14, r15, "clear"
    jz .set
    mov rdi, rbx
    call json_new_arr
    mov r13, rax
    jmp .commit
.set:
    STREQ r14, r15, "set"
    jz .add
    JGET r12, "items"
    mov [L(8)], rax
    mov rdi, rax
    call json_type
    cmp eax, JT_ARR
    jne .no_items
    mov rdi, rbx
    call json_new_arr
    mov r13, rax
    mov rdi, [L(8)]
    call json_first
    mov [L(16)], rax                ; source item
    mov qword [L(24)], 0            ; its index
    mov qword [L(32)], 0            ; largest t<n>
.each:
    mov rax, [L(16)]
    test rax, rax
    jz .all
    mov rdi, [L(24)]
    inc rdi
    mov [L(24)], rdi
    call generated
    mov rcx, rdx
    mov rdx, rax
    mov rdi, rbx
    mov rsi, [L(16)]
    call item_from
    test rax, rax
    jz .fail
    mov [L(40)], rax
    JSTR rax, "id"
    mov rdi, r13
    mov rsi, rax
    call find_id
    test rax, rax
    jz .unique
    mov rdi, r13
    call json_len
    mov [L(48)], rax
.renumber:
    inc qword [L(48)]
    mov rdi, [L(48)]
    call generated
    mov [L(56)], rax
    mov [L(64)], rdx
    mov rdi, r13
    mov rsi, rax
    call find_id
    test rax, rax
    jnz .renumber
    mov rdi, rbx
    mov rsi, [L(56)]
    mov rdx, [L(64)]
    call arena_dup
    mov [L(56)], rax
    JSETS rbx, qword [L(40)], "id", [L(56)], [L(64)]
.unique:
    JSTR qword [L(40)], "id"
    mov rdi, rax
    mov rsi, rdx
    call number_id
    test edx, edx
    jz .keep
    cmp rax, [L(32)]
    jbe .keep
    mov [L(32)], rax
.keep:
    mov rdi, r13
    mov rsi, [L(40)]
    call json_push
    mov rax, [L(16)]
    mov rax, [rax + JN.next]
    mov [L(16)], rax
    jmp .each
.all:
    mov rdi, r13
    call json_len
    cmp rax, [L(32)]
    cmovb rax, [L(32)]
    mov [td_next], rax
    jmp .commit
.add:
    STREQ r14, r15, "add"
    jz .change
    mov rdi, r13
    call fresh_id
    mov rcx, rdx
    mov rdx, rax
    mov rdi, rbx
    mov rsi, r12
    call item_from
    test rax, rax
    jz .fail
    mov [L(40)], rax
    JSTR rax, "id"
    mov rdi, r13
    mov rsi, rax
    call find_id
    test rax, rax
    jz .new_id
    mov rdi, r13
    call fresh_id
    mov rdi, rbx
    mov rsi, rax
    call arena_dup
    mov [L(56)], rax
    mov [L(64)], rdx
    JSETS rbx, qword [L(40)], "id", [L(56)], [L(64)]
    jmp .push_new
.new_id:
    mov rdi, [L(40)]
    call bump
.push_new:
    mov rdi, r13
    mov rsi, [L(40)]
    call json_push
    jmp .commit
.change:
    mov qword [L(8)], 0             ; 0 update, 1 toggle, 2 remove
    STREQ r14, r15, "update"
    jnz .target
    mov qword [L(8)], 1
    STREQ r14, r15, "toggle"
    jnz .target
    mov qword [L(8)], 2
    STREQ r14, r15, "remove"
    jz .unknown
.target:
    mov rdi, r13
    mov rsi, r12
    mov rdx, r14
    mov rcx, r15
    call todo_id
    test rax, rax
    jz .fail
    mov [L(40)], rax                ; the item
    cmp qword [L(8)], 1
    je .toggle
    ja .remove
    ; update
    mov rdi, rax
    call item_status
    mov [L(16)], rax                ; before
    mov [L(24)], rax                ; after
    JSTR r12, "title"
    test rax, rax
    jnz .new_title
    JSTR r12, "text"
    test rax, rax
    jz .status
.new_title:
    mov rdi, rax
    mov rsi, rdx
    call str_trim
    test rdx, rdx
    jz .status
    mov rdi, rbx
    mov rsi, rax
    call arena_dup
    mov [L(48)], rax
    mov [L(56)], rdx
    JSETS rbx, qword [L(40)], "title", [L(48)], [L(56)]
.status:
    JSTR r12, "status"
    test rax, rax
    jz .note
    mov [L(48)], rax
    mov [L(56)], rdx
    mov rdi, rax
    mov rsi, rdx
    call status_of
    test rax, rax
    js .bad_status
    mov [L(24)], rax
    mov rdi, rax
    call status_name
    mov [L(48)], rax
    mov [L(56)], rdx
    JSETS rbx, qword [L(40)], "status", [L(48)], [L(56)]
.note:
    JSTR r12, "note"
    test rax, rax
    jz .verified
    mov rdi, rax
    mov rsi, rdx
    call str_trim
    test rdx, rdx
    jz .drop_note
    mov rdi, rbx
    mov rsi, rax
    call arena_dup
    mov [L(48)], rax
    mov [L(56)], rdx
    JSETS rbx, qword [L(40)], "note", [L(48)], [L(56)]
    jmp .verified
.drop_note:
    mov rdi, [L(40)]
    LSTR rsi, rdx, "note"
    call json_remove
.verified:
    JGET r12, "verified"
    mov rdi, rax
    call json_type
    cmp eax, JT_BOOL
    jne .reopened
    JGET r12, "verified"
    mov rdi, rax
    xor esi, esi
    call json_bool
    mov [L(48)], rax
    JSETB rbx, qword [L(40)], "verified", [L(48)]
.reopened:
    ; a finished task opened again loses its proof unless it was given again
    cmp qword [L(16)], 2
    jne .commit
    cmp qword [L(24)], 2
    je .commit
    JGET r12, "verified"
    mov rdi, rax
    call json_type
    cmp eax, JT_NULL
    ja .commit
    JSETB rbx, qword [L(40)], "verified", 0
    jmp .commit
.toggle:
    mov rdi, rax
    call item_status
    cmp rax, 2
    je .reopen
    LSTR r8, r9, "done"
    JSETS rbx, qword [L(40)], "status", r8, r9
    jmp .commit
.reopen:
    LSTR r8, r9, "pending"
    JSETS rbx, qword [L(40)], "status", r8, r9
    JSETB rbx, qword [L(40)], "verified", 0
    jmp .commit
.remove:
    mov rdi, r13
    call json_first
    mov [L(16)], rax
    mov rdi, rbx
    call json_new_arr
    mov r13, rax
.rest:
    mov rsi, [L(16)]
    test rsi, rsi
    jz .commit
    mov rax, [rsi + JN.next]
    mov [L(16)], rax
    cmp rsi, [L(40)]
    je .rest
    mov qword [rsi + JN.next], 0
    mov rdi, r13
    call json_push
    jmp .rest
.commit:
    ; everything the list keeps moves to the other arena
    mov rdi, rbx
    mov rsi, [td_before]
    call json_clone
    mov [td_before], rax
    mov rdi, rbx
    mov rsi, [td_cancel + STR.ptr]
    mov rdx, [td_cancel + STR.len]
    call arena_dup
    mov [td_cancel + STR.ptr], rax
    mov [td_items], r13
    xor qword [td_cur], 1
    call save
    mov rdi, [td_items]
    call summary
.ok:
    xor ecx, ecx
    jmp .out
.no_items:
    LSTR rdi, rsi, 'todo(action="set") requires an `items` array'
    call say_error
    jmp .fail
.bad_status:
    mov rdi, [L(48)]
    mov rsi, [L(56)]
    call bad_status
    jmp .fail
.unknown:
    mov qword [ct_out + BUF.len], 0
    lea rax, [ct_out]
    BFMT rax, "Unknown todo action `%s` (expected list, set, add, update, toggle, remove, or clear)", r14, r15
.fail:
    mov rax, [L(0)]
    mov [td_next], rax
    mov ecx, 1
.out:
    mov rax, [ct_out + BUF.ptr]
    mov rdx, [ct_out + BUF.len]
    LEAVE

; ---- the tools ----

; declared: is a tool of this family offered to the model?  todo belongs to the harness
; modes and to --tools; the cron tools need --tools (the Rust version puts them behind
; load_tools otherwise).  in rdi, rsi = name     out eax
PRIV declared
    ENTER
    mov r12, rdi
    mov r13, rsi
    mov r14, [ag_args]
    cmp byte [r14 + ARGS.no_tools], 0
    je .excluded
    cmp byte [r14 + ARGS.tool_allowlist], 0
    je .no
.excluded:
    lea rbx, [r14 + ARGS.exclude_tools]
    call .listed
    jnz .no
    cmp byte [r14 + ARGS.tool_allowlist], 0
    je .default
    lea rbx, [r14 + ARGS.tools]
    call .listed
    jnz .yes
    jmp .no
.default:
    STREQ r12, r13, "todo"
    jz .no
    cmp byte [r14 + ARGS.no_builtin_tools], 0
    jne .no
    cmp byte [r14 + ARGS.subagents], 0
    jne .yes
    cmp byte [r14 + ARGS.has_max_depth], 0
    jne .yes
    cmp qword [r14 + ARGS.hot_reload_policy + STR.len], 0
    jne .yes
    JGET [ag_settings], "subagents"
    mov r15, rax
    mov rdi, rax
    call json_type
    cmp eax, JT_BOOL
    jne .by_mode
    cmp byte [r15 + JN.flag], 0
    jne .yes
    jmp .no
.by_mode:
    cmp byte [r14 + ARGS.no_subagents], 0
    jne .no
    mov rdi, r14
    call args_interactive
    jmp .out
.yes:
    mov eax, 1
    jmp .out
.no:
    xor eax, eax
.out:
    LEAVE
.listed:                            ; rbx = BUF* of STR: ZF clear when r12, r13 is in it
    push r15
    xor r15d, r15d
.name:
    cmp r15, [rbx + BUF.len]
    jae .not_listed
    mov rax, [rbx + BUF.ptr]
    mov rdi, [rax + r15]
    mov rsi, [rax + r15 + 8]
    mov rdx, r12
    mov rcx, r13
    call str_eq
    add r15, STR_size
    test eax, eax
    jz .name
    pop r15
    ret
.not_listed:
    pop r15
    xor eax, eax
    test eax, eax
    ret

; ct_list: TOOLSET.list.  in rdi = ARENA*     out rax = array of definitions
PRIV ct_list
    ENTER 16
    mov r12, rdi
    call json_new_arr
    mov r13, rax
    mov rdi, r12
    lea rsi, [context_tools]
    mov edx, context_tools_len
    call json_parse
    mov rdi, rax
    call json_first
    mov rbx, rax
.tool:
    test rbx, rbx
    jz .out
    mov r14, [rbx + JN.next]
    JSTR rbx, "name"
    mov rdi, rax
    mov rsi, rdx
    call declared
    test eax, eax
    jz .next
    mov qword [rbx + JN.next], 0
    mov rdi, r13
    mov rsi, rbx
    call json_push
.next:
    mov rbx, r14
    jmp .tool
.out:
    mov rax, r13
    LEAVE

; ct_start: TOOLSET.start: every tool of the family finishes at once.  in rdi = TOOLCALL*
PRIV ct_start
    ENTER 32
    mov r12, rdi
    STREQ qword [r12 + TOOLCALL.name + STR.ptr], qword [r12 + TOOLCALL.name + STR.len], "todo"
    jz .cron
    mov rdi, [r12 + TOOLCALL.args]
    call ct_todo
    jmp .reply
.cron:
    mov rdi, r12
    call cj_tool                    ; rax, rdx = text, rcx = 1 for an error
.reply:
    mov r14, rax
    mov r15, rdx
    mov r13, rcx
    mov rbx, [r12 + TOOLCALL.arena]
    mov rdi, rbx
    mov rsi, r14
    mov rdx, r15
    call arena_dup
    mov r14, rax
    mov rdi, rbx
    ; the member order of the Rust version: isError first
    LSTR rsi, rdx, '{"isError":false,"content":[{"type":"text","text":""}],"details":{}}'
    call json_parse
    mov [L(0)], rax
    test r13, r13
    jz .flagged
    JSETB rbx, qword [L(0)], "isError", 1
.flagged:
    JGET rax, "content"
    mov rdi, rax
    call json_first
    mov [L(8)], rax
    JSETS rbx, qword [L(8)], "text", r14, r15
    mov rdi, [r12 + TOOLCALL.ctx]
    mov rsi, [L(0)]
    mov edx, r13d
    call [r12 + TOOLCALL.done]
    xor eax, eax
    LEAVE

PRIV ct_stop                        ; TOOLSET.cancel: nothing runs
    ret

FUNC ct_register
    ENTER
    lea rax, [ct_list]
    mov [ct_set + TOOLSET.list], rax
    lea rax, [ct_start]
    mov [ct_set + TOOLSET.start], rax
    lea rax, [ct_stop]
    mov [ct_set + TOOLSET.cancel], rax
    lea rdi, [ct_set]
    call agent_toolset_add
    LEAVE

; ---- /todo ----

PRIV put                            ; in rdi = BUF*, rsi, rdx = text
    jmp buf_append

PRIV todo_call                      ; in rdi, rsi = action, rdx, rcx = title or 0
    ENTER 32
    mov r12, rdi
    mov r13, rsi
    mov r14, rdx
    mov r15, rcx
    lea rdi, [g_arena]
    call arena_mark
    mov [L(0)], rax
    mov [L(8)], rdx
    lea rdi, [g_arena]
    call json_new_obj
    mov rbx, rax
    lea rdi, [g_arena]
    JSETS rdi, rbx, "action", r12, r13
    test r14, r14
    jz .run
    lea rdi, [g_arena]
    JSETS rdi, rbx, "title", r14, r15
.run:
    mov rdi, rbx
    call ct_todo
    lea rdi, [g_arena]
    mov rsi, [L(0)]
    mov rdx, [L(8)]
    call arena_release
    LEAVE

; ct_todo_command: /todo [clear | add <title>].  in rdi, rsi = arguments (trimmed),
; rdx = BUF* for the answer     out rax = 0
FUNC ct_todo_command
    ENTER
    mov r12, rdi
    mov r13, rsi
    mov rbx, rdx
    mov rdi, r12
    mov rsi, r13
    LSTR rdx, rcx, "clear"
    call str_eq_ci
    test eax, eax
    jz .add
    LSTR rdi, rsi, "clear"
    xor edx, edx
    xor ecx, ecx
    call todo_call
    jmp .said
.add:
    mov rdi, r12
    mov rsi, r13
    LSTR rdx, rcx, "add "
    call str_starts
    test eax, eax
    jz .list
    lea rdi, [r12 + 4]
    lea rsi, [r13 - 4]
    call str_trim
    test rdx, rdx
    jz .list
    mov rcx, rdx
    mov rdx, rax
    LSTR rdi, rsi, "add"
    call todo_call
    ; say only what was added
    mov rdi, [td_items]
    mov r14, [rdi + JN.tail]
    test r14, r14
    jz .ok
    JSTR r14, "id"
    mov r12, rax
    mov r13, rdx
    JSTR r14, "title"
    mov r14, rax
    mov r15, rdx
    BFMT rbx, "Added [%s] %s", r12, r13, r14, r15
    jmp .ok
.list:
    lea rdi, [ct_arena]
    call arena_reset
    call ct_restore
    mov rdi, [td_items]
    call summary
    mov rdi, rbx
    mov rsi, [ct_out + BUF.ptr]
    mov rdx, [ct_out + BUF.len]
    call buf_append
    mov rdi, [td_items]
    call json_len
    test rax, rax
    jnz .ok
    mov rdi, rbx
    LSTR rsi, rdx, " Add one with /todo add <title>."
    call buf_append
    jmp .ok
.said:
    mov rsi, rax
    mov rdi, rbx
    call buf_append
.ok:
    xor eax, eax
    LEAVE

; ---- goal mode ----

PRIV notice                         ; in rdi, rsi = text: for the terminal
    jmp tui_notice

PRIV goal_prompt                    ; deferred: submit the objective
    ENTER
    cmp qword [g_on], 0
    je .out
    mov qword [ct_text + BUF.len], 0
    lea rax, [ct_text]
    BFMT rax, "[Goal Mode Active]%cObjective: %s%c%cWork autonomously until this goal is genuinely achieved and verified:%c1. Break the objective into concrete tasks using the `todo` tool (`action: ", 10, qword [g_objective + STR.ptr], qword [g_objective + STR.len], 10, 10, 10
    lea rdi, [ct_text]
    LSTR rsi, rdx, '"set"`).', 10, "2. Execute each task thoroughly and update statuses as you go.", 10, "3. Before finishing, run real verification (tests, commands, or checks) for every completed task and mark each `status: ", '"done"', ", verified: true` with a brief verification `note`.", 10, "4. Only conclude once every task is verified complete (or clearly marked `blocked` with an explanation)."
    call buf_append
    mov rdi, [ct_text + BUF.ptr]
    mov rsi, [ct_text + BUF.len]
    xor edx, edx
    call agent_prompt
.out:
    LEAVE

; remember_before: note the titles that were there before the goal
PRIV remember_before
    ENTER
    call cur_arena
    mov r12, rax
    mov rdi, rax
    call json_new_arr
    mov [td_before], rax
    mov qword [td_cancel + STR.len], 0
    mov rdi, [td_items]
    call json_first
    mov rbx, rax
.item:
    test rbx, rbx
    jz .out
    JSTR rbx, "title"
    mov rdi, r12
    mov rsi, rax
    call json_new_str
    mov rdi, [td_before]
    mov rsi, rax
    call json_push
    mov rbx, [rbx + JN.next]
    jmp .item
.out:
    LEAVE

; cancel_goal: drop the goal and its tasks     out eax = 1 when there was one
PRIV cancel_goal
    ENTER 16
    cmp qword [g_on], 0
    je .none
    mov qword [g_on], 0
    lea rdi, [ct_arena]
    call arena_reset
    call ct_restore
    call cur_arena
    mov r12, rax
    mov rdi, rax
    call json_new_arr
    mov r13, rax
    mov rdi, [td_items]
    call json_first
    mov rbx, rax
.item:
    test rbx, rbx
    jz .swap
    mov r14, [rbx + JN.next]
    JSTR rbx, "title"
    mov [L(0)], rax
    mov [L(8)], rdx
    mov rdi, [td_before]
    call json_first
    mov r15, rax
.title:
    test r15, r15
    jz .next
    mov rdi, r15
    call json_str
    mov rdi, rax
    mov rsi, rdx
    mov rdx, [L(0)]
    mov rcx, [L(8)]
    call str_eq
    test eax, eax
    jnz .kept
    mov r15, [r15 + JN.next]
    jmp .title
.kept:
    mov qword [rbx + JN.next], 0
    mov rdi, r13
    mov rsi, rbx
    call json_push
.next:
    mov rbx, r14
    jmp .item
.swap:
    mov [td_items], r13
    mov rdi, r12
    call json_new_arr
    mov [td_before], rax
    mov rdi, r12
    mov rsi, [g_objective + STR.ptr]
    mov rdx, [g_objective + STR.len]
    call arena_dup
    mov [td_cancel + STR.ptr], rax
    mov [td_cancel + STR.len], rdx
    call save
    mov eax, 1
    LEAVE
.none:
    xor eax, eax
    LEAVE

; ct_goal_command: /goal.  in rdi, rsi = arguments (trimmed), rdx = BUF*
; out rax = 0 / -E_MSG
FUNC ct_goal_command
    ENTER 64
    mov r12, rdi
    mov r13, rsi
    mov rbx, rdx
    test r13, r13
    jz .status
    mov rdi, r12
    mov rsi, r13
    LSTR rdx, rcx, "status"
    call str_eq_ci
    test eax, eax
    jnz .status
%macro CLEARS 1
    mov rdi, r12
    mov rsi, r13
    LSTR rdx, rcx, %1
    call str_eq_ci
    test eax, eax
    jnz .clear
%endmacro
    CLEARS "clear"
    CLEARS "stop"
    CLEARS "off"
    CLEARS "cancel"
    ; [--max N] objective
    mov r14d, DEFAULT_GOAL_MAX
    mov rdi, r12
    mov rsi, r13
    LSTR rdx, rcx, "--max"
    call str_starts
    test eax, eax
    jz .objective
    lea rdi, [r12 + 5]
    lea rsi, [r13 - 5]
    call str_trim
    mov r12, rax
    mov r13, rdx
    xor ecx, ecx
.digits:
    cmp rcx, r13
    jae .usage
    cmp byte [r12 + rcx], ' '
    jbe .number
    inc rcx
    jmp .digits
.number:
    mov [L(0)], rcx
    mov rdi, r12
    mov rsi, rcx
    call str_to_u64
    test edx, edx
    jz .usage
    test rax, rax
    jz .usage
    mov r14, rax
    mov rcx, [L(0)]
    lea rdi, [r12 + rcx]
    mov rsi, r13
    sub rsi, rcx
    call str_trim
    mov r12, rax
    mov r13, rdx
.objective:
    test r13, r13
    jz .usage
    cmp r14, 50
    jbe .clamped
    mov r14d, 50
.clamped:
    lea rdi, [ct_arena]
    call arena_reset
    call ct_restore
    cmp qword [g_on], 0
    jne .replaced
    call remember_before
    jmp .start
.replaced:
    mov rdi, rbx
    LSTR rsi, rdx, "Replaced the previous goal: "
    call buf_append
    mov rdi, rbx
    mov rsi, [g_objective + STR.ptr]
    mov rdx, [g_objective + STR.len]
    mov ecx, 60
    call clipped
    mov rdi, rbx
    mov esi, 10
    call buf_byte
.start:
    lea rdi, [g_arena]
    call arena_reset
    lea rdi, [g_arena]
    mov rsi, r12
    mov rdx, r13
    call arena_dup
    mov [g_objective + STR.ptr], rax
    mov [g_objective + STR.len], rdx
    mov [g_max], r14
    mov qword [g_on], 1
    mov qword [g_used], 0
    mov qword [g_asked], 0
    mov qword [g_stopped], 0
    BFMT rbx, "Goal mode started · up to %u follow-up turns · /goal clear ends it", r14
    lea rdi, [goal_prompt]
    xor esi, esi
    call loop_defer
    jmp .ok
.status:
    cmp qword [g_on], 0
    je .no_goal
    lea rdi, [ct_arena]
    call arena_reset
    call ct_restore
    mov rdi, [td_items]
    call summary
    BFMT rbx, "Active goal: %s%cContinuations used: %u/%u%c%s", qword [g_objective + STR.ptr], qword [g_objective + STR.len], 10, qword [g_used], qword [g_max], 10, qword [ct_out + BUF.ptr], qword [ct_out + BUF.len]
    jmp .ok
.clear:
    call cancel_goal
    test eax, eax
    jz .no_goal
    mov rdi, rbx
    LSTR rsi, rdx, "Goal cleared. Its task list is removed."
    call buf_append
    jmp .ok
.no_goal:
    mov rdi, rbx
    LSTR rsi, rdx, "No goal yet. Start one with /goal <objective>."
    call buf_append
.ok:
    xor eax, eax
    LEAVE
.usage:
    ERRF "Usage: /goal [--max N] <objective> | /goal status | /goal clear"
    LEAVE

; clipped: at most rcx characters, with an ellipsis.  in rdi = BUF*, rsi, rdx = text
PRIV clipped
    ENTER
    mov rbx, rdi
    mov r14, rcx
    mov rdi, rsi
    mov rsi, rdx
    call str_trim
    mov r12, rax
    mov r13, rdx
    xor ecx, ecx                    ; bytes
    xor r15d, r15d                  ; characters
.next:
    cmp rcx, r13
    jae .whole
    mov al, [r12 + rcx]
    and al, 0xC0
    cmp al, 0x80
    je .more
    inc r15
    cmp r15, r14
    jae .cut
.more:
    inc rcx
    jmp .next
.cut:
    ; `rcx` starts the last character that fits; keep it only when nothing follows
    mov rdx, rcx
.last:
    inc rdx
    cmp rdx, r13
    jae .whole
    mov al, [r12 + rdx]
    and al, 0xC0
    cmp al, 0x80
    je .last
    mov rdi, rbx
    mov rsi, r12
    mov rdx, rcx
    call buf_append
    mov rdi, rbx
    LSTR rsi, rdx, "…"
    call buf_append
    LEAVE
.whole:
    mov rdi, rbx
    mov rsi, r12
    mov rdx, r13
    call buf_append
    LEAVE

; message: a custom message node in ct_arena.  in rdi, rsi = customType, rdx, rcx = content
PRIV message
    ENTER
    mov r12, rdi
    mov r13, rsi
    lea rdi, [ct_arena]
    mov rsi, rdx
    mov rdx, rcx
    call arena_dup
    mov r14, rax
    mov r15, rdx
    lea rdi, [ct_arena]
    call json_new_obj
    mov rbx, rax
    lea rdi, [ct_arena]
    KSTR rdi, rbx, "role", "custom"
    lea rdi, [ct_arena]
    JSETS rdi, rbx, "customType", r12, r13
    lea rdi, [ct_arena]
    JSETS rdi, rbx, "content", r14, r15
    call time_now_ms
    mov r14, rax
    lea rdi, [ct_arena]
    JSETI rdi, rbx, "timestamp", r14
    lea rdi, [ct_arena]
    JSETB rdi, rbx, "display", 0
    mov rax, rbx
    LEAVE

; ct_cancel_notice: what to tell the model, once, about a cancelled goal.
; out rax = message node or 0
FUNC ct_cancel_notice
    ENTER
    cmp qword [g_on], 0
    jne .none
    cmp qword [td_loaded], 0
    je .load
    cmp qword [td_stale], 0
    je .look
.load:
    lea rdi, [ct_arena]
    call arena_reset
    call ct_restore
.look:
    cmp qword [td_cancel + STR.len], 0
    je .none
    lea rdi, [ct_arena]
    call arena_reset
    mov qword [ct_text + BUF.len], 0
    lea rax, [ct_text]
    BFMT rax, 'The user cancelled the goal "%s". Do not resume it or its tasks, even when a later message is scheduled or automatic.', qword [td_cancel + STR.ptr], qword [td_cancel + STR.len]
    mov qword [td_cancel + STR.len], 0
    call save
    LSTR rdi, rsi, "goal-cancelled"
    mov rdx, [ct_text + BUF.ptr]
    mov rcx, [ct_text + BUF.len]
    call message
    LEAVE
.none:
    xor eax, eax
    LEAVE

; ct_inject: keep and announce a custom message.  in rdi = node    out rax as sess_append
FUNC ct_inject
    ENTER
    mov r12, rdi
    lea rdi, [ct_arena]
    mov rsi, r12
    call json_clone
    mov r13, rax
    mov rdi, rax
    LSTR rsi, rdx, "role"
    call json_remove
    mov rdi, r13
    LSTR rsi, rdx, "timestamp"
    call json_remove
    lea rdi, [ct_arena]
    KSTR rdi, r13, "type", "custom_message"
    mov rdi, r13
    call sess_append
    test rax, rax
    js .out
    mov r13, rax
%macro SHOW 1
    EV %1
    mov r14, rax
    mov rdi, r12
    call ag_clone
    lea rdi, [a_evt]
    JSETN rdi, r14, "message", rax
    mov rdi, r14
    call ag_emit
%endmacro
    SHOW "message_start"
    SHOW "message_end"
    mov rax, r13
.out:
    LEAVE

; unfinished: the tasks of one kind as lines.  in rdi = BUF*, rsi = 0 open / 1 unverified
; out rax = number of lines
PRIV pending_tasks
    ENTER 64
    mov r12, rdi
    mov r13, rsi
    xor r14d, r14d
    mov rdi, [td_items]
    call json_first
    mov rbx, rax
.item:
    test rbx, rbx
    jz .out
    mov rdi, rbx
    call item_status
    mov r15, rax
    test r13, r13
    jnz .unverified
    cmp rax, 1
    ja .next
    jmp .take
.unverified:
    cmp rax, 2
    jne .next
    mov rdi, rbx
    call item_verified
    test eax, eax
    jnz .next
.take:
    cmp qword [r12 + BUF.len], 0
    je .first
    mov rdi, r12
    mov esi, 10
    call buf_byte
.first:
    JSTR rbx, "id"
    mov [L(0)], rax
    mov [L(8)], rdx
    JSTR rbx, "title"
    mov [L(16)], rax
    mov [L(24)], rdx
    test r13, r13
    jnz .short
    mov rdi, r15
    call status_name
    mov [L(32)], rax
    mov [L(40)], rdx
    BFMT r12, "- [%s] (%s) %s", qword [L(0)], qword [L(8)], qword [L(32)], qword [L(40)], qword [L(16)], qword [L(24)]
    jmp .counted
.short:
    BFMT r12, "- [%s] %s", qword [L(0)], qword [L(8)], qword [L(16)], qword [L(24)]
.counted:
    inc r14
.next:
    mov rbx, [rbx + JN.next]
    jmp .item
.out:
    mov rax, r14
    LEAVE

; end_notice: "Goal complete: x" and the like.  in edi = 1 when the turn limit ended it
PRIV end_notice
    ENTER
    mov r12, rdi
    mov qword [ct_text + BUF.len], 0
    lea rbx, [ct_text]
    test r12, r12
    jz .complete
    BFMT rbx, "Goal mode stopped after %u follow-up turns, its limit: ", qword [g_max]
    jmp .objective
.complete:
    mov rdi, [td_items]
    call json_len
    mov r13, rax
    test rax, rax
    jz .untracked
    mov rdi, rbx
    LSTR rsi, rdx, "Goal complete: "
    call buf_append
    jmp .objective
.untracked:
    mov rdi, rbx
    LSTR rsi, rdx, "Goal mode ended without a task list, so nothing was checked: "
    call buf_append
.objective:
    mov rdi, rbx
    mov rsi, [g_objective + STR.ptr]
    mov rdx, [g_objective + STR.len]
    mov ecx, 80
    call clipped
    test r12, r12
    jz .say
    mov rdi, rbx
    LSTR rsi, rdx, ". To go on, send the same /goal again (↑ brings it back)."
    call buf_append
.say:
    mov rdi, [ct_text + BUF.ptr]
    mov rsi, [ct_text + BUF.len]
    call notice
    LEAVE

; ctx_goal_hold: hold follow-ups back, or let them go on.  in edi = 1 / 0
FUNC ctx_goal_hold
    mov [g_stopped], rdi
    ret

; ctx_goal_stopped: a run ended without finishing (Esc, an error): the goal stays
FUNC ctx_goal_stopped
    cmp qword [g_on], 0
    je .out
    LSTR rdi, rsi, "Goal still active · your next message continues it · /goal clear ends it"
    jmp notice
.out:
    ret

; ctx_before_settle: does the goal need another turn before the run ends?
; out rax = the message that asks for it, or 0
FUNC ctx_before_settle
    ENTER 16
    cmp qword [g_on], 0
    je .none
    lea rdi, [ct_arena]
    call arena_reset
    call ct_restore
    ; the nudge, built in ct_out
    mov rax, [g_asked]
    mov [L(0)], rax
    mov qword [ct_text + BUF.len], 0
    lea rdi, [ct_text]
    xor esi, esi
    call pending_tasks
    lea r12, [ct_out]
    mov qword [ct_out + BUF.len], 0
    mov r13, [g_used]
    inc r13
    test rax, rax
    jz .verify
    BFMT r12, "Goal mode check (%u/%u): the following tasks are still incomplete:%c%s%c%cContinue working through them, verify each result, and update the `todo` tool (`status: ", r13, qword [g_max], 10, qword [ct_text + BUF.ptr], qword [ct_text + BUF.len], 10, 10
    mov rdi, r12
    LSTR rsi, rdx, '"done", verified: true, note: "..."`) before concluding.'
    call buf_append
    jmp .continue
.verify:
    mov qword [ct_text + BUF.len], 0
    lea rdi, [ct_text]
    mov esi, 1
    call pending_tasks
    test rax, rax
    jnz .unverified
    mov rdi, [td_items]
    call json_len
    test rax, rax
    jnz .complete
    cmp qword [g_asked], 0
    jne .complete
    mov qword [g_asked], 1
    BFMT r12, "Goal mode verification (%u/%u): no tasks were tracked in `todo` yet for ", r13, qword [g_max]
    BFMT r12, '"%s". Confirm all requirements are satisfied with concrete checks, record them via `todo`, or summarize your verified result.', qword [g_objective + STR.ptr], qword [g_objective + STR.len]
    jmp .continue
.unverified:
    mov qword [g_asked], 1
    BFMT r12, "Goal mode final verification (%u/%u): please double-check and verify these completed tasks before stopping:%c%s%c%cRun any remaining checks/tests, then mark each verified via `todo(action: ", r13, qword [g_max], 10, qword [ct_text + BUF.ptr], qword [ct_text + BUF.len], 10, 10
    mov rdi, r12
    LSTR rsi, rdx, '"update", id: "...", verified: true, note: "...")` and give your final summary.'
    call buf_append
.continue:
    cmp qword [g_stopped], 0
    jne .paused
    mov rax, [g_used]
    cmp rax, [g_max]
    jae .capped
    inc qword [g_used]
    LSTR rdi, rsi, "goal-continuation"
    mov rdx, [ct_out + BUF.ptr]
    mov rcx, [ct_out + BUF.len]
    call message
    LEAVE
.paused:
    mov rax, [L(0)]
    mov [g_asked], rax
    call ctx_goal_stopped
    jmp .none
.capped:
    mov rax, [L(0)]
    mov [g_asked], rax
    mov edi, 1
    call end_notice
    mov qword [g_on], 0
    jmp .none
.complete:
    xor edi, edi
    call end_notice
    mov qword [g_on], 0
.none:
    xor eax, eax
    LEAVE

; ctx_goal_dropped: was the goal cleared while its continuation was being prepared?
FUNC ctx_goal_on
    mov eax, [g_on]
    ret
