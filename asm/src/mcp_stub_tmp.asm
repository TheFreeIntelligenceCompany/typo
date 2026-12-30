%include "inc/typo.inc"
%include "src/mcp.inc"
section .text
STUB mcp_init
STUB mcs_serve
FUNC mcr_visible
    mov eax, 1
    ret
