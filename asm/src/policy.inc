; Declarations shared by the files of module "policy" (src/policy*.asm).
%ifndef POLICY_INC
%define POLICY_INC
%include "inc/typo.inc"

; permission modes, in the order of strictness
MODE_FREE equ 0
MODE_AUTO equ 1
MODE_ASK  equ 2
MODE_RO   equ 3

struc PRULE
    .tool    resb STR_size      ; .ptr 0 = unset
    .path    resb STR_size
    .command resb STR_size
    .reason  resb STR_size
endstruc

; the loaded policy
struc POL
    .mode        resq 1
    .configured  resq 1
    .project     resq 1         ; mode the project asks for, -1 none
    .skipped     resq 1
    .broken      resb STR_size
    .unreadable  resb STR_size
    .model       resb STR_size  ; classifier
    .threshold   resq 1         ; double
    .cwd         resb STR_size
    .warnings    resb BUF_size  ; STR rows
    .deny        resb BUF_size  ; PRULE rows
    .allow       resb BUF_size
    .ask         resb BUF_size
    .session     resb BUF_size  ; STR rows: tools allowed until exit
endstruc

; words of shell commands: rows of STR, and per simple command the byte offsets of its first
; and after its last row
struc SEGS
    .words resb BUF_size
    .segs  resb BUF_size
endstruc

CAUSE_MODE   equ 0
CAUSE_RULE   equ 1
CAUSE_OWN    equ 2
CAUSE_OTHER  equ 3

; verdicts of pol_evaluate
V_ALLOW      equ 0
V_DENY       equ 1
V_ASK        equ 2
V_CLASSIFY   equ 3

; CAT a, al, b, bl, c, cl: rax, rdx = the three texts joined (pol_tmp)
%macro CAT 6
    push %6
    push %5
    push %4
    push %3
    push %2
    push %1
    pop rdi
    pop rsi
    pop rdx
    pop rcx
    pop r8
    pop r9
    call pol_cat3
%endmacro
; HAS text, len, "needle": eax = 1 when the text holds it, ZF clear then
%macro HAS 3+
    push %2
    push %1
    pop rdi
    pop rsi
    LSTR rdx, rcx, %3
    call pol_has
%endmacro
; ISWORD ptr, len, "a|b|c": eax = 1 when the text is one of the words
%macro ISWORD 3+
    push %2
    push %1
    pop rdi
    pop rsi
    LSTR rdx, rcx, %3
    call pol_oneof
    test eax, eax
%endmacro

; src/policy_util.asm
API pol_tmp, pol_alloc, pol_dup, pol_cat3, pol_has, pol_oneof, pol_lower, pol_push
API pol_space, pol_word, pol_squeeze, pol_tail, pol_trim_end, pol_contains_ci_row
API pol_set_find, pol_set_put
; src/policy_glob.asm
API pol_glob, pol_glob_valid, pol_glob_lit, pol_braces, pol_match_text
; src/policy_rules.asm
API pol_rule_from, pol_rule_allow_from, pol_rule_matches, pol_real, pol_resolve
API pol_normalize, pol_cwd_call, pol_each_path, pol_under
; src/policy_floor.asm
API pol_destructive, pol_credential, pol_cred_name, pol_wallet_name, pol_names_folder
API pol_wallet_folder, pol_could_cred, pol_first_dynamic, pol_pipe_to_shell
API pol_store_dir, pol_store_file, pol_store_reaches, pol_cred_files, pol_wallet_files, pol_cred_dirs
; src/policy_shell.asm
API pol_segments, pol_shell_check
; src/policy.asm
API pol, pol_evaluate, pol_own_config, pol_load
API pol_session_has, pol_session_add, pol_session_forget, pol_set_mode, pol_parse_mode
API pol_said, pol_cause, pol_loaded, pol_mode_values, pol_mode_named
; src/policy_hooks.asm

; src/tools.asm
API tool_resolve, tool_read_path, tool_real_path, tool_cred_store, tool_cred_roots, tool_cred_list
API tool_drive_name, tool_cred_has_id
%endif
