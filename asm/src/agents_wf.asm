; Module "agents": saved workflows (workflows.rs): reading, checking, listing, showing,
; saving and deleting them, and the records of runs. Running one needs subagents, which
; this build does not have, so `run` is refused.
;
; A workflow is held as the JSON node that Rust's WorkflowSpec::to_json writes; a run as the
; node of WorkflowRun::to_json.
%include "src/agents.inc"
%include "src/agents_wf.inc"

; one workflow found on disk; the name comes first for str_order
struc WF
    .name    resb STR_size
    .path    resb STR_size
    .why     resb STR_size          ; for one that cannot be used
    .spec    resq 1                 ; 0 = cannot be used
    .scope   resq 1                 ; 0 global, 1 project
    .dir     resq 1                 ; 1 when from the folder being read
endstruc

section .bss
alignb 8
wf_arena:   resb ARENA_size         ; reset at the start of every entry
wf_found:   resb BUF_size           ; WF rows
wf_out:     resb BUF_size           ; the text being made
wf_tmp:     resb BUF_size
wf_dirname: resq 2                  ; folder last scanned
wf_agent:   resb STR_size
wf_cwd:     resb STR_size

section .rodata
STRDEF wf_build_desc, "A planner splits the goal into tasks, workers do them in parallel, and a reviewer can send work back."
wf_build_summary:
    db "Workflow: build (built-in)", 10
    db "  A planner splits the goal into tasks, workers do them in parallel, and a reviewer can send work back.", 10
    db "  Inputs:", 10
    db "    - goal [required]: What to build.", 10
    db "  Steps:", 10
    db "    - planner (start): splits the goal into tasks", 10
    db "    - workers (after planner): do the tasks in parallel", 10
    db "    - reviewer (after workers): checks the result, and can send work back up to 3 times"
wf_build_summary_len equ $ - wf_build_summary
wf_help:
    db "Usage: typo workflow <subcommand>", 10, 10
    db "Subcommands:", 10
    db "list                  List the built-in and saved workflows", 10
    db "show <name>           Show workflow inputs and DAG steps", 10
    db "runs                  List recent workflow runs", 10
    db "status <run-id>       Inspect a run's step statuses and outputs", 10
    db "delete <name>         Delete a saved workflow (--project for .pi/workflows)", 10, 10
    db "Inside an interactive session, use `/workflow list|show|run|runs|resume` or ask the agent to create/run workflows.", 10
wf_help_len equ $ - wf_help
; keys of a step that are copied when they are a non-empty text
step_texts: db "agent", 0, "role", 0, "provider", 0, "model", 0, "thinking", 0, 0

section .text

; ---- small helpers ----

; wf_put: append text to wf_out.  in rsi, rdx
PRIV wf_put
    lea rdi, [wf_out]
    jmp buf_append

; wf_dup: in rsi, rdx = text      out rax, rdx = copy in wf_arena
PRIV wf_dup
    lea rdi, [wf_arena]
    jmp arena_dup

; wf_id_ok: 1-64 ASCII letters, digits, '-' or '_'.  in rdi, rsi = text  out eax = 1 / 0
PRIV wf_id_ok
    xor eax, eax
    lea rcx, [rsi - 1]
    cmp rcx, 63
    ja .out
.next:
    mov cl, [rdi]
    inc rdi
    cmp cl, '-'
    je .good
    cmp cl, '_'
    je .good
    mov dl, cl
    sub dl, '0'
    cmp dl, 9
    jbe .good
    or cl, 0x20
    sub cl, 'a'
    cmp cl, 25
    ja .out
.good:
    dec rsi
    jnz .next
    mov eax, 1
.out:
    ret

; wf_text: a member that is a text, trimmed.  in rdi = node, rsi = NUL-ended key
; out rax, rdx = text; 0, 0 when it is absent or not a text
PRIV wf_text
    ENTER
    mov r12, rdi
    mov r13, rsi
    mov rdi, rsi
    call str_len
    mov rdx, rax
    mov rsi, r13
    mov rdi, r12
    call json_get_str
    test rax, rax
    jz .out
    mov rdi, rax
    mov rsi, rdx
    call str_trim_js
.out:
    LEAVE

; wf_member: in rdi = node, rsi = NUL-ended key     out rax = member or 0
PRIV wf_member
    ENTER
    mov r12, rdi
    mov r13, rsi
    mov rdi, rsi
    call str_len
    mov rdx, rax
    mov rsi, r13
    mov rdi, r12
    call json_get
    LEAVE

; wf_isnull: eax = 1 when rdi is 0 or a null
PRIV wf_isnull
    mov eax, 1
    test rdi, rdi
    jz .out
    cmp byte [rdi + JN.type], JT_NULL
    je .out
    xor eax, eax
.out:
    ret

; wf_set: put the node r8 into the object rdi under the NUL-ended key rsi
PRIV wf_set
    ENTER
    mov r12, rdi
    mov r13, rsi
    mov r14, r8
    mov rdi, rsi
    call str_len
    mov rcx, rax
    mov rdx, r13
    mov rsi, r12
    mov r8, r14
    lea rdi, [wf_arena]
    call json_set
    LEAVE

; wf_set_str: put the text r8, r9 into the object rdi under the NUL-ended key rsi
PRIV wf_set_str
    ENTER
    mov r12, rdi
    mov r13, rsi
    mov rsi, r8
    mov rdx, r9
    lea rdi, [wf_arena]
    call json_new_str
    mov r8, rax
    mov rdi, r12
    mov rsi, r13
    call wf_set
    LEAVE

PRIV wf_obj
    lea rdi, [wf_arena]
    jmp json_new_obj
PRIV wf_arr
    lea rdi, [wf_arena]
    jmp json_new_arr

; ---- reading a workflow ----

; wf_spec: check a workflow and make its canonical node.
; in  rdi = parsed node     out rax = node / -E_MSG
PRIV wf_spec
    ENTER 80
    %define spec   L(0)
    %define src    L(8)
    %define inputs L(16)
    %define steps  L(24)
    %define name   L(32)
    %define nlen   L(40)
    %define cur    L(48)
    %define obj    L(56)
    %define isarr  L(64)
    mov [src], rdi
    call json_type
    cmp eax, JT_OBJ
    jne .not_object
    mov rdi, [src]
    ZSTR rsi, "name"
    call wf_text
    mov r12, rax
    mov r13, rdx
    test rax, rax
    jnz .named
    LSTR r12, r13, ""
.named:
    mov rdi, r12
    mov rsi, r13
    call wf_id_ok
    test eax, eax
    jz .bad_name
    call wf_obj
    mov [spec], rax
    mov rdi, rax
    ZSTR rsi, "name"
    mov r8, r12
    mov r9, r13
    call wf_set_str
    mov rdi, [src]
    ZSTR rsi, "description"
    call wf_text
    test rax, rax
    jnz .described
    LSTR rax, rdx, ""
.described:
    mov r9, rdx
    mov r8, rax
    mov rdi, [spec]
    ZSTR rsi, "description"
    call wf_set_str
    call wf_obj
    mov [inputs], rax
    mov r8, rax
    mov rdi, [spec]
    ZSTR rsi, "inputs"
    call wf_set
    ; inputs: an object by name, or an array of objects with a name
    mov rdi, [src]
    ZSTR rsi, "inputs"
    call wf_member
    mov r14, rax
    mov rdi, rax
    call json_type
    mov qword [isarr], 0
    cmp eax, JT_OBJ
    je .inputs
    cmp eax, JT_ARR
    jne .steps
    mov qword [isarr], 1
.inputs:
    mov rbx, [r14 + JN.ptr]
.input:
    test rbx, rbx
    jz .steps
    cmp qword [isarr], 0
    jne .item_name
    mov r12, [rbx + JN.key]
    mov r13, [rbx + JN.klen]
    jmp .check_input
.item_name:
    mov rdi, rbx
    ZSTR rsi, "name"
    call wf_text
    mov r12, rax
    mov r13, rdx
    test rax, rax
    jnz .check_input
    LSTR r12, r13, ""
.check_input:
    mov rdi, r12
    mov rsi, r13
    call wf_id_ok
    test eax, eax
    jz .bad_input
    call wf_obj
    mov r15, rax                    ; the input
    ; description
    xor r14d, r14d                  ; the default node
    mov rdi, rbx
    call json_type
    cmp eax, JT_OBJ
    je .full
    cmp qword [isarr], 0
    jne .full
    mov rdi, rbx
    call json_str
    jmp .desc
.full:
    JSTR rbx, "description"
.desc:
    test rax, rax
    jnz .have_desc
    LSTR rax, rdx, ""
.have_desc:
    mov r8, rax
    mov r9, rdx
    mov rdi, r15
    ZSTR rsi, "description"
    call wf_set_str
    ; "required" and "default"
    mov qword [cur], 1
    mov rdi, rbx
    call json_type
    cmp eax, JT_OBJ
    je .opts
    cmp qword [isarr], 0
    je .required
.opts:
    mov rdi, rbx
    ZSTR rsi, "default"
    call wf_member
    mov r14, rax
    mov rdi, rax
    call wf_isnull
    mov [cur], rax                  ; required without a default
    test eax, eax
    jnz .no_default
    mov rdi, r14
    call json_type
    cmp eax, JT_STR
    je .req
    cmp eax, JT_NUM
    je .written
    cmp eax, JT_BOOL
    je .written
    ERRF 'Workflow input "%s" needs a text, number or boolean default', r12, r13
    jmp .out
.written:
    mov qword [wf_tmp + BUF.len], 0
    lea rdi, [wf_tmp]
    mov rsi, r14
    call json_write
    test rax, rax
    js .out
    mov rsi, [wf_tmp + BUF.ptr]
    mov rdx, [wf_tmp + BUF.len]
    call wf_dup
    mov rsi, rax
    lea rdi, [wf_arena]
    call json_new_str
    mov r14, rax
    jmp .req
.no_default:
    xor r14d, r14d
.req:
    mov rdi, rbx
    ZSTR rsi, "required"
    call wf_member
    mov rdi, rax
    mov esi, [cur]
    call json_bool
    mov [cur], rax
.required:
    lea rdi, [wf_arena]
    mov esi, [cur]
    and esi, 1
    call json_new_bool
    mov r8, rax
    mov rdi, r15
    ZSTR rsi, "required"
    call wf_set
    test r14, r14
    jz .put_input
    mov rdi, r14
    call json_str
    mov r8, rax
    mov r9, rdx
    mov rdi, r15
    ZSTR rsi, "default"
    call wf_set_str
.put_input:
    lea rdi, [wf_arena]
    mov rsi, [inputs]
    mov rdx, r12
    mov rcx, r13
    mov r8, r15
    call json_set
    mov rbx, [rbx + JN.next]
    jmp .input

.steps:
    mov rdi, [src]
    ZSTR rsi, "steps"
    call wf_member
    mov rbx, rax
    mov rdi, rax
    call json_type
    cmp eax, JT_ARR
    jne .no_steps
    mov rbx, [rbx + JN.ptr]
    test rbx, rbx
    jz .no_steps
    call wf_arr
    mov [steps], rax
    mov r8, rax
    mov rdi, [spec]
    ZSTR rsi, "steps"
    call wf_set
.step:
    test rbx, rbx
    jz .check
    mov rdi, rbx
    call json_type
    cmp eax, JT_OBJ
    jne .bad_step
    mov rdi, rbx
    ZSTR rsi, "id"
    call wf_text
    mov r12, rax
    mov r13, rdx
    test rax, rax
    jnz .has_id
    LSTR r12, r13, ""
.has_id:
    mov rdi, r12
    mov rsi, r13
    call wf_id_ok
    test eax, eax
    jz .bad_id
    mov [name], r12
    mov [nlen], r13
    call wf_obj
    mov [obj], rax
    mov rdi, rax
    ZSTR rsi, "id"
    mov r8, r12
    mov r9, r13
    call wf_set_str
    ; prompt, or task when prompt is not a text
    mov rdi, rbx
    ZSTR rsi, "prompt"
    call wf_text
    test rax, rax
    jnz .prompt
    mov rdi, rbx
    ZSTR rsi, "task"
    call wf_text
.prompt:
    test rdx, rdx
    jz .no_prompt
    mov r8, rax
    mov r9, rdx
    mov rdi, [obj]
    ZSTR rsi, "prompt"
    call wf_set_str
    ; dependsOn
    mov rdi, rbx
    ZSTR rsi, "dependsOn"
    call wf_member
    mov r14, rax
    mov rdi, rax
    call wf_isnull
    test eax, eax
    jz .deps
    mov rdi, rbx
    ZSTR rsi, "depends_on"
    call wf_member
    mov r14, rax
.deps:
    mov rdi, r14
    call wf_isnull
    test eax, eax
    jnz .limits
    mov rdi, r14
    call json_type
    cmp eax, JT_ARR
    jne .deps_type
    call wf_arr
    mov r15, rax
    mov r14, [r14 + JN.ptr]
.dep:
    test r14, r14
    jz .deps_done
    mov rdi, r14
    call json_str
    test rax, rax
    jz .bad_dep
    mov rdi, rax
    mov rsi, rdx
    call str_trim_js
    test rdx, rdx
    jz .bad_dep
    mov rsi, rax
    lea rdi, [wf_arena]
    call json_new_str
    mov rdi, r15
    mov rsi, rax
    call json_push
    mov r14, [r14 + JN.next]
    jmp .dep
.deps_done:
    mov rdi, r15
    call json_len
    test rax, rax
    jz .limits
    mov r8, r15
    mov rdi, [obj]
    ZSTR rsi, "dependsOn"
    call wf_set
.limits:
    ; a limit of the wrong type would be dropped, and the step would run without it
    ZSTR r15, "readOnly"
    call .bool_key
    jnz .bad_bool
    ZSTR r15, "read_only"
    call .bool_key
    jnz .bad_bool
    mov rdi, rbx
    ZSTR rsi, "tools"
    call wf_member
    mov r14, rax
    mov rdi, rax
    call wf_isnull
    test eax, eax
    jnz .texts
    mov rdi, r14
    call json_type
    cmp eax, JT_ARR
    jne .bad_tools
    mov r15, [r14 + JN.ptr]
.tool_check:
    test r15, r15
    jz .texts
    cmp byte [r15 + JN.type], JT_STR
    jne .bad_tools
    mov r15, [r15 + JN.next]
    jmp .tool_check
.texts:
    lea r15, [step_texts]
.text_key:
    cmp byte [r15], 0
    je .tools
    mov rdi, rbx
    mov rsi, r15
    call wf_text
    test rdx, rdx
    jz .text_next
    mov r8, rax
    mov r9, rdx
    mov rdi, [obj]
    mov rsi, r15
    call wf_set_str
.text_next:
    mov rdi, r15
    call str_len
    lea r15, [r15 + rax + 1]
    jmp .text_key
.tools:
    mov rdi, r14
    call wf_isnull
    test eax, eax
    jnz .read_only
    call wf_arr
    mov r15, rax
    mov r14, [r14 + JN.ptr]
.tool:
    test r14, r14
    jz .tools_done
    mov rdi, r14
    call json_str
    mov rdi, rax
    mov rsi, rdx
    call str_trim_js
    test rdx, rdx
    jz .tool_next
    mov rsi, rax
    lea rdi, [wf_arena]
    call json_new_str
    mov rdi, r15
    mov rsi, rax
    call json_push
.tool_next:
    mov r14, [r14 + JN.next]
    jmp .tool
.tools_done:
    mov r8, r15
    mov rdi, [obj]
    ZSTR rsi, "tools"
    call wf_set
.read_only:
    mov rdi, rbx
    ZSTR rsi, "readOnly"
    call wf_member
    mov r14, rax
    mov rdi, rax
    call json_type
    cmp eax, JT_BOOL
    je .has_ro
    mov rdi, rbx
    ZSTR rsi, "read_only"
    call wf_member
    mov r14, rax
    mov rdi, rax
    call json_type
    cmp eax, JT_BOOL
    jne .on_error
.has_ro:
    lea rdi, [wf_arena]
    movzx esi, byte [r14 + JN.flag]
    call json_new_bool
    mov r8, rax
    mov rdi, [obj]
    ZSTR rsi, "readOnly"
    call wf_set
.on_error:
    mov rdi, rbx
    ZSTR rsi, "onError"
    call wf_member
    mov rdi, rax
    call json_str
    test rax, rax
    jnz .lower
    mov rdi, rbx
    ZSTR rsi, "on_error"
    call wf_member
    mov rdi, rax
    call json_str
    test rax, rax
    jz .push
.lower:
    mov r14, rax
    mov r15, rdx
    mov qword [wf_tmp + BUF.len], 0
    lea rdi, [wf_tmp]
    mov rsi, r14
    mov rdx, r15
    call str_lower
    mov rsi, [wf_tmp + BUF.ptr]
    mov rdx, [wf_tmp + BUF.len]
    call wf_dup
    mov r14, rax
    mov r15, rdx
    STREQ r14, r15, "fail"
    jnz .push
    STREQ r14, r15, "continue"
    jz .bad_on_error
    mov r8, r14
    mov r9, r15
    mov rdi, [obj]
    ZSTR rsi, "onError"
    call wf_set_str
.push:
    mov rdi, [steps]
    mov rsi, [obj]
    call json_push
    mov rbx, [rbx + JN.next]
    jmp .step
.check:
    mov rdi, [steps]
    call wf_validate
    test rax, rax
    js .out
    mov rax, [spec]
    jmp .out

; ZF clear when the member r15 of rbx is neither absent nor a boolean
.bool_key:
    sub rsp, 8
    mov rdi, rbx
    mov rsi, r15
    call wf_member
    mov r14, rax
    mov rdi, rax
    call wf_isnull
    test eax, eax
    jnz .bool_ok
    cmp byte [r14 + JN.type], JT_BOOL
    jne .bool_done
.bool_ok:
    xor eax, eax
.bool_done:
    lea rsp, [rsp + 8]              ; keep the flags
    ret

.not_object:
    ERRF "Workflow must be a JSON object"
    jmp .out
.bad_name:
    ERRF `Invalid workflow name "%s" (use 1-64 ASCII letters, digits, '-' or '_')`, r12, r13
    jmp .out
.bad_input:
    ERRF 'Invalid workflow input name "%s"', r12, r13
    jmp .out
.no_steps:
    ERRF "Workflow requires a non-empty `steps` array"
    jmp .out
.bad_step:
    ERRF "Each workflow step must be a JSON object"
    jmp .out
.bad_id:
    ERRF `Invalid step id "%s" (use 1-64 ASCII letters, digits, '-' or '_')`, r12, r13
    jmp .out
.no_prompt:
    ERRF 'Step "%s" requires a non-empty `prompt`', qword [name], qword [nlen]
    jmp .out
.deps_type:
    ERRF 'Step "%s" needs `dependsOn` to be a list of step ids', qword [name], qword [nlen]
    jmp .out
.bad_dep:
    ERRF 'Step "%s" has an invalid dependsOn entry', qword [name], qword [nlen]
    jmp .out
.bad_bool:
    mov rdi, r15
    call str_len
    mov r14, rax
    ERRF 'Step "%s" needs `%s` to be true or false, without quotes', qword [name], qword [nlen], r15, r14
    jmp .out
.bad_tools:
    ERRF 'Step "%s" needs `tools` to be a list of tool names', qword [name], qword [nlen]
    jmp .out
.bad_on_error:
    ERRF 'Step "%s" has invalid onError "%s" (expected "fail" or "continue")', qword [name], qword [nlen], r14, r15
.out:
    LEAVE
    %undef spec
    %undef src
    %undef inputs
    %undef steps
    %undef name
    %undef nlen
    %undef cur
    %undef obj
    %undef isarr

; wf_validate: unique ids, known dependencies, no cycle, and every {{steps.<id>}} names a
; step upstream.  in rdi = the canonical steps array     out rax = 0 / -E_MSG
PRIV wf_validate
    ENTER 96
    %define n      L(0)
    %define steps  L(8)            ; STEP* rows: node, degree, mark
    %define index  L(16)           ; object: id -> row number
    %define queue  L(24)
    %define head   L(32)
    %define tail   L(40)
    %define pos    L(48)
    %define plen   L(56)
    %define ref    L(64)
    %define rlen   L(72)
    %define sid    L(80)
    %define sidlen L(88)
    mov r12, rdi
    call json_len
    mov [n], rax
    imul rsi, rax, 32               ; node, degree, mark, (queue slot)
    lea rdi, [wf_arena]
    call arena_zalloc
    mov [steps], rax
    mov r14, rax
    call wf_obj
    mov [index], rax
    ; ids
    mov rbx, [r12 + JN.ptr]
    xor r13d, r13d
.id:
    test rbx, rbx
    jz .ids_done
    mov [r14], rbx
    JSTR rbx, "id"
    mov r15, rax
    mov r12, rdx
    mov rdi, [index]
    mov rsi, rax
    call json_get
    test rax, rax
    jnz .duplicate
    lea rdi, [wf_arena]
    mov rsi, [index]
    mov rdx, r15
    mov rcx, r12
    mov r8, r13
    call json_set_i64
    add r14, 32
    inc r13
    mov rbx, [rbx + JN.next]
    jmp .id
.ids_done:
    ; degrees
    mov r14, [steps]
    xor r13d, r13d
.degree:
    cmp r13, [n]
    jae .kahn_start
    mov rbx, [r14]
    JSTR rbx, "id"
    mov [sid], rax
    mov [sidlen], rdx
    JGET rbx, "dependsOn"
    mov rdi, rax
    call json_first
    mov rbx, rax
.dep:
    test rbx, rbx
    jz .degree_next
    mov rdi, rbx
    call json_str
    mov r15, rax
    mov r12, rdx
    mov rdi, rax
    mov rsi, rdx
    mov rdx, [sid]
    mov rcx, [sidlen]
    call str_eq
    test eax, eax
    jnz .self
    mov rdi, [index]
    mov rsi, r15
    mov rdx, r12
    call json_get
    test rax, rax
    jz .unknown
    inc qword [r14 + 8]
    mov rbx, [rbx + JN.next]
    jmp .dep
.degree_next:
    add r14, 32
    inc r13
    jmp .degree
.kahn_start:
    mov qword [head], 0
    mov qword [tail], 0
    xor r13d, r13d
.seed:
    cmp r13, [n]
    jae .kahn
    mov rax, r13
    shl rax, 5
    add rax, [steps]
    cmp qword [rax + 8], 0
    jne .seed_next
    call .enqueue
.seed_next:
    inc r13
    jmp .seed
.kahn:
    mov rax, [head]
    cmp rax, [tail]
    jae .kahn_done
    inc qword [head]
    shl rax, 5
    add rax, [steps]
    mov rax, [rax + 24]             ; the row queued at this place
    shl rax, 5
    add rax, [steps]
    mov rdi, [rax]
    JSTR rdi, "id"
    mov [sid], rax
    mov [sidlen], rdx
    xor r13d, r13d
.follower:
    cmp r13, [n]
    jae .kahn
    mov r14, r13
    shl r14, 5
    add r14, [steps]
    mov rdi, [r14]
    JGET rdi, "dependsOn"
    mov rdi, rax
    call json_first
    mov rbx, rax
.its_dep:
    test rbx, rbx
    jz .follower_next
    mov rdi, rbx
    call json_str
    mov rdi, rax
    mov rsi, rdx
    mov rdx, [sid]
    mov rcx, [sidlen]
    call str_eq
    test eax, eax
    jz .its_next
    dec qword [r14 + 8]
    jnz .its_next
    call .enqueue
.its_next:
    mov rbx, [rbx + JN.next]
    jmp .its_dep
.follower_next:
    inc r13
    jmp .follower
.kahn_done:
    mov rax, [tail]
    cmp rax, [n]
    jne .cycle
    ; references: walk upstream from each step that has any
    mov r13, 0
.refs:
    cmp r13, [n]
    jae .fine
    mov r14, r13
    shl r14, 5
    add r14, [steps]
    mov rdi, [r14]
    JSTR rdi, "prompt"
    mov [pos], rax
    mov [plen], rdx
    mov qword [head], -1            ; upstream not yet marked
.ref:
    call wf_next_ref
    test rax, rax
    jz .refs_next
    mov [ref], rax
    mov [rlen], rdx
    cmp qword [head], 0
    je .marked
    call .mark
    mov qword [head], 0
.marked:
    mov rdi, [index]
    mov rsi, [ref]
    mov rdx, [rlen]
    call json_get
    test rax, rax
    jz .not_upstream
    mov rdi, rax
    call json_i64
    shl rax, 5
    add rax, [steps]
    cmp [rax + 16], r13             ; marked for step r13 (stored + 1)
    je .not_upstream
    lea rcx, [r13 + 1]
    cmp [rax + 16], rcx
    jne .not_upstream
    jmp .ref
.refs_next:
    inc r13
    jmp .refs
.fine:
    xor eax, eax
    jmp .out

; queue the step r13
.enqueue:
    mov rax, [tail]
    shl rax, 5
    add rax, [steps]
    mov [rax + 24], r13
    inc qword [tail]
    ret

; mark every step upstream of the step r13 with r13 + 1, using the queue slots as a stack
.mark:
    push rbx
    push r12
    push r14
    push r15
    sub rsp, 8
    xor r12d, r12d                  ; stack depth
    mov r14, r13                    ; row to expand
.expand:
    mov rax, r14
    shl rax, 5
    add rax, [steps]
    mov rdi, [rax]
    JGET rdi, "dependsOn"
    mov rdi, rax
    call json_first
    mov rbx, rax
.up:
    test rbx, rbx
    jz .pop
    mov rdi, rbx
    call json_str
    mov rsi, rax
    mov rdi, [index]
    call json_get
    mov rdi, rax
    call json_i64
    mov r15, rax
    shl rax, 5
    add rax, [steps]
    lea rcx, [r13 + 1]
    cmp [rax + 16], rcx
    je .up_next
    mov [rax + 16], rcx
    mov rax, r12
    shl rax, 5
    add rax, [steps]
    mov [rax + 24], r15
    inc r12
.up_next:
    mov rbx, [rbx + JN.next]
    jmp .up
.pop:
    test r12, r12
    jz .marked_all
    dec r12
    mov rax, r12
    shl rax, 5
    add rax, [steps]
    mov r14, [rax + 24]
    jmp .expand
.marked_all:
    add rsp, 8
    pop r15
    pop r14
    pop r12
    pop rbx
    ret

.duplicate:
    ERRF 'Duplicate workflow step id "%s"', r15, r12
    jmp .out
.self:
    ERRF 'Step "%s" cannot depend on itself', qword [sid], qword [sidlen]
    jmp .out
.unknown:
    ERRF 'Step "%s" depends on unknown step "%s"', qword [sid], qword [sidlen], r15, r12
    jmp .out
.cycle:
    ERRF "Workflow steps contain a dependency cycle"
    jmp .out
.not_upstream:
    mov rdi, [r14]
    JSTR rdi, "id"
    mov r15, rax
    mov r12, rdx
    ERRF `Step "%s" references {{steps.%s}}, which is not an upstream dependency (add "%s" to dependsOn)`, r15, r12, qword [ref], qword [rlen], qword [ref], qword [rlen]
.out:
    LEAVE

; wf_next_ref: the next step id named by a {{steps.<id>}} in the text at L(pos), L(plen) of
; wf_validate (rbp is its frame).      out rax, rdx = id; rax = 0 at the end
PRIV wf_next_ref
    push rbx
    push r12
    push r13
.next:
    mov rdi, [pos]
    mov rsi, [plen]
    LSTR rdx, rcx, "}}"
    call str_find
    test rax, rax
    js .end
    mov r12, [pos]                  ; the part before the "}}"
    mov r13, rax
    lea rcx, [rax + 2]
    add [pos], rcx
    sub [plen], rcx
    ; the last "{{" in it
    lea rbx, [r13 - 2]
.open:
    test rbx, rbx
    js .next
    cmp word [r12 + rbx], "{{"
    je .key
    dec rbx
    jmp .open
.key:
    lea rdi, [r12 + rbx + 2]
    lea rsi, [r13 - 2]
    sub rsi, rbx
    call str_trim_js
    mov r12, rax
    mov r13, rdx
    mov rdi, rax
    mov rsi, rdx
    LSTR rdx, rcx, "steps."
    call str_starts
    test eax, eax
    jz .next
    add r12, 6
    sub r13, 6
    mov rdi, r12
    mov rsi, r13
    LSTR rdx, rcx, ".status"
    call str_ends
    test eax, eax
    jz .output
    sub r13, 7
    jmp .done
.output:
    mov rdi, r12
    mov rsi, r13
    LSTR rdx, rcx, ".output"
    call str_ends
    test eax, eax
    jz .done
    sub r13, 7
.done:
    test r13, r13
    jz .next
    mov rax, r12
    mov rdx, r13
    jmp .out
.end:
    xor eax, eax
.out:
    pop r13
    pop r12
    pop rbx
    ret
    %undef n
    %undef steps
    %undef index
    %undef queue
    %undef head
    %undef tail
    %undef pos
    %undef plen
    %undef ref
    %undef rlen
    %undef sid
    %undef sidlen

; ---- words ----

; wf_line: append the first line of a text, at most rdx characters.  in rdi, rsi, rdx
PRIV wf_line
    ENTER
    mov r12, rdi
    mov r13, rsi
    mov r14, rdx
    mov dl, 10
    call str_find_byte
    test rax, rax
    js .whole
    mov r13, rax
    test rax, rax
    jz .out
    cmp byte [r12 + rax - 1], 13
    jne .whole
    dec r13
.whole:
    xor ecx, ecx
.next:
    cmp rcx, r13
    jae .put
    mov al, [r12 + rcx]
    and al, 0xc0
    cmp al, 0x80
    je .cont
    test r14, r14
    jz .put
    dec r14
.cont:
    inc rcx
    jmp .next
.put:
    mov rsi, r12
    mov rdx, rcx
    call wf_put
.out:
    LEAVE

; wf_summary: append the summary of a workflow.  in rdi = canonical node
PRIV wf_summary
    ENTER 32
    mov r12, rdi
    lea r13, [wf_out]
    JSTR r12, "name"
    mov r14, rax
    mov r15, rdx
    BFMT r13, "Workflow: %s", r14, r15
    JSTR r12, "description"
    test rdx, rdx
    jz .inputs
    mov r14, rax
    mov r15, rdx
    BFMT r13, `\n  %s`, r14, r15
.inputs:
    JGET r12, "inputs"
    mov rbx, [rax + JN.ptr]
    test rbx, rbx
    jz .steps
    LSTR rsi, rdx, `\n  Inputs:`
    call wf_put
.input:
    test rbx, rbx
    jz .steps
    BFMT r13, `\n    - %s [`, qword [rbx + JN.key], qword [rbx + JN.klen]
    JGET rbx, "required"
    mov rdi, rax
    xor esi, esi
    call json_bool
    mov r14d, eax
    LSTR rsi, rdx, "required]"
    test r14d, r14d
    jnz .req
    LSTR rsi, rdx, "optional]"
.req:
    call wf_put
    JSTR rbx, "default"
    test rax, rax
    jz .nodef
    mov r14, rax
    mov r15, rdx
    BFMT r13, " (default: %s)", r14, r15
.nodef:
    JSTR rbx, "description"
    mov r14, rax
    mov r15, rdx
    BFMT r13, ": %s", r14, r15
    mov rbx, [rbx + JN.next]
    jmp .input
.steps:
    LSTR rsi, rdx, `\n  Steps:`
    call wf_put
    JGET r12, "steps"
    mov rbx, [rax + JN.ptr]
.step:
    test rbx, rbx
    jz .out
    JSTR rbx, "id"
    mov r14, rax
    mov r15, rdx
    BFMT r13, `\n    - %s (`, r14, r15
    JGET rbx, "dependsOn"
    test rax, rax
    jnz .after
    LSTR rsi, rdx, "start"
    call wf_put
    jmp .meta
.after:
    mov r14, rax
    LSTR rsi, rdx, "after "
    call wf_put
    mov r14, [r14 + JN.ptr]
.dep:
    mov rdi, r14
    call json_str
    mov rsi, rax
    call wf_put
    mov r14, [r14 + JN.next]
    test r14, r14
    jz .meta
    LSTR rsi, rdx, ", "
    call wf_put
    jmp .dep
.meta:
    LSTR rsi, rdx, ")"
    call wf_put
    xor r14d, r14d                  ; written so far
    JSTR rbx, "agent"
    test rax, rax
    jz .model
    mov r15, rax
    mov [L(0)], rdx
    BFMT r13, " [agent=%s", r15, qword [L(0)]
    mov r14d, 1
.model:
    JSTR rbx, "model"
    test rax, rax
    jz .close
    mov r15, rax
    mov [L(0)], rdx
    LSTR rsi, rdx, " ["
    test r14d, r14d
    jz .open
    LSTR rsi, rdx, ", "
.open:
    call wf_put
    BFMT r13, "model=%s", r15, qword [L(0)]
    mov r14d, 1
.close:
    test r14d, r14d
    jz .preview
    LSTR rsi, rdx, "]"
    call wf_put
.preview:
    LSTR rsi, rdx, ": "
    call wf_put
    JSTR rbx, "prompt"
    mov rdi, rax
    mov rsi, rdx
    mov edx, 72
    call wf_line
    mov rbx, [rbx + JN.next]
    jmp .step
.out:
    LEAVE

; ---- the folders ----

; wf_dirs: the agent folder and the project folder, fresh.  out rax = 0 / negative
PRIV wf_dirs
    sub rsp, 8
    lea rdi, [wf_arena]
    call arena_reset
    call env_agent_dir
    test rax, rax
    js .out
    mov [wf_agent + STR.ptr], rax
    mov [wf_agent + STR.len], rdx
    lea rdi, [wf_arena]
    call sys_cwd
    test rax, rax
    js .out
    mov [wf_cwd + STR.ptr], rax
    mov [wf_cwd + STR.len], rdx
    xor eax, eax
.out:
    add rsp, 8
    ret

; wf_join: in rdi, rsi = folder, rdx = NUL-ended name     out rax, rdx = path in wf_arena
PRIV wf_join
    ENTER
    mov r12, rdi
    mov r13, rsi
    mov r14, rdx
    mov rdi, rdx
    call str_len
    mov r8, rax
    mov rcx, r14
    mov rsi, r12
    mov rdx, r13
    lea rdi, [wf_arena]
    call path_join
    LEAVE

; wf_read: read one workflow file.  in rdi, rsi = path     out rax = node / negative
PRIV wf_read
    ENTER STAT_size + 16
    mov r12, rdi
    mov r13, rsi
    lea rdx, [L(0)]
    call file_stat
    test rax, rax
    js .out
    mov eax, [L(0) + STAT.mode]
    and eax, S_IFMT
    cmp eax, S_IFREG
    jne .irregular
    lea rdi, [wf_arena]
    mov rsi, r12
    mov rdx, r13
    call json_parse_file
    test rax, rax
    js .out
    mov rdi, rax
    call wf_spec
    jmp .out
.irregular:
    ERRF "not a regular file"
.out:
    LEAVE

; wf_put_row: keep a row under its name, replacing one of the same name.  in rdi = WF*
PRIV wf_put_row
    ENTER
    mov r12, rdi
    mov rbx, [wf_found + BUF.ptr]
    mov r13, [wf_found + BUF.len]
    add r13, rbx
.next:
    cmp rbx, r13
    jae .add
    mov rdi, [rbx + WF.name]
    mov rsi, [rbx + WF.name + 8]
    mov rdx, [r12 + WF.name]
    mov rcx, [r12 + WF.name + 8]
    call str_eq
    test eax, eax
    jnz .replace
    add rbx, WF_size
    jmp .next
.replace:
    mov rdi, rbx
    mov rsi, r12
    mov edx, WF_size
    call mem_copy
    jmp .out
.add:
    lea rdi, [wf_found]
    mov rsi, r12
    mov edx, WF_size
    call buf_append
.out:
    LEAVE

; wf_scan_dir: the workflows of one folder.  in rdi, rsi = folder, rdx = scope
PRIV wf_scan_dir
    ENTER WF_size + 64
    %define row   L(0)
    %define dirp  L(WF_size)
    %define dirl  L(WF_size + 8)
    %define ents  L(WF_size + 16)
    %define count L(WF_size + 24)
    %define pass  L(WF_size + 32)
    mov [dirp], rdi
    mov [dirl], rsi
    mov [row + WF.scope], rdx
    mov rdx, rsi
    mov rsi, rdi
    lea rdi, [wf_arena]
    call dir_list
    test rax, rax
    js .out
    mov [ents], rax
    mov [count], rdx
    ; names of an earlier folder are not "in this folder"
    mov rbx, [wf_found + BUF.ptr]
    mov r13, [wf_found + BUF.len]
    add r13, rbx
.old:
    cmp rbx, r13
    jae .passes
    mov qword [rbx + WF.dir], 0
    add rbx, WF_size
    jmp .old
    ; first the usable files, then the others, which hide a name
.passes:
    mov qword [pass], 0
.pass:
    xor r15d, r15d
.entry:
    cmp r15, [count]
    jae .next_pass
    imul rbx, r15, DIRENT_size
    add rbx, [ents]
    mov r12, [rbx + DIRENT.ptr]
    mov r13, [rbx + DIRENT.len]
    cmp r13, 6
    jb .next
    cmp byte [r12 + r13 - 5], '.'
    jne .next
    cmp dword [r12 + r13 - 4], "json"
    jne .next
    mov rdi, [dirp]
    mov rsi, [dirl]
    mov rdx, r12
    call wf_join
    mov [row + WF.path], rax
    mov [row + WF.path + 8], rdx
    mov rdi, rax
    mov rsi, rdx
    call wf_read
    mov r14, rax
    test rax, rax
    js .bad
    cmp qword [pass], 0
    jne .next
    mov [row + WF.spec], rax
    mov qword [row + WF.why], 0
    mov qword [row + WF.why + 8], 0
    JSTR r14, "name"
    mov [row + WF.name], rax
    mov [row + WF.name + 8], rdx
    mov qword [row + WF.dir], 1
    ; `<name>.json` wins, else the first by file name
    mov rdi, r12
    lea rsi, [r13 - 5]
    mov rdx, rax
    mov rcx, [row + WF.name + 8]
    call str_eq
    test eax, eax
    jnz .keep
    mov rbx, [wf_found + BUF.ptr]
    mov r14, [wf_found + BUF.len]
    add r14, rbx
.seen:
    cmp rbx, r14
    jae .keep
    cmp qword [rbx + WF.dir], 0
    je .seen_next
    mov rdi, [rbx + WF.name]
    mov rsi, [rbx + WF.name + 8]
    mov rdx, [row + WF.name]
    mov rcx, [row + WF.name + 8]
    call str_eq
    test eax, eax
    jnz .next
.seen_next:
    add rbx, WF_size
    jmp .seen
.bad:
    cmp qword [pass], 0
    je .next
    mov rdi, r14
    call err_text
    mov rsi, rax
    mov r14, rdx
    mov qword [wf_tmp + BUF.len], 0
    push rsi
    sub rsp, 8
    lea rbx, [wf_tmp]
    BFMT rbx, "%s: ", qword [row + WF.path], qword [row + WF.path + 8]
    add rsp, 8
    pop rsi
    lea rdi, [wf_tmp]
    mov rdx, r14
    call buf_append
    mov rsi, [wf_tmp + BUF.ptr]
    mov rdx, [wf_tmp + BUF.len]
    call wf_dup
    mov [row + WF.why], rax
    mov [row + WF.why + 8], rdx
    mov qword [row + WF.spec], 0
    mov rsi, r12
    lea rdx, [r13 - 5]
    call wf_dup
    mov [row + WF.name], rax
    mov [row + WF.name + 8], rdx
.keep:
    lea rdi, [row]
    call wf_put_row
.next:
    inc r15
    jmp .entry
.next_pass:
    inc qword [pass]
    cmp qword [pass], 2
    jb .pass
.out:
    LEAVE
    %undef row
    %undef dirp
    %undef dirl
    %undef ents
    %undef count
    %undef pass

; wf_scan: all workflows, ordered by name, "build" left out.
; in  edi = 1 when project files may be read
PRIV wf_scan
    ENTER
    mov r12d, edi
    mov qword [wf_found + BUF.len], 0
    mov rdi, [wf_agent]
    mov rsi, [wf_agent + 8]
    ZSTR rdx, "workflows"
    call wf_join
    mov rdi, rax
    mov rsi, rdx
    xor edx, edx
    call wf_scan_dir
    test r12d, r12d
    jz .drop
    mov rdi, [wf_cwd]
    mov rsi, [wf_cwd + 8]
    ZSTR rdx, ".pi/workflows"
    call wf_join
    mov rdi, rax
    mov rsi, rdx
    mov edx, 1
    call wf_scan_dir
.drop:                              ; a file never replaces the built-in
    xor ebx, ebx
.find:
    cmp rbx, [wf_found + BUF.len]
    jae .sort
    mov rax, [wf_found + BUF.ptr]
    add rax, rbx
    STREQ [rax + WF.name], [rax + WF.name + 8], "build"
    jz .step
    mov rdi, [wf_found + BUF.ptr]
    add rdi, rbx
    lea rsi, [rdi + WF_size]
    mov rdx, [wf_found + BUF.len]
    sub rdx, rbx
    sub rdx, WF_size
    call mem_move
    sub qword [wf_found + BUF.len], WF_size
    jmp .find
.step:
    add rbx, WF_size
    jmp .find
.sort:
    mov rax, [wf_found + BUF.len]
    xor edx, edx
    mov ecx, WF_size
    div rcx
    cmp rax, 2
    jb .out
    mov rsi, rax
    mov rdi, [wf_found + BUF.ptr]
    mov edx, WF_size
    lea rcx, [str_order]
    xor r8d, r8d
    call mem_sort
.out:
    LEAVE

; wf_by_name: the usable or unusable row of a name, after wf_scan.  in rdi, rsi
; out rax = WF* or 0
PRIV wf_by_name
    ENTER
    mov r12, rdi
    mov r13, rsi
    mov rbx, [wf_found + BUF.ptr]
    mov r14, [wf_found + BUF.len]
    add r14, rbx
.next:
    cmp rbx, r14
    jae .no
    mov rdi, [rbx + WF.name]
    mov rsi, [rbx + WF.name + 8]
    mov rdx, r12
    mov rcx, r13
    call str_eq
    test eax, eax
    jnz .yes
    add rbx, WF_size
    jmp .next
.yes:
    mov rax, rbx
    jmp .out
.no:
    xor eax, eax
.out:
    LEAVE

; wf_load: a saved workflow by name.  in rdi, rsi = name, edx = 1 for project files
; out rax = WF* / -E_MSG
PRIV wf_load
    ENTER
    mov r12, rdi
    mov r13, rsi
    mov r14d, edx
    call wf_id_ok
    test eax, eax
    jz .bad
    mov edi, r14d
    call wf_scan
    mov rdi, r12
    mov rsi, r13
    call wf_by_name
    test rax, rax
    jz .missing
    cmp qword [rax + WF.spec], 0
    je .broken
    jmp .out
.broken:
    mov rbx, rax
    ERRF 'Workflow "%s" cannot be used: %s', r12, r13, qword [rbx + WF.why], qword [rbx + WF.why + 8]
    jmp .out
.missing:
    ERRF 'Workflow "%s" not found', r12, r13
    jmp .out
.bad:
    ERRF 'Invalid workflow name "%s"', r12, r13
.out:
    LEAVE

; wf_listing: append the lines of `list`.  in edi = 1 for project files
PRIV wf_listing
    ENTER
    call wf_scan
    lea r12, [wf_out]
    LSTR rsi, rdx, "build [built-in] — "
    call wf_put
    lea rsi, [wf_build_desc]
    mov edx, wf_build_desc_len
    call wf_put
    xor r14d, r14d                  ; usable ones
    mov rbx, [wf_found + BUF.ptr]
    mov r13, [wf_found + BUF.len]
    add r13, rbx
.count:
    cmp rbx, r13
    jae .counted
    cmp qword [rbx + WF.spec], 0
    je .count_next
    inc r14
.count_next:
    add rbx, WF_size
    jmp .count
.counted:
    test r14, r14
    jnz .rows
    mov rdi, [wf_agent]
    mov rsi, [wf_agent + 8]
    ZSTR rdx, "workflows"
    call wf_join
    mov r14, rax
    mov r15, rdx
    BFMT r12, `\nNo saved workflows yet. Ask the agent to save one, or add JSON under %s.`, r14, r15
    jmp .out
.rows:
    mov rbx, [wf_found + BUF.ptr]
.row:
    cmp rbx, r13
    jae .out
    mov r14, [rbx + WF.spec]
    test r14, r14
    jz .row_next
    LSTR rsi, rdx, `\n`
    call wf_put
    mov rsi, [rbx + WF.name]
    mov rdx, [rbx + WF.name + 8]
    call wf_put
    call .scope
    LSTR rsi, rdx, " — "
    call wf_put
    JSTR r14, "description"
    test rdx, rdx
    jnz .desc
    LSTR rax, rdx, "(no description)"
.desc:
    mov rsi, rax
    call wf_put
    JGET r14, "steps"
    mov r15, rax
    mov rdi, rax
    call json_len
    BFMT r12, " (%u steps: ", rax
    mov r15, [r15 + JN.ptr]
.id:
    JSTR r15, "id"
    mov rsi, rax
    call wf_put
    mov r15, [r15 + JN.next]
    test r15, r15
    jz .ids
    LSTR rsi, rdx, " → "
    call wf_put
    jmp .id
.ids:
    LSTR rsi, rdx, ")"
    call wf_put
.row_next:
    add rbx, WF_size
    jmp .row
.out:
    LEAVE
.scope:
    sub rsp, 8
    LSTR rsi, rdx, " [global]"
    cmp qword [rbx + WF.scope], 0
    je .put
    LSTR rsi, rdx, " [project]"
.put:
    call wf_put
    add rsp, 8
    ret

; wf_tool_list: the text of the tool's `list`; rax = the number of workflows
PRIV wf_tool_list
    ENTER
    mov edi, edi
    call wf_scan
    lea rsi, [wf_build_summary]
    mov edx, wf_build_summary_len
    call wf_put
    mov r14d, 1
    mov rbx, [wf_found + BUF.ptr]
    mov r13, [wf_found + BUF.len]
    add r13, rbx
.row:
    cmp rbx, r13
    jae .out
    cmp qword [rbx + WF.spec], 0
    je .next
    inc r14
    LSTR rsi, rdx, `\n\n[global] `
    cmp qword [rbx + WF.scope], 0
    je .put
    LSTR rsi, rdx, `\n\n[project] `
.put:
    call wf_put
    mov rdi, [rbx + WF.spec]
    call wf_summary
.next:
    add rbx, WF_size
    jmp .row
.out:
    mov rax, r14
    LEAVE

; ---- runs ----

; wf_run_node: the canonical node of a run record.  in rdi = parsed node, rsi, rdx = run id
; out rax = node or 0 when it is not a run
PRIV wf_run_node
    ENTER 48
    mov r12, rdi
    mov [L(0)], rsi
    mov [L(8)], rdx
    JSTR r12, "runId"
    test rax, rax
    jz .no
    JSTR r12, "workflow"
    test rax, rax
    jz .no
    mov r14, rax
    mov r15, rdx
    call wf_obj
    mov r13, rax
    mov rdi, rax
    ZSTR rsi, "runId"
    mov r8, [L(0)]
    mov r9, [L(8)]
    call wf_set_str
    mov rdi, r13
    ZSTR rsi, "workflow"
    mov r8, r14
    mov r9, r15
    call wf_set_str
    JSTR r12, "status"
    test rax, rax
    jnz .status
    LSTR rax, rdx, "unknown"
.status:
    mov r8, rax
    mov r9, rdx
    mov rdi, r13
    ZSTR rsi, "status"
    call wf_set_str
    ; inputs that are texts, in the order of their names
    call wf_obj
    mov r14, rax
    mov r8, rax
    mov rdi, r13
    ZSTR rsi, "inputs"
    call wf_set
    JGET r12, "inputs"
    mov r15, rax
    mov rdi, rax
    call json_type
    cmp eax, JT_OBJ
    jne .steps
    mov qword [L(16)], 0            ; the name last written
    mov qword [L(24)], 0
.smallest:
    mov rbx, [r15 + JN.ptr]
    xor ecx, ecx
    mov [L(32)], rcx                ; the best so far
.scan:
    test rbx, rbx
    jz .take
    cmp byte [rbx + JN.type], JT_STR
    jne .scan_next
    cmp qword [L(16)], 0
    je .after
    mov rdi, [rbx + JN.key]
    mov rsi, [rbx + JN.klen]
    mov rdx, [L(16)]
    mov rcx, [L(24)]
    call str_cmp
    test eax, eax
    jle .scan_next
.after:
    mov rax, [L(32)]
    test rax, rax
    jz .better
    mov rdx, [rax + JN.key]
    mov rcx, [rax + JN.klen]
    mov rdi, [rbx + JN.key]
    mov rsi, [rbx + JN.klen]
    call str_cmp
    test eax, eax
    jge .scan_next
.better:
    mov [L(32)], rbx
.scan_next:
    mov rbx, [rbx + JN.next]
    jmp .scan
.take:
    mov rbx, [L(32)]
    test rbx, rbx
    jz .steps
    mov rax, [rbx + JN.key]
    mov [L(16)], rax
    mov rax, [rbx + JN.klen]
    mov [L(24)], rax
    mov rdi, rbx
    call json_str
    mov rsi, rax
    lea rdi, [wf_arena]
    call json_new_str
    mov r8, rax
    lea rdi, [wf_arena]
    mov rsi, r14
    mov rdx, [L(16)]
    mov rcx, [L(24)]
    call json_set
    jmp .smallest
.steps:
    call wf_arr
    mov r14, rax
    mov r8, rax
    mov rdi, r13
    ZSTR rsi, "steps"
    call wf_set
    JGET r12, "steps"
    mov rdi, rax
    call json_first
    mov rbx, rax
.step:
    test rbx, rbx
    jz .times
    call wf_obj
    mov r15, rax
    mov rdi, r14
    mov rsi, rax
    call json_push
    ZSTR rsi, "id"
    LSTR rax, rdx, ""
    call .copy
    ZSTR rsi, "status"
    LSTR rax, rdx, "pending"
    call .copy
    ZSTR rsi, "output"
    LSTR rax, rdx, ""
    call .copy
    ZSTR rsi, "handle"
    xor eax, eax
    call .copy
    ZSTR rsi, "error"
    xor eax, eax
    call .copy
    ZSTR rsi, "startedAt"
    call .number
    ZSTR rsi, "finishedAt"
    call .number
    mov rbx, [rbx + JN.next]
    jmp .step
.times:
    mov r15, r13
    mov rbx, r12
    ZSTR rsi, "createdAt"
    call .time
    ZSTR rsi, "updatedAt"
    call .time
    mov rax, r13
    jmp .out
.no:
    xor eax, eax
.out:
    LEAVE
; copy the text member rsi of rbx into r15, or the default rax, rdx (rax = 0: leave out)
.copy:
    push rsi
    push rax
    push rdx
    mov rdi, rsi
    call str_len
    mov rdx, rax
    mov rsi, [rsp + 16]
    mov rdi, rbx
    call json_get_str
    test rax, rax
    jnz .have
    mov rdx, [rsp]
    mov rax, [rsp + 8]
    test rax, rax
    jz .skip
.have:
    mov r8, rax
    mov r9, rdx
    mov rdi, r15
    mov rsi, [rsp + 16]
    call wf_set_str
.skip:
    add rsp, 24
    ret
; .number: a whole number that is not negative, else left out; .time: or 0
.number:
    push rsi
    mov rdi, rbx
    call wf_member
    mov rdi, rax
    call json_i64
    test edx, edx
    jz .none
    test rax, rax
    js .none
    jmp .store
.none:
    add rsp, 8
    ret
.time:
    push rsi
    mov rdi, rbx
    call wf_member
    mov rdi, rax
    call json_i64
    test edx, edx
    jz .zero
    test rax, rax
    jns .store
.zero:
    xor eax, eax
.store:
    mov rsi, rax
    lea rdi, [wf_arena]
    call json_new_i64
    mov r8, rax
    mov rdi, r15
    mov rsi, [rsp]
    call wf_set
    add rsp, 8
    ret

; wf_load_run: in rdi, rsi = run id       out rax = node / negative
PRIV wf_load_run
    ENTER
    mov r12, rdi
    mov r13, rsi
    call wf_id_ok
    test eax, eax
    jz .bad
    mov qword [wf_tmp + BUF.len], 0
    lea rbx, [wf_tmp]
    BFMT rbx, "%s/workflow-runs/%s.json", qword [wf_agent], qword [wf_agent + 8], r12, r13
    mov rsi, [wf_tmp + BUF.ptr]
    mov rdx, [wf_tmp + BUF.len]
    call wf_dup
    mov rsi, rax
    lea rdi, [wf_arena]
    xor ecx, ecx
    call file_read
    test rax, rax
    js .missing
    mov rsi, rax
    lea rdi, [wf_arena]
    call json_parse
    test rax, rax
    js .out
    mov rdi, rax
    mov rsi, r12
    mov rdx, r13
    call wf_run_node
    test rax, rax
    jnz .out
    ERRF 'Workflow run "%s" is not a run record', r12, r13
    jmp .out
.missing:
    ERRF 'Workflow run "%s" not found', r12, r13
    jmp .out
.bad:
    ERRF 'Invalid run id "%s"', r12, r13
.out:
    LEAVE

; wf_updated: in rdi = run node      out rax = updatedAt
PRIV wf_updated
    sub rsp, 8
    JGET rdi, "updatedAt"
    mov rdi, rax
    call json_i64
    add rsp, 8
    ret

; newest first.  in rdi, rsi = rows of one node pointer
PRIV wf_newer
    push rbx
    push r12
    sub rsp, 8
    mov r12, [rsi]
    mov rdi, [rdi]
    call wf_updated
    mov rbx, rax
    mov rdi, r12
    call wf_updated
    xor ecx, ecx
    cmp rax, rbx
    seta cl                         ; the second is newer
    mov edx, -1
    cmovb ecx, edx
    mov eax, ecx
    add rsp, 8
    pop r12
    pop rbx
    ret

; wf_list_runs: the newest runs.  in rdi = most
; out rax = array of node pointers, rdx = count
PRIV wf_list_runs
    ENTER 32
    mov [L(0)], rdi
    mov rdi, [wf_agent]
    mov rsi, [wf_agent + 8]
    ZSTR rdx, "workflow-runs"
    call wf_join
    mov [L(8)], rax
    mov [L(16)], rdx
    mov rsi, rax
    lea rdi, [wf_arena]
    call dir_list
    test rax, rax
    js .none
    mov r12, rax                    ; entries
    mov r13, rdx
    lea rdi, [wf_arena]
    lea rsi, [rdx * 8 + 8]
    call arena_alloc
    mov r14, rax
    xor r15d, r15d                  ; runs
.next:
    test r13, r13
    jz .sort
    mov rbx, r12
    add r12, DIRENT_size
    dec r13
    mov rax, [rbx + DIRENT.ptr]
    mov rcx, [rbx + DIRENT.len]
    cmp rcx, 6
    jb .next
    cmp byte [rax + rcx - 5], '.'
    jne .next
    cmp dword [rax + rcx - 4], "json"
    jne .next
    mov rdi, [L(8)]
    mov rsi, [L(16)]
    mov rdx, rax
    call wf_join
    mov rsi, rax
    lea rdi, [wf_arena]
    xor ecx, ecx
    call file_read
    test rax, rax
    js .next
    mov rsi, rax
    lea rdi, [wf_arena]
    call json_parse
    test rax, rax
    js .next
    mov rdi, rax
    mov rsi, [rbx + DIRENT.ptr]
    mov rdx, [rbx + DIRENT.len]
    sub rdx, 5
    call wf_run_node
    test rax, rax
    jz .next
    mov [r14 + r15 * 8], rax
    inc r15
    jmp .next
.sort:
    cmp r15, 2
    jb .cut
    mov rdi, r14
    mov rsi, r15
    mov edx, 8
    lea rcx, [wf_newer]
    xor r8d, r8d
    call mem_sort
.cut:
    cmp r15, [L(0)]
    cmova r15, [L(0)]
    mov rax, r14
    mov rdx, r15
    jmp .out
.none:
    xor edx, edx
.out:
    LEAVE

; wf_report: append the report of a run.  in rdi = canonical run node
PRIV wf_report
    ENTER 32
    mov r12, rdi
    lea r13, [wf_out]
    JSTR r12, "runId"
    mov r14, rax
    mov r15, rdx
    BFMT r13, "Workflow run `%s` (", r14, r15
    JSTR r12, "workflow"
    mov rsi, rax
    call wf_put
    JSTR r12, "status"
    mov r14, rax
    mov r15, rdx
    BFMT r13, ") — status: %s", r14, r15
    JGET r12, "steps"
    mov rbx, [rax + JN.ptr]
.step:
    test rbx, rbx
    jz .out
    JSTR rbx, "status"
    mov r14, rax
    mov r15, rdx
    LSTR rsi, rdx, `\n  · `
    STREQ r14, r15, "completed"
    jz .f
    LSTR rsi, rdx, `\n  ✓ `
    jmp .icon
.f:
    STREQ r14, r15, "failed"
    jz .r
    LSTR rsi, rdx, `\n  ✗ `
    jmp .icon
.r:
    STREQ r14, r15, "running"
    jz .s
    LSTR rsi, rdx, `\n  ◐ `
    jmp .icon
.s:
    STREQ r14, r15, "skipped"
    mov rsi, 0
    jz .plain
    LSTR rsi, rdx, `\n  ⊘ `
    jmp .icon
.plain:
    LSTR rsi, rdx, `\n  · `
.icon:
    call wf_put
    JSTR rbx, "id"
    mov rsi, rax
    call wf_put
    BFMT r13, " [%s]", r14, r15
    JSTR rbx, "error"
    test rax, rax
    jz .output
    mov r14, rax
    mov r15, rdx
    BFMT r13, " — error: %s", r14, r15
    jmp .next
.output:
    JSTR rbx, "output"
    test rdx, rdx
    jz .next
    mov r14, rax
    mov r15, rdx
    LSTR rsi, rdx, " — "
    call wf_put
    mov rdi, r14
    mov rsi, r15
    mov edx, 120
    call wf_line
.next:
    mov rbx, [rbx + JN.next]
    jmp .step
.out:
    LEAVE

; wf_outputs: append the outputs of a run's steps.  in rdi = run node, rsi = 1 for
; "--- id ---" (the command), 0 for the heading of the tool
PRIV wf_outputs
    ENTER 16
    mov r12, rsi
    JGET rdi, "steps"
    mov rbx, [rax + JN.ptr]
    lea r13, [wf_out]
.step:
    test rbx, rbx
    jz .out
    JSTR rbx, "output"
    test rdx, rdx
    jz .next
    mov r14, rax
    mov r15, rdx
    JSTR rbx, "id"
    mov [L(0)], rax
    mov [L(8)], rdx
    test r12, r12
    jz .tool
    BFMT r13, `\n\n--- %s ---\n%s`, qword [L(0)], qword [L(8)], r14, r15
    jmp .next
.tool:
    BFMT r13, "\n\n### Step `%s`\n%s", qword [L(0)], qword [L(8)], r14, r15
.next:
    mov rbx, [rbx + JN.next]
    jmp .step
.out:
    LEAVE

; wf_reports: all reports of wf_list_runs, or that there are none.
; in  rdi = most, rsi, rdx = between them
PRIV wf_reports
    ENTER 16
    mov [L(0)], rsi
    mov [L(8)], rdx
    call wf_list_runs
    test rdx, rdx
    jz .none
    mov r12, rax
    mov r13, rdx
    xor r14d, r14d
.run:
    mov rdi, [r12 + r14 * 8]
    call wf_report
    inc r14
    cmp r14, r13
    jae .out
    mov rsi, [L(0)]
    mov rdx, [L(8)]
    call wf_put
    jmp .run
.none:
    LSTR rsi, rdx, "No workflow runs recorded yet."
    call wf_put
.out:
    LEAVE

; ---- saving and deleting ----

; wf_symlink: in rdi, rsi = path      out rax = 0, or -E_MSG when it is a symbolic link
PRIV wf_symlink
    ENTER STAT_size + 16
    mov r12, rdi
    mov r13, rsi
    lea rdx, [L(0)]
    call file_lstat
    test rax, rax
    js .fine
    mov eax, [L(0) + STAT.mode]
    and eax, S_IFMT
    cmp eax, S_IFLNK
    jne .fine
    ERRF "Refusing to follow symlink at %s", r12, r13
    jmp .out
.fine:
    xor eax, eax
.out:
    LEAVE

; wf_file: the path of `<name>.json` in the folder of a scope.
; in  rdi, rsi = folder, rdx, rcx = name      out rax, rdx = path in wf_arena
PRIV wf_file
    ENTER
    mov r12, rdx
    mov r13, rcx
    mov qword [wf_tmp + BUF.len], 0
    lea rbx, [wf_tmp]
    BFMT rbx, "%s/%s.json", rdi, rsi, r12, r13
    mov rsi, [wf_tmp + BUF.ptr]
    mov rdx, [wf_tmp + BUF.len]
    call wf_dup
    LEAVE

; wf_save: in rdi = canonical spec, rsi, rdx = scope      out rax, rdx = path / -E_MSG
PRIV wf_save
    ENTER 64
    mov r12, rdi
    mov r13, rsi
    mov r14, rdx
    JSTR r12, "name"
    mov [L(0)], rax
    mov [L(8)], rdx
    STREQ rax, rdx, "build"
    jnz .builtin
    STREQ r13, r14, "project"
    jnz .project
    test r14, r14
    jz .global
    STREQ r13, r14, "global"
    jnz .global
    ERRF 'Invalid workflow scope "%s" (expected global or project)', r13, r14
    jmp .out
.project:
    mov rdi, [wf_cwd]
    mov rsi, [wf_cwd + 8]
    ZSTR rdx, ".pi"
    call wf_join
    mov rdi, rax
    mov rsi, rdx
    call wf_symlink
    test rax, rax
    js .out
    mov rdi, [wf_cwd]
    mov rsi, [wf_cwd + 8]
    ZSTR rdx, ".pi/workflows"
    call wf_join
    mov r15d, 0o644
    jmp .dir
.global:
    mov rdi, [wf_agent]
    mov rsi, [wf_agent + 8]
    ZSTR rdx, "workflows"
    call wf_join
    mov r15d, 0o600
.dir:
    mov r13, rax
    mov r14, rdx
    mov rdi, rax
    mov rsi, rdx
    call wf_symlink
    test rax, rax
    js .out
    mov rdi, r13
    mov rsi, r14
    mov rdx, [L(0)]
    mov rcx, [L(8)]
    call wf_file
    mov [L(16)], rax
    mov [L(24)], rdx
    mov rdi, rax
    mov rsi, rdx
    call wf_symlink
    test rax, rax
    js .out
    mov rdi, r13
    mov rsi, r14
    mov edx, 0o755
    cmp r15d, 0o600
    jne .make
    mov edx, 0o700
.make:
    call dir_make_all
    test rax, rax
    js .out
    cmp r15d, 0o600
    jne .write
    mov rdi, r13
    mov rsi, r14
    mov edx, 0o700
    call file_chmod
.write:
    mov qword [wf_tmp + BUF.len], 0
    lea rdi, [wf_tmp]
    mov rsi, r12
    mov edx, 2
    call json_write_pretty
    test rax, rax
    js .out
    mov rdi, [L(16)]
    mov rsi, [L(24)]
    mov rdx, [wf_tmp + BUF.ptr]
    mov rcx, [wf_tmp + BUF.len]
    mov r8d, r15d
    call file_write_atomic
    test rax, rax
    js .out
    mov rax, [L(16)]
    mov rdx, [L(24)]
    jmp .out
.builtin:
    ERRF "`build` is built in. Save this workflow under another name."
.out:
    LEAVE

; wf_delete: in rdi, rsi = name, rdx = 1 for the project's    out rax, rdx = path / -E_MSG
PRIV wf_delete
    ENTER STAT_size + 48
    mov r12, rdi
    mov r13, rsi
    mov r14, rdx
    call wf_id_ok
    test eax, eax
    jz .bad
    STREQ r12, r13, "build"
    jnz .builtin
    ; the file `list` and `show` use; `<name>.json` otherwise, so that a broken one can go
    mov qword [L(16)], 0            ; it is a project workflow
    mov edi, 1
    call wf_scan
    mov rdi, r12
    mov rsi, r13
    call wf_by_name
    xor r15d, r15d
    test rax, rax
    jz .global_only
    cmp qword [rax + WF.spec], 0
    je .global_only
    cmp qword [rax + WF.scope], 0
    je .global_only
    mov qword [L(16)], 1
    test r14, r14
    jz .global_only
    mov r15, rax
    jmp .path
.global_only:
    test r14, r14
    jnz .path
    xor edi, edi
    call wf_scan
    mov rdi, r12
    mov rsi, r13
    call wf_by_name
    test rax, rax
    jz .path
    cmp qword [rax + WF.spec], 0
    je .path
    mov r15, rax
.path:
    test r15, r15
    jz .named
    mov rax, [r15 + WF.path]
    mov rdx, [r15 + WF.path + 8]
    jmp .have
.named:
    mov rdi, [wf_agent]
    mov rsi, [wf_agent + 8]
    ZSTR rdx, "workflows"
    test r14, r14
    jz .dir
    mov rdi, [wf_cwd]
    mov rsi, [wf_cwd + 8]
    ZSTR rdx, ".pi/workflows"
.dir:
    call wf_join
    mov rdi, rax
    mov rsi, rdx
    mov rdx, r12
    mov rcx, r13
    call wf_file
.have:
    mov [L(0)], rax
    mov [L(8)], rdx
    mov rdi, rax
    mov rsi, rdx
    lea rdx, [L(32)]
    call file_stat
    test rax, rax
    js .absent
    mov eax, [L(32) + STAT.mode]
    and eax, S_IFMT
    cmp eax, S_IFREG
    jne .absent
    mov rdi, [L(0)]
    mov rsi, [L(8)]
    call file_unlink
    test rax, rax
    js .out
    mov rax, [L(0)]
    mov rdx, [L(8)]
    jmp .out
.absent:
    LSTR rax, rdx, ""
    test r14, r14
    jnz .hint
    cmp qword [L(16)], 0
    je .hint
    LSTR rax, rdx, ". It is a project workflow; add --project."
.hint:
    mov r14, rax
    mov r15, rdx
    ERRF 'Workflow "%s" not found at %s%s', r12, r13, qword [L(0)], qword [L(8)], r14, r15
    jmp .out
.bad:
    ERRF 'Invalid workflow name "%s"', r12, r13
    jmp .out
.builtin:
    ERRF "`build` is built in and cannot be deleted."
.out:
    LEAVE

; ---- typo workflow ----

; wf_print: write wf_out without control codes, with a newline; empties it.
; out rax = 0 / -errno
PRIV wf_print
    sub rsp, 8
    mov rdi, [wf_out + BUF.ptr]
    mov rsi, [wf_out + BUF.len]
    test rsi, rsi
    jz .clean
    call str_strip_controls
    mov [wf_out + BUF.len], rax
.clean:
    lea rdi, [wf_out]
    mov esi, 10
    call buf_byte
    mov rdi, [wf_out + BUF.ptr]
    mov rsi, [wf_out + BUF.len]
    call out_write
    mov qword [wf_out + BUF.len], 0
    add rsp, 8
    ret

; wf_show: append what `show <name>` says.  in rdi, rsi = name, edx = 1 for project files
; out rax = 0 / -E_MSG
PRIV wf_show
    ENTER
    mov r14d, edx
    mov r12, rdi
    mov r13, rsi
    STREQ r12, r13, "build"
    jz .saved
    lea rsi, [wf_build_summary]
    mov edx, wf_build_summary_len
    call wf_put
    jmp .ok
.saved:
    mov rdi, r12
    mov rsi, r13
    mov edx, r14d
    call wf_load
    test rax, rax
    js .out
    mov rbx, rax
    mov rdi, [rbx + WF.spec]
    call wf_summary
    lea r12, [wf_out]
    BFMT r12, `\n  File: %s`, qword [rbx + WF.path], qword [rbx + WF.path + 8]
.ok:
    xor eax, eax
.out:
    LEAVE

; agents_workflow_cli: in rdi = STR array, rsi = count     out eax = exit code
FUNC agents_workflow_cli
    ENTER 16
    mov r12, rdi
    mov r13, rsi
    call wf_dirs
    test rax, rax
    js .error
    mov qword [wf_out + BUF.len], 0
    LSTR r14, r15, "list"
    test r13, r13
    jz .dispatch
    mov r14, [r12]
    mov r15, [r12 + 8]
.dispatch:
    STREQ r14, r15, "list"
    jnz .list
    STREQ r14, r15, "ls"
    jnz .list
    STREQ r14, r15, "show"
    jnz .show
    STREQ r14, r15, "runs"
    jnz .runs
    STREQ r14, r15, "status"
    jnz .status
    STREQ r14, r15, "delete"
    jnz .delete
    STREQ r14, r15, "rm"
    jnz .delete
    STREQ r14, r15, "-h"
    jnz .help
    STREQ r14, r15, "--help"
    jnz .help
    STREQ r14, r15, "help"
    jnz .help
    ERRF 'Unknown workflow subcommand "%s". Run `typo workflow --help`.', r14, r15
    jmp .error
.help:
    lea rdi, [wf_help]
    mov esi, wf_help_len
    call out_write
    jmp .ok
.list:
    mov edi, 1
    call wf_listing
    jmp .print
.show:
    ZSTR rbx, "Usage: typo workflow show <name>"
    cmp r13, 2
    jb .usage
    mov rdi, [r12 + STR_size]
    mov rsi, [r12 + STR_size + 8]
    mov edx, 1
    call wf_show
    test rax, rax
    js .error
    jmp .print
.runs:
    mov edi, 20
    LSTR rsi, rdx, `\n`
    call wf_reports
    jmp .print
.status:
    ZSTR rbx, "Usage: typo workflow status <run-id>"
    cmp r13, 2
    jb .usage
    mov rdi, [r12 + STR_size]
    mov rsi, [r12 + STR_size + 8]
    call wf_load_run
    test rax, rax
    js .error
    mov r14, rax
    mov rdi, rax
    call wf_report
    mov rdi, r14
    mov esi, 1
    call wf_outputs
    jmp .print
.delete:
    ZSTR rbx, "Usage: typo workflow delete <name> [--project]"
    cmp r13, 2
    jb .usage
    xor r14d, r14d
    xor ebx, ebx
.flag:
    cmp rbx, r13
    jae .flags
    imul rax, rbx, STR_size
    mov r15, rax
    STREQ [r12 + r15], [r12 + r15 + 8], "--project"
    jnz .project
    STREQ [r12 + r15], [r12 + r15 + 8], "-p"
    jz .flag_next
.project:
    mov r14d, 1
.flag_next:
    inc rbx
    jmp .flag
.flags:
    mov rdi, [r12 + STR_size]
    mov rsi, [r12 + STR_size + 8]
    mov rdx, r14
    call wf_delete
    test rax, rax
    js .error
    mov r14, rax
    mov r15, rdx
    lea rbx, [wf_out]
    mov rsi, [r12 + STR_size]
    mov rdx, [r12 + STR_size + 8]
    BFMT rbx, "Removed workflow `%s` (%s)", rsi, rdx, r14, r15
.print:
    call wf_print
    test rax, rax
    js .error
.ok:
    xor eax, eax
    jmp .out
.usage:
    mov rdi, rbx
    call str_len
    mov r14, rax
    ERRLN "%s", rbx, r14
    jmp .failed
.error:
    mov rdi, rax
    call err_report
.failed:
    mov eax, 1
.out:
    LEAVE

; wf_command: /workflow [list|show <name>|runs|status <id>].  in rdi, rsi = arguments,
; rdx = BUF* for the answer      out rax = 0 / -E_MSG
FUNC wf_command
    ENTER 16
    mov r12, rdx
    call str_trim
    mov r13, rax
    mov r14, rdx
    call wf_dirs
    test rax, rax
    js .out
    mov qword [wf_out + BUF.len], 0
    call cfg_trusted
    mov [L(0)], rax
    ; the first word, and what follows it
    mov rdi, r13
    mov rsi, r14
    mov dl, ' '
    call str_find_byte
    mov rbx, r14
    test rax, rax
    cmovns rbx, rax
    lea rdi, [r13 + rbx]
    mov rsi, r14
    sub rsi, rbx
    call str_trim
    mov r14, rax
    mov r15, rdx
    test rbx, rbx
    jz .list
    STREQ r13, rbx, "list"
    jnz .list
    STREQ r13, rbx, "show"
    jnz .show
    STREQ r13, rbx, "runs"
    jnz .runs
    STREQ r13, rbx, "status"
    jnz .status
    ERRF "/workflow %s is not available in the assembly build: it cannot run subagents. Use list, show, runs or status.", r13, rbx
    jmp .out
.list:
    mov edi, [L(0)]
    call wf_listing
    jmp .answer
.show:
    mov rdi, r14
    mov rsi, r15
    mov edx, [L(0)]
    call wf_show
    test rax, rax
    js .out
    jmp .answer
.runs:
    mov edi, 10
    LSTR rsi, rdx, `\n`
    call wf_reports
    jmp .answer
.status:
    mov rdi, r14
    mov rsi, r15
    call wf_load_run
    test rax, rax
    js .out
    mov r14, rax
    mov rdi, rax
    call wf_report
    mov rdi, r14
    mov esi, 1
    call wf_outputs
.answer:
    mov rdi, r12
    mov rsi, [wf_out + BUF.ptr]
    mov rdx, [wf_out + BUF.len]
    call buf_append
    xor eax, eax
.out:
    LEAVE

; ---- the tool ----

; wf_reply: finish a call with wf_out.  in r15 = TOOLCALL*, rsi = details node
PRIV wf_reply
    ENTER 16
    mov r12, rsi
    mov rdi, [r15 + TOOLCALL.arena]
    mov rsi, [wf_out + BUF.ptr]
    mov rdx, [wf_out + BUF.len]
    call tool_text_result
    mov r13, rax
    mov rsi, r12
    mov rdi, [r15 + TOOLCALL.arena]
    call json_clone
    mov r14, rax
    mov rdi, [r15 + TOOLCALL.arena]
    JSETN rdi, r13, "details", r14
    mov rdi, [r15 + TOOLCALL.ctx]
    mov rsi, r13
    xor edx, edx
    call [r15 + TOOLCALL.done]
    xor eax, eax
    LEAVE

; wf_tool: in rdi = TOOLCALL*       out rax = 0 when done was called, or -E_MSG
FUNC wf_tool
    ENTER 64
    mov r15, rdi
    call wf_dirs
    test rax, rax
    js .out
    mov qword [wf_out + BUF.len], 0
    mov r12, [r15 + TOOLCALL.args]
    JSTR r12, "action"
    mov r13, rax
    mov r14, rdx
    test rax, rax
    jz .no_action
    STREQ r13, r14, "list"
    jnz .list
    STREQ r13, r14, "status"
    jnz .status
    STREQ r13, r14, "save"
    jnz .save
    STREQ r13, r14, "run"
    jnz .run
.no_action:
    ERRF "workflow needs `action`: run, save, list or status."
    jmp .out
.run:
    ERRF "Running workflows is not implemented in the assembly build yet: it cannot run subagents."
    jmp .out
.list:
    call cfg_trusted
    mov edi, eax
    call wf_tool_list
    mov r14, rax
    call wf_obj
    mov rbx, rax
    lea rdi, [wf_arena]
    JSETI rdi, rbx, "count", r14
    mov rsi, rbx
    call wf_reply
    jmp .out
.status:
    mov rdi, r12
    ZSTR rsi, "runId"
    call wf_text
    test rdx, rdx
    jz .all
    mov rdi, rax
    mov rsi, rdx
    call wf_load_run
    test rax, rax
    js .out
    mov rbx, rax
    mov rdi, rax
    call wf_report
    mov rdi, rbx
    xor esi, esi
    call wf_outputs
    mov rsi, rbx
    call wf_reply
    jmp .out
.all:
    mov rdi, r12
    LSTR rsi, rdx, "limit"
    mov ecx, 10
    call ag_arg_u64
    mov ecx, 1
    test rax, rax
    cmovz rax, rcx
    mov ecx, 50
    cmp rax, rcx
    cmova rax, rcx
    mov r14, rax
    mov rdi, rax
    LSTR rsi, rdx, `\n\n`
    call wf_reports
    mov rdi, r14
    call wf_list_runs
    mov r14, rdx
    call wf_obj
    mov rbx, rax
    lea rdi, [wf_arena]
    JSETI rdi, rbx, "count", r14
    mov rsi, rbx
    call wf_reply
    jmp .out
.save:
    mov rdi, r12
    ZSTR rsi, "name"
    call wf_text
    test rdx, rdx
    jz .needs
    JGET r12, "steps"
    mov rdi, rax
    call json_len
    test rax, rax
    jz .needs
    mov rdi, r12
    call wf_spec
    test rax, rax
    js .out
    mov rbx, rax
    JSTR r12, "scope"
    test rax, rax
    jnz .scope
    LSTR rax, rdx, "global"
.scope:
    mov r13, rax
    mov r14, rdx
    mov rdi, rbx
    mov rsi, rax
    call wf_save
    test rax, rax
    js .out
    mov [L(0)], rax
    mov [L(8)], rdx
    JSTR rbx, "name"
    mov [L(16)], rax
    mov [L(24)], rdx
    lea r12, [wf_out]
    BFMT r12, `Saved workflow \`%s\` (%s) to %s\n`, qword [L(16)], qword [L(24)], r13, r14, qword [L(0)], qword [L(8)]
    mov rdi, rbx
    call wf_summary
    call wf_obj
    mov rbx, rax
    lea rdi, [wf_arena]
    JSETS rdi, rbx, "name", [L(16)], [L(24)]
    lea rdi, [wf_arena]
    JSETS rdi, rbx, "path", [L(0)], [L(8)]
    lea rdi, [wf_arena]
    JSETS rdi, rbx, "scope", r13, r14
    mov rsi, rbx
    call wf_reply
    jmp .out
.needs:
    ERRF "workflow `save` needs `name` and `steps`."
.out:
    LEAVE
