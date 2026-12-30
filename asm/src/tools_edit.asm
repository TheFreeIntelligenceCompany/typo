; The matching and the diffs of `edit` (edit.rs, edit/diff.rs). All edits are matched
; against one snapshot of the file and only the text they name is replaced. The line diff
; is jsdiff's, as in Pi.
%include "src/tools.inc"

MAX_EDITS_SEARCH equ 4000           ; the search costs time and memory quadratic in this
CONTEXT equ 4

; an edit: texts with LF line ends
struc ROW
    .old    resb STR_size
    .new    resb STR_size
endstruc
; a matched edit
struc HIT
    .start  resq 1
    .end    resq 1
    .index  resq 1
    .new    resb STR_size
endstruc
; a search for `old` in the normalized text
struc FUZ
    .base    resb STR_size
    .needle  resb BUF_size
    .indent  resb BUF_size
    .whole   resq 1             ; only matches that end a line count
    .from    resq 1
endstruc
; a step of a diff; sentinel rows of tag OP_END close the groups
struc DOP
    .tag     resq 1
    .old     resq 1
    .new     resq 1
    .len     resq 1
endstruc
OP_EQUAL  equ 0
OP_DELETE equ 1
OP_INSERT equ 2
OP_END    equ 3
; a piece of a path through the edit graph (dwords, index 0 = none)
struc COMP
    .prev    resd 1
    .tag     resd 1
    .len     resd 1
endstruc
; the furthest path on one diagonal
struc DPATH
    .old     resd 1
    .new     resd 1
    .end     resd 1
    .valid   resd 1
endstruc

section .bss
alignb 8
comps:      resb BUF_size
diff_old:   resq 1              ; rows of STR
diff_old_n: resq 1
diff_new:   resq 1
diff_new_n: resq 1

section .text

; tool_lf: a copy with "\r\n" and "\r" turned into "\n", NUL after it.
; in  rdi = ARENA*, rsi, rdx = text     out rax, rdx = copy
FUNC tool_lf
    push r12
    push r13
    push r14
    mov r12, rsi
    mov r13, rdx
    lea rsi, [rdx + 1]
    call arena_alloc
    mov r14, rax
    xor ecx, ecx                    ; read
    xor edx, edx                    ; written
.next:
    cmp rcx, r13
    jae .done
    mov sil, [r12 + rcx]
    inc rcx
    cmp sil, 13
    jne .keep
    mov sil, 10
    cmp rcx, r13
    jae .keep
    cmp byte [r12 + rcx], 10
    jne .keep
    inc rcx
.keep:
    mov [r14 + rdx], sil
    inc rdx
    jmp .next
.done:
    mov byte [r14 + rdx], 0
    mov rax, r14
    pop r14
    pop r13
    pop r12
    ret

; ignored_at_end: white space that fuzzy matching drops at the end of a line.
; in  edi = code point      out eax = 1 / 0
PRIV ignored_at_end
    xor eax, eax
    cmp edi, 0x85
    je .out
    cmp edi, 0xFEFF
    je .yes
    jmp tool_is_white
.yes:
    mov eax, 1
.out:
    ret

; plain: what fuzzy matching reads a character as.  in eax = code point  out eax
PRIV plain
    lea ecx, [rax - 0x2018]
    cmp ecx, 3
    jbe .quote
    lea ecx, [rax - 0x201C]
    cmp ecx, 3
    jbe .double
    lea ecx, [rax - 0x2010]
    cmp ecx, 5
    jbe .dash
    cmp eax, 0x2212
    je .dash
    ret
.quote:
    mov eax, 0x27
    ret
.double:
    mov eax, '"'
    ret
.dash:
    mov eax, '-'
    ret

; last_start: start of the last character.  in rdi = text start, rsi = end (> rdi)
; out rax
PRIV last_start
    lea rax, [rsi - 1]
.back:
    cmp rax, rdi
    jbe .out
    mov cl, [rax]
    and cl, 0xC0
    cmp cl, 0x80
    jne .out
    dec rax
    jmp .back
.out:
    ret

; fuzzy: append the normalized form: NFKC, no white space at line ends, plain quotes and
; dashes.  in rdi = BUF*, rsi, rdx = text
PRIV fuzzy
    ENTER 64
    %define v_fuzzy_nf   L(0)              ; BUF
    %define v_fuzzy_outb L(24)
    mov [v_fuzzy_outb], rdi
    mov r12, rsi
    mov r13, rdx
    xor eax, eax
    mov [v_fuzzy_nf], rax
    mov [v_fuzzy_nf + 8], rax
    mov [v_fuzzy_nf + 16], rax
    xor ecx, ecx
.ascii:
    cmp rcx, r13
    jae .lines
    cmp byte [r12 + rcx], 0
    js .normalize
    inc rcx
    jmp .ascii
.normalize:
    lea rdi, [v_fuzzy_nf]
    mov rsi, r12
    mov rdx, r13
    call tool_nfkc
    mov r12, [v_fuzzy_nf + BUF.ptr]
    mov r13, [v_fuzzy_nf + BUF.len]
.lines:
    lea r15, [r12 + r13]            ; end of the text
.line:
    mov r13, r12                    ; end of the line
.find:
    cmp r13, r15
    jae .found
    cmp byte [r13], 10
    je .found
    inc r13
    jmp .find
.found:
    mov r14, r13                    ; end after trimming
.trim:
    cmp r14, r12
    jbe .trimmed
    mov rdi, r12
    mov rsi, r14
    call last_start
    mov rbx, rax
    mov rdi, rax
    mov rsi, r14
    call utf8_decode
    mov edi, eax
    call ignored_at_end
    test eax, eax
    jz .trimmed
    mov r14, rbx
    jmp .trim
.trimmed:
    cmp r12, r14
    jae .line_done
    mov rdi, r12
    mov rsi, r14
    call utf8_decode
    add r12, rdx
    call plain
    mov rdi, [v_fuzzy_outb]
    mov esi, eax
    call buf_char
    jmp .trimmed
.line_done:
    cmp r13, r15
    jae .done
    mov rdi, [v_fuzzy_outb]
    mov esi, 10
    call buf_byte
    lea r12, [r13 + 1]
    jmp .line
.done:
    lea rdi, [v_fuzzy_nf]
    call buf_free
    LEAVE

; first_segment: the length of the first character with what NFKC would join to it.
; in  rdi, rsi = text (not empty)   out rax = bytes
PRIV first_segment
    ENTER 80
    %define v_first_segment_joined L(0)            ; BUFs
    %define v_first_segment_parts  L(24)
    mov r12, rdi
    lea r13, [rdi + rsi]
    xor eax, eax
    mov [v_first_segment_joined], rax
    mov [v_first_segment_joined + 8], rax
    mov [v_first_segment_joined + 16], rax
    mov [v_first_segment_parts], rax
    mov [v_first_segment_parts + 8], rax
    mov [v_first_segment_parts + 16], rax
    mov rdi, r12
    mov rsi, r13
    call utf8_decode
    lea r14, [r12 + rdx]            ; at
.next:
    cmp r14, r13
    jae .all
    mov rdi, r14
    mov rsi, r13
    call utf8_decode
    mov r15, rdx                    ; length of c
    mov edi, eax
    call tool_is_mark
    test eax, eax
    jnz .step
    mov qword [v_first_segment_joined + 8], 0
    mov qword [v_first_segment_parts + 8], 0
    lea rdi, [v_first_segment_joined]
    mov rsi, r12
    lea rdx, [r14 + r15]
    sub rdx, r12
    call tool_nfkc
    lea rdi, [v_first_segment_parts]
    mov rsi, r12
    mov rdx, r14
    sub rdx, r12
    call tool_nfkc
    lea rdi, [v_first_segment_parts]
    mov rsi, r14
    mov rdx, r15
    call tool_nfkc
    mov rdi, [v_first_segment_joined + BUF.ptr]
    mov rsi, [v_first_segment_joined + BUF.len]
    mov rdx, [v_first_segment_parts + BUF.ptr]
    mov rcx, [v_first_segment_parts + BUF.len]
    call str_eq
    test eax, eax
    jnz .cut
.step:
    add r14, r15
    jmp .next
.all:
    mov r14, r13
.cut:
    sub r14, r12
    lea rdi, [v_first_segment_joined]
    call buf_free
    lea rdi, [v_first_segment_parts]
    call buf_free
    mov rax, r14
    LEAVE

; original_offset: the byte of the original that byte `at` of its normalized form stands
; for; at a line end `after` picks the side of the dropped white space.
; in  rdi, rsi = original, rdx = at, rcx = after blanks
; out rax = offset, or -1 inside a character that normalizes to several
PRIV original_offset
    ENTER 112
    %define v_original_offset_at     L(0)
    %define v_original_offset_after  L(8)
    %define v_original_offset_norm   L(16)           ; BUF
    %define v_original_offset_seen   L(40)
    %define v_original_offset_base   L(48)
    %define v_original_offset_end    L(56)
    %define v_original_offset_length L(64)
    %define v_original_offset_want   L(72)
    %define v_original_offset_next   L(80)
    mov [v_original_offset_at], rdx
    mov [v_original_offset_after], rcx
    mov [v_original_offset_base], rdi
    lea rax, [rdi + rsi]
    mov [v_original_offset_end], rax
    xor eax, eax
    mov [v_original_offset_norm], rax
    mov [v_original_offset_norm + 8], rax
    mov [v_original_offset_norm + 16], rax
    mov [v_original_offset_seen], rax
    mov r12, rdi                    ; line start
.line:
    mov r13, r12                    ; line end
.find:
    cmp r13, [v_original_offset_end]
    jae .found
    cmp byte [r13], 10
    je .found
    inc r13
    jmp .find
.found:
    mov qword [v_original_offset_norm + 8], 0
    lea rdi, [v_original_offset_norm]
    mov rsi, r12
    mov rdx, r13
    sub rdx, r12
    call fuzzy
    mov rax, [v_original_offset_norm + 8]
    mov [v_original_offset_length], rax
    add rax, [v_original_offset_seen]
    cmp [v_original_offset_at], rax
    jbe .here
    inc rax
    mov [v_original_offset_seen], rax
    cmp r13, [v_original_offset_end]
    jae .none
    lea r12, [r13 + 1]
    jmp .line
.here:
    mov rax, [v_original_offset_at]
    sub rax, [v_original_offset_seen]
    mov [v_original_offset_want], rax
    cmp rax, [v_original_offset_length]
    jne .walk
    cmp qword [v_original_offset_after], 0
    je .walk
    mov rbx, r13
    jmp .give
.walk:
    mov rbx, r12                    ; offset
    xor r14d, r14d                  ; passed
.segment:
    cmp r14, [v_original_offset_want]
    jae .walked
    cmp rbx, r13
    jae .walked
    mov rdi, rbx
    mov rsi, r13
    sub rsi, rbx
    call first_segment
    add rax, rbx
    mov [v_original_offset_next], rax
    mov qword [v_original_offset_norm + 8], 0
    lea rdi, [v_original_offset_norm]
    mov rsi, rbx
    mov rdx, rax
    sub rdx, rbx
    call tool_nfkc
    mov r15, [v_original_offset_norm + BUF.ptr]
    mov rbx, r15
    add rbx, [v_original_offset_norm + BUF.len]
.width:
    cmp r15, rbx
    jae .widened
    mov rdi, r15
    mov rsi, rbx
    call utf8_decode
    add r15, rdx
    call plain
    mov edi, eax
    sub rsp, 16
    mov rsi, rsp
    call utf8_encode
    add rsp, 16
    add r14, rax
    jmp .width
.widened:
    mov rbx, [v_original_offset_next]
    jmp .segment
.walked:
    cmp r14, [v_original_offset_want]
    jne .none
.give:
    sub rbx, [v_original_offset_base]
    jmp .out
.none:
    mov rbx, -1
.out:
    lea rdi, [v_original_offset_norm]
    call buf_free
    mov rax, rbx
    LEAVE

; splits: does this offset lie between a letter and a combining mark that belongs to it?
; in  rdi, rsi = text, rdx = at     out eax = 1 / 0
PRIV splits
    push rbx
    push r12
    push r13
    mov rbx, rdi
    lea r12, [rdi + rsi]
    lea r13, [rdi + rdx]
    cmp r13, r12
    jae .no
    cmp r13, rbx
    jbe .no
    cmp byte [r13 - 1], 10
    je .no
    mov rdi, r13
    mov rsi, r12
    call utf8_decode
    mov edi, eax
    call tool_is_mark
    jmp .out
.no:
    xor eax, eax
.out:
    pop r13
    pop r12
    pop rbx
    ret

; whole: neither edge of a match splits a character.
; in  rdi, rsi = text, rdx = at, rcx = length   out eax = 1 / 0
PRIV whole
    push rbx
    push r12
    push r13
    push r14
    sub rsp, 8
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    lea r14, [rdx + rcx]
    call splits
    test eax, eax
    jnz .no
    mov rdi, rbx
    mov rsi, r12
    mov rdx, r14
    call splits
    test eax, eax
    jnz .no
    mov eax, 1
    jmp .out
.no:
    xor eax, eax
.out:
    add rsp, 8
    pop r14
    pop r13
    pop r12
    pop rbx
    ret

; next_exact: the next place `old` occurs as written, overlapping ones included.
; in  rdi, rsi = text, rdx, rcx = old (not empty), r8 = qword of the position to go on from
; out rax = offset, or -1
PRIV next_exact
    ENTER 32
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    mov r14, rcx
    mov r15, r8
    mov rdi, rdx
    lea rsi, [rdx + rcx]
    call utf8_decode
    mov [L(0)], rdx                 ; step
.again:
    mov rax, [r15]
    cmp rax, r12
    jae .none
    lea rdi, [rbx + rax]
    mov rsi, r12
    sub rsi, rax
    mov rdx, r13
    mov rcx, r14
    call str_find
    test rax, rax
    js .none
    add rax, [r15]
    mov [L(8)], rax
    add rax, [L(0)]
    mov [r15], rax
    mov rdi, rbx
    mov rsi, r12
    mov rdx, [L(8)]
    mov rcx, r14
    call whole
    test eax, eax
    jz .again
    mov rax, [L(8)]
    LEAVE
.none:
    mov rax, -1
    LEAVE

; count_exact: in rdi, rsi = text, rdx, rcx = old   out rax = matches, rdx = the first
PRIV count_exact
    ENTER 16
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    mov r14, rcx
    xor r15d, r15d
    mov qword [L(0)], 0
    mov qword [L(8)], -1
.next:
    mov rdi, rbx
    mov rsi, r12
    mov rdx, r13
    mov rcx, r14
    lea r8, [L(0)]
    call next_exact
    test rax, rax
    js .done
    test r15, r15
    jnz .count
    mov [L(8)], rax
.count:
    inc r15
    jmp .next
.done:
    mov rax, r15
    mov rdx, [L(8)]
    LEAVE

; fuzzy_init: prepare the search of `old` in the normalized text. If normalizing dropped
; white space at the end of `old`, only occurrences that end a line count. White space
; after the last line break of `old` is indentation: the next line must start with it,
; unless that line is blank or missing.
; in  rdi = FUZ* (zeroed), rsi, rdx = normalized text, rcx, r8 = old
PRIV fuzzy_init
    ENTER 64
    mov rbx, rdi
    mov [rbx + FUZ.base + STR.ptr], rsi
    mov [rbx + FUZ.base + STR.len], rdx
    mov r12, rcx
    mov r13, r8
    lea rdi, [rbx + FUZ.needle]
    mov rsi, r12
    mov rdx, r13
    call fuzzy
    mov rax, [rbx + FUZ.needle + BUF.len]
    test rax, rax
    jz .done
    mov rdi, r12
    mov rsi, r13
    mov edx, 10
    call str_rfind_byte
    lea r14, [r12 + rax + 1]        ; last line of old
    mov r15, r13
    sub r15, rax
    dec r15
    mov rax, [rbx + FUZ.needle + BUF.ptr]
    add rax, [rbx + FUZ.needle + BUF.len]
    cmp byte [rax - 1], 10
    je .indent
    mov rdi, r14
    mov rsi, r15
    call tool_nfkc_last
    test eax, eax
    js .done
    mov edi, eax
    call ignored_at_end
    mov [rbx + FUZ.whole], rax
    jmp .done
.indent:
    mov r12, r14
    lea r13, [r14 + r15]
.blank:
    cmp r12, r13
    jae .copy
    mov rdi, r12
    mov rsi, r13
    call utf8_decode
    add r12, rdx
    mov edi, eax
    call ignored_at_end
    test eax, eax
    jnz .blank
    jmp .done
.copy:
    xor eax, eax
    mov [L(0)], rax
    mov [L(8)], rax
    mov [L(16)], rax
    lea rdi, [L(0)]
    mov rsi, r14
    mov rdx, r15
    call tool_nfkc
    mov r12, [L(0)]
    mov r13, r12
    add r13, [L(8)]
.plain:
    cmp r12, r13
    jae .copied
    mov rdi, r12
    mov rsi, r13
    call utf8_decode
    add r12, rdx
    call plain
    lea rdi, [rbx + FUZ.indent]
    mov esi, eax
    call buf_char
    jmp .plain
.copied:
    lea rdi, [L(0)]
    call buf_free
.done:
    LEAVE

; fuzzy_next: in rdi = FUZ*     out rax = offset, rdx = length matched there; rax = -1
PRIV fuzzy_next
    ENTER 32
    mov rbx, rdi
    mov r12, [rbx + FUZ.base + STR.ptr]
    mov r13, [rbx + FUZ.base + STR.len]
.again:
    cmp qword [rbx + FUZ.needle + BUF.len], 0
    je .none                        ; white space alone normalizes to nothing: everywhere
    mov rax, [rbx + FUZ.from]
    cmp rax, r13
    ja .none
    lea rdi, [r12 + rax]
    mov rsi, r13
    sub rsi, rax
    mov rdx, [rbx + FUZ.needle + BUF.ptr]
    mov rcx, [rbx + FUZ.needle + BUF.len]
    call str_find
    test rax, rax
    js .none
    add rax, [rbx + FUZ.from]
    mov r14, rax                    ; at
    mov r15, [rbx + FUZ.needle + BUF.len]   ; length
    lea rdx, [rax + 1]
    cmp rax, r13
    jae .stepped
    lea rdi, [r12 + rax]
    lea rsi, [r12 + r13]
    call utf8_decode
    add rdx, r14
.stepped:
    mov [rbx + FUZ.from], rdx
    lea rax, [r14 + r15]            ; end
    cmp qword [rbx + FUZ.whole], 0
    je .ends
    cmp rax, r13
    je .ends
    cmp byte [r12 + rax], 10
    jne .again
.ends:
    mov rcx, [rbx + FUZ.indent + BUF.len]
    test rcx, rcx
    jz .length
    cmp rax, r13
    je .length
    cmp byte [r12 + rax], 10
    je .length
    lea rdi, [r12 + rax]
    mov rsi, r13
    sub rsi, rax
    mov rdx, [rbx + FUZ.indent + BUF.ptr]
    mov rcx, [rbx + FUZ.indent + BUF.len]
    call str_starts
    test eax, eax
    jz .again
    add r15, [rbx + FUZ.indent + BUF.len]
.length:
    mov rdi, r12
    mov rsi, r13
    mov rdx, r14
    mov rcx, r15
    call whole
    test eax, eax
    jz .again
    mov rax, r14
    mov rdx, r15
    LEAVE
.none:
    mov rax, -1
    LEAVE

; fuzzy_scan: how often `old` occurs in the normalized text.
; in  rdi, rsi = normalized, rdx, rcx = old     out rax = count, rdx = first, rcx = length
PRIV fuzzy_scan
    ENTER FUZ_size + 32
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    mov r14, rcx
    lea rdi, [L(32)]
    mov esi, FUZ_size
    call mem_zero
    lea rdi, [L(32)]
    mov rsi, rbx
    mov rdx, r12
    mov rcx, r13
    mov r8, r14
    call fuzzy_init
    xor r15d, r15d
    mov qword [L(0)], -1
    mov qword [L(8)], 0
.next:
    lea rdi, [L(32)]
    call fuzzy_next
    test rax, rax
    js .done
    test r15, r15
    jnz .count
    mov [L(0)], rax
    mov [L(8)], rdx
.count:
    inc r15
    jmp .next
.done:
    lea rdi, [L(32 + FUZ.needle)]
    call buf_free
    lea rdi, [L(32 + FUZ.indent)]
    call buf_free
    mov rax, r15
    mov rdx, [L(0)]
    mov rcx, [L(8)]
    LEAVE

; by_start: order of two hits.  in rdi, rsi = HIT*     out eax
PRIV by_start
    mov rax, [rdi + HIT.start]
    xor ecx, ecx
    cmp rax, [rsi + HIT.start]
    seta cl
    mov eax, ecx
    sbb eax, 0
    ret

; tool_edit_apply: the file with every edit applied.
; in  rdi = ARENA*, rsi, rdx = original (LF), rcx = edit rows, r8 = count, r9 = STR* path
; out rax, rdx = new text; rax = -E_MSG
FUNC tool_edit_apply
    ENTER 176
    %define v_tool_edit_apply_arena  L(0)
    %define v_tool_edit_apply_rows   L(8)
    %define v_tool_edit_apply_count  L(16)
    %define v_tool_edit_apply_name   L(24)
    %define v_tool_edit_apply_norm   L(32)           ; BUF
    %define v_tool_edit_apply_hits   L(56)
    %define v_tool_edit_apply_needed L(64)
    %define v_tool_edit_apply_i      L(72)
    %define v_tool_edit_apply_found  L(80)
    %define v_tool_edit_apply_first  L(88)
    %define v_tool_edit_apply_at     L(96)
    %define v_tool_edit_apply_alen   L(104)
    %define v_tool_edit_apply_near   L(112)
    %define v_tool_edit_apply_outb   L(120)          ; BUF
    %define v_tool_edit_apply_needle_len L(144)
    %define v_tool_edit_apply_start  L(152)
    mov [v_tool_edit_apply_arena], rdi
    mov r12, rsi                    ; original
    mov r13, rdx
    mov [v_tool_edit_apply_rows], rcx
    mov [v_tool_edit_apply_count], r8
    mov [v_tool_edit_apply_name], r9
    xor eax, eax
    mov [v_tool_edit_apply_norm], rax
    mov [v_tool_edit_apply_norm + 8], rax
    mov [v_tool_edit_apply_norm + 16], rax
    mov [v_tool_edit_apply_outb], rax
    mov [v_tool_edit_apply_outb + 8], rax
    mov [v_tool_edit_apply_outb + 16], rax
    ; no old text may be empty
    xor r14d, r14d
    mov r15, rcx
.empty:
    cmp r14, [v_tool_edit_apply_count]
    jae .none_empty
    cmp qword [r15 + ROW.old + STR.len], 0
    je .is_empty
    add r15, ROW_size
    inc r14
    jmp .empty
.is_empty:
    mov rax, [v_tool_edit_apply_name]
    mov rcx, [rax + STR.ptr]
    mov rdx, [rax + STR.len]
    cmp qword [v_tool_edit_apply_count], 1
    jne .empty_many
    ERRF "oldText must not be empty in %s.", rcx, rdx
    jmp .out
.empty_many:
    ERRF "edits[%u].oldText must not be empty in %s.", r14, rcx, rdx
    jmp .out
.none_empty:
    lea rdi, [v_tool_edit_apply_norm]
    mov rsi, r12
    mov rdx, r13
    call fuzzy
    lea rdi, [v_tool_edit_apply_norm]
    mov esi, 1
    call buf_reserve
    mov byte [rax], 0
    mov rdi, [v_tool_edit_apply_arena]
    imul rsi, [v_tool_edit_apply_count], HIT_size
    call arena_alloc
    mov [v_tool_edit_apply_hits], rax
    ; does any edit need the normalized text?
    mov qword [v_tool_edit_apply_needed], 0
    xor r14d, r14d
    mov r15, [v_tool_edit_apply_rows]
.need:
    cmp r14, [v_tool_edit_apply_count]
    jae .needed_known
    mov rdi, r12
    mov rsi, r13
    mov rdx, [r15 + ROW.old + STR.ptr]
    mov rcx, [r15 + ROW.old + STR.len]
    call count_exact
    test rax, rax
    jnz .need_next
    mov rdi, [v_tool_edit_apply_norm + BUF.ptr]
    mov rsi, [v_tool_edit_apply_norm + BUF.len]
    mov rdx, [r15 + ROW.old + STR.ptr]
    mov rcx, [r15 + ROW.old + STR.len]
    call fuzzy_scan
    test rax, rax
    jz .need_next
    mov qword [v_tool_edit_apply_needed], 1
    jmp .needed_known
.need_next:
    add r15, ROW_size
    inc r14
    jmp .need
.needed_known:
    xor r14d, r14d                  ; edit
    mov r15, [v_tool_edit_apply_rows]
.edit:
    cmp r14, [v_tool_edit_apply_count]
    jae .matched
    mov qword [v_tool_edit_apply_outb + 8], 0
    lea rdi, [v_tool_edit_apply_outb]
    mov rsi, [r15 + ROW.old + STR.ptr]
    mov rdx, [r15 + ROW.old + STR.len]
    call fuzzy
    mov rax, [v_tool_edit_apply_outb + 8]
    mov [v_tool_edit_apply_needle_len], rax
    mov qword [v_tool_edit_apply_outb + 8], 0
    mov rdi, r12
    mov rsi, r13
    mov rdx, [r15 + ROW.old + STR.ptr]
    mov rcx, [r15 + ROW.old + STR.len]
    call count_exact
    mov [v_tool_edit_apply_found], rax
    mov [v_tool_edit_apply_first], rdx
    ; white space alone is matched only as written
    mov rcx, [v_tool_edit_apply_needle_len]
    or rcx, rax
    jz .missing
    ; where the edit applies in the normalized text, when it is not there as written
    mov qword [v_tool_edit_apply_near], 0
    test rax, rax
    jnz .counting
    cmp qword [v_tool_edit_apply_needed], 0
    je .counting
    mov rdi, [v_tool_edit_apply_norm + BUF.ptr]
    mov rsi, [v_tool_edit_apply_norm + BUF.len]
    mov rdx, [r15 + ROW.old + STR.ptr]
    mov rcx, [r15 + ROW.old + STR.len]
    call count_exact
    test rax, rax
    jz .near_fuzzy
    mov [v_tool_edit_apply_at], rdx
    mov rax, [r15 + ROW.old + STR.len]
    mov [v_tool_edit_apply_alen], rax
    mov qword [v_tool_edit_apply_near], 1
    jmp .counting
.near_fuzzy:
    mov rdi, [v_tool_edit_apply_norm + BUF.ptr]
    mov rsi, [v_tool_edit_apply_norm + BUF.len]
    mov rdx, [r15 + ROW.old + STR.ptr]
    mov rcx, [r15 + ROW.old + STR.len]
    call fuzzy_scan
    test rax, rax
    jz .counting
    mov [v_tool_edit_apply_at], rdx
    mov [v_tool_edit_apply_alen], rcx
    mov qword [v_tool_edit_apply_near], 1
.counting:
    mov rbx, [v_tool_edit_apply_found]
    cmp rbx, 1
    ja .several
    jne .by_normalized
    cmp qword [v_tool_edit_apply_needed], 0
    je .unique
    cmp qword [v_tool_edit_apply_needle_len], 0
    je .unique
.by_normalized:
    mov rdi, [v_tool_edit_apply_norm + BUF.ptr]
    mov rsi, [v_tool_edit_apply_norm + BUF.len]
    mov rdx, [r15 + ROW.old + STR.ptr]
    mov rcx, [r15 + ROW.old + STR.len]
    call fuzzy_scan
    mov rbx, rax
    cmp qword [v_tool_edit_apply_needed], 0
    je .counted
    mov rdi, [v_tool_edit_apply_norm + BUF.ptr]
    mov rsi, [v_tool_edit_apply_norm + BUF.len]
    mov rdx, [r15 + ROW.old + STR.ptr]
    mov rcx, [r15 + ROW.old + STR.len]
    call count_exact
    cmp rax, rbx
    cmova rbx, rax
.counted:
    cmp rbx, 1
    ja .several
.unique:
    cmp qword [v_tool_edit_apply_found], 1
    jne .use_near
    mov rax, [v_tool_edit_apply_first]
    mov rdx, rax
    add rdx, [r15 + ROW.old + STR.len]
    jmp .span
.use_near:
    cmp qword [v_tool_edit_apply_near], 0
    je .missing
    mov rax, [r15 + ROW.old + STR.ptr]
    xor ecx, ecx
    cmp byte [rax], 10
    sete cl
    mov rdi, r12
    mov rsi, r13
    mov rdx, [v_tool_edit_apply_at]
    call original_offset
    test rax, rax
    js .missing
    mov [v_tool_edit_apply_start], rax
    ; white space at a line end goes with the match only when oldText names it
    xor ebx, ebx
    mov rax, [r15 + ROW.old + STR.ptr]
    add rax, [r15 + ROW.old + STR.len]
    cmp byte [rax - 1], 10
    je .named
    mov rdi, [r15 + ROW.old + STR.ptr]
    mov rsi, [r15 + ROW.old + STR.len]
    call tool_nfkc_last
    test eax, eax
    js .named
    mov edi, eax
    call ignored_at_end
    mov ebx, eax
.named:
    mov rdi, r12
    mov rsi, r13
    mov rdx, [v_tool_edit_apply_at]
    add rdx, [v_tool_edit_apply_alen]
    mov rcx, rbx
    call original_offset
    test rax, rax
    js .missing
    mov rdx, rax
    mov rax, [v_tool_edit_apply_start]
.span:
    imul rcx, r14, HIT_size
    add rcx, [v_tool_edit_apply_hits]
    mov [rcx + HIT.start], rax
    mov [rcx + HIT.end], rdx
    mov [rcx + HIT.index], r14
    mov rax, [r15 + ROW.new + STR.ptr]
    mov [rcx + HIT.new + STR.ptr], rax
    mov rax, [r15 + ROW.new + STR.len]
    mov [rcx + HIT.new + STR.len], rax
    add r15, ROW_size
    inc r14
    jmp .edit
.missing:
    mov rax, [v_tool_edit_apply_name]
    mov rcx, [rax + STR.ptr]
    mov rdx, [rax + STR.len]
    cmp qword [v_tool_edit_apply_count], 1
    jne .missing_many
    ERRF "Could not find the exact text in %s. The old text must match exactly including all whitespace and newlines.", rcx, rdx
    jmp .free
.missing_many:
    ERRF "Could not find edits[%u] in %s. The oldText must match exactly including all whitespace and newlines.", r14, rcx, rdx
    jmp .free
.several:
    mov rax, [v_tool_edit_apply_name]
    mov rcx, [rax + STR.ptr]
    mov rdx, [rax + STR.len]
    cmp qword [v_tool_edit_apply_count], 1
    jne .several_many
    ERRF "Found %u occurrences of the text in %s. The text must be unique. Please provide more context to make it unique.", rbx, rcx, rdx
    jmp .free
.several_many:
    ERRF "Found %u occurrences of edits[%u] in %s. Each oldText must be unique. Please provide more context to make it unique.", rbx, r14, rcx, rdx
    jmp .free
.matched:
    mov rdi, [v_tool_edit_apply_hits]
    mov rsi, [v_tool_edit_apply_count]
    mov edx, HIT_size
    lea rcx, [by_start]
    xor r8d, r8d
    call mem_sort
    mov r15, [v_tool_edit_apply_hits]
    mov r14d, 1
.overlap:
    cmp r14, [v_tool_edit_apply_count]
    jae .apart
    mov rax, [r15 + HIT.end]
    cmp rax, [r15 + HIT_size + HIT.start]
    ja .overlapping
    add r15, HIT_size
    inc r14
    jmp .overlap
.overlapping:
    mov rax, [v_tool_edit_apply_name]
    mov rcx, [rax + STR.ptr]
    mov rdx, [rax + STR.len]
    mov r8, [r15 + HIT.index]
    mov r9, [r15 + HIT_size + HIT.index]
    ERRF "edits[%u] and edits[%u] overlap in %s. Merge them into one edit or target disjoint regions.", r8, r9, rcx, rdx
    jmp .free
.apart:
    mov qword [v_tool_edit_apply_outb + 8], 0
    xor ebx, ebx                    ; cursor
    xor r14d, r14d
    mov r15, [v_tool_edit_apply_hits]
.splice:
    cmp r14, [v_tool_edit_apply_count]
    jae .tail
    lea rdi, [v_tool_edit_apply_outb]
    lea rsi, [r12 + rbx]
    mov rdx, [r15 + HIT.start]
    sub rdx, rbx
    jb .skip_gap
    call buf_append
.skip_gap:
    lea rdi, [v_tool_edit_apply_outb]
    mov rsi, [r15 + HIT.new + STR.ptr]
    mov rdx, [r15 + HIT.new + STR.len]
    call buf_append
    mov rbx, [r15 + HIT.end]
    add r15, HIT_size
    inc r14
    jmp .splice
.tail:
    lea rdi, [v_tool_edit_apply_outb]
    lea rsi, [r12 + rbx]
    mov rdx, r13
    sub rdx, rbx
    call buf_append
    mov rdi, [v_tool_edit_apply_outb + BUF.ptr]
    mov rsi, [v_tool_edit_apply_outb + BUF.len]
    mov rdx, r12
    mov rcx, r13
    call str_eq
    test eax, eax
    jnz .same
    mov rdi, [v_tool_edit_apply_arena]
    lea rsi, [v_tool_edit_apply_outb]
    call buf_dup
    mov rbx, rax
    mov r12, rdx
    lea rdi, [v_tool_edit_apply_norm]
    call buf_free
    lea rdi, [v_tool_edit_apply_outb]
    call buf_free
    mov rax, rbx
    mov rdx, r12
    LEAVE
.same:
    mov rax, [v_tool_edit_apply_name]
    mov rcx, [rax + STR.ptr]
    mov rdx, [rax + STR.len]
    cmp qword [v_tool_edit_apply_count], 1
    jne .same_many
    ERRF "No changes made to %s. The replacement produced identical content. This might indicate an issue with special characters or the text not existing as expected.", rcx, rdx
    jmp .free
.same_many:
    ERRF "No changes made to %s. The replacements produced identical content.", rcx, rdx
.free:
    mov rbx, rax
    lea rdi, [v_tool_edit_apply_norm]
    call buf_free
    lea rdi, [v_tool_edit_apply_outb]
    call buf_free
    mov rax, rbx
.out:
    LEAVE

; ---------------------------------------------------------------------------
; The line diff
; ---------------------------------------------------------------------------

; split_lines: rows of STR, one for each line, its newline included.
; in  rdi = ARENA*, rsi, rdx = text, ecx = 1 to leave line ends out ("\n" and "\r\n")
; out rax = rows, rdx = count
PRIV split_lines
    ENTER 16
    mov r12, rsi
    lea r13, [rsi + rdx]
    mov r14d, ecx
    ; count them first
    mov rax, rsi
    xor ebx, ebx
.count:
    cmp rax, r13
    jae .counted
    cmp byte [rax], 10
    sete cl
    movzx ecx, cl
    add rbx, rcx
    inc rax
    jmp .count
.counted:
    inc rbx
    imul rsi, rbx, STR_size
    call arena_alloc
    mov r15, rax
    mov [L(0)], rax
    xor ebx, ebx
.line:
    cmp r12, r13
    jae .done
    mov rax, r12
.find:
    cmp rax, r13
    jae .last
    cmp byte [rax], 10
    je .found
    inc rax
    jmp .find
.found:
    lea rcx, [rax + 1]              ; the next line
    test r14d, r14d
    jz .with_end
    cmp rax, r12
    jbe .take
    cmp byte [rax - 1], 13
    jne .take
    dec rax
    jmp .take
.with_end:
    mov rax, rcx
.take:
    mov [r15 + STR.ptr], r12
    sub rax, r12
    mov [r15 + STR.len], rax
    mov r12, rcx
    jmp .added
.last:
    mov [r15 + STR.ptr], r12
    sub rax, r12
    mov [r15 + STR.len], rax
    mov r12, r13
.added:
    add r15, STR_size
    inc rbx
    jmp .line
.done:
    mov rax, [L(0)]
    mov rdx, rbx
    LEAVE

; same_line: is old line rdi equal to new line rsi?  out eax. Keeps r8-r11.
PRIV same_line
    push r8
    push r9
    push r10
    mov rax, rdi
    shl rax, 4
    add rax, [diff_old]
    shl rsi, 4
    add rsi, [diff_new]
    mov rdi, [rax + STR.ptr]
    mov rdx, [rsi + STR.ptr]
    mov rcx, [rsi + STR.len]
    mov rsi, [rax + STR.len]
    call str_eq
    pop r10
    pop r9
    pop r8
    ret

; path_add: lengthen a path by a step.  in rbx = DPATH*, r12d = tag, r13d = length
PRIV path_add
    test r13d, r13d
    jz .none
    push r14
    push r15
    sub rsp, 8
    mov r14d, [rbx + DPATH.end]     ; previous
    mov r15d, r13d                  ; length
    test r14d, r14d
    jz .new
    imul eax, r14d, COMP_size
    add rax, [comps + BUF.ptr]
    cmp [rax + COMP.tag], r12d
    jne .new
    add r15d, [rax + COMP.len]
    mov r14d, [rax + COMP.prev]
.new:
    mov rax, [comps + BUF.len]
    xor edx, edx
    mov ecx, COMP_size
    div rcx
    mov [rbx + DPATH.end], eax
    lea rdi, [comps]
    mov esi, COMP_size
    call buf_reserve
    mov [rax + COMP.prev], r14d
    mov [rax + COMP.tag], r12d
    mov [rax + COMP.len], r15d
    add qword [comps + BUF.len], COMP_size
    add rsp, 8
    pop r15
    pop r14
.none:
    ret

; advance_equal: follow the common lines.  in rbx = DPATH*
PRIV advance_equal
    push r12
    push r13
    push r14
    xor r14d, r14d
.next:
    mov edi, [rbx + DPATH.old]
    add rdi, r14
    cmp rdi, [diff_old_n]
    jae .done
    mov esi, [rbx + DPATH.new]
    add rsi, r14
    cmp rsi, [diff_new_n]
    jae .done
    call same_line
    test eax, eax
    jz .done
    inc r14
    jmp .next
.done:
    add [rbx + DPATH.old], r14d
    add [rbx + DPATH.new], r14d
    mov r12d, OP_EQUAL
    mov r13d, r14d
    call path_add
    pop r14
    pop r13
    pop r12
    ret

; emit: append a step to a BUF of DOP.  in rdi = BUF*, rsi = tag, rdx = old, rcx = new,
; r8 = length
PRIV emit
    push r8
    push rcx
    push rdx
    push rsi
    mov rsi, rsp
    mov edx, DOP_size
    sub rsp, 8
    call buf_append
    add rsp, 8 + DOP_size
    ret

; operations: the steps of a path, oldest first.  in rdi = BUF* out, esi = last component
PRIV operations
    ENTER 32
    mov rbx, rdi
    xor eax, eax
    mov [L(0)], rax                 ; BUF of component indices, newest first
    mov [L(8)], rax
    mov [L(16)], rax
    mov r12d, esi
.chain:
    test r12d, r12d
    jz .walk
    lea rdi, [L(0)]
    mov esi, 4
    call buf_reserve
    mov [rax], r12d
    add qword [L(8)], 4
    imul eax, r12d, COMP_size
    add rax, [comps + BUF.ptr]
    mov r12d, [rax + COMP.prev]
    jmp .chain
.walk:
    xor r14d, r14d                  ; old index
    xor r15d, r15d                  ; new index
    mov r13, [L(8)]
.op:
    test r13, r13
    jz .done
    sub r13, 4
    mov rax, [L(0)]
    mov eax, [rax + r13]
    imul eax, eax, COMP_size
    add rax, [comps + BUF.ptr]
    mov esi, [rax + COMP.tag]
    mov r12d, [rax + COMP.len]
    mov rdi, rbx
    mov rdx, r14
    mov rcx, r15
    mov r8, r12
    push rsi
    push rsi
    call emit
    pop rsi
    pop rsi
    cmp esi, OP_INSERT
    je .no_old
    add r14, r12
.no_old:
    cmp esi, OP_DELETE
    je .op
    add r15, r12
    jmp .op
.done:
    lea rdi, [L(0)]
    call buf_free
    LEAVE

; replaced_block: keep the shared first and last lines and replace everything between.
; in  rdi = BUF* out
PRIV replaced_block
    ENTER 16
    mov rbx, rdi
    xor r12d, r12d                  ; prefix
.prefix:
    cmp r12, [diff_old_n]
    jae .prefixed
    cmp r12, [diff_new_n]
    jae .prefixed
    mov rdi, r12
    mov rsi, r12
    call same_line
    test eax, eax
    jz .prefixed
    inc r12
    jmp .prefix
.prefixed:
    xor r13d, r13d                  ; suffix
.suffix:
    mov rdi, [diff_old_n]
    sub rdi, r13
    cmp rdi, r12
    jbe .suffixed
    mov rsi, [diff_new_n]
    sub rsi, r13
    cmp rsi, r12
    jbe .suffixed
    dec rdi
    dec rsi
    call same_line
    test eax, eax
    jz .suffixed
    inc r13
    jmp .suffix
.suffixed:
    mov r14, [diff_old_n]
    sub r14, r12
    sub r14, r13                    ; deleted
    mov r15, [diff_new_n]
    sub r15, r12
    sub r15, r13                    ; inserted
    test r12, r12
    jz .delete
    mov rdi, rbx
    mov esi, OP_EQUAL
    xor edx, edx
    xor ecx, ecx
    mov r8, r12
    call emit
.delete:
    test r14, r14
    jz .insert
    mov rdi, rbx
    mov esi, OP_DELETE
    mov rdx, r12
    mov rcx, r12
    mov r8, r14
    call emit
.insert:
    test r15, r15
    jz .rest
    mov rdi, rbx
    mov esi, OP_INSERT
    lea rdx, [r12 + r14]
    mov rcx, r12
    mov r8, r15
    call emit
.rest:
    test r13, r13
    jz .done
    mov rdi, rbx
    mov esi, OP_EQUAL
    lea rdx, [r12 + r14]
    lea rcx, [r12 + r15]
    mov r8, r13
    call emit
.done:
    LEAVE

; line_operations: the diff of diff_old and diff_new, appended to a BUF of DOP.
; in  rdi = BUF*
PRIV line_operations
    ENTER 128
    %define v_line_operations_outb   L(0)
    %define v_line_operations_paths  L(8)            ; DPATH rows, indexed by diagonal + base
    %define v_line_operations_bytes  L(16)
    %define v_line_operations_base   L(24)
    %define v_line_operations_limit  L(32)           ; most edits searched
    %define v_line_operations_edits  L(40)
    %define v_line_operations_min    L(48)
    %define v_line_operations_max    L(56)
    %define v_line_operations_diag   L(64)
    %define v_line_operations_tmp    L(72)           ; DPATH
    mov [v_line_operations_outb], rdi
    mov qword [comps + BUF.len], 0
    lea rdi, [comps]
    xor esi, esi
    mov edx, COMP_size
    call buf_fill                   ; component 0 means none
    mov rax, [diff_old_n]
    add rax, [diff_new_n]
    mov ecx, MAX_EDITS_SEARCH
    cmp rax, rcx
    cmova rax, rcx
    mov [v_line_operations_limit], rax
    lea rcx, [rax + 2]
    mov [v_line_operations_base], rcx
    lea rdi, [rcx * 2 + 1]
    shl rdi, 4
    mov [v_line_operations_bytes], rdi
    call mem_map
    mov [v_line_operations_paths], rax
    ; the path without edits
    mov rbx, [v_line_operations_base]
    shl rbx, 4
    add rbx, rax
    call advance_equal
    mov dword [rbx + DPATH.valid], 1
    mov eax, [rbx + DPATH.old]
    cmp rax, [diff_old_n]
    jne .search
    mov eax, [rbx + DPATH.new]
    cmp rax, [diff_new_n]
    je .found
.search:
    mov rax, [diff_new_n]
    neg rax
    mov [v_line_operations_min], rax
    mov rax, [diff_old_n]
    mov [v_line_operations_max], rax
    mov qword [v_line_operations_edits], 1
.round:
    mov r15, [v_line_operations_edits]
    cmp r15, [v_line_operations_limit]
    jg .give_up
    mov r14, [v_line_operations_min]
    mov rax, r15
    neg rax
    cmp r14, rax
    cmovl r14, rax                  ; first diagonal
    mov rax, r15
    sub rax, r14
    and eax, 1
    add r14, rax
    mov [v_line_operations_diag], r14
.diagonal:
    mov r14, [v_line_operations_diag]
    cmp r14, [v_line_operations_max]
    jg .round_done
    cmp r14, [v_line_operations_edits]
    jg .round_done
    mov rbx, r14
    add rbx, [v_line_operations_base]
    shl rbx, 4
    add rbx, [v_line_operations_paths]     ; this diagonal
    ; a deletion from the diagonal below (which is taken away), an insertion from above
    xor r12d, r12d                  ; delete path
    cmp dword [rbx - DPATH_size + DPATH.valid], 0
    je .no_delete
    mov dword [rbx - DPATH_size + DPATH.valid], 0
    mov eax, [rbx - DPATH_size + DPATH.old]
    cmp rax, [diff_old_n]
    jae .no_delete
    lea r12, [rbx - DPATH_size]
.no_delete:
    xor r13d, r13d                  ; insert path
    cmp dword [rbx + DPATH_size + DPATH.valid], 0
    je .choose
    mov eax, [rbx + DPATH_size + DPATH.new]
    cmp rax, [diff_new_n]
    jae .choose
    lea r13, [rbx + DPATH_size]
.choose:
    test r12, r12
    jz .take_insert
    test r13, r13
    jz .take_delete
    mov eax, [r12 + DPATH.old]
    cmp eax, [r13 + DPATH.old]
    jb .take_insert
.take_delete:
    mov eax, [r12 + DPATH.old]
    inc eax
    mov [rbx + DPATH.old], eax
    mov eax, [r12 + DPATH.new]
    mov [rbx + DPATH.new], eax
    mov eax, [r12 + DPATH.end]
    mov [rbx + DPATH.end], eax
    mov r12d, OP_DELETE
    jmp .step
.take_insert:
    test r13, r13
    jz .nothing
    mov eax, [r13 + DPATH.old]
    mov [rbx + DPATH.old], eax
    mov eax, [r13 + DPATH.new]
    inc eax
    mov [rbx + DPATH.new], eax
    mov eax, [r13 + DPATH.end]
    mov [rbx + DPATH.end], eax
    mov r12d, OP_INSERT
.step:
    mov r13d, 1
    call path_add
    call advance_equal
    mov dword [rbx + DPATH.valid], 1
    mov eax, [rbx + DPATH.old]
    cmp rax, [diff_old_n]
    jne .not_end
    mov eax, [rbx + DPATH.new]
    cmp rax, [diff_new_n]
    je .found
.not_end:
    mov eax, [rbx + DPATH.old]
    cmp rax, [diff_old_n]
    jne .old_left
    lea rax, [r14 - 1]
    cmp rax, [v_line_operations_max]
    jge .old_left
    mov [v_line_operations_max], rax
.old_left:
    mov eax, [rbx + DPATH.new]
    cmp rax, [diff_new_n]
    jne .next_diagonal
    lea rax, [r14 + 1]
    cmp rax, [v_line_operations_min]
    jle .next_diagonal
    mov [v_line_operations_min], rax
    jmp .next_diagonal
.nothing:
    mov dword [rbx + DPATH.valid], 0
.next_diagonal:
    add qword [v_line_operations_diag], 2
    jmp .diagonal
.round_done:
    inc qword [v_line_operations_edits]
    jmp .round
.found:
    mov rdi, [v_line_operations_outb]
    mov esi, [rbx + DPATH.end]
    call operations
    jmp .done
.give_up:
    mov rdi, [v_line_operations_outb]
    call replaced_block
.done:
    mov rdi, [v_line_operations_paths]
    mov rsi, [v_line_operations_bytes]
    call mem_unmap
    lea rdi, [comps]
    call buf_free
    LEAVE

; group_ops: the changes with `n` lines around them, as groups closed by OP_END rows
; (similar::group_diff_ops).  in rdi = BUF* of DOP (changed), rsi = BUF* out, edx = n
PRIV group_ops
    ENTER 48
    mov rbx, rsi
    movsx r15, edx
    mov r12, [rdi + BUF.ptr]
    mov r13, [rdi + BUF.len]
    add r13, r12
    cmp r12, r13
    je .out
    ; only n equal lines before the first change and after the last
    cmp qword [r12 + DOP.tag], OP_EQUAL
    jne .last
    mov rax, [r12 + DOP.len]
    sub rax, r15
    jbe .last
    add [r12 + DOP.old], rax
    add [r12 + DOP.new], rax
    sub [r12 + DOP.len], rax
.last:
    cmp qword [r13 - DOP_size + DOP.tag], OP_EQUAL
    jne .start
    mov rax, [r13 - DOP_size + DOP.len]
    sub rax, r15
    jbe .start
    sub [r13 - DOP_size + DOP.len], rax
.start:
    xor r14d, r14d                  ; rows in the pending group
    mov qword [L(0)], 0             ; whether its only row is equal lines
.next:
    cmp r12, r13
    jae .end
    cmp qword [r12 + DOP.tag], OP_EQUAL
    jne .push
    mov rax, [r12 + DOP.len]
    lea rcx, [r15 * 2]
    cmp rax, rcx
    jbe .push
    ; a long unchanged run ends one group and starts the next
    mov rdi, rbx
    mov esi, OP_EQUAL
    mov rdx, [r12 + DOP.old]
    mov rcx, [r12 + DOP.new]
    mov r8, r15
    call emit
    mov rdi, rbx
    mov esi, OP_END
    xor edx, edx
    xor ecx, ecx
    xor r8d, r8d
    call emit
    mov rax, [r12 + DOP.len]
    sub rax, r15                    ; offset
    mov r8, [r12 + DOP.len]
    sub r8, rax
    mov rdx, [r12 + DOP.old]
    add rdx, rax
    mov rcx, [r12 + DOP.new]
    add rcx, rax
    mov rdi, rbx
    mov esi, OP_EQUAL
    call emit
    mov r14d, 1
    mov qword [L(0)], 1
    add r12, DOP_size
    jmp .next
.push:
    mov rdi, rbx
    mov rsi, r12
    mov edx, DOP_size
    call buf_append
    cmp qword [r12 + DOP.tag], OP_EQUAL
    sete al
    movzx eax, al
    test r14, r14
    jz .first
    xor eax, eax
.first:
    mov [L(0)], rax
    inc r14
    add r12, DOP_size
    jmp .next
.end:
    test r14, r14
    jz .out
    cmp qword [L(0)], 0
    jne .drop
    mov rdi, rbx
    mov esi, OP_END
    xor edx, edx
    xor ecx, ecx
    xor r8d, r8d
    call emit
    LEAVE
.drop:
    sub qword [rbx + BUF.len], DOP_size
.out:
    LEAVE

; set_lines: make two texts the sides of the next diff.
; in  rdi = ARENA*, rsi, rdx = old, rcx, r8 = new, r9d = 1 to leave line ends out
PRIV set_lines
    ENTER 16
    mov rbx, rdi
    mov r12, rcx
    mov r13, r8
    mov r14, r9
    mov ecx, r9d
    call split_lines
    mov [diff_old], rax
    mov [diff_old_n], rdx
    mov rdi, rbx
    mov rsi, r12
    mov rdx, r13
    mov ecx, r14d
    call split_lines
    mov [diff_new], rax
    mov [diff_new_n], rdx
    LEAVE

; newlines: in rdi, rsi = text      out rax = how many
PRIV newlines
    xor eax, eax
    xor ecx, ecx
.next:
    cmp rcx, rsi
    jae .out
    cmp byte [rdi + rcx], 10
    sete dl
    movzx edx, dl
    add rax, rdx
    inc rcx
    jmp .next
.out:
    ret

; marker: append " <blank number> ...".  in rdi = BUF*, rsi = width
PRIV marker
    push rbx
    push r12
    sub rsp, 8
    mov rbx, rdi
    mov r12, rsi
    cmp qword [rbx + BUF.len], 0
    je .first
    mov esi, 10
    call buf_byte
.first:
    mov rdi, rbx
    mov esi, ' '
    lea rdx, [r12 + 1]
    call buf_fill
    mov rdi, rbx
    LSTR rsi, rdx, " ..."
    call buf_append
    add rsp, 8
    pop r12
    pop rbx
    ret

; tool_edit_details: {diff, patch, firstChangedLine} of a change, in an arena.
; in  rdi = ARENA*, rsi = STR* path, rdx, rcx = old, r8, r9 = new      out rax = node
FUNC tool_edit_details
    ENTER 208
    %define v_tool_edit_details_arena  L(0)
    %define v_tool_edit_details_name   L(8)
    %define v_tool_edit_details_width  L(16)
    %define v_tool_edit_details_ops    L(24)           ; BUF
    %define v_tool_edit_details_groups L(48)           ; BUF
    %define v_tool_edit_details_disp   L(72)           ; BUF
    %define v_tool_edit_details_patch  L(96)           ; BUF
    %define v_tool_edit_details_first  L(120)
    %define v_tool_edit_details_prev   L(128)
    %define v_tool_edit_details_next_new L(136)
    %define v_tool_edit_details_line   L(144)
    %define v_tool_edit_details_sign   L(152)
    %define v_tool_edit_details_i      L(160)
    %define v_tool_edit_details_digits L(168)          ; 24 bytes
    mov [v_tool_edit_details_arena], rdi
    mov [v_tool_edit_details_name], rsi
    mov r12, rdx
    mov r13, rcx
    mov r14, r8
    mov r15, r9
    lea rdi, [v_tool_edit_details_ops]
    mov esi, 96
    call mem_zero
    mov rdi, r12
    mov rsi, r13
    call newlines
    mov rbx, rax
    mov rdi, r14
    mov rsi, r15
    call newlines
    cmp rax, rbx
    cmova rbx, rax
    lea rsi, [rbx + 1]
    lea rdi, [v_tool_edit_details_digits]
    call u64_text
    mov [v_tool_edit_details_width], rdx
    mov rdi, [v_tool_edit_details_arena]
    mov rsi, r12
    mov rdx, r13
    mov rcx, r14
    mov r8, r15
    xor r9d, r9d
    call set_lines
    lea rdi, [v_tool_edit_details_ops]
    call line_operations
    lea rdi, [v_tool_edit_details_ops]
    lea rsi, [v_tool_edit_details_groups]
    mov edx, CONTEXT
    call group_ops
    mov rax, [v_tool_edit_details_name]
    mov r12, [rax + STR.ptr]
    mov r13, [rax + STR.len]
    lea rbx, [v_tool_edit_details_patch]
    BFMT rbx, `--- %s\n+++ %s\n`, r12, r13, r12, r13
    mov qword [v_tool_edit_details_first], 0
    mov qword [v_tool_edit_details_prev], 0
    mov r15, [v_tool_edit_details_groups + BUF.ptr]
.group:
    mov rax, [v_tool_edit_details_groups + BUF.ptr]
    add rax, [v_tool_edit_details_groups + BUF.len]
    cmp r15, rax
    jae .grouped
    mov r14, r15                    ; find the last row of the group
.end:
    cmp qword [r14 + DOP_size + DOP.tag], OP_END
    je .ended
    add r14, DOP_size
    jmp .end
.ended:
    mov r8, [r15 + DOP.old]         ; old start
    mov r9, [r15 + DOP.new]         ; new start
    mov r10, [r14 + DOP.old]        ; old end
    cmp qword [r14 + DOP.tag], OP_INSERT
    je .old_end
    add r10, [r14 + DOP.len]
.old_end:
    mov r11, [r14 + DOP.new]
    cmp qword [r14 + DOP.tag], OP_DELETE
    je .new_end
    add r11, [r14 + DOP.len]
.new_end:
    mov r12, r10
    sub r12, r8                     ; old count
    mov r13, r11
    sub r13, r9                     ; new count
    mov [v_tool_edit_details_line], r10
    mov [v_tool_edit_details_i], r8
    lea rax, [r9 + 1]
    mov [v_tool_edit_details_next_new], rax
    xor eax, eax
    test r12, r12
    setnz al
    add r8, rax
    xor eax, eax
    test r13, r13
    setnz al
    add r9, rax
    lea rbx, [v_tool_edit_details_patch]
    BFMT rbx, `@@ -%u,%u +%u,%u @@\n`, r8, r12, r9, r13
    mov rax, [v_tool_edit_details_i]
    cmp rax, [v_tool_edit_details_prev]
    jbe .no_marker
    lea rdi, [v_tool_edit_details_disp]
    mov rsi, [v_tool_edit_details_width]
    call marker
.no_marker:
    mov rax, [v_tool_edit_details_line]
    mov [v_tool_edit_details_prev], rax
.op:
    xor ebx, ebx                    ; line within the step
.change:
    cmp rbx, [r15 + DOP.len]
    jae .op_done
    mov r8, [r15 + DOP.old]
    mov r9, [diff_old]
    mov eax, ' '
    cmp qword [r15 + DOP.tag], OP_DELETE
    mov ecx, '-'
    cmove eax, ecx
    cmp qword [r15 + DOP.tag], OP_INSERT
    jne .source
    mov r8, [r15 + DOP.new]
    mov r9, [diff_new]
    mov eax, '+'
.source:
    mov [v_tool_edit_details_sign], rax
    add r8, rbx                     ; index of the line
    lea r10, [r8 + 1]
    mov [v_tool_edit_details_line], r10
    shl r8, 4
    mov r12, [r9 + r8 + STR.ptr]
    mov r13, [r9 + r8 + STR.len]
    cmp eax, ' '
    je .numbered
    cmp qword [v_tool_edit_details_first], 0
    jne .numbered
    mov rcx, [v_tool_edit_details_next_new]
    mov [v_tool_edit_details_first], rcx
.numbered:
    cmp eax, '-'
    je .display
    inc qword [v_tool_edit_details_next_new]
.display:
    cmp qword [v_tool_edit_details_disp + BUF.len], 0
    je .first_line
    lea rdi, [v_tool_edit_details_disp]
    mov esi, 10
    call buf_byte
.first_line:
    lea rdi, [v_tool_edit_details_disp]
    mov rsi, [v_tool_edit_details_sign]
    call buf_byte
    lea rdi, [v_tool_edit_details_digits]
    mov rsi, [v_tool_edit_details_line]
    call u64_text
    mov r14, rax
    mov [v_tool_edit_details_i], rdx
    mov rdx, [v_tool_edit_details_width]
    sub rdx, [v_tool_edit_details_i]
    jbe .number
    lea rdi, [v_tool_edit_details_disp]
    mov esi, ' '
    call buf_fill
.number:
    lea rdi, [v_tool_edit_details_disp]
    mov rsi, r14
    mov rdx, [v_tool_edit_details_i]
    call buf_append
    lea rdi, [v_tool_edit_details_disp]
    mov esi, ' '
    call buf_byte
    xor r14d, r14d                  ; 1 when the line has no newline
    mov rdx, r13
    test rdx, rdx
    jz .unterminated
    cmp byte [r12 + rdx - 1], 10
    jne .unterminated
    dec rdx
    jmp .value
.unterminated:
    mov r14d, 1
.value:
    lea rdi, [v_tool_edit_details_disp]
    mov rsi, r12
    call buf_append
    lea rdi, [v_tool_edit_details_patch]
    mov rsi, [v_tool_edit_details_sign]
    call buf_byte
    lea rdi, [v_tool_edit_details_patch]
    mov rsi, r12
    mov rdx, r13
    call buf_append
    test r14d, r14d
    jz .next_change
    lea rdi, [v_tool_edit_details_patch]
    LSTR rsi, rdx, 10, "\ No newline at end of file", 10
    call buf_append
.next_change:
    inc rbx
    jmp .change
.op_done:
    add r15, DOP_size
    cmp qword [r15 + DOP.tag], OP_END
    jne .op
    add r15, DOP_size
    jmp .group
.grouped:
    mov rax, [v_tool_edit_details_prev]
    cmp rax, [diff_old_n]
    jae .build
    lea rdi, [v_tool_edit_details_disp]
    mov rsi, [v_tool_edit_details_width]
    call marker
.build:
    mov r12, [v_tool_edit_details_arena]
    mov rdi, r12
    call json_new_obj
    mov rbx, rax
    mov rdi, r12
    lea rsi, [v_tool_edit_details_disp]
    call buf_dup
    JSETS r12, rbx, "diff", rax, rdx
    mov rdi, r12
    lea rsi, [v_tool_edit_details_patch]
    call buf_dup
    JSETS r12, rbx, "patch", rax, rdx
    mov rdi, r12
    cmp qword [v_tool_edit_details_first], 0
    je .no_first
    mov rsi, [v_tool_edit_details_first]
    call json_new_i64
    jmp .put_first
.no_first:
    call json_new_null
.put_first:
    JSETN r12, rbx, "firstChangedLine", rax
    lea rdi, [v_tool_edit_details_ops]
    call buf_free
    lea rdi, [v_tool_edit_details_groups]
    call buf_free
    lea rdi, [v_tool_edit_details_disp]
    call buf_free
    lea rdi, [v_tool_edit_details_patch]
    call buf_free
    mov rax, rbx
    LEAVE

; tool_removed_added: a replaced file as an approval shows it: "- " removed, "+ " added
; and a few unchanged lines around them.
; in  rdi = ARENA*, rsi, rdx = old, rcx, r8 = new
; out rax, rdx = text; rax = 0 when no line differs
FUNC tool_removed_added
    ENTER 96
    %define v_tool_removed_added_arena  L(0)
    %define v_tool_removed_added_ops    L(8)            ; BUF
    %define v_tool_removed_added_groups L(32)           ; BUF
    %define v_tool_removed_added_outb   L(56)           ; BUF
    %define v_tool_removed_added_endl   L(80)
    mov [v_tool_removed_added_arena], rdi
    mov r12, rsi
    mov r13, rdx
    mov r14, rcx
    mov r15, r8
    lea rdi, [v_tool_removed_added_ops]
    mov esi, 72
    call mem_zero
    mov rdi, [v_tool_removed_added_arena]
    mov rsi, r12
    mov rdx, r13
    mov rcx, r14
    mov r8, r15
    mov r9d, 1
    call set_lines
    lea rdi, [v_tool_removed_added_ops]
    call line_operations
    lea rdi, [v_tool_removed_added_ops]
    lea rsi, [v_tool_removed_added_groups]
    mov edx, 3
    call group_ops
    mov r15, [v_tool_removed_added_groups + BUF.ptr]
    mov r14, r15
    add r14, [v_tool_removed_added_groups + BUF.len]
    xor ebx, ebx                    ; changes seen
    mov rax, r15
.any:
    cmp rax, r14
    jae .seen
    mov rcx, [rax + DOP.tag]
    cmp rcx, OP_DELETE
    je .changed
    cmp rcx, OP_INSERT
    jne .any_next
.changed:
    mov ebx, 1
.any_next:
    add rax, DOP_size
    jmp .any
.seen:
    xor r12d, r12d
    xor r13d, r13d
    test ebx, ebx
    jz .free
    mov qword [v_tool_removed_added_endl], 0
.group:
    cmp r15, r14
    jae .grouped
    mov rax, [r15 + DOP.old]
    cmp rax, [v_tool_removed_added_endl]
    jbe .op
    mov r8d, 1
    call .gap
.op:
    xor ebx, ebx
.change:
    cmp rbx, [r15 + DOP.len]
    jae .op_done
    mov r8, [r15 + DOP.old]
    mov r9, [diff_old]
    mov r12d, ' '
    cmp qword [r15 + DOP.tag], OP_DELETE
    mov eax, '-'
    cmove r12d, eax
    cmp qword [r15 + DOP.tag], OP_INSERT
    jne .source
    mov r8, [r15 + DOP.new]
    mov r9, [diff_new]
    mov r12d, '+'
.source:
    add r8, rbx
    shl r8, 4
    add r8, r9
    mov r13, r8
    call .newline
    lea rdi, [v_tool_removed_added_outb]
    mov esi, r12d
    call buf_byte
    lea rdi, [v_tool_removed_added_outb]
    mov esi, ' '
    call buf_byte
    lea rdi, [v_tool_removed_added_outb]
    mov rsi, [r13 + STR.ptr]
    mov rdx, [r13 + STR.len]
    call buf_append
    inc rbx
    jmp .change
.op_done:
    mov rax, [r15 + DOP.old]
    cmp qword [r15 + DOP.tag], OP_INSERT
    je .end_known
    add rax, [r15 + DOP.len]
.end_known:
    mov [v_tool_removed_added_endl], rax
    add r15, DOP_size
    cmp qword [r15 + DOP.tag], OP_END
    jne .op
    add r15, DOP_size
    jmp .group
.grouped:
    mov rax, [v_tool_removed_added_endl]
    cmp rax, [diff_old_n]
    jae .dup
    call .gap
.dup:
    mov rdi, [v_tool_removed_added_arena]
    lea rsi, [v_tool_removed_added_outb]
    call buf_dup
    mov r12, rax
    mov r13, rdx
.free:
    lea rdi, [v_tool_removed_added_ops]
    call buf_free
    lea rdi, [v_tool_removed_added_groups]
    call buf_free
    lea rdi, [v_tool_removed_added_outb]
    call buf_free
    mov rax, r12
    mov rdx, r13
    LEAVE
.newline:
    cmp qword [v_tool_removed_added_outb + 8], 0
    je .newline_done
    sub rsp, 8
    lea rdi, [v_tool_removed_added_outb]
    mov esi, 10
    call buf_byte
    add rsp, 8
.newline_done:
    ret
.gap:
    sub rsp, 8
    call .newline
    lea rdi, [v_tool_removed_added_outb]
    LSTR rsi, rdx, "  ..."
    call buf_append
    add rsp, 8
    ret

; ---------------------------------------------------------------------------
; Line endings
; ---------------------------------------------------------------------------

; next_ending: the next line break of a text.
; in  rdi = position, rsi = end
; out rax = its kind (1 "\n", 2 "\r\n", 3 "\r") or 0, rdx = the position after it
PRIV next_ending
.next:
    cmp rdi, rsi
    jae .none
    cmp byte [rdi], 10
    je .lf
    cmp byte [rdi], 13
    je .cr
    inc rdi
    jmp .next
.lf:
    mov eax, 1
    lea rdx, [rdi + 1]
    ret
.cr:
    mov eax, 3
    lea rdx, [rdi + 1]
    cmp rdx, rsi
    jae .out
    cmp byte [rdx], 10
    jne .out
    mov eax, 2
    inc rdx
.out:
    ret
.none:
    xor eax, eax
    mov rdx, rsi
    ret

; append_ending: in rdi = BUF*, esi = kind
PRIV append_ending
    cmp esi, 1
    je .lf
    cmp esi, 3
    je .cr
    push rdi
    mov esi, 13
    call buf_byte
    pop rdi
.lf:
    mov esi, 10
    jmp buf_byte
.cr:
    mov esi, 13
    jmp buf_byte

; tool_restore_endings: the new text with the line breaks the file had. Lines that stay
; keep their own; added lines get the file's usual one.
; in  rdi = ARENA*, rsi, rdx = original, rcx, r8 = old (LF), r9 = new, [rbp+16] = its length
; out rax, rdx = contents
FUNC tool_restore_endings
    ENTER 128
    %define v_tool_restore_endings_arena    L(0)
    %define v_tool_restore_endings_old      L(8)
    %define v_tool_restore_endings_olen     L(16)
    %define v_tool_restore_endings_new      L(24)
    %define v_tool_restore_endings_detected L(32)
    %define v_tool_restore_endings_ends     L(40)       ; BUF, one byte per ending
    %define v_tool_restore_endings_ops      L(64)       ; BUF
    %define v_tool_restore_endings_outb     L(88)       ; BUF
    mov [v_tool_restore_endings_arena], rdi
    mov [v_tool_restore_endings_old], rcx
    mov [v_tool_restore_endings_olen], r8
    mov [v_tool_restore_endings_new], r9
    mov r12, rsi
    lea r13, [rsi + rdx]
    lea rdi, [v_tool_restore_endings_ends]
    mov esi, 72
    call mem_zero
    mov r14, r12
.ending:
    mov rdi, r14
    mov rsi, r13
    call next_ending
    test eax, eax
    jz .listed
    mov r14, rdx
    lea rdi, [v_tool_restore_endings_ends]
    mov esi, eax
    call buf_byte
    jmp .ending
.listed:
    ; the first LF decides between CRLF and LF; a file without one uses its first ending
    mov qword [v_tool_restore_endings_detected], 1
    mov rdi, r12
    mov rsi, r13
    sub rsi, r12
    mov edx, 10
    call str_find_byte
    test rax, rax
    js .no_lf
    jz .detected_known
    cmp byte [r12 + rax - 1], 13
    jne .detected_known
    mov qword [v_tool_restore_endings_detected], 2
    jmp .detected_known
.no_lf:
    cmp qword [v_tool_restore_endings_ends + BUF.len], 0
    je .detected_known
    mov rax, [v_tool_restore_endings_ends + BUF.ptr]
    movzx eax, byte [rax]
    mov [v_tool_restore_endings_detected], rax
.detected_known:
    mov r15, [v_tool_restore_endings_ends + BUF.ptr]
    xor ecx, ecx
.same:
    cmp rcx, [v_tool_restore_endings_ends + BUF.len]
    jae .uniform
    movzx eax, byte [r15 + rcx]
    cmp rax, [v_tool_restore_endings_detected]
    jne .mixed
    inc rcx
    jmp .same
.uniform:
    mov rbx, [v_tool_restore_endings_new]
    mov r12, rbx
    add r12, [rbp + 16]
.copy:
    cmp rbx, r12
    jae .built
    cmp byte [rbx], 10
    je .break
    lea rdi, [v_tool_restore_endings_outb]
    movzx esi, byte [rbx]
    call buf_byte
    inc rbx
    jmp .copy
.break:
    lea rdi, [v_tool_restore_endings_outb]
    mov rsi, [v_tool_restore_endings_detected]
    call append_ending
    inc rbx
    jmp .copy
.mixed:
    mov rdi, [v_tool_restore_endings_arena]
    mov rsi, [v_tool_restore_endings_old]
    mov rdx, [v_tool_restore_endings_olen]
    mov rcx, [v_tool_restore_endings_new]
    mov r8, [rbp + 16]
    xor r9d, r9d
    call set_lines
    lea rdi, [v_tool_restore_endings_ops]
    call line_operations
    mov r15, [v_tool_restore_endings_ops + BUF.ptr]
.op:
    mov rax, [v_tool_restore_endings_ops + BUF.ptr]
    add rax, [v_tool_restore_endings_ops + BUF.len]
    cmp r15, rax
    jae .built
    cmp qword [r15 + DOP.tag], OP_DELETE
    je .next_op
    xor r14d, r14d                  ; line within the step
.line:
    cmp r14, [r15 + DOP.len]
    jae .next_op
    mov rax, [r15 + DOP.new]
    add rax, r14
    shl rax, 4
    add rax, [diff_new]
    mov r12, [rax + STR.ptr]
    mov r13, [rax + STR.len]
    test r13, r13
    jz .next_line
    cmp byte [r12 + r13 - 1], 10
    je .broken
    lea rdi, [v_tool_restore_endings_outb]
    mov rsi, r12
    mov rdx, r13
    call buf_append
    jmp .next_line
.broken:
    dec r13
    mov rbx, [v_tool_restore_endings_detected]
    cmp qword [r15 + DOP.tag], OP_EQUAL
    jne .chosen
    mov rax, [r15 + DOP.old]
    add rax, r14
    cmp rax, [v_tool_restore_endings_ends + BUF.len]
    jae .chosen
    mov rcx, [v_tool_restore_endings_ends + BUF.ptr]
    movzx ebx, byte [rcx + rax]
.chosen:
    ; an empty line ending in LF right after a lone CR would merge into one CRLF
    test r13, r13
    jnz .put
    cmp ebx, 1
    jne .put
    mov rax, [v_tool_restore_endings_outb + BUF.len]
    test rax, rax
    jz .put
    mov rcx, [v_tool_restore_endings_outb + BUF.ptr]
    cmp byte [rcx + rax - 1], 13
    jne .put
    mov ebx, 3
.put:
    lea rdi, [v_tool_restore_endings_outb]
    mov rsi, r12
    mov rdx, r13
    call buf_append
    lea rdi, [v_tool_restore_endings_outb]
    mov esi, ebx
    call append_ending
.next_line:
    inc r14
    jmp .line
.next_op:
    add r15, DOP_size
    jmp .op
.built:
    mov rdi, [v_tool_restore_endings_arena]
    lea rsi, [v_tool_restore_endings_outb]
    call buf_dup
    mov r12, rax
    mov r13, rdx
    lea rdi, [v_tool_restore_endings_ends]
    call buf_free
    lea rdi, [v_tool_restore_endings_ops]
    call buf_free
    lea rdi, [v_tool_restore_endings_outb]
    call buf_free
    mov rax, r12
    mov rdx, r13
    LEAVE
