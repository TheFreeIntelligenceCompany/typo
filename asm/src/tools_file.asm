; read, write and edit (read_tool.rs, edit.rs, tools.rs, file_mutation.rs).
;
; write and edit hold a flock on the file while they change it. Another program may hold it
; for long, so a mutation is a small state machine: it is tried at once and then every
; 20 ms. Calls on the same file run in the order they started.
%include "src/tools.inc"

LOCK_WAIT_MS equ 30000

struc MUT
    .head    resb OPH_size
    .stage   resq 1             ; 0 not opened, 1 waiting for the lock
    .edit    resq 1
    .args    resq 1
    .fd      resq 1
    .regular resq 1
    .created resq 1
    .path    resb STR_size      ; absolute
    .key     resb STR_size      ; real path: the queue
    .name    resb STR_size      ; the path argument
    .started resq 1
endstruc

; a write that was shown for approval: what was there then
struc ASKED
    .path    resb STR_size
    .content resb STR_size
    .exists  resq 1
    .size    resq 1
    .ino     resq 1
    .ctime   resq 1
    .ctime_ns resq 1
endstruc

section .bss
alignb 8
asked:      resb BUF_size
mut_timer:  resq 1

section .text

; aborted: out rax = -E_MSG "Operation aborted"
PRIV aborted
    sub rsp, 8
    ERRF "Operation aborted"
    add rsp, 8
    ret

; has_nul: in rdi, rsi = text    out eax = 1 / 0
PRIV has_nul
    sub rsp, 8
    xor edx, edx
    call str_find_byte
    add rsp, 8
    not rax
    shr rax, 63
    ret

; tool_nul: a program cannot be given text with a NUL byte: it would get the part before it.
; in  rdi, rsi = text       out rax = 0 / -E_MSG
FUNC tool_nul
    sub rsp, 8
    xor edx, edx
    call str_find_byte
    not rax
    sar rax, 63                     ; 0 when there is none, else -1
    jz .out
    ERRF "nul byte found in provided data"
.out:
    add rsp, 8
    ret

; tool_append_size: "12B", "1.5KB" or "2.0MB".  in rdi = BUF*, rsi = bytes
FUNC tool_append_size
    push rbx
    push r12
    sub rsp, 8
    mov rbx, rdi
    mov r12, rsi
    cmp r12, 1024
    jae .kb
    call buf_u64
    mov esi, 'B'
    mov rdi, rbx
    call buf_byte
    jmp .out
.kb:
    cvtsi2sd xmm0, r12
    mov eax, 1024
    cvtsi2sd xmm1, eax
    LSTR r12, rax, "KB"
    cmp rsi, 1024 * 1024
    jb .print
    mov eax, 1024 * 1024
    cvtsi2sd xmm1, eax
    LSTR r12, rax, "MB"
.print:
    divsd xmm0, xmm1
    mov rdi, rbx
    mov esi, 1
    call buf_f64_fixed
    mov rdi, rbx
    mov rsi, r12
    mov edx, 2
    call buf_append
.out:
    add rsp, 8
    pop r12
    pop rbx
    ret

; append_f64: append a number as Rust prints an f64.  in rdi = BUF*, rsi = its bits
PRIV append_f64
    sub rsp, 8
    movq xmm0, rsi
    call buf_f64
    add rsp, 8
    ret

; image_type: does the start of a file say it is an image `read` sends as one? (image.rs)
; in  rdi = bytes, rsi = length (at most the first 4100 count)     out eax = 1 / 0
PRIV image_type
    cmp rsi, 4100
    jbe .sized
    mov esi, 4100
.sized:
    cmp rsi, 4
    jb .no
    mov eax, [rdi]
    mov ecx, eax
    and ecx, 0xffffff
    cmp ecx, 0xffd8ff               ; JPEG, but not JPEG-LS
    jne .png
    cmp byte [rdi + 3], 0xf7
    jne .yes
    jmp .no
.png:
    cmp eax, 0x474e5089
    jne .gif
    cmp rsi, 16
    jb .no
    mov rax, 0x0a1a0a0d474e5089
    cmp [rdi], rax
    jne .no
    mov rax, 0x524448490d000000     ; length 13, "IHDR"
    cmp [rdi + 8], rax
    jne .no
    mov rcx, 8                      ; walk the chunks: an animation is not an image here
.chunk:
    lea rax, [rcx + 8]
    cmp rax, rsi
    ja .no
    cmp dword [rdi + rcx + 4], 0x4c546361   ; acTL
    je .no
    cmp dword [rdi + rcx + 4], 0x54414449   ; IDAT
    je .yes
    mov eax, [rdi + rcx]
    bswap eax
    lea rcx, [rcx + rax + 12]
    cmp rcx, rsi
    jbe .chunk
    jmp .no
.gif:
    cmp eax, 0x38464947             ; GIF8
    jne .webp
    cmp rsi, 6
    jb .no
    cmp word [rdi + 4], "7a"
    je .yes
    cmp word [rdi + 4], "9a"
    je .yes
    jmp .no
.webp:
    cmp eax, 0x46464952             ; RIFF
    jne .bmp
    cmp rsi, 12
    jb .no
    cmp dword [rdi + 8], 0x50424557
    je .yes
    jmp .no
.bmp:
    cmp ax, 0x4d42                  ; BM
    jne .no
    cmp rsi, 26
    jb .no
    mov eax, [rdi + 2]              ; file size
    mov ecx, [rdi + 10]             ; pixel offset
    mov edx, [rdi + 14]             ; header size
    test eax, eax
    jz .sizes_ok
    cmp eax, 26
    jb .no
    cmp ecx, eax
    jae .no
.sizes_ok:
    lea r8, [rdx + 14]
    mov r9d, 0xffffffff
    cmp r8, r9
    cmova r8, r9
    cmp rcx, r8
    jb .no
    mov r8d, 22
    cmp edx, 12
    je .planes
    cmp edx, 40
    jb .no
    cmp edx, 124
    ja .no
    cmp rsi, 30
    jb .no
    mov r8d, 26
.planes:
    cmp word [rdi + r8], 1
    jne .no
    movzx eax, word [rdi + r8 + 2]
    cmp eax, 1
    je .yes
    cmp eax, 4
    je .yes
    cmp eax, 8
    je .yes
    cmp eax, 16
    je .yes
    cmp eax, 24
    je .yes
    cmp eax, 32
    je .yes
.no:
    xor eax, eax
    ret
.yes:
    mov eax, 1
    ret

; tool_read: in rdi = TOOLCALL*, rsi = arguments   out rax = result node or negative
FUNC tool_read
    ENTER 224
    %define v_tool_read_name    L(0)
    %define v_tool_read_nlen    L(8)
    %define v_tool_read_path    L(16)
    %define v_tool_read_plen    L(24)
    %define v_tool_read_raw     L(32)          ; BUF (24)
    %define v_tool_read_utext    L(56)          ; BUF (24)
    %define v_tool_read_out     L(80)          ; BUF (24)
    %define v_tool_read_offset  L(104)
    %define v_tool_read_limit   L(112)         ; node or 0
    %define v_tool_read_lines   L(120)         ; lines of the file
    %define v_tool_read_start_line L(128)      ; f64
    %define v_tool_read_end_line   L(136)      ; f64
    %define v_tool_read_content L(144)
    %define v_tool_read_clen    L(152)
    %define v_tool_read_total_lines L(160)
    %define v_tool_read_bytes   L(168)
    %define v_tool_read_take    L(176)
    %define v_tool_read_error   L(184)
    %define v_tool_read_result  L(192)
    %define v_tool_read_reason  L(200)
    %define v_tool_read_start   L(208)
    mov rbx, rdi
    mov r12, rsi
    lea rdi, [v_tool_read_raw]
    mov esi, 72
    call mem_zero
    JSTR r12, "path"
    mov [v_tool_read_name], rax
    mov [v_tool_read_nlen], rdx
    JGET r12, "limit"
    mov [v_tool_read_limit], rax
    mov rax, __float64__(1.0)
    mov [v_tool_read_offset], rax
    JGET r12, "offset"
    test rax, rax
    jz .offset_known
    mov rdi, rax
    call json_f64
    movsd [v_tool_read_offset], xmm0
.offset_known:
    mov rdi, rbx
    mov rsi, [v_tool_read_name]
    mov rdx, [v_tool_read_nlen]
    call tool_read_path
    test rax, rax
    js .done
    mov [v_tool_read_path], rax
    mov [v_tool_read_plen], rdx
    mov rdi, [v_tool_read_name]
    mov rsi, [v_tool_read_nlen]
    call has_nul
    test eax, eax
    mov edi, EINVAL
    jnz .access_error
    mov rdi, [v_tool_read_path]
    mov rsi, [v_tool_read_plen]
    mov edx, 4
    call file_access
    test rax, rax
    mov rdi, rax
    js .access_error
    mov rdi, [v_tool_read_path]
    mov rsi, [v_tool_read_plen]
    call file_kind
    cmp eax, S_IFDIR
    jne .open
    mov edi, EISDIR
    ZSTR rsi, "read"
    xor edx, edx
    xor ecx, ecx
    call tool_fs_error
    jmp .done
.access_error:
    ZSTR rsi, "access"
    mov rdx, [v_tool_read_path]
    mov rcx, [v_tool_read_plen]
    call tool_fs_error
    jmp .done
.open:
    mov rdi, [v_tool_read_path]
    mov rsi, [v_tool_read_plen]
    mov edx, O_RDONLY
    call tool_open_file
    test rax, rax
    js .open_error
    test edx, edx
    jz .special
    mov r13, rax                    ; fd
    mov edi, eax
    call tool_cred_fd
    test eax, eax
    jnz .credential
    mov edi, r13d
    lea rsi, [v_tool_read_raw]
    mov edx, MAX_FILE
    call fd_read_all
    mov r14, rax
    mov edi, r13d
    call sys_close
    cmp r14, -E_TOOBIG
    je .too_big
    test r14, r14
    js .read_error
    mov rdi, [v_tool_read_raw + BUF.ptr]
    mov rsi, [v_tool_read_raw + BUF.len]
    call image_type
    test eax, eax
    jnz .image
    lea rdi, [v_tool_read_utext]
    mov rsi, [v_tool_read_raw + BUF.ptr]
    mov rdx, [v_tool_read_raw + BUF.len]
    call utf8_lossy
    lea rdi, [v_tool_read_raw]
    call buf_free
    ; count the lines
    mov r13, [v_tool_read_utext + BUF.ptr]
    mov r14, [v_tool_read_utext + BUF.len]
    mov r15d, 1
    xor ecx, ecx
.count:
    cmp rcx, r14
    jae .counted
    cmp byte [r13 + rcx], 10
    sete al
    movzx eax, al
    add r15, rax
    inc rcx
    jmp .count
.counted:
    mov [v_tool_read_lines], r15
    movsd xmm0, [v_tool_read_offset]
    mov rax, __float64__(1.0)
    movq xmm1, rax
    subsd xmm0, xmm1
    xorpd xmm1, xmm1
    maxsd xmm0, xmm1
    movsd [v_tool_read_start_line], xmm0
    cvtsi2sd xmm1, r15
    comisd xmm0, xmm1
    jae .beyond
    movsd [v_tool_read_end_line], xmm1
    cmp qword [v_tool_read_limit], 0
    je .end_known
    mov rdi, [v_tool_read_limit]
    call json_f64
    addsd xmm0, [v_tool_read_start_line]
    cvtsi2sd xmm1, qword [v_tool_read_lines]
    minsd xmm0, xmm1
    movsd [v_tool_read_end_line], xmm0
.end_known:
    cvttsd2si rax, [v_tool_read_start_line]
    mov [v_tool_read_start], rax
    ; JavaScript's slice: fractions are cut, a negative end counts from the end
    movsd xmm0, [v_tool_read_end_line]
    roundsd xmm1, xmm0, 3
    xorpd xmm2, xmm2
    comisd xmm1, xmm2
    jae .end_plain
    cvtsi2sd xmm0, qword [v_tool_read_lines]
    addsd xmm0, xmm1
    maxsd xmm0, xmm2
.end_plain:
    cvttsd2si rcx, xmm0
    test rcx, rcx
    jns .end_positive
    xor ecx, ecx
.end_positive:
    mov rax, [v_tool_read_start]
    cmp rcx, rax
    cmovb rcx, rax
    mov r15, rcx                    ; end
    mov qword [v_tool_read_content], r13
    mov qword [v_tool_read_clen], 0
    mov qword [v_tool_read_total_lines], 0
    cmp rcx, rax
    je .sliced
    ; first: after the newline that ends line start; last: the newline ending line end
    xor r8d, r8d                    ; position
    xor r9d, r9d                    ; newlines seen
    xor r10d, r10d                  ; first
    mov r11, r14                    ; last
.scan:
    cmp r8, r14
    jae .scanned
    cmp byte [r13 + r8], 10
    jne .scan_next
    inc r9
    cmp r9, rax
    jne .not_first
    lea r10, [r8 + 1]
.not_first:
    cmp r9, r15
    jne .scan_next
    cmp r15, [v_tool_read_lines]
    je .scan_next
    mov r11, r8
    jmp .scanned
.scan_next:
    inc r8
    jmp .scan
.scanned:
    sub r11, r10
    add r10, r13
    mov [v_tool_read_content], r10
    mov [v_tool_read_clen], r11
    test r11, r11
    jz .sliced
    mov rax, r15
    sub rax, [v_tool_read_start]
    cmp byte [r10 + r11 - 1], 10
    jne .total
    dec rax
.total:
    mov [v_tool_read_total_lines], rax
.sliced:
    mov rdi, [rbx + TOOLCALL.arena]
    call json_new_obj
    mov [v_tool_read_result], rax
    mov r13, [v_tool_read_content]
    mov r14, [v_tool_read_clen]
    cmp r14, MAX_OUT
    ja .truncate
    cmp qword [v_tool_read_total_lines], MAX_LINES
    ja .truncate
    movsd xmm0, [v_tool_read_end_line]
    cvtsi2sd xmm1, qword [v_tool_read_lines]
    comisd xmm0, xmm1
    jae .whole
    subsd xmm1, xmm0
    movq r15, xmm1                  ; lines left, taken before a call loses xmm1
    lea rdi, [v_tool_read_out]
    mov rsi, r13
    mov rdx, r14
    call buf_append
    lea rdi, [v_tool_read_out]
    LSTR rsi, rdx, 10, 10, "["
    call buf_append
    lea rdi, [v_tool_read_out]
    mov rsi, r15
    call append_f64
    lea rdi, [v_tool_read_out]
    LSTR rsi, rdx, " more lines in file. Use offset="
    call buf_append
    movsd xmm0, [v_tool_read_end_line]
    mov rax, __float64__(1.0)
    movq xmm1, rax
    addsd xmm0, xmm1
    movq rsi, xmm0
    lea rdi, [v_tool_read_out]
    call append_f64
    lea rdi, [v_tool_read_out]
    LSTR rsi, rdx, " to continue.]"
    call buf_append
    jmp .finish_out
.whole:
    mov rsi, r13
    mov rdx, r14
    jmp .finish
.truncate:
    mov qword [v_tool_read_bytes], 0
    mov qword [v_tool_read_take], 0
    xor r8d, r8d                    ; line start
.line:
    cmp r8, r14
    jae .taken
    cmp qword [v_tool_read_take], MAX_LINES
    je .taken
    mov r9, r8
.line_end:
    cmp r9, r14
    jae .line_found
    cmp byte [r13 + r9], 10
    je .line_found
    inc r9
    jmp .line_end
.line_found:
    mov rax, r9
    sub rax, r8
    add rax, [v_tool_read_bytes]
    cmp qword [v_tool_read_take], 0
    setne cl
    movzx ecx, cl
    add rax, rcx
    cmp rax, MAX_OUT
    ja .taken
    mov [v_tool_read_bytes], rax
    inc qword [v_tool_read_take]
    lea r8, [r9 + 1]
    jmp .line
.taken:
    mov qword [v_tool_read_reason], 0          ; bytes
    mov rax, [v_tool_read_take]
    cmp rax, MAX_LINES
    je .by_lines
    cmp rax, [v_tool_read_total_lines]
    jne .details
.by_lines:
    mov qword [v_tool_read_reason], 1
.details:
    mov rdi, [rbx + TOOLCALL.arena]
    call json_new_obj
    mov r15, rax                    ; truncation
    mov rdi, [rbx + TOOLCALL.arena]
    mov rsi, r13
    mov rdx, [v_tool_read_bytes]
    call arena_dup
    JSETS [rbx + TOOLCALL.arena], r15, "content", rax, rdx
    JSETB [rbx + TOOLCALL.arena], r15, "truncated", 1
    LSTR rax, rdx, "lines"
    cmp qword [v_tool_read_reason], 0
    jne .reason_set
    LSTR rax, rdx, "bytes"
.reason_set:
    JSETS [rbx + TOOLCALL.arena], r15, "truncatedBy", rax, rdx
    JSETI [rbx + TOOLCALL.arena], r15, "totalLines", [v_tool_read_total_lines]
    JSETI [rbx + TOOLCALL.arena], r15, "totalBytes", [v_tool_read_clen]
    JSETI [rbx + TOOLCALL.arena], r15, "outputLines", [v_tool_read_take]
    JSETI [rbx + TOOLCALL.arena], r15, "outputBytes", [v_tool_read_bytes]
    JSETB [rbx + TOOLCALL.arena], r15, "lastLinePartial", 0
    xor eax, eax
    cmp qword [v_tool_read_take], 0
    sete al
    mov [v_tool_read_error], rax
    JSETB [rbx + TOOLCALL.arena], r15, "firstLineExceedsLimit", [v_tool_read_error]
    JSETI [rbx + TOOLCALL.arena], r15, "maxLines", MAX_LINES
    JSETI [rbx + TOOLCALL.arena], r15, "maxBytes", MAX_OUT
    mov rdi, [rbx + TOOLCALL.arena]
    call json_new_obj
    mov [v_tool_read_error], rax
    JSETN [rbx + TOOLCALL.arena], [v_tool_read_error], "truncation", r15
    JSETN [rbx + TOOLCALL.arena], [v_tool_read_result], "details", [v_tool_read_error]
    movsd xmm0, [v_tool_read_start_line]
    mov rax, __float64__(1.0)
    movq xmm1, rax
    addsd xmm0, xmm1
    movq r15, xmm0                  ; line number
    cmp qword [v_tool_read_take], 0
    jne .some
    movsd xmm0, [v_tool_read_start_line]
    roundsd xmm1, xmm0, 3
    ucomisd xmm0, xmm1
    jne .fraction
    ; the first line alone is too long
    xor ecx, ecx
.first_len:
    cmp rcx, r14
    jae .first_found
    cmp byte [r13 + rcx], 10
    je .first_found
    inc rcx
    jmp .first_len
.first_found:
    mov r14, rcx
    lea rdi, [v_tool_read_out]
    LSTR rsi, rdx, "[Line "
    call buf_append
    lea rdi, [v_tool_read_out]
    mov rsi, r15
    call append_f64
    lea rdi, [v_tool_read_out]
    LSTR rsi, rdx, " is "
    call buf_append
    lea rdi, [v_tool_read_out]
    mov rsi, r14
    call tool_append_size
    lea rdi, [v_tool_read_out]
    LSTR rsi, rdx, ", exceeds 50.0KB limit. Use bash: sed -n '"
    call buf_append
    lea rdi, [v_tool_read_out]
    mov rsi, r15
    call append_f64
    lea rdi, [v_tool_read_out]
    LSTR rsi, rdx, "p' "
    call buf_append
    lea rdi, [v_tool_read_out]
    mov rsi, [v_tool_read_name]
    mov rdx, [v_tool_read_nlen]
    call buf_append
    lea rdi, [v_tool_read_out]
    LSTR rsi, rdx, " | head -c 51200]"
    call buf_append
    jmp .finish_out
.fraction:
    ERRF 'The "string" argument must be of type string or an instance of Buffer or ArrayBuffer. Received undefined'
    jmp .free
.some:
    lea rdi, [v_tool_read_out]
    mov rsi, r13
    mov rdx, [v_tool_read_bytes]
    call buf_append
    lea rdi, [v_tool_read_out]
    LSTR rsi, rdx, 10, 10, "[Showing lines "
    call buf_append
    lea rdi, [v_tool_read_out]
    mov rsi, r15
    call append_f64
    lea rdi, [v_tool_read_out]
    mov esi, '-'
    call buf_byte
    cvtsi2sd xmm0, qword [v_tool_read_take]
    addsd xmm0, [v_tool_read_start_line]
    movq rsi, xmm0
    lea rdi, [v_tool_read_out]
    call append_f64
    lea rdi, [v_tool_read_out]
    LSTR rsi, rdx, " of "
    call buf_append
    lea rdi, [v_tool_read_out]
    mov rsi, [v_tool_read_lines]
    call buf_u64
    cmp qword [v_tool_read_reason], 0
    jne .no_extra
    lea rdi, [v_tool_read_out]
    LSTR rsi, rdx, " (50.0KB limit)"
    call buf_append
.no_extra:
    lea rdi, [v_tool_read_out]
    LSTR rsi, rdx, ". Use offset="
    call buf_append
    cvtsi2sd xmm0, qword [v_tool_read_take]
    movq xmm1, r15
    addsd xmm0, xmm1
    movq rsi, xmm0
    lea rdi, [v_tool_read_out]
    call append_f64
    lea rdi, [v_tool_read_out]
    LSTR rsi, rdx, " to continue.]"
    call buf_append
.finish_out:
    mov rsi, [v_tool_read_out + BUF.ptr]
    mov rdx, [v_tool_read_out + BUF.len]
.finish:
    mov rdi, [rbx + TOOLCALL.arena]
    call tool_text_result
    JGET rax, "content"
    JSETN [rbx + TOOLCALL.arena], [v_tool_read_result], "content", rax
    mov rax, [v_tool_read_result]
    jmp .free
.beyond:
    lea rdi, [v_tool_read_out]
    LSTR rsi, rdx, "Offset "
    call buf_append
    lea rdi, [v_tool_read_out]
    mov rsi, [v_tool_read_offset]
    call append_f64
    mov rax, [v_tool_read_out + BUF.ptr]
    mov rdx, [v_tool_read_out + BUF.len]
    ERRF "%s is beyond end of file (%u lines total)", rax, rdx, qword [v_tool_read_lines]
    jmp .free
.image:
    ; media.asm (wave 3) makes the block; until it does, say so
    mov rdi, [rbx + TOOLCALL.arena]
    mov rsi, [v_tool_read_path]
    mov rdx, [v_tool_read_plen]
    mov rcx, [rbx + TOOLCALL.model]
    call media_image_block
    test rax, rax
    jle .no_images
    mov r13, rax
    mov rdi, [rbx + TOOLCALL.arena]
    call json_new_arr
    mov r14, rax
    mov rdi, rax
    mov rsi, r13
    call json_push
    mov rdi, [rbx + TOOLCALL.arena]
    call json_new_obj
    mov [v_tool_read_result], rax
    JSETN [rbx + TOOLCALL.arena], [v_tool_read_result], "content", r14
    mov rax, [v_tool_read_result]
    jmp .free
.no_images:
    ERRF "Cannot read %s: it is an image, and reading images is not implemented in the assembly build yet.", qword [v_tool_read_name], qword [v_tool_read_nlen]
    jmp .free
.open_error:
    mov rdi, rax
    ZSTR rsi, "open"
    mov rdx, [v_tool_read_path]
    mov rcx, [v_tool_read_plen]
    call tool_fs_error
    jmp .free
.special:
    ERRF "Cannot read %s: not a regular file (a pipe or device).", qword [v_tool_read_name], qword [v_tool_read_nlen]
    jmp .free
.credential:
    mov edi, r13d
    call sys_close
    ERRF "Blocked by hard safety floor: direct access to a credential file"
    jmp .free
.too_big:
    ERRF "Cannot read %s: it is larger than 100 MiB. Use bash (head, sed or rg) to read part of it.", qword [v_tool_read_name], qword [v_tool_read_nlen]
    jmp .free
.read_error:
    mov rdi, r14
    ZSTR rsi, "read"
    xor edx, edx
    xor ecx, ecx
    call tool_fs_error
.free:
    mov r13, rax
    lea rdi, [v_tool_read_raw]
    call buf_free
    lea rdi, [v_tool_read_utext]
    call buf_free
    lea rdi, [v_tool_read_out]
    call buf_free
    mov rax, r13
.done:
    LEAVE

; ---------------------------------------------------------------------------
; Writing
; ---------------------------------------------------------------------------

; tool_unmark: a lone UTF-16 surrogate, which the JSON parser holds as a mark, becomes
; U+FFFD as it does in any file Node or the Rust version writes.
; in  rdi = ARENA*, rsi, rdx = text     out rax, rdx = text (the same when unmarked)
FUNC tool_unmark
    ENTER 32
    mov r12, rsi
    mov r13, rdx
    mov r15, rdi
    mov rdi, rsi
    mov rsi, rdx
    LSTR rdx, rcx, 0xEF, 0xB7, 0x90
    call str_find
    test rax, rax
    jns .marked
    mov rax, r12
    mov rdx, r13
    LEAVE
.marked:
    xor eax, eax
    mov [L(0)], rax
    mov [L(8)], rax
    mov [L(16)], rax
    lea r14, [r12 + r13]            ; end
.next:
    cmp r12, r14
    jae .done
    call .marker
    test eax, eax
    jnz .is_mark
    lea rdi, [L(0)]
    movzx esi, byte [r12]
    call buf_byte
    inc r12
    jmp .next
.is_mark:
    cmp eax, '0'
    jne .surrogate
    lea rdi, [L(0)]
    mov rsi, r12
    mov edx, 3
    call buf_append
    add r12, 4
    jmp .next
.surrogate:
    mov r13d, eax                   ; 'h' or 'l'
    mov ebx, edx                    ; the unit
    add r12, 8
    cmp r13d, 'h'
    jne .lone
    call .marker
    cmp eax, 'l'
    jne .lone
    add r12, 8
    sub ebx, 0xD800
    shl ebx, 10
    lea ebx, [rbx + rdx - 0xDC00 + 0x10000]
    lea rdi, [L(0)]
    mov esi, ebx
    call buf_char
    jmp .next
.lone:
    lea rdi, [L(0)]
    mov esi, 0xFFFD
    call buf_char
    jmp .next
.done:
    mov rdi, r15
    lea rsi, [L(0)]
    call buf_dup
    mov r12, rax
    mov r13, rdx
    lea rdi, [L(0)]
    call buf_free
    mov rax, r12
    mov rdx, r13
    LEAVE
; .marker: a mark at r12?  out eax = 0, '0', 'h' or 'l'; edx = the unit
.marker:
    xor eax, eax
    lea rcx, [r12 + 4]
    cmp rcx, r14
    ja .m_none
    cmp word [r12], 0xB7EF
    jne .m_none
    cmp byte [r12 + 2], 0x90
    jne .m_none
    movzx eax, byte [r12 + 3]
    cmp eax, '0'
    je .m_done
    cmp eax, 'h'
    je .m_unit
    cmp eax, 'l'
    jne .m_bad
.m_unit:
    lea rcx, [r12 + 8]
    cmp rcx, r14
    ja .m_bad
    push rax
    xor r8d, r8d
    mov r9d, 4
.m_hex:
    movzx edi, byte [r12 + r9]
    call hex_value
    shl r8d, 4
    or r8d, eax
    inc r9d
    cmp r9d, 8
    jb .m_hex
    mov edx, r8d
    pop rax
.m_done:
    ret
.m_bad:
    xor eax, eax
.m_none:
    ret

; write_contents: overwrite an open file. A regular file (truncate) is written in place,
; which keeps links, locks and permissions: the space is reserved first and the old bytes
; are kept to put back when the write still fails. Pipes and devices are only written to.
; in  edi = fd, rsi, rdx = prefix, rcx, r8 = contents, r9d = 1 to truncate
; out rax = 0 or -E_MSG
PRIV write_contents
    ENTER 240
    %define v_write_contents_prefix  L(0)
    %define v_write_contents_prefix_len L(8)
    %define v_write_contents_body    L(16)
    %define v_write_contents_body_len L(24)
    %define v_write_contents_old_len L(32)
    %define v_write_contents_kept    L(40)          ; BUF
    %define v_write_contents_length  L(64)
    %define v_write_contents_st      L(80)          ; STAT
    mov ebx, edi
    mov r12d, r9d
    mov [v_write_contents_prefix], rsi
    mov [v_write_contents_prefix_len], rdx
    mov [v_write_contents_body], rcx
    mov [v_write_contents_body_len], r8
    add rdx, r8
    mov [v_write_contents_length], rdx
    xor eax, eax
    mov [v_write_contents_kept], rax
    mov [v_write_contents_kept + 8], rax
    mov [v_write_contents_kept + 16], rax
    xor r13d, r13d                  ; old bytes are kept
    test r12d, r12d
    jz .write
    mov edi, ebx
    lea rsi, [v_write_contents_st]
    SYSCALL SYS_fstat
    test rax, rax
    mov rdi, rax
    ZSTR rsi, "fstat"
    js .fail
    mov rax, [v_write_contents_st + STAT.size]
    mov [v_write_contents_old_len], rax
    cmp rax, [v_write_contents_length]
    cmova rax, [v_write_contents_length]
    mov r14, rax                    ; bytes to keep
    mov edi, ebx
    xor esi, esi
    xor edx, edx
    SYSCALL SYS_lseek
    lea rdi, [v_write_contents_kept]
    lea rsi, [r14 + 1]
    call buf_reserve
    mov r15, rax
.keep:
    mov rax, [v_write_contents_kept + BUF.len]
    cmp rax, r14
    jae .kept_all
    mov edi, ebx
    lea rsi, [r15 + rax]
    mov rdx, r14
    sub rdx, rax
    call sys_read
    test rax, rax
    js .rewind
    jz .kept_all
    add [v_write_contents_kept + BUF.len], rax
    jmp .keep
.kept_all:
    mov r13d, 1
.rewind:
    mov edi, ebx
    xor esi, esi
    xor edx, edx
    SYSCALL SYS_lseek
    cmp qword [v_write_contents_length], 0
    je .write
.reserve:
    mov edi, ebx
    xor esi, esi
    xor edx, edx
    mov r10, [v_write_contents_length]
    SYSCALL SYS_fallocate
    cmp rax, -EINTR
    je .reserve
    cmp rax, -ENOSPC
    je .no_space
    cmp rax, -EDQUOT
    je .no_space
    cmp rax, -EFBIG
    je .no_space
    cmp rax, -EIO
    je .no_space
.write:
    mov edi, ebx
    mov rsi, [v_write_contents_prefix]
    mov rdx, [v_write_contents_prefix_len]
    call sys_write_all
    test rax, rax
    js .write_failed
    mov edi, ebx
    mov rsi, [v_write_contents_body]
    mov rdx, [v_write_contents_body_len]
    call sys_write_all
    test rax, rax
    js .write_failed
    test r12d, r12d
    jz .fine
    mov edi, ebx
    mov rsi, [v_write_contents_length]
    SYSCALL SYS_ftruncate
    test rax, rax
    mov rdi, rax
    ZSTR rsi, "ftruncate"
    js .fail
.fine:
    xor r15d, r15d
    jmp .free
.no_space:
    mov r14, rax
    mov edi, ebx
    mov rsi, [v_write_contents_old_len]
    SYSCALL SYS_ftruncate
    mov rdi, r14
    ZSTR rsi, "write"
    jmp .fail
.write_failed:
    mov r14, rax
    test r13d, r13d
    jz .write_report
    mov edi, ebx
    xor esi, esi
    xor edx, edx
    SYSCALL SYS_lseek
    mov edi, ebx
    mov rsi, [v_write_contents_kept + BUF.ptr]
    mov rdx, [v_write_contents_kept + BUF.len]
    call sys_write_all
    mov edi, ebx
    mov rsi, [v_write_contents_old_len]
    SYSCALL SYS_ftruncate
.write_report:
    mov rdi, r14
    ZSTR rsi, "write"
.fail:
    xor edx, edx
    xor ecx, ecx
    call tool_fs_error
    mov r15, rax
.free:
    lea rdi, [v_write_contents_kept]
    call buf_free
    mov rax, r15
    LEAVE

; stamp: what a file looks like now.  in rdi, rsi = path, rdx = ASKED* (fields filled)
PRIV stamp
    push rbx
    sub rsp, STAT_size
    mov rbx, rdx
    mov rdx, rsp
    call file_stat
    xor ecx, ecx
    test rax, rax
    js .none
    mov rax, [rsp + STAT.size]
    mov [rbx + ASKED.size], rax
    mov rax, [rsp + STAT.ino]
    mov [rbx + ASKED.ino], rax
    mov rax, [rsp + STAT.ctime]     ; cannot be set back, unlike the modification time
    mov [rbx + ASKED.ctime], rax
    mov rax, [rsp + STAT.ctime_ns]
    mov [rbx + ASKED.ctime_ns], rax
    mov ecx, 1
    jmp .out
.none:
    xor eax, eax
    mov [rbx + ASKED.size], rax
    mov [rbx + ASKED.ino], rax
    mov [rbx + ASKED.ctime], rax
    mov [rbx + ASKED.ctime_ns], rax
.out:
    mov [rbx + ASKED.exists], rcx
    add rsp, STAT_size
    pop rbx
    ret

; take_asked: find and forget the record of a write that was shown for approval.
; in  rdi, rsi = path, rdx, rcx = content, r8 = ASKED* to fill
; out eax = 1 when there was one
PRIV take_asked
    ENTER 16
    mov r12, rdi
    mov r13, rsi
    mov r14, rdx
    mov r15, rcx
    mov [L(0)], r8
    xor ebx, ebx
.next:
    cmp rbx, [asked + BUF.len]
    jae .none
    mov rax, [asked + BUF.ptr]
    mov rdi, [rax + rbx + ASKED.path + STR.ptr]
    mov rsi, [rax + rbx + ASKED.path + STR.len]
    mov rdx, r12
    mov rcx, r13
    call str_eq
    test eax, eax
    jz .step
    mov rax, [asked + BUF.ptr]
    mov rdi, [rax + rbx + ASKED.content + STR.ptr]
    mov rsi, [rax + rbx + ASKED.content + STR.len]
    mov rdx, r14
    mov rcx, r15
    call str_eq
    test eax, eax
    jnz .found
.step:
    add rbx, ASKED_size
    jmp .next
.found:
    mov rsi, [asked + BUF.ptr]
    add rsi, rbx
    mov rdi, [L(0)]
    mov edx, ASKED_size
    call mem_copy
    mov rax, [L(0)]
    mov rdi, [rax + ASKED.path + STR.ptr]
    mov rsi, [rax + ASKED.path + STR.len]
    inc rsi
    call mem_unmap
    mov rax, [L(0)]
    mov rdi, [rax + ASKED.content + STR.ptr]
    mov rsi, [rax + ASKED.content + STR.len]
    inc rsi
    call mem_unmap
    ; close the gap
    mov rdi, [asked + BUF.ptr]
    add rdi, rbx
    lea rsi, [rdi + ASKED_size]
    mov rdx, [asked + BUF.len]
    sub rdx, rbx
    sub rdx, ASKED_size
    call mem_move
    sub qword [asked + BUF.len], ASKED_size
    mov eax, 1
    LEAVE
.none:
    xor eax, eax
    LEAVE

; keep: a copy that lives until take_asked.  in rdi, rsi = text   out rax = copy
PRIV keep
    push rbx
    push r12
    push r13
    mov r12, rdi
    mov r13, rsi
    lea rdi, [rsi + 1]
    call mem_map
    mov rbx, rax
    mov rdi, rax
    mov rsi, r12
    mov rdx, r13
    call mem_copy
    mov rax, rbx
    pop r13
    pop r12
    pop rbx
    ret

; holds: does the file at a path now hold exactly this text? Only an ordinary file of at
; most 64 MiB is read.  in rdi, rsi = path, rdx, rcx = text    out eax = 1 / 0
PRIV holds
    ENTER 16
    mov r12, rdi
    mov r13, rsi
    mov r14, rdx
    mov r15, rcx
    call file_kind
    cmp eax, S_IFREG
    jne .no
    lea rdi, [arena_tmp]
    call arena_mark
    mov [L(0)], rax
    mov [L(8)], rdx
    lea rdi, [arena_tmp]
    mov rsi, r12
    mov rdx, r13
    mov ecx, 64 * 1024 * 1024
    call file_read
    xor ebx, ebx
    test rax, rax
    js .release
    mov rdi, rax
    mov rsi, rdx
    mov rdx, r14
    mov rcx, r15
    call str_eq
    mov ebx, eax
.release:
    lea rdi, [arena_tmp]
    mov rsi, [L(0)]
    mov rdx, [L(8)]
    call arena_release
    mov eax, ebx
    LEAVE
.no:
    xor eax, eax
    LEAVE

; queue_key: what calls on one file share: its real path; a missing file or a non-folder
; in the way leaves the path as it is.
; in  rdi = MUT*    out rax = 0 or -E_MSG
PRIV queue_key
    push rbx
    mov rbx, rdi
    mov rax, [rbx + MUT.head + OPH.call]
    mov rdi, [rax + TOOLCALL.arena]
    mov rsi, [rbx + MUT.path + STR.ptr]
    mov rdx, [rbx + MUT.path + STR.len]
    call path_canonical
    test rax, rax
    jns .have
    cmp rax, -ENOENT
    je .same
    cmp rax, -ENOTDIR
    je .same
    mov rdi, rax
    ZSTR rsi, "lstat"
    mov rdx, [rbx + MUT.path + STR.ptr]
    mov rcx, [rbx + MUT.path + STR.len]
    call tool_fs_error
    pop rbx
    ret
.same:
    mov rax, [rbx + MUT.path + STR.ptr]
    mov rdx, [rbx + MUT.path + STR.len]
.have:
    mov [rbx + MUT.key + STR.ptr], rax
    mov [rbx + MUT.key + STR.len], rdx
    xor eax, eax
    pop rbx
    ret

; open_write: the steps of `write` up to the lock.  in rdi = MUT*   out rax = 0 / -E_MSG
PRIV open_write
    ENTER STAT_size + ASKED_size + 32
    %define v_open_write_st     L(0)
    %define v_open_write_was    L(STAT_size)
    %define v_open_write_now    L(STAT_size + ASKED_size)
    mov rbx, rdi
    mov r12, [rbx + MUT.path + STR.ptr]
    mov r13, [rbx + MUT.path + STR.len]
    JSTR [rbx + MUT.args], "content"
    mov r14, rax
    mov r15, rdx
    mov rdi, r12
    mov rsi, r13
    mov rdx, rax
    mov rcx, r15
    lea r8, [v_open_write_was]
    call take_asked
    test eax, eax
    jz .mkdir
    ; the user allowed replacing what they were shown, not what is there by now
    mov rax, [v_open_write_was + ASKED.size]
    mov [v_open_write_now], rax
    mov rdi, r12
    mov rsi, r13
    sub rsp, ASKED_size + 8
    mov rdx, rsp
    call stamp
    mov rax, [rsp + ASKED.exists]
    xor rax, [v_open_write_was + ASKED.exists]
    mov rcx, [rsp + ASKED.size]
    xor rcx, [v_open_write_was + ASKED.size]
    or rax, rcx
    mov rcx, [rsp + ASKED.ino]
    xor rcx, [v_open_write_was + ASKED.ino]
    or rax, rcx
    mov rcx, [rsp + ASKED.ctime]
    xor rcx, [v_open_write_was + ASKED.ctime]
    or rax, rcx
    mov rcx, [rsp + ASKED.ctime_ns]
    xor rcx, [v_open_write_was + ASKED.ctime_ns]
    or rax, rcx
    lea rsp, [rsp + ASKED_size + 8] ; keeps the flags
    jz .mkdir
    mov rdi, r12
    mov rsi, r13
    mov rdx, r14
    mov rcx, r15
    call holds
    test eax, eax
    jnz .mkdir
    ERRF "Did not write %s: it changed after the user was asked about this write. Read it again, then write from what it contains now.", qword [rbx + MUT.name + STR.ptr], qword [rbx + MUT.name + STR.len]
    LEAVE
.mkdir:
    mov rdi, r12
    mov rsi, r13
    call path_dir
    test rdx, rdx
    jz .made
    mov r14, rax
    mov r15, rdx
    mov rdi, rax
    mov rsi, rdx
    mov edx, 0o777
    call dir_make_all
    test rax, rax
    jns .made
    mov rdi, rax
    ZSTR rsi, "mkdir"
    mov rdx, r14
    mov rcx, r15
    call tool_fs_error
    LEAVE
.made:
    cmp qword [rbx + MUT.head + OPH.cancel], 0
    jne .cancelled
    mov rdi, r12
    mov rsi, r13
    call file_exists
    xor eax, 1
    mov [rbx + MUT.created], rax
    ; a pipe nobody reads would hold the open for ever
    xor r14d, r14d                  ; pipe
    mov r15d, O_CREAT | O_WRONLY    ; readable when it can be, to put old content back
    mov rdi, r12
    mov rsi, r13
    call file_kind
    cmp eax, S_IFIFO
    jne .not_pipe
    mov r14d, 1
    or r15d, O_NONBLOCK
.not_pipe:
    cmp eax, S_IFREG
    jne .open
    mov rdi, r12
    mov rsi, r13
    mov edx, r15d
    xor edx, O_WRONLY ^ O_RDWR
    mov ecx, 0o666
    call sys_open
    test rax, rax
    jns .opened
.open:
    mov rdi, r12
    mov rsi, r13
    mov edx, r15d
    mov ecx, 0o666
    call sys_open
    test rax, rax
    jns .opened
    test r14d, r14d
    jz .open_error
    cmp rax, -ENXIO
    jne .open_error
    ERRF "Could not write %s: it is a named pipe and nothing is reading it. Start the reader first, or write to a regular file.", qword [rbx + MUT.name + STR.ptr], qword [rbx + MUT.name + STR.len]
    LEAVE
.open_error:
    mov r14, rax
    cmp rax, -EACCES
    jne .report
    mov rdi, r12
    mov rsi, r13
    call file_kind
    cmp eax, S_IFDIR
    jne .report
    mov r14, -EISDIR
.report:
    mov rdi, r14
    ZSTR rsi, "open"
    mov rdx, r12
    mov rcx, r13
    call tool_fs_error
    LEAVE
.opened:
    mov [rbx + MUT.fd], rax
    test r14d, r14d
    jz .stat
    ; with a reader there, writing waits for it
    mov edi, eax
    mov esi, F_SETFL
    mov edx, O_WRONLY
    SYSCALL SYS_fcntl
.stat:
    mov rdi, [rbx + MUT.fd]
    lea rsi, [v_open_write_st]
    SYSCALL SYS_fstat
    test rax, rax
    js .stat_error
    mov eax, [v_open_write_st + STAT.mode]
    and eax, S_IFMT
    cmp eax, S_IFREG
    sete al
    movzx eax, al
    mov [rbx + MUT.regular], rax
    test eax, eax
    jz .fine
    mov edi, [rbx + MUT.fd]
    call tool_cred_fd
    test eax, eax
    jnz .credential
.fine:
    xor eax, eax
    LEAVE
.credential:
    ERRF "Blocked by hard safety floor: direct access to a credential file"
    LEAVE
.stat_error:
    mov rdi, rax
    ZSTR rsi, "fstat"
    xor edx, edx
    xor ecx, ecx
    call tool_fs_error
    LEAVE
.cancelled:
    call aborted
    LEAVE

; open_edit: the steps of `edit` up to the lock.  in rdi = MUT*    out rax = 0 / -E_MSG
PRIV open_edit
    ENTER STAT_size
    mov rbx, rdi
    mov r12, [rbx + MUT.path + STR.ptr]
    mov r13, [rbx + MUT.path + STR.len]
    mov r14, [rbx + MUT.name + STR.ptr]
    mov r15, [rbx + MUT.name + STR.len]
    mov rdi, r12
    mov rsi, r13
    mov edx, 6
    call file_access
    test rax, rax
    js .access
    mov rdi, r12
    mov rsi, r13
    call file_kind
    cmp eax, S_IFDIR
    je .folder
    mov rdi, r12
    mov rsi, r13
    mov edx, O_RDWR
    call tool_open_file
    test rax, rax
    js .open_error
    test edx, edx
    jz .special
    mov [rbx + MUT.fd], rax
    mov qword [rbx + MUT.regular], 1
    mov edi, eax
    call tool_cred_fd
    test eax, eax
    jnz .credential
    mov rdi, [rbx + MUT.fd]
    lea rsi, [L(0)]
    SYSCALL SYS_fstat
    test rax, rax
    js .open_error
    cmp qword [L(0) + STAT.size], MAX_FILE
    ja .large
    xor eax, eax
    LEAVE
.access:
    mov r13, rax
    ZSTR rsi, "x"
    xor edx, edx
    xor ecx, ecx
    mov rdi, r13
    call tool_fs_error              ; "CODE: words, x": only the code is used
    cmp rax, -E_MSG
    jne .access_other
    mov rdi, rax
    call err_text
    mov r13, rax
    mov rdi, rax
    mov rsi, rdx
    mov edx, ':'
    call str_find_byte
    mov r12, rax
    ERRF "Could not edit file: %s. Error code: %s.", r14, r15, r13, r12
    LEAVE
.access_other:
    mov rdi, rax
    call err_text
    ERRF "Could not edit file: %s. %s.", r14, r15, rax, rdx
    LEAVE
.folder:
    mov edi, EISDIR
    ZSTR rsi, "read"
    xor edx, edx
    xor ecx, ecx
    call tool_fs_error
    LEAVE
.open_error:
    mov rdi, rax
    ZSTR rsi, "open"
    mov rdx, r12
    mov rcx, r13
    call tool_fs_error
    LEAVE
.special:
    ERRF "Could not edit file: %s. It is not a regular file (a pipe or device).", r14, r15
    LEAVE
.credential:
    ERRF "Blocked by hard safety floor: direct access to a credential file"
    LEAVE
.large:
    ERRF "Could not edit file: %s. It is larger than 100 MiB. Use bash (sed or a short script) to change it.", r14, r15
    LEAVE

; finish_write: the locked part of `write`.  in rdi = MUT*    out rax = node or negative
PRIV finish_write
    ENTER 48
    mov rbx, rdi
    mov r12, [rbx + MUT.head + OPH.call]
    cmp qword [rbx + MUT.created], 0
    jne .write                      ; stopping now would leave the new file empty
    cmp qword [rbx + MUT.head + OPH.cancel], 0
    jne .cancelled
.write:
    JSTR [rbx + MUT.args], "content"
    mov rsi, rax
    mov rdi, [r12 + TOOLCALL.arena]
    call tool_unmark
    mov rcx, rax
    mov r8, rdx
    mov edi, [rbx + MUT.fd]
    xor esi, esi
    xor edx, edx
    mov r9, [rbx + MUT.regular]
    call write_contents
    test rax, rax
    js .done
    cmp qword [rbx + MUT.head + OPH.cancel], 0
    jne .cancelled
    xor eax, eax
    mov [L(0)], rax
    mov [L(8)], rax
    mov [L(16)], rax
    lea rdi, [L(0)]
    LSTR rsi, rdx, "Successfully wrote to "
    call buf_append
    lea rdi, [L(0)]
    mov rsi, [rbx + MUT.name + STR.ptr]
    mov rdx, [rbx + MUT.name + STR.len]
    call buf_append
    mov rdi, [r12 + TOOLCALL.arena]
    mov rsi, [L(0)]
    mov rdx, [L(8)]
    call tool_text_result
    mov r13, rax
    lea rdi, [L(0)]
    call buf_free
    mov rax, r13
.done:
    LEAVE
.cancelled:
    call aborted
    LEAVE

; read_edits: the edits of the arguments as rows of {old, new} with LF line ends.
; in  rdi = ARENA*, rsi = arguments     out rax = rows, rdx = count; or rax = -E_MSG
PRIV read_edits
    ENTER 32
    mov rbx, rdi
    JGET rsi, "edits"
    mov r12, rax
    mov rdi, rax
    call json_len
    test rax, rax
    jz .empty
    mov r13, rax                    ; count
    mov rdi, rbx
    imul rsi, rax, 2 * STR_size
    call arena_alloc
    mov r14, rax
    mov r15, rax
    mov rdi, r12
    call json_first
    mov r12, rax
.next:
    test r12, r12
    jz .done
    JSTR r12, "oldText"
    test rax, rax
    jz .shape
    mov rsi, rax
    mov rdi, rbx
    call tool_lf
    mov [r15], rax
    mov [r15 + 8], rdx
    JSTR r12, "newText"
    test rax, rax
    jz .shape
    mov rsi, rax
    mov rdi, rbx
    call tool_unmark
    mov rsi, rax
    mov rdi, rbx
    call tool_lf
    mov [r15 + 16], rax
    mov [r15 + 24], rdx
    add r15, 2 * STR_size
    mov r12, [r12 + JN.next]
    jmp .next
.done:
    mov rax, r14
    mov rdx, r13
    LEAVE
.empty:
    ERRF "Edit tool input is invalid. edits must contain at least one replacement."
    LEAVE
.shape:
    ERRF "Each edit must supply oldText and newText strings"
    LEAVE

; finish_edit: the locked part of `edit`.  in rdi = MUT*    out rax = node or negative
PRIV finish_edit
    ENTER 128
    %define v_finish_edit_raw    L(0)            ; BUF
    %define v_finish_edit_utext   L(24)
    %define v_finish_edit_tlen   L(32)
    %define v_finish_edit_old    L(40)
    %define v_finish_edit_olen   L(48)
    %define v_finish_edit_new    L(56)
    %define v_finish_edit_nlen   L(64)
    %define v_finish_edit_bom    L(72)           ; 0 or 3
    %define v_finish_edit_result L(80)
    %define v_finish_edit_rows   L(88)
    %define v_finish_edit_count  L(96)
    mov rbx, rdi
    mov r12, [rbx + MUT.head + OPH.call]
    mov r13, [r12 + TOOLCALL.arena]
    xor eax, eax
    mov [v_finish_edit_raw], rax
    mov [v_finish_edit_raw + 8], rax
    mov [v_finish_edit_raw + 16], rax
    cmp qword [rbx + MUT.head + OPH.cancel], 0
    jne .cancelled
    mov rdi, r13
    mov rsi, [rbx + MUT.args]
    call read_edits
    test rax, rax
    js .done
    mov [v_finish_edit_rows], rax
    mov [v_finish_edit_count], rdx
    mov edi, [rbx + MUT.fd]
    lea rsi, [v_finish_edit_raw]
    xor edx, edx
    call fd_read_all
    test rax, rax
    js .read_error
    cmp qword [rbx + MUT.head + OPH.cancel], 0
    jne .cancelled
    ; writing back a lossy decoding would replace every unrecognised byte
    mov rdi, [v_finish_edit_raw + BUF.ptr]
    mov rsi, [v_finish_edit_raw + BUF.len]
    test rsi, rsi
    jz .valid
    call utf8_check
    cmp rax, [v_finish_edit_raw + BUF.len]
    jne .binary
.valid:
    mov rax, [v_finish_edit_raw + BUF.ptr]
    mov rdx, [v_finish_edit_raw + BUF.len]
    mov qword [v_finish_edit_bom], 0
    cmp rdx, 3
    jb .bom_known
    cmp word [rax], 0xBBEF
    jne .bom_known
    cmp byte [rax + 2], 0xBF
    jne .bom_known
    mov qword [v_finish_edit_bom], 3
    add rax, 3
    sub rdx, 3
.bom_known:
    mov [v_finish_edit_utext], rax
    mov [v_finish_edit_tlen], rdx
    mov rdi, r13
    mov rsi, rax
    call tool_lf
    mov [v_finish_edit_old], rax
    mov [v_finish_edit_olen], rdx
    mov rdi, r13
    mov rsi, rax
    mov rdx, [v_finish_edit_olen]
    mov rcx, [v_finish_edit_rows]
    mov r8, [v_finish_edit_count]
    lea r9, [rbx + MUT.name]
    call tool_edit_apply
    test rax, rax
    js .done
    mov [v_finish_edit_new], rax
    mov [v_finish_edit_nlen], rdx
    mov rdi, r13
    mov rsi, [v_finish_edit_utext]
    mov rdx, [v_finish_edit_tlen]
    mov rcx, [v_finish_edit_old]
    mov r8, [v_finish_edit_olen]
    mov r9, [v_finish_edit_new]
    push qword [v_finish_edit_nlen]
    push qword [v_finish_edit_nlen]
    call tool_restore_endings
    add rsp, 16
    mov r14, rax
    mov r15, rdx
    cmp qword [rbx + MUT.head + OPH.cancel], 0
    jne .cancelled
    mov edi, [rbx + MUT.fd]
    xor esi, esi
    xor edx, edx
    SYSCALL SYS_lseek
    mov edi, [rbx + MUT.fd]
    mov rsi, [v_finish_edit_raw + BUF.ptr]
    mov rdx, [v_finish_edit_bom]
    mov rcx, r14
    mov r8, r15
    mov r9d, 1
    call write_contents
    test rax, rax
    js .done
    cmp qword [rbx + MUT.head + OPH.cancel], 0
    jne .cancelled
    xor eax, eax
    mov [v_finish_edit_raw + BUF.len], rax
    lea rdi, [v_finish_edit_raw]
    LSTR rsi, rdx, "Successfully replaced "
    call buf_append
    lea rdi, [v_finish_edit_raw]
    mov rsi, [v_finish_edit_count]
    call buf_u64
    lea rdi, [v_finish_edit_raw]
    LSTR rsi, rdx, " block(s) in "
    call buf_append
    lea rdi, [v_finish_edit_raw]
    mov rsi, [rbx + MUT.name + STR.ptr]
    mov rdx, [rbx + MUT.name + STR.len]
    call buf_append
    lea rdi, [v_finish_edit_raw]
    mov esi, '.'
    call buf_byte
    mov rdi, r13
    mov rsi, [v_finish_edit_raw + BUF.ptr]
    mov rdx, [v_finish_edit_raw + BUF.len]
    call tool_text_result
    mov [v_finish_edit_result], rax
    mov rdi, r13
    lea rsi, [rbx + MUT.name]
    mov rdx, [v_finish_edit_old]
    mov rcx, [v_finish_edit_olen]
    mov r8, [v_finish_edit_new]
    mov r9, [v_finish_edit_nlen]
    call tool_edit_details
    mov r14, rax
    JSETN r13, [v_finish_edit_result], "details", r14
    mov rax, [v_finish_edit_result]
.done:
    mov r14, rax
    lea rdi, [v_finish_edit_raw]
    call buf_free
    mov rax, r14
    LEAVE
.cancelled:
    call aborted
    jmp .done
.binary:
    ERRF "Could not edit file: %s. The file is not valid UTF-8 text.", qword [rbx + MUT.name + STR.ptr], qword [rbx + MUT.name + STR.len]
    jmp .done
.read_error:
    mov rdi, rax
    ZSTR rsi, "read"
    xor edx, edx
    xor ecx, ecx
    call tool_fs_error
    jmp .done

; queued: must an earlier mutation of the same file end first?  in rdi = MUT*  out eax
PRIV queued
    push rbx
    push r12
    push r13
    mov r12, rdi
    ; walk the calls started before this one
    call tool_first_op
    mov rbx, rax
.next:
    test rbx, rbx
    jz .no
    cmp rbx, r12
    je .no
    cmp qword [rbx + OPH.kind], OP_MUTATE
    jne .step
    mov rdi, [rbx + MUT.key + STR.ptr]
    mov rsi, [rbx + MUT.key + STR.len]
    mov rdx, [r12 + MUT.key + STR.ptr]
    mov rcx, [r12 + MUT.key + STR.len]
    call str_eq
    test eax, eax
    jnz .out
.step:
    mov rbx, [rbx + OPH.next]
    jmp .next
.no:
    xor eax, eax
.out:
    pop r13
    pop r12
    pop rbx
    ret

; advance: take a mutation as far as it can go.
; in  rdi = MUT*    out eax = 1 when it ended (and its result was given), 0 while it waits
PRIV advance
    ENTER 16
    mov rbx, rdi
    call queued
    test eax, eax
    jnz .wait
    cmp qword [rbx + MUT.stage], 0
    jne .lock
    cmp qword [rbx + MUT.head + OPH.cancel], 0
    jne .cancelled
    mov rdi, rbx
    cmp qword [rbx + MUT.edit], 0
    je .write
    call open_edit
    jmp .opened
.write:
    call open_write
.opened:
    test rax, rax
    js .end
    mov qword [rbx + MUT.stage], 1
    call time_mono_ms
    mov [rbx + MUT.started], rax
.lock:
    cmp qword [rbx + MUT.regular], 0
    je .locked
    mov edi, [rbx + MUT.fd]
    mov esi, LOCK_EX | LOCK_NB
    SYSCALL SYS_flock
    test rax, rax
    jz .locked
    cmp rax, -EAGAIN
    je .busy
    cmp rax, -EINTR
    je .wait
    jmp .end
.busy:
    cmp qword [rbx + MUT.head + OPH.cancel], 0
    jne .cancelled
    call time_mono_ms
    sub rax, [rbx + MUT.started]
    cmp rax, LOCK_WAIT_MS
    jb .wait
    ERRF "Did not change %s: another program holds a lock on it. Stop that program or wait for it to finish, then try again.", qword [rbx + MUT.name + STR.ptr], qword [rbx + MUT.name + STR.len]
    jmp .end
.locked:
    mov rdi, rbx
    cmp qword [rbx + MUT.edit], 0
    je .do_write
    call finish_edit
    jmp .end
.do_write:
    call finish_write
    jmp .end
.cancelled:
    call aborted
.end:
    mov r12, rax
    cmp qword [rbx + MUT.fd], 0
    jl .report
    mov edi, [rbx + MUT.fd]
    call sys_close                  ; releases the lock
.report:
    mov rdi, rbx
    mov rsi, r12
    xor edx, edx
    call tool_op_finish
    mov eax, 1
    LEAVE
.wait:
    xor eax, eax
    LEAVE

; tick: try the waiting mutations again, in the order they started.
PRIV tick
    push rbx
    push r12
    push r13
    mov qword [mut_timer], 0
.restart:
    call tool_first_op
    mov rbx, rax
.next:
    test rbx, rbx
    jz .rearm
    cmp qword [rbx + OPH.kind], OP_MUTATE
    jne .step
    mov rdi, rbx
    call advance
    test eax, eax
    jnz .restart                    ; the list changed
.step:
    mov rbx, [rbx + OPH.next]
    jmp .next
.rearm:
    call arm
    pop r13
    pop r12
    pop rbx
    ret

; arm: have tick run soon when a mutation is waiting.
PRIV arm
    push rbx
    cmp qword [mut_timer], 0
    jne .out
    call tool_first_op
    mov rbx, rax
.next:
    test rbx, rbx
    jz .out
    cmp qword [rbx + OPH.kind], OP_MUTATE
    je .waiting
    mov rbx, [rbx + OPH.next]
    jmp .next
.waiting:
    mov edi, 20
    lea rsi, [tick]
    xor edx, edx
    call loop_timer_add
    mov [mut_timer], rax
.out:
    pop rbx
    ret

; tool_mutate_start: in rdi = TOOLCALL*, rsi = arguments, edx = 1 edit, 0 write
; out rax = handle while it waits, 0 when the result was given
FUNC tool_mutate_start
    ENTER 16
    mov r12, rdi
    mov r13, rsi
    mov r14d, edx
    mov esi, OP_MUTATE
    mov edx, MUT_size
    call tool_op_new
    mov rbx, rax
    mov [rbx + MUT.edit], r14
    mov [rbx + MUT.args], r13
    mov qword [rbx + MUT.fd], -1
    JSTR r13, "path"
    mov [rbx + MUT.name + STR.ptr], rax
    mov [rbx + MUT.name + STR.len], rdx
    test r14d, r14d
    jz .resolve
    ; bad edits are refused before the file is looked at
    mov rdi, [r12 + TOOLCALL.arena]
    mov rsi, r13
    call read_edits
    test rax, rax
    js .fail
.resolve:
    mov rdi, r12
    mov rsi, [rbx + MUT.name + STR.ptr]
    mov rdx, [rbx + MUT.name + STR.len]
    call tool_resolve
    test rax, rax
    js .fail
    mov [rbx + MUT.path + STR.ptr], rax
    mov [rbx + MUT.path + STR.len], rdx
    mov rdi, [rbx + MUT.name + STR.ptr]
    mov rsi, [rbx + MUT.name + STR.len]
    call has_nul
    test eax, eax
    jnz .nul
    mov rdi, rbx
    call queue_key
    test rax, rax
    js .fail
    mov r15, [rbx + OPH.id]
    mov rdi, rbx
    call advance
    test eax, eax
    jnz .ended
    call arm
    mov rax, r15
    LEAVE
.ended:
    xor eax, eax
    LEAVE
.nul:
    mov edi, EINVAL
    ZSTR rsi, "lstat"
    mov rdx, [rbx + MUT.path + STR.ptr]
    mov rcx, [rbx + MUT.path + STR.len]
    call tool_fs_error
.fail:
    mov rsi, rax
    mov rdi, rbx
    mov edx, 1
    call tool_op_finish
    xor eax, eax
    LEAVE

; tool_mutate_cancel: in rdi = MUT*. The flag is set; the next step sees it.
FUNC tool_mutate_cancel
    ret

; tool_preview_edit: what an edit or write would change. For a write it also remembers
; what the file looked like, so that a later change is not overwritten unseen.
; in  rdi = TOOLCALL*, rsi = arguments, edx = 1 edit, 0 write
; out rax = node, 0 when a write changes no line, or -E_MSG
FUNC tool_preview_edit
    ENTER 224
    %define v_tool_preview_edit_path    L(0)
    %define v_tool_preview_edit_plen    L(8)
    %define v_tool_preview_edit_row     L(16)          ; ASKED
    %define v_tool_preview_edit_name    L(96)
    %define v_tool_preview_edit_nlen    L(104)
    %define v_tool_preview_edit_content L(112)
    %define v_tool_preview_edit_clen    L(120)
    %define v_tool_preview_edit_old     L(128)
    %define v_tool_preview_edit_olen    L(136)
    %define v_tool_preview_edit_st      L(144)
    mov rbx, rdi
    mov r12, rsi
    mov r13d, edx
    mov r14, [rbx + TOOLCALL.arena]
    JSTR r12, "path"
    mov [v_tool_preview_edit_name], rax
    mov [v_tool_preview_edit_nlen], rdx
    mov rdi, rbx
    mov rsi, rax
    call tool_resolve
    test rax, rax
    js .done
    mov [v_tool_preview_edit_path], rax
    mov [v_tool_preview_edit_plen], rdx
    mov rdi, rax
    mov rsi, rdx
    call tool_cred_path
    test eax, eax
    jnz .credential
    test r13d, r13d
    jnz .edit
    JSTR r12, "content"
    mov [v_tool_preview_edit_content], rax
    mov [v_tool_preview_edit_clen], rdx
    ; an earlier answer for this call that never ran says nothing about this one
    mov rdi, [v_tool_preview_edit_path]
    mov rsi, [v_tool_preview_edit_plen]
    mov rdx, rax
    mov rcx, [v_tool_preview_edit_clen]
    lea r8, [v_tool_preview_edit_row]
    call take_asked
    mov rdi, [v_tool_preview_edit_path]
    mov rsi, [v_tool_preview_edit_plen]
    call file_kind
    test eax, eax
    jz .remember                    ; a new file
    cmp eax, S_IFREG
    jne .nothing                    ; a pipe or device holds nothing a write replaces
.remember:
    mov rdi, [v_tool_preview_edit_path]
    mov rsi, [v_tool_preview_edit_plen]
    lea rdx, [v_tool_preview_edit_row]
    call stamp
    mov rdi, [v_tool_preview_edit_path]
    mov rsi, [v_tool_preview_edit_plen]
    call keep
    mov [v_tool_preview_edit_row + ASKED.path + STR.ptr], rax
    mov rax, [v_tool_preview_edit_plen]
    mov [v_tool_preview_edit_row + ASKED.path + STR.len], rax
    mov rdi, [v_tool_preview_edit_content]
    mov rsi, [v_tool_preview_edit_clen]
    call keep
    mov [v_tool_preview_edit_row + ASKED.content + STR.ptr], rax
    mov rax, [v_tool_preview_edit_clen]
    mov [v_tool_preview_edit_row + ASKED.content + STR.len], rax
    lea rdi, [asked]
    lea rsi, [v_tool_preview_edit_row]
    mov edx, ASKED_size
    call buf_append
    cmp qword [v_tool_preview_edit_row + ASKED.exists], 0
    je .nothing
    mov rdi, r14
    mov rsi, [v_tool_preview_edit_path]
    mov rdx, [v_tool_preview_edit_plen]
    mov ecx, 64 * 1024 * 1024
    call file_read
    test rax, rax
    js .nothing
    mov rsi, rax
    mov rdi, r14
    mov rcx, [v_tool_preview_edit_content]
    mov r8, [v_tool_preview_edit_clen]
    call tool_removed_added
    test rax, rax
    jz .done
    mov r15, rax
    mov r13, rdx
    mov rdi, r14
    call json_new_obj
    mov rbx, rax
    JSETS r14, rbx, "diff", r15, r13
    mov rax, rbx
    LEAVE
.nothing:
    xor eax, eax
.done:
    LEAVE
.edit:
    mov rdi, r14
    mov rsi, r12
    call read_edits
    test rax, rax
    js .done
    mov r12, rax                    ; rows
    mov r15, rdx
    mov rdi, r14
    mov rsi, [v_tool_preview_edit_path]
    mov rdx, [v_tool_preview_edit_plen]
    mov ecx, MAX_FILE
    call file_read
    test rax, rax
    js .unreadable
    cmp rdx, 3
    jb .whole
    cmp word [rax], 0xBBEF
    jne .whole
    cmp byte [rax + 2], 0xBF
    jne .whole
    add rax, 3
    sub rdx, 3
.whole:
    mov rdi, r14
    mov rsi, rax
    call tool_lf
    mov [v_tool_preview_edit_old], rax
    mov [v_tool_preview_edit_olen], rdx
    lea rax, [v_tool_preview_edit_name]
    mov r9, rax
    mov rdi, r14
    mov rsi, [v_tool_preview_edit_old]
    mov rdx, [v_tool_preview_edit_olen]
    mov rcx, r12
    mov r8, r15
    call tool_edit_apply
    test rax, rax
    js .done
    mov rdi, r14
    lea rsi, [v_tool_preview_edit_name]
    mov rcx, [v_tool_preview_edit_olen]
    mov r8, rax
    mov r9, rdx
    mov rdx, [v_tool_preview_edit_old]
    call tool_edit_details
    LEAVE
.unreadable:
    mov rdi, rax
    ZSTR rsi, "open"
    mov rdx, [v_tool_preview_edit_path]
    mov rcx, [v_tool_preview_edit_plen]
    call tool_fs_error
    LEAVE
.credential:
    ERRF "Blocked by hard safety floor: direct access to a credential file"
    LEAVE
