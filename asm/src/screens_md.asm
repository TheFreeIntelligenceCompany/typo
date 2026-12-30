; Module "screens": Markdown for the terminal. The blocks are read into a small tree and
; drawn as interactive/markdown.rs draws pulldown_cmark's events; the inline part is in
; screens_md_inline.asm. Specification: interactive/markdown.rs, markdown/table.rs.
%include "inc/typo.inc"
%include "src/tui.inc"
%include "src/screens.inc"

struc ND
    .kind    resq 1
    .first   resq 1
    .last    resq 1
    .next    resq 1
    .start   resq 1                 ; offset in the source
    .stop    resq 1                 ; lists: where what follows starts
    .text    resq 1                 ; offset in [texts]
    .tlen    resq 1
    .a       resq 1                 ; heading level, fence character, list number or bullet,
                                    ; item content column
    .b       resq 1                 ; fence length, list delimiter, table columns
    .c       resq 1                 ; fence indent, html kind, list is numbered
    .flags   resq 1
endstruc
N_DOC    equ 0
N_QUOTE  equ 1
N_LIST   equ 2
N_ITEM   equ 3
N_PARA   equ 4
N_HEAD   equ 5
N_FENCE  equ 6
N_CODE   equ 7
N_HTML   equ 8
N_RULE   equ 9
N_TABLE  equ 10
F_LOOSE  equ 1
F_BLANK  equ 2
MAX_OPEN equ 48
MAX_COLS equ 64
STYLES   equ 64

struc REF
    .label resq 2
    .url   resq 2
endstruc

section .rodata
esc_reset: db 27, "[0m", 0
html_blocks:                        ; names that start an HTML block of their own
    db "address article aside base basefont blockquote body caption center col colgroup dd "
    db "details dialog dir div dl dt fieldset figcaption figure footer form frame frameset "
    db "h1 h2 h3 h4 h5 h6 head header hr html iframe legend li link main menu menuitem nav "
    db "noframes ol optgroup option p param search section summary table tbody td tfoot th "
    db "thead title tr track ul "
html_blocks_len equ $ - html_blocks
s_bar:    db 0xe2, 0x94, 0x82, " "          ; "│ "
s_rule:   db 0xe2, 0x94, 0x80               ; "─"

section .bss
alignb 16
arena:      resb ARENA_size
pre:        resb BUF_size           ; the source after the rewrites
texts:      resb BUF_size           ; the text of the leaf blocks
refs:       resb BUF_size           ; link definitions, REF rows with offsets in [texts]
refkey:     resb BUF_size
open:       resq MAX_OPEN
opened:     resq 1
; the line being read
line_at:    resq 1
line_end:   resq 1
line_pos:   resq 1
matched:    resq 1
; drawing
width:      resq 1
out:        resb BUF_size           ; finished rows, each ended by '\n'
rows:       resq 1
last_empty: resq 1
space:      resq 1
cur:        resb BUF_size           ; the pending line
styles:     resq STYLES * 2         ; offset and length in [style_text]
nstyles:    resq 1
style_text: resb BUF_size
quotes:     resq 1
lists:      resq MAX_OPEN * 3       ; next number (-1 none), loose in the source, items
nlists:     resq 1
items:      resq MAX_OPEN * 4       ; marker offset, length, width, used | item's quotes
nitems:     resq 1
markers:    resb BUF_size
linking:    resq 1
link_url:   resq 2
label:      resb BUF_size
tmp:        resb BUF_size
tmp2:       resb BUF_size
tmp3:       resb BUF_size
wrapped:    resb BUF_size
columns:    resq 1
cells:      resb BUF_size           ; table cells: offset and length in [cell_text]
cell_text:  resb BUF_size
widths:     resq MAX_COLS
words:      resq MAX_COLS
natural:    resq MAX_COLS
cell_rows:  resb BUF_size

section .text

; md_printable_cp: may this character reach the terminal?  in edi = code point  out eax
FUNC md_printable_cp
    xor eax, eax
    cmp edi, 10
    je .yes
    cmp edi, 9
    je .yes
    cmp edi, 32
    jb .no
    cmp edi, 0x7f
    jb .yes
    cmp edi, 0xa0
    jb .no
    lea ecx, [rdi - 0x202a]
    cmp ecx, 4
    jbe .no
    lea ecx, [rdi - 0x2066]
    cmp ecx, 3
    jbe .no
.yes:
    mov eax, 1
.no:
    ret

; prepare: printable text with tabs as three spaces and without a closing fence that is
; still being written.  in rdi = text, rsi = length
PRIV prepare
    ENTER
    mov rbx, rdi
    lea r12, [rdi + rsi]
    mov qword [pre + BUF.len], 0
.next:
    cmp rbx, r12
    jae .fence
    mov rdi, rbx
    mov rsi, r12
    call utf8_decode
    mov r13, rdx
    mov r14d, eax
    cmp eax, 9
    jne .other
    lea rdi, [pre]
    LSTR rsi, rdx, "   "
    call buf_append
    jmp .step
.other:
    mov edi, eax
    call md_printable_cp
    test eax, eax
    jz .step
    lea rdi, [pre]
    mov rsi, rbx
    mov rdx, r13
    call buf_append
.step:
    add rbx, r13
    jmp .next
.fence:
    ; a last line of two or more ` or ~ that is shorter than the fence it would close
    mov rbx, [pre + BUF.ptr]
    mov r12, [pre + BUF.len]
    mov r13, r12                    ; start of the last line
.back:
    test r13, r13
    jz .done                        ; one line only
    cmp byte [rbx + r13 - 1], 10
    je .found
    dec r13
    jmp .back
.found:
    mov r14, r12
    sub r14, r13                    ; marker length
    cmp r14, 2
    jb .done
    mov r15b, [rbx + r13]
    cmp r15b, '`'
    je .all
    cmp r15b, '~'
    jne .done
.all:
    mov rcx, r13
.same:
    cmp rcx, r12
    jae .head
    cmp [rbx + rcx], r15b
    jne .done
    inc rcx
    jmp .same
.head:
    ; walk the lines before it from the end; the nearest run of three or more decides
    xor r8d, r8d                    ; length of the closing run seen
    mov rcx, r13
    dec rcx                         ; the '\n'
.line:
    mov rdx, rcx                    ; end of the line
.lback:
    test rcx, rcx
    jz .at
    cmp byte [rbx + rcx - 1], 10
    je .at
    dec rcx
    jmp .lback
.at:
    mov rsi, rcx
.ws:
    cmp rsi, rdx
    jae .count
    cmp byte [rbx + rsi], ' '
    jne .count
    inc rsi
    jmp .ws
.count:
    xor edi, edi
.run:
    cmp rsi, rdx
    jae .ran
    cmp [rbx + rsi], r15b
    jne .ran
    inc rsi
    inc rdi
    jmp .run
.ran:
    cmp rdi, 3
    jb .prev
    test r8, r8
    jnz .second
    cmp rdi, r14
    ja .trim
    mov r8, rdi
    jmp .prev
.second:
    cmp rdi, r8
    jae .done
.prev:
    test rcx, rcx
    jz .done
    dec rcx
    jmp .line
.trim:
    mov r12, r13
.strip:
    test r12, r12
    jz .cut
    cmp byte [rbx + r12 - 1], 10
    jne .cut
    dec r12
    jmp .strip
.cut:
    mov [pre + BUF.len], r12
.done:
    LEAVE

; ---- the tree ----

; top: the innermost open block.  out rax
PRIV top
    mov rax, [opened]
    lea rcx, [open]
    mov rax, [rcx + rax * 8 - 8]
    ret

; is_leaf: in rax = ND*  out ZF clear for a block that holds text
PRIV is_leaf
    mov rcx, [rax + ND.kind]
    cmp rcx, N_PARA
    jb .no
    or ecx, 1
    ret
.no:
    xor ecx, ecx
    ret

; close_to: close blocks until rbx... in rdi = number of blocks to keep
PRIV close_to
    ENTER
    mov rbx, rdi
.next:
    cmp [opened], rbx
    jbe .done
    call top
    mov r12, rax
    mov rax, [line_at]
    sub rax, [pre + BUF.ptr]
    mov [r12 + ND.stop], rax
    cmp qword [r12 + ND.kind], N_PARA
    jne .code
    mov rdi, r12
    call definitions
    jmp .pop
.code:
    cmp qword [r12 + ND.kind], N_CODE
    jne .pop
    ; the blank lines at the end of indented code are not part of it
    mov rax, [texts + BUF.ptr]
    add rax, [r12 + ND.text]
    mov rcx, [r12 + ND.tlen]
.strip:
    cmp rcx, 2
    jb .stripped
    cmp word [rax + rcx - 2], 0x0a0a
    jne .stripped
    dec rcx
    jmp .strip
.stripped:
    mov [r12 + ND.tlen], rcx
.pop:
    dec qword [opened]
    jmp .next
.done:
    LEAVE

; add: a new block inside the innermost open one. in edi = kind  out rax = ND*
PRIV add
    ENTER
    mov rbx, rdi
    ; leaves end here, and a list takes only items
.close:
    call top
    mov r12, rax
    call is_leaf
    jnz .pop
    cmp qword [r12 + ND.kind], N_LIST
    jne .have
    cmp rbx, N_ITEM
    je .have
.pop:
    mov rdi, [opened]
    dec rdi
    call close_to
    jmp .close
.have:
    ; a blank line between two parts of an item, or between items, makes a list loose
    test qword [r12 + ND.flags], F_BLANK
    jz .new
    cmp qword [r12 + ND.kind], N_ITEM
    jne .items
    cmp qword [r12 + ND.first], 0
    je .new
    mov rax, [opened]
    lea rcx, [open]
    mov rax, [rcx + rax * 8 - 16]
    or qword [rax + ND.flags], F_LOOSE
    jmp .new
.items:
    cmp qword [r12 + ND.kind], N_LIST
    jne .new
    or qword [r12 + ND.flags], F_LOOSE
.new:
    mov rcx, [opened]
.unblank:
    test rcx, rcx
    jz .made
    dec rcx
    lea rax, [open]
    mov rax, [rax + rcx * 8]
    and qword [rax + ND.flags], ~F_BLANK
    jmp .unblank
.made:
    lea rdi, [arena]
    mov esi, ND_size
    call arena_zalloc
    mov [rax + ND.kind], rbx
    mov rcx, [line_at]
    sub rcx, [pre + BUF.ptr]
    mov [rax + ND.start], rcx
    mov rcx, [texts + BUF.len]
    mov [rax + ND.text], rcx
    cmp qword [r12 + ND.first], 0
    jne .append
    mov [r12 + ND.first], rax
    mov [r12 + ND.last], rax
    jmp .push
.append:
    mov rcx, [r12 + ND.last]
    mov [rcx + ND.next], rax
    mov [r12 + ND.last], rax
.push:
    mov rcx, [opened]
    cmp rcx, MAX_OPEN
    jae .done
    lea rdx, [open]
    mov [rdx + rcx * 8], rax
    inc qword [opened]
.done:
    LEAVE

; add_line: append the rest of the line from rdi to the open leaf's text.
PRIV add_line
    ENTER
    mov rbx, rdi
    mov rdx, [line_end]
    sub rdx, rbx
    lea rdi, [texts]
    mov rsi, rbx
    call buf_append
    lea rdi, [texts]
    mov esi, 10
    call buf_byte
    call top
    mov rcx, [texts + BUF.len]
    sub rcx, [rax + ND.text]
    mov [rax + ND.tlen], rcx
    LEAVE

; indent_of: spaces from rdi.  out rax
PRIV indent_of
    mov rax, rdi
.next:
    cmp rax, [line_end]
    jae .done
    cmp byte [rax], ' '
    jne .done
    inc rax
    jmp .next
.done:
    sub rax, rdi
    ret

; run_of: how many times the byte at rdi repeats.  out rax
PRIV run_of
    mov rax, rdi
    mov dl, [rdi]
.next:
    cmp rax, [line_end]
    jae .done
    cmp [rax], dl
    jne .done
    inc rax
    jmp .next
.done:
    sub rax, rdi
    ret

; only_spaces: nothing but spaces from rdi to the end of the line?  out ZF set when so
PRIV only_spaces
    call indent_of
    add rax, rdi
    cmp rax, [line_end]
    jne .done
    cmp eax, eax
.done:
    ret

; rule_line: three or more of * - _ with only spaces between. in rdi  out eax
PRIV rule_line
    xor eax, eax
    cmp rdi, [line_end]
    jae .no
    mov dl, [rdi]
    cmp dl, '*'
    je .ok
    cmp dl, '-'
    je .ok
    cmp dl, '_'
    jne .no
.ok:
    xor ecx, ecx
.next:
    cmp rdi, [line_end]
    jae .done
    cmp [rdi], dl
    jne .space
    inc ecx
    jmp .step
.space:
    cmp byte [rdi], ' '
    jne .no
.step:
    inc rdi
    jmp .next
.done:
    cmp ecx, 3
    setae al
.no:
    ret

; marker: a list marker at rdi.
; out rax = its width or 0, rdx = number (bullets: the character), rcx = delimiter (0 bullet)
PRIV marker
    xor eax, eax
    cmp rdi, [line_end]
    jae .no
    movzx edx, byte [rdi]
    cmp dl, '-'
    je .bullet
    cmp dl, '+'
    je .bullet
    cmp dl, '*'
    je .bullet
    xor edx, edx
    mov r8, rdi
.digit:
    cmp r8, [line_end]
    jae .no
    movzx ecx, byte [r8]
    sub ecx, '0'
    cmp ecx, 9
    ja .delimiter
    imul rdx, rdx, 10
    add rdx, rcx
    inc r8
    mov r9, r8
    sub r9, rdi
    cmp r9, 9
    ja .no
    jmp .digit
.delimiter:
    cmp r8, rdi
    je .no
    movzx ecx, byte [r8]
    cmp cl, '.'
    je .numbered
    cmp cl, ')'
    jne .no
.numbered:
    inc r8
    jmp .after
.bullet:
    xor ecx, ecx
    lea r8, [rdi + 1]
.after:
    cmp r8, [line_end]
    jae .ok
    cmp byte [r8], ' '
    jne .no
.ok:
    mov rax, r8
    sub rax, rdi
.no:
    ret

; fence_at: an opening fence at rdi. out rax = its length or 0
PRIV fence_at
    ENTER
    xor eax, eax
    cmp rdi, [line_end]
    jae .no
    mov rbx, rdi
    cmp byte [rdi], '`'
    je .run
    cmp byte [rdi], '~'
    jne .no
.run:
    call run_of
    cmp rax, 3
    jb .none
    mov r12, rax
    cmp byte [rbx], '`'
    jne .yes
    ; a backtick fence has no backtick after it
    lea rdi, [rbx + r12]
    mov rsi, [line_end]
    sub rsi, rdi
    mov dl, '`'
    call str_find_byte
    cmp rax, -1
    jne .none
.yes:
    mov rax, r12
    LEAVE
.none:
    xor eax, eax
.no:
    LEAVE

; heading_at: "# ..." at rdi. out rax = level or 0
PRIV heading_at
    xor eax, eax
    cmp rdi, [line_end]
    jae .no
    cmp byte [rdi], '#'
    jne .no
    call run_of
    cmp rax, 6
    ja .none
    lea rcx, [rdi + rax]
    cmp rcx, [line_end]
    jae .no
    cmp byte [rcx], ' '
    je .no
.none:
    xor eax, eax
.no:
    ret

; html_at: an HTML block starting at rdi. out rax = kind (1 script, pre, style: ends with
; their closing tag; 2 comment; 6 a block tag; 7 any other tag alone on its line) or 0
PRIV html_at
    ENTER 32
    mov rbx, rdi
    mov r12, [line_end]
    sub r12, rdi                    ; length
    cmp r12, 2
    jb .no
    cmp byte [rbx], '<'
    jne .no
    mov rdi, rbx
    mov rsi, r12
    LSTR rdx, rcx, "<!--"
    call str_starts
    test eax, eax
    jz .name
    mov eax, 2
    LEAVE
.name:
    lea r13, [rbx + 1]
    xor r15d, r15d                  ; closing tag
    cmp byte [r13], '/'
    jne .letters
    inc r13
    mov r15d, 1
.letters:
    xor r14d, r14d                  ; name length
.letter:
    lea rax, [r13 + r14]
    cmp rax, [line_end]
    jae .named
    movzx eax, byte [rax]
    lea ecx, [rax - '0']
    cmp ecx, 9
    ja .alpha
    test r14, r14
    jnz .add
    jmp .named
.alpha:
    or eax, 32
    sub eax, 'a'
    cmp eax, 25
    ja .named
.add:
    cmp r14, 14
    jae .seven
    movzx eax, byte [r13 + r14]
    or eax, 32
    mov byte [L(0) + r14 + 1], al
    inc r14
    jmp .letter
.named:
    test r14, r14
    jz .no
    mov byte [L(0)], ' '
    mov byte [L(0) + r14 + 1], ' '
    lea rax, [r13 + r14]
    cmp rax, [line_end]
    jae .ends
    mov cl, [rax]
    cmp cl, ' '
    je .ends
    cmp cl, '>'
    je .ends
    cmp cl, '/'
    jne .no
.ends:
    ; the block names, "<name " among them
    lea rdi, [html_blocks]
    mov esi, html_blocks_len
    lea rdx, [L(1)]
    lea rcx, [r14 + 1]
    call str_find
    cmp rax, -1
    je .raw
    test rax, rax
    jz .six
    lea rcx, [html_blocks]
    cmp byte [rcx + rax - 1], ' '
    jne .raw
.six:
    mov eax, 6
    LEAVE
.raw:
    test r15, r15
    jnz .seven
    lea rdi, [L(0)]
    lea rsi, [r14 + 2]
    LSTR rdx, rcx, " script "
    call str_eq
    test eax, eax
    jnz .one
    lea rdi, [L(0)]
    lea rsi, [r14 + 2]
    LSTR rdx, rcx, " pre "
    call str_eq
    test eax, eax
    jnz .one
    lea rdi, [L(0)]
    lea rsi, [r14 + 2]
    LSTR rdx, rcx, " style "
    call str_eq
    test eax, eax
    jnz .one
.seven:
    ; a complete tag and nothing after it
    mov rax, [line_end]
.trail:
    dec rax
    cmp rax, rbx
    jbe .no
    cmp byte [rax], ' '
    je .trail
    cmp byte [rax], '>'
    jne .no
    mov rdi, rbx
    mov rsi, rax
    sub rsi, rbx
    mov dl, '>'
    call str_find_byte
    cmp rax, -1
    jne .no
    mov eax, 7
    LEAVE
.one:
    mov eax, 1
    LEAVE
.no:
    xor eax, eax
    LEAVE

; html_ends: does the line end an HTML block of kind rdi (1 or 2)?  out eax
PRIV html_ends
    ENTER
    mov rbx, rdi
    mov r12, [line_at]
    mov r13, [line_end]
    sub r13, r12
    cmp rbx, 2
    jne .one
    mov rdi, r12
    mov rsi, r13
    LSTR rdx, rcx, "-->"
    call str_find
    jmp .test
.one:
    cmp rbx, 1
    jne .no
    mov rdi, r12
    mov rsi, r13
    LSTR rdx, rcx, "</script>"
    call str_find
    cmp rax, -1
    jne .yes
    mov rdi, r12
    mov rsi, r13
    LSTR rdx, rcx, "</pre>"
    call str_find
    cmp rax, -1
    jne .yes
    mov rdi, r12
    mov rsi, r13
    LSTR rdx, rcx, "</style>"
    call str_find
.test:
    cmp rax, -1
    je .no
.yes:
    mov eax, 1
    LEAVE
.no:
    xor eax, eax
    LEAVE

; split_row: the cells of a table row. in rdi = start, rsi = end, rdx = receiver of pairs
; (start, length), at most MAX_COLS. out rax = number of cells
PRIV split_row
    ENTER
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    xor r14d, r14d
    ; surrounding blanks and the outer bars
.lead:
    cmp rbx, r12
    jae .none
    cmp byte [rbx], ' '
    jne .first
    inc rbx
    jmp .lead
.first:
    cmp byte [rbx], '|'
    jne .tail
    inc rbx
.tail:
    cmp r12, rbx
    jbe .none
    cmp byte [r12 - 1], ' '
    jne .lastbar
    dec r12
    jmp .tail
.lastbar:
    cmp byte [r12 - 1], '|'
    jne .cells
    lea rax, [r12 - 2]
    cmp rax, rbx
    jb .drop
    cmp byte [rax], '\'
    je .cells
.drop:
    dec r12
.cells:
    mov r15, rbx                    ; cell start
.next:
    cmp rbx, r12
    jae .cell
    cmp byte [rbx], '\'
    jne .bar
    inc rbx
    cmp rbx, r12
    jae .cell
    inc rbx
    jmp .next
.bar:
    cmp byte [rbx], '|'
    je .cell
    inc rbx
    jmp .next
.cell:
    cmp r14, MAX_COLS
    jae .done
    mov rdi, r15
    mov rsi, rbx
    sub rsi, r15
    call str_trim
    mov rcx, r14
    shl rcx, 4
    mov [r13 + rcx], rax
    mov [r13 + rcx + 8], rdx
    inc r14
    cmp rbx, r12
    jae .done
    inc rbx
    mov r15, rbx
    jmp .next
.none:
    xor r14d, r14d
.done:
    mov rax, r14
    LEAVE

; table_start: is the line at rdi the delimiter row of a table whose header is the last line
; of the open paragraph? Turns that line into the table and returns 1.
PRIV table_start
    ENTER MAX_COLS * 16 + 32
    mov rbx, rdi
    mov rsi, [line_end]
    sub rsi, rdi
    mov dl, '|'
    call str_find_byte
    cmp rax, -1
    je .no
    mov rax, rbx
.chars:
    cmp rax, [line_end]
    jae .split
    mov cl, [rax]
    inc rax
    cmp cl, '|'
    je .chars
    cmp cl, '-'
    je .chars
    cmp cl, ':'
    je .chars
    cmp cl, ' '
    je .chars
    jmp .no
.split:
    mov rdi, rbx
    mov rsi, [line_end]
    lea rdx, [L(32)]
    call split_row
    mov r12, rax                    ; columns
    test rax, rax
    jz .no
    xor ecx, ecx
.each:
    cmp rcx, r12
    jae .header
    mov rax, rcx
    shl rax, 4
    mov rsi, [rbp - __frame + 32 + rax]
    mov rdx, [rbp - __frame + 40 + rax]
    test rdx, rdx
    jz .no
    cmp byte [rsi], ':'
    jne .d
    inc rsi
    dec rdx
.d:
    test rdx, rdx
    jz .no
    cmp byte [rsi + rdx - 1], ':'
    jne .dashes
    dec rdx
.dashes:
    test rdx, rdx
    jz .no
.dash:
    cmp byte [rsi], '-'
    jne .no
    inc rsi
    dec rdx
    jnz .dash
    inc rcx
    jmp .each
.header:
    call top
    mov r13, rax                    ; the paragraph
    mov r14, [texts + BUF.ptr]
    add r14, [r13 + ND.text]
    mov r15, [r13 + ND.tlen]
    dec r15                         ; without the last '\n'
    mov [L(0)], r15
.back:
    test r15, r15
    jz .line
    cmp byte [r14 + r15 - 1], 10
    je .line
    dec r15
    jmp .back
.line:
    lea rdi, [r14 + r15]
    mov rsi, r14
    add rsi, [L(0)]
    lea rdx, [L(32)]
    call split_row
    cmp rax, r12
    jne .no
    ; the earlier lines stay a paragraph; the header moves to the table
    mov rax, [r13 + ND.text]
    add rax, r15
    mov [L(8)], rax                 ; offset of the header
    mov [r13 + ND.tlen], r15
    test r15, r15
    jnz .keep
    ; nothing before the header: the paragraph itself becomes the table
    mov qword [r13 + ND.kind], N_TABLE
    jmp .fill
.keep:
    mov edi, N_TABLE
    call add
    mov r13, rax
    mov rcx, [L(8)]
    mov [r13 + ND.text], rcx
.fill:
    mov [r13 + ND.b], r12
    mov rdi, rbx
    call add_line
    mov rax, [texts + BUF.len]
    sub rax, [r13 + ND.text]
    mov [r13 + ND.tlen], rax
    mov eax, 1
    LEAVE
.no:
    xor eax, eax
    LEAVE

; definitions: take "[label]: address" lines off the front of a paragraph. in rdi = ND*
PRIV definitions
    ENTER REF_size + 32
    mov rbx, rdi
.next:
    cmp qword [rbx + ND.tlen], 0
    je .done
    mov r12, [texts + BUF.ptr]
    add r12, [rbx + ND.text]
    mov r13, [rbx + ND.tlen]
    cmp byte [r12], '['
    jne .done
    mov rdi, r12
    mov rsi, r13
    mov dl, 10
    call str_find_byte
    cmp rax, -1
    je .done
    mov r14, rax                    ; line length
    mov rdi, r12
    mov rsi, rax
    mov dl, ']'
    call str_find_byte
    cmp rax, 2
    jl .done
    mov r15, rax                    ; ']'
    lea rdi, [r12 + 1]
    lea rsi, [rax - 1]
    mov dl, '['
    call str_find_byte
    cmp rax, -1
    jne .done
    mov rax, r15
    lea rcx, [rax + 1]
    cmp rcx, r14
    jae .done
    cmp byte [r12 + rcx], ':'
    jne .done
    lea rdi, [r12 + rax + 2]
    lea rsi, [r14 - 2]
    sub rsi, rax
    call str_trim
    test rdx, rdx
    jz .done
    mov [L(REF_size)], rax          ; the address ends at the first blank
    mov [L(REF_size + 8)], rdx
    mov rdi, rax
    mov rsi, rdx
    mov dl, ' '
    call str_find_byte
    mov rdx, [L(REF_size + 8)]
    cmp rax, -1
    je .whole
    ; what follows must be a title
    mov rcx, [L(REF_size)]
    lea rdi, [rcx + rax]
    mov rdx, rax
    mov rsi, rdi
.sp:
    cmp byte [rsi], ' '
    jne .q
    inc rsi
    jmp .sp
.q:
    cmp byte [rsi], '"'
    je .whole
    cmp byte [rsi], 39
    je .whole
    cmp byte [rsi], '('
    jne .done
.whole:
    mov rax, [L(REF_size)]
    cmp byte [rax], '<'
    jne .plain
    cmp rdx, 2
    jb .plain
    cmp byte [rax + rdx - 1], '>'
    jne .plain
    inc rax
    sub rdx, 2
.plain:
    sub rax, [texts + BUF.ptr]
    mov [L(REF.url)], rax
    mov [L(REF.url + 8)], rdx
    mov rax, [rbx + ND.text]
    inc rax
    mov [L(REF.label)], rax
    lea rcx, [r15 - 1]
    mov [L(REF.label + 8)], rcx
    lea rdi, [refs]
    lea rsi, [L(0)]
    mov edx, REF_size
    call buf_append
    lea rax, [r14 + 1]
    add [rbx + ND.text], rax
    sub [rbx + ND.tlen], rax
    jmp .next
.done:
    LEAVE

; fold: a label in lower case with runs of blanks as one, into [refkey]
PRIV fold
    ENTER
    mov rbx, rdi
    lea r12, [rdi + rsi]
    xor r13d, r13d                  ; a blank is owed
    mov qword [refkey + BUF.len], 0
.next:
    cmp rbx, r12
    jae .done
    movzx eax, byte [rbx]
    inc rbx
    cmp al, ' '
    je .blank
    cmp al, 10
    je .blank
    mov r14d, eax
    test r13d, r13d
    jz .char
    cmp qword [refkey + BUF.len], 0
    je .char
    lea rdi, [refkey]
    mov esi, ' '
    call buf_byte
.char:
    xor r13d, r13d
    lea eax, [r14 - 'A']
    cmp eax, 25
    ja .put
    or r14d, 32
.put:
    lea rdi, [refkey]
    mov esi, r14d
    call buf_byte
    jmp .next
.blank:
    mov r13d, 1
    jmp .next
.done:
    LEAVE

; md_ref: the address defined for a label. in rdi, rsi = label  out rax, rdx or 0
FUNC md_ref
    ENTER
    call fold
    mov qword [tmp3 + BUF.len], 0
    lea rdi, [tmp3]
    mov rsi, [refkey + BUF.ptr]
    mov rdx, [refkey + BUF.len]
    call buf_append
    xor ebx, ebx
.next:
    cmp rbx, [refs + BUF.len]
    jae .none
    mov r12, [refs + BUF.ptr]
    add r12, rbx
    mov rdi, [texts + BUF.ptr]
    add rdi, [r12 + REF.label]
    mov rsi, [r12 + REF.label + 8]
    call fold
    mov rdi, [refkey + BUF.ptr]
    mov rsi, [refkey + BUF.len]
    mov rdx, [tmp3 + BUF.ptr]
    mov rcx, [tmp3 + BUF.len]
    call str_eq
    test eax, eax
    jnz .found
    add rbx, REF_size
    jmp .next
.found:
    mov rax, [texts + BUF.ptr]
    add rax, [r12 + REF.url]
    mov rdx, [r12 + REF.url + 8]
    LEAVE
.none:
    xor eax, eax
    LEAVE

; block_line: add the line from [line_at] to [line_end] to the tree
PRIV block_line
    ENTER 64
    mov rbx, [line_at]              ; position
    mov r12d, 1                     ; blocks matched
.match:
    cmp r12, [opened]
    jae .matched
    lea rax, [open]
    mov r13, [rax + r12 * 8]
    mov rax, [r13 + ND.kind]
    cmp rax, N_LIST
    je .yes
    cmp rax, N_QUOTE
    je .quote
    cmp rax, N_ITEM
    jne .matched
    mov rdi, rbx
    call indent_of
    lea rcx, [rbx + rax]
    cmp rcx, [line_end]
    jne .content
    cmp qword [r13 + ND.first], 0
    je .matched                     ; an empty item ends at a blank line
    mov rbx, rcx
    jmp .yes
.content:
    cmp rax, [r13 + ND.a]
    jb .matched
    add rbx, [r13 + ND.a]
    jmp .yes
.quote:
    mov rdi, rbx
    call indent_of
    cmp rax, 3
    ja .matched
    add rax, rbx
    cmp rax, [line_end]
    jae .matched
    cmp byte [rax], '>'
    jne .matched
    lea rbx, [rax + 1]
    cmp rbx, [line_end]
    jae .yes
    cmp byte [rbx], ' '
    jne .yes
    inc rbx
.yes:
    inc r12
    jmp .match
.matched:
    mov [matched], r12
    ; what a code or HTML block takes is not looked at further
    call top
    mov r13, rax
    mov rax, [r13 + ND.kind]
    mov r14d, 0
    cmp r12, [opened]
    setae r14b                      ; every container matched
    cmp rax, N_FENCE
    jne .not_fence
    mov r15, r12
    inc r15
    cmp r15, [opened]
    jne .not_fence                  ; a container ended: the fence ends with it
    mov rdi, rbx
    call indent_of
    cmp rax, 3
    ja .fence_line
    lea rdi, [rbx + rax]
    cmp rdi, [line_end]
    jae .fence_line
    mov cl, [rdi]
    cmp cl, [r13 + ND.a]
    jne .fence_line
    mov r15, rdi
    call run_of
    cmp rax, [r13 + ND.b]
    jb .fence_line
    lea rdi, [r15 + rax]
    call only_spaces
    jnz .fence_line
    mov rdi, r12
    call close_to
    LEAVE
.fence_line:
    mov rdi, rbx
    call indent_of
    cmp rax, [r13 + ND.c]
    cmova rax, [r13 + ND.c]
    lea rdi, [rbx + rax]
    call add_line
    LEAVE
.not_fence:
    lea r15, [r12 + 1]
    cmp r15, [opened]
    jne .blocks
    cmp rax, N_CODE
    jne .not_code
    mov rdi, rbx
    call indent_of
    lea rcx, [rbx + rax]
    cmp rcx, [line_end]
    je .code_blank
    cmp rax, 4
    jb .blocks
    lea rdi, [rbx + 4]
    call add_line
    LEAVE
.code_blank:
    cmp rax, 4
    jbe .empty
    mov eax, 4
.empty:
    lea rdi, [rbx + rax]
    call add_line
    LEAVE
.not_code:
    cmp rax, N_HTML
    jne .blocks
    cmp qword [r13 + ND.c], 6
    jb .html_add
    mov rdi, rbx
    call only_spaces
    jz .blank
.html_add:
    mov rdi, rbx
    call add_line
    mov rdi, [r13 + ND.c]
    cmp rdi, 6
    jae .out
    call html_ends
    test eax, eax
    jz .out
    mov rdi, r12
    call close_to
    LEAVE

    ; new blocks at this position
.blocks:
    mov rdi, rbx
    call indent_of
    mov r14, rax                    ; indent
    lea r15, [rbx + rax]            ; first character
    cmp r15, [line_end]
    je .blank
    call top
    mov r13, rax
    cmp r14, 4
    jae .indented
    ; block quote
    cmp byte [r15], '>'
    jne .heading
    mov rdi, [matched]
    call close_to
    mov edi, N_QUOTE
    call add
    lea rbx, [r15 + 1]
    cmp rbx, [line_end]
    jae .quoted
    cmp byte [rbx], ' '
    jne .quoted
    inc rbx
.quoted:
    mov rax, [opened]
    mov [matched], rax
    jmp .blocks
.heading:
    mov rdi, r15
    call heading_at
    test rax, rax
    jz .fence
    mov r14, rax
    mov rdi, [matched]
    call close_to
    mov edi, N_HEAD
    call add
    mov [rax + ND.a], r14
    lea rdi, [r15 + r14]
    mov rsi, [line_end]
    sub rsi, rdi
    call str_trim
    mov rbx, rax
    mov r12, rdx
    ; a closing run of #, after a space or alone
    mov rcx, r12
.hashes:
    test rcx, rcx
    jz .closed
    cmp byte [rbx + rcx - 1], '#'
    jne .checkspace
    dec rcx
    jmp .hashes
.checkspace:
    cmp byte [rbx + rcx - 1], ' '
    jne .text
.closed:
    mov r12, rcx
.text:
    mov rdi, rbx
    mov rsi, r12
    call str_trim
    mov rbx, rax
    lea r12, [rax + rdx]
    lea rdi, [texts]
    mov rsi, rbx
    mov rdx, r12
    sub rdx, rbx
    call buf_append
    lea rdi, [texts]
    mov esi, 10
    call buf_byte
    call top
    mov rcx, [texts + BUF.len]
    sub rcx, [rax + ND.text]
    mov [rax + ND.tlen], rcx
    mov rdi, [opened]
    dec rdi
    call close_to
    LEAVE
.fence:
    mov rdi, r15
    call fence_at
    test rax, rax
    jz .html
    mov r12, rax
    mov rdi, [matched]
    call close_to
    mov edi, N_FENCE
    call add
    movzx ecx, byte [r15]
    mov [rax + ND.a], rcx
    mov [rax + ND.b], r12
    mov [rax + ND.c], r14
    LEAVE
.html:
    mov rdi, r15
    call html_at
    test rax, rax
    jz .setext
    cmp rax, 7
    jne .html_new
    cmp qword [r13 + ND.kind], N_PARA
    je .setext
.html_new:
    mov r12, rax
    mov rdi, [matched]
    call close_to
    mov edi, N_HTML
    call add
    mov [rax + ND.c], r12
    mov rdi, r15
    call add_line
    cmp r12, 6
    jae .out
    mov rdi, r12
    call html_ends
    test eax, eax
    jz .out
    mov rdi, [opened]
    dec rdi
    call close_to
    LEAVE
.setext:
    cmp qword [r13 + ND.kind], N_PARA
    jne .table
    mov rax, [matched]
    inc rax
    cmp rax, [opened]
    jne .table
    mov al, [r15]
    cmp al, '='
    je .under
    cmp al, '-'
    jne .table
.under:
    mov rdi, r15
    call run_of
    lea rdi, [r15 + rax]
    call only_spaces
    jnz .table
    mov rax, 1
    cmp byte [r15], '='
    je .level
    mov rax, 2
.level:
    mov [r13 + ND.a], rax
    mov rdi, r13
    call definitions
    cmp qword [r13 + ND.tlen], 0
    je .table
    mov qword [r13 + ND.kind], N_HEAD
    mov rdi, [matched]
    call close_to
    LEAVE
.table:
    cmp qword [r13 + ND.kind], N_PARA
    jne .hr
    mov rax, [matched]
    inc rax
    cmp rax, [opened]
    jne .hr
    mov rdi, r15
    call table_start
    test eax, eax
    jnz .out
.hr:
    mov rdi, r15
    call rule_line
    test eax, eax
    jz .list
    mov rdi, [matched]
    call close_to
    mov edi, N_RULE
    call add
    mov rdi, [opened]
    dec rdi
    call close_to
    LEAVE
.list:
    mov rdi, r15
    call marker
    test rax, rax
    jz .indented
    mov [L(0)], rax                 ; width of the marker
    mov [L(8)], rdx                 ; number or bullet
    mov [L(16)], rcx                ; delimiter
    lea rdi, [r15 + rax]
    call indent_of
    mov [L(24)], rax                ; spaces after it
    lea rdi, [r15]
    add rdi, [L(0)]
    add rdi, rax
    xor r12d, r12d                  ; the item starts with a blank line
    cmp rdi, [line_end]
    sete r12b
    ; a paragraph is interrupted only by a filled item, numbered ones only by 1
    cmp qword [r13 + ND.kind], N_PARA
    jne .item
    mov rax, [matched]
    inc rax
    cmp rax, [opened]
    jne .item
    test r12, r12
    jnz .indented
    cmp qword [L(16)], 0
    je .item
    cmp qword [L(8)], 1
    jne .indented
.item:
    mov rdi, [matched]
    call close_to
    call top
    cmp qword [rax + ND.kind], N_PARA
    jne .nopara
    mov rdi, [opened]
    dec rdi
    call close_to
    call top
.nopara:
    cmp qword [rax + ND.kind], N_LIST
    jne .newlist
    mov rcx, [L(16)]
    cmp [rax + ND.b], rcx
    jne .other
    test rcx, rcx
    jnz .have_list
    mov rcx, [L(8)]
    cmp [rax + ND.a], rcx
    je .have_list
.other:
    mov rdi, [opened]
    dec rdi
    call close_to
.newlist:
    mov edi, N_LIST
    call add
    mov rcx, [L(8)]
    mov [rax + ND.a], rcx
    mov rcx, [L(16)]
    mov [rax + ND.b], rcx
    mov rcx, r15
    sub rcx, [pre + BUF.ptr]
    mov [rax + ND.start], rcx
.have_list:
    mov edi, N_ITEM
    call add
    mov r13, rax
    mov rcx, r15
    sub rcx, [pre + BUF.ptr]
    mov [r13 + ND.start], rcx
    mov rax, [L(24)]                ; content column
    test r12, r12
    jnz .one
    cmp rax, 5
    jb .column
.one:
    mov eax, 1
.column:
    mov rcx, rax
    add rax, r14
    add rax, [L(0)]
    mov [r13 + ND.a], rax
    mov rbx, r15
    add rbx, [L(0)]
    add rbx, rcx
    mov rax, [line_end]
    cmp rbx, rax
    cmova rbx, rax
    mov rax, [opened]
    mov [matched], rax
    test r12, r12
    jnz .out
    jmp .blocks
.indented:
    cmp r14, 4
    jb .paragraph
    cmp qword [r13 + ND.kind], N_PARA
    je .paragraph
    mov rdi, [matched]
    call close_to
    mov edi, N_CODE
    call add
    lea rdi, [rbx + 4]
    call add_line
    LEAVE
.paragraph:
    call top
    mov r13, rax
    cmp qword [rax + ND.kind], N_PARA
    je .continue                    ; lazy lines continue it
    cmp qword [rax + ND.kind], N_TABLE
    jne .fresh
    mov rax, [matched]
    inc rax
    cmp rax, [opened]
    je .continue
.fresh:
    mov rdi, [matched]
    call close_to
    mov edi, N_PARA
    call add
.continue:
    mov rdi, r15
    call add_line
    LEAVE
.blank:
    call top
    cmp qword [rax + ND.kind], N_PARA
    je .end_leaf
    cmp qword [rax + ND.kind], N_TABLE
    je .end_leaf
    cmp qword [rax + ND.kind], N_HTML
    jne .containers
.end_leaf:
    mov rdi, [opened]
    dec rdi
    call close_to
.containers:
    mov rdi, [matched]
    cmp rdi, [opened]
    jae .mark
    call close_to
.mark:
    xor ecx, ecx
.blanks:
    cmp rcx, [opened]
    jae .out
    lea rax, [open]
    mov rax, [rax + rcx * 8]
    cmp qword [rax + ND.kind], N_LIST
    je .set
    cmp qword [rax + ND.kind], N_ITEM
    jne .skip
.set:
    or qword [rax + ND.flags], F_BLANK
.skip:
    inc rcx
    jmp .blanks
.out:
    LEAVE

; parse: the tree of [pre]. out rax = the document node
PRIV parse
    ENTER
    lea rdi, [arena]
    call arena_reset
    mov qword [texts + BUF.len], 0
    mov qword [refs + BUF.len], 0
    lea rdi, [arena]
    mov esi, ND_size
    call arena_zalloc
    mov r14, rax
    mov [open], rax
    mov qword [opened], 1
    mov rbx, [pre + BUF.ptr]
    mov r12, rbx
    add r12, [pre + BUF.len]
.next:
    cmp rbx, r12
    jae .done
    mov rdi, rbx
    mov rsi, r12
    sub rsi, rbx
    mov dl, 10
    call str_find_byte
    mov r13, r12
    cmp rax, -1
    je .have
    lea r13, [rbx + rax]
.have:
    mov [line_at], rbx
    mov [line_end], r13
    call block_line
    lea rbx, [r13 + 1]
    jmp .next
.done:
    mov [line_at], r12
    mov edi, 1
    call close_to
    mov rax, r14
    LEAVE

; ---- drawing ----

; style: append a theme colour and attributes (C string) to a buffer; nothing when the
; terminal is not styled.  in rdi = BUF*, rsi, rdx = token or 0, 0; rcx = attributes
PRIV style
    ENTER
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    mov r14, rcx
    call scr_styled
    test eax, eax
    jz .done
    test r13, r13
    jz .attr
    mov rdi, rbx
    mov rsi, r12
    mov rdx, r13
    call scr_fg
.attr:
    mov rdi, r14
    call str_len
    mov rdi, rbx
    mov rsi, r14
    mov rdx, rax
    call buf_append
.done:
    LEAVE

; push_style: in rdi, rsi = token or 0, 0; rdx = attributes
PRIV push_style
    ENTER
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    mov r14, [style_text + BUF.len]
    lea rdi, [style_text]
    mov rsi, rbx
    mov rdx, r12
    mov rcx, r13
    call style
    mov r15, [style_text + BUF.len]
    sub r15, r14
    lea rdi, [cur]
    mov rsi, [style_text + BUF.ptr]
    add rsi, r14
    mov rdx, r15
    call buf_append
    mov rax, [nstyles]
    cmp rax, STYLES
    jae .full
    shl rax, 4
    lea rcx, [styles]
    mov [rcx + rax], r14
    mov [rcx + rax + 8], r15
.full:
    inc qword [nstyles]
    LEAVE

PRIV pop_style
    ENTER
    cmp qword [nstyles], 0
    je .done
    dec qword [nstyles]
    mov rax, [nstyles]
    cmp rax, STYLES
    jae .done
    shl rax, 4
    lea rcx, [styles]
    mov rbx, [rcx + rax]            ; offset
    cmp qword [rcx + rax + 8], 0
    je .drop
    lea rdi, [cur]
    lea rsi, [esc_reset]
    mov edx, 4
    call buf_append
    xor r12d, r12d
.again:
    cmp r12, [nstyles]
    jae .drop
    mov rax, r12
    shl rax, 4
    lea rcx, [styles]
    mov rsi, [style_text + BUF.ptr]
    add rsi, [rcx + rax]
    mov rdx, [rcx + rax + 8]
    lea rdi, [cur]
    call buf_append
    inc r12
    jmp .again
.drop:
    mov [style_text + BUF.len], rbx
.done:
    LEAVE

; row: add a finished row.  in rdi = text, rsi = length
PRIV row
    ENTER
    mov rbx, rdi
    mov r12, rsi
    lea rdi, [out]
    mov rsi, rbx
    mov rdx, r12
    call buf_append
    lea rdi, [out]
    mov esi, 10
    call buf_byte
    inc qword [rows]
    xor eax, eax
    test r12, r12
    sete al
    mov [last_empty], rax
    LEAVE

; begin: the blank row between two blocks
PRIV begin
    ENTER
    cmp qword [space], 0
    je .done
    cmp qword [rows], 0
    je .done
    cmp qword [last_empty], 0
    jne .done
    xor edi, edi
    xor esi, esi
    call row
.done:
    mov qword [space], 0
    LEAVE

; painted: a text in a token's colour, appended to a buffer.
; in  rdi = BUF*, rsi, rdx = token, rcx, r8 = text
PRIV painted
    ENTER
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    mov r14, rcx
    mov r15, r8
    test r8, r8
    jz .done
    mov r8, rsi
    mov r12, [rbx + BUF.len]
    mov rsi, r8
    mov rdi, rbx
    mov rdx, r13
    ZSTR rcx, ""
    call style
    cmp r12, [rbx + BUF.len]
    je .bare
    mov rdi, rbx
    mov rsi, r14
    mov rdx, r15
    call buf_append
    mov rdi, rbx
    lea rsi, [esc_reset]
    mov edx, 4
    call buf_append
    LEAVE
.bare:
    mov rdi, rbx
    mov rsi, r14
    mov rdx, r15
    call buf_append
.done:
    LEAVE

; nesting: quote bars to draw and list columns to indent. out rax, rdx
PRIV nesting
    mov rax, [width]
    shr rax, 2
    mov ecx, 1
    cmp rax, rcx
    cmovb rax, rcx
    cmp rax, [quotes]
    cmova rax, [quotes]
    mov r8, rax
    mov rax, [nitems]
    test rax, rax
    jz .zero
    dec rax
.zero:
    shl rax, 2
    mov rdx, [width]
    shr rdx, 1
    cmp rax, rdx
    cmovb rdx, rax
    mov rax, r8
    ret

; replace: copy of rsi/rdx appended to rdi, every "\e[0m" followed by r8/r9
PRIV replace
    ENTER 16
    mov rbx, rdi
    mov r12, rsi
    lea r13, [rsi + rdx]
    mov r14, r8
    mov r15, r9
.next:
    cmp r12, r13
    jae .done
    mov rdi, r12
    mov rsi, r13
    sub rsi, r12
    lea rdx, [esc_reset]
    mov ecx, 4
    call str_find
    cmp rax, -1
    je .tail
    lea rcx, [rax + 4]
    mov [L(0)], rcx
    mov rdi, rbx
    mov rsi, r12
    mov rdx, rcx
    call buf_append
    mov rdi, rbx
    mov rsi, r14
    mov rdx, r15
    call buf_append
    add r12, [L(0)]
    jmp .next
.tail:
    mov rdi, rbx
    mov rsi, r12
    mov rdx, r13
    sub rdx, r12
    call buf_append
.done:
    LEAVE

; push_line: wrap the pending line into rows with their quote and list prefixes.
PRIV push_line
    ENTER 112
%define QUOTES L(0)
%define INDENT L(8)
%define IWIDTH L(16)                ; width of the item's marker
%define AVAIL  L(24)
%define BEFORE L(32)                ; the marker comes before the quote bars
%define ROWAT  L(40)
%define RESET  L(48)
%define ITEM   L(56)
    call begin
    call nesting
    mov [QUOTES], rax
    mov [INDENT], rdx
    mov qword [IWIDTH], 0
    mov qword [ITEM], 0
    mov qword [BEFORE], 0
    mov rax, [nitems]
    test rax, rax
    jz .prefix
    dec rax
    shl rax, 5
    lea rcx, [items]
    add rax, rcx
    mov [ITEM], rax
    mov rcx, [rax + 16]
    mov [IWIDTH], rcx
    mov rcx, [rax + 24]
    shr rcx, 8                      ; quotes when the item started
    cmp [quotes], rcx
    seta byte [BEFORE]
.prefix:
    ; [tmp]: the quote bars; [tmp2]: the first prefix
    mov qword [tmp + BUF.len], 0
    mov qword [tmp2 + BUF.len], 0
    xor r12d, r12d
.bars:
    cmp r12, [QUOTES]
    jae .marker
    lea rdi, [tmp]
    LSTR rsi, rdx, "mdQuoteBorder"
    lea rcx, [s_bar]
    mov r8d, 4
    call painted
    inc r12
    jmp .bars
.marker:
    mov rbx, [ITEM]
    test rbx, rbx
    jz .indent
    mov qword [wrapped + BUF.len], 0
    test byte [rbx + 24], 1         ; used
    jz .first
    lea rdi, [wrapped]
    mov esi, ' '
    mov rdx, [IWIDTH]
    call buf_fill
    jmp .paint
.first:
    lea rdi, [wrapped]
    mov rsi, [markers + BUF.ptr]
    add rsi, [rbx]
    mov rdx, [rbx + 8]
    call buf_append
.paint:
    lea rdi, [tmp2]
    LSTR rsi, rdx, "mdListBullet"
    mov rcx, [wrapped + BUF.ptr]
    mov r8, [wrapped + BUF.len]
    call painted
.indent:
    mov rax, [width]
    mov rcx, [QUOTES]
    lea rcx, [rcx * 2 + 2]
    add rcx, [IWIDTH]
    sub rax, rcx
    jge .i1
    xor eax, eax
.i1:
    cmp rax, [INDENT]
    jae .i0
    mov [INDENT], rax
.i0:
    mov rax, [width]
    mov rcx, [QUOTES]
    add rcx, rcx
    add rcx, [INDENT]
    add rcx, [IWIDTH]
    sub rax, rcx
    cmp rax, 1
    jge .i2
    mov eax, 1
.i2:
    mov [AVAIL], rax
    ; the line, in the quote's style inside a quote
    mov qword [tmp3 + BUF.len], 0
    cmp qword [quotes], 0
    je .plain
    call scr_styled
    test eax, eax
    jz .plain
    mov qword [wrapped + BUF.len], 0
    lea rdi, [wrapped]
    LSTR rsi, rdx, "mdQuote"
    ZSTR rcx, 27, "[3m"
    call style
    lea rdi, [tmp3]
    mov rsi, [wrapped + BUF.ptr]
    mov rdx, [wrapped + BUF.len]
    call buf_append
    lea rdi, [tmp3]
    mov rsi, [cur + BUF.ptr]
    mov rdx, [cur + BUF.len]
    mov r8, [wrapped + BUF.ptr]
    mov r9, [wrapped + BUF.len]
    call replace
    lea rdi, [tmp3]
    lea rsi, [esc_reset]
    mov edx, 4
    call buf_append
    jmp .lined
.plain:
    lea rdi, [tmp3]
    mov rsi, [cur + BUF.ptr]
    mov rdx, [cur + BUF.len]
    call buf_append
.lined:
    mov qword [cur + BUF.len], 0
    mov rdi, [tmp3 + BUF.ptr]
    mov rsi, [tmp3 + BUF.len]
    LSTR rdx, rcx, 27, "["
    call str_find
    xor ecx, ecx
    cmp rax, -1
    setne cl
    mov [RESET], rcx
    mov qword [wrapped + BUF.len], 0
    lea rdi, [wrapped]
    mov rsi, [tmp3 + BUF.ptr]
    mov rdx, [tmp3 + BUF.len]
    mov rcx, [AVAIL]
    call scr_display_rows
    mov qword [ROWAT], 0
    xor r15d, r15d                  ; row number
.row:
    mov rax, [ROWAT]
    cmp rax, [wrapped + BUF.len]
    jae .done
    mov rdi, [wrapped + BUF.ptr]
    add rdi, rax
    mov rsi, [wrapped + BUF.len]
    sub rsi, rax
    mov dl, 10
    call str_find_byte
    mov r14, rax                    ; length of this row
    mov qword [tmp3 + BUF.len], 0
    cmp qword [BEFORE], 0
    je .quote_first
    lea rdi, [tmp3]
    mov esi, ' '
    mov rdx, [INDENT]
    call buf_fill
    call .prefix_marker
    call .prefix_quote
    jmp .body
.quote_first:
    call .prefix_quote
    lea rdi, [tmp3]
    mov esi, ' '
    mov rdx, [INDENT]
    call buf_fill
    call .prefix_marker
.body:
    lea rdi, [tmp3]
    mov rsi, [wrapped + BUF.ptr]
    add rsi, [ROWAT]
    mov rdx, r14
    call buf_append
    cmp qword [RESET], 0
    je .emit
    lea rdi, [tmp3]
    lea rsi, [esc_reset]
    mov edx, 4
    call buf_append
.emit:
    mov rdi, [tmp3 + BUF.ptr]
    mov rsi, [tmp3 + BUF.len]
    call row
    lea rax, [r14 + 1]
    add [ROWAT], rax
    inc r15
    jmp .row
.done:
    mov rbx, [ITEM]
    test rbx, rbx
    jz .out
    or byte [rbx + 24], 1
.out:
    LEAVE
.prefix_quote:
    sub rsp, 8
    lea rdi, [tmp3]
    mov rsi, [tmp + BUF.ptr]
    mov rdx, [tmp + BUF.len]
    call buf_append
    add rsp, 8
    ret
.prefix_marker:
    sub rsp, 8
    test r15, r15
    jnz .more
    lea rdi, [tmp3]
    mov rsi, [tmp2 + BUF.ptr]
    mov rdx, [tmp2 + BUF.len]
    call buf_append
    jmp .marked
.more:
    lea rdi, [tmp3]
    mov esi, ' '
    mov rdx, [IWIDTH]
    call buf_fill
.marked:
    add rsp, 8
    ret
%undef QUOTES
%undef INDENT
%undef IWIDTH
%undef AVAIL
%undef BEFORE
%undef ROWAT
%undef RESET
%undef ITEM

PRIV flush
    ENTER
    cmp qword [cur + BUF.len], 0
    je .done
    call push_line
.done:
    LEAVE

; ---- inline callbacks of scr_inline ----

; md_text: in rdi, rsi
FUNC md_text
    ENTER
    mov rbx, rdi
    mov r12, rsi
    cmp qword [linking], 0
    je .line
    lea rdi, [label]
    mov rsi, rbx
    mov rdx, r12
    call buf_append
.line:
    lea rdi, [cur]
    mov rsi, rbx
    mov rdx, r12
    call buf_append
    LEAVE

FUNC md_code
    ENTER
    mov rbx, rdi
    mov r12, rsi
    cmp qword [linking], 0
    je .span
    lea rdi, [label]
    mov rsi, rbx
    mov rdx, r12
    call buf_append
.span:
    LSTR rdi, rsi, "mdCode"
    ZSTR rdx, ""
    call push_style
    lea rdi, [cur]
    mov rsi, rbx
    mov rdx, r12
    call buf_append
    call pop_style
    LEAVE

; md_open: in edi = 1 emphasis, 2 strong, 9 struck out
FUNC md_open
    ENTER 16
    mov eax, "[3m"
    cmp edi, 1
    je .put
    mov eax, "[1m"
    cmp edi, 2
    je .put
    mov eax, "[9m"
.put:
    mov byte [L(0)], 27
    mov [L(1)], eax
    mov byte [L(4)], 0
    xor edi, edi
    xor esi, esi
    lea rdx, [L(0)]
    call push_style
    LEAVE

FUNC md_close
    jmp pop_style

; md_link: in rdi, rsi = address (stays valid until the inline run ends)
FUNC md_link
    ENTER
    mov [link_url], rdi
    mov [link_url + 8], rsi
    mov qword [linking], 1
    mov qword [label + BUF.len], 0
    call scr_links
    test eax, eax
    jz .style
    cmp qword [link_url + 8], 0
    je .style
    lea rdi, [cur]
    LSTR rsi, rdx, 27, "]8;;"
    call buf_append
    lea rdi, [cur]
    mov rsi, [link_url]
    mov rdx, [link_url + 8]
    call buf_append
    lea rdi, [cur]
    LSTR rsi, rdx, 27, "\"
    call buf_append
    mov qword [linking], 2          ; clickable
.style:
    LSTR rdi, rsi, "mdLink"
    ZSTR rdx, 27, "[4m"
    call push_style
    LEAVE

FUNC md_link_end
    ENTER
    mov rbx, [linking]
    mov qword [linking], 0
    call pop_style
    cmp rbx, 2
    jne .shown
    lea rdi, [cur]
    LSTR rsi, rdx, 27, "]8;;", 27, "\"
    call buf_append
    LEAVE
.shown:
    mov r12, [link_url]
    mov r13, [link_url + 8]
    mov rdi, [label + BUF.ptr]
    mov rsi, [label + BUF.len]
    mov rdx, r12
    mov rcx, r13
    call str_eq
    test eax, eax
    jnz .done
    mov rdi, r12
    mov rsi, r13
    LSTR rdx, rcx, "mailto:"
    call str_starts
    test eax, eax
    jz .show
    mov rdi, [label + BUF.ptr]
    mov rsi, [label + BUF.len]
    lea rdx, [r12 + 7]
    lea rcx, [r13 - 7]
    call str_eq
    test eax, eax
    jnz .done
.show:
    LSTR rdi, rsi, "mdLinkUrl"
    ZSTR rdx, ""
    call push_style
    lea rdi, [cur]
    LSTR rsi, rdx, " ("
    call buf_append
    lea rdi, [cur]
    mov rsi, r12
    mov rdx, r13
    call buf_append
    lea rdi, [cur]
    mov esi, ')'
    call buf_byte
    call pop_style
.done:
    LEAVE

; inline_of: draw the text of a block, without its last line end.  in rdi = ND*, rsi = skip
PRIV inline_of
    ENTER
    mov rax, [rdi + ND.tlen]
    mov rdi, [rdi + ND.text]
    add rdi, [texts + BUF.ptr]
    add rdi, rsi
    sub rax, rsi
    jle .done
    cmp byte [rdi + rax - 1], 10
    jne .trim
    dec rax
.trim:
    ; a paragraph ends without trailing blanks or a lone backslash
    test rax, rax
    jz .done
    cmp byte [rdi + rax - 1], ' '
    jne .run
    dec rax
    jmp .trim
.run:
    mov rsi, rax
    call scr_inline
.done:
    LEAVE

; blank_before: is the line before offset rdi blank?  out eax
PRIV blank_before
    mov rax, [pre + BUF.ptr]
.trim:
    test rdi, rdi
    jz .no
    mov cl, [rax + rdi - 1]
    cmp cl, ' '
    je .drop
    cmp cl, 13
    jne .check
.drop:
    dec rdi
    jmp .trim
.check:
    cmp rdi, 2
    jb .no
    cmp word [rax + rdi - 2], 0x0a0a
    jne .no
    mov eax, 1
    ret
.no:
    xor eax, eax
    ret

; blank_within: does the source between two offsets hold a blank line?  in rdi, rsi
PRIV blank_within
    mov rax, [pre + BUF.ptr]
    mov rcx, rdi
    xor edx, edx                    ; this line so far is blank
.next:
    cmp rcx, rsi
    jae .no
    mov r8b, [rax + rcx]
    inc rcx
    cmp r8b, 10
    je .end
    cmp r8b, ' '
    je .next
    mov edx, 1
    jmp .next
.end:
    test edx, edx
    jz .yes
    xor edx, edx
    jmp .next
.yes:
    mov eax, 1
    ret
.no:
    xor eax, eax
    ret

; children: draw the blocks inside rdi.  esi = 1 inside a tight list item
PRIV children
    ENTER
    mov rbx, [rdi + ND.first]
    mov r12, rsi
.next:
    test rbx, rbx
    jz .done
    mov rdi, rbx
    mov rsi, r12
    call block
    mov rbx, [rbx + ND.next]
    jmp .next
.done:
    LEAVE

; block: draw one block.  in rdi = ND*, rsi = 1 when it is the child of a tight item
PRIV block
    ENTER 32
    mov rbx, rdi
    mov r12, rsi
    mov rax, [rbx + ND.kind]
    cmp rax, N_QUOTE
    je .quote
    cmp rax, N_LIST
    je .list
    cmp rax, N_ITEM
    je .item
    cmp rax, N_PARA
    je .para
    cmp rax, N_HEAD
    je .head
    cmp rax, N_FENCE
    je .code
    cmp rax, N_CODE
    je .code
    cmp rax, N_HTML
    je .html
    cmp rax, N_RULE
    je .rule
    cmp rax, N_TABLE
    jne .done
    call flush
    call begin
    mov rdi, rbx
    call table
    call flush
    cmp qword [nitems], 0
    sete byte [space]
    LEAVE
.quote:
    call flush
    call begin
    inc qword [quotes]
    mov rdi, rbx
    xor esi, esi
    call children
    call flush
    dec qword [quotes]
    mov qword [space], 1
    LEAVE
.list:
    call flush
    mov rdi, [rbx + ND.start]
    call blank_before
    test eax, eax
    jnz .gap
    mov qword [space], 0
.gap:
    call begin
    mov rax, [nlists]
    cmp rax, MAX_OPEN
    jae .done
    imul rax, rax, 24
    lea r13, [lists]
    add r13, rax
    mov rax, -1
    cmp qword [rbx + ND.b], 0
    je .bullets
    mov rax, [rbx + ND.a]
.bullets:
    mov [r13], rax
    mov rdi, [rbx + ND.start]
    mov rsi, [rbx + ND.stop]
    call blank_within
    mov [r13 + 8], rax
    mov qword [r13 + 16], 0
    inc qword [nlists]
    mov rdi, rbx
    xor esi, esi
    test qword [rbx + ND.flags], F_LOOSE
    setz sil                        ; its items are tight
    call children
    call flush
    dec qword [nlists]
    cmp qword [nitems], 0
    sete byte [space]
    LEAVE
.item:
    call flush
    mov rdi, [rbx + ND.start]
    call blank_before
    mov r14, [nlists]
    test r14, r14
    jz .done
    lea rcx, [r14 - 1]
    imul rcx, rcx, 24
    lea r14, [lists]
    add r14, rcx                    ; the list
    test eax, eax
    jz .counted
    cmp qword [r14 + 16], 0
    je .counted
    xor edi, edi
    xor esi, esi
    call row
.counted:
    inc qword [r14 + 16]
    mov rax, [nitems]
    cmp rax, MAX_OPEN
    jae .done
    ; the marker, "- " or "3. "
    mov r13, [markers + BUF.len]
    cmp qword [r14], -1
    jne .number
    lea rdi, [markers]
    LSTR rsi, rdx, "- "
    call buf_append
    jmp .task
.number:
    lea r15, [markers]
    mov rax, [r14]
    BFMT r15, "%u. ", rax
    inc qword [r14]
.task:
    ; "[x] " at the start of the item's first paragraph
    xor r15d, r15d                  ; bytes of text to skip
    mov rax, [rbx + ND.first]
    test rax, rax
    jz .marked
    cmp qword [rax + ND.kind], N_PARA
    jne .marked
    cmp qword [rax + ND.tlen], 4
    jb .marked
    mov rcx, [rax + ND.text]
    add rcx, [texts + BUF.ptr]
    cmp byte [rcx], '['
    jne .marked
    cmp byte [rcx + 2], ']'
    jne .marked
    cmp byte [rcx + 3], ' '
    je .box
    cmp byte [rcx + 3], 10
    jne .marked
.box:
    mov dl, [rcx + 1]
    cmp dl, ' '
    je .open_box
    or dl, 32
    cmp dl, 'x'
    jne .marked
    lea rdi, [markers]
    LSTR rsi, rdx, "[x] "
    call buf_append
    jmp .boxed
.open_box:
    lea rdi, [markers]
    LSTR rsi, rdx, "[ ] "
    call buf_append
.boxed:
    mov r15d, 4
.marked:
    mov rax, [nitems]
    shl rax, 5
    lea rcx, [items]
    add rax, rcx
    mov [rax], r13
    mov rcx, [markers + BUF.len]
    sub rcx, r13
    mov [rax + 8], rcx
    mov [rax + 16], rcx             ; markers are ASCII: cells = bytes
    mov rcx, [quotes]
    shl rcx, 8
    mov [rax + 24], rcx
    inc qword [nitems]
    ; the first paragraph without its box
    mov r13, [rbx + ND.first]
    test r15, r15
    jz .body
    add [r13 + ND.text], r15
    sub [r13 + ND.tlen], r15
.body:
    mov rdi, rbx
    mov rsi, r12
    call children
    ; an item without content still shows its marker
    mov rax, [nitems]
    dec rax
    shl rax, 5
    lea rcx, [items]
    test byte [rcx + rax + 24], 1
    jnz .popped
    cmp qword [cur + BUF.len], 0
    jne .popped
    lea rdi, [cur]
    mov esi, ' '
    call buf_byte
.popped:
    call flush
    dec qword [nitems]
    LEAVE
.para:
    cmp qword [rbx + ND.tlen], 0
    je .done
    test r12, r12
    jnz .tight
    call flush
    call begin
    ; a blank line between the paragraphs of a loose item
    cmp qword [nitems], 0
    je .text
    mov rax, [nitems]
    dec rax
    shl rax, 5
    lea rcx, [items]
    test byte [rcx + rax + 24], 1
    jz .text
    cmp qword [nlists], 0
    je .text
    mov rax, [nlists]
    dec rax
    imul rax, rax, 24
    lea rcx, [lists]
    cmp qword [rcx + rax + 8], 0
    je .text
    cmp qword [last_empty], 0
    jne .text
    cmp qword [rows], 0
    je .text
    xor edi, edi
    xor esi, esi
    call row
.text:
    mov rdi, rbx
    xor esi, esi
    call inline_of
    call flush
    cmp qword [nitems], 0
    sete byte [space]
    LEAVE
.tight:
    mov rdi, rbx
    xor esi, esi
    call inline_of
    LEAVE
.head:
    call flush
    call begin
    LSTR rdi, rsi, "mdHeading"
    ZSTR rdx, 27, "[1m"
    cmp qword [rbx + ND.a], 1
    jne .level
    ZSTR rdx, 27, "[1m", 27, "[4m"
.level:
    call push_style
    mov rdi, rbx
    xor esi, esi
    call inline_of
    call pop_style
    call flush
    mov qword [space], 1
    LEAVE
.code:
    call flush
    call begin
    mov r13, [out + BUF.len]        ; where the block's rows start
    mov r14, [rbx + ND.text]
    mov r15, r14
    add r15, [rbx + ND.tlen]
.code_line:
    cmp r14, r15
    jae .band
    mov rdi, [texts + BUF.ptr]
    add rdi, r14
    mov rsi, r15
    sub rsi, r14
    mov dl, 10
    call str_find_byte
    mov [L(0)], rax
    LSTR rdi, rsi, "mdCodeBlock"
    ZSTR rdx, ""
    call push_style
    lea rdi, [cur]
    mov rsi, [texts + BUF.ptr]
    add rsi, r14
    mov rdx, [L(0)]
    call buf_append
    call pop_style
    call push_line
    add r14, [L(0)]
    inc r14
    jmp .code_line
.band:
    mov rdi, r13
    call band
    cmp qword [nitems], 0
    sete byte [space]
    LEAVE
.html:
    mov rdi, [rbx + ND.text]
    add rdi, [texts + BUF.ptr]
    mov rsi, [rbx + ND.tlen]
    mov rax, [rbx + ND.stop]        ; the last line of the source has no line end
    cmp rax, [pre + BUF.len]
    jb .html_put
    dec rsi
.html_put:
    call md_text
    LEAVE
.rule:
    call flush
    call begin
    LSTR rdi, rsi, "mdHr"
    ZSTR rdx, ""
    call push_style
    mov r13, [width]
    mov eax, 80
    cmp r13, rax
    cmova r13, rax
.dash:
    test r13, r13
    jz .dashed
    lea rdi, [cur]
    lea rsi, [s_rule]
    mov edx, 3
    call buf_append
    dec r13
    jmp .dash
.dashed:
    call pop_style
    call flush
    mov qword [space], 1
.done:
    LEAVE

; band: give the rows of a code block, from offset rdi of [out], a tinted background that
; runs to the edge
PRIV band
    ENTER 32
    mov rbx, rdi
    mov qword [tmp2 + BUF.len], 0
    call scr_styled
    test eax, eax
    jz .done
    lea rdi, [tmp2]
    LSTR rsi, rdx, "toolPendingBg"
    call scr_bg
    cmp qword [tmp2 + BUF.len], 0
    je .done
    mov qword [tmp + BUF.len], 0
    mov rsi, [out + BUF.ptr]
    add rsi, rbx
    mov rdx, [out + BUF.len]
    sub rdx, rbx
    lea rdi, [tmp]
    call buf_append
    mov [out + BUF.len], rbx
    xor r12d, r12d                  ; position in the copy
.row:
    cmp r12, [tmp + BUF.len]
    jae .done
    mov rdi, [tmp + BUF.ptr]
    add rdi, r12
    mov rsi, [tmp + BUF.len]
    sub rsi, r12
    mov dl, 10
    call str_find_byte
    mov r13, rax                    ; row length
    lea rdi, [out]
    mov rsi, [tmp2 + BUF.ptr]
    mov rdx, [tmp2 + BUF.len]
    call buf_append
    lea rdi, [out]
    mov rsi, [tmp + BUF.ptr]
    add rsi, r12
    mov rdx, r13
    mov r8, [tmp2 + BUF.ptr]
    mov r9, [tmp2 + BUF.len]
    call replace                    ; "\e[49m" never occurs in what code rows hold
    mov rdi, [tmp + BUF.ptr]
    add rdi, r12
    mov rsi, r13
    call tui_text_width
    mov rdx, [width]
    sub rdx, rax
    jbe .filled
    lea rdi, [out]
    mov esi, ' '
    call buf_fill
.filled:
    lea rdi, [out]
    LSTR rsi, rdx, 27, "[49m", 10
    call buf_append
    lea r12, [r12 + r13 + 1]
    jmp .row
.done:
    LEAVE

; ---- tables ----

; cell_width: of the widest line of a cell, and its longest word and widest cluster.
; in  rdi = text, rsi = length   out rax = natural, rdx = word, rcx = floor
PRIV measure
    ENTER 48
    mov rbx, rdi
    lea r12, [rdi + rsi]
    mov qword [L(0)], 1             ; natural
    mov qword [L(8)], 1             ; word
    mov qword [L(16)], 1            ; floor
    mov r13, rbx                    ; word start
    mov r14, rbx                    ; line start
.next:
    cmp rbx, r12
    jae .end
    movzx eax, byte [rbx]
    cmp al, 27
    je .escape
    cmp al, ' '
    je .space
    cmp al, 10
    je .newline
    mov rdi, rbx
    mov rsi, r12
    call tui_cluster
    cmp rdx, [L(16)]
    jbe .w1
    mov [L(16)], rdx
.w1:
    add rbx, rax
    jmp .next
.escape:
    mov rdi, rbx
    mov rsi, r12
    sub rsi, rbx
    mov dl, 'm'
    cmp byte [rbx + 1], '['
    je .skip
    mov dl, '\'
.skip:
    call str_find_byte
    cmp rax, -1
    je .end
    lea rbx, [rbx + rax + 1]
    jmp .next
.space:
    call .word
    inc rbx
    mov r13, rbx
    jmp .next
.newline:
    call .word
    call .line
    inc rbx
    mov r13, rbx
    mov r14, rbx
    jmp .next
.end:
    mov rbx, r12
    call .word
    call .line
    mov rax, [L(0)]
    mov rdx, [L(8)]
    mov rcx, [L(16)]
    LEAVE
.word:
    sub rsp, 8
    mov rdi, r13
    mov rsi, rbx
    sub rsi, r13
    call tui_text_width
    add rsp, 8
    mov ecx, 30
    cmp rax, rcx
    cmova rax, rcx
    cmp rax, [L(8)]
    jbe .kept
    mov [L(8)], rax
.kept:
    ret
.line:
    sub rsp, 8
    mov rdi, r14
    mov rsi, rbx
    sub rsi, r14
    call tui_text_width
    add rsp, 8
    cmp rax, [L(0)]
    jbe .kept
    mov [L(0)], rax
    ret

; grow: give each column its share of what is left of the budget.
; in  rdi = targets, rsi = columns, rdx = budget; [widths] is changed
PRIV grow
    ENTER 16
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    lea r14, [widths]
    xor ecx, ecx
    xor eax, eax                    ; used
    xor r15d, r15d                  ; need
.sum:
    cmp rcx, r12
    jae .summed
    add rax, [r14 + rcx * 8]
    mov rdx, [rbx + rcx * 8]
    sub rdx, [r14 + rcx * 8]
    jbe .s1
    add r15, rdx
.s1:
    inc rcx
    jmp .sum
.summed:
    test r15, r15
    jz .done
    mov r8, r13
    sub r8, rax
    jae .a1
    xor r8d, r8d
.a1:
    cmp r8, r15
    cmova r8, r15                   ; min(available, need)
    xor ecx, ecx
.share:
    cmp rcx, r12
    jae .shared
    mov rax, [rbx + rcx * 8]
    sub rax, [r14 + rcx * 8]
    jbe .h1
    mul r8
    div r15
    add [r14 + rcx * 8], rax
.h1:
    inc rcx
    jmp .share
.shared:
    xor ecx, ecx
    xor eax, eax
.again:
    cmp rcx, r12
    jae .remain
    add rax, [r14 + rcx * 8]
    inc rcx
    jmp .again
.remain:
    mov r8, r13
    sub r8, rax
    jbe .done
    xor ecx, ecx
.one:
    cmp rcx, r12
    jae .done
    test r8, r8
    jz .done
    mov rax, [rbx + rcx * 8]
    cmp [r14 + rcx * 8], rax
    jae .o1
    inc qword [r14 + rcx * 8]
    dec r8
.o1:
    inc rcx
    jmp .one
.done:
    LEAVE

; table: draw a table block into the pending line.  in rdi = ND*
PRIV table
    ENTER MAX_COLS * 16 + 128
%define NODE  L(0)
%define COLS  L(8)
%define NROWS L(16)
%define BUDGET L(24)
%define TEXTAT L(32)
%define TEXTEND L(40)
%define RI    L(48)
%define CI    L(56)
%define HEIGHT L(64)
%define LN    L(72)
%define SAVE  L(80)
%define SPLIT (128)
    mov [NODE], rdi
    mov rax, [rdi + ND.b]
    mov [COLS], rax
    mov [columns], rax
    mov rax, [rdi + ND.text]
    mov [TEXTAT], rax
    add rax, [rdi + ND.tlen]
    mov [TEXTEND], rax
    mov qword [cells + BUF.len], 0
    mov qword [cell_text + BUF.len], 0
    mov qword [NROWS], 0
    ; every cell, drawn as inline text
.rows:
    mov rax, [TEXTAT]
    cmp rax, [TEXTEND]
    jae .measure
    mov rdi, [texts + BUF.ptr]
    add rdi, rax
    mov rsi, [TEXTEND]
    sub rsi, rax
    mov dl, 10
    call str_find_byte
    mov r12, rax                    ; line length
    mov rdi, [texts + BUF.ptr]
    add rdi, [TEXTAT]
    lea rsi, [rdi + r12]
    lea rdx, [L(SPLIT)]
    call split_row
    mov r13, rax                    ; cells given
    ; keep the offsets: inline drawing uses the same buffers
    xor ecx, ecx
.rebase:
    cmp rcx, r13
    jae .rebased
    mov rax, rcx
    shl rax, 4
    mov rdx, [texts + BUF.ptr]
    sub [rbp - __frame + SPLIT + rax], rdx
    inc rcx
    jmp .rebase
.rebased:
    mov qword [CI], 0
.cell:
    mov rax, [CI]
    cmp rax, [COLS]
    jae .row_done
    mov r14, [cell_text + BUF.len]
    cmp rax, r13
    jae .store
    shl rax, 4
    mov rdi, [texts + BUF.ptr]
    add rdi, [rbp - __frame + SPLIT + rax]
    mov rsi, [rbp - __frame + SPLIT + 8 + rax]
    ; "\|" is a bar
    mov qword [tmp3 + BUF.len], 0
    mov r15, rsi
    mov rbx, rdi
    add r15, rdi
.unbar:
    cmp rbx, r15
    jae .unbarred
    cmp byte [rbx], '\'
    jne .ub
    lea rax, [rbx + 1]
    cmp rax, r15
    jae .ub
    cmp byte [rax], '|'
    jne .ub
    mov rbx, rax
.ub:
    movzx esi, byte [rbx]
    lea rdi, [tmp3]
    call buf_byte
    inc rbx
    jmp .unbar
.unbarred:
    cmp qword [tmp3 + BUF.len], 0
    je .store
    mov rdi, [tmp3 + BUF.ptr]
    mov rsi, [tmp3 + BUF.len]
    call scr_inline
    lea rdi, [cell_text]
    mov rsi, [cur + BUF.ptr]
    mov rdx, [cur + BUF.len]
    call buf_append
    mov qword [cur + BUF.len], 0
.store:
    mov [SAVE], r14
    mov rax, [cell_text + BUF.len]
    sub rax, r14
    mov [SAVE + 8], rax
    lea rdi, [cells]
    lea rsi, [SAVE]
    mov edx, 16
    call buf_append
    inc qword [CI]
    jmp .cell
.row_done:
    inc qword [NROWS]
    lea rax, [r12 + 1]
    add [TEXTAT], rax
    cmp qword [NROWS], 1
    jne .rows
    ; the delimiter row
    mov rdi, [texts + BUF.ptr]
    add rdi, [TEXTAT]
    mov rsi, [TEXTEND]
    sub rsi, [TEXTAT]
    mov dl, 10
    call str_find_byte
    inc rax
    add [TEXTAT], rax
    jmp .rows
.measure:
    ; the width left beside quote bars and list columns
    call nesting
    mov r8, rdx
    lea r8, [r8 + rax * 2]
    mov rax, [nitems]
    test rax, rax
    jz .m0
    dec rax
    shl rax, 5
    lea rcx, [items]
    add r8, [rcx + rax + 16]
.m0:
    mov rax, [width]
    sub rax, r8
    jae .m1
    xor eax, eax
.m1:
    mov rcx, [COLS]
    lea rcx, [rcx + rcx * 2 + 1]
    sub rax, rcx
    jbe .raw
    mov [BUDGET], rax
    cmp rax, [COLS]
    jb .raw
    xor ecx, ecx
.init:
    cmp rcx, [COLS]
    jae .inited
    lea rax, [widths]
    mov qword [rax + rcx * 8], 1    ; floors
    lea rax, [words]
    mov qword [rax + rcx * 8], 1
    lea rax, [natural]
    mov qword [rax + rcx * 8], 1
    inc rcx
    jmp .init
.inited:
    xor r15d, r15d                  ; cell number
.each:
    mov rax, r15
    shl rax, 4
    cmp rax, [cells + BUF.len]
    jae .floors
    add rax, [cells + BUF.ptr]
    mov rdi, [cell_text + BUF.ptr]
    add rdi, [rax]
    mov rsi, [rax + 8]
    call measure
    mov r8, rax
    mov r9, rdx
    mov r10, rcx
    mov rax, r15
    xor edx, edx
    div qword [COLS]
    lea rax, [natural]
    cmp r8, [rax + rdx * 8]
    jbe .e1
    mov [rax + rdx * 8], r8
.e1:
    lea rax, [words]
    cmp r9, [rax + rdx * 8]
    jbe .e2
    mov [rax + rdx * 8], r9
.e2:
    lea rax, [widths]
    cmp r10, [rax + rdx * 8]
    jbe .e3
    mov [rax + rdx * 8], r10
.e3:
    inc r15
    jmp .each
.floors:
    xor ecx, ecx
    xor eax, eax
    lea rdx, [widths]
.fsum:
    cmp rcx, [COLS]
    jae .fsummed
    add rax, [rdx + rcx * 8]
    inc rcx
    jmp .fsum
.fsummed:
    cmp rax, [BUDGET]
    ja .raw
    lea rdi, [words]
    mov rsi, [COLS]
    mov rdx, [BUDGET]
    call grow
    lea rdi, [natural]
    mov rsi, [COLS]
    mov rdx, [BUDGET]
    call grow
    ; draw it into the pending line, rows separated by '\n'
    mov qword [cur + BUF.len], 0
    mov edi, 0x250c                 ; top: left, joint, right
    mov esi, 0x252c
    mov edx, 0x2510
    call rule_row
    mov qword [RI], 0
.draw:
    mov rax, [RI]
    cmp rax, [NROWS]
    jae .bottom
    test rax, rax
    jz .wrap_cells
    lea rdi, [cur]
    mov esi, 10
    call buf_byte
    mov edi, 0x251c
    mov esi, 0x253c
    mov edx, 0x2524
    call rule_row
.wrap_cells:
    ; wrap each cell of the row; [cell_rows] holds the start of each in [wrapped]
    mov qword [wrapped + BUF.len], 0
    mov qword [cell_rows + BUF.len], 0
    mov qword [CI], 0
    mov qword [HEIGHT], 1
.wrap:
    mov rax, [CI]
    cmp rax, [COLS]
    jae .wrapped
    mov rax, [wrapped + BUF.len]
    mov [SAVE], rax
    mov rax, [RI]
    imul rax, [COLS]
    add rax, [CI]
    shl rax, 4
    add rax, [cells + BUF.ptr]
    mov rsi, [cell_text + BUF.ptr]
    add rsi, [rax]
    mov rdx, [rax + 8]
    lea rcx, [widths]
    mov rax, [CI]
    mov rcx, [rcx + rax * 8]
    lea rdi, [wrapped]
    call scr_display_rows
    mov rax, [wrapped + BUF.len]
    mov [SAVE + 8], rax
    lea rdi, [cell_rows]
    lea rsi, [SAVE]
    mov edx, 16
    call buf_append
    mov rax, [SAVE]
    mov rsi, [wrapped + BUF.ptr]
    add rsi, rax
    mov rdx, [SAVE + 8]
    sub rdx, rax
    xor eax, eax
    xor ecx, ecx
.count:
    cmp rcx, rdx
    jae .counted
    cmp byte [rsi + rcx], 10
    jne .c1
    inc rax
.c1:
    inc rcx
    jmp .count
.counted:
    cmp rax, [HEIGHT]
    jbe .next_cell
    mov [HEIGHT], rax
.next_cell:
    inc qword [CI]
    jmp .wrap
.wrapped:
    mov qword [LN], 0
.line:
    mov rax, [LN]
    cmp rax, [HEIGHT]
    jae .row_end
    lea rdi, [cur]
    mov esi, 10
    call buf_byte
    call bar
    lea rdi, [cur]
    mov esi, ' '
    call buf_byte
    mov qword [CI], 0
.col:
    mov rax, [CI]
    cmp rax, [COLS]
    jae .line_end
    test rax, rax
    jz .text
    lea rdi, [cur]
    mov esi, ' '
    call buf_byte
    call bar
    lea rdi, [cur]
    mov esi, ' '
    call buf_byte
.text:
    ; the next row of this cell, or nothing
    mov rax, [CI]
    shl rax, 4
    add rax, [cell_rows + BUF.ptr]
    mov rbx, [rax]                  ; position
    mov r12, [rax + 8]              ; end
    xor r13d, r13d                  ; length
    cmp rbx, r12
    jae .pad
    mov rdi, [wrapped + BUF.ptr]
    add rdi, rbx
    mov rsi, r12
    sub rsi, rbx
    mov dl, 10
    call str_find_byte
    mov r13, rax
    mov rax, [CI]
    shl rax, 4
    add rax, [cell_rows + BUF.ptr]
    lea rcx, [rbx + r13 + 1]
    mov [rax], rcx
.pad:
    xor r14d, r14d                  ; styled header
    cmp qword [RI], 0
    jne .body
    call scr_styled
    test eax, eax
    jz .body
    mov r14d, 1
    lea rdi, [cur]
    LSTR rsi, rdx, 27, "[1m"
    call buf_append
.body:
    lea rdi, [cur]
    mov rsi, [wrapped + BUF.ptr]
    add rsi, rbx
    mov rdx, r13
    call buf_append
    mov rdi, [wrapped + BUF.ptr]
    add rdi, rbx
    mov rsi, r13
    call tui_text_width
    lea rcx, [widths]
    mov rdx, [CI]
    mov rdx, [rcx + rdx * 8]
    sub rdx, rax
    jbe .padded
    lea rdi, [cur]
    mov esi, ' '
    call buf_fill
.padded:
    test r14, r14
    jz .next_col
    lea rdi, [cur]
    lea rsi, [esc_reset]
    mov edx, 4
    call buf_append
.next_col:
    inc qword [CI]
    jmp .col
.line_end:
    lea rdi, [cur]
    mov esi, ' '
    call buf_byte
    call bar
    inc qword [LN]
    jmp .line
.row_end:
    inc qword [RI]
    jmp .draw
.bottom:
    lea rdi, [cur]
    mov esi, 10
    call buf_byte
    mov edi, 0x2514
    mov esi, 0x2534
    mov edx, 0x2518
    call rule_row
    LEAVE
.raw:
    ; too narrow for a table: the source
    mov rax, [NODE]
    mov rsi, [rax + ND.text]
    add rsi, [texts + BUF.ptr]
    mov rdx, [rax + ND.tlen]
.rtrim:
    test rdx, rdx
    jz .rput
    cmp byte [rsi + rdx - 1], ' '
    ja .rput
    dec rdx
    jmp .rtrim
.rput:
    lea rdi, [cur]
    call buf_append
    LEAVE
%undef NODE
%undef COLS
%undef NROWS
%undef BUDGET
%undef TEXTAT
%undef TEXTEND
%undef RI
%undef CI
%undef HEIGHT
%undef LN
%undef SAVE
%undef SPLIT

; border: in rdi = BUF*, the table's line colour
PRIV border_on
    LSTR rsi, rdx, "mdCodeBlockBorder"
    ZSTR rcx, ""
    jmp style

; bar: a painted "│" into [cur]
PRIV bar
    ENTER
    mov qword [tmp2 + BUF.len], 0
    lea rdi, [tmp2]
    call border_on
    lea rdi, [cur]
    mov rsi, [tmp2 + BUF.ptr]
    mov rdx, [tmp2 + BUF.len]
    call buf_append
    lea rdi, [cur]
    mov esi, 0x2502
    call buf_char
    cmp qword [tmp2 + BUF.len], 0
    je .done
    lea rdi, [cur]
    lea rsi, [esc_reset]
    mov edx, 4
    call buf_append
.done:
    LEAVE

; rule_row: a horizontal line of a table. in edi = left, esi = joint, edx = right
PRIV rule_row
    ENTER 32
    mov [L(0)], rdi
    mov [L(8)], rsi
    mov [L(16)], rdx
    mov qword [tmp2 + BUF.len], 0
    lea rdi, [tmp2]
    call border_on
    lea rdi, [cur]
    mov rsi, [tmp2 + BUF.ptr]
    mov rdx, [tmp2 + BUF.len]
    call buf_append
    lea rdi, [cur]
    mov rsi, [L(0)]
    call buf_char
    xor ebx, ebx
.column:
    cmp rbx, [columns]
    jae .end
    test rbx, rbx
    jz .fill
    lea rdi, [cur]
    mov rsi, [L(8)]
    call buf_char
.fill:
    lea rax, [widths]
    mov r12, [rax + rbx * 8]
    add r12, 2
.dash:
    lea rdi, [cur]
    lea rsi, [s_rule]
    mov edx, 3
    call buf_append
    dec r12
    jnz .dash
    inc rbx
    jmp .column
.end:
    lea rdi, [cur]
    mov rsi, [L(16)]
    call buf_char
    cmp qword [tmp2 + BUF.len], 0
    je .done
    lea rdi, [cur]
    lea rsi, [esc_reset]
    mov edx, 4
    call buf_append
.done:
    LEAVE

; scr_markdown: draw Markdown as the Rust version does, without the left margin.
; in  rdi = BUF* to append rows to (separated by '\n'), rsi, rdx = text, rcx = columns
; out rax = 0 / -errno
FUNC scr_markdown
    ENTER
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    mov rax, rcx
    cmp rax, 1
    jge .wide
    mov eax, 1
.wide:
    mov [width], rax
    call scr_theme_load
    mov rdi, r12
    mov rsi, r13
    call str_trim_js
    mov rdi, rax
    mov rsi, rdx
    call prepare
    call parse
    mov r14, rax
    xor eax, eax
    mov [rows], rax
    mov [space], rax
    mov [quotes], rax
    mov [nlists], rax
    mov [nitems], rax
    mov [nstyles], rax
    mov [linking], rax
    mov [last_empty], rax
    mov [out + BUF.len], rax
    mov [cur + BUF.len], rax
    mov [style_text + BUF.len], rax
    mov [markers + BUF.len], rax
    mov rdi, r14
    xor esi, esi
    call children
    call flush
    mov rdx, [out + BUF.len]
    test rdx, rdx
    jz .done
    dec rdx                         ; the last row's '\n'
    mov rdi, rbx
    mov rsi, [out + BUF.ptr]
    call buf_append
.done:
    xor eax, eax
    LEAVE
