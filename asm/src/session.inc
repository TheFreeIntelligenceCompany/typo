; Declarations shared by the session module (src/session*.asm).
%ifndef SESSION_INC
%define SESSION_INC

O_WRONLY  equ 1
O_RDWR    equ 2
O_CREAT   equ 0o100
O_EXCL    equ 0o200
O_APPEND  equ 0o2000
LOCK_SH   equ 1
LOCK_EX   equ 2
LOCK_NB   equ 4

; One open session. It lives in its own arena, so switching frees everything at once.
struc SESS
    .arena      resq 1              ; ARENA holding the struct itself and its nodes
    .header     resq 1              ; header node
    .entries    resq 1              ; array node of entries, file order
    .byid       resq 1              ; object: id as JSON text -> wrapper (.ptr = entry)
    .leaf       resq 1              ; id node of the current leaf, 0 = none
    .path       resb STR_size       ; file; length 0 = kept in memory only
    .size       resq 1              ; bytes of the file that we have seen
    .pending    resb BUF_size       ; lines not yet written
    .damage     resb STR_size       ; what to say about unreadable lines, or empty
    .unanswered resq 1              ; id node of a request without a saved reply, or 0
endstruc

; src/session_util.asm
API sutil_truthy, sutil_dump, sutil_is, sutil_get_str, sutil_join, sutil_replace_byte
API sutil_type_is, sutil_lock, sutil_unlock, sutil_json_file, sutil_abs
API sutil_lower_dup, sutil_hex8, sutil_concat

; src/session_cfg.asm
API scfg_agent_dir, scfg_settings_of, scfg_saved_trust, scfg_auth_json, scfg_update_json
API scfg_project_trust, scfg_merge, scfg_session_dir_setting, scfg_has_resources
API scfg_init_auth, scfg_cwd, scfg_project_settings, scfg_global

; src/session_models.asm
API smod_list, smod_env_value, smod_expand, smod_reset, smig_startup, smod_resolve

; src/session_store.asm
API sstore_fresh, sstore_load, sstore_free, sstore_header, sstore_read_header
API sstore_append_entry, sstore_path, sstore_branch_from, sstore_timestamp_parse
API sstore_check_cwd, sstore_project_dir, sstore_workspace, sstore_fork_of, g_sess
API sstore_lookup, sstore_parse_line, sstore_migrate_root

; src/session_proj.asm
API sproj_user_text

; src/session_list.asm
API slist_scan, slist_lookup, slist_discover, slist_dirs

%endif
