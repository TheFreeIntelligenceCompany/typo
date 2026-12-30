; Test program for the shared core: `core <command> [arguments]`, input on stdin. It links
; the real core objects and only turns their results into text for tests/test_core.py.
%include "inc/typo.inc"

section .bss
alignb 16
input:   resb BUF_size
output:  resb BUF_size
scratch: resb BUF_size
word_a:  resq 1
word_b:  resq 1
handler: resq 1
command_args: resq 1
command_count: resq 1

section .rodata
%macro COMMAND 3                    ; name, function, 1 = once for each input line
    [section .rodata.own]
%%s: db %1
%%e:
    __SECT__
    dq %%s, %%e - %%s, %2, %3
%endmacro
align 8
table:
    COMMAND "json", do_json, 0
    COMMAND "json-pretty", do_pretty, 0
    COMMAND "json-lines", do_json, 1
    COMMAND "json-clone", do_clone, 0
    COMMAND "json-truncate", do_truncate, 0
    COMMAND "json-file", do_file, 0
    COMMAND "json-get", do_get, 1
    COMMAND "json-eq", do_json_eq, 1
    COMMAND "json-edit", do_edit, 0
    COMMAND "json-deep", do_deep, 0
    COMMAND "json-quote", do_quote, 0
    COMMAND "f64", do_f64, 1
    COMMAND "f64-fixed", do_f64_fixed, 1
    COMMAND "i64", do_i64, 1
    COMMAND "iso", do_iso, 1
    COMMAND "civil", do_civil, 1
    COMMAND "utf8", do_utf8, 1
    COMMAND "lossy", do_lossy, 0
    COMMAND "trim", do_trim, 1
    COMMAND "find", do_find, 0
    COMMAND "resolve", do_resolve, 1
    COMMAND "input-path", do_input_path, 1
    COMMAND "canonical", do_canonical, 1
    COMMAND "sort", do_sort, 0
    COMMAND "format", do_format, 0
    COMMAND "strip", do_strip, 0
    COMMAND "arena", do_arena, 0
    COMMAND "buffer", do_buffer, 0
    COMMAND "write-atomic", do_write_atomic, 0
    COMMAND "create", do_create, 0
    COMMAND "append", do_append, 0
    COMMAND "list", do_list, 0
    COMMAND "lock", do_lock, 0
    COMMAND "temp", do_temp, 0
    COMMAND "uuid", do_uuid, 0
    COMMAND "which", do_which, 1
    COMMAND "capture", do_capture, 0
    COMMAND "listed", do_listed, 0
    COMMAND "loop", do_loop, 0
    COMMAND "loop-until", do_loop_until, 0
    COMMAND "loop-child", do_loop_child, 0
    COMMAND "loop-signal", do_loop_signal, 0
    COMMAND "loop-echo", do_loop_echo, 0
    COMMAND "oom", do_oom, 0
    dq 0

section .text

; main_dispatch: called by start.asm.  in rdi = array of STR, rsi = count
FUNC main_dispatch
    ENTER 16
    lea rax, [rdi + STR_size]
    mov [command_args], rax
    lea rax, [rsi - 1]
    mov [command_count], rax
    mov r12, [rdi + STR.ptr]
    mov r13, [rdi + STR.len]
    lea rbx, [table]
.find:
    mov rdi, [rbx]
    test rdi, rdi
    jz .unknown
    mov rsi, [rbx + 8]
    mov rdx, r12
    mov rcx, r13
    call str_eq
    test eax, eax
    jnz .found
    add rbx, 32
    jmp .find
.unknown:
    ERRLN "unknown test command %s", r12, r13
    mov eax, 2
    LEAVE
.found:
    lea rax, [do_loop_echo]
    cmp [rbx + 16], rax
    je .single                      ; reads stdin itself
    xor edi, edi
    lea rsi, [input]
    xor edx, edx
    call fd_read_all
    JERR .fail
.single:
    cmp qword [rbx + 24], 0
    jne .lines
    mov rdi, [input + BUF.ptr]
    mov rsi, [input + BUF.len]
    call [rbx + 16]
    mov r12, rax
    call flush
    mov eax, r12d
    LEAVE
.lines:
    mov r14, [input + BUF.ptr]
    mov r15, r14
    add r15, [input + BUF.len]
.line:
    cmp r14, r15
    jae .done
    mov rdi, r14
    mov rsi, r15
    sub rsi, r14
    mov edx, 10
    call str_find_byte
    mov rcx, r15
    sub rcx, r14
    test rax, rax
    cmovs rax, rcx
    mov rdi, r14
    mov rsi, rax
    lea r14, [r14 + rax + 1]
    call [rbx + 16]
    lea rdi, [output]
    mov esi, 10
    call buf_byte
    lea rdi, [arena_tmp]
    call arena_reset
    jmp .line
.done:
    call flush
    xor eax, eax
    LEAVE
.fail:
    mov rdi, rax
    call err_report
    LEAVE

PRIV flush
    sub rsp, 8
    mov rdi, [output + BUF.ptr]
    mov rsi, [output + BUF.len]
    call out_write
    mov qword [output + BUF.len], 0
    add rsp, 8
    ret

; argument: in edi = index  out rax, rdx = text, 0 when absent
PRIV argument
    xor eax, eax
    xor edx, edx
    cmp rdi, [command_count]
    jae .out
    shl rdi, 4
    add rdi, [command_args]
    mov rax, [rdi + STR.ptr]
    mov rdx, [rdi + STR.len]
.out:
    ret

; put_result: "ok" or the error text of rax.  in rdi = result
PRIV put_result
    push rbx
    test rdi, rdi
    js .error
    LSTR rcx, rdx, "ok"
    lea rbx, [output]
    BFMT rbx, "%s", rcx, rdx
    pop rbx
    ret
.error:
    call err_text
    lea rbx, [output]
    BFMT rbx, "error: %s", rax, rdx
    pop rbx
    ret

PRIV do_json                        ; parse and write compact, or the error
    ENTER
    mov rdx, rsi
    mov rsi, rdi
    lea rdi, [arena_tmp]
    call json_parse
    JERR .error
    lea rdi, [output]
    mov rsi, rax
    call json_write
    xor eax, eax
    LEAVE
.error:
    mov rdi, rax
    call put_result
    mov eax, 1
    LEAVE

PRIV do_pretty
    ENTER
    mov rdx, rsi
    mov rsi, rdi
    lea rdi, [arena_tmp]
    call json_parse
    JERR .error
    lea rdi, [output]
    mov rsi, rax
    mov edx, 2
    call json_write_pretty
    xor eax, eax
    LEAVE
.error:
    mov rdi, rax
    call put_result
    mov eax, 1
    LEAVE

PRIV do_clone                       ; parse, clone, overwrite and free the source, write
    ENTER
    mov rbx, rdi
    mov r12, rsi
    mov rdx, rsi
    mov rsi, rdi
    lea rdi, [arena_tmp]
    call json_parse
    JERR .error
    lea rdi, [arena_perm]
    mov rsi, rax
    call json_clone
    mov r13, rax
    mov rdi, rbx
    mov rsi, r12
    call mem_zero
    lea rdi, [arena_tmp]
    call arena_free
    lea rdi, [output]
    mov rsi, r13
    call json_write
    xor eax, eax
    LEAVE
.error:
    mov rdi, rax
    call put_result
    mov eax, 1
    LEAVE

PRIV do_truncate                    ; parse every prefix; each lies right before an
    ENTER 32                        ; unmapped page, so that reading too far crashes
    mov r12, rdi
    mov r13, rsi
    xor ebx, ebx                    ; prefix length
    xor r14d, r14d                  ; accepted
    xor r15d, r15d                  ; ended early
    mov qword [L(0)], 0
    lea rdi, [r13 + 8192]
    call mem_map
    mov [L(8)], rax
    lea rcx, [rax + rdx - 4096]
    mov [L(16)], rcx                ; the guard page
    mov rdi, rcx
    mov esi, 4096
    xor edx, edx
    SYSCALL SYS_mprotect
.prefix:
    mov rdi, [L(16)]
    sub rdi, rbx
    mov [L(24)], rdi
    mov rsi, r12
    mov rdx, rbx
    call mem_copy
    lea rdi, [arena_tmp]
    call arena_reset
    lea rdi, [arena_tmp]
    mov rsi, [L(24)]
    mov rdx, rbx
    call json_parse
    test rax, rax
    js .error
    inc r14
    jmp .next
.error:
    cmp rax, -E_JSON_EOF
    jne .other
    inc r15
    jmp .next
.other:
    inc qword [L(0)]
.next:
    inc rbx
    cmp rbx, r13
    jbe .prefix
    lea rbx, [output]
    BFMT rbx, "accepted %u eof %u other %u", r14, r15, qword [L(0)]
    xor eax, eax
    LEAVE

PRIV do_file
    ENTER
    xor edi, edi
    call argument
    mov rsi, rax
    lea rdi, [arena_tmp]
    call json_parse_file
    JERR .error
    lea rdi, [output]
    mov rsi, rax
    call json_write
    xor eax, eax
    LEAVE
.error:
    mov rdi, rax
    call put_result
    mov eax, 1
    LEAVE

PRIV do_get                         ; line = path TAB json: prints value, i64, f64, length
    ENTER
    mov rbx, rdi
    mov r12, rsi
    mov edx, 9
    call str_find_byte
    mov r13, rax
    lea rdi, [arena_tmp]
    lea rsi, [rbx + rax + 1]
    mov rdx, r12
    sub rdx, rax
    dec rdx
    call json_parse
    JERR .error
    mov rdi, rax
    mov rsi, rbx
    mov rdx, r13
    call json_path
    mov rbx, rax
    test rax, rax
    jz .absent
    lea rdi, [output]
    mov rsi, rax
    call json_write
    mov rdi, rbx
    call json_i64
    lea r14, [output]
    test edx, edx
    jz .not_whole
    BFMT r14, " i64=%d", rax
.not_whole:
    mov rdi, rbx
    call json_f64
    test eax, eax
    jz .not_number
    movq r15, xmm0
    BFMT r14, " f64="
    movq xmm0, r15
    mov rdi, r14
    call buf_f64
.not_number:
    mov rdi, rbx
    call json_len
    BFMT r14, " len=%u", rax
    LEAVE
.absent:
    lea r14, [output]
    BFMT r14, "absent"
    LEAVE
.error:
    mov rdi, rax
    call put_result
    LEAVE

PRIV do_json_eq                     ; line = array of two values
    ENTER
    mov rdx, rsi
    mov rsi, rdi
    lea rdi, [arena_tmp]
    call json_parse
    JERR .error
    mov rdi, rax
    call json_first
    mov rdi, rax
    mov rsi, [rax + JN.next]
    call json_eq
    lea rbx, [output]
    BFMT rbx, "%u", rax
    LEAVE
.error:
    mov rdi, rax
    call put_result
    LEAVE

PRIV do_edit                        ; builds an object with every setter, 200 members
    ENTER 32                        ; (which makes a hash table), removes and replaces some
    lea rdi, [arena_tmp]
    call json_new_obj
    mov r12, rax
    xor ebx, ebx
.member:
    lea rdi, [scratch]
    call buf_reset
    lea r13, [scratch]
    BFMT r13, "key%u", rbx
    lea rdi, [arena_tmp]
    lea rsi, [scratch]
    call buf_dup
    lea rdi, [arena_tmp]
    mov rsi, r12
    mov rcx, rdx
    mov rdx, rax
    mov r8, rbx
    call json_set_i64
    inc ebx
    cmp ebx, 200
    jb .member
    xor ebx, ebx
.remove:                            ; all but every 50th
    lea rdi, [scratch]
    call buf_reset
    lea r13, [scratch]
    BFMT r13, "key%u", rbx
    mov eax, ebx
    xor edx, edx
    mov ecx, 50
    div ecx
    test edx, edx
    jz .keep
    mov rdi, r12
    mov rsi, [scratch + BUF.ptr]
    mov rdx, [scratch + BUF.len]
    call json_remove
    test rax, rax
    jz .bad
    mov rdi, r12
    mov rsi, [scratch + BUF.ptr]
    mov rdx, [scratch + BUF.len]
    call json_get
    test rax, rax
    jnz .bad
.keep:
    inc ebx
    cmp ebx, 200
    jb .remove
    lea rdi, [arena_tmp]
    mov rsi, r12
    LSTR rdx, rcx, "key50"
    LSTR r8, r9, 'text "quoted"'
    call json_set_str               ; replaces, keeps the place
    lea rdi, [arena_tmp]
    mov rsi, r12
    LSTR rdx, rcx, "yes"
    mov r8d, 1
    call json_set_bool
    mov rax, 0x3FF4000000000000     ; 1.25
    movq xmm0, rax
    lea rdi, [arena_tmp]
    mov rsi, r12
    LSTR rdx, rcx, "part"
    call json_set_f64
    lea rdi, [arena_tmp]
    call json_new_arr
    mov r14, rax
    lea rdi, [arena_tmp]
    call json_new_null
    mov rdi, r14
    mov rsi, rax
    call json_push
    lea rdi, [arena_tmp]
    mov rsi, -5
    call json_new_i64
    mov rdi, r14
    mov rsi, rax
    call json_push
    lea rdi, [arena_tmp]
    mov rsi, r12
    LSTR rdx, rcx, "list"
    mov r8, r14
    call json_set
    lea rdi, [output]
    mov rsi, r12
    call json_write
    xor eax, eax
    LEAVE
.bad:
    lea rbx, [output]
    BFMT rbx, "member lost or left"
    mov eax, 1
    LEAVE

PRIV do_deep                        ; write arrays nested as deep as the argument says
    ENTER
    xor edi, edi
    call argument
    mov rdi, rax
    mov rsi, rdx
    call str_to_u64
    mov rbx, rax
    lea rdi, [arena_tmp]
    call json_new_arr
    mov r12, rax
    mov r13, rax
.level:
    dec rbx
    jz .write
    lea rdi, [arena_tmp]
    call json_new_arr
    mov rdi, r13
    mov rsi, rax
    mov r13, rax
    call json_push
    jmp .level
.write:
    lea rdi, [scratch]
    mov rsi, r12
    call json_write
    mov rdi, rax
    call put_result
    xor eax, eax
    LEAVE

PRIV do_quote                       ; stdin as a JSON string
    sub rsp, 8
    mov rdx, rsi
    mov rsi, rdi
    lea rdi, [output]
    call json_write_str
    xor eax, eax
    add rsp, 8
    ret

PRIV do_f64                         ; text -> "rust-display json-form"
    ENTER 16
    call str_to_f64
    test eax, eax
    jz .bad
    movsd [L(0)], xmm0
    lea rdi, [output]
    call buf_f64
    lea rdi, [output]
    mov esi, ' '
    call buf_byte
    movsd xmm0, [L(0)]
    lea rdi, [output]
    call buf_f64_json
    LEAVE
.bad:
    lea rbx, [output]
    BFMT rbx, "bad"
    LEAVE

PRIV do_f64_fixed                   ; argument = decimals
    ENTER 16
    call str_to_f64
    movsd [L(0)], xmm0
    xor edi, edi
    call argument
    mov rdi, rax
    mov rsi, rdx
    call str_to_u64
    mov esi, eax
    movsd xmm0, [L(0)]
    lea rdi, [output]
    call buf_f64_fixed
    LEAVE

PRIV do_i64
    ENTER
    mov r12, rdi
    mov r13, rsi
    call str_to_i64
    lea rbx, [output]
    test edx, edx
    jz .bad
    BFMT rbx, "%d", rax
    jmp .unsigned
.bad:
    BFMT rbx, "bad"
.unsigned:
    mov rdi, r12
    mov rsi, r13
    call str_to_u64
    test edx, edx
    jz .bad2
    BFMT rbx, " %u %x", rax, rax
    LEAVE
.bad2:
    BFMT rbx, " bad"
    LEAVE

PRIV do_iso                         ; milliseconds -> ISO text, weekday, and back
    ENTER CIVIL_size + 32
    call str_to_i64
    mov r12, rax
    mov rdi, rax
    lea rsi, [L(CIVIL_size)]
    call time_iso
    lea rbx, [output]
    BFMT rbx, "%s", rax, rdx
    mov rdi, r12
    lea rsi, [L(0)]
    call time_civil
    lea rdi, [L(0)]
    call time_from_civil
    BFMT rbx, " %u %d", qword [L(CIVIL.weekday)], rax
    LEAVE

PRIV do_civil                       ; "[y,m,d,h,mi,s,ms]" -> milliseconds
    ENTER CIVIL_size
    mov rdx, rsi
    mov rsi, rdi
    lea rdi, [arena_tmp]
    call json_parse
    mov rdi, rax
    call json_first
    mov rbx, rax
    lea r12, [L(0)]
.field:
    test rbx, rbx
    jz .run
    mov rdi, rbx
    call json_i64
    mov [r12], rax
    add r12, 8
    mov rbx, [rbx + JN.next]
    jmp .field
.run:
    lea rdi, [L(0)]
    call time_from_civil
    lea rbx, [output]
    BFMT rbx, "%d", rax
    LEAVE

PRIV do_utf8                        ; valid prefix length
    ENTER
    call utf8_check
    lea rbx, [output]
    BFMT rbx, "%u", rax
    LEAVE

PRIV do_lossy
    sub rsp, 8
    mov rdx, rsi
    mov rsi, rdi
    lea rdi, [output]
    call utf8_lossy
    xor eax, eax
    add rsp, 8
    ret

PRIV do_trim
    ENTER
    mov r12, rdi
    mov r13, rsi
    call str_trim
    lea rbx, [output]
    BFMT rbx, "[%s]", rax, rdx
    mov rdi, r12
    mov rsi, r13
    call str_trim_js
    BFMT rbx, "[%s]", rax, rdx
    LEAVE

PRIV do_find                        ; position of the argument in stdin, and of its first
    ENTER                           ; byte from both ends
    mov r12, rdi
    mov r13, rsi
    xor edi, edi
    call argument
    mov r14, rax
    mov rcx, rdx
    mov rdx, rax
    mov rdi, r12
    mov rsi, r13
    call str_find
    lea rbx, [output]
    BFMT rbx, "%d", rax
    mov rdi, r12
    mov rsi, r13
    mov dl, [r14]
    call str_find_byte
    BFMT rbx, " %d", rax
    mov rdi, r12
    mov rsi, r13
    mov dl, [r14]
    call str_rfind_byte
    BFMT rbx, " %d", rax
    xor eax, eax
    LEAVE

PRIV do_resolve                     ; argument = base
    ENTER
    mov r12, rdi
    mov r13, rsi
    xor edi, edi
    call argument
    lea rdi, [arena_tmp]
    mov rsi, rax
    mov rcx, r12
    mov r8, r13
    call path_resolve
    lea rbx, [output]
    BFMT rbx, "%s", rax, rdx
    LEAVE

PRIV do_input_path
    ENTER
    mov rdx, rsi
    mov rsi, rdi
    lea rdi, [arena_tmp]
    call path_from_input
    JERR .error
    lea rbx, [output]
    BFMT rbx, "%s", rax, rdx
    LEAVE
.error:
    mov rdi, rax
    call put_result
    LEAVE

PRIV do_canonical
    ENTER
    mov rdx, rsi
    mov rsi, rdi
    lea rdi, [arena_tmp]
    call path_canonical
    JERR .error
    lea rbx, [output]
    BFMT rbx, "%s", rax, rdx
    LEAVE
.error:
    mov rdi, rax
    call put_result
    LEAVE

PRIV do_sort                        ; sort lines by their first byte only, to see that the
    ENTER                           ; order of equal ones is kept
    mov r12, rdi
    lea r13, [rdi + rsi]
    lea rdi, [scratch]
    call buf_reset
.line:
    cmp r12, r13
    jae .sort
    mov rdi, r12
    mov rsi, r13
    sub rsi, r12
    mov edx, 10
    call str_find_byte
    mov rbx, rax
    lea rdi, [scratch]
    mov rsi, r12
    mov rdx, rax
    call buf_str
    lea r12, [r12 + rbx + 1]
    jmp .line
.sort:
    mov rdi, [scratch + BUF.ptr]
    mov rsi, [scratch + BUF.len]
    shr rsi, 4
    mov edx, STR_size
    lea rcx, [.compare]
    call mem_sort
    mov r12, [scratch + BUF.ptr]
    mov r13, [scratch + BUF.len]
    add r13, r12
    lea rbx, [output]
.print:
    cmp r12, r13
    jae .out
    BFMT rbx, "%s%c", qword [r12], qword [r12 + 8], 10
    add r12, STR_size
    jmp .print
.out:
    xor eax, eax
    LEAVE
.compare:
    mov rdi, [rdi]
    mov rsi, [rsi]
    movzx eax, byte [rdi]
    movzx ecx, byte [rsi]
    sub eax, ecx
    ret

PRIV do_format
    ENTER
    lea rbx, [output]
    LSTR r12, r13, 'a"b', 10, 0xc3, 0xa9
    lea r14, [r12]
    mov r15, -42
    BFMT rbx, "%s|%d|%u|%x|%c|%%|%j|%06u|%04x|%u", r12, 1, r15, 42, 255, 'z', r12, r13, 1234, 0xab, 0
    xor eax, eax
    LEAVE

PRIV do_strip
    sub rsp, 8
    mov rdx, rsi
    mov rsi, rdi
    lea rdi, [output]
    call str_strip_controls
    xor eax, eax
    add rsp, 8
    ret

PRIV do_arena                       ; many sizes, marks and releases; nothing may overlap
    ENTER 16
    xor ebx, ebx
.block:
    lea rdi, [arena_tmp]
    mov rax, rbx
    imul rax, rax, 7919
    and eax, 0x1ffff                ; up to 128 KiB
    lea rsi, [rax + 8]
    mov r12, rsi
    call arena_alloc
    test al, 15
    jnz .bad
    mov [rax], rbx                  ; both ends of the block hold its number
    mov [rax + r12 - 8], rbx
    lea rdi, [scratch]
    mov rsi, rax
    mov rdx, r12
    call buf_str
    test ebx, 63
    jnz .no_mark
    lea rdi, [arena_tmp]
    call arena_mark
    mov [L(0)], rax
    mov [L(8)], rdx
    lea rdi, [arena_tmp]
    mov esi, 3 << 20
    call arena_zalloc
    cmp qword [rax + (3 << 20) - 8], 0
    jne .bad
    mov qword [rax], -1
    lea rdi, [arena_tmp]
    mov rsi, [L(0)]
    mov rdx, [L(8)]
    call arena_release
.no_mark:
    inc ebx
    cmp ebx, 2000
    jb .block
    mov r12, [scratch + BUF.ptr]
    xor ebx, ebx
.check:
    mov rax, [r12]
    mov rcx, [r12 + 8]
    cmp [rax], rbx
    jne .bad
    cmp [rax + rcx - 8], rbx
    jne .bad
    add r12, STR_size
    inc ebx
    cmp ebx, 2000
    jb .check
    lea rdi, [arena_tmp]
    call arena_reset
    lea rdi, [arena_tmp]
    call arena_free
    xor edi, edi
    call put_result
    xor eax, eax
    LEAVE
.bad:
    lea r12, [output]
    BFMT r12, "bad block %u", rbx
    mov eax, 1
    LEAVE

PRIV do_buffer                      ; double stdin 10 times, drop half, overlapping moves
    ENTER
    mov rdx, rsi
    mov rsi, rdi
    lea rdi, [output]
    call buf_append
    mov ebx, 10
.double:
    mov r12, [output + BUF.len]
    lea rdi, [output]
    mov rsi, r12
    call buf_reserve                ; the source is only read after the room is there
    mov rdi, rax
    mov rsi, [output + BUF.ptr]
    mov rdx, r12
    call mem_copy
    add [output + BUF.len], r12
    dec ebx
    jnz .double
    mov rsi, [output + BUF.len]
    shr rsi, 1
    lea rdi, [output]
    call buf_consume
    mov rsi, [output + BUF.ptr]     ; shift right by one, then left by one
    lea rdi, [rsi + 1]
    mov rdx, [output + BUF.len]
    dec rdx
    mov r12b, [rsi + rdx]
    call mem_move
    mov rdi, [output + BUF.ptr]
    lea rsi, [rdi + 1]
    mov rdx, [output + BUF.len]
    dec rdx
    call mem_move
    mov rdi, [output + BUF.ptr]
    add rdi, [output + BUF.len]
    mov [rdi - 1], r12b
    xor eax, eax
    LEAVE

%macro FILE_COMMAND 3               ; name, function, mode
PRIV %1
    ENTER
    mov r12, rdi
    mov r13, rsi
    xor edi, edi
    call argument
    mov rdi, rax
    mov rsi, rdx
    mov rdx, r12
    mov rcx, r13
    mov r8d, %3
    call %2
    mov rdi, rax
    call put_result
    xor eax, eax
    LEAVE
%endmacro
FILE_COMMAND do_write_atomic, file_write_atomic, 0
FILE_COMMAND do_create, file_create, 0o640
FILE_COMMAND do_append, file_append, 0o600

PRIV do_list
    ENTER
    xor edi, edi
    call argument
    lea rdi, [arena_tmp]
    mov rsi, rax
    call dir_list
    JERR .error
    mov r12, rax
    mov r13, rdx
    lea rbx, [output]
.entry:
    test r13, r13
    jz .out
    BFMT rbx, "%u %s%c", qword [r12 + DIRENT.type], qword [r12 + DIRENT.ptr], qword [r12 + DIRENT.len], 10
    add r12, DIRENT_size
    dec r13
    jmp .entry
.out:
    xor eax, eax
    LEAVE
.error:
    mov rdi, rax
    call put_result
    xor eax, eax
    LEAVE

PRIV do_lock                        ; path: take the lock without waiting; a second try
    ENTER                           ; from here must fail, and work after the release
    xor edi, edi
    call argument
    mov r12, rax
    mov r13, rdx
    call .take
    mov rbx, rax
    mov rdi, rax
    call put_result
    lea rdi, [output]
    mov esi, 10
    call buf_byte
    test rbx, rbx
    js .out
    call .take
    mov rdi, rax
    call put_result
    lea rdi, [output]
    mov esi, 10
    call buf_byte
    mov edi, ebx
    call sys_close
    call .take
    mov rdi, rax
    call put_result
.out:
    xor eax, eax
    LEAVE
.take:
    sub rsp, 8
    mov rdi, r12
    mov rsi, r13
    xor edx, edx
    xor ecx, ecx
    call file_lock
    add rsp, 8
    ret

PRIV do_temp
    ENTER
    mov rcx, rdi
    mov r8, rsi
    lea rdi, [arena_tmp]
    LSTR rsi, rdx, "typo-core-"
    call file_temp
    JERR .error
    mov r12, rdx
    mov rdi, rdx
    call str_len
    lea rbx, [output]
    BFMT rbx, "%s", r12, rax
    xor eax, eax
    LEAVE
.error:
    mov rdi, rax
    call put_result
    LEAVE

PRIV do_uuid
    ENTER 48
    lea rbx, [output]
    mov r12d, 200
.next:
    lea rdi, [L(0)]
    call uuid_v7
    BFMT rbx, "%s ", rax, rdx
    lea rdi, [L(0)]
    call uuid_v4
    BFMT rbx, "%s%c", rax, rdx, 10
    dec r12d
    jnz .next
    xor eax, eax
    LEAVE

PRIV do_which
    ENTER
    mov rdx, rsi
    mov rsi, rdi
    lea rdi, [arena_tmp]
    call proc_which
    JERR .error
    lea rbx, [output]
    BFMT rbx, "%s", rax, rdx
    LEAVE
.error:
    mov rdi, rax
    call put_result
    LEAVE

PRIV do_capture                     ; timeout, max, folder, program, arguments...
    ENTER CAPTURE_size + BUF_size
    mov r12, rdi
    mov r13, rsi
    lea rdi, [L(0)]
    mov esi, CAPTURE_size + BUF_size
    call mem_zero
    mov [L(CAPTURE.in)], r12
    mov [L(CAPTURE.in_len)], r13
    xor edi, edi
    call argument
    mov rdi, rax
    mov rsi, rdx
    call str_to_u64
    mov [L(CAPTURE.timeout)], rax
    mov edi, 1
    call argument
    mov rdi, rax
    mov rsi, rdx
    call str_to_u64
    mov [L(CAPTURE.max)], rax
    mov edi, 2
    call argument
    test rdx, rdx
    jz .here
    mov [L(CAPTURE.cwd)], rax
.here:
    mov rsi, [command_count]
    shl rsi, 3
    lea rdi, [arena_tmp]
    call arena_zalloc
    mov [L(CAPTURE.argv)], rax
    mov r14, rax
    mov ebx, 3
.argument:
    mov edi, ebx
    call argument
    test rax, rax
    jz .run
    mov [r14], rax
    add r14, 8
    inc ebx
    jmp .argument
.run:
    lea rax, [scratch]
    mov [L(CAPTURE.out)], rax
    lea rax, [L(CAPTURE_size)]
    mov [L(CAPTURE.err)], rax
    lea rdi, [L(0)]
    call proc_capture
    mov rbx, rax
    mov rdi, rax
    call put_result
    mov edi, [L(CAPTURE.status)]
    call proc_exit_code
    lea r15, [output]
    BFMT r15, "%ccode %u signal %u over %u%cstdout %j%cstderr %j", 10, rax, rdx, qword [L(CAPTURE.over)], 10, qword [scratch + BUF.ptr], qword [scratch + BUF.len], 10, qword [L(CAPTURE_size + BUF.ptr)], qword [L(CAPTURE_size + BUF.len)]
    xor eax, eax
    LEAVE

PRIV do_listed                      ; start `sleep 60` that must die with this program
    ENTER SPAWN_size + 32
    lea rdi, [L(0)]
    mov esi, SPAWN_size + 32
    call mem_zero
    ZSTR rax, "sleep"
    mov [L(SPAWN_size)], rax
    ZSTR rax, "60"
    mov [L(SPAWN_size + 8)], rax
    lea rax, [L(SPAWN_size)]
    mov [L(SPAWN.argv)], rax
    mov qword [L(SPAWN.flags)], SP_NULL_IN | SP_PIPE_OUT | SP_GROUP | SP_LISTED
    lea rdi, [L(0)]
    call proc_spawn
    JERR .error
    lea rbx, [output]
    BFMT rbx, "%u", rax
    xor eax, eax
    LEAVE
.error:
    mov rdi, rax
    call put_result
    mov eax, 1
    LEAVE

; ---- event loop ----

PRIV note                           ; in rdi = one character, for the order of callbacks
    mov rsi, rdi
    lea rdi, [output]
    jmp buf_byte
PRIV stop_now
    mov edi, 7
    jmp loop_stop
PRIV defer_again
    push rbx
    mov rbx, rdi
    call note
    dec rbx
    cmp rbx, 'a'
    jb .out
    lea rdi, [defer_again]
    mov rsi, rbx
    call loop_defer
.out:
    pop rbx
    ret

PRIV do_loop                        ; timers in order, a deleted one, deferred calls
    ENTER
    mov edi, 40
    lea rsi, [stop_now]
    xor edx, edx
    call loop_timer_add
    mov edi, 20
    lea rsi, [note]
    mov edx, '2'
    call loop_timer_add
    mov edi, 10
    lea rsi, [note]
    mov edx, 'x'
    call loop_timer_add
    mov rbx, rax
    mov edi, 10
    lea rsi, [note]
    mov edx, '1'
    call loop_timer_add
    mov edi, 20
    lea rsi, [note]
    mov edx, '3'
    call loop_timer_add
    mov rdi, rbx
    call loop_timer_del
    lea rdi, [defer_again]
    mov esi, 'c'
    call loop_defer
    call time_mono_ms
    mov r12, rax
    call loop_run
    mov r13, rax
    call time_mono_ms
    sub rax, r12
    lea rbx, [output]
    cmp rax, 40
    jb .early
    cmp rax, 200
    ja .late
    BFMT rbx, " returned %u in time", r13
    xor eax, eax
    LEAVE
.early:
    BFMT rbx, " early"
    LEAVE
.late:
    BFMT rbx, " late"
    LEAVE

PRIV set_word
    mov qword [rdi], 5
    ret
PRIV do_loop_until
    ENTER
    mov edi, 10
    lea rsi, [set_word]
    lea rdx, [word_a]
    call loop_timer_add
    lea rdi, [word_a]
    call loop_run_until
    lea rbx, [output]
    BFMT rbx, "%u", rax
    mov edi, 5
    lea rsi, [stop_now]
    xor edx, edx
    call loop_timer_add
    lea rdi, [word_b]
    call loop_run_until             ; ended by loop_stop
    BFMT rbx, " %u", rax
    call loop_run                   ; which must still end this one
    BFMT rbx, " %u", rax
    xor eax, eax
    LEAVE

PRIV child_ended                    ; rdi = context, esi = wait status, edx = pid
    push rbx
    mov edi, esi
    call proc_exit_code
    lea rbx, [output]
    BFMT rbx, "%u/%u ", rax, rdx
    pop rbx
    dec qword [word_a]
    jnz .out
    mov edi, 3
    jmp loop_stop
.out:
    ret

PRIV do_loop_child                  ; three children: exit 4, killed, already gone
    ENTER SPAWN_size + 32
    lea rdi, [L(0)]
    mov esi, SPAWN_size + 32
    call mem_zero
    ZSTR rax, "sh"
    mov [L(SPAWN_size)], rax
    ZSTR rax, "-c"
    mov [L(SPAWN_size + 8)], rax
    lea rax, [L(SPAWN_size)]
    mov [L(SPAWN.argv)], rax
    mov qword [L(SPAWN.flags)], SP_NULL_IN
    ZSTR rax, "exit 0"
    mov [L(SPAWN_size + 16)], rax
    lea rdi, [L(0)]
    call proc_spawn
    mov rbx, rax
    mov edi, 100
    call time_sleep_ms
    mov qword [word_a], 3
    mov edi, ebx
    lea rsi, [child_ended]
    xor edx, edx
    call loop_child_add
    ZSTR rax, "sleep 0.1; exit 4"
    mov [L(SPAWN_size + 16)], rax
    lea rdi, [L(0)]
    call proc_spawn
    mov edi, eax
    lea rsi, [child_ended]
    xor edx, edx
    call loop_child_add
    ZSTR rax, "sleep 0.3; kill -9 $$"
    mov [L(SPAWN_size + 16)], rax
    lea rdi, [L(0)]
    call proc_spawn
    mov edi, eax
    lea rsi, [child_ended]
    xor edx, edx
    call loop_child_add
    call loop_run
    xor eax, eax
    LEAVE

PRIV got_signal
    push rbx
    lea rbx, [output]
    BFMT rbx, "signal %u", rsi
    pop rbx
    mov edi, 1
    jmp loop_stop
PRIV do_loop_signal                 ; send ourselves SIGTERM; the callback runs instead
    ENTER
    mov edi, 15
    lea rsi, [got_signal]
    xor edx, edx
    call loop_signal_add
    SYSCALL SYS_getpid
    mov edi, eax
    mov esi, 15
    call proc_kill
    call loop_run
    xor eax, eax
    LEAVE

PRIV echo_ready
    ENTER 4096
    xor edi, edi
    lea rsi, [L(0)]
    mov edx, 4096
    call sys_read
    test rax, rax
    jle .end
    mov rdx, rax
    mov edi, 1
    lea rsi, [L(0)]
    call sys_write_all
    LEAVE
.end:
    xor edi, edi
    call loop_fd_del
    xor edi, edi
    call loop_stop
    LEAVE
PRIV do_loop_echo                   ; copy stdin to stdout through the loop
    ENTER
    xor edi, edi
    mov esi, 1
    lea rdx, [echo_ready]
    xor ecx, ecx
    call loop_fd_add
    call loop_run
    LEAVE

PRIV do_oom                         ; more than the address space holds
    sub rsp, 8
    lea rdi, [arena_tmp]
    mov rsi, 1 << 50
    call arena_alloc
    xor eax, eax
    add rsp, 8
    ret
