; Module "history", wave 4. Not written yet: these entries say so.
; Specification: export.rs, journal.rs, dream.rs in ../src. Contracts: src/hooks.inc.
%include "inc/typo.inc"

section .text

STUB_CLI hist_export_cli, "--export"
STUB hist_export
STUB_CLI hist_dream_cli, "typo dream"
STUB_CLI hist_journal_cli, "typo journal"
STUB hist_checkpoint
STUB hist_command
