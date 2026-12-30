; agents_wf.asm, as the other files of the module see it.
%ifndef AGENTS_WF_INC
%define AGENTS_WF_INC
%include "inc/typo.inc"
API wf_tool                         ; the workflow tool: in rdi = TOOLCALL*, as tool_start
API wf_command                      ; /workflow: rdi, rsi = arguments, rdx = BUF*
%endif
