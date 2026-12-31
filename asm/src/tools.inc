; Declarations shared by the files of module "tools" (src/tools*.asm).
%ifndef TOOLS_INC
%define TOOLS_INC
%include "inc/typo.inc"

MAX_OUT      equ 50 * 1024              ; most bytes of tool output shown
MAX_LINES    equ 2000                   ; most lines of read and bash output
MAX_FILE     equ 100 * 1024 * 1024      ; largest file read or edited

SIGKILL equ 9
O_RDONLY     equ 0
O_WRONLY     equ 1
O_RDWR       equ 2
O_CREAT      equ 0o100
O_EXCL       equ 0o200
O_NONBLOCK   equ 0o4000
LOCK_EX      equ 2
LOCK_NB      equ 4
F_GETFL      equ 3
F_SETFL      equ 4

; common head of a running call; the rest belongs to the kind
struc OPH
    .next    resq 1
    .id      resq 1                     ; the handle
    .call    resq 1                     ; TOOLCALL*
    .kind    resq 1                     ; OP_*
    .cancel  resq 1                     ; tool_cancel was called
endstruc
OP_MUTATE equ 1
OP_SEARCH equ 2
OP_BASH   equ 3

; src/tools.asm
API tool_text_result, tool_fs_error, tool_resolve, tool_read_path, tool_complete
API tool_op_new, tool_op_finish, tool_cred_fd, tool_cred_path
API tool_append_size
API tool_open_file, tool_setting, tool_settings_override, tool_first_op
; src/tools_file.asm
API tool_read, tool_mutate_start, tool_mutate_cancel, tool_preview_edit, tool_unmark
; src/tools_edit.asm
API tool_edit_apply, tool_edit_details, tool_restore_endings, tool_lf, tool_removed_added
; src/tools_unicode.asm
API tool_scratch_done
API tool_nfkc, tool_nfd, tool_nfkc_last, tool_is_mark, tool_is_white
API tool_lower, tool_coll_key
; src/tools_search.asm
API tool_ls, tool_search_start, tool_search_cancel, tool_add_output
; src/tools_bash.asm
API tool_bash_start, tool_bash_cancel
API pol_redact

; generated tables (src/tools_tables.asm, by scripts/gen_tools_tables.py)
API tbl_ccc, tbl_ccc_n, tbl_canon, tbl_canon_n, tbl_compat, tbl_compat_n, tbl_chars
API tbl_comp, tbl_comp_n, tbl_mark, tbl_mark_n, tbl_lower, tbl_lower_n
API tbl_punct, tbl_punct_n
%endif
