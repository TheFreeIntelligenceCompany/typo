; The tree of a session for RPC get_tree: session_tree.rs in ../src.
%include "inc/typo.inc"
%include "src/session.inc"

; Ids are compared as JSON text, so 42 and "42" differ. While the tree is built, `.tail` of
; an id's wrapper in SESS.byid (`.ptr` = its latest entry) is the array of its children.
struc SHOWN                         ; one place where an entry appears
    .list   resq 1                  ; the `children` node there
    .from   resq 1                  ; the array it shows
endstruc
struc SIBLING
    .timed  resq 1                  ; 0 sorts first
    .time   resq 1
    .node   resq 1
endstruc

section .text

; by_time: compare two SIBLING rows
PRIV by_time
    mov rax, [rdi + SIBLING.timed]
    cmp rax, [rsi + SIBLING.timed]
    jne .out
    mov rax, [rdi + SIBLING.time]
    cmp rax, [rsi + SIBLING.time]
.out:
    setg al
    setl cl
    sub al, cl
    movsx eax, al
    ret

; sort_children: put an array's nodes ({entry, ...}) in the order of their entries' times.
; in  rdi = array node
PRIV sort_children
    ENTER BUF_size + SIBLING_size
    %define .row    L(BUF_size)
    mov r12, rdi
    cmp qword [r12 + JN.len], 2
    jb .out
    xor eax, eax
    mov [L(BUF.ptr)], rax
    mov [L(BUF.len)], rax
    mov [L(BUF.cap)], rax
    mov rbx, [r12 + JN.ptr]
.read:
    JGET rbx, "entry"
    JSTR rax, "timestamp"
    mov rdi, rax
    mov rsi, rdx
    xor eax, eax
    xor edx, edx
    test rdi, rdi
    jz .untimed
    call sstore_timestamp_parse
    mov edx, edx
.untimed:
    mov [.row + SIBLING.timed], rdx
    mov [.row + SIBLING.time], rax
    mov [.row + SIBLING.node], rbx
    lea rdi, [L(0)]
    lea rsi, [.row]
    mov edx, SIBLING_size
    call buf_append
    mov rbx, [rbx + JN.next]
    test rbx, rbx
    jnz .read
    mov r13, [r12 + JN.len]
    mov rdi, [L(BUF.ptr)]
    mov rsi, r13
    mov edx, SIBLING_size
    lea rcx, [by_time]
    call mem_sort
    ; link them again
    lea rcx, [r12 + JN.ptr]
    mov rdx, [L(BUF.ptr)]
.link:
    mov rax, [rdx + SIBLING.node]
    mov [rcx], rax
    lea rcx, [rax + JN.next]
    add rdx, SIBLING_size
    dec r13
    jnz .link
    mov qword [rcx], 0
    mov [r12 + JN.tail], rax
    lea rdi, [L(0)]
    call buf_free
.out:
    LEAVE
    %undef .row

; sess_tree: [{entry, label, labelTimestamp, children: [...]}, ...].
; in  rdi = ARENA*      out rax = array node; it refers to the session's own nodes, so write
; it before the session changes
FUNC sess_tree
    ENTER 96
    %define .roots  L(0)
    %define .labels L(8)            ; id as JSON text -> node whose .ptr is the label entry, or 0
    %define .shown  L(16)           ; BUF of SHOWN
    %define .row    L(40)
    %define .own    L(56)           ; wrapper of the entry
    mov rbx, rdi
    call json_new_arr
    mov [.roots], rax
    mov rdi, rbx
    call json_new_obj
    mov [.labels], rax
    xor eax, eax
    mov [.shown + BUF.ptr], rax
    mov [.shown + BUF.len], rax
    mov [.shown + BUF.cap], rax
    ; children of every id, and the labels in force
    call sess_entries
    mov r12, [rax + JN.ptr]
.index:
    test r12, r12
    jz .build
    mov rdi, rbx
    call json_new_arr
    mov r13, rax
    JGET r12, "id"
    call .wrapper
    jz .label
    mov [rax + JN.tail], r13
.label:
    mov rdi, r12
    LSTR rsi, rdx, "label"
    call sutil_type_is
    test eax, eax
    jz .index_next
    JGET r12, "targetId"
    mov r14, rax
    mov rdi, rax
    call json_type
    lea ecx, [rax - JT_NUM]
    cmp ecx, JT_STR - JT_NUM
    ja .index_next
    mov rdi, rbx
    mov rsi, r14
    call sutil_dump
    mov r14, rax
    mov r15, rdx
    mov rdi, rbx
    call json_new_null
    mov r8, rax
    push rax
    push rax
    mov rdi, rbx
    mov rsi, [.labels]
    mov rdx, r14
    mov rcx, r15
    call json_set
    JSTR r12, "label"
    pop rax
    pop rax
    test rdx, rdx
    jz .index_next                  ; an empty label takes the old one away
    mov [rax + JN.ptr], r12
.index_next:
    mov r12, [r12 + JN.next]
    jmp .index
.build:
    call sess_entries
    mov r12, [rax + JN.ptr]
.entry:
    test r12, r12
    jz .order
    ; a repeated id means its latest record; an earlier one with another parent could make
    ; the tree a loop
    mov r13, r12
    JGET r12, "id"
    call .wrapper
    mov [.own], rax
    jz .place
    mov r13, [rax + JN.ptr]
    JGET r13, "parentId"
    mov r14, rax
    JGET r12, "parentId"
    mov rdi, r14
    mov rsi, rax
    call json_eq
    test eax, eax
    jz .entry_next
.place:                             ; r15 = the array it goes into
    mov r15, [.roots]
    JGET r12, "parentId"
    mov r14, rax
    mov rdi, rax
    call json_type
    test eax, eax
    jz .placed                      ; no parent
    mov rax, r14
    call .wrapper
    jz .placed                      ; its parent is not in the file
    cmp rax, [.own]
    je .placed
    mov r15, [rax + JN.tail]
.placed:
    mov rdi, rbx
    call json_new_obj
    mov r14, rax
    mov rdi, r15
    mov rsi, rax
    call json_push
    ; the entry's node again, as a member of this object
    mov rdi, rbx
    mov esi, JN_size
    call arena_alloc
    mov r15, rax
    mov rdi, rax
    mov rsi, r13
    mov edx, JN_size
    call mem_copy
    JSETN rbx, r14, "entry", r15
    JGET r13, "id"
    test rax, rax
    jz .children
    mov rsi, rax
    mov rdi, rbx
    call sutil_dump
    mov rsi, rax
    mov rdi, [.labels]
    call json_get
    test rax, rax
    jz .children
    mov r15, [rax + JN.ptr]
    test r15, r15
    jz .children
    JGET r15, "label"
    mov rsi, rax
    mov rdi, rbx
    call json_clone
    JSETN rbx, r14, "label", rax
    JGET r15, "timestamp"
    test rax, rax
    jz .children
    mov rsi, rax
    mov rdi, rbx
    call json_clone
    JSETN rbx, r14, "labelTimestamp", rax
.children:
    mov rdi, rbx
    call json_new_arr
    mov [.row + SHOWN.list], rax
    JSETN rbx, r14, "children", rax
    mov rax, [.own]
    test rax, rax
    jz .entry_next                  ; nothing can name it as its parent
    mov rax, [rax + JN.tail]
    mov [.row + SHOWN.from], rax
    lea rdi, [.shown]
    lea rsi, [.row]
    mov edx, SHOWN_size
    call buf_append
.entry_next:
    mov r12, [r12 + JN.next]
    jmp .entry
.order:
    mov r12, [.shown + BUF.ptr]
    mov r13, [.shown + BUF.len]
    add r13, r12
.show:
    cmp r12, r13
    jae .done
    mov r14, [r12 + SHOWN.from]
    mov rdi, r14
    call sort_children
    mov rcx, [r12 + SHOWN.list]
    mov rax, [r14 + JN.ptr]
    mov [rcx + JN.ptr], rax
    mov rax, [r14 + JN.len]
    mov [rcx + JN.len], rax
    add r12, SHOWN_size
    jmp .show
.done:
    lea rdi, [.shown]
    call buf_free
    mov rax, [.roots]
    LEAVE
.wrapper:                           ; rax = id node or 0  ->  rax = its wrapper; ZF when 0
    test rax, rax
    jz .none
    sub rsp, 8
    mov rsi, rax
    mov rdi, [g_sess]
    call sstore_lookup
    add rsp, 8
    test rax, rax
.none:
    ret
