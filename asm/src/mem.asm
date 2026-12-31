; Memory: bump arenas, growable buffers, copying, sorting.
;
; Running out of memory ends the program with a message and exit code 1 (mem_oom), so
; no caller has to check an allocation for failure.
%include "inc/typo.inc"
HOT

ARENA_FIRST equ 64 * 1024           ; size of the first chunk of an arena
ARENA_MOST  equ 4 * 1024 * 1024     ; chunks stop doubling here

struc CHUNK
    .prev   resq 1
    .size   resq 1                  ; bytes mapped, this header included
    .used   resq 1                  ; offset of the next free byte
    .pad    resq 1
endstruc

section .bss
alignb 16
arena_perm: resb ARENA_size         ; lives as long as the process
arena_turn: resb ARENA_size         ; reset after each turn by the agent module
arena_tmp:  resb ARENA_size         ; scratch: use arena_mark / arena_release around it

section .text

; mem_oom: report that memory ran out and end the program with code 1. Never returns.
FUNC mem_oom
    mov edi, 2
    LSTR rsi, rdx, "Out of memory", 10
    SYSCALL SYS_write
    mov edi, 1
    jmp sys_exit

; mem_map: new zeroed pages.
; in  rdi = bytes (> 0)     out rax = address, rdx = bytes mapped (page multiple)
FUNC mem_map
    add rdi, 4095
    jc mem_oom
    and rdi, -4096
    jz mem_oom
    push rdi
    mov rsi, rdi
    xor edi, edi
    mov edx, 3                      ; PROT_READ | PROT_WRITE
    mov r10d, 0x22                  ; MAP_PRIVATE | MAP_ANONYMOUS
    mov r8, -1
    xor r9d, r9d
    SYSCALL SYS_mmap
    pop rdx
    cmp rax, -4096
    ja mem_oom
    ret

; mem_unmap: give pages back.  in rdi = address, rsi = bytes  out rax = 0 / -errno
FUNC mem_unmap
    SYSCALL SYS_munmap
    ret

; arena_alloc: allocate from an arena, 16-byte aligned, contents undefined.
; in  rdi = ARENA*, rsi = bytes     out rax = address (never 0)
FUNC arena_alloc
    mov rax, rsi
    add rax, 15
    jc mem_oom
    and rax, -16
    mov rcx, [rdi + ARENA.chunk]
    test rcx, rcx
    jz .slow
    mov rdx, [rcx + CHUNK.used]
    mov r8, rdx
    add r8, rax
    jc mem_oom
    cmp r8, [rcx + CHUNK.size]
    ja .slow
    mov [rcx + CHUNK.used], r8
    lea rax, [rcx + rdx]
    ret
.slow:
    push rbx
    push r12
    push r13
    mov rbx, rdi
    mov r12, rax                    ; rounded request
    mov edi, ARENA_FIRST
    test rcx, rcx
    jz .size
    mov rdi, [rcx + CHUNK.size]
    add rdi, rdi
    mov eax, ARENA_MOST
    cmp rdi, rax
    cmova rdi, rax
.size:
    mov rax, r12
    add rax, CHUNK_size
    jc mem_oom
    cmp rdi, rax
    cmovb rdi, rax
    call mem_map
    mov rcx, [rbx + ARENA.chunk]
    mov [rax + CHUNK.prev], rcx
    mov [rax + CHUNK.size], rdx
    lea rcx, [r12 + CHUNK_size]
    mov [rax + CHUNK.used], rcx
    mov [rbx + ARENA.chunk], rax
    add rax, CHUNK_size
    pop r13
    pop r12
    pop rbx
    ret

; arena_zalloc: arena_alloc with zeroed contents.
; in  rdi = ARENA*, rsi = bytes     out rax = address
FUNC arena_zalloc
    push rsi
    call arena_alloc
    pop rcx
    push rax
    mov rdi, rax
    xor eax, eax
    rep stosb
    pop rax
    ret

; arena_dup: copy text into an arena and add a NUL after it.
; in  rdi = ARENA*, rsi = pointer, rdx = length     out rax = copy, rdx = length
FUNC arena_dup
    push rbx
    push r12
    push r13
    mov r12, rsi
    mov r13, rdx
    lea rsi, [rdx + 1]
    test rsi, rsi
    jz mem_oom
    call arena_alloc
    mov rbx, rax
    mov rdi, rax
    mov rsi, r12
    mov rdx, r13
    call mem_copy
    mov byte [rbx + r13], 0
    mov rax, rbx
    mov rdx, r13
    pop r13
    pop r12
    pop rbx
    ret

; arena_mark: remember the current position.
; in  rdi = ARENA*      out rax, rdx = mark (keep both for arena_release)
FUNC arena_mark
    mov rax, [rdi + ARENA.chunk]
    xor edx, edx
    test rax, rax
    jz .out
    mov rdx, [rax + CHUNK.used]
.out:
    ret

; arena_release: free everything allocated since the mark.
; in  rdi = ARENA*, rsi, rdx = mark from arena_mark
FUNC arena_release
    push rbx
    push r12
    push r13
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
.next:
    mov rdi, [rbx + ARENA.chunk]
    cmp rdi, r12
    je .found
    test rdi, rdi
    jz .out                         ; a mark from before the arena was freed
    mov rax, [rdi + CHUNK.prev]
    mov [rbx + ARENA.chunk], rax
    mov rsi, [rdi + CHUNK.size]
    call mem_unmap
    jmp .next
.found:
    test rdi, rdi
    jz .out
    mov [rdi + CHUNK.used], r13
.out:
    pop r13
    pop r12
    pop rbx
    ret

; arena_reset: free everything but keep the first chunk for reuse.  in rdi = ARENA*
FUNC arena_reset
    mov rsi, [rdi + ARENA.chunk]
    test rsi, rsi
    jz .out
.first:
    mov rax, [rsi + CHUNK.prev]
    test rax, rax
    jz .have
    mov rsi, rax
    jmp .first
.have:
    cmp qword [rsi + CHUNK.size], 1024 * 1024
    ja arena_free
    mov edx, CHUNK_size
    jmp arena_release
.out:
    ret

; arena_free: give all memory of an arena back; it stays usable.  in rdi = ARENA*
FUNC arena_free
    xor esi, esi
    xor edx, edx
    jmp arena_release

; ---------------------------------------------------------------------------
; Growable buffers
; ---------------------------------------------------------------------------

; buf_reserve: make room for more bytes. Existing pointers into the buffer become invalid.
; in  rdi = BUF*, rsi = extra bytes     out rax = write position (.ptr + .len)
FUNC buf_reserve
    mov rax, [rdi + BUF.len]
    mov rcx, rax
    add rcx, rsi
    jc mem_oom
    cmp rcx, [rdi + BUF.cap]
    ja .grow
    add rax, [rdi + BUF.ptr]
    ret
.grow:
    push rbx
    mov rbx, rdi
    mov rsi, [rbx + BUF.cap]
    mov rdx, rsi
    add rdx, rdx
    jc mem_oom
    cmp rdx, rcx
    cmovb rdx, rcx
    add rdx, 4095
    jc mem_oom
    and rdx, -4096
    test rsi, rsi
    jz .new
    push rdx
    mov rdi, [rbx + BUF.ptr]
    mov r10d, 1                     ; MREMAP_MAYMOVE
    SYSCALL SYS_mremap
    pop rdx
    cmp rax, -4096
    ja mem_oom
    jmp .set
.new:
    mov rdi, rdx
    call mem_map
.set:
    mov [rbx + BUF.ptr], rax
    mov [rbx + BUF.cap], rdx
    add rax, [rbx + BUF.len]
    pop rbx
    ret

; buf_append: add bytes. They must not lie inside the buffer itself.
; in  rdi = BUF*, rsi = pointer, rdx = length
FUNC buf_append
    push rbx
    push r12
    push r13
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    mov rsi, rdx
    call buf_reserve
    mov rdi, rax
    mov rsi, r12
    mov rdx, r13
    call mem_copy
    add [rbx + BUF.len], r13
    pop r13
    pop r12
    pop rbx
    ret

; buf_byte: add one byte.  in rdi = BUF*, sil = byte
FUNC buf_byte
    mov rax, [rdi + BUF.len]
    cmp rax, [rdi + BUF.cap]
    jae .grow
.put:
    mov rcx, [rdi + BUF.ptr]
    mov [rcx + rax], sil
    inc qword [rdi + BUF.len]
    ret
.grow:
    push rdi
    push rsi
    sub rsp, 8
    mov esi, 1
    call buf_reserve
    add rsp, 8
    pop rsi
    pop rdi
    mov rax, [rdi + BUF.len]
    jmp .put

; buf_fill: add a byte many times.  in rdi = BUF*, sil = byte, rdx = count
FUNC buf_fill
    push rbx
    push r12
    push r13
    mov rbx, rdi
    mov r12d, esi
    mov r13, rdx
    mov rsi, rdx
    call buf_reserve
    mov rdi, rax
    mov eax, r12d
    mov rcx, r13
    rep stosb
    add [rbx + BUF.len], r13
    pop r13
    pop r12
    pop rbx
    ret

; buf_z: add a NUL after the contents without counting it, for syscalls and exec.
; in  rdi = BUF*        out rax = .ptr
FUNC buf_z
    push rdi
    mov esi, 1
    call buf_reserve
    mov byte [rax], 0
    pop rdi
    mov rax, [rdi + BUF.ptr]
    ret

; buf_u64 / buf_i64: add a decimal number.  in rdi = BUF*, rsi = value
FUNC buf_i64
    test rsi, rsi
    jns buf_u64
    push rdi
    push rsi
    sub rsp, 8
    mov esi, '-'
    call buf_byte
    add rsp, 8
    pop rsi
    pop rdi
    neg rsi
FUNC buf_u64
    push rbx
    sub rsp, 32
    mov rbx, rdi
    mov rdi, rsp
    call u64_text
    mov rdi, rbx
    mov rsi, rax
    call buf_append
    add rsp, 32
    pop rbx
    ret

; buf_reset: forget the contents, keep the memory (at most 1 MiB of it).  in rdi = BUF*
FUNC buf_reset
    cmp qword [rdi + BUF.cap], 1024 * 1024
    ja buf_free
    mov qword [rdi + BUF.len], 0
    ret

; buf_free: give the memory back; the buffer stays usable.  in rdi = BUF*
FUNC buf_free
    push rbx
    mov rbx, rdi
    mov rsi, [rbx + BUF.cap]
    test rsi, rsi
    jz .zero
    mov rdi, [rbx + BUF.ptr]
    call mem_unmap
.zero:
    xor eax, eax
    mov [rbx + BUF.ptr], rax
    mov [rbx + BUF.len], rax
    mov [rbx + BUF.cap], rax
    pop rbx
    ret

; buf_consume: drop bytes from the front.  in rdi = BUF*, rsi = count (clamped to .len)
FUNC buf_consume
    mov rdx, [rdi + BUF.len]
    cmp rsi, rdx
    cmova rsi, rdx
    sub rdx, rsi
    mov [rdi + BUF.len], rdx
    mov rdi, [rdi + BUF.ptr]
    add rsi, rdi
    jmp mem_move

; buf_dup: copy the contents into an arena, NUL-terminated.
; in  rdi = ARENA*, rsi = BUF*      out rax = copy, rdx = length
FUNC buf_dup
    mov rdx, [rsi + BUF.len]
    mov rsi, [rsi + BUF.ptr]
    jmp arena_dup

; buf_str: add a row to a BUF of STR.  in rdi = BUF*, rsi = pointer, rdx = length
FUNC buf_str
    push rdx
    push rsi
    mov rsi, rsp
    mov edx, STR_size
    sub rsp, 8
    call buf_append
    add rsp, 24
    ret

; buf_fmt: append formatted text. Use the BFMT macro.
; in  rdi = BUF*, rsi = NUL-terminated format, rdx = arguments (one qword each)
; Directives: %s text (pointer, length)   %z NUL-terminated text   %d signed
;             %u unsigned   %x lowercase hex   %c byte   %% percent sign
;             %j JSON string literal, quoted and escaped (pointer, length)
;             %0Nu / %0Nx zero-padded to N digits (N = 1..9)
FUNC buf_fmt
    ENTER 32
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
.run:
    mov r14, r12
.scan:
    mov al, [r12]
    test al, al
    jz .flush
    cmp al, '%'
    je .flush
    inc r12
    jmp .scan
.flush:
    mov rdx, r12
    sub rdx, r14
    jz .directive
    mov rdi, rbx
    mov rsi, r14
    call buf_append
.directive:
    cmp byte [r12], 0
    je .done
    movzx eax, byte [r12 + 1]
    add r12, 2
    xor r15d, r15d
    cmp al, '0'
    jne .kind
    movzx r15d, byte [r12]
    sub r15d, '0'
    movzx eax, byte [r12 + 1]
    add r12, 2
.kind:
    cmp al, 's'
    je .text
    cmp al, 'u'
    je .unsigned
    cmp al, 'd'
    je .signed
    cmp al, 'z'
    je .zero
    cmp al, 'c'
    je .char
    cmp al, 'x'
    je .hex
    cmp al, 'j'
    je .json
    mov rdi, rbx                    ; %% and anything unknown: the byte itself
    movzx esi, al
    call buf_byte
    jmp .run
.text:
    mov rdi, rbx
    mov rsi, [r13]
    mov rdx, [r13 + 8]
    add r13, 16
    call buf_append
    jmp .run
.json:
    mov rdi, rbx
    mov rsi, [r13]
    mov rdx, [r13 + 8]
    add r13, 16
    call json_write_str
    jmp .run
.zero:
    mov rdi, [r13]
    add r13, 8
    push rdi
    sub rsp, 8
    call str_len
    add rsp, 8
    pop rsi
    mov rdi, rbx
    mov rdx, rax
    call buf_append
    jmp .run
.char:
    mov rdi, rbx
    mov rsi, [r13]
    add r13, 8
    call buf_byte
    jmp .run
.signed:
    mov rdi, rbx
    mov rsi, [r13]
    add r13, 8
    call buf_i64
    jmp .run
.unsigned:
    lea rdi, [L(0)]
    mov rsi, [r13]
    call u64_text
    jmp .padded
.hex:
    lea rdi, [L(0)]
    mov rsi, [r13]
    call u64_hex
.padded:
    add r13, 8
    mov [L(24)], rdx
    mov r14, rax
    sub r15, rdx
    jle .digits
    mov rdi, rbx
    mov esi, '0'
    mov rdx, r15
    call buf_fill
.digits:
    mov rdi, rbx
    mov rsi, r14
    mov rdx, [L(24)]
    call buf_append
    jmp .run
.done:
    LEAVE

; ---------------------------------------------------------------------------
; Copying and comparing
; ---------------------------------------------------------------------------

; mem_copy: copy bytes between areas that do not overlap.
; in  rdi = to, rsi = from, rdx = length      clobbers rax, rcx, rsi, rdi, r8, xmm0, xmm1
FUNC mem_copy
    cmp rdx, 16
    jb .small
    cmp rdx, 32
    ja .blocks
    movdqu xmm0, [rsi]
    movdqu xmm1, [rsi + rdx - 16]
    movdqu [rdi], xmm0
    movdqu [rdi + rdx - 16], xmm1
    ret
.blocks:
    cmp rdx, 512
    jae .rep
    lea rax, [rsi + rdx - 16]       ; last 16 bytes, copied at the end
    lea rcx, [rdi + rdx - 16]
    movdqu xmm1, [rax]
.loop:
    movdqu xmm0, [rsi]
    movdqu [rdi], xmm0
    add rsi, 16
    add rdi, 16
    cmp rdi, rcx
    jb .loop
    movdqu [rcx], xmm1
    ret
.rep:
    mov rcx, rdx
    rep movsb
    ret
.small:
    cmp edx, 8
    jb .under8
    mov rax, [rsi]
    mov rcx, [rsi + rdx - 8]
    mov [rdi], rax
    mov [rdi + rdx - 8], rcx
    ret
.under8:
    cmp edx, 4
    jb .under4
    mov eax, [rsi]
    mov ecx, [rsi + rdx - 4]
    mov [rdi], eax
    mov [rdi + rdx - 4], ecx
    ret
.under4:
    test edx, edx
    jz .none
    movzx eax, byte [rsi]
    movzx ecx, byte [rsi + rdx - 1]
    cmp edx, 2
    jbe .two
    mov r8b, [rsi + 1]
    mov [rdi + 1], r8b
.two:
    mov [rdi], al
    mov [rdi + rdx - 1], cl
.none:
    ret

; mem_move: copy bytes; the areas may overlap.  in rdi = to, rsi = from, rdx = length
FUNC mem_move
    mov rax, rdi
    sub rax, rsi
    cmp rax, rdx
    jb .backward                    ; from < to < from + length
    mov rcx, rdx
    rep movsb
    ret
.backward:
    test rax, rax
    jz .out
    lea rdi, [rdi + rdx - 1]
    lea rsi, [rsi + rdx - 1]
    mov rcx, rdx
    std
    rep movsb
    cld
.out:
    ret

; mem_zero: clear bytes.  in rdi = address, rsi = length
FUNC mem_zero
    mov rcx, rsi
    xor eax, eax
    rep stosb
    ret

; mem_sort: stable merge sort of an array in place.
; in  rdi = array, rsi = number of rows, rdx = bytes per row (> 0),
;     rcx = compare(rdi = row a, rsi = row b, rdx = the value passed in r8)
;           returning a signed eax: < 0 when a comes first, 0 when equal
;     r8  = passed through to compare
FUNC mem_sort
    ENTER 80
    %define .base  L(0)
    %define .count L(8)
    %define .size  L(16)
    %define .cmp   L(24)
    %define .ctx   L(32)
    %define .tmp   L(40)
    %define .bytes L(48)
    %define .width L(56)
    %define .mid   L(64)
    %define .end   L(72)
    mov [.base], rdi
    mov [.count], rsi
    mov [.size], rdx
    mov [.cmp], rcx
    mov [.ctx], r8
    cmp rsi, 2
    jb .out
    mov rax, rsi
    mul rdx
    jc mem_oom
    mov rdi, rax
    call mem_map
    mov [.tmp], rax
    mov [.bytes], rdx
    mov qword [.width], 1
.pass:                              ; merge runs of .width rows from base into tmp
    xor r12d, r12d                  ; first row of the left run
    mov r15, [.tmp]                 ; output position
.pair:
    mov rax, [.count]
    cmp r12, rax
    jae .copied
    mov rcx, r12
    add rcx, [.width]
    cmp rcx, rax
    cmova rcx, rax
    mov r13, rcx                    ; first row of the right run
    mov [.mid], rcx
    add rcx, [.width]
    cmp rcx, rax
    cmova rcx, rax
    mov [.end], rcx
.merge:
    cmp r12, [.mid]
    jae .take_right
    cmp r13, [.end]
    jae .take_left
    mov rdi, r12
    imul rdi, [.size]
    add rdi, [.base]
    mov rsi, r13
    imul rsi, [.size]
    add rsi, [.base]
    mov rdx, [.ctx]
    call [.cmp]
    test eax, eax
    jg .take_right
.take_left:
    mov rsi, r12
    inc r12
    jmp .take
.take_right:
    cmp r13, [.end]
    jae .pair_done
    mov rsi, r13
    inc r13
.take:
    mov rdx, [.size]
    imul rsi, rdx
    add rsi, [.base]
    mov rdi, r15
    add r15, rdx
    call mem_copy
    jmp .merge
.pair_done:
    mov r12, [.end]
    jmp .pair
.copied:
    mov rdi, [.base]
    mov rsi, [.tmp]
    mov rdx, r15
    sub rdx, rsi
    call mem_copy
    mov rax, [.width]
    add rax, rax
    mov [.width], rax
    cmp rax, [.count]
    jb .pass
    mov rdi, [.tmp]
    mov rsi, [.bytes]
    call mem_unmap
.out:
    LEAVE
