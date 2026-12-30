; Module "agent", wave 1. Not written yet: these entries say so.
; Specification: agent.rs, events.rs, context.rs, system_prompt.rs, rpc.rs in ../src. Contracts: src/hooks.inc.
%include "inc/typo.inc"

section .text

STUB_CLI agent_describe, "--describe"
STUB_CLI agent_run_print, "Print mode"
STUB_CLI agent_run_rpc, "--mode rpc"
STUB agent_init
STUB agent_subscribe
STUB agent_prompt
STUB agent_steer
STUB agent_follow_up
STUB agent_abort
STUB agent_busy
STUB agent_model
STUB agent_set_model
STUB agent_thinking
STUB agent_set_thinking
STUB agent_state
STUB agent_toolset_add
STUB agent_session_changed
