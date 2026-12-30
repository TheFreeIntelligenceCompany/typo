; Declarations shared by the files of the screens module only.
%ifndef SCREENS_INC
%define SCREENS_INC
; src/screens_theme.asm
API scr_theme_load, scr_fg, scr_bg, scr_styled, scr_links
; src/screens_wrap.asm
API scr_display_rows
; src/screens_md_inline.asm
API scr_inline
%endif
API scr_remap                                                 ; screens_keys.asm
