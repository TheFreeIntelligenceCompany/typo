; What a tool result of an MCP server becomes for the model (../src/mcp/result.rs), and the
; byte helpers it needs: base64, SHA-256.
%include "inc/typo.inc"
%include "src/mcp.inc"

LIMIT equ 20 * 1024

section .bss
alignb 8
rt:         resb BUF_size           ; scratch text

section .text

; mcr_text_block: {type:"text", text}.  in rdi = ARENA*, rsi, rdx = text     out rax
FUNC mcr_text_block
    ENTER
    mov r12, rdi
    mov r13, rsi
    mov r14, rdx
    call json_new_obj
    mov rbx, rax
    mov rdi, r12
    mov rsi, rbx
    LSTR rdx, rcx, "type"
    LSTR r8, r9, "text"
    call json_set_str
    mov rdi, r12
    mov rsi, r13
    mov rdx, r14
    call arena_dup
    mov r8, rax
    mov r9, rdx
    mov rdi, r12
    mov rsi, rbx
    LSTR rdx, rcx, "text"
    call json_set_str
    mov rax, rbx
    LEAVE

; block_from_buf: a text block of rt's content.  in rdi = ARENA*    out rax
PRIV block_from_rt
    mov rsi, [rt + BUF.ptr]
    mov rdx, [rt + BUF.len]
    jmp mcr_text_block

; mcr_visible: is a resource listing entry for the model (not an MCP app's)?
; in  rdi = item node      out eax
FUNC mcr_visible
    ENTER
    mov rbx, rdi
    JSTR rbx, "uri"
    test rax, rax
    jnz .uri
    JSTR rbx, "uriTemplate"
    test rax, rax
    jz .mime
.uri:
    mov rdi, rax
    mov rsi, rdx
    LSTR rdx, rcx, "ui://"
    call str_starts
    test eax, eax
    jnz .hidden
.mime:
    JSTR rbx, "mimeType"
    test rax, rax
    jz .shown
    mov r12, rax
    lea r13, [rax + rdx]        ; end
.param:
    ; skip to the next ';'
    mov rdi, r12
    mov rsi, r13
    sub rsi, r12
    mov dl, ';'
    call str_find_byte
    test rax, rax
    js .shown
    lea r12, [r12 + rax + 1]
    mov rdi, r12
    mov rsi, r13
    sub rsi, r12
    mov dl, ';'
    call str_find_byte
    test rax, rax
    jns .bounded
    mov rax, r13
    sub rax, r12
.bounded:
    mov r14, rax                ; length of this parameter
    mov rdi, r12
    mov rsi, r14
    mov dl, '='
    call str_find_byte
    test rax, rax
    js .param
    mov r15, rax
    mov rdi, r12
    mov rsi, rax
    call str_trim
    mov rdi, rax
    mov rsi, rdx
    LSTR rdx, rcx, "profile"
    call str_eq_ci
    test eax, eax
    jz .param
    lea rdi, [r12 + r15 + 1]
    mov rsi, r14
    sub rsi, r15
    dec rsi
    call str_trim
.quote:
    test rdx, rdx
    jz .value
    cmp byte [rax], '"'
    jne .quote_end
    inc rax
    dec rdx
    jmp .quote
.quote_end:
    test rdx, rdx
    jz .value
    cmp byte [rax + rdx - 1], '"'
    jne .value
    dec rdx
    jmp .quote_end
.value:
    mov rdi, rax
    mov rsi, rdx
    LSTR rdx, rcx, "mcp-app"
    call str_eq_ci
    test eax, eax
    jz .param
.hidden:
    xor eax, eax
    LEAVE
.shown:
    mov eax, 1
    LEAVE

; ---- base64 ----

; decode: bytes of a wrapped, unpadded or URL-alphabet text
; in  rdi = BUF* out, rsi, rdx = text      out eax = 1, 0 when it is not base64
PRIV decode
    ENTER 16
    mov rbx, rdi
    mov r12, rsi
    lea r13, [rsi + rdx]
    xor r14d, r14d              ; bits
    xor r15d, r15d              ; number of bits
    mov qword [L(0)], 0         ; symbols
.next:
    cmp r12, r13
    jae .end
    movzx eax, byte [r12]
    inc r12
    cmp al, '='
    je .next
    cmp al, ' '
    je .next
    cmp al, 9
    je .next
    cmp al, 10
    je .next
    cmp al, 12
    je .next
    cmp al, 13
    je .next
    mov ecx, eax
    sub ecx, 'A'
    cmp ecx, 25
    jbe .symbol
    mov ecx, eax
    sub ecx, 'a' - 26
    lea edx, [rax - 'a']
    cmp edx, 25
    jbe .symbol
    mov ecx, eax
    sub ecx, '0' - 52
    lea edx, [rax - '0']
    cmp edx, 9
    jbe .symbol
    mov ecx, 62
    cmp al, '+'
    je .symbol
    cmp al, '-'
    je .symbol
    mov ecx, 63
    cmp al, '/'
    je .symbol
    cmp al, '_'
    je .symbol
    jmp .bad
.symbol:
    inc qword [L(0)]
    shl r14d, 6
    or r14d, ecx
    add r15d, 6
    cmp r15d, 8
    jb .next
    sub r15d, 8
    mov eax, r14d
    mov ecx, r15d
    shr eax, cl
    mov rdi, rbx
    mov esi, eax
    call buf_byte
    jmp .next
.end:
    mov rax, [L(0)]
    and eax, 3
    cmp eax, 1
    je .bad
    ; the unused bits of the last symbol must be zero
    mov eax, 1
    mov ecx, r15d
    shl eax, cl
    dec eax
    test r14d, eax
    jnz .bad
    mov eax, 1
    LEAVE
.bad:
    xor eax, eax
    LEAVE

; encode: standard padded base64.  in rdi = BUF* out, rsi, rdx = bytes
PRIV encode
    ENTER
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    lea r15, [alphabet]
.group:
    test r13, r13
    jz .done
    movzx r14d, byte [r12]
    shl r14d, 16
    cmp r13, 2
    jb .emit
    movzx eax, byte [r12 + 1]
    shl eax, 8
    or r14d, eax
    cmp r13, 3
    jb .emit
    movzx eax, byte [r12 + 2]
    or r14d, eax
.emit:
    mov eax, r14d
    shr eax, 18
    movzx esi, byte [r15 + rax]
    mov rdi, rbx
    call buf_byte
    mov eax, r14d
    shr eax, 12
    and eax, 63
    movzx esi, byte [r15 + rax]
    mov rdi, rbx
    call buf_byte
    mov esi, '='
    cmp r13, 2
    jb .third
    mov eax, r14d
    shr eax, 6
    and eax, 63
    movzx esi, byte [r15 + rax]
.third:
    mov rdi, rbx
    call buf_byte
    mov esi, '='
    cmp r13, 3
    jb .fourth
    mov eax, r14d
    and eax, 63
    movzx esi, byte [r15 + rax]
.fourth:
    mov rdi, rbx
    call buf_byte
    cmp r13, 3
    jbe .done
    add r12, 3
    sub r13, 3
    jmp .group
.done:
    LEAVE
section .rodata
alphabet: db "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/"
section .text

; ---- saved files ----

; save: bytes to <tmp>/pi-mcp-<16 hex>.<ext>, private.  in rdi = ARENA*, rsi, rdx =
; bytes, rcx, r8 = extension     out rax, rdx = path, or rax < 0
PRIV save
    ENTER 48
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    mov r14, rcx
    mov r15, r8
    lea rdi, [L(0)]
    mov esi, 8
    call sys_random
    test rax, rax
    js .out
    mov qword [rt + BUF.len], 0
    LSTR rdi, rsi, "TMPDIR"
    call env_get
    test rax, rax
    jz .tmp
    test rdx, rdx
    jnz .dir
.tmp:
    LSTR rax, rdx, "/tmp"
.dir:
    cmp byte [rax + rdx - 1], '/'
    jne .joined
    dec rdx
.joined:
    mov rsi, rax
    lea rdi, [rt]
    call buf_append
    mov rax, [L(0)]
    bswap rax
    mov [L(8)], rax
    lea rdi, [rt]
    BFMT rdi, "/pi-mcp-%016x.%s", qword [L(8)], r14, r15
    mov rdi, rbx
    lea rsi, [rt]
    call buf_dup
    mov r14, rax
    mov r15, rdx
    mov rdi, rax
    mov rsi, rdx
    mov rdx, r12
    mov rcx, r13
    mov r8d, 0o600
    call file_create
    test rax, rax
    js .out
    mov rax, r14
    mov rdx, r15
.out:
    LEAVE

; size_text: "12B", "1.5KB", "2.0MB".  in rdi = BUF*, rsi = bytes
PRIV size_text
    ENTER
    mov rbx, rdi
    mov r12, rsi
    cmp rsi, 1024
    jae .kb
    BFMT rbx, "%uB", r12
    jmp .out
.kb:
    mov r13d, 1024
    LSTR r14, r15, "KB"
    cmp r12, 1 << 20
    jb .scale
    mov r13d, 1 << 20
    LSTR r14, r15, "MB"
.scale:
    ; tenths, rounded half to even as %.1f does with exact halves
    mov rax, r12
    mov ecx, 10
    mul rcx
    div r13
    shl rdx, 1
    cmp rdx, r13
    jb .rounded
    ja .up
    test rax, 1
    jz .rounded
.up:
    inc rax
.rounded:
    xor edx, edx
    mov ecx, 10
    div rcx
    mov r12, rax
    mov r13, rdx
    BFMT rbx, "%u.%u%s", r12, r13, r14, r15
.out:
    LEAVE

; ---- blocks ----

; str_or: a string member, else the fallback.  in rdi = node, rsi, rdx = key, rcx, r8 =
; fallback      out rax, rdx
PRIV str_or
    push rcx
    push r8
    sub rsp, 8
    call json_get_str
    add rsp, 8
    pop r8
    pop rcx
    test rax, rax
    jnz .out
    mov rax, rcx
    mov rdx, r8
.out:
    ret

%macro STROR 3                      ; node, "key", "fallback"
    mov rdi, %1
    LSTR rsi, rdx, %2
    LSTR rcx, r8, %3
    call str_or
%endmacro

; image: a block of a picture a provider takes; SVG is read as text; anything else is
; named.  in rdi = ARENA*, rsi = data node, rdx = mime node, rcx, r8 = server, r9, [stack]
; = what      out rax = block
PRIV image
    ENTER BUF_size + BUF_size + 112
    mov rbx, rdi
    mov [L(0)], rcx             ; server
    mov [L(8)], r8
    mov [L(16)], r9             ; what
    mov rax, [rbp + 16]
    mov [L(24)], rax
    mov r12, rsi
    mov r13, rdx
    lea rdi, [L(96)]
    mov esi, BUF_size * 2
    call mem_zero
    ; mime, and its type before ";" in lower case
    mov rdi, r13
    call json_str
    test rax, rax
    jnz .mime
    LSTR rax, rdx, "unknown type"
.mime:
    mov [L(32)], rax
    mov [L(40)], rdx
    mov rdi, rax
    mov rsi, rdx
    mov dl, ';'
    call str_find_byte
    test rax, rax
    jns .cut
    mov rax, [L(40)]
.cut:
    mov rsi, rax
    mov rdi, [L(32)]
    call str_trim
    lea rdi, [L(96)]
    mov rsi, rax
    call str_lower
    mov r14, [L(96) + BUF.ptr]
    mov r15, [L(96) + BUF.len]
    STREQ r14, r15, "image/jpg"
    jz .typed
    LSTR r14, r15, "image/jpeg"
.typed:
    mov [L(48)], r14
    mov [L(56)], r15
    mov rdi, r12
    call json_str
    test rax, rax
    jz .invalid
    mov rsi, rax
    lea rdi, [L(96 + BUF_size)]
    call decode
    test eax, eax
    jz .invalid
    cmp qword [L(96 + BUF_size) + BUF.len], 0
    je .invalid
    STREQ [L(48)], [L(56)], "image/svg+xml"
    jz .raster
    mov qword [rt + BUF.len], 0
    lea rdi, [rt]
    mov rsi, [L(96 + BUF_size) + BUF.ptr]
    mov rdx, [L(96 + BUF_size) + BUF.len]
    call utf8_lossy
    mov rdi, rbx
    call block_from_rt
    jmp .free
.raster:
    lea r14, [raster]
.kind:
    cmp qword [r14], 0
    je .other
    mov rdi, [L(48)]
    mov rsi, [L(56)]
    mov rdx, [r14]
    mov rcx, [r14 + 8]
    call str_eq
    test eax, eax
    jnz .picture
    add r14, 16
    jmp .kind
.picture:
    mov qword [rt + BUF.len], 0
    lea rdi, [rt]
    mov rsi, [L(96 + BUF_size) + BUF.ptr]
    mov rdx, [L(96 + BUF_size) + BUF.len]
    call encode
    mov rdi, rbx
    call json_new_obj
    mov r12, rax
    mov rdi, rbx
    mov rsi, r12
    LSTR rdx, rcx, "type"
    LSTR r8, r9, "image"
    call json_set_str
    mov rdi, rbx
    lea rsi, [rt]
    call buf_dup
    mov r8, rax
    mov r9, rdx
    mov rdi, rbx
    mov rsi, r12
    LSTR rdx, rcx, "data"
    call json_set_str
    mov rdi, rbx
    mov rsi, [L(48)]
    mov rdx, [L(56)]
    call arena_dup
    mov r8, rax
    mov r9, rdx
    mov rdi, rbx
    mov rsi, r12
    LSTR rdx, rcx, "mimeType"
    call json_set_str
    mov rax, r12
    jmp .free
.other:
    LSTR r12, r13, "the type is not PNG, JPEG, GIF or WebP"
    jmp .omitted
.invalid:
    LSTR r12, r13, "it has no valid base64 data"
.omitted:
    mov qword [rt + BUF.len], 0
    lea rdi, [rt]
    BFMT rdi, "[%s (%s) from MCP server %s omitted: %s]", qword [L(16)], qword [L(24)], qword [L(32)], qword [L(40)], qword [L(0)], qword [L(8)], r12, r13
    mov rdi, rbx
    call block_from_rt
.free:
    mov r12, rax
    lea rdi, [L(96)]
    call buf_free
    lea rdi, [L(96 + BUF_size)]
    call buf_free
    mov rax, r12
    LEAVE

section .rodata
%macro RNAME 1
    [section .rodata.own]
%%s: db %1
%%e:
    __SECT__
    dq %%s, %%e - %%s
%endmacro
align 8
raster:
    RNAME "image/png"
    RNAME "image/jpeg"
    RNAME "image/gif"
    RNAME "image/webp"
    dq 0
section .text

; textual: is a media type read as text?  in rdi, rsi = lower-case type    out eax
PRIV textual
    ENTER
    mov r12, rdi
    mov r13, rsi
    LSTR rdx, rcx, "text/"
    call str_starts
    test eax, eax
    jnz .out
    STREQ r12, r13, "application/json"
    mov eax, 1
    jnz .out
    mov rdi, r12
    mov rsi, r13
    LSTR rdx, rcx, "+json"
    call str_ends
    test eax, eax
    jnz .out
    mov rdi, r12
    mov rsi, r13
    LSTR rdx, rcx, "+xml"
    call str_ends
.out:
    LEAVE

; extension: of a resource URI, 1 to 8 letters or digits, else "bin".  in rdi, rsi = uri
PRIV extension
    xor ecx, ecx                ; length before ? or #
.scan:
    cmp rcx, rsi
    jae .end
    cmp byte [rdi + rcx], '?'
    je .end
    cmp byte [rdi + rcx], '#'
    je .end
    inc rcx
    jmp .scan
.end:
    mov rdx, rcx
.dot:
    test rdx, rdx
    jz .bin
    dec rdx
    cmp byte [rdi + rdx], '.'
    jne .dot
    lea rax, [rdi + rdx + 1]
    sub rcx, rdx
    dec rcx
    test rcx, rcx
    jz .bin
    cmp rcx, 8
    ja .bin
    xor edx, edx
.check:
    cmp rdx, rcx
    jae .ok
    movzx r8d, byte [rax + rdx]
    inc rdx
    mov r9d, r8d
    or r9d, 32
    sub r9d, 'a'
    cmp r9d, 25
    jbe .check
    sub r8d, '0'
    cmp r8d, 9
    jbe .check
.bin:
    lea rax, [bin]
    mov edx, 3
    ret
.ok:
    mov rdx, rcx
    ret
section .rodata
bin: db "bin"
section .text

; block: one content block of a tool result.
; in  rdi = ARENA*, rsi = block node, rdx, rcx = server, r8 = 1 when resources are
; readable      out rax = block
PRIV block
    ENTER BUF_size + BUF_size + 112
    mov rbx, rdi
    mov r12, rsi
    mov [L(0)], rdx             ; server
    mov [L(8)], rcx
    mov [L(16)], r8
    lea rdi, [L(96)]
    mov esi, BUF_size * 2
    call mem_zero
    JGET r12, "resource"
    mov r13, rax                ; resource or 0
    JSTR r12, "type"
    test rax, rax
    jz .unsupported
    mov r14, rax
    mov r15, rdx
    STREQ r14, r15, "text"
    jnz .text
    STREQ r14, r15, "audio"
    jnz .audio
    STREQ r14, r15, "image"
    jnz .image
    STREQ r14, r15, "resource"
    jnz .resource
    STREQ r14, r15, "resource_link"
    jnz .link
    jmp .unsupported
.text:
    STROR r12, "text", ""
    mov rsi, rax
    mov rdi, rbx
    call mcr_text_block
    jmp .free
.audio:
    STROR r12, "mimeType", "undefined"
    mov qword [rt + BUF.len], 0
    lea rdi, [rt]
    mov rsi, rax
    BFMT rdi, "[audio %s omitted]", rsi, rdx
    jmp .rt
.image:
    JGET r12, "data"
    mov r14, rax
    JGET r12, "mimeType"
    mov rdx, rax
    mov rsi, r14
    mov rdi, rbx
    mov rcx, [L(0)]
    mov r8, [L(8)]
    LSTR r9, rax, "image"
    sub rsp, 8
    push rax
    call image
    add rsp, 16
    jmp .free
.resource:
    JSTR r13, "text"
    test rax, rax
    jz .blob
    mov rsi, rax
    mov rdi, rbx
    call mcr_text_block
    jmp .free
.blob:
    JSTR r13, "blob"
    test rax, rax
    jz .unsupported
    mov [L(24)], rax
    mov [L(32)], rdx
    STROR r13, "mimeType", "unknown type"
    mov [L(40)], rax
    mov [L(48)], rdx
    STROR r13, "uri", ""
    mov [L(56)], rax
    mov [L(64)], rdx
    mov rsi, [L(48)]
    mov rdx, rsi
    mov rsi, [L(40)]
    lea rdi, [L(96)]
    call str_lower
    mov rdi, [L(96) + BUF.ptr]
    mov rsi, [L(96) + BUF.len]
    LSTR rdx, rcx, "image/"
    call str_starts
    test eax, eax
    jz .binary
    STROR r13, "uri", "undefined"
    mov qword [rt + BUF.len], 0
    lea rdi, [rt]
    mov rsi, rax
    BFMT rdi, "resource %s", rsi, rdx
    mov rdi, rbx
    lea rsi, [rt]
    call buf_dup
    mov r14, rax
    mov r15, rdx
    JGET r13, "blob"
    mov r12, rax
    JGET r13, "mimeType"
    mov rdx, rax
    mov rsi, r12
    mov rdi, rbx
    mov rcx, [L(0)]
    mov r8, [L(8)]
    mov r9, r14
    sub rsp, 8
    push r15
    call image
    add rsp, 16
    jmp .free
.binary:
    lea rdi, [L(96 + BUF_size)]
    mov rsi, [L(24)]
    mov rdx, [L(32)]
    call decode
    test eax, eax
    jnz .decoded
    STROR r13, "uri", "undefined"
    mov qword [rt + BUF.len], 0
    lea rdi, [rt]
    mov rsi, rax
    BFMT rdi, "[resource %s (%s) from MCP server %s omitted: it is not valid base64]", rsi, rdx, qword [L(40)], qword [L(48)], qword [L(0)], qword [L(8)]
    jmp .rt
.decoded:
    ; the type before ";"
    mov rdi, [L(96) + BUF.ptr]
    mov rsi, [L(96) + BUF.len]
    mov dl, ';'
    call str_find_byte
    test rax, rax
    jns .cut
    mov rax, [L(96) + BUF.len]
.cut:
    mov rsi, rax
    mov rdi, [L(96) + BUF.ptr]
    call str_trim
    mov rdi, rax
    mov rsi, rdx
    call textual
    test eax, eax
    jz .file
    mov qword [rt + BUF.len], 0
    lea rdi, [rt]
    mov rsi, [L(96 + BUF_size) + BUF.ptr]
    mov rdx, [L(96 + BUF_size) + BUF.len]
    call utf8_lossy
    jmp .rt
.file:
    mov rdi, [L(56)]
    mov rsi, [L(64)]
    call extension
    mov rcx, rax
    mov r8, rdx
    mov rdi, rbx
    mov rsi, [L(96 + BUF_size) + BUF.ptr]
    mov rdx, [L(96 + BUF_size) + BUF.len]
    call save
    mov r14, rax
    mov r15, rdx
    mov qword [rt + BUF.len], 0
    lea rdi, [rt]
    BFMT rdi, "[Binary resource %s (%s, ", qword [L(56)], qword [L(64)], qword [L(40)], qword [L(48)]
    lea rdi, [rt]
    mov rsi, [L(96 + BUF_size) + BUF.len]
    call size_text
    lea rdi, [rt]
    test r14, r14
    js .unsaved
    BFMT rdi, ") saved to %s]", r14, r15
    jmp .rt
.unsaved:
    mov rdi, r14
    call err_text
    lea rdi, [rt]
    mov rsi, rax
    BFMT rdi, ") could not be saved: %s]", rsi, rdx
    jmp .rt
.link:
    mov qword [rt + BUF.len], 0
    STROR r12, "uri", ""
    mov [L(24)], rax
    mov [L(32)], rdx
    JSTR r12, "title"
    test rax, rax
    jnz .titled
    STROR r12, "name", ""
.titled:
    lea rdi, [rt]
    mov rsi, rax
    BFMT rdi, `[Resource %s "%s"`, qword [L(24)], qword [L(32)], rsi, rdx
    ; (mime, size)
    mov qword [L(40)], 0        ; anything yet
    JSTR r12, "mimeType"
    test rax, rax
    jz .size
    mov r14, rax
    mov r15, rdx
    lea rdi, [rt]
    BFMT rdi, " (%s", r14, r15
    mov qword [L(40)], 1
.size:
    JGET r12, "size"
    mov rdi, rax
    call json_i64
    test edx, edx
    jz .close
    test rax, rax
    js .close
    mov r14, rax
    lea rdi, [rt]
    LSTR rsi, rdx, ", "
    cmp qword [L(40)], 0
    jne .sep
    LSTR rsi, rdx, " ("
.sep:
    call buf_append
    lea rdi, [rt]
    mov rsi, r14
    call size_text
    mov qword [L(40)], 1
.close:
    cmp qword [L(40)], 0
    je .description
    lea rdi, [rt]
    mov sil, ')'
    call buf_byte
.description:
    JSTR r12, "description"
    test rax, rax
    jz .read
    test rdx, rdx
    jz .read
    mov r14, rax
    mov r15, rdx
    lea rdi, [rt]
    BFMT rdi, ": %s", r14, r15
.read:
    cmp qword [L(16)], 0
    je .end
    lea rdi, [rt]
    BFMT rdi, `. Read it with read_mcp_resource (server "%s")`, qword [L(0)], qword [L(8)]
.end:
    lea rdi, [rt]
    mov sil, ']'
    call buf_byte
    jmp .rt
.unsupported:
    STROR r12, "type", "undefined"
    mov qword [rt + BUF.len], 0
    lea rdi, [rt]
    mov rsi, rax
    BFMT rdi, "[unsupported MCP content %s]", rsi, rdx
.rt:
    mov rdi, rbx
    call block_from_rt
.free:
    mov r12, rax
    lea rdi, [L(96)]
    call buf_free
    lea rdi, [L(96 + BUF_size)]
    call buf_free
    mov rax, r12
    LEAVE

; summary: a long text cut in the middle, with the whole saved to a file
; in  rdi = ARENA*, rsi, rdx = text, rcx = details node     out rax = text block
PRIV summary
    ENTER BUF_size + 56
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    mov [L(0)], rcx
    lea rdi, [L(32)]
    mov esi, BUF_size
    call mem_zero
    mov rdi, rbx
    mov rsi, r12
    mov rdx, r13
    LSTR rcx, r8, "txt"
    call save
    mov r14, rax
    mov r15, rdx
    ; lines: newlines, plus an unterminated last one
    xor ecx, ecx
    xor edx, edx
.count:
    cmp rdx, r13
    jae .counted
    cmp byte [r12 + rdx], 10
    jne .c
    inc rcx
.c:
    inc rdx
    jmp .count
.counted:
    cmp byte [r12 + r13 - 1], 10
    je .lines
    inc rcx
.lines:
    mov [L(8)], rcx
    lea rax, [r13 + 3]
    shr rax, 2
    mov [L(16)], rax
    lea rdi, [L(32)]
    BFMT rdi, `Warning: truncated output (original token count: %u)\nTotal output lines: %u\n\n`, qword [L(16)], qword [L(8)]
    ; head and tail at character boundaries
    mov r8d, LIMIT / 2
.head:
    mov al, [r12 + r8]
    and al, 0xc0
    cmp al, 0x80
    jne .headed
    dec r8
    jmp .head
.headed:
    mov [L(8)], r8
    lea r9, [r13 - LIMIT / 2]
.tail:
    mov al, [r12 + r9]
    and al, 0xc0
    cmp al, 0x80
    jne .tailed
    inc r9
    jmp .tail
.tailed:
    mov [L(16)], r9
    lea rdi, [r12 + r8]
    mov rsi, r9
    sub rsi, r8
    call utf8_count
    mov [L(24)], rax
    lea rdi, [L(32)]
    mov rsi, r12
    mov rdx, [L(8)]
    call buf_append
    lea rdi, [L(32)]
    BFMT rdi, "…%u chars truncated…", qword [L(24)]
    lea rdi, [L(32)]
    mov rax, [L(16)]
    lea rsi, [r12 + rax]
    mov rdx, r13
    sub rdx, rax
    call buf_append
    lea rdi, [L(32)]
    test r14, r14
    js .unsaved
    BFMT rdi, `\n\n[Full output: %s (read it with offset/limit)]`, r14, r15
    mov rdi, rbx
    mov rsi, [L(0)]
    mov r8, r14
    mov r9, r15
    LSTR rdx, rcx, "fullOutputPath"
    call json_set_str
    jmp .block
.unsaved:
    mov rdi, r14
    call err_text
    lea rdi, [L(32)]
    mov rsi, rax
    BFMT rdi, `\n\n[Could not save the full output: %s]`, rsi, rdx
.block:
    mov rdi, rbx
    mov rsi, [L(32) + BUF.ptr]
    mov rdx, [L(32) + BUF.len]
    call mcr_text_block
    mov r12, rax
    lea rdi, [L(32)]
    call buf_free
    mov rax, r12
    LEAVE

; mcr_convert: the result of a tools/call (or of a resource read) as Typo stores it.
; in  rdi = ARENA*, rsi = server STR*, rdx = tool STR*, rcx = result node (in that arena;
;     taken apart), r8 = 1 when the server's resources can be read
; out rax = {content, details, structuredContent, isError?}, rdx = 1 for an error
FUNC mcr_convert
    ENTER BUF_size + 72
    mov rbx, rdi
    mov [L(0)], rsi
    mov [L(8)], rdx
    mov r12, rcx
    mov [L(16)], r8
    lea rdi, [L(40)]
    mov esi, BUF_size
    call mem_zero
    mov rdi, r12
    LSTR rsi, rdx, "_meta"
    call json_remove
    mov rdi, rbx
    call json_new_arr
    mov r13, rax                ; content
    JGET r12, "content"
    mov rdi, rax
    call json_first
    mov r14, rax
.block:
    test r14, r14
    jz .structured
    mov rdi, rbx
    mov rsi, r14
    mov rax, [L(0)]
    mov rdx, [rax]
    mov rcx, [rax + 8]
    mov r8, [L(16)]
    call block
    mov rdi, r13
    mov rsi, rax
    call json_push
    mov r14, [r14 + JN.next]
    jmp .block
.structured:
    cmp qword [r13 + JN.len], 0
    jne .failed
    JGET r12, "structuredContent"
    test rax, rax
    jz .failed
    mov r14, rax
    mov qword [rt + BUF.len], 0
    lea rdi, [rt]
    mov rsi, r14
    mov edx, 2
    call json_write_pretty
    mov rdi, rbx
    call block_from_rt
    mov rdi, r13
    mov rsi, rax
    call json_push
.failed:
    JGET r12, "isError"
    mov rdi, rax
    xor esi, esi
    call json_bool
    mov [L(24)], rax
    and qword [L(24)], 1
    ; the texts, joined
    mov rdi, r13
    call json_first
    mov r14, rax
    xor r15d, r15d              ; any text yet
.join:
    test r14, r14
    jz .joined
    JSTR r14, "text"
    mov r14, [r14 + JN.next]
    test rax, rax
    jz .join
    mov [L(32)], rax
    test r15d, r15d
    jz .first
    push rdx
    push rax
    lea rdi, [L(40)]
    mov sil, 10
    call buf_byte
    pop rax
    pop rdx
.first:
    mov r15d, 1
    lea rdi, [L(40)]
    mov rsi, rax
    call buf_append
    jmp .join
.joined:
    cmp qword [L(40) + BUF.len], 0
    jne .details
    cmp qword [L(24)], 0
    je .details
    mov rax, [L(0)]
    mov rcx, [L(8)]
    lea rdi, [L(40)]
    BFMT rdi, "MCP tool %s/%s returned an error", qword [rax], qword [rax + 8], qword [rcx], qword [rcx + 8]
    mov rdi, rbx
    mov rsi, [L(40) + BUF.ptr]
    mov rdx, [L(40) + BUF.len]
    call mcr_text_block
    mov rdi, r13
    mov rsi, rax
    call json_push
.details:
    mov rdi, rbx
    call json_new_obj
    mov r14, rax                ; details
    mov rax, [L(0)]
    mov rdi, rbx
    mov r8, [rax]
    mov r9, [rax + 8]
    mov rsi, r14
    LSTR rdx, rcx, "server"
    call json_set_str
    mov rax, [L(8)]
    mov rdi, rbx
    mov r8, [rax]
    mov r9, [rax + 8]
    mov rsi, r14
    LSTR rdx, rcx, "tool"
    call json_set_str
    cmp qword [L(40) + BUF.len], LIMIT
    jbe .payload
    mov rdi, rbx
    mov rsi, [L(40) + BUF.ptr]
    mov rdx, [L(40) + BUF.len]
    mov rcx, r14
    call summary
    mov r15, rax
    ; the summary first, then only the images
    mov rdi, rbx
    call json_new_arr
    mov [L(32)], rax
    mov rdi, rax
    mov rsi, r15
    call json_push
    mov rdi, r13
    call json_first
    mov r15, rax
.keep:
    test r15, r15
    jz .kept
    mov r13, [r15 + JN.next]
    JSTR r15, "type"
    STREQ rax, rdx, "image"
    jz .drop
    mov qword [r15 + JN.next], 0
    mov rdi, [L(32)]
    mov rsi, r15
    call json_push
.drop:
    mov r15, r13
    jmp .keep
.kept:
    mov r13, [L(32)]
.payload:
    mov rdi, rbx
    call json_new_obj
    mov r15, rax
    mov rdi, rbx
    JSETN rdi, r15, "content", r13
    mov rdi, rbx
    JSETN rdi, r15, "details", r14
    mov rdi, rbx
    JSETN rdi, r15, "structuredContent", r12
    cmp qword [L(24)], 0
    je .done
    mov rdi, rbx
    mov qword [L(32)], 1
    JSETB rdi, r15, "isError", [L(32)]
.done:
    lea rdi, [L(40)]
    call buf_free
    mov rax, r15
    mov rdx, [L(24)]
    LEAVE

; ---- SHA-256 ----

section .rodata
align 16
k256:
    dd 0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5
    dd 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174
    dd 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da
    dd 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967
    dd 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85
    dd 0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070
    dd 0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3
    dd 0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2
h256:
    dd 0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19
section .text

; compress: one 64-byte block.  in rdi = 8 dwords of state, rsi = block
PRIV compress
    ENTER 64 * 4 + 40
    mov r12, rdi
    xor ecx, ecx
.load:
    mov eax, [rsi + rcx * 4]
    bswap eax
    mov [L(0) + rcx * 4], eax
    inc ecx
    cmp ecx, 16
    jb .load
.expand:
    mov eax, [L(0) + rcx * 4 - 15 * 4]
    mov edx, eax
    mov ebx, eax
    ror eax, 7
    ror edx, 18
    shr ebx, 3
    xor eax, edx
    xor eax, ebx
    add eax, [L(0) + rcx * 4 - 16 * 4]
    add eax, [L(0) + rcx * 4 - 7 * 4]
    mov edx, [L(0) + rcx * 4 - 2 * 4]
    mov ebx, edx
    mov esi, edx
    ror edx, 17
    ror ebx, 19
    shr esi, 10
    xor edx, ebx
    xor edx, esi
    add eax, edx
    mov [L(0) + rcx * 4], eax
    inc ecx
    cmp ecx, 64
    jb .expand
    ; working variables a..h
    %define V(i) dword [L(256) + (i) * 4]
    mov rax, [r12]
    mov [L(256)], rax
    mov rax, [r12 + 8]
    mov [L(264)], rax
    mov rax, [r12 + 16]
    mov [L(272)], rax
    mov rax, [r12 + 24]
    mov [L(280)], rax
    xor ecx, ecx
.round:
    mov eax, V(4)               ; e
    mov edx, eax
    mov ebx, eax
    ror eax, 6
    ror edx, 11
    ror ebx, 25
    xor eax, edx
    xor eax, ebx                ; S1
    mov edx, V(5)
    xor edx, V(6)
    and edx, V(4)
    xor edx, V(6)               ; ch
    add eax, edx
    add eax, V(7)
    lea rsi, [k256]
    add eax, [rsi + rcx * 4]
    add eax, [L(0) + rcx * 4]   ; temp1
    mov r8d, eax
    mov eax, V(0)
    mov edx, eax
    mov ebx, eax
    ror eax, 2
    ror edx, 13
    ror ebx, 22
    xor eax, edx
    xor eax, ebx                ; S0
    mov edx, V(0)
    mov ebx, edx
    or edx, V(1)
    and edx, V(2)
    and ebx, V(1)
    or edx, ebx                 ; maj
    add eax, edx                ; temp2
    ; shift
    mov edx, V(6)
    mov V(7), edx
    mov edx, V(5)
    mov V(6), edx
    mov edx, V(4)
    mov V(5), edx
    mov edx, V(3)
    add edx, r8d
    mov V(4), edx
    mov edx, V(2)
    mov V(3), edx
    mov edx, V(1)
    mov V(2), edx
    mov edx, V(0)
    mov V(1), edx
    add eax, r8d
    mov V(0), eax
    inc ecx
    cmp ecx, 64
    jb .round
    xor ecx, ecx
.add:
    mov eax, V(rcx)
    add [r12 + rcx * 4], eax
    inc ecx
    cmp ecx, 8
    jb .add
    %undef V
    LEAVE

; mcr_sha256: in rdi = bytes, rsi = length, rdx = 32 bytes of output
FUNC mcr_sha256
    ENTER 32 + 128 + 8
    mov r12, rdi
    mov r13, rsi
    mov r14, rdx
    mov r15, rsi                ; total
    lea rsi, [h256]
    xor ecx, ecx
.init:
    mov eax, [rsi + rcx * 4]
    mov [L(0) + rcx * 4], eax
    inc ecx
    cmp ecx, 8
    jb .init
.whole:
    cmp r13, 64
    jb .rest
    lea rdi, [L(0)]
    mov rsi, r12
    call compress
    add r12, 64
    sub r13, 64
    jmp .whole
.rest:
    lea rdi, [L(32)]
    mov esi, 128
    call mem_zero
    lea rdi, [L(32)]
    mov rsi, r12
    mov rdx, r13
    call mem_copy
    mov byte [L(32) + r13], 0x80
    mov ebx, 64
    cmp r13, 56
    jb .len
    mov ebx, 128
.len:
    mov rax, r15
    shl rax, 3
    bswap rax
    mov [L(32) + rbx - 8], rax
    lea rdi, [L(0)]
    lea rsi, [L(32)]
    call compress
    cmp ebx, 128
    jne .out
    lea rdi, [L(0)]
    lea rsi, [L(96)]
    call compress
.out:
    xor ecx, ecx
.word:
    mov eax, [L(0) + rcx * 4]
    bswap eax
    mov [r14 + rcx * 4], eax
    inc ecx
    cmp ecx, 8
    jb .word
    LEAVE
