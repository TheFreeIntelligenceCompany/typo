; The MCP tools of a session: which servers connect, what is declared to the model, the
; tool_search and resource tools, the "mcp_servers" prompt section and the calls
; (../src/mcp/registry.rs, search.rs, resources.rs).
; There is no codemode in this build: a server with that exposure is reachable through
; tool_search when another server turns it on, as in the Rust program without codemode.
%include "inc/typo.inc"
%include "src/mcp.inc"
%include "src/agent.inc"

STARTUP_WAIT equ 10000

; kinds of an entry
K_SERVER    equ 0
K_LIST      equ 1
K_TEMPLATES equ 2
K_READ      equ 3

struc ENT
    .srv      resq 1            ; SRV* of a server tool
    .kind     resq 1
    .name     resb STR_size     ; declared name
    .original resb STR_size
    .def      resq 1            ; {name, description, parameters}
    .active   resq 1
    .direct   resq 1
endstruc

; one call of a tool of this module
struc CALL
    .next     resq 1            ; waiters list
    .tc       resq 1            ; TOOLCALL*
    .ent      resq 1            ; ENT* (0 for tool_search)
    .srv      resq 1            ; server waited for, 0 = all connections
    .req      resq 1
    .done     resq 1
    .parts    resq 1            ; aggregate listing: array of per-server collectors
    .left     resq 1
endstruc

; the listing of one server inside a resource call
struc PART
    .call     resq 1
    .srv      resq 1
    .items    resq 1            ; array node
    .seen     resq 1            ; object of cursors
    .pages    resq 1
    .error    resb STR_size
    .req      resq 1
    .next     resq 1
endstruc

section .bss
alignb 8
rg_args:     resq 1
rg_cwd:      resq 2
rg_servers:  resb BUF_size      ; SRV*, config order
rg_errors:   resb BUF_size      ; STR
rg_entries:  resb BUF_size      ; ENT*, registration order
rg_waiters:  resq 1             ; CALL list
rg_pending:  resq 1             ; handshakes in flight
rg_on:       resq 1             ; mcp_init ran
rg_search:   resq 1             ; tool_search is declared
rg_starting: resq 1             ; mcp_init is still waiting: do not register yet
rg_relisting: resq 1
rg_warned:   resq 1
rg_text:     resb BUF_size
rg_evarena:  resb ARENA_size
toolset:     resb TOOLSET_size

section .text

; ---- small helpers ----

; in_list: is a name among a BUF of STR?  in rdi, rsi = name, rdx = BUF*    out eax
PRIV in_list
    ENTER
    mov r12, rdi
    mov r13, rsi
    mov r14, rdx
    xor ebx, ebx
.next:
    cmp rbx, [r14 + BUF.len]
    jae .no
    mov rax, [r14 + BUF.ptr]
    mov rdi, [rax + rbx]
    mov rsi, [rax + rbx + 8]
    mov rdx, r12
    mov rcx, r13
    call str_eq
    test eax, eax
    jnz .out
    add rbx, STR_size
    jmp .next
.no:
    xor eax, eax
.out:
    LEAVE

; excluded / explicit: --exclude-tools / --tools.  in rdi, rsi = name    out eax
PRIV excluded
    mov rdx, [rg_args]
    add rdx, ARGS.exclude_tools
    jmp in_list
PRIV explicit
    mov rdx, [rg_args]
    add rdx, ARGS.tools
    jmp in_list

; allowlist: is only what --tools names offered?   out eax
PRIV allowlist
    mov rax, [rg_args]
    movzx eax, byte [rax + ARGS.tool_allowlist]
    mov rcx, [rg_args]
    or al, [rcx + ARGS.no_tools]
    ret

; enabled: in rdi = SRV*    out eax
PRIV enabled
    ENTER
    mov rdi, [rdi + SRV.cfg]
    LSTR rsi, rdx, "enabled"
    call json_get
    mov rdi, rax
    mov esi, 1
    call json_bool
    LEAVE

; has_resources: a ready server with the resources capability that is not hidden
; in  rdi = SRV*    out eax
PRIV has_resources
    ENTER
    mov rbx, rdi
    cmp qword [rbx + SRV.state], ST_READY
    jne .no
    JGET [rbx + SRV.caps], "resources"
    test rax, rax
    jz .no
    JSTR [rbx + SRV.cfg], "exposure"
    STREQ rax, rdx, "hidden"
    jnz .no
    mov eax, 1
    LEAVE
.no:
    xor eax, eax
    LEAVE

; find_entry: by declared name.  in rdi, rsi = name    out rax = ENT* or 0
PRIV find_entry
    ENTER
    mov r12, rdi
    mov r13, rsi
    xor ebx, ebx
.next:
    cmp rbx, [rg_entries + BUF.len]
    jae .none
    mov rax, [rg_entries + BUF.ptr]
    mov r14, [rax + rbx]
    mov rdi, [r14 + ENT.name]
    mov rsi, [r14 + ENT.name + 8]
    mov rdx, r12
    mov rcx, r13
    call str_eq
    test eax, eax
    jnz .found
    add rbx, 8
    jmp .next
.found:
    mov rax, r14
    LEAVE
.none:
    xor eax, eax
    LEAVE

PRIV add_entry                  ; rdi = ENT*
    ENTER 16
    mov [L(0)], rdi
    lea rdi, [rg_entries]
    lea rsi, [L(0)]
    mov edx, 8
    call buf_append
    LEAVE

; ---- names and definitions ----

; sanitized: "mcp__<server>__<tool>" with everything but ASCII letters and digits as "_",
; one per UTF-16 unit.  in rdi = BUF*, rsi = text, rdx = length
PRIV sanitize
    ENTER
    mov rbx, rdi
    mov r12, rsi
    lea r13, [rsi + rdx]
.next:
    cmp r12, r13
    jae .done
    mov rdi, r12
    mov rsi, r13
    call utf8_decode
    add r12, rdx
    mov r14d, eax
    mov ecx, eax
    or ecx, 32
    sub ecx, 'a'
    cmp ecx, 25
    jbe .keep
    mov ecx, eax
    sub ecx, '0'
    cmp ecx, 9
    jbe .keep
    cmp r14d, 0x10000
    jb .one
    mov rdi, rbx
    mov sil, '_'
    call buf_byte
.one:
    mov r14d, '_'
.keep:
    mov rdi, rbx
    mov esi, r14d
    call buf_byte
    jmp .next
.done:
    LEAVE

; tool_name: the declared name of a server's tool
; in  rdi = SRV*, rsi, rdx = tool name, rcx = 1 to add the hash suffix (a duplicate)
; out rax, rdx = name in arena_perm
PRIV tool_name
    ENTER BUF_size + BUF_size + 64
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    mov r14, rcx
    lea rdi, [L(0)]
    mov esi, BUF_size * 2
    call mem_zero
    lea rdi, [L(0)]
    LSTR rsi, rdx, "mcp__"
    call buf_append
    lea rdi, [L(0)]
    mov rsi, [rbx + SRV.name]
    mov rdx, [rbx + SRV.name + 8]
    call sanitize
    lea rdi, [L(0)]
    LSTR rsi, rdx, "__"
    call buf_append
    lea rdi, [L(0)]
    mov rsi, r12
    mov rdx, r13
    call sanitize
    test r14, r14
    jnz .suffix
    cmp qword [L(0) + BUF.len], 64
    jbe .done
.suffix:
    ; 55 characters, "_", 8 hex digits of sha256(server \0 tool)
    lea rdi, [L(BUF_size)]
    mov rsi, [rbx + SRV.name]
    mov rdx, [rbx + SRV.name + 8]
    call buf_append
    lea rdi, [L(BUF_size)]
    xor esi, esi
    call buf_byte
    lea rdi, [L(BUF_size)]
    mov rsi, r12
    mov rdx, r13
    call buf_append
    mov rdi, [L(BUF_size) + BUF.ptr]
    mov rsi, [L(BUF_size) + BUF.len]
    lea rdx, [L(BUF_size * 2)]
    call mcr_sha256
    cmp qword [L(0) + BUF.len], 55
    jbe .add
    mov qword [L(0) + BUF.len], 55
.add:
    mov eax, [L(BUF_size * 2)]
    bswap eax
    mov r15d, eax
    lea rdi, [L(0)]
    BFMT rdi, "_%08x", r15
.done:
    lea rdi, [arena_perm]
    lea rsi, [L(0)]
    call buf_dup
    mov r12, rax
    mov r13, rdx
    lea rdi, [L(0)]
    call buf_free
    lea rdi, [L(BUF_size)]
    call buf_free
    mov rax, r12
    mov rdx, r13
    LEAVE

; make_def: {name, description, parameters}.  in rdi, rsi = name, rdx, rcx =
; description, r8 = schema node     out rax
PRIV make_def
    ENTER
    mov r12, rdi
    mov r13, rsi
    mov r14, rdx
    mov r15, rcx
    mov rbx, r8
    lea rdi, [arena_perm]
    call json_new_obj
    push rax
    push rax
    lea rdi, [arena_perm]
    mov rsi, rax
    mov r8, r12
    mov r9, r13
    LSTR rdx, rcx, "name"
    call json_set_str
    mov rsi, [rsp]
    lea rdi, [arena_perm]
    mov r8, r14
    mov r9, r15
    LSTR rdx, rcx, "description"
    call json_set_str
    mov rsi, [rsp]
    lea rdi, [arena_perm]
    mov r8, rbx
    LSTR rdx, rcx, "parameters"
    call json_set
    pop rax
    pop rax
    LEAVE

; server_entry: the entry of one listed tool.  in rdi = SRV*, rsi = tool node, rdx = 1
; when another tool of the server has the same plain name     out rax = ENT* or 0
PRIV server_entry
    ENTER 112
    mov rbx, rdi
    mov r12, rsi
    mov [L(0)], rdx
    JSTR r12, "name"
    test rax, rax
    jz .none
    mov r13, rax                ; original
    mov r14, rdx
    mov rdi, rbx
    mov rsi, rax
    mov rcx, [L(0)]
    call tool_name
    mov [L(8)], rax             ; name
    mov [L(16)], rdx
    mov rdi, rax
    mov rsi, rdx
    call excluded
    test eax, eax
    jnz .none
    mov rdi, [rbx + SRV.cfg]
    mov rsi, r13
    mov rdx, r14
    call mcf_exposure
    mov r15d, eax               ; exposure
    cmp eax, EX_HIDDEN
    je .none
    mov rdi, [L(8)]
    mov rsi, [L(16)]
    call explicit
    mov [L(24)], rax
    and qword [L(24)], 1
    cmp r15d, EX_DIRECT
    jne .schema
    cmp qword [L(24)], 0
    jne .schema
    call allowlist
    test eax, eax
    jnz .none
.schema:
    JGET r12, "inputSchema"
    mov rsi, rax
    lea rdi, [arena_perm]
    test rax, rax
    jz .empty
    cmp byte [rax + JN.type], JT_NULL
    je .empty
    cmp byte [rax + JN.type], JT_OBJ
    jne .none
    call json_clone
    jmp .typed
.empty:
    call json_new_obj
.typed:
    mov [L(32)], rax            ; schema
    JGET rax, "type"
    test rax, rax
    jnz .props
    lea rdi, [arena_perm]
    mov rsi, [L(32)]
    LSTR rdx, rcx, "type"
    LSTR r8, r9, "object"
    call json_set_str
.props:
    JGET [L(32)], "properties"
    test rax, rax
    jnz .described
    lea rdi, [arena_perm]
    call json_new_obj
    lea rdi, [arena_perm]
    JSETN rdi, [L(32)], "properties", rax
.described:
    ; description, else title, else annotations.title, else a plain sentence
    JSTR r12, "description"
    test rax, rax
    jz .title
    mov rdi, rax
    mov rsi, rdx
    call str_trim_js
    test rdx, rdx
    jnz .desc
.title:
    JSTR r12, "title"
    test rax, rax
    jnz .desc
    JGET r12, "annotations"
    mov rdi, rax
    LSTR rsi, rdx, "title"
    call json_get_str
    test rax, rax
    jnz .desc
    mov qword [rg_text + BUF.len], 0
    lea rdi, [rg_text]
    BFMT rdi, "MCP tool %s from server %s", r13, r14, qword [rbx + SRV.name], qword [rbx + SRV.name + 8]
    mov rax, [rg_text + BUF.ptr]
    mov rdx, [rg_text + BUF.len]
.desc:
    mov rsi, rax
    lea rdi, [arena_perm]
    call arena_dup
    mov [L(40)], rax
    mov [L(48)], rdx
    lea rdi, [arena_perm]
    mov rsi, r13
    mov rdx, r14
    call arena_dup
    mov r13, rax
    mov r14, rdx
    lea rdi, [arena_perm]
    mov esi, ENT_size
    call arena_zalloc
    mov r12, rax
    mov [r12 + ENT.srv], rbx
    mov qword [r12 + ENT.kind], K_SERVER
    mov rax, [L(8)]
    mov [r12 + ENT.name], rax
    mov rax, [L(16)]
    mov [r12 + ENT.name + 8], rax
    mov [r12 + ENT.original], r13
    mov [r12 + ENT.original + 8], r14
    mov rdi, [L(8)]
    mov rsi, [L(16)]
    mov rdx, [L(40)]
    mov rcx, [L(48)]
    mov r8, [L(32)]
    call make_def
    mov [r12 + ENT.def], rax
    cmp r15d, EX_DIRECT
    sete al
    movzx eax, al
    mov [r12 + ENT.direct], rax
    or rax, [L(24)]
    mov [r12 + ENT.active], rax
    mov rax, r12
    LEAVE
.none:
    xor eax, eax
    LEAVE

; withdraw: remove the entries of a server (or, with rdi = 0, the resource tools) and
; their declarations
PRIV withdraw
    ENTER
    mov r12, rdi
    xor ebx, ebx
    xor r14d, r14d              ; kept bytes
.next:
    cmp rbx, [rg_entries + BUF.len]
    jae .done
    mov rax, [rg_entries + BUF.ptr]
    mov r13, [rax + rbx]
    add rbx, 8
    cmp [r13 + ENT.srv], r12
    jne .keep
    cmp qword [r13 + ENT.active], 0
    je .next
    mov rdi, [r13 + ENT.name]
    mov rsi, [r13 + ENT.name + 8]
    call agent_undeclare
    jmp .next
.keep:
    mov rax, [rg_entries + BUF.ptr]
    mov [rax + r14], r13
    add r14, 8
    jmp .next
.done:
    mov [rg_entries + BUF.len], r14
    LEAVE

; register: offer the tools a ready server listed.  in rdi = SRV*
PRIV register
    ENTER 80
    mov rbx, rdi
    ; what was active stays active (tool_search loaded it)
    xor eax, eax
    mov [L(0)], rax
    mov [L(8)], rax
    mov [L(16)], rax
    xor r12d, r12d
.old:
    cmp r12, [rg_entries + BUF.len]
    jae .withdraw
    mov rax, [rg_entries + BUF.ptr]
    mov r13, [rax + r12]
    add r12, 8
    cmp [r13 + ENT.srv], rbx
    jne .old
    cmp qword [r13 + ENT.active], 0
    je .old
    lea rdi, [L(0)]
    mov rsi, [r13 + ENT.name]
    mov rdx, [r13 + ENT.name + 8]
    call buf_str
    jmp .old
.withdraw:
    mov rdi, rbx
    call withdraw
    mov rdi, [rbx + SRV.tools]
    call json_first
    mov r12, rax
.tool:
    test r12, r12
    jz .done
    ; does another tool of this server spell the same plain name?
    mov qword [L(24)], 0
    JSTR r12, "name"
    mov rdi, rbx
    mov rsi, rax
    xor ecx, ecx
    call tool_name
    mov [L(32)], rax
    mov [L(40)], rdx
    xor r14d, r14d              ; how many
    mov rdi, [rbx + SRV.tools]
    call json_first
    mov r13, rax
.other:
    test r13, r13
    jz .counted
    JSTR r13, "name"
    mov rdi, rbx
    mov rsi, rax
    xor ecx, ecx
    call tool_name
    mov rdi, rax
    mov rsi, rdx
    mov rdx, [L(32)]
    mov rcx, [L(40)]
    call str_eq
    add r14d, eax
    mov r13, [r13 + JN.next]
    jmp .other
.counted:
    xor edx, edx
    cmp r14d, 1
    seta dl
    mov rdi, rbx
    mov rsi, r12
    call server_entry
    test rax, rax
    jz .next
    mov r13, rax
    ; a name another server took stays with it
    mov rdi, [r13 + ENT.name]
    mov rsi, [r13 + ENT.name + 8]
    call find_entry
    test rax, rax
    jz .free
    cmp [rax + ENT.srv], rbx
    je .next
    mov r14, [rax + ENT.srv]
    ERRLN `Warning: MCP: %s: tool "%s" is not offered: server "%s" already has %s. Rename one of the two servers.`, qword [rbx + SRV.name], qword [rbx + SRV.name + 8], qword [r13 + ENT.original], qword [r13 + ENT.original + 8], qword [r14 + SRV.name], qword [r14 + SRV.name + 8], qword [r13 + ENT.name], qword [r13 + ENT.name + 8]
    jmp .next
.free:
    mov rdi, [r13 + ENT.name]
    mov rsi, [r13 + ENT.name + 8]
    lea rdx, [L(0)]
    call in_list
    test eax, eax
    jz .add
    mov qword [r13 + ENT.active], 1
.add:
    mov rdi, r13
    call add_entry
    cmp qword [r13 + ENT.active], 0
    je .next
    mov rdi, [r13 + ENT.def]
    call agent_declare
.next:
    mov r12, [r12 + JN.next]
    jmp .tool
.done:
    lea rdi, [L(0)]
    call buf_free
    call register_resources
    LEAVE

; ---- resource tools ----

section .rodata
d_list: db "Lists resources provided by MCP servers. Resources allow servers to share data that provides context to language models, such as files, database schemas, or application-specific information. Prefer resources over web search when possible."
d_list_len equ $ - d_list
d_templates: db "Lists resource templates provided by MCP servers. Parameterized resource templates allow servers to share data that takes parameters and provides context to language models, such as files, database schemas, or application-specific information. Prefer resource templates over web search when possible."
d_templates_len equ $ - d_templates
d_read: db "Read a specific resource from an MCP server given the server name and resource URI."
d_read_len equ $ - d_read
j_list: db '{"type":"object","properties":{"server":{"type":"string","description":"MCP server name. Omit to list every server with resources."},"cursor":{"type":"string","description":"Opaque cursor from a previous call with the same server; omit for the first page."}},"additionalProperties":false}'
j_list_len equ $ - j_list
j_read: db `{"type":"object","properties":{"server":{"type":"string","description":"MCP server name exactly as configured. Must match the 'server' field returned by list_mcp_resources."},"uri":{"type":"string","description":"Resource URI to read. Must be one of the URIs returned by list_mcp_resources."}},"required":["server","uri"],"additionalProperties":false}`
j_read_len equ $ - j_read
n_list: db "list_mcp_resources"
n_list_len equ $ - n_list
n_templates: db "list_mcp_resource_templates"
n_templates_len equ $ - n_templates
n_read: db "read_mcp_resource"
n_read_len equ $ - n_read
align 8
resource_kinds:             ; kind, name, description, schema
    dq K_LIST, n_list, n_list_len, d_list, d_list_len, j_list, j_list_len
    dq K_TEMPLATES, n_templates, n_templates_len, d_templates, d_templates_len, j_list, j_list_len
    dq K_READ, n_read, n_read_len, d_read, d_read_len, j_read, j_read_len
    dq 0
s_search: db "tool_search"
s_search_len equ $ - s_search
j_search: db '{"name":"tool_search","description":"# Tool discovery\n\nSearches over deferred tool metadata with BM25 and exposes matching tools for the next model call.\n\nSome of the tools, such as tools of MCP servers, may not have been provided to you upfront, and you should use this tool (`tool_search`) to search for the required tools. For MCP tool discovery, always use `tool_search`.","parameters":{"type":"object","properties":{"query":{"type":"string","description":"Search query for deferred tools."},"limit":{"type":"number","description":"Maximum number of tools to return. Defaults to 8."}},"required":["query"]}}'
j_search_len equ $ - j_search
section .text

; mcp_tool_name: in rdi, rsi = name    out eax = 1 for the tools this module adds itself
FUNC mcp_tool_name
    ENTER
    mov r12, rdi
    mov r13, rsi
    STREQ r12, r13, "tool_search"
    mov eax, 1
    jnz .out
    lea rbx, [resource_kinds]
.next:
    cmp qword [rbx], 0
    je .no
    mov rdi, [rbx + 8]
    mov rsi, [rbx + 16]
    mov rdx, r12
    mov rcx, r13
    call str_eq
    test eax, eax
    jnz .out
    add rbx, 56
    jmp .next
.no:
    xor eax, eax
.out:
    LEAVE

; register_resources: the three resource tools exist while a connection has resources;
; direct when such a server is, else found by tool_search
PRIV register_resources
    ENTER 32
    xor r12d, r12d              ; any
    xor r13d, r13d              ; direct
    xor ebx, ebx
.server:
    cmp rbx, [rg_servers + BUF.len]
    jae .decide
    mov rax, [rg_servers + BUF.ptr]
    mov r14, [rax + rbx]
    add rbx, 8
    mov rdi, r14
    call has_resources
    test eax, eax
    jz .server
    mov r12d, 1
    JSTR [r14 + SRV.cfg], "exposure"
    STREQ rax, rdx, "direct"
    jz .server
    mov r13d, 1
    jmp .server
.decide:
    lea r14, [resource_kinds]
.kind:
    cmp qword [r14], 0
    je .out
    mov rdi, [r14 + 8]
    mov rsi, [r14 + 16]
    call find_entry
    mov r15, rax
    test r12d, r12d
    jz .none
    test r15, r15
    jz .new
    cmp [r15 + ENT.direct], r13
    je .next
.new:
    mov rdi, [r14 + 8]
    mov rsi, [r14 + 16]
    call excluded
    test eax, eax
    jnz .next
    mov rdi, [r14 + 8]
    mov rsi, [r14 + 16]
    call explicit
    mov [L(0)], rax
    and qword [L(0)], 1
    cmp qword [L(0)], 0
    jne .build
    call allowlist
    test eax, eax
    jnz .next
.build:
    test r15, r15
    jnz .update
    lea rdi, [arena_perm]
    mov rsi, [r14 + 40]
    mov rdx, [r14 + 48]
    call json_parse
    mov r8, rax
    mov rdi, [r14 + 8]
    mov rsi, [r14 + 16]
    mov rdx, [r14 + 24]
    mov rcx, [r14 + 32]
    call make_def
    mov [L(8)], rax
    lea rdi, [arena_perm]
    mov esi, ENT_size
    call arena_zalloc
    mov r15, rax
    mov rax, [r14]
    mov [r15 + ENT.kind], rax
    mov rax, [r14 + 8]
    mov [r15 + ENT.name], rax
    mov rax, [r14 + 16]
    mov [r15 + ENT.name + 8], rax
    mov rax, [L(8)]
    mov [r15 + ENT.def], rax
    mov rdi, r15
    call add_entry
.update:
    mov [r15 + ENT.direct], r13
    cmp r13, [r15 + ENT.active]
    je .next
    mov [r15 + ENT.active], r13
    test r13, r13
    jz .hide
    mov rdi, [r15 + ENT.def]
    call agent_declare
    jmp .next
.hide:
    mov rdi, [r15 + ENT.name]
    mov rsi, [r15 + ENT.name + 8]
    call agent_undeclare
.next:
    add r14, 56
    jmp .kind
.none:
    ; no server has resources: the tools go
    xor edi, edi
    call withdraw
.out:
    LEAVE

; ---- connections ----

; server_done: a handshake ended.  (rdi = 0, rsi = SRV*)
PRIV server_done
    ENTER
    mov rbx, rsi
    dec qword [rg_pending]
    cmp qword [rg_starting], 0
    jne .wake
    mov rdi, rbx
    call report_failure
    cmp qword [rbx + SRV.state], ST_READY
    jne .wake
    mov rdi, rbx
    call register
.wake:
    mov rdi, rbx
    call wake
    LEAVE

PRIV report_failure             ; rdi = SRV*
    ENTER
    mov rbx, rdi
    cmp qword [rbx + SRV.state], ST_FAILED
    je .say
    cmp qword [rbx + SRV.state], ST_AUTH
    jne .out
.say:
    call mcc_err_text_of
    ERRLN "Warning: MCP: %s: %s", qword [rbx + SRV.name], qword [rbx + SRV.name + 8], rax, rdx
.out:
    LEAVE
mcc_err_text_of:
    mov rdi, rbx
    jmp mcc_err_text

PRIV relisted                   ; (rdi = 0, rsi = SRV*)
    mov rdi, rsi
    dec qword [rg_relisting]
    cmp qword [rdi + SRV.state], ST_READY
    je register
    ret

; relist: list a changed server's tools again.  (rdi = SRV*)
PRIV relist
    ENTER
    mov rbx, rdi
    cmp qword [rbx + SRV.changed], 0
    je .out
    cmp qword [rbx + SRV.state], ST_READY
    jne .out
    cmp qword [rbx + SRV.done], 0
    jne .out
    inc qword [rg_relisting]
    mov rdi, rbx
    lea rsi, [relisted]
    xor edx, edx
    call mcc_relist
.out:
    LEAVE

; start_connect: in rdi = SRV*
PRIV start_connect
    inc qword [rg_pending]
    lea rax, [relist]
    mov [rdi + SRV.onchange], rax
    mov rsi, [rg_cwd]
    mov rdx, [rg_cwd + 8]
    lea rcx, [server_done]
    xor r8d, r8d
    jmp mcc_connect

; wake: run the calls that waited for this server (or for every connection)
; in  rdi = SRV*
PRIV wake
    ENTER
    mov r12, rdi
    ; take the whole list first: a call may queue again
    mov rbx, [rg_waiters]
    mov qword [rg_waiters], 0
.next:
    test rbx, rbx
    jz .out
    mov r13, [rbx + CALL.next]
    cmp qword [rbx + CALL.done], 0
    jne .step
    cmp qword [rbx + CALL.srv], 0
    je .all
    cmp [rbx + CALL.srv], r12
    jne .again
    mov rdi, rbx
    call send_call
    jmp .step
.all:
    cmp qword [rg_pending], 0
    jne .again
    mov rdi, rbx
    call run_local
    jmp .step
.again:
    mov rax, [rg_waiters]
    mov [rbx + CALL.next], rax
    mov [rg_waiters], rbx
.step:
    mov rbx, r13
    jmp .next
.out:
    LEAVE

; ---- the tool set ----

; list: the declared tools of this module.  in rdi = ARENA*    out rax = array node
PRIV ts_list
    ENTER
    mov r12, rdi
    call json_new_arr
    mov r13, rax
    cmp qword [rg_search], 0
    je .entries
    mov rdi, r12
    lea rsi, [j_search]
    mov edx, j_search_len
    call json_parse
    test rax, rax
    js .entries
    mov rdi, r13
    mov rsi, rax
    call json_push
.entries:
    xor ebx, ebx
.next:
    cmp rbx, [rg_entries + BUF.len]
    jae .done
    mov rax, [rg_entries + BUF.ptr]
    mov r14, [rax + rbx]
    add rbx, 8
    cmp qword [r14 + ENT.active], 0
    je .next
    mov rdi, r12
    mov rsi, [r14 + ENT.def]
    call json_clone
    mov rdi, r13
    mov rsi, rax
    call json_push
    jmp .next
.done:
    mov rax, r13
    LEAVE

; start: run a call.  in rdi = TOOLCALL*    out rax = handle
PRIV ts_start
    ENTER 16
    mov rbx, rdi
    mov rdi, [rbx + TOOLCALL.arena]
    mov esi, CALL_size
    call arena_zalloc
    mov r12, rax
    mov [r12 + CALL.tc], rbx
    mov rdi, [rbx + TOOLCALL.name]
    mov rsi, [rbx + TOOLCALL.name + 8]
    call find_entry
    mov [r12 + CALL.ent], rax
    test rax, rax
    jz .local
    cmp qword [rax + ENT.kind], K_SERVER
    jne .local
    mov r13, [rax + ENT.srv]
    mov [r12 + CALL.srv], r13
    cmp qword [r13 + SRV.state], ST_READY
    je .send
    ; a dropped server is reconnected by the next call
    mov rax, [rg_waiters]
    mov [r12 + CALL.next], rax
    mov [rg_waiters], r12
    cmp qword [r13 + SRV.state], ST_BUSY
    je .handle
    mov rdi, r13
    call start_connect
    jmp .handle
.send:
    lea rdi, [later_send]
    mov rsi, r12
    call loop_defer
    jmp .handle
.local:
    cmp qword [rg_pending], 0
    je .now
    mov rax, [rg_waiters]
    mov [r12 + CALL.next], rax
    mov [rg_waiters], r12
    jmp .handle
.now:
    lea rdi, [run_local]
    mov rsi, r12
    call loop_defer
.handle:
    mov rax, r12
    LEAVE

PRIV later_send                 ; (rdi = CALL*)
    cmp qword [rdi + CALL.done], 0
    je send_call
    ret

; finish_call: hand the result to the agent, once.  in rdi = CALL*, rsi = result, edx =
; 1 for an error
PRIV finish_call
    ENTER
    mov rbx, rdi
    cmp qword [rbx + CALL.done], 0
    jne .out
    mov qword [rbx + CALL.done], 1
    mov r12, [rbx + CALL.tc]
    mov rdi, [r12 + TOOLCALL.ctx]
    call [r12 + TOOLCALL.done]
.out:
    LEAVE

; fail_call: an error result with the message as its text.  in rdi = CALL*, rsi, rdx
PRIV fail_call
    ENTER
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    mov rax, [rbx + CALL.tc]
    mov r14, [rax + TOOLCALL.arena]
    mov rdi, r14
    call mcr_text_block
    mov r12, rax
    mov rdi, r14
    call json_new_arr
    mov r13, rax
    mov rdi, rax
    mov rsi, r12
    call json_push
    mov rdi, r14
    call json_new_obj
    mov r12, rax
    mov rdi, r14
    JSETN rdi, r12, "content", r13
    mov rdi, r14
    call json_new_obj
    mov rdi, r14
    JSETN rdi, r12, "details", rax
    mov rdi, rbx
    mov rsi, r12
    mov edx, 1
    call finish_call
    LEAVE

; ts_cancel: in rdi = CALL*
PRIV ts_cancel
    ENTER 16
    mov rbx, rdi
    cmp qword [rbx + CALL.done], 0
    jne .out
    mov rdi, [rbx + CALL.req]
    test rdi, rdi
    jz .parts
    mov qword [rbx + CALL.req], 0
    call mcc_cancel             ; its callback ends the call
    jmp .out
.parts:
    mov r12, [rbx + CALL.parts]
.part:
    test r12, r12
    jz .say
    mov rdi, [r12 + PART.req]
    test rdi, rdi
    jz .pn
    mov qword [r12 + PART.req], 0
    mov r13, [r12 + PART.call]
    mov qword [r12 + PART.call], 0  ; its callback has nothing left to do
    call mcc_cancel
.pn:
    mov r12, [r12 + PART.next]
    jmp .part
.say:
    mov rdi, rbx
    LSTR rsi, rdx, "MCP request aborted"
    call fail_call
.out:
    LEAVE

; ---- server tool calls ----

; send_call: tools/call on the call's server.  in rdi = CALL*
PRIV send_call
    ENTER 32
    mov rbx, rdi
    mov r12, [rbx + CALL.srv]
    mov r13, [rbx + CALL.tc]
    mov r14, [r13 + TOOLCALL.arena]
    ; resource calls wait for their server the same way
    mov rax, [rbx + CALL.ent]
    cmp qword [rax + ENT.kind], K_SERVER
    jne .resource
    cmp qword [r12 + SRV.state], ST_READY
    jne .gone
    mov rdi, r14
    call json_new_obj
    mov r15, rax
    mov rax, [rbx + CALL.ent]
    mov rdi, r14
    mov r8, [rax + ENT.original]
    mov r9, [rax + ENT.original + 8]
    mov rsi, r15
    LSTR rdx, rcx, "name"
    call json_set_str
    mov rdi, r14
    mov rsi, [r13 + TOOLCALL.args]
    call json_clone
    mov rdi, r14
    JSETN rdi, r15, "arguments", rax
    mov rdi, r12
    LSTR rsi, rdx, "tools/call"
    mov rcx, r15
    lea r8, [called]
    mov r9, rbx
    call mcc_request
    mov [rbx + CALL.req], rax
    lea rcx, [progress]
    mov [rax + REQ.progress], rcx
    jmp .out
.gone:
    mov rdi, r12
    call mcc_err_text
    mov rsi, rax
    mov rdi, rbx
    call fail_call
    jmp .out
.resource:
    mov rdi, rbx
    call run_local
.out:
    LEAVE

; details_of: {server, tool}.  in rdi = CALL*    out rax = node in the call's arena
PRIV details_of
    ENTER
    mov rbx, rdi
    mov rax, [rbx + CALL.tc]
    mov r14, [rax + TOOLCALL.arena]
    mov rdi, r14
    call json_new_obj
    mov r12, rax
    mov r13, [rbx + CALL.srv]
    mov rdi, r14
    JSETS rdi, r12, "server", [r13 + SRV.name], [r13 + SRV.name + 8]
    mov r13, [rbx + CALL.ent]
    mov rdi, r14
    JSETS rdi, r12, "tool", [r13 + ENT.original], [r13 + ENT.original + 8]
    mov rax, r12
    LEAVE

; progress: (rdi = CALL*, rsi = params)  a partial result
PRIV progress
    ENTER 32
    mov rbx, rdi
    mov r12, rsi
    mov r13, [rbx + CALL.tc]
    cmp qword [r13 + TOOLCALL.update], 0
    je .out
    mov r14, [r13 + TOOLCALL.arena]
    JSTR r12, "message"
    test rax, rax
    jnz .said
    mov qword [rg_text + BUF.len], 0
    lea rdi, [rg_text]
    LSTR rsi, rdx, "Progress "
    call buf_append
    JGET r12, "progress"
    mov rsi, rax
    lea rdi, [rg_text]
    call json_write
    JGET r12, "total"
    test rax, rax
    jz .built
    mov r15, rax
    lea rdi, [rg_text]
    mov sil, '/'
    call buf_byte
    lea rdi, [rg_text]
    mov rsi, r15
    call json_write
.built:
    mov rax, [rg_text + BUF.ptr]
    mov rdx, [rg_text + BUF.len]
.said:
    mov rsi, rax
    mov rdi, r14
    call mcr_text_block
    mov r12, rax
    mov rdi, r14
    call json_new_arr
    mov r15, rax
    mov rdi, rax
    mov rsi, r12
    call json_push
    mov rdi, r14
    call json_new_obj
    mov r12, rax
    mov rdi, r14
    JSETN rdi, r12, "content", r15
    mov rdi, rbx
    call details_of
    mov rdi, r14
    JSETN rdi, r12, "details", rax
    mov rdi, [r13 + TOOLCALL.ctx]
    mov rsi, r12
    call [r13 + TOOLCALL.update]
.out:
    LEAVE

; called: the answer of tools/call.  (rdi = CALL*, rsi = result, rdx, rcx = error)
PRIV called
    ENTER 48
    mov rbx, rdi
    mov qword [rbx + CALL.req], 0
    mov r12, [rbx + CALL.srv]
    test rsi, rsi
    jnz .result
    mov rsi, rdx
    mov rdx, rcx
    call fail_call
    jmp .after
.result:
    mov r13, rsi
    mov rax, [rbx + CALL.tc]
    mov r14, [rax + TOOLCALL.arena]
    mov rdi, r14
    mov rsi, r13
    call json_clone
    mov r13, rax
    mov rdi, r12
    call has_caps_resources
    mov r8, rax
    mov rdi, r14
    lea rsi, [r12 + SRV.name]
    mov rax, [rbx + CALL.ent]
    lea rdx, [rax + ENT.original]
    mov rcx, r13
    call mcr_convert
    mov rsi, rax
    mov rdi, rbx
    call finish_call
.after:
    mov rdi, r12
    call relist
    LEAVE

PRIV has_caps_resources         ; rdi = SRV*    out rax = 0/1
    ENTER
    JGET [rdi + SRV.caps], "resources"
    test rax, rax
    setnz al
    movzx eax, al
    LEAVE

; ---- tool_search and the resource tools ----

; run_local: (rdi = CALL*) tool_search or a resource tool; connections have settled
PRIV run_local
    ENTER
    mov rbx, rdi
    cmp qword [rbx + CALL.done], 0
    jne .out
    mov rax, [rbx + CALL.ent]
    test rax, rax
    jz .search
    mov rdi, rbx
    call resource_call
    LEAVE
.search:
    mov rax, [rbx + CALL.tc]
    STREQ [rax + TOOLCALL.name], [rax + TOOLCALL.name + 8], "tool_search"
    jz .unknown
    mov rdi, rbx
    call search_call
    LEAVE
.unknown:
    mov rdi, rbx
    LSTR rsi, rdx, "Unknown MCP tool"
    call fail_call
.out:
    LEAVE

; ---- BM25 ----

; terms: split a text into search words: camel case apart, lower case, no stop words,
; plural endings cut.  in rdi = ARENA*, rsi = BUF* of STR, rdx, rcx = text
PRIV terms
    ENTER BUF_size + 24
    mov [L(BUF_size)], rdi
    mov [L(BUF_size + 8)], rsi
    mov r12, rdx
    mov r13, rcx
    lea rdi, [L(0)]
    mov esi, BUF_size
    call mem_zero
    xor r14d, r14d              ; index
.next:
    cmp r14, r13
    jae .end
    movzx r15d, byte [r12 + r14]
    mov eax, r15d
    or eax, 32
    sub eax, 'a'
    cmp eax, 25
    jbe .letter
    mov eax, r15d
    sub eax, '0'
    cmp eax, 9
    jbe .put
    call .word
    inc r14
    jmp .next
.letter:
    mov eax, r15d
    sub eax, 'A'
    cmp eax, 25
    ja .put
    ; an upper case letter may start a word
    test r14, r14
    jz .put
    movzx eax, byte [r12 + r14 - 1]
    mov ecx, eax
    sub ecx, 'a'
    cmp ecx, 25
    jbe .boundary
    mov ecx, eax
    sub ecx, '0'
    cmp ecx, 9
    jbe .boundary
    sub eax, 'A'
    cmp eax, 25
    ja .put
    lea rax, [r14 + 1]
    cmp rax, r13
    jae .put
    movzx eax, byte [r12 + r14 + 1]
    sub eax, 'a'
    cmp eax, 25
    ja .put
.boundary:
    call .word
.put:
    mov eax, r15d
    cmp eax, 'A'
    jb .add
    cmp eax, 'Z'
    ja .add
    or eax, 32
.add:
    lea rdi, [L(0)]
    mov esi, eax
    call buf_byte
    inc r14
    jmp .next
.end:
    call .word
    lea rdi, [L(0)]
    call buf_free
    LEAVE
.word:                          ; keep what was collected
    sub rsp, 8
    mov rdi, [L(0) + BUF.ptr]
    mov rsi, [L(0) + BUF.len]
    test rsi, rsi
    jz .skip
    lea rdx, [stopwords]
.stop:
    cmp qword [rdx], 0
    je .stem
    push rdx
    push rdx
    mov rcx, [rdx + 8]
    mov rdx, [rdx]
    mov rdi, [L(0) + BUF.ptr]
    mov rsi, [L(0) + BUF.len]
    call str_eq
    pop rdx
    pop rdx
    test eax, eax
    jnz .skip
    add rdx, 16
    jmp .stop
.stem:
    mov rdi, [L(0) + BUF.ptr]
    mov rsi, [L(0) + BUF.len]
    cmp rsi, 4
    jbe .short
    cmp word [rdi + rsi - 3], "ie"
    jne .es
    cmp byte [rdi + rsi - 1], 's'
    jne .es
    mov byte [rdi + rsi - 3], 'y'
    sub rsi, 2
    jmp .keep
.es:
    cmp word [rdi + rsi - 2], "es"
    jne .short
    mov eax, [rdi + rsi - 4]
    shr eax, 0
    cmp word [rdi + rsi - 4], "ch"
    je .cut2
    cmp word [rdi + rsi - 4], "sh"
    je .cut2
    cmp word [rdi + rsi - 4], "ss"
    je .cut2
    cmp byte [rdi + rsi - 3], 'x'
    je .cut2
    cmp byte [rdi + rsi - 3], 'z'
    je .cut2
.short:
    cmp rsi, 3
    jbe .keep
    cmp byte [rdi + rsi - 1], 's'
    jne .keep
    cmp byte [rdi + rsi - 2], 's'
    je .keep
    dec rsi
    jmp .keep
.cut2:
    sub rsi, 2
.keep:
    mov rdx, rsi
    mov rsi, rdi
    mov rdi, [L(BUF_size)]
    call arena_dup
    mov rdi, [L(BUF_size + 8)]
    mov rsi, rax
    call buf_str
.skip:
    mov qword [L(0) + BUF.len], 0
    add rsp, 8
    ret

section .rodata
%macro WORD_ 1
    [section .rodata.own]
%%s: db %1
%%e:
    __SECT__
    dq %%s, %%e - %%s
%endmacro
align 8
stopwords:
    WORD_ "a"
    WORD_ "an"
    WORD_ "and"
    WORD_ "are"
    WORD_ "as"
    WORD_ "at"
    WORD_ "be"
    WORD_ "by"
    WORD_ "for"
    WORD_ "from"
    WORD_ "in"
    WORD_ "is"
    WORD_ "it"
    WORD_ "of"
    WORD_ "on"
    WORD_ "or"
    WORD_ "that"
    WORD_ "the"
    WORD_ "this"
    WORD_ "to"
    WORD_ "with"
    dq 0
bm_k1: dq 1.2
k_b: dq 0.75
k_rest: dq 0.25
k_top: dq 2.2
half: dq 0.5
one: dq 1.0
section .text

; append a part and a space.  in rdi = BUF*, rsi, rdx
PRIV part
    push rbx
    mov rbx, rdi
    call buf_append
    mov rdi, rbx
    mov sil, ' '
    call buf_byte
    pop rbx
    ret

; schema_text: descriptions and property names, recursively.  in rdi = BUF*, rsi = node
PRIV schema_text
    ENTER
    mov rbx, rdi
    mov r12, rsi
    mov rdi, rsi
    call json_type
    cmp eax, JT_OBJ
    jne .out
    JSTR r12, "description"
    test rax, rax
    jz .props
    mov rsi, rax
    mov rdi, rbx
    call part
.props:
    JGET r12, "properties"
    mov rdi, rax
    call json_type
    cmp eax, JT_OBJ
    jne .items
    JGET r12, "properties"
    mov r13, [rax + JN.ptr]
.prop:
    test r13, r13
    jz .items
    mov rdi, rbx
    mov rsi, [r13 + JN.key]
    mov rdx, [r13 + JN.klen]
    call part
    mov rdi, rbx
    mov rsi, r13
    call schema_text
    mov r13, [r13 + JN.next]
    jmp .prop
.items:
    JGET r12, "items"
    test rax, rax
    jz .variants
    mov rsi, rax
    mov rdi, rbx
    call schema_text
.variants:
    lea r14, [variants]
.variant:
    cmp qword [r14], 0
    je .out
    mov rdi, r12
    mov rsi, [r14]
    mov rdx, [r14 + 8]
    call json_get
    mov rdi, rax
    call json_first
    mov r13, rax
.each:
    test r13, r13
    jz .next
    mov rdi, rbx
    mov rsi, r13
    call schema_text
    mov r13, [r13 + JN.next]
    jmp .each
.next:
    add r14, 16
    jmp .variant
.out:
    LEAVE
section .rodata
align 8
variants:
    WORD_ "anyOf"
    WORD_ "oneOf"
    WORD_ "allOf"
    dq 0
section .text

; document: the search words of an entry.  in rdi = ARENA*, rsi = ENT*, rdx = BUF* of STR
PRIV document
    ENTER BUF_size + 56
    mov rbx, rsi
    mov [L(BUF_size)], rdi
    mov [L(BUF_size + 8)], rdx
    lea rdi, [L(0)]
    mov esi, BUF_size
    call mem_zero
    ; name twice, description
    mov r12d, 2
.name:
    lea rdi, [L(0)]
    mov rsi, [rbx + ENT.name]
    mov rdx, [rbx + ENT.name + 8]
    call part
    dec r12d
    jnz .name
    JSTR [rbx + ENT.def], "description"
    mov rsi, rax
    lea rdi, [L(0)]
    call part
    mov r12, [rbx + ENT.srv]
    test r12, r12
    jz .schema
    ; namespace, server description, instructions
    lea rdi, [L(0)]
    LSTR rsi, rdx, "mcp__"
    call buf_append
    mov r13, [r12 + SRV.name]
    mov r14, [r12 + SRV.name + 8]
.char:
    test r14, r14
    jz .named
    movzx esi, byte [r13]
    cmp esi, '-'
    jne .put
    mov esi, '_'
.put:
    lea rdi, [L(0)]
    call buf_byte
    inc r13
    dec r14
    jmp .char
.named:
    lea rdi, [L(0)]
    mov sil, ' '
    call buf_byte
    JSTR [r12 + SRV.cfg], "description"
    test rax, rax
    jz .instr
    lea rdi, [L(0)]
    mov rsi, rax
    call part
.instr:
    lea rdi, [L(0)]
    mov rsi, [r12 + SRV.instr]
    mov rdx, [r12 + SRV.instr + 8]
    call part
.schema:
    JGET [rbx + ENT.def], "parameters"
    mov rsi, rax
    lea rdi, [L(0)]
    call schema_text
    mov rdi, [L(BUF_size)]
    mov rsi, [L(BUF_size + 8)]
    mov rdx, [L(0) + BUF.ptr]
    mov rcx, [L(0) + BUF.len]
    call terms
    lea rdi, [L(0)]
    call buf_free
    LEAVE

; occurrences: how often a word is in a BUF of STR.  in rdi = BUF*, rsi, rdx = word
PRIV occurrences
    ENTER
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    xor r14d, r14d
    xor r15d, r15d
.next:
    cmp r14, [rbx + BUF.len]
    jae .done
    mov rax, [rbx + BUF.ptr]
    mov rdi, [rax + r14]
    mov rsi, [rax + r14 + 8]
    mov rdx, r12
    mov rcx, r13
    call str_eq
    add r15, rax
    add r14, STR_size
    jmp .next
.done:
    mov rax, r15
    LEAVE

; a candidate of one search
struc CAND
    .ent    resq 1
    .score  resq 1              ; double
    .words  resb BUF_size
endstruc

; natural logarithm of xmm0
PRIV ln
    sub rsp, 8
    movsd [rsp], xmm0
    fldln2
    fld qword [rsp]
    fyl2x
    fstp qword [rsp]
    movsd xmm0, [rsp]
    add rsp, 8
    ret

; search_call: tool_search.  in rdi = CALL*
PRIV search_call
    ENTER BUF_size + BUF_size + 128
    mov rbx, rdi
    mov rax, [rbx + CALL.tc]
    mov r12, [rax + TOOLCALL.arena]
    JSTR [rax + TOOLCALL.args], "query"
    test rax, rax
    jz .empty_query
    mov r13, rax
    mov r14, rdx
    mov rdi, rax
    mov rsi, rdx
    call str_trim
    test rdx, rdx
    jz .empty_query
    mov qword [L(64)], 8        ; limit
    mov rax, [rbx + CALL.tc]
    JGET [rax + TOOLCALL.args], "limit"
    test rax, rax
    jz .terms
    mov rdi, rax
    call json_f64
    test eax, eax
    jz .bad_limit
    cvttsd2si rax, xmm0
    cvtsi2sd xmm1, rax
    ucomisd xmm0, xmm1
    jne .bad_limit
    test rax, rax
    jle .bad_limit
    mov [L(64)], rax
.terms:
    ; the words of the query, each once
    lea rdi, [L(0)]
    mov esi, BUF_size * 2
    call mem_zero
    mov rdi, r12
    lea rsi, [L(0)]
    mov rdx, r13
    mov rcx, r14
    call terms
    ; the candidates: tools not loaded yet
    xor r13d, r13d
.cand:
    cmp r13, [rg_entries + BUF.len]
    jae .score
    mov rax, [rg_entries + BUF.ptr]
    mov r14, [rax + r13]
    add r13, 8
    cmp qword [r14 + ENT.active], 0
    jne .cand
    mov rdi, r12
    mov esi, CAND_size
    call arena_zalloc
    mov r15, rax
    mov [r15 + CAND.ent], r14
    mov rdi, r12
    mov rsi, r14
    lea rdx, [r15 + CAND.words]
    call document
    mov [L(56)], r15
    lea rdi, [L(BUF_size)]
    lea rsi, [L(56)]
    mov edx, 8
    call buf_append
    jmp .cand
.score:
    mov r15, [L(BUF_size) + BUF.len]
    shr r15, 3                  ; n
    test r15, r15
    jz .answer
    ; average length
    xor ecx, ecx
    xor edx, edx
.sum:
    cmp rcx, r15
    jae .avg
    mov rax, [L(BUF_size) + BUF.ptr]
    mov rax, [rax + rcx * 8]
    mov rax, [rax + CAND.words + BUF.len]
    shr rax, 4
    add rdx, rax
    inc rcx
    jmp .sum
.avg:
    cvtsi2sd xmm0, rdx
    cvtsi2sd xmm1, r15
    divsd xmm0, xmm1
    movsd [L(72)], xmm0
    xor r13d, r13d              ; query word
.word:
    cmp r13, [L(0) + BUF.len]
    jae .rank
    mov rax, [L(0) + BUF.ptr]
    mov rcx, [rax + r13]
    mov [L(80)], rcx
    mov rcx, [rax + r13 + 8]
    mov [L(88)], rcx
    ; seen earlier?
    xor r14d, r14d
.dup:
    cmp r14, r13
    jae .fresh
    mov rax, [L(0) + BUF.ptr]
    mov rdi, [rax + r14]
    mov rsi, [rax + r14 + 8]
    mov rdx, [L(80)]
    mov rcx, [L(88)]
    call str_eq
    test eax, eax
    jnz .next_word
    add r14, STR_size
    jmp .dup
.fresh:
    ; df
    xor r14d, r14d
    mov qword [L(96)], 0
.df:
    cmp r14, r15
    jae .idf
    mov rax, [L(BUF_size) + BUF.ptr]
    mov rdi, [rax + r14 * 8]
    add rdi, CAND.words
    mov rsi, [L(80)]
    mov rdx, [L(88)]
    call occurrences
    inc r14
    test rax, rax
    jz .df
    inc qword [L(96)]
    jmp .df
.idf:
    ; ln(1 + (n - df + 0.5) / (df + 0.5))
    cvtsi2sd xmm0, r15
    cvtsi2sd xmm1, qword [L(96)]
    subsd xmm0, xmm1
    addsd xmm0, [half]
    addsd xmm1, [half]
    divsd xmm0, xmm1
    addsd xmm0, [one]
    call ln
    movsd [L(104)], xmm0
    xor r14d, r14d
.add:
    cmp r14, r15
    jae .next_word
    mov rax, [L(BUF_size) + BUF.ptr]
    mov rdi, [rax + r14 * 8]
    add rdi, CAND.words
    mov rsi, [L(80)]
    mov rdx, [L(88)]
    call occurrences
    test rax, rax
    jz .an
    mov rcx, [L(BUF_size) + BUF.ptr]
    mov rcx, [rcx + r14 * 8]
    mov rdx, [rcx + CAND.words + BUF.len]
    shr rdx, 4
    cvtsi2sd xmm1, rdx          ; length
    divsd xmm1, [L(72)]
    mulsd xmm1, [k_b]
    addsd xmm1, [k_rest]
    mulsd xmm1, [bm_k1]            ; norm
    cvtsi2sd xmm2, rax          ; count
    addsd xmm1, xmm2
    mulsd xmm2, [k_top]
    mulsd xmm2, [L(104)]
    divsd xmm2, xmm1
    addsd xmm2, [rcx + CAND.score]
    movsd [rcx + CAND.score], xmm2
.an:
    inc r14
    jmp .add
.next_word:
    add r13, STR_size
    jmp .word
.rank:
.answer:
    ; take the best, the earliest of equals, until the limit or nothing scores
    mov qword [L(112)], 0       ; loaded
    mov rdi, r12
    call json_new_arr
    mov [L(120)], rax           ; names
    mov qword [rg_text + BUF.len], 0
.best:
    mov rax, [L(112)]
    cmp rax, [L(64)]
    jae .told
    xor r13d, r13d              ; best candidate
    xorpd xmm1, xmm1
    xor ecx, ecx
    mov r8, [L(BUF_size) + BUF.len]
    shr r8, 3
.scan:
    cmp rcx, r8
    jae .picked
    mov rax, [L(BUF_size) + BUF.ptr]
    mov rax, [rax + rcx * 8]
    inc rcx
    movsd xmm0, [rax + CAND.score]
    ucomisd xmm0, xmm1
    jbe .scan
    movsd xmm1, xmm0
    mov r13, rax
    jmp .scan
.picked:
    test r13, r13
    jz .told
    mov qword [r13 + CAND.score], 0
    inc qword [L(112)]
    mov r14, [r13 + CAND.ent]
    mov qword [r14 + ENT.active], 1
    mov rdi, [r14 + ENT.def]
    call agent_declare
    mov rdi, r12
    mov rsi, [r14 + ENT.name]
    mov rdx, [r14 + ENT.name + 8]
    call json_new_str
    mov rdi, [L(120)]
    mov rsi, rax
    call json_push
    ; "- name: first line of the description"
    JSTR [r14 + ENT.def], "description"
    mov rdi, rax
    mov rsi, rdx
    call str_trim_js
    mov r15, rax
    mov r13, rdx
    mov rdi, rax
    mov rsi, rdx
    mov dl, 10
    call str_find_byte
    test rax, rax
    js .line
    mov r13, rax
    test r13, r13
    jz .line
    cmp byte [r15 + r13 - 1], 13
    jne .line
    dec r13
.line:
    lea rdi, [rg_text]
    BFMT rdi, `\n- %s: %s`, qword [r14 + ENT.name], qword [r14 + ENT.name + 8], r15, r13
    jmp .best
.told:
    lea rdi, [L(0)]
    mov esi, 0
    call .free_words
    mov qword [L(56)], 0
    cmp qword [L(112)], 0
    je .none
    ; the sentence goes in front of the lines
    mov rdi, r12
    lea rsi, [rg_text]
    call buf_dup
    mov r13, rax
    mov r14, rdx
    mov qword [rg_text + BUF.len], 0
    mov r15, [L(112)]
    LSTR rsi, rdx, "s"
    cmp r15, 1
    jne .plural
    xor edx, edx
.plural:
    lea rdi, [rg_text]
    BFMT rdi, "Loaded %u tool%s. They are available from your next call:%s", r15, rsi, rdx, r13, r14
    mov rsi, [rg_text + BUF.ptr]
    mov rdx, [rg_text + BUF.len]
    jmp .result
.none:
    LSTR rsi, rdx, "No matching tools found."
.result:
    mov rdi, r12
    call mcr_text_block
    mov r13, rax
    mov rdi, r12
    call json_new_arr
    mov r14, rax
    mov rdi, rax
    mov rsi, r13
    call json_push
    mov rdi, r12
    call json_new_obj
    mov r13, rax
    mov rdi, r12
    JSETN rdi, r13, "content", r14
    mov rdi, r12
    call json_new_obj
    mov r14, rax
    mov rdi, r12
    JSETN rdi, r14, "loaded", [L(120)]
    mov rdi, r12
    JSETN rdi, r13, "details", r14
    mov rdi, rbx
    mov rsi, r13
    xor edx, edx
    call finish_call
    LEAVE
.free_words:
    sub rsp, 8
    xor r13d, r13d
.fw:
    cmp r13, [L(BUF_size) + BUF.len]
    jae .fwd
    mov rax, [L(BUF_size) + BUF.ptr]
    mov rdi, [rax + r13]
    add rdi, CAND.words
    call buf_free
    add r13, 8
    jmp .fw
.fwd:
    lea rdi, [L(BUF_size)]
    call buf_free
    lea rdi, [L(0)]
    call buf_free
    add rsp, 8
    ret
.empty_query:
    mov rdi, rbx
    LSTR rsi, rdx, "query must not be empty"
    call fail_call
    LEAVE
.bad_limit:
    mov rdi, rbx
    LSTR rsi, rdx, "limit must be a positive integer"
    call fail_call
    LEAVE

; ---- resource calls ----

; argument: a trimmed, non-empty string argument.  in rdi = args, rsi, rdx = key
; out rax, rdx or 0, 0
PRIV argument
    ENTER
    call json_get_str
    test rax, rax
    jz .none
    mov rdi, rax
    mov rsi, rdx
    call str_trim
    test rdx, rdx
    jz .none
    LEAVE
.none:
    xor eax, eax
    xor edx, edx
    LEAVE

; listed: add the visible items of a server to an array, "server" first, without _meta
; and icons.  in rdi = ARENA*, rsi = array, rdx = SRV*, rcx = items array or 0
PRIV listed
    ENTER 32
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    mov rdi, rcx
    call json_first
    mov r14, rax
.next:
    test r14, r14
    jz .out
    mov r15, [r14 + JN.next]
    mov rdi, r14
    call mcr_visible
    test eax, eax
    jz .step
    mov rdi, rbx
    call json_new_obj
    mov [L(0)], rax
    mov rdi, rbx
    JSETS rdi, [L(0)], "server", [r13 + SRV.name], [r13 + SRV.name + 8]
    mov rdi, r14
    call json_first
    mov [L(8)], rax
.member:
    mov rax, [L(8)]
    test rax, rax
    jz .push
    mov rcx, [rax + JN.next]
    mov [L(8)], rcx
    mov [L(16)], rax
    STREQ [rax + JN.key], [rax + JN.klen], "_meta"
    jnz .member
    mov rax, [L(16)]
    STREQ [rax + JN.key], [rax + JN.klen], "icons"
    jnz .member
    mov rdi, rbx
    mov rsi, [L(16)]
    call json_clone
    mov r8, rax
    mov rax, [L(16)]
    mov rdi, rbx
    mov rsi, [L(0)]
    mov rdx, [rax + JN.key]
    mov rcx, [rax + JN.klen]
    call json_set
    jmp .member
.push:
    mov rdi, r12
    mov rsi, [L(0)]
    call json_push
.step:
    mov r14, r15
    jmp .next
.out:
    LEAVE

; output: the result of a resource tool: converted blocks, the payload as structured
; content.  in rdi = CALL*, rsi = server STR* (empty for all), rdx = blocks array, rcx =
; payload
PRIV output
    ENTER 48
    mov rbx, rdi
    mov [L(0)], rsi
    mov r13, rdx
    mov r14, rcx
    mov rax, [rbx + CALL.tc]
    mov r12, [rax + TOOLCALL.arena]
    mov rdi, r12
    call json_new_obj
    mov r15, rax
    mov rdi, r12
    JSETN rdi, r15, "content", r13
    mov rax, [rbx + CALL.ent]
    mov rdi, r12
    mov rsi, [L(0)]
    lea rdx, [rax + ENT.name]
    mov rcx, r15
    xor r8d, r8d
    call mcr_convert
    mov r15, rax
    mov rdi, r12
    JSETN rdi, r15, "structuredContent", r14
    mov rdi, rbx
    mov rsi, r15
    xor edx, edx
    call finish_call
    LEAVE

; listing: the payload as text.  in rdi = CALL*, rsi = server STR*, rdx = payload
PRIV listing
    ENTER 32
    mov rbx, rdi
    mov [L(0)], rsi
    mov r13, rdx
    mov rax, [rbx + CALL.tc]
    mov r12, [rax + TOOLCALL.arena]
    mov qword [rg_text + BUF.len], 0
    lea rdi, [rg_text]
    mov rsi, r13
    call json_write
    mov rdi, r12
    mov rsi, [rg_text + BUF.ptr]
    mov rdx, [rg_text + BUF.len]
    call mcr_text_block
    mov r14, rax
    mov rdi, r12
    call json_new_arr
    mov r15, rax
    mov rdi, rax
    mov rsi, r14
    call json_push
    mov rdi, rbx
    mov rsi, [L(0)]
    mov rdx, r15
    mov rcx, r13
    call output
    LEAVE

section .rodata
align 8
empty_str: dq 0, 0
section .text

; kind_of: method and payload key of a listing.  in rdi = K_*   out rax, rdx = method,
; rcx, r8 = key
PRIV kind_of
    cmp rdi, K_TEMPLATES
    je .templates
    LSTR rax, rdx, "resources/list"
    LSTR rcx, r8, "resources"
    ret
.templates:
    LSTR rax, rdx, "resources/templates/list"
    LSTR rcx, r8, "resourceTemplates"
    ret

; resource_call: check the arguments and ask the servers.  in rdi = CALL*
PRIV resource_call
    ENTER 128
    mov rbx, rdi
    mov rax, [rbx + CALL.tc]
    mov r12, [rax + TOOLCALL.arena]
    mov r13, [rax + TOOLCALL.args]
    mov rdi, r13
    LSTR rsi, rdx, "server"
    call argument
    mov [L(0)], rax             ; server
    mov [L(8)], rdx
    mov rdi, r13
    LSTR rsi, rdx, "cursor"
    call argument
    mov [L(16)], rax
    mov [L(24)], rdx
    mov rdi, r13
    LSTR rsi, rdx, "uri"
    call argument
    mov [L(32)], rax
    mov [L(40)], rdx
    mov rax, [rbx + CALL.ent]
    cmp qword [rax + ENT.kind], K_READ
    jne .listargs
    cmp qword [L(0)], 0
    je .need_server
    cmp qword [L(32)], 0
    je .need_uri
    jmp .find
.listargs:
    cmp qword [L(16)], 0
    je .find
    cmp qword [L(0)], 0
    je .cursor_alone
.find:
    cmp qword [L(0)], 0
    je .all
    xor r14d, r14d
.named:
    cmp r14, [rg_servers + BUF.len]
    jae .no_resources
    mov rax, [rg_servers + BUF.ptr]
    mov r15, [rax + r14]
    add r14, 8
    mov rdi, [r15 + SRV.name]
    mov rsi, [r15 + SRV.name + 8]
    mov rdx, [L(0)]
    mov rcx, [L(8)]
    call str_eq
    test eax, eax
    jz .named
    mov rdi, r15
    call has_resources
    test eax, eax
    jz .no_resources
    mov [rbx + CALL.srv], r15
    mov rdi, r12
    call json_new_obj
    mov r14, rax                ; params
    mov rax, [rbx + CALL.ent]
    cmp qword [rax + ENT.kind], K_READ
    jne .cursor
    mov rdi, r12
    JSETS rdi, r14, "uri", [L(32)], [L(40)]
    LSTR rsi, rdx, "resources/read"
    jmp .ask
.cursor:
    cmp qword [L(16)], 0
    je .method
    mov rdi, r12
    JSETS rdi, r14, "cursor", [L(16)], [L(24)]
.method:
    mov rax, [rbx + CALL.ent]
    mov rdi, [rax + ENT.kind]
    call kind_of
    mov rsi, rax
.ask:
    mov rdi, r15
    mov rcx, r14
    lea r8, [one_page]
    mov r9, rbx
    call mcc_request
    mov [rbx + CALL.req], rax
    jmp .out
.all:
    ; every server with resources, by name
    mov qword [rbx + CALL.left], 0
    xor r14d, r14d
    mov qword [L(48)], 0        ; previous name
    mov qword [L(56)], 0
.next_by_name:
    ; the smallest name after the previous one
    xor r15d, r15d
    xor r14d, r14d
.scan:
    cmp r14, [rg_servers + BUF.len]
    jae .chosen
    mov rax, [rg_servers + BUF.ptr]
    mov r13, [rax + r14]
    add r14, 8
    mov rdi, r13
    call has_resources
    test eax, eax
    jz .scan
    cmp qword [L(48)], 0
    je .after_ok
    mov rdi, [r13 + SRV.name]
    mov rsi, [r13 + SRV.name + 8]
    mov rdx, [L(48)]
    mov rcx, [L(56)]
    call str_cmp
    test eax, eax
    jle .scan
.after_ok:
    test r15, r15
    jz .take
    mov rdi, [r13 + SRV.name]
    mov rsi, [r13 + SRV.name + 8]
    mov rdx, [r15 + SRV.name]
    mov rcx, [r15 + SRV.name + 8]
    call str_cmp
    test eax, eax
    jge .scan
.take:
    mov r15, r13
    jmp .scan
.chosen:
    test r15, r15
    jz .started
    mov rax, [r15 + SRV.name]
    mov [L(48)], rax
    mov rax, [r15 + SRV.name + 8]
    mov [L(56)], rax
    mov rdi, r12
    mov esi, PART_size
    call arena_zalloc
    mov r14, rax
    mov [r14 + PART.call], rbx
    mov [r14 + PART.srv], r15
    mov rdi, r12
    call json_new_arr
    mov [r14 + PART.items], rax
    mov rdi, r12
    call json_new_obj
    mov [r14 + PART.seen], rax
    ; append, so that the parts stay in name order
    lea rax, [rbx + CALL.parts]
.tail:
    cmp qword [rax], 0
    je .link
    mov rax, [rax]
    lea rax, [rax + PART.next]
    jmp .tail
.link:
    mov [rax], r14
    inc qword [rbx + CALL.left]
    jmp .next_by_name
.started:
    cmp qword [rbx + CALL.left], 0
    je .assemble
    mov r14, [rbx + CALL.parts]
.go:
    test r14, r14
    jz .out
    mov rdi, r14
    xor esi, esi
    call part_page
    mov r14, [r14 + PART.next]
    jmp .go
.assemble:
    mov rdi, rbx
    call assemble
    jmp .out
.need_server:
    LSTR rsi, rdx, "server must be provided"
    jmp .fail
.need_uri:
    LSTR rsi, rdx, "uri must be provided"
    jmp .fail
.cursor_alone:
    LSTR rsi, rdx, "cursor can only be used when a server is specified"
    jmp .fail
.no_resources:
    mov qword [rg_text + BUF.len], 0
    lea rdi, [rg_text]
    BFMT rdi, `MCP server "%s" has no resources`, qword [L(0)], qword [L(8)]
    xor r14d, r14d
    xor r15d, r15d              ; any
.list_names:
    cmp r14, [rg_servers + BUF.len]
    jae .named_all
    mov rax, [rg_servers + BUF.ptr]
    mov r13, [rax + r14]
    add r14, 8
    mov rdi, r13
    call has_resources
    test eax, eax
    jz .list_names
    lea rdi, [rg_text]
    LSTR rsi, rdx, ", "
    test r15, r15
    jnz .sep
    LSTR rsi, rdx, ". Servers with resources: "
.sep:
    call buf_append
    lea rdi, [rg_text]
    mov rsi, [r13 + SRV.name]
    mov rdx, [r13 + SRV.name + 8]
    call buf_append
    inc r15
    jmp .list_names
.named_all:
    mov rsi, [rg_text + BUF.ptr]
    mov rdx, [rg_text + BUF.len]
.fail:
    mov rdi, rbx
    call fail_call
.out:
    LEAVE

; one_page: the answer of a single server.  (rdi = CALL*, rsi = result, rdx, rcx)
PRIV one_page
    ENTER 64
    mov rbx, rdi
    mov qword [rbx + CALL.req], 0
    test rsi, rsi
    jnz .got
    mov rsi, rdx
    mov rdx, rcx
    call fail_call
    LEAVE
.got:
    mov rax, [rbx + CALL.tc]
    mov r12, [rax + TOOLCALL.arena]
    mov rdi, r12
    call json_clone
    mov r13, rax                ; response
    mov r14, [rbx + CALL.srv]
    mov rdi, r12
    call json_new_obj
    mov r15, rax                ; payload
    mov rdi, r12
    JSETS rdi, r15, "server", [r14 + SRV.name], [r14 + SRV.name + 8]
    mov rax, [rbx + CALL.ent]
    cmp qword [rax + ENT.kind], K_READ
    je .read
    mov rdi, [rax + ENT.kind]
    call kind_of
    mov [L(0)], rcx
    mov [L(8)], r8
    mov rdi, r12
    call json_new_arr
    mov [L(16)], rax
    mov rdi, r13
    mov rsi, [L(0)]
    mov rdx, [L(8)]
    call json_get
    mov rcx, rax
    mov rdi, r12
    mov rsi, [L(16)]
    mov rdx, r14
    call listed
    mov rdi, r12
    mov rsi, r15
    mov rdx, [L(0)]
    mov rcx, [L(8)]
    mov r8, [L(16)]
    call json_set
    JSTR r13, "nextCursor"
    test rax, rax
    jz .listed
    mov rdi, r12
    mov r8, rax
    mov r9, rdx
    mov rsi, r15
    LSTR rdx, rcx, "nextCursor"
    call json_set_str
.listed:
    mov rdi, rbx
    lea rsi, [r14 + SRV.name]
    mov rdx, r15
    call listing
    LEAVE
.read:
    ; "uri:" before each of several contents, resource blocks, or a note that it is empty
    mov rax, [rbx + CALL.tc]
    JSTR [rax + TOOLCALL.args], "uri"
    mov rdi, rax
    mov rsi, rdx
    call str_trim
    mov [L(0)], rax
    mov [L(8)], rdx
    mov rdi, r12
    call json_new_arr
    mov [L(16)], rax            ; blocks
    mov rdi, r12
    call json_new_arr
    mov [L(24)], rax            ; contents
    JGET r13, "contents"
    mov [L(32)], rax
    mov rdi, rax
    call json_first
    mov r13, rax
.content:
    test r13, r13
    jz .contents_done
    mov rax, [r13 + JN.next]
    mov [L(40)], rax
    mov rdi, r13
    LSTR rsi, rdx, "_meta"
    call json_remove
    mov rax, [L(32)]
    cmp qword [rax + JN.len], 1
    jbe .block
    JSTR r13, "uri"
    mov qword [rg_text + BUF.len], 0
    lea rdi, [rg_text]
    mov rsi, rax
    BFMT rdi, "%s:", rsi, rdx
    mov rdi, r12
    mov rsi, [rg_text + BUF.ptr]
    mov rdx, [rg_text + BUF.len]
    call mcr_text_block
    mov rdi, [L(16)]
    mov rsi, rax
    call json_push
.block:
    mov rdi, r12
    call json_new_obj
    mov [L(48)], rax
    mov rdi, r12
    mov rsi, rax
    LSTR rdx, rcx, "type"
    LSTR r8, r9, "resource"
    call json_set_str
    mov rdi, r12
    mov rsi, r13
    call json_clone
    mov rdi, r12
    JSETN rdi, [L(48)], "resource", rax
    mov rdi, [L(16)]
    mov rsi, [L(48)]
    call json_push
    mov qword [r13 + JN.next], 0
    mov rdi, [L(24)]
    mov rsi, r13
    call json_push
    mov r13, [L(40)]
    jmp .content
.contents_done:
    mov rax, [L(16)]
    cmp qword [rax + JN.len], 0
    jne .payload
    mov qword [rg_text + BUF.len], 0
    lea rdi, [rg_text]
    BFMT rdi, "Resource %s is empty.", qword [L(0)], qword [L(8)]
    mov rdi, r12
    mov rsi, [rg_text + BUF.ptr]
    mov rdx, [rg_text + BUF.len]
    call mcr_text_block
    mov rdi, [L(16)]
    mov rsi, rax
    call json_push
.payload:
    mov rdi, r12
    JSETS rdi, r15, "uri", [L(0)], [L(8)]
    mov rdi, r12
    JSETN rdi, r15, "contents", [L(24)]
    mov rdi, rbx
    lea rsi, [r14 + SRV.name]
    mov rdx, [L(16)]
    mov rcx, r15
    call output
    LEAVE

; part_page: ask one server for a page of the aggregate listing.  in rdi = PART*, rsi =
; params or 0
PRIV part_page
    ENTER 16
    mov rbx, rdi
    mov r12, rsi
    mov rax, [rbx + PART.call]
    mov rax, [rax + CALL.ent]
    mov rdi, [rax + ENT.kind]
    call kind_of
    mov rsi, rax
    mov rdi, [rbx + PART.srv]
    mov rcx, r12
    lea r8, [part_done]
    mov r9, rbx
    call mcc_request
    mov [rbx + PART.req], rax
    LEAVE

PRIV part_done                  ; (rdi = PART*, rsi = result, rdx, rcx = error)
    ENTER 64
    mov rbx, rdi
    mov qword [rbx + PART.req], 0
    mov r12, [rbx + PART.call]
    test r12, r12
    jz .out                     ; cancelled
    mov rax, [r12 + CALL.tc]
    mov r13, [rax + TOOLCALL.arena]
    test rsi, rsi
    jnz .got
    mov rsi, rdx
    mov rdx, rcx
.failed:
    mov rdi, r13
    call arena_dup
    mov [rbx + PART.error], rax
    mov [rbx + PART.error + 8], rdx
    jmp .finished
.got:
    mov rdi, r13
    call json_clone
    mov r14, rax
    mov rax, [r12 + CALL.ent]
    mov rdi, [rax + ENT.kind]
    call kind_of
    mov rdi, r14
    mov rsi, rcx
    mov rdx, r8
    call json_get
    mov rdi, rax
    call json_first
    mov r15, rax
.item:
    test r15, r15
    jz .cursor
    mov rax, [r15 + JN.next]
    mov [L(0)], rax
    mov qword [r15 + JN.next], 0
    mov rdi, [rbx + PART.items]
    mov rsi, r15
    call json_push
    mov r15, [L(0)]
    jmp .item
.cursor:
    JSTR r14, "nextCursor"
    test rax, rax
    jz .finished
    mov r14, rax
    mov r15, rdx
    mov rdi, [rbx + PART.seen]
    mov rsi, rax
    call json_get
    test rax, rax
    jnz .dup
    inc qword [rbx + PART.pages]
    cmp qword [rbx + PART.pages], 1000
    jae .many
    mov rdi, r13
    call json_new_null
    mov r8, rax
    mov rdi, r13
    mov rsi, [rbx + PART.seen]
    mov rdx, r14
    mov rcx, r15
    call json_set
    mov rdi, r13
    call json_new_obj
    mov [L(0)], rax
    mov rdi, r13
    JSETS rdi, [L(0)], "cursor", r14, r15
    mov rdi, rbx
    mov rsi, [L(0)]
    call part_page
    jmp .out
.dup:
    mov rax, [r12 + CALL.ent]
    mov rdi, [rax + ENT.kind]
    call kind_of
    mov [L(8)], rax
    mov [L(16)], rdx
    mov qword [rg_text + BUF.len], 0
    lea rdi, [rg_text]
    BFMT rdi, "MCP %s returned duplicate cursor: %s", qword [L(8)], qword [L(16)], r14, r15
    mov rsi, [rg_text + BUF.ptr]
    mov rdx, [rg_text + BUF.len]
    jmp .failed
.many:
    mov rax, [r12 + CALL.ent]
    mov rdi, [rax + ENT.kind]
    call kind_of
    mov [L(8)], rax
    mov [L(16)], rdx
    mov qword [rg_text + BUF.len], 0
    lea rdi, [rg_text]
    BFMT rdi, "MCP %s exceeded 1000 pages", qword [L(8)], qword [L(16)]
    mov rsi, [rg_text + BUF.ptr]
    mov rdx, [rg_text + BUF.len]
    jmp .failed
.finished:
    dec qword [r12 + CALL.left]
    jnz .out
    mov rdi, r12
    call assemble
.out:
    LEAVE

; assemble: the items and errors of every server.  in rdi = CALL*
PRIV assemble
    ENTER 48
    mov rbx, rdi
    mov rax, [rbx + CALL.tc]
    mov r12, [rax + TOOLCALL.arena]
    mov rdi, r12
    call json_new_arr
    mov r13, rax                ; items
    mov rdi, r12
    call json_new_arr
    mov r14, rax                ; errors
    mov r15, [rbx + CALL.parts]
.part:
    test r15, r15
    jz .payload
    cmp qword [r15 + PART.error], 0
    jne .error
    mov rdi, r12
    mov rsi, r13
    mov rdx, [r15 + PART.srv]
    mov rcx, [r15 + PART.items]
    call listed
    jmp .next
.error:
    mov rdi, r12
    call json_new_obj
    mov [L(0)], rax
    mov rax, [r15 + PART.srv]
    mov rdi, r12
    JSETS rdi, [L(0)], "server", [rax + SRV.name], [rax + SRV.name + 8]
    mov rdi, r12
    JSETS rdi, [L(0)], "error", [r15 + PART.error], [r15 + PART.error + 8]
    mov rdi, r14
    mov rsi, [L(0)]
    call json_push
.next:
    mov r15, [r15 + PART.next]
    jmp .part
.payload:
    mov rax, [rbx + CALL.ent]
    mov rdi, [rax + ENT.kind]
    call kind_of
    mov [L(8)], rcx
    mov [L(16)], r8
    mov rdi, r12
    call json_new_obj
    mov r15, rax
    mov rdi, r12
    mov rsi, r15
    mov rdx, [L(8)]
    mov rcx, [L(16)]
    mov r8, r13
    call json_set
    cmp qword [r14 + JN.len], 0
    je .say
    mov rdi, r12
    JSETN rdi, r15, "errors", r14
.say:
    mov rdi, rbx
    lea rsi, [empty_str]
    mov rdx, r15
    call listing
    LEAVE

; ---- the prompt section ----

; shown: the route a server is listed with, or 0.  in rdi = SRV*    out rax, rdx
PRIV route
    ENTER
    mov rbx, rdi
    call enabled
    test eax, eax
    jz .no
    mov rdi, [rbx + SRV.cfg]
    mov esi, EX_DEFERRED
    call mcf_uses
    test eax, eax
    jnz .yes
    cmp qword [rg_search], 0
    je .no
    mov rdi, [rbx + SRV.cfg]
    call mcf_needs_script
    test eax, eax
    jnz .yes
.no:
    xor eax, eax
    LEAVE
.yes:
    mov eax, 1
    LEAVE

; mcp_section: "mcp_servers", the servers whose tools are not loaded up front
; in  rdi = ARENA*, rsi = sections object
FUNC mcp_section
    ENTER BUF_size + BUF_size + 96
    mov r12, rdi
    mov r13, rsi
    cmp qword [rg_on], 0
    je .out
    call warn_unreachable
    lea rdi, [L(0)]
    mov esi, BUF_size * 2
    call mem_zero
    xor ebx, ebx
.collect:
    cmp rbx, [rg_servers + BUF.len]
    jae .sort
    mov rax, [rg_servers + BUF.ptr]
    mov r14, [rax + rbx]
    add rbx, 8
    mov rdi, r14
    call route
    test eax, eax
    jz .collect
    mov [L(64)], r14
    lea rdi, [L(0)]
    lea rsi, [L(64)]
    mov edx, 8
    call buf_append
    jmp .collect
.sort:
    mov r15, [L(0) + BUF.len]
    shr r15, 3
    test r15, r15
    jz .free
    mov rdi, [L(0) + BUF.ptr]
    mov rsi, r15
    mov edx, 8
    lea rcx, [by_namespace]
    xor r8d, r8d
    call mem_sort
    ; how many names fit in 4096 bytes
    mov qword [L(72)], 0        ; size of intro and heads
    lea rdi, [L(BUF_size)]
    LSTR rsi, rdx, "MCP servers you can use. Their tools are not loaded up front. Load the tools of `tool_search` servers with `tool_search`."
    call buf_append
    mov r14, [L(BUF_size) + BUF.len]
    xor ebx, ebx
.size:
    cmp rbx, r15
    jae .fit
    mov rax, [L(0) + BUF.ptr]
    mov rax, [rax + rbx * 8]
    add r14, [rax + SRV.name + 8]
    add r14, 1 + 2 + 5 + 14     ; newline, "- ", "mcp__", " (tool_search)"
    inc rbx
    jmp .size
.fit:
    mov [L(72)], r14
    mov rbx, r15                ; kept
.shrink:
    mov qword [L(80)], 0        ; omitted servers
    mov rax, r15
    sub rax, rbx
    mov [L(80)], rax
    xor r14d, r14d              ; characters of the note
    test rax, rax
    jz .check
    mov qword [rg_text + BUF.len], 0
    lea rdi, [rg_text]
    call .note
    mov rdi, [rg_text + BUF.ptr]
    mov rsi, [rg_text + BUF.len]
    call utf8_count
    mov r14, rax
.check:
    mov rax, [L(72)]
    add rax, r14
    cmp rax, 4096
    jbe .budget
    test rbx, rbx
    jz .budget
    dec rbx
    mov rax, [L(0) + BUF.ptr]
    mov rax, [rax + rbx * 8]
    mov rcx, [rax + SRV.name + 8]
    add rcx, 22
    sub [L(72)], rcx
    jmp .shrink
.budget:
    mov qword [L(88)], 0
    test rbx, rbx
    jz .write
    mov eax, 4096
    sub rax, [L(72)]
    sub rax, r14
    xor edx, edx
    div rbx
    sub rax, 2
    jge .capped
    xor eax, eax
.capped:
    cmp rax, 250
    jbe .set
    mov eax, 250
.set:
    mov [L(88)], rax            ; budget of one description
.write:
    xor r14d, r14d
.line:
    cmp r14, rbx
    jae .rest
    mov rax, [L(0) + BUF.ptr]
    mov r15, [rax + r14 * 8]
    inc r14
    lea rdi, [L(BUF_size)]
    LSTR rsi, rdx, `\n- `
    call buf_append
    lea rdi, [L(BUF_size)]
    mov rsi, r15
    call namespace
    lea rdi, [L(BUF_size)]
    LSTR rsi, rdx, " (tool_search)"
    call buf_append
    cmp qword [L(88)], 1
    jbe .line
    mov rdi, r15
    call summary_of
    test rdx, rdx
    jz .line
    mov [L(64)], rax
    mov [L(72)], rdx
    lea rdi, [L(BUF_size)]
    LSTR rsi, rdx, ": "
    call buf_append
    mov rdi, [L(64)]
    mov rsi, [L(72)]
    call utf8_count
    cmp rax, [L(88)]
    jbe .whole
    ; budget - 1 characters, trailing blanks cut, and an ellipsis
    mov rdi, [L(64)]
    mov rcx, [L(88)]
    dec rcx
    xor eax, eax
.walk:
    inc rax
    mov dl, [rdi + rax]
    and dl, 0xc0
    cmp dl, 0x80
    je .walk
    dec rcx
    jnz .walk
    mov rsi, rax
    mov byte [rg_text], 0
.trim:
    test rsi, rsi
    jz .cut
    cmp byte [rdi + rsi - 1], ' '
    ja .cut
    dec rsi
    jmp .trim
.cut:
    mov rdx, rsi
    mov rsi, rdi
    lea rdi, [L(BUF_size)]
    call buf_append
    lea rdi, [L(BUF_size)]
    LSTR rsi, rdx, "…"
    call buf_append
    jmp .line
.whole:
    lea rdi, [L(BUF_size)]
    mov rsi, [L(64)]
    mov rdx, [L(72)]
    call buf_append
    jmp .line
.rest:
    cmp qword [L(80)], 0
    je .emit
    lea rdi, [L(BUF_size)]
    call .note
.emit:
    mov qword [rg_text + BUF.len], 0
    lea rdi, [rg_text]
    BFMT rdi, `<mcp_servers>\n%s\n</mcp_servers>`, qword [L(BUF_size) + BUF.ptr], qword [L(BUF_size) + BUF.len]
    mov rdi, r12
    lea rsi, [rg_text]
    call buf_dup
    mov r8, rax
    mov r9, rdx
    mov rdi, r12
    mov rsi, r13
    LSTR rdx, rcx, "mcp_servers"
    call json_set_str
.free:
    lea rdi, [L(0)]
    call buf_free
    lea rdi, [L(BUF_size)]
    call buf_free
.out:
    LEAVE
.note:                          ; rdi = BUF*
    sub rsp, 8
    LSTR rsi, rdx, "s"
    cmp qword [L(80)], 1
    jne .ns
    xor edx, edx
.ns:
    BFMT rdi, `\n- … %u more server%s; find their tools with searchTools()`, qword [L(80)], rsi, rdx
    add rsp, 8
    ret

; namespace: "mcp__" and the name with "-" as "_".  in rdi = BUF*, rsi = SRV*
PRIV namespace
    ENTER
    mov rbx, rdi
    mov r12, [rsi + SRV.name]
    mov r13, [rsi + SRV.name + 8]
    LSTR rsi, rdx, "mcp__"
    call buf_append
.next:
    test r13, r13
    jz .done
    movzx esi, byte [r12]
    cmp esi, '-'
    jne .put
    mov esi, '_'
.put:
    mov rdi, rbx
    call buf_byte
    inc r12
    dec r13
    jmp .next
.done:
    LEAVE

PRIV by_namespace               ; (rdi = SRV**, rsi = SRV**, rdx) out eax <0, 0, >0
    mov r8, [rdi]
    mov r9, [rsi]
    xor ecx, ecx
.next:
    cmp rcx, [r8 + SRV.name + 8]
    jae .a_end
    cmp rcx, [r9 + SRV.name + 8]
    jae .more
    mov rax, [r8 + SRV.name]
    movzx eax, byte [rax + rcx]
    cmp al, '-'
    jne .a
    mov al, '_'
.a:
    mov rdx, [r9 + SRV.name]
    movzx edx, byte [rdx + rcx]
    cmp dl, '-'
    jne .b
    mov dl, '_'
.b:
    inc rcx
    sub eax, edx
    jz .next
    ret
.a_end:
    cmp rcx, [r9 + SRV.name + 8]
    jae .same
    mov eax, -1
    ret
.more:
    mov eax, 1
    ret
.same:
    xor eax, eax
    ret

; summary_of: the first line of the configured description, else of the instructions
; in  rdi = SRV*    out rax, rdx
PRIV summary_of
    ENTER
    mov rbx, rdi
    JSTR [rbx + SRV.cfg], "description"
    test rax, rax
    jz .instr
    mov rdi, rax
    mov rsi, rdx
    call str_trim_js
    test rdx, rdx
    jnz .first
.instr:
    xor eax, eax
    xor edx, edx
    cmp qword [rbx + SRV.state], ST_READY
    jne .out
    mov rax, [rbx + SRV.instr]
    mov rdx, [rbx + SRV.instr + 8]
    test rdx, rdx
    jz .out
.first:
    mov r12, rax
    mov r13, rdx
    mov rdi, rax
    mov rsi, rdx
    mov dl, 10
    call str_find_byte
    test rax, rax
    js .trim
    mov r13, rax
.trim:
    mov rdi, r12
    mov rsi, r13
    call str_trim_js
.out:
    LEAVE

; ---- startup and shutdown ----

; warn_unreachable: once, when configured tools have no way to the model
PRIV warn_unreachable
    ENTER
    cmp qword [rg_warned], 0
    jne .out
    mov qword [rg_warned], 1
    cmp qword [rg_search], 0
    jne .out
    xor ebx, ebx
.next:
    cmp rbx, [rg_servers + BUF.len]
    jae .out
    mov rax, [rg_servers + BUF.ptr]
    mov r12, [rax + rbx]
    add rbx, 8
    mov rdi, r12
    call enabled
    test eax, eax
    jz .next
    mov rdi, [r12 + SRV.cfg]
    call mcf_needs_script
    test eax, eax
    jnz .warn
    mov rdi, [r12 + SRV.cfg]
    mov esi, EX_DEFERRED
    call mcf_uses
    test eax, eax
    jz .next
.warn:
    lea rdi, [send_warning]
    xor esi, esi
    call loop_defer
.out:
    LEAVE

PRIV send_warning               ; (rdi = 0) a notification, as the Rust program sends it
    ENTER 16
    lea rdi, [rg_evarena]
    LSTR rsi, rdx, `{"type":"extension_ui_request","id":"","method":"notify","message":"MCP tools are only reachable from the codemode or tool_search tool, but neither is active; they cannot be called.","notifyType":"warning"}`
    call json_parse
    test rax, rax
    js .out
    mov rbx, rax
    lea rdi, [L(0)]
    mov esi, 16
    call sys_random
    lea rdi, [rg_text]
    call buf_reset
    mov r12, [L(0)]
    mov r13, [L(8)]
    bswap r12
    bswap r13
    lea rdi, [rg_text]
    BFMT rdi, "%016x%016x", r12, r13
    lea rdi, [rg_evarena]
    mov r8, [rg_text + BUF.ptr]
    mov r9, [rg_text + BUF.len]
    mov rsi, rbx
    LSTR rdx, rcx, "id"
    call json_set_str
    mov rdi, rbx
    call ag_emit
    lea rdi, [rg_evarena]
    call arena_reset
.out:
    LEAVE

; shutdown: stop every server before the program ends
PRIV shutdown
    lea rdi, [rg_servers]
    jmp mcc_close_all

; mcp_init: start the configured servers.  in rdi = ARGS*     out rax = 0
FUNC mcp_init
    ENTER 32
    mov [rg_args], rdi
    cmp qword [rg_on], 0
    jne .good
    call sess_cwd
    mov [rg_cwd], rax
    mov [rg_cwd + 8], rdx
    test rax, rax
    jnz .have_cwd
    lea rdi, [arena_perm]
    call sys_cwd
    test rax, rax
    js .good
    mov [rg_cwd], rax
    mov [rg_cwd + 8], rdx
.have_cwd:
    call env_agent_dir
    test rax, rax
    js .good
    mov rsi, rax
    lea rdi, [arena_perm]
    lea rcx, [scope_global]
    lea r8, [rg_servers]
    lea r9, [rg_errors]
    call mcf_load
    call cfg_trusted
    cmp eax, 1
    jne .loaded
    lea rdi, [arena_perm]
    mov rsi, [rg_cwd]
    mov rdx, [rg_cwd + 8]
    call mcf_project_dir
    test rax, rax
    js .loaded
    mov rsi, rax
    lea rdi, [arena_perm]
    lea rcx, [scope_project]
    lea r8, [rg_servers]
    lea r9, [rg_errors]
    call mcf_load
.loaded:
    xor ebx, ebx
.config_error:
    cmp rbx, [rg_errors + BUF.len]
    jae .search
    mov rax, [rg_errors + BUF.ptr]
    ERRLN "Warning: MCP: %s", qword [rax + rbx], qword [rax + rbx + 8]
    add rbx, STR_size
    jmp .config_error
.search:
    cmp qword [rg_servers + BUF.len], 0
    je .good
    mov qword [rg_on], 1
    ; tool_search: asked for, or some server's tools are deferred
    lea rdi, [s_search]
    mov esi, s_search_len
    call excluded
    test eax, eax
    jnz .set
    lea rdi, [s_search]
    mov esi, s_search_len
    call explicit
    test eax, eax
    jnz .yes_search
    mov rax, [rg_args]
    cmp byte [rax + ARGS.tool_allowlist], 0
    jne .set
    xor ebx, ebx
.deferred:
    cmp rbx, [rg_servers + BUF.len]
    jae .set
    mov rax, [rg_servers + BUF.ptr]
    mov r12, [rax + rbx]
    add rbx, 8
    mov rdi, r12
    call enabled
    test eax, eax
    jz .deferred
    mov rdi, [r12 + SRV.cfg]
    mov esi, EX_DEFERRED
    call mcf_uses
    test eax, eax
    jz .deferred
.yes_search:
    mov qword [rg_search], 1
.set:
    lea rax, [ts_list]
    mov [toolset + TOOLSET.list], rax
    lea rax, [ts_start]
    mov [toolset + TOOLSET.start], rax
    lea rax, [ts_cancel]
    mov [toolset + TOOLSET.cancel], rax
    lea rdi, [toolset]
    call agent_toolset_add
    lea rdi, [shutdown]
    call exit_add
    ; connect every enabled server; wait only for those with direct tools
    mov qword [rg_starting], 1
    xor ebx, ebx
.connect:
    cmp rbx, [rg_servers + BUF.len]
    jae .wait
    mov rax, [rg_servers + BUF.ptr]
    mov r12, [rax + rbx]
    add rbx, 8
    mov rdi, r12
    call enabled
    test eax, eax
    jz .connect
    mov rdi, r12
    call start_connect
    jmp .connect
.wait:
    call time_mono_ms
    lea r14, [rax + STARTUP_WAIT]
.waiting:
    xor ebx, ebx
.direct:
    cmp rbx, [rg_servers + BUF.len]
    jae .settled
    mov rax, [rg_servers + BUF.ptr]
    mov r12, [rax + rbx]
    add rbx, 8
    cmp qword [r12 + SRV.state], ST_BUSY
    jne .direct
    mov rdi, [r12 + SRV.cfg]
    mov esi, EX_DIRECT
    call mcf_uses
    test eax, eax
    jz .direct
    call time_mono_ms
    mov rdi, r14
    sub rdi, rax
    jle .settled
    call loop_once
    jmp .waiting
.settled:
    mov qword [rg_starting], 0
    ; offer what is ready, in the order of the configuration
    xor ebx, ebx
.offer:
    cmp rbx, [rg_servers + BUF.len]
    jae .changed
    mov rax, [rg_servers + BUF.ptr]
    mov r12, [rax + rbx]
    add rbx, 8
    mov rdi, r12
    call report_failure
    cmp qword [r12 + SRV.state], ST_READY
    jne .offer
    mov rdi, r12
    call register
    jmp .offer
.changed:
    ; servers that already announced a change are listed again before the first prompt
    xor ebx, ebx
.again:
    cmp rbx, [rg_servers + BUF.len]
    jae .relisting
    mov rax, [rg_servers + BUF.ptr]
    mov rdi, [rax + rbx]
    add rbx, 8
    call relist
    jmp .again
.relisting:
    cmp qword [rg_relisting], 0
    je .good
    call time_mono_ms
    mov rdi, r14
    sub rdi, rax
    jle .good
    call loop_once
    jmp .relisting
.good:
    xor eax, eax
    LEAVE

section .rodata
scope_global: db "global", 0
scope_project: db "project", 0
