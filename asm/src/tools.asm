; Module "tools": read, write, edit, bash, grep, find, ls and (refused outside Windows)
; powershell. Specification: tools.rs, tool_arguments.rs, read_tool.rs, edit.rs, shell.rs,
; search.rs and file_mutation.rs in ../src. Contracts: src/hooks.inc.
;
; This file has the entry points, the argument schemas, paths, file system errors, the
; credential floor and the list of running calls. tools_file.asm: read, write, edit.
; tools_edit.asm: matching and diffs. tools_search.asm: ls, grep, find. tools_bash.asm:
; bash. tools_unicode.asm: normalization and collation.
%include "src/tools.inc"

EMBED tool_builtins, "../assets/builtin-tools.json"

section .bss
alignb 16
builtins:   resq 1                  ; the parsed definitions
ops:        resq 1                  ; running calls
next_id:    resq 1
tool_settings_override: resq 1      ; settings node used instead of cfg_settings (tests)
v_arena:    resq 1                  ; validation: arena and collected messages
v_errs:     resb BUF_size

section .rodata
align 8
errno_names:
%macro ERRNAME 3
    [section .rodata.str]
%%c: db %2, 0
%%d: db %3, 0
    __SECT__
    dq %1, %%c, %%d
%endmacro
    ERRNAME ENOENT, "ENOENT", "no such file or directory"
    ERRNAME EACCES, "EACCES", "permission denied"
    ERRNAME EPERM, "EACCES", "permission denied"
    ERRNAME EEXIST, "EEXIST", "file already exists"
    ERRNAME ENOTDIR, "ENOTDIR", "not a directory"
    ERRNAME EISDIR, "EISDIR", "illegal operation on a directory"
    ERRNAME ENOTEMPTY, "ENOTEMPTY", "directory not empty"
    ERRNAME EROFS, "EROFS", "read-only file system"
    ERRNAME ENOSPC, "ENOSPC", "no space left on device"
    ERRNAME EINVAL, "EINVAL", "invalid argument"
    ERRNAME ELOOP, "ELOOP", "too many symbolic links encountered"
    ERRNAME ENAMETOOLONG, "ENAMETOOLONG", "name too long"
    ERRNAME ETXTBSY, "ETXTBSY", "text file is busy"
    dq 0, 0, 0

; names of the files and folders that hold credentials (permissions.rs)
%macro ONENAME 1
    [section .rodata.str]
%%s: db %1
%%e:
    __SECT__
    dq %%s, %%e - %%s
%endmacro
%macro NAMES 1-*
    %rep %0
        ONENAME %1
        %rotate 1
    %endrep
    dq 0, 0
%endmacro
align 8
cred_files: NAMES "auth.json", "secrets.json", "credentials.json", "byo-credentials.json", "pending-login.json", "oauth.json", "oauth.json.migrated", "wallet.key", "wallet.db", "wallet.db-wal", "wallet.db-shm", "wallet.db-journal", "reader.key", "wallet.reader.key", "proxy.token", "timp-proxy.token", "timp-proxy.json"
cred_dirs:  NAMES ".typo/agent", ".pi/agent", ".free-pi/agent", ".typo/timp", ".timp"
db_suffixes: NAMES "", "-wal", "-shm", "-journal"
tool_names: NAMES "read", "bash", "powershell", "edit", "write", "grep", "find", "ls"

section .text

; ---------------------------------------------------------------------------
; Definitions and validation
; ---------------------------------------------------------------------------

; definition: in rdi, rsi = tool name       out rax = its entry in the definitions, or 0
PRIV definition
    push rbx
    push r12
    sub rsp, 8
    mov rbx, rdi
    mov r12, rsi
    cmp qword [builtins], 0
    jne .have
    lea rdi, [arena_perm]
    lea rsi, [tool_builtins]
    mov edx, tool_builtins_len
    call json_parse
    test rax, rax
    js .none
    mov [builtins], rax
.have:
    mov rdi, [builtins]
    mov rsi, rbx
    mov rdx, r12
    call json_get
    jmp .out
.none:
    xor eax, eax
.out:
    add rsp, 8
    pop r12
    pop rbx
    ret

; tool_known: in rdi, rsi = name. out eax = 1 for a built-in tool
FUNC tool_known
    sub rsp, 8
    call definition
    add rsp, 8
    test rax, rax
    setnz al
    movzx eax, al
    ret

; tool_definitions: in rdi = ARENA*, rsi = array of STR names, rdx = count.
; out rax = array node of {name, description, parameters}; names that are not built-in
; tools are left out. `constrainedSampling` comes along where the definition has it.
FUNC tool_definitions
    ENTER 32
    mov r12, rdi
    mov r13, rsi
    mov r14, rdx
    call json_new_arr
    mov r15, rax
.next:
    test r14, r14
    jz .done
    mov rdi, [r13 + STR.ptr]
    mov rsi, [r13 + STR.len]
    call definition
    test rax, rax
    jz .skip
    mov rbx, rax
    mov rdi, r12
    call json_new_obj
    mov [L(0)], rax
    mov rdi, r12
    mov rsi, [r13 + STR.ptr]
    mov rdx, [r13 + STR.len]
    call json_new_str_copy
    JSETN r12, [L(0)], "name", rax
    JGET rbx, "function"
    mov [L(8)], rax
    JGET [L(8)], "description"
    mov rsi, rax
    mov rdi, r12
    call json_clone
    JSETN r12, [L(0)], "description", rax
    JGET [L(8)], "parameters"
    mov rsi, rax
    mov rdi, r12
    call json_clone
    JSETN r12, [L(0)], "parameters", rax
    JGET rbx, "constrainedSampling"
    test rax, rax
    jz .push
    mov rsi, rax
    mov rdi, r12
    call json_clone
    JSETN r12, [L(0)], "constrainedSampling", rax
.push:
    mov rdi, r15
    mov rsi, [L(0)]
    call json_push
.skip:
    add r13, STR_size
    dec r14
    jmp .next
.done:
    mov rax, r15
    LEAVE

; bool_value: what a schema takes for a boolean.  in rdi = node   out eax = 0 / 1 / -1
PRIV bool_value
    push rbx
    mov rbx, rdi
    cmp byte [rbx + JN.type], JT_BOOL
    jne .text
    movzx eax, byte [rbx + JN.flag]
    pop rbx
    ret
.text:
    cmp byte [rbx + JN.type], JT_NUM
    je .number
    cmp byte [rbx + JN.type], JT_STR
    jne .no
    mov rdi, [rbx + JN.ptr]
    mov rsi, [rbx + JN.len]
    LSTR rdx, rcx, "1"
    call str_eq
    test eax, eax
    jnz .true
    mov rdi, [rbx + JN.ptr]
    mov rsi, [rbx + JN.len]
    LSTR rdx, rcx, "0"
    call str_eq
    test eax, eax
    jnz .false
    mov rdi, [rbx + JN.ptr]
    mov rsi, [rbx + JN.len]
    LSTR rdx, rcx, "true"
    call str_eq_ci
    test eax, eax
    jnz .true
    mov rdi, [rbx + JN.ptr]
    mov rsi, [rbx + JN.len]
    LSTR rdx, rcx, "false"
    call str_eq_ci
    test eax, eax
    jnz .false
    jmp .no
.number:
    mov rdi, rbx
    call json_f64
    xorpd xmm1, xmm1
    ucomisd xmm0, xmm1
    je .false
    mov eax, 1
    cvtsi2sd xmm1, eax
    ucomisd xmm0, xmm1
    je .true
.no:
    mov eax, -1
    pop rbx
    ret
.true:
    mov eax, 1
    pop rbx
    ret
.false:
    xor eax, eax
    pop rbx
    ret

; number_value: what a schema takes for a number from a boolean or a string.
; in  rdi = node        out eax = 1 and xmm0 = value, or eax = 0
PRIV number_value
    ENTER 16
    mov rbx, rdi
    call bool_value
    test eax, eax
    js .text
    cvtsi2sd xmm0, eax
    mov eax, 1
    LEAVE
.text:
    mov rdi, rbx
    call json_str
    test rax, rax
    jz .no
    ; trim White_Space
    mov r12, rax
    lea r13, [rax + rdx]
.front:
    cmp r12, r13
    jae .empty
    mov rdi, r12
    mov rsi, r13
    call utf8_decode
    mov r14, rdx
    mov edi, eax
    call tool_is_white
    test eax, eax
    jz .back
    add r12, r14
    jmp .front
.back:
    lea rbx, [r13 - 1]
.lead:
    mov al, [rbx]
    and al, 0xC0
    cmp al, 0x80
    jne .at
    dec rbx
    jmp .lead
.at:
    mov rdi, rbx
    mov rsi, r13
    call utf8_decode
    mov edi, eax
    call tool_is_white
    test eax, eax
    jz .trimmed
    mov r13, rbx
    jmp .back
.empty:
    xorpd xmm0, xmm0
    mov eax, 1
    LEAVE
.trimmed:
    mov rax, r13
    sub rax, r12
    cmp rax, 2
    jb .decimal
    cmp byte [r12], '0'
    jne .decimal
    movzx eax, byte [r12 + 1]
    or al, 32
    mov r14d, 16
    cmp al, 'x'
    je .radix
    mov r14d, 8
    cmp al, 'o'
    je .radix
    mov r14d, 2
    cmp al, 'b'
    je .radix
.decimal:
    mov rdi, r12
    mov rsi, r13
    sub rsi, r12
    call str_to_f64
    test eax, eax
    jz .no
    movq rax, xmm0
    shr rax, 52
    and eax, 0x7ff
    cmp eax, 0x7ff                  ; inf and nan are refused
    je .no
    mov eax, 1
    LEAVE
.radix:
    add r12, 2
    cmp r12, r13
    jae .no
    xorpd xmm0, xmm0
    cvtsi2sd xmm1, r14d
.digit:
    cmp r12, r13
    jae .radix_done
    movzx edi, byte [r12]
    call hex_value
    cmp eax, 0
    jl .no
    cmp eax, r14d
    jge .no
    cvtsi2sd xmm1, r14d
    mulsd xmm0, xmm1
    cvtsi2sd xmm2, eax
    addsd xmm0, xmm2
    inc r12
    jmp .digit
.radix_done:
    movq rax, xmm0
    shr rax, 52
    and eax, 0x7ff
    cmp eax, 0x7ff
    je .no
    mov eax, 1
    LEAVE
.no:
    xor eax, eax
    LEAVE

; join_path_text: "base.key", or the key alone for an empty base.
; in  rdi, rsi = base, rdx, rcx = key       out rax, rdx = text in the validation arena
PRIV join_path_text
    ENTER 32
    mov r12, rdi
    mov r13, rsi
    mov r14, rdx
    mov r15, rcx
    xor eax, eax
    mov [L(0)], rax
    mov [L(8)], rax
    mov [L(16)], rax
    test r13, r13
    jz .key
    lea rdi, [L(0)]
    mov rsi, r12
    mov rdx, r13
    call buf_append
    lea rdi, [L(0)]
    mov esi, '.'
    call buf_byte
.key:
    lea rdi, [L(0)]
    mov rsi, r14
    mov rdx, r15
    call buf_append
    mov rdi, [v_arena]
    lea rsi, [L(0)]
    call buf_dup
    mov rbx, rax
    mov r12, rdx
    lea rdi, [L(0)]
    call buf_free
    mov rax, rbx
    mov rdx, r12
    LEAVE

; required_has: in rdi = the schema's required array or 0, rsi, rdx = key   out eax
PRIV required_has
    push rbx
    push r12
    push r13
    mov r12, rsi
    mov r13, rdx
    call json_first
    mov rbx, rax
.next:
    test rbx, rbx
    jz .no
    mov rdi, rbx
    mov rsi, r12
    mov rdx, r13
    call json_is
    test eax, eax
    jnz .out
    mov rbx, [rbx + JN.next]
    jmp .next
.no:
    xor eax, eax
.out:
    pop r13
    pop r12
    pop rbx
    ret

; convert: coerce a value to a schema as tool_arguments.rs does; problems are added to
; v_errs.  in rdi = value, rsi = schema, rdx, rcx = path of the value
; out rax = a new node (the value given is not changed)
PRIV convert
    ENTER 96
    mov rbx, rdi                    ; value
    mov r12, rsi                    ; schema
    mov r13, rdx
    mov r14, rcx                    ; path
    JSTR r12, "type"
    mov [L(0)], rax
    mov [L(8)], rdx
    test rax, rax
    jz .keep
    STREQ [L(0)], [L(8)], "object"
    jz .not_object
    cmp byte [rbx + JN.type], JT_OBJ
    jne .error
    ; missing required properties
    xor eax, eax
    mov [L(16)], rax                ; BUF of their names
    mov [L(24)], rax
    mov [L(32)], rax
    mov [L(40)], rax                ; first one
    mov [L(48)], rax
    JGET r12, "required"
    mov rdi, rax
    call json_first
    mov r15, rax
.required:
    test r15, r15
    jz .required_done
    mov rdi, rbx
    mov rsi, [r15 + JN.ptr]
    mov rdx, [r15 + JN.len]
    call json_get
    test rax, rax
    jnz .required_next
    cmp qword [L(40)], 0
    jne .comma
    mov rax, [r15 + JN.ptr]
    mov [L(40)], rax
    mov rax, [r15 + JN.len]
    mov [L(48)], rax
    jmp .name
.comma:
    lea rdi, [L(16)]
    LSTR rsi, rdx, ", "
    call buf_append
.name:
    lea rdi, [L(16)]
    mov rsi, [r15 + JN.ptr]
    mov rdx, [r15 + JN.len]
    call buf_append
.required_next:
    mov r15, [r15 + JN.next]
    jmp .required
.required_done:
    cmp qword [L(40)], 0
    je .properties
    mov rdi, r13
    mov rsi, r14
    mov rdx, [L(40)]
    mov rcx, [L(48)]
    call join_path_text
    mov rcx, rax
    mov r8, rdx
    mov r9, [L(16)]
    mov r10, [L(24)]
    BFMT v_errs, "  - %s: must have required properties %s", rcx, r8, r9, r10
    lea rdi, [v_errs]
    mov esi, 10
    call buf_byte
    lea rdi, [L(16)]
    call buf_free
.properties:
    mov rdi, [v_arena]
    mov rsi, rbx
    call json_clone
    mov [L(56)], rax                ; the result
    JGET r12, "properties"
    mov rdi, rax
    call json_first
    mov r15, rax
.property:
    test r15, r15
    jz .object_done
    mov rdi, rbx
    mov rsi, [r15 + JN.key]
    mov rdx, [r15 + JN.klen]
    call json_get
    test rax, rax
    jz .property_next
    mov [L(64)], rax
    cmp byte [rax + JN.type], JT_NULL
    jne .child
    JGET r12, "required"
    mov rdi, rax
    mov rsi, [r15 + JN.key]
    mov rdx, [r15 + JN.klen]
    call required_has
    test eax, eax
    jnz .child
    mov rdi, [L(56)]
    mov rsi, [r15 + JN.key]
    mov rdx, [r15 + JN.klen]
    call json_remove
    jmp .property_next
.child:
    mov rdi, r13
    mov rsi, r14
    mov rdx, [r15 + JN.key]
    mov rcx, [r15 + JN.klen]
    call join_path_text
    mov rcx, rdx
    mov rdx, rax
    mov rdi, [L(64)]
    mov rsi, r15
    call convert
    mov r8, rax
    mov rdi, [v_arena]
    mov rsi, [L(56)]
    mov rdx, [r15 + JN.key]
    mov rcx, [r15 + JN.klen]
    call json_set
.property_next:
    mov r15, [r15 + JN.next]
    jmp .property
.object_done:
    mov rax, [L(56)]
    LEAVE
.not_object:
    STREQ [L(0)], [L(8)], "array"
    jz .not_array
    mov rdi, [v_arena]
    call json_new_arr
    mov [L(56)], rax
    JGET r12, "items"
    mov [L(64)], rax
    mov qword [L(72)], 0            ; index
    cmp byte [rbx + JN.type], JT_ARR
    je .items
    mov r15, rbx                    ; a single value becomes a list of one
    jmp .item_one
.items:
    mov rdi, rbx
    call json_first
    mov r15, rax
.item:
    test r15, r15
    jz .object_done
.item_one:
    lea rdi, [L(16)]
    mov rsi, [L(72)]
    call u64_text
    mov rcx, rdx
    mov rdx, rax
    mov rdi, r13
    mov rsi, r14
    call join_path_text
    mov rcx, rdx
    mov rdx, rax
    mov rdi, r15
    mov rsi, [L(64)]
    call convert
    mov rsi, rax
    mov rdi, [L(56)]
    call json_push
    inc qword [L(72)]
    cmp r15, rbx
    je .object_done
    mov r15, [r15 + JN.next]
    jmp .item
.not_array:
    STREQ [L(0)], [L(8)], "string"
    jz .not_string
    cmp byte [rbx + JN.type], JT_ARR
    je .error
    cmp byte [rbx + JN.type], JT_OBJ
    je .error
    cmp byte [rbx + JN.type], JT_STR
    je .keep
    xor eax, eax
    mov [L(16)], rax
    mov [L(24)], rax
    mov [L(32)], rax
    cmp byte [rbx + JN.type], JT_NUM
    je .dump_number
    LSTR rsi, rdx, "null"
    cmp byte [rbx + JN.type], JT_NULL
    je .dump_text
    LSTR rsi, rdx, "true"
    cmp byte [rbx + JN.flag], 0
    jne .dump_text
    LSTR rsi, rdx, "false"
.dump_text:
    lea rdi, [L(16)]
    call buf_append
    jmp .dumped
.dump_number:
    mov rdi, [rbx + JN.ptr]
    mov rsi, [rbx + JN.len]
    call num_parts
    mov rsi, rax
    lea rdi, [L(16)]
    call buf_num
.dumped:
    mov rdi, [v_arena]
    lea rsi, [L(16)]
    call buf_dup
    mov r15, rax
    mov r13, rdx
    lea rdi, [L(16)]
    call buf_free
    mov rdi, [v_arena]
    mov rsi, r15
    mov rdx, r13
    call json_new_str
    LEAVE
.not_string:
    STREQ [L(0)], [L(8)], "boolean"
    jz .not_boolean
    mov rdi, rbx
    call bool_value
    test eax, eax
    js .error
    mov esi, eax
    mov rdi, [v_arena]
    call json_new_bool
    LEAVE
.not_boolean:
    STREQ [L(0)], [L(8)], "number"
    jnz .number
    STREQ [L(0)], [L(8)], "integer"
    jz .not_number
    cmp byte [rbx + JN.type], JT_NUM
    jne .coerce_integer
    mov rdi, rbx
    call json_f64
    jmp .whole
.coerce_integer:
    mov rdi, rbx
    call number_value
    test eax, eax
    jz .error
.whole:
    roundsd xmm1, xmm0, 3
    ucomisd xmm1, xmm0
    jne .error
    cmp byte [rbx + JN.type], JT_NUM
    je .keep
    jmp .new_number
.number:
    cmp byte [rbx + JN.type], JT_NUM
    je .keep
    mov rdi, rbx
    call number_value
    test eax, eax
    jz .error
.new_number:
    mov rdi, [v_arena]
    call json_new_f64
    LEAVE
.not_number:
    STREQ [L(0)], [L(8)], "null"
    jz .error
    cmp byte [rbx + JN.type], JT_NULL
    je .keep
.error:
    mov rcx, r13
    mov r8, r14
    test r14, r14
    jnz .named
    LSTR rcx, r8, "root"
.named:
    mov r9, [L(0)]
    mov r10, [L(8)]
    BFMT v_errs, "  - %s: must be %s", rcx, r8, r9, r10
    lea rdi, [v_errs]
    mov esi, 10
    call buf_byte
.keep:
    mov rdi, [v_arena]
    mov rsi, rbx
    call json_clone
    LEAVE

; single_edit: has oldText and newText strings?  in rdi = node    out eax = 1 / 0
PRIV single_edit
    push rbx
    mov rbx, rdi
    JSTR rbx, "oldText"
    test rax, rax
    jz .no
    JSTR rbx, "newText"
    test rax, rax
    jz .no
    mov eax, 1
    pop rbx
    ret
.no:
    xor eax, eax
    pop rbx
    ret

; wrap: in rdi = ARENA*, rsi = node     out rax = array of a copy of it
PRIV wrap
    push rbx
    push r12
    push r13
    mov rbx, rdi
    mov r12, rsi
    call json_new_arr
    mov r13, rax
    mov rdi, rbx
    mov rsi, r12
    call json_clone
    mov rsi, rax
    mov rdi, r13
    call json_push
    mov rax, r13
    pop r13
    pop r12
    pop rbx
    ret

; prepare_edit: the shapes of `edit` arguments that Pi accepts, in place.
; in  rdi = ARENA*, rsi = arguments object
PRIV prepare_edit
    ENTER 16
    mov r12, rdi
    mov rbx, rsi
    cmp byte [rbx + JN.type], JT_OBJ
    jne .out
    JGET rbx, "edits"
    mov r13, rax
    test rax, rax
    jz .top
    cmp byte [r13 + JN.type], JT_STR
    jne .object
    mov rdi, r12
    mov rsi, [r13 + JN.ptr]
    mov rdx, [r13 + JN.len]
    call json_parse_copy
    test rax, rax
    js .object
    mov r14, rax
    cmp byte [r14 + JN.type], JT_ARR
    je .set
    mov rdi, r14
    call single_edit
    test eax, eax
    jz .top
    mov rdi, r12
    mov rsi, r14
    call wrap
    mov r14, rax
.set:
    JSETN r12, rbx, "edits", r14
    jmp .top
.object:
    mov rdi, r13
    call single_edit
    test eax, eax
    jz .top
    mov rdi, r12
    mov rsi, r13
    call wrap
    mov r14, rax
    jmp .set
.top:
    mov rdi, rbx
    call single_edit
    test eax, eax
    jz .out
    mov rdi, r12
    call json_new_obj
    mov r14, rax
    mov rdi, rbx
    LSTR rsi, rdx, "oldText"
    call json_remove
    JSETN r12, r14, "oldText", rax
    mov rdi, rbx
    LSTR rsi, rdx, "newText"
    call json_remove
    JSETN r12, r14, "newText", rax
    JGET rbx, "edits"
    test rax, rax
    jz .new_list
    cmp byte [rax + JN.type], JT_ARR
    je .append
.new_list:
    mov rdi, r12
    call json_new_arr
    mov r15, rax
    JSETN r12, rbx, "edits", r15
    mov rax, r15
.append:
    mov rdi, rax
    mov rsi, r14
    call json_push
.out:
    LEAVE

; validate: check and coerce the arguments of a built-in tool.
; in  rdi = ARENA*, rsi, rdx = tool name, rcx = arguments node
; out rax = node or -E_MSG
PRIV validate
    ENTER 32
    mov [v_arena], rdi
    mov r12, rsi
    mov r13, rdx
    mov r14, rcx
    mov qword [v_errs + BUF.len], 0
    mov rdi, r12
    mov rsi, r13
    call definition
    test rax, rax
    jnz .known
    ERRF "Tool %s not found", r12, r13
    LEAVE
.known:
    JGET rax, "function"
    JGET rax, "parameters"
    mov r15, rax
    mov rdi, [v_arena]
    mov rsi, r14
    call json_clone
    mov r14, rax
    STREQ r12, r13, "edit"
    jz .coerce
    mov rdi, [v_arena]
    mov rsi, r14
    call prepare_edit
.coerce:
    lea rdi, [L(0)]                 ; an empty path
    mov rsi, r15
    mov rdx, rdi
    xor ecx, ecx
    mov rdi, r14
    call convert
    mov rbx, rax
    cmp qword [v_errs + BUF.len], 0
    jne .failed
    mov rax, rbx
    LEAVE
.failed:
    xor eax, eax
    mov [L(0)], rax
    mov [L(8)], rax
    mov [L(16)], rax
    lea rdi, [L(0)]
    mov rsi, r14
    mov edx, 2
    call json_write_pretty
    mov rax, [v_errs + BUF.ptr]
    mov rdx, [v_errs + BUF.len]
    dec rdx                         ; the last newline
    mov r8, [L(0)]
    mov r9, [L(8)]
    ERRF `Validation failed for tool "%s":\n%s\n\nReceived arguments:\n%s`, r12, r13, rax, rdx, r8, r9
    mov rbx, rax
    lea rdi, [L(0)]
    call buf_free
    mov rax, rbx
    LEAVE

; ---------------------------------------------------------------------------
; Results and errors
; ---------------------------------------------------------------------------

; tool_text_result: {content: [{type: "text", text}]}, the text copied.
; in  rdi = ARENA*, rsi, rdx = text     out rax = node
FUNC tool_text_result
    ENTER 16
    mov r12, rdi
    call arena_dup
    mov r13, rax
    mov r14, rdx
    mov rdi, r12
    call json_new_obj
    mov rbx, rax
    mov rdi, r12
    call json_new_arr
    mov r15, rax
    JSETN r12, rbx, "content", r15
    mov rdi, r12
    call json_new_obj
    mov [L(0)], rax
    mov rdi, r15
    mov rsi, rax
    call json_push
    LSTR r8, r9, "text"
    JSETS r12, [L(0)], "type", r8, r9
    JSETS r12, [L(0)], "text", r13, r14
    mov rax, rbx
    LEAVE

; tool_fs_error: a file system failure in Node's words, as the reference reports them.
; in  edi = errno (either sign), rsi = operation (NUL-terminated), rdx, rcx = path
;     (rdx = 0: none)
; out rax = -E_MSG, or -errno for an error without such words
FUNC tool_fs_error
    ENTER
    mov ebx, edi
    test ebx, ebx
    jns .positive
    neg ebx
.positive:
    mov r12, rsi
    mov r13, rdx
    mov r14, rcx
    lea r15, [errno_names]
.next:
    cmp qword [r15], 0
    je .unknown
    cmp [r15], rbx
    je .found
    add r15, 24
    jmp .next
.unknown:
    movsxd rax, ebx
    neg rax
    LEAVE
.found:
    mov rbx, [r15 + 8]
    mov r15, [r15 + 16]
    test r13, r13
    jz .bare
    ERRF "%z: %z, %z '%s'", rbx, r15, r12, r13, r14
    LEAVE
.bare:
    ERRF "%z: %z, %z", rbx, r15, r12
    LEAVE

; tool_complete: give the result of a call to its caller. A negative code becomes an
; error result with its words.
; in  rdi = TOOLCALL*, rsi = result node or negative code, edx = 1 for an error result
FUNC tool_complete
    ENTER
    mov rbx, rdi
    mov r12, rsi
    mov r13d, edx
    test rsi, rsi
    jns .deliver
    mov rdi, rsi
    call err_text
    mov rsi, rax
    mov rdi, [rbx + TOOLCALL.arena]
    call tool_text_result
    mov r12, rax
    mov r13d, 1
.deliver:
    mov rdi, [rbx + TOOLCALL.ctx]
    mov rsi, r12
    mov edx, r13d
    call [rbx + TOOLCALL.done]
    LEAVE

; ---------------------------------------------------------------------------
; Running calls
; ---------------------------------------------------------------------------

; tool_first_op: the running calls, oldest first.  out rax = first, or 0
FUNC tool_first_op
    mov rax, [ops]
    ret

; tool_op_new: the state of a call that goes on after tool_start.
; in  rdi = TOOLCALL*, esi = OP_*, rdx = size (>= OPH_size)
; out rax = zeroed state in the call's arena, linked and numbered
FUNC tool_op_new
    ENTER
    mov rbx, rdi
    mov r12d, esi
    mov rsi, rdx
    mov rdi, [rbx + TOOLCALL.arena]
    call arena_zalloc
    mov [rax + OPH.call], rbx
    mov [rax + OPH.kind], r12
    inc qword [next_id]
    mov rcx, [next_id]
    mov [rax + OPH.id], rcx
    ; appended, so that calls are looked at in the order they started
    lea rdx, [ops]
.end:
    cmp qword [rdx], 0
    je .link
    mov rdx, [rdx]
    lea rdx, [rdx + OPH.next]
    jmp .end
.link:
    mov [rdx], rax
    LEAVE

; tool_op_finish: end a running call and report its result.
; in  rdi = state, rsi = result node or negative code, edx = 1 for an error result
FUNC tool_op_finish
    sub rsp, 8
    lea rax, [ops]
.find:
    mov rcx, [rax]
    test rcx, rcx
    jz .done
    cmp rcx, rdi
    je .unlink
    lea rax, [rcx + OPH.next]
    jmp .find
.unlink:
    mov rcx, [rdi + OPH.next]
    mov [rax], rcx
.done:
    mov rdi, [rdi + OPH.call]
    call tool_complete
    add rsp, 8
    ret

; tool_cancel: in rdi = handle; .done still follows
FUNC tool_cancel
    sub rsp, 8
    mov rax, [ops]
.next:
    test rax, rax
    jz .out
    cmp [rax + OPH.id], rdi
    je .found
    mov rax, [rax + OPH.next]
    jmp .next
.found:
    mov qword [rax + OPH.cancel], 1
    mov rdi, rax
    cmp qword [rax + OPH.kind], OP_MUTATE
    je .mutate
    cmp qword [rax + OPH.kind], OP_SEARCH
    je .search
    call tool_bash_cancel
    jmp .out
.search:
    call tool_search_cancel
    jmp .out
.mutate:
    call tool_mutate_cancel
.out:
    add rsp, 8
    ret

; ---------------------------------------------------------------------------
; Paths
; ---------------------------------------------------------------------------

; abs_path: what a name means in a folder, without following anything.
; in  rdi = TOOLCALL*, rsi, rdx = name      out rax, rdx = path, or -E
PRIV abs_path
    push rbx
    mov rbx, rdi
    mov rdi, [rbx + TOOLCALL.arena]
    call path_from_input
    test rax, rax
    js .out
    mov rcx, rax
    mov r8, rdx
    mov rdi, [rbx + TOOLCALL.arena]
    mov rsi, [rbx + TOOLCALL.cwd + STR.ptr]
    mov rdx, [rbx + TOOLCALL.cwd + STR.len]
    call path_resolve
.out:
    pop rbx
    ret

; present: is something there, a dangling link included?  in rdi, rsi = path  out eax
PRIV present
    sub rsp, STAT_size + 8
    mov rdx, rsp
    call file_lstat
    test rax, rax
    mov eax, 0
    sete al
    add rsp, STAT_size + 8
    ret

; tool_resolve: the file a path argument names (resolve_path in tools.rs): the name as
; given when it exists, else read as a mention (`@name`) or a paste with odd spaces.
; in  rdi = TOOLCALL*, rsi, rdx = name      out rax, rdx = absolute path, or -E
FUNC tool_resolve
    ENTER 64
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    call abs_path
    mov [L(0)], rax                 ; literal
    mov [L(8)], rdx
    test rax, rax
    js .plain
    mov rdi, rax
    mov rsi, rdx
    call present
    test eax, eax
    jz .plain
    mov rax, [L(0)]
    mov rdx, [L(8)]
    LEAVE
.plain:
    xor eax, eax
    mov [L(16)], rax                ; BUF
    mov [L(24)], rax
    mov [L(32)], rax
    mov r14, r12
    lea r15, [r12 + r13]
    test r13, r13
    jz .copied
    cmp byte [r14], '@'
    jne .char
    inc r14
.char:
    cmp r14, r15
    jae .copied
    mov rdi, r14
    mov rsi, r15
    call utf8_decode
    cmp eax, 0xA0
    je .space
    cmp eax, 0x202F
    je .space
    cmp eax, 0x205F
    je .space
    cmp eax, 0x3000
    je .space
    lea ecx, [rax - 0x2000]
    cmp ecx, 10
    jbe .space
    mov [L(40)], rdx
    lea rdi, [L(16)]
    mov rsi, r14
    call buf_append
    add r14, [L(40)]
    jmp .char
.space:
    add r14, rdx
    lea rdi, [L(16)]
    mov esi, ' '
    call buf_byte
    jmp .char
.copied:
    lea rdi, [L(16)]
    mov esi, 1
    call buf_reserve
    mov rdi, rbx
    mov rsi, [L(16)]
    mov rdx, [L(24)]
    call abs_path
    mov r14, rax                    ; resolved
    mov r15, rdx
    lea rdi, [L(16)]
    call buf_free
    test r14, r14
    js .resolved
    ; a new file in a folder with such a name stays in that folder
    test r13, r13
    jz .check
    cmp byte [r12], '@'
    je .resolved
.check:
    cmp qword [L(0)], 0
    jl .resolved
    mov rdi, [L(0)]
    mov rsi, [L(8)]
    call path_dir
    mov [L(40)], rax
    mov [L(48)], rdx
    mov rdi, r14
    mov rsi, r15
    call path_dir
    mov rdi, rax
    mov rsi, rdx
    mov rdx, [L(40)]
    mov rcx, [L(48)]
    call str_eq
    test eax, eax
    jnz .resolved
    mov rdi, [L(40)]
    mov rsi, [L(48)]
    call file_kind
    cmp eax, S_IFDIR
    jne .resolved
    mov rax, [L(0)]
    mov rdx, [L(8)]
    LEAVE
.resolved:
    mov rax, r14
    mov rdx, r15
.out:
    LEAVE

; tool_read_path: tool_resolve, then the other spellings `read` tries for a missing name:
; a screenshot's narrow space before am/pm, decomposed letters and curly apostrophes.
; in / out as tool_resolve
FUNC tool_read_path
    ENTER 80
    mov rbx, rdi
    call tool_resolve
    test rax, rax
    js .out
    mov r12, rax
    mov r13, rdx
    mov rdi, rax
    mov rsi, rdx
    call file_exists
    test eax, eax
    jnz .original
    mov rdi, r12
    mov rsi, r13
    call utf8_check
    cmp rax, r13
    jne .original
    xor eax, eax
    mov [L(0)], rax                 ; BUF: the variant
    mov [L(8)], rax
    mov [L(16)], rax
    mov [L(24)], rax                ; BUF: the decomposed name
    mov [L(32)], rax
    mov [L(40)], rax
    lea rdi, [L(24)]
    mov rsi, r12
    mov rdx, r13
    call tool_nfd
    mov qword [L(48)], 0            ; variant number
.variant:
    mov qword [L(8)], 0
    mov rax, [L(48)]
    test rax, rax
    jz .screenshot
    cmp rax, 1
    je .decomposed
    cmp rax, 2
    je .curly
    cmp rax, 3
    je .curly_decomposed
    jmp .none
.screenshot:
    xor r14d, r14d                  ; offset
.shot:
    cmp r14, r13
    jae .try
    cmp byte [r12 + r14], ' '
    jne .shot_byte
    lea rax, [r14 + 4]
    cmp rax, r13
    ja .shot_byte
    movzx eax, byte [r12 + r14 + 1]
    or al, 32
    cmp al, 'a'
    je .shot_m
    cmp al, 'p'
    jne .shot_byte
.shot_m:
    movzx eax, byte [r12 + r14 + 2]
    or al, 32
    cmp al, 'm'
    jne .shot_byte
    cmp byte [r12 + r14 + 3], '.'
    jne .shot_byte
    lea rdi, [L(0)]
    mov esi, 0x202F
    call buf_char
    jmp .shot_next
.shot_byte:
    lea rdi, [L(0)]
    movzx esi, byte [r12 + r14]
    call buf_byte
.shot_next:
    inc r14
    jmp .shot
.decomposed:
    lea rdi, [L(0)]
    mov rsi, [L(24)]
    mov rdx, [L(32)]
    call buf_append
    jmp .try
.curly:
    mov r14, r12
    lea r15, [r12 + r13]
    jmp .quotes
.curly_decomposed:
    mov r14, [L(24)]
    mov r15, r14
    add r15, [L(32)]
.quotes:
    cmp r14, r15
    jae .try
    cmp byte [r14], 0x27
    jne .quote_byte
    lea rdi, [L(0)]
    mov esi, 0x2019
    call buf_char
    inc r14
    jmp .quotes
.quote_byte:
    lea rdi, [L(0)]
    movzx esi, byte [r14]
    call buf_byte
    inc r14
    jmp .quotes
.try:
    mov rdi, [L(0)]
    mov rsi, [L(8)]
    mov rdx, r12
    mov rcx, r13
    call str_eq
    test eax, eax
    jnz .next_variant
    mov rdi, [L(0)]
    mov rsi, [L(8)]
    call file_exists
    test eax, eax
    jz .next_variant
    mov rdi, [rbx + TOOLCALL.arena]
    lea rsi, [L(0)]
    call buf_dup
    mov r12, rax
    mov r13, rdx
    jmp .none
.next_variant:
    inc qword [L(48)]
    jmp .variant
.none:
    lea rdi, [L(0)]
    call buf_free
    lea rdi, [L(24)]
    call buf_free
.original:
    mov rax, r12
    mov rdx, r13
.out:
    LEAVE

; tool_open_file: open a file without waiting for the other end of a pipe, and accept it
; only when reading it ends: a regular file, or /dev/null.
; in  rdi, rsi = path, edx = O_* flags
; out rax = fd and edx = 1; rax = 0 and edx = 0 for any other kind; rax = -errno
FUNC tool_open_file
    ENTER STAT_size
    or edx, O_NONBLOCK
    mov ecx, 0o666
    call sys_open
    test rax, rax
    js .out
    mov rbx, rax
    mov edi, eax
    lea rsi, [L(0)]
    SYSCALL SYS_fstat
    test rax, rax
    js .close
    mov eax, [L(0) + STAT.mode]
    and eax, S_IFMT
    cmp eax, S_IFREG
    je .fine
    cmp eax, S_IFCHR
    jne .refuse
    mov r12, [L(0) + STAT.rdev]
    LSTR rdi, rsi, "/dev/null"
    lea rdx, [L(0)]
    call file_stat
    test rax, rax
    js .refuse
    cmp [L(0) + STAT.rdev], r12
    jne .refuse
.fine:
    mov rax, rbx
    mov edx, 1
    LEAVE
.refuse:
    mov edi, ebx
    call sys_close
    xor eax, eax
    xor edx, edx
    LEAVE
.close:
    mov r12, rax
    mov edi, ebx
    call sys_close
    mov rax, r12
    xor edx, edx
.out:
    LEAVE

; tool_setting: in rdi, rsi = key       out rax = node or 0
FUNC tool_setting
    push rbx
    push r12
    push r13
    mov r12, rdi
    mov r13, rsi
    mov rax, [tool_settings_override]
    test rax, rax
    jnz .have
    call cfg_settings
    test rax, rax
    js .none
.have:
    mov rdi, rax
    mov rsi, r12
    mov rdx, r13
    call json_get
    jmp .out
.none:
    xor eax, eax
.out:
    pop r13
    pop r12
    pop rbx
    ret

; ---------------------------------------------------------------------------
; The credential floor (permissions.rs): files that hold keys are never read or written,
; whatever the permission mode.
; ---------------------------------------------------------------------------

; The store is built anew for each check, in arena_tmp: rows of STR.
section .bss
alignb 8
global tool_cred_roots, tool_cred_list
tool_cred_roots:
cred_roots:  resb BUF_size          ; STR rows: the folders that hold credentials
tool_cred_list:
cred_list:   resb BUF_size          ; STR rows: the files
section .text

; credential_name: in rdi, rsi = file name  out eax = 1 / 0
PRIV credential_name
    push rbx
    push r12
    push r13
    mov r12, rdi
    mov r13, rsi
    lea rbx, [cred_files]
.next:
    mov rdx, [rbx]
    test rdx, rdx
    jz .drive
    mov rcx, [rbx + 8]
    mov rdi, r12
    mov rsi, r13
    call str_eq_ci
    test eax, eax
    jnz .out
    add rbx, 16
    jmp .next
.drive:
    mov rdi, r12
    mov rsi, r13
    call drive_name
.out:
    pop r13
    pop r12
    pop rbx
    ret

; drive_name: "agent-drive-*.json"?  in rdi, rsi = file name  out eax
FUNC tool_drive_name
PRIV drive_name
    push rbx
    push r12
    push r13
    mov r12, rdi
    mov r13, rsi
    LSTR rdx, rcx, "agent-drive-"
    call str_starts
    test eax, eax
    jz .out
    mov rdi, r12
    mov rsi, r13
    LSTR rdx, rcx, ".json"
    call str_ends
.out:
    pop r13
    pop r12
    pop rbx
    ret

; canonical_or_same: in rdi, rsi = path    out rax, rdx = real path, else the path
PRIV canonical_or_same
    push rbx
    push r12
    push r13
    mov r12, rdi
    mov r13, rsi
    lea rdi, [arena_tmp]
    mov rsi, r12
    mov rdx, r13
    call path_canonical
    test rax, rax
    jns .out
    mov rax, r12
    mov rdx, r13
.out:
    pop r13
    pop r12
    pop rbx
    ret

; real_path: symbolic links followed as far as the path exists, a dangling link by hand.
; in  rdi, rsi = absolute path      out rax, rdx = path (arena_tmp)
FUNC tool_real_path
PRIV real_path
    ENTER 48
    mov r12, rdi                    ; current
    mov r13, rsi
    mov dword [L(0)], 40
.round:
    mov r14, r12                    ; the part that may exist
    mov r15, r13
.existing:
    lea rdi, [arena_tmp]
    mov rsi, r14
    mov rdx, r15
    call path_canonical
    test rax, rax
    js .link
    ; the rest of current after the part that exists
    mov rcx, r13
    sub rcx, r15
    jz .done
    mov rbx, rax
    mov [L(8)], rdx
    lea r8, [r12 + r15]
    cmp byte [r8], '/'
    jne .join
    inc r8
    dec rcx
.join:
    mov rsi, rbx
    mov rdx, [L(8)]
    xchg rcx, r8
    lea rdi, [arena_tmp]
    call path_join
.done:
    LEAVE
.link:
    lea rdi, [arena_tmp]
    mov rsi, r14
    mov rdx, r15
    call file_readlink
    test rax, rax
    js .shorter
    mov [L(8)], rax
    mov [L(16)], rdx
    mov rdi, r14
    mov rsi, r15
    call path_dir
    mov rsi, rax
    lea rdi, [arena_tmp]
    mov rcx, [L(8)]
    mov r8, [L(16)]
    call path_resolve
    mov rbx, rax
    mov [L(8)], rdx
    mov rcx, r13
    sub rcx, r15
    jz .next
    lea r8, [r12 + r15]
    cmp byte [r8], '/'
    jne .join_next
    inc r8
    dec rcx
.join_next:
    mov rsi, rbx
    mov rdx, [L(8)]
    xchg rcx, r8
    lea rdi, [arena_tmp]
    call path_join
    mov rbx, rax
    mov [L(8)], rdx
.next:
    mov r12, rbx
    mov r13, [L(8)]
    dec dword [L(0)]
    jnz .round
    mov rax, r12
    mov rdx, r13
    LEAVE
.shorter:
    mov rdi, r14
    mov rsi, r15
    call path_dir
    test rdx, rdx
    jz .stuck
    cmp rdx, r15
    jae .stuck
    mov r14, rax
    mov r15, rdx
    jmp .existing
.stuck:
    mov rax, r12
    mov rdx, r13
    LEAVE


; cred_store: fill cred_roots and cred_list. The caller releases arena_tmp.
; out eax = 0 when there is no agent folder
FUNC tool_cred_store
PRIV cred_store
    ENTER 128
    mov qword [cred_roots + BUF.len], 0
    mov qword [cred_list + BUF.len], 0
    call env_agent_dir
    test rax, rax
    js .none
    test rdx, rdx
    jz .none
    mov r12, rax                    ; agent folder
    mov r13, rdx
    mov rdi, rax
    mov rsi, rdx
    call canonical_or_same
    mov rsi, rax
    lea rdi, [cred_roots]
    call buf_str
    call env_home
    mov [L(0)], rax                 ; first root
    mov [L(8)], rdx
    mov qword [L(16)], 0            ; second root
    mov rdi, r12
    mov rsi, r13
    LSTR rdx, rcx, "/.typo/agent"
    call str_ends
    test eax, eax
    jnz .grand
    mov rdi, r12
    mov rsi, r13
    LSTR rdx, rcx, "/.pi/agent"
    call str_ends
    test eax, eax
    jz .roots
.grand:
    mov rdi, r12
    mov rsi, r13
    call path_dir
    mov rdi, rax
    mov rsi, rdx
    call path_dir
    mov [L(16)], rax
    mov [L(24)], rdx
.roots:
    xor r14d, r14d
.root:
    mov rsi, [L(r14 * 8 + 0)]
    test rsi, rsi
    jz .root_next
    mov rdx, [L(r14 * 8 + 8)]
    mov [L(32)], rsi
    mov [L(40)], rdx
    lea r15, [cred_dirs]
.dir:
    cmp qword [r15], 0
    je .root_next
    lea rdi, [arena_tmp]
    mov rsi, [L(32)]
    mov rdx, [L(40)]
    mov rcx, [r15]
    mov r8, [r15 + 8]
    call path_join
    mov rdi, rax
    mov rsi, rdx
    call canonical_or_same
    mov rsi, rax
    lea rdi, [cred_roots]
    call buf_str
    add r15, 16
    jmp .dir
.root_next:
    add r14, 2
    cmp r14, 4
    jb .root
    ; the wallet database may be kept elsewhere
    LSTR rdi, rsi, "TIMP_DB_PATH"
    call env_get
    test rax, rax
    jz .files
    test rdx, rdx
    jz .files
    mov rsi, rax
    lea rdi, [arena_tmp]
    call path_from_input
    test rax, rax
    js .files
    mov r12, rax
    mov r13, rdx
    lea r15, [db_suffixes]
.suffix:
    cmp qword [r15], 0
    je .files
    xor eax, eax
    mov [L(32)], rax
    mov [L(40)], rax
    mov [L(48)], rax
    lea rdi, [L(32)]
    mov rsi, r12
    mov rdx, r13
    call buf_append
    lea rdi, [L(32)]
    mov rsi, [r15]
    mov rdx, [r15 + 8]
    call buf_append
    lea rdi, [arena_tmp]
    lea rsi, [L(32)]
    call buf_dup
    mov rdi, rax
    mov rsi, rdx
    call real_path
    mov rsi, rax
    lea rdi, [cred_list]
    call buf_str
    lea rdi, [L(32)]
    call buf_free
    add r15, 16
    jmp .suffix
.files:
    xor r14d, r14d                  ; offset into cred_roots
.folder:
    cmp r14, [cred_roots + BUF.len]
    jae .done
    mov rax, [cred_roots + BUF.ptr]
    mov r12, [rax + r14 + STR.ptr]
    mov r13, [rax + r14 + STR.len]
    lea r15, [cred_files]
.file:
    cmp qword [r15], 0
    je .drives
    lea rdi, [arena_tmp]
    mov rsi, r12
    mov rdx, r13
    mov rcx, [r15]
    mov r8, [r15 + 8]
    call path_join
    mov rsi, rax
    lea rdi, [cred_list]
    mov [L(32)], rax
    mov [L(40)], rdx
    call buf_str
    mov rdi, [L(32)]
    mov rsi, [L(40)]
    call real_path
    mov rsi, rax
    lea rdi, [cred_list]
    call buf_str
    add r15, 16
    jmp .file
.drives:
    lea rdi, [arena_tmp]
    mov rsi, r12
    mov rdx, r13
    call dir_list
    test rax, rax
    js .folder_next
    mov rbx, rax
    mov [L(48)], rdx
.entry:
    cmp qword [L(48)], 0
    je .folder_next
    mov rdi, [rbx + DIRENT.ptr]
    mov rsi, [rbx + DIRENT.len]
    call drive_name
    test eax, eax
    jz .entry_next
    lea rdi, [arena_tmp]
    mov rsi, r12
    mov rdx, r13
    mov rcx, [rbx + DIRENT.ptr]
    mov r8, [rbx + DIRENT.len]
    call path_join
    mov rsi, rax
    lea rdi, [cred_list]
    call buf_str
.entry_next:
    add rbx, DIRENT_size
    dec qword [L(48)]
    jmp .entry
.folder_next:
    add r14, STR_size
    jmp .folder
.done:
    mov eax, 1
    LEAVE
.none:
    xor eax, eax
    LEAVE

; cred_has_id: is (rdi = dev, rsi = ino) one of the files?  out eax = 1 / 0
FUNC tool_cred_has_id
PRIV cred_has_id
    ENTER STAT_size
    mov r12, rdi
    mov r13, rsi
    xor r14d, r14d
.next:
    cmp r14, [cred_list + BUF.len]
    jae .no
    mov rax, [cred_list + BUF.ptr]
    mov rdi, [rax + r14 + STR.ptr]
    mov rsi, [rax + r14 + STR.len]
    lea rdx, [L(0)]
    call file_stat
    add r14, STR_size
    test rax, rax
    js .next
    cmp [L(0) + STAT.dev], r12
    jne .next
    cmp [L(0) + STAT.ino], r13
    jne .next
    mov eax, 1
    LEAVE
.no:
    xor eax, eax
    LEAVE

; tool_cred_fd: is this open file one of the credential files? Compares device and inode,
; so it holds when the path was swapped for a link after an earlier check.
; in  edi = fd      out eax = 1 / 0
FUNC tool_cred_fd
    ENTER STAT_size + 16
    mov ebx, edi
    lea rdi, [arena_tmp]
    call arena_mark
    mov r12, rax
    mov r13, rdx
    xor r14d, r14d
    call cred_store
    test eax, eax
    jz .out
    mov edi, ebx
    lea rsi, [L(0)]
    SYSCALL SYS_fstat
    test rax, rax
    js .out
    mov rdi, [L(0) + STAT.dev]
    mov rsi, [L(0) + STAT.ino]
    call cred_has_id
    mov r14d, eax
.out:
    lea rdi, [arena_tmp]
    mov rsi, r12
    mov rdx, r13
    call arena_release
    mov eax, r14d
    LEAVE

; ssh_key: ~/.ssh/id_* except the public halves.  in rdi, rsi = path  out eax
FUNC tool_ssh_key
PRIV ssh_key
    ENTER 32
    mov r12, rdi
    mov r13, rsi
    xor eax, eax
    mov [L(0)], rax
    mov [L(8)], rax
    mov [L(16)], rax
    lea rdi, [L(0)]
    mov rsi, r12
    mov rdx, r13
    call str_lower
    xor ebx, ebx
    mov rdi, [L(0)]
    mov rsi, [L(8)]
    LSTR rdx, rcx, "/.ssh/id_"
    call str_find
    test rax, rax
    js .out
    mov rdi, [L(0)]
    mov rsi, [L(8)]
    LSTR rdx, rcx, ".pub"
    call str_ends
    xor eax, 1
    mov ebx, eax
.out:
    lea rdi, [L(0)]
    call buf_free
    mov eax, ebx
    LEAVE

; tool_cred_path: is this absolute path a credential file, by name, place or identity?
; in  rdi, rsi = path       out eax = 1 / 0
FUNC tool_cred_path
    ENTER STAT_size + 48
    mov r12, rdi
    mov r13, rsi
    lea rdi, [arena_tmp]
    call arena_mark
    mov [L(0)], rax
    mov [L(8)], rdx
    xor ebx, ebx                    ; answer
    call cred_store
    test eax, eax
    jz .out
    mov rdi, r12
    mov rsi, r13
    call real_path
    mov r14, rax
    mov r15, rdx
    mov rdi, r12
    mov rsi, r13
    call ssh_key
    test eax, eax
    jnz .yes
    mov rdi, r14
    mov rsi, r15
    call ssh_key
    test eax, eax
    jnz .yes
    ; a credential name in one of the folders
    mov rdi, r14
    mov rsi, r15
    call path_base
    mov rdi, rax
    mov rsi, rdx
    call credential_name
    test eax, eax
    jz .listed
    mov rdi, r14
    mov rsi, r15
    call path_dir
    mov [L(16)], rax
    mov [L(24)], rdx
    mov qword [L(32)], 0
.dir:
    mov rax, [L(32)]
    cmp rax, [cred_roots + BUF.len]
    jae .listed
    add rax, [cred_roots + BUF.ptr]
    mov rdi, [rax + STR.ptr]
    mov rsi, [rax + STR.len]
    mov rdx, [L(16)]
    mov rcx, [L(24)]
    call str_eq
    test eax, eax
    jnz .yes
    add qword [L(32)], STR_size
    jmp .dir
.listed:
    mov qword [L(32)], 0
.file:
    mov rax, [L(32)]
    cmp rax, [cred_list + BUF.len]
    jae .identity
    add rax, [cred_list + BUF.ptr]
    mov rdi, [rax + STR.ptr]
    mov rsi, [rax + STR.len]
    mov rdx, r14
    mov rcx, r15
    call str_eq
    test eax, eax
    jnz .yes
    add qword [L(32)], STR_size
    jmp .file
.identity:
    mov rdi, r14
    mov rsi, r15
    lea rdx, [L(48)]
    call file_stat
    test rax, rax
    js .out
    mov rdi, [L(48) + STAT.dev]
    mov rsi, [L(48) + STAT.ino]
    call cred_has_id
    mov ebx, eax
    jmp .out
.yes:
    mov ebx, 1
.out:
    lea rdi, [arena_tmp]
    mov rsi, [L(0)]
    mov rdx, [L(8)]
    call arena_release
    mov eax, ebx
    LEAVE

; ---------------------------------------------------------------------------
; Entry points
; ---------------------------------------------------------------------------

; session_folder: the session's folder was renamed or deleted: a path in it is refused, so
; that `write` does not build an empty copy of the project. Paths elsewhere still work.
; in  rdi = TOOLCALL*, rsi = arguments      out rax = 0 or -E_MSG
PRIV session_folder
    ENTER 48
    mov rbx, rdi
    mov r12, rsi
    cmp qword [rbx + TOOLCALL.cwd + STR.len], 0
    je .fine
    mov rdi, [rbx + TOOLCALL.cwd + STR.ptr]
    mov rsi, [rbx + TOOLCALL.cwd + STR.len]
    call file_kind
    cmp eax, S_IFDIR
    je .fine
    JSTR r12, "path"
    test rax, rax
    jnz .named
    LSTR rax, rdx, "."
.named:
    mov rdi, rbx
    mov rsi, rax
    call tool_resolve
    test rax, rax
    js .out
    mov r13, rax
    mov r14, rdx
    mov rdi, rbx
    LSTR rsi, rdx, "."
    call tool_resolve
    test rax, rax
    js .out
    mov [L(0)], rax
    mov [L(8)], rdx
    mov rdi, r13
    mov rsi, r14
    mov rcx, rdx
    mov rdx, rax
    call str_starts
    test eax, eax
    jz .fine
    mov rcx, [L(8)]
    cmp r14, rcx
    je .refuse
    cmp byte [r13 + rcx], '/'
    je .refuse
    cmp rcx, 1                      ; the root
    jne .fine
.refuse:
    mov rax, [rbx + TOOLCALL.cwd + STR.ptr]
    mov rdx, [rbx + TOOLCALL.cwd + STR.len]
    ERRF `Working directory does not exist: %s\nCannot read or write files in it.`, rax, rdx
    LEAVE
.fine:
    xor eax, eax
.out:
    LEAVE

; tool_start: in rdi = TOOLCALL*. out rax = handle (> 0) while it runs, 0 when .done was
; already called
FUNC tool_start
    ENTER 32
    mov rbx, rdi
    mov rdi, [rbx + TOOLCALL.arena]
    mov rsi, [rbx + TOOLCALL.name + STR.ptr]
    mov rdx, [rbx + TOOLCALL.name + STR.len]
    mov rcx, [rbx + TOOLCALL.args]
    call validate
    test rax, rax
    js .failed
    mov r12, rax                    ; the coerced arguments
    xor r13d, r13d                  ; which tool
    lea r14, [tool_names]
.which:
    mov rdi, [rbx + TOOLCALL.name + STR.ptr]
    mov rsi, [rbx + TOOLCALL.name + STR.len]
    mov rdx, [r14]
    mov rcx, [r14 + 8]
    call str_eq
    test eax, eax
    jnz .dispatch
    add r14, 16
    inc r13d
    cmp qword [r14], 0
    jne .which
    jmp .unknown
.dispatch:
    cmp r13d, 1                     ; bash and powershell check the folder themselves
    je .bash
    cmp r13d, 2
    je .powershell
    mov rdi, rbx
    mov rsi, r12
    call session_folder
    test rax, rax
    js .failed
    mov rdi, rbx
    mov rsi, r12
    cmp r13d, 0
    je .read
    cmp r13d, 3
    je .edit
    cmp r13d, 4
    je .write
    cmp r13d, 7
    je .ls
    xor edx, edx                    ; grep
    cmp r13d, 5
    je .search
    mov edx, 1                      ; find
.search:
    call tool_search_start
    LEAVE
.read:
    call tool_read
    jmp .sync
.ls:
    call tool_ls
.sync:
    mov rdi, rbx
    mov rsi, rax
    xor edx, edx
    call tool_complete
    xor eax, eax
    LEAVE
.edit:
    mov edx, 1
    call tool_mutate_start
    LEAVE
.write:
    xor edx, edx
    call tool_mutate_start
    LEAVE
.bash:
    mov rdi, rbx
    mov rsi, r12
    call tool_bash_start
    LEAVE
.powershell:
    ERRF "The powershell tool is only available on Windows."
    jmp .failed
.unknown:
    mov rax, [rbx + TOOLCALL.name + STR.ptr]
    mov rdx, [rbx + TOOLCALL.name + STR.len]
    ERRF "Unknown tool %s", rax, rdx
.failed:
    mov rdi, rbx
    mov rsi, rax
    mov edx, 1
    call tool_complete
    xor eax, eax
    LEAVE

; tool_preview: in rdi = TOOLCALL*. out rax = node {diff, ...} of what an edit or write
; would change, for approval; 0 for other tools or when nothing differs; -E_MSG
FUNC tool_preview
    ENTER
    mov rbx, rdi
    STREQ [rbx + TOOLCALL.name + STR.ptr], [rbx + TOOLCALL.name + STR.len], "edit"
    mov r13d, 1
    jnz .go
    STREQ [rbx + TOOLCALL.name + STR.ptr], [rbx + TOOLCALL.name + STR.len], "write"
    mov r13d, 0
    jz .none
.go:
    mov rdi, [rbx + TOOLCALL.arena]
    mov rsi, [rbx + TOOLCALL.name + STR.ptr]
    mov rdx, [rbx + TOOLCALL.name + STR.len]
    mov rcx, [rbx + TOOLCALL.args]
    call validate
    test rax, rax
    js .out
    mov rdi, rbx
    mov rsi, rax
    mov edx, r13d
    call tool_preview_edit
    LEAVE
.none:
    xor eax, eax
.out:
    LEAVE
