; Module "signin", wave 3. Not written yet: these entries say so.
; Specification: *_oauth.rs, auth_command.rs, accounts.rs, account_records.rs in ../src. Contracts: src/hooks.inc.
%include "inc/typo.inc"

section .text

STUB_CLI signin_auth_cli, "typo auth"
STUB_CLI signin_logout_cli, "typo logout"
STUB signin_refresh
STUB signin_command
