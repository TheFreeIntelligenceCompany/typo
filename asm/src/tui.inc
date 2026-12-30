; Declarations shared by the files of the terminal interface only.
%ifndef TUI_INC
%define TUI_INC

; a transcript entry
struc BLK
    .kind    resq 1             ; BK_*
    .flags   resq 1             ; BF_*
    .text    resb BUF_size      ; sanitized text
    .title   resb BUF_size      ; tool header detail
    .label   resb STR_size      ; tool label
    .id      resb STR_size      ; tool call id
    .cache   resb BUF_size      ; rendered rows, each ended by '\n'
    .cachew  resq 1             ; width the cache was made for, 0 = stale
    .diff    resb BUF_size      ; diff of an edit, sanitized
endstruc
BK_WELCOME equ 0
BK_USER    equ 1
BK_ANSWER  equ 2
BK_THINK   equ 3
BK_TOOL    equ 4
BK_NOTICE  equ 5
BK_ERROR   equ 6
BK_SHELL   equ 7
BF_RUNNING equ 1
BF_FAILED  equ 2
BF_DENIED  equ 8              ; the user, or Look only
BF_GONE    equ 4                ; drawn as nothing

; for tui_wrap
struc WRAP
    .out    resq 1              ; BUF*
    .text   resb STR_size       ; cleaned text
    .width  resq 1              ; cells for the text
    .first  resb STR_size       ; prefix of the first row
    .rest   resb STR_size       ; prefix of the others
    .suffix resb STR_size
    .pad    resq 1              ; 1: fill every row to the width with spaces
    .count  resq 1              ; rows written so far (out)
endstruc
WRAP_LOCAL equ 112

; keys: code point or K_*, modifiers in the upper half
K_UP     equ 0x110000
K_DOWN   equ 0x110001
K_LEFT   equ 0x110002
K_RIGHT  equ 0x110003
K_HOME   equ 0x110004
K_END    equ 0x110005
K_PGUP   equ 0x110006
K_PGDN   equ 0x110007
K_DELETE equ 0x110008
K_BACK   equ 0x110009
K_TAB    equ 0x11000a
K_ENTER  equ 0x11000b
K_ESC    equ 0x11000c
M_SHIFT  equ 1 << 32
M_ALT    equ 2 << 32
M_CTRL   equ 4 << 32

; src/tui_width.asm
API tui_cluster, tui_clean, tui_wrap
; src/tui_keys.asm
API tui_decode, tui_in_paste
; src/tui_editor.asm
API tui_ed_text, tui_ed_cursor, tui_ed_set, tui_ed_clear, tui_ed_insert, tui_ed_paste
API tui_ed_key, tui_ed_render, tui_ed_expand, tui_ed_history_add, tui_ed_width
; src/tui_view.asm
API tui_block_new, tui_block_dirty, tui_blocks_clear, tui_render, tui_repaint, tui_scroll
API tui_footer_load, tui_cols, tui_rows, tui_full, tui_blocks, tui_expanded, tui_tool_mode
API tui_trunc, tui_status, tui_scroll_off, tui_usage_add, tui_usage_reset, tui_cwd
; src/tui_cmds.asm
API tui_submit, tui_complete_rows, tui_complete_key, tui_complete_update, tui_complete_close
API tui_on_event, tui_busy, tui_unqueue, tui_escape, tui_load_session, tui_follow_up, tui_complete_open
API tui_spin, tui_queue
; src/tui.asm
API tui_dirty, tui_quit, tui_key, tui_paste, tui_mouse, tui_probe_reply, tui_term_enter
API tui_term_leave, tui_out, tui_external_editor

%endif
