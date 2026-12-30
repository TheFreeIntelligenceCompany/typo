; Module "policy", wave 2. Not written yet: these entries say so.
; Specification: permissions.rs, hooks.rs, decision.rs, classifier.rs, agent/spend.rs in ../src. Contracts: src/hooks.inc.
%include "inc/typo.inc"

section .text

STUB policy_init
STUB policy_check
STUB policy_allow
STUB policy_hook
STUB policy_spend
STUB_CLI policy_secret_cli, "typo secret"
