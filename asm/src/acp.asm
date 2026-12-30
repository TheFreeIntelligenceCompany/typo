; Module "acp", wave 3. Not written yet: these entries say so.
; Specification: acp_server.rs, harness/, claude_code.rs in ../src. Contracts: src/hooks.inc.
%include "inc/typo.inc"

section .text

STUB_CLI acp_cli, "typo acp"
STUB_CLI acp_run, "--mode acp"
STUB_CLI acp_harnesses_cli, "typo harnesses"
STUB acp_harness_start
