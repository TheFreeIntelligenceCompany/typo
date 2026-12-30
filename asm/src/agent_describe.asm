; typo --describe: the schema of the command line, tools and RPC (lib.rs describe_cli).
; The text is data, written from the Rust executable by scripts/gen_describe.py.
%include "src/agent.inc"

EMBED agent_schema, "src/agent_describe.json"

section .text

; agent_describe: print the --describe JSON.      out eax = exit code
FUNC agent_describe
    sub rsp, 8
    lea rdi, [agent_schema]
    mov esi, agent_schema_len
    call out_write
    xor ecx, ecx
    test rax, rax
    setnz cl
    mov eax, ecx
    add rsp, 8
    ret
