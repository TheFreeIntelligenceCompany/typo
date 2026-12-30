; What earlier versions left behind, moved at startup: sign-ins kept in oauth.json or in
; settings.json "apiKeys" (legacy_auth.rs), and sessions written into the agent folder
; itself (session.rs migrate_agent_root_sessions).
%include "inc/typo.inc"
%include "src/session.inc"

SYS_renameat2_ equ 316
AT_FDCWD_      equ -100
NOREPLACE_     equ 1

section .bss
alignb 16
arena_mig:  resb ARENA_size
mig_agent:  resb STR_size
mig_oauth:  resq 1                  ; oauth.json as it was read
mig_keys:   resq 1                  ; settings.json "apiKeys"
mig_added:  resq 1                  ; providers taken over

section .text

; in_agent: <agent>/<name>.  in rdi, rsi = name     out rax, rdx
PRIV in_agent
    mov rdx, rdi
    mov rcx, rsi
    mov rdi, [mig_agent]
    mov rsi, [mig_agent + 8]
    jmp sutil_join

; container: is it an object or an array?  in rax = node or 0     out ZF clear when it is
PRIV container
    xor ecx, ecx
    test rax, rax
    jz .out
    cmp byte [rax + JN.type], JT_OBJ
    je .yes
    cmp byte [rax + JN.type], JT_ARR
    jne .out
.yes:
    mov ecx, 1
.out:
    test ecx, ecx
    ret

; take_credentials: the callback that fills auth.json.  in rdi = object, rsi = ARENA*
PRIV take_credentials
    ENTER 32
    mov rbx, rdi
    mov r12, rsi
    LSTR rdi, rsi, "auth.json"
    call in_agent
    mov rdi, rax
    mov rsi, rdx
    call file_exists
    test eax, eax
    jnz .leave
    ; oauth.json: {"provider": {record}}
    LSTR rdi, rsi, "oauth.json"
    call in_agent
    lea rdi, [arena_mig]
    mov rsi, rax
    call sutil_json_file
    test rax, rax
    js .keys
    jz .keys
    cmp byte [rax + JN.type], JT_NULL
    je .keys
    mov [mig_oauth], rax
    cmp byte [rax + JN.type], JT_OBJ
    jne .keys
    mov rdi, rax
    call json_first
    mov r13, rax
.record:
    test r13, r13
    jz .keys
    mov rdi, r12
    call json_new_obj
    mov r14, rax
    mov rdi, r12
    mov rsi, rax
    LSTR r8, r9, "oauth"
    LSTR rdx, rcx, "type"
    call json_set_str
    cmp byte [r13 + JN.type], JT_OBJ
    jne .put
    mov rdi, r13
    call json_first
    mov r15, rax
.field:
    test r15, r15
    jz .put
    mov rdi, r12
    mov rsi, r15
    call json_clone
    mov r8, rax
    mov rdi, r12
    mov rsi, r14
    mov rdx, [r15 + JN.key]
    mov rcx, [r15 + JN.klen]
    call json_set
    mov r15, [r15 + JN.next]
    jmp .field
.put:
    mov rdi, r12
    mov rsi, rbx
    mov rdx, [r13 + JN.key]
    mov rcx, [r13 + JN.klen]
    mov r8, r14
    call json_set
    inc qword [mig_added]
    mov r13, [r13 + JN.next]
    jmp .record
.keys:
    LSTR rdi, rsi, "settings.json"
    call in_agent
    lea rdi, [arena_mig]
    mov rsi, rax
    call sutil_json_file
    test rax, rax
    js .done
    jz .done
    JGET rax, "apiKeys"
    call container
    jz .done
    mov [mig_keys], rax
    cmp byte [rax + JN.type], JT_OBJ
    jne .done
    mov rdi, rax
    call json_first
    mov r13, rax
.key:
    test r13, r13
    jz .done
    cmp byte [r13 + JN.type], JT_STR
    jne .next_key
    mov rdi, rbx
    mov rsi, [r13 + JN.key]
    mov rdx, [r13 + JN.klen]
    call json_get
    test rax, rax
    jnz .next_key
    mov rdi, r12
    call json_new_obj
    mov r14, rax
    mov rdi, r12
    mov rsi, rax
    LSTR r8, r9, "api_key"
    LSTR rdx, rcx, "type"
    call json_set_str
    mov rdi, r12
    mov rsi, r14
    mov r8, [r13 + JN.ptr]
    mov r9, [r13 + JN.len]
    LSTR rdx, rcx, "key"
    call json_set_str
    mov rdi, r12
    mov rsi, rbx
    mov rdx, [r13 + JN.key]
    mov rcx, [r13 + JN.klen]
    mov r8, r14
    call json_set
    inc qword [mig_added]
.next_key:
    mov r13, [r13 + JN.next]
    jmp .key
.done:
    cmp qword [mig_added], 0
    je .leave
    xor eax, eax
    jmp .out
.leave:
    mov eax, 1
.out:
    LEAVE

; drop_keys: the callback that removes "apiKeys" from settings.json, if unchanged.
PRIV drop_keys
    ENTER
    mov rbx, rdi
    JGET rbx, "apiKeys"
    test rax, rax
    jz .leave
    mov rdi, rax
    mov rsi, [mig_keys]
    call json_eq
    test eax, eax
    jz .leave
    mov rdi, rbx
    LSTR rsi, rdx, "apiKeys"
    call json_remove
    xor eax, eax
    LEAVE
.leave:
    mov eax, 1
    LEAVE

PRIV credentials
    ENTER
    mov qword [mig_oauth], 0
    mov qword [mig_keys], 0
    mov qword [mig_added], 0
    LSTR rdi, rsi, "auth.json"
    call in_agent
    mov rdi, rax
    mov rsi, rdx
    call file_exists
    test eax, eax
    jnz .out
    LSTR rdi, rsi, "oauth.json"
    call in_agent
    mov rdi, rax
    mov rsi, rdx
    call file_exists
    test eax, eax
    jnz .move
    LSTR rdi, rsi, "settings.json"
    call in_agent
    lea rdi, [arena_mig]
    mov rsi, rax
    call sutil_json_file
    test rax, rax
    js .out
    jz .out
    JGET rax, "apiKeys"
    call container
    jz .out
.move:
    ; auth.json is written before anything is removed from the old places
    LSTR rdi, rsi, "auth.json"
    lea rdx, [take_credentials]
    xor ecx, ecx
    call scfg_update_json
    test rax, rax
    js .out
    cmp qword [mig_oauth], 0
    je .settings
    LSTR rdi, rsi, "oauth.json"
    call in_agent
    mov r12, rax
    mov r13, rdx
    lea rdi, [arena_mig]
    mov rsi, rax
    call sutil_json_file
    test rax, rax
    js .settings
    jz .settings
    mov rdi, rax
    mov rsi, [mig_oauth]
    call json_eq
    test eax, eax
    jz .settings
    LSTR rdi, rsi, "oauth.json.migrated"
    call in_agent
    mov rcx, rdx
    mov rdx, rax
    mov rdi, r12
    mov rsi, r13
    call file_rename
.settings:
    cmp qword [mig_keys], 0
    je .out
    LSTR rdi, rsi, "settings.json"
    lea rdx, [drop_keys]
    xor ecx, ecx
    call scfg_update_json
.out:
    LEAVE

; root_session: move one <agent>/<name>.jsonl into the folder of its project.
; in  rdi, rsi = file name
PRIV root_session
    ENTER 16
    mov r12, rdi
    mov r13, rsi
    call in_agent
    mov r14, rax                    ; source (NUL ends it)
    mov r15, rdx
    mov rdi, rax
    mov rsi, rdx
    call file_kind
    cmp eax, S_IFREG
    jne .out
    lea rdi, [arena_mig]
    mov rsi, r14
    mov rdx, r15
    call sstore_read_header
    test rax, rax
    js .out
    jz .out
    mov rbx, rax
    mov rdi, rax
    LSTR rsi, rdx, "session"
    call sutil_type_is
    test eax, eax
    jz .out
    JSTR rbx, "cwd"
    test rax, rax
    jz .out
    test rdx, rdx
    jz .out
    mov rdi, rax
    mov rsi, rdx
    call sstore_project_dir
    test rax, rax
    js .out
    mov rbx, rax
    mov [L(0)], rdx
    mov rdi, rax
    mov rsi, rdx
    mov edx, 0o777
    call dir_make_all
    test rax, rax
    js .out
    mov rdi, rbx
    mov rsi, [L(0)]
    mov rdx, r12
    mov rcx, r13
    call sutil_join
    mov rbx, rax
    ; never over a file that is there
    mov edi, AT_FDCWD_
    mov rsi, r14
    mov edx, AT_FDCWD_
    mov r10, rbx
    mov r8d, NOREPLACE_
    SYSCALL SYS_renameat2_
.out:
    LEAVE

PRIV root_sessions
    ENTER
    lea rdi, [arena_mig]
    mov rsi, [mig_agent]
    mov rdx, [mig_agent + 8]
    call dir_list
    test rax, rax
    js .out
    mov rbx, rax
    mov r12, rdx
.next:
    test r12, r12
    jz .out
    mov rdi, [rbx + DIRENT.ptr]
    mov rsi, [rbx + DIRENT.len]
    LSTR rdx, rcx, ".jsonl"
    call str_ends
    test eax, eax
    jz .step
    mov rdi, [rbx + DIRENT.ptr]
    mov rsi, [rbx + DIRENT.len]
    call root_session
.step:
    add rbx, DIRENT_size
    dec r12
    jmp .next
.out:
    LEAVE

; smig_startup: both moves; a failure leaves the old files as they are.
FUNC smig_startup
    sub rsp, 8
    call env_agent_dir
    test rax, rax
    js .out
    mov [mig_agent], rax
    mov [mig_agent + 8], rdx
    call credentials
    call root_sessions
    lea rdi, [arena_mig]
    call arena_reset
.out:
    add rsp, 8
    ret
