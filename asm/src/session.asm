; Module "session", wave 1. Not written yet: these entries say so.
; Specification: lib.rs, resources.rs, model_config.rs, catalog.rs, session.rs, session_message.rs, session_list.rs in ../src. Contracts: src/hooks.inc.
%include "inc/typo.inc"

section .text

STUB_CLI session_main, "Running a session"
STUB cfg_load
STUB cfg_settings
STUB cfg_save
STUB cfg_trusted
STUB cfg_models
STUB cfg_model_find
STUB cfg_model_pick
STUB cfg_auth
STUB sess_open
STUB sess_new
STUB sess_switch
STUB sess_fork
STUB sess_clone
STUB sess_header
STUB sess_id
STUB sess_file
STUB sess_name
STUB sess_set_name
STUB sess_entries
STUB sess_branch
STUB sess_context
STUB sess_append_message
STUB sess_append
STUB sess_navigate
STUB sess_stats
STUB sess_list
