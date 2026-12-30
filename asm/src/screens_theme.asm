; Module "screens": colour themes. Specification: canvas.rs, export.rs (theme_vars,
; terminal_theme_vars), interactive/markdown.rs (palette), system_theme.rs (indexed colours),
; terminal_image.rs (capabilities) in ../src.
; The built-in themes are the stylesheets of assets/export. Custom theme files are not read.
%include "inc/typo.inc"
%include "src/tui.inc"
%include "src/screens.inc"

section .rodata
%macro CSS 2
EMBED %1, %2
%endmacro
CSS css_dark, "../assets/export/dark.css"
CSS css_light, "../assets/export/light.css"
CSS css_obsidian, "../assets/export/obsidian.css"
CSS css_freepi, "../assets/export/freepi.css"
CSS css_freepiday, "../assets/export/freepi-day.css"
CSS css_ember, "../assets/export/ember.css"
CSS css_nord, "../assets/export/nord.css"
CSS css_paper, "../assets/export/paper.css"
CSS css_sysdark, "../assets/export/system-dark.css"
CSS css_syslight, "../assets/export/system-light.css"

tn0: db "dark", 0
tn1: db "light", 0
tn2: db "obsidian", 0
tn3: db "freepi", 0
tn4: db "freepi-day", 0
tn5: db "ember", 0
tn6: db "nord", 0
tn7: db "paper", 0
align 8
themes:
    dq tn0, css_dark, css_dark_len
    dq tn1, css_light, css_light_len
    dq tn2, css_obsidian, css_obsidian_len
    dq tn3, css_freepi, css_freepi_len
    dq tn4, css_freepiday, css_freepiday_len
    dq tn5, css_ember, css_ember_len
    dq tn6, css_nord, css_nord_len
    dq tn7, css_paper, css_paper_len
THEMES equ ($ - themes) / 24

; The generated "system" theme without a reported background: these tokens take a colour of
; the terminal's own palette, one hex digit per name; the panels have no colour.
sys_tokens:
    db "5accent", 0, "5borderAccent", 0, "5customMessageLabel", 0, "5mdCode", 0
    db "5mdListBullet", 0, "5syntaxType", 0, "4border", 0, "4mdLink", 0, "4syntaxKeyword", 0
    db "6syntaxVariable", 0, "2success", 0, "2mdCodeBlock", 0, "2toolDiffAdded", 0
    db "2bashMode", 0, "5syntaxNumber", 0, "1error", 0, "1toolDiffRemoved", 0, "3warning", 0
    db "3mdHeading", 0, "3syntaxFunction", 0, "2syntaxString", 0, "4thinkingMinimal", 0
    db "4thinkingLow", 0, "6thinkingMedium", 0, "5thinkingHigh", 0, "dthinkingXhigh", 0
    db "1thinkingMax", 0, 0
panels:
    db "userMessageBg", 0, "toolPendingBg", 0, "toolSuccessBg", 0, "toolErrorBg", 0
    db "selectedBg", 0, "searchMatchBg", 0, "customMessageBg", 0, "background", 0, 0
blind_green:
    db "success", 0, "toolDiffAdded", 0, "mdCodeBlock", 0, "bashMode", 0, "syntaxNumber", 0, 0
; terminals that show 24-bit colour and links: TERM_PROGRAM, then variables that say so
programs:
    db "kitty", 0, "ghostty", 0, "wezterm", 0, "warpterminal", 0, "iterm.app", 0, 0
programs_more:
    db "alacritty", 0, "vscode", 0, "zed", 0, 0
term_vars:
    db "KITTY_WINDOW_ID", 0, "GHOSTTY_RESOURCES_DIR", 0, "WEZTERM_PANE", 0
    db "WARP_SESSION_ID", 0, "WARP_TERMINAL_SESSION_UUID", 0, "ITERM_SESSION_ID", 0
    db "WT_SESSION", 0, 0
cube:  db 0, 95, 135, 175, 215, 255
weights: db 3, 4, 2
align 4
lum_table:
%include "src/screens_lum.inc"

section .bss
th_css:     resq 2                  ; stylesheet
th_system:  resb 1
th_blind:   resb 1
th_dark:    resb 1
th_true:    resb 1
th_styled:  resb 1
th_links:   resb 1
name_buf:   resb 64

section .text

; list_find: in rdi, rsi = text; rdx = NUL-separated list, ended by an empty string;
; ecx = bytes before each name that are not compared. out rax = the entry, or 0
PRIV list_find
    ENTER
    mov r12, rdi
    mov r13, rsi
    mov rbx, rdx
    mov r14d, ecx
.next:
    cmp byte [rbx], 0
    je .none
    lea rdi, [rbx + r14]
    call str_len
    mov r15, rax
    mov rdi, r12
    mov rsi, r13
    lea rdx, [rbx + r14]
    mov rcx, rax
    call str_eq
    test eax, eax
    jnz .found
    lea rax, [r15 + r14 + 1]
    add rbx, rax
    jmp .next
.found:
    mov rax, rbx
    LEAVE
.none:
    xor eax, eax
    LEAVE

; env: value of a variable given as a C string. out rax, rdx (0, 0 when unset)
PRIV env
    ENTER
    mov rbx, rdi
    call str_len
    mov rdi, rbx
    mov rsi, rax
    call env_get
    LEAVE

; env_lower: a variable in lower case, in [name_buf]. out rax = length
PRIV env_lower
    ENTER
    call env
    xor ecx, ecx
    lea r8, [name_buf]
.next:
    cmp rcx, rdx
    jae .done
    cmp rcx, 63
    jae .done
    movzx esi, byte [rax + rcx]
    lea edi, [rsi - 'A']
    cmp edi, 25
    ja .keep
    or esi, 32
.keep:
    mov [r8 + rcx], sil
    inc rcx
    jmp .next
.done:
    mov byte [r8 + rcx], 0
    mov rax, rcx
    LEAVE

; contains: in rdi = C string needle, [name_buf] with length rsi. out eax = 1
PRIV contains
    ENTER
    mov rbx, rdi
    mov r12, rsi
    call str_len
    mov rcx, rax
    mov rdx, rbx
    lea rdi, [name_buf]
    mov rsi, r12
    call str_find
    xor ecx, ecx
    cmp rax, -1
    setne cl
    mov eax, ecx
    LEAVE

; detect: whether the terminal shows 24-bit colour (terminal_image.rs) and links
; (markdown.rs hyperlinks)
PRIV detect
    ENTER
    xor r14d, r14d                  ; bit 0 truecolor, bit 1 links
    xor r15d, r15d                  ; 1: inside tmux or screen
    ZSTR rdi, "TMUX"
    call env
    test rdx, rdx
    jz .no_tmux
    mov r15d, 1
.no_tmux:
    ZSTR rdi, "COLORTERM"
    call env_lower
    mov rbx, rax
    lea rdi, [name_buf]
    mov rsi, rbx
    LSTR rdx, rcx, "truecolor"
    call str_eq
    or r14d, eax
    lea rdi, [name_buf]
    mov rsi, rbx
    LSTR rdx, rcx, "24bit"
    call str_eq
    or r14d, eax
    ZSTR rdi, "TERM"
    call env_lower
    mov rbx, rax
    lea rdi, [name_buf]
    mov rsi, rbx
    LSTR rdx, rcx, "-direct"
    call str_ends
    or r14d, eax
    ZSTR rdi, "kitty"
    mov rsi, rbx
    call contains
    or r14d, eax
    ZSTR rdi, "alacritty"
    mov rsi, rbx
    call contains
    or r14d, eax
    ZSTR rdi, "foot"
    mov rsi, rbx
    call contains
    or r14d, eax
    lea rdi, [name_buf]
    mov rsi, rbx
    LSTR rdx, rcx, "tmux"
    call str_starts
    or r15d, eax
    lea rdi, [name_buf]
    mov rsi, rbx
    LSTR rdx, rcx, "screen"
    call str_starts
    or r15d, eax
    test r15d, r15d
    jnz .done                       ; no links through a multiplexer
    ZSTR rdi, "ghostty"
    mov rsi, rbx
    call contains
    test eax, eax
    jz .program
    mov r14d, 3
.program:
    ZSTR rdi, "TERM_PROGRAM"
    call env_lower
    mov r13, rax
    lea rdi, [name_buf]
    mov rsi, rax
    lea rdx, [programs]
    xor ecx, ecx
    call list_find
    test rax, rax
    jnz .all
    lea rdi, [name_buf]
    mov rsi, r13
    lea rdx, [programs_more]
    xor ecx, ecx
    call list_find
    test rax, rax
    jnz .all
    lea rbx, [term_vars]
.var:
    cmp byte [rbx], 0
    je .jedi
    mov rdi, rbx
    call env
    test rdx, rdx
    jnz .all
    mov rdi, rbx
    call str_len
    lea rbx, [rbx + rax + 1]
    jmp .var
.jedi:
    ZSTR rdi, "TERMINAL_EMULATOR"
    call env_lower
    lea rdi, [name_buf]
    mov rsi, rax
    LSTR rdx, rcx, "jetbrains-jediterm"
    call str_eq
    or r14d, eax
    jmp .done
.all:
    mov r14d, 3
.done:
    mov eax, r14d
    and eax, 1
    mov [th_true], al
    shr r14d, 1
    mov [th_links], r14b
    LEAVE

; light_terminal: COLORFGBG says the background is light. out eax = 1
PRIV light_terminal
    ENTER
    ZSTR rdi, "COLORFGBG"
    call env
    test rdx, rdx
    jz .dark
    lea rbx, [rax + rdx]            ; the last field
    xor ecx, ecx
.back:
    cmp rbx, rax
    je .field
    cmp byte [rbx - 1], ';'
    je .field
    dec rbx
    inc ecx
    jmp .back
.field:
    mov rdi, rbx
    mov esi, ecx
    call str_trim
    test rdx, rdx
    jz .dark
    cmp rdx, 2
    ja .dark
    mov rdi, rax
    mov rsi, rdx
    call str_to_u64
    test edx, edx
    jz .dark
    cmp rax, 15
    ja .dark
    cmp rax, 8
    je .dark
    cmp rax, 6
    jbe .dark
    mov eax, 1
    LEAVE
.dark:
    xor eax, eax
    LEAVE

; scr_theme_load: the theme in effect, from the settings, the screen mode and the terminal.
FUNC scr_theme_load
    ENTER 48
    call detect
    mov word [th_system], 0
    mov byte [th_dark], 1
    ZSTR rdi, "TERM"
    call env
    mov byte [th_styled], 1
    mov rdi, rax
    mov rsi, rdx
    LSTR rdx, rcx, "dumb"
    call str_eq
    test eax, eax
    jz .styled
    mov byte [th_styled], 0
.styled:
    xor r12d, r12d                  ; theme name
    xor r13d, r13d
    call cfg_settings
    test rax, rax
    jle .none
    mov rbx, rax
    JGET rbx, "colorBlindFriendly"
    mov rdi, rax
    xor esi, esi
    call json_bool
    mov [th_blind], al
    JSTR rbx, "theme"
    mov r12, rax
    mov r13, rdx
    test rax, rax
    jnz .named
    ; full screen with nothing chosen: obsidian
    cmp qword [tui_full], 0
    je .none
    cmp qword [g_args + ARGS.tui_mode], 0
    jne .none
    JSTR rbx, "tuiMode"
    mov rdi, rax
    mov rsi, rdx
    LSTR rdx, rcx, "regular"
    call str_eq
    test eax, eax
    jnz .none
    ZSTR rdi, "PI_CODING_AGENT_DIR"
    call env
    test rax, rax
    jnz .none
    LSTR r12, r13, "obsidian"
.named:
    ; "day/night" follows the terminal
    mov rdi, r12
    mov rsi, r13
    mov dl, '/'
    call str_find_byte
    cmp rax, -1
    je .pick
    mov r14, rax
    call light_terminal
    test eax, eax
    jz .night
    mov r13, r14
    jmp .trim
.night:
    lea r12, [r12 + r14 + 1]
    sub r13, r14
    dec r13
.trim:
    mov rdi, r12
    mov rsi, r13
    call str_trim
    mov r12, rax
    mov r13, rdx
.pick:
    xor r14d, r14d
.next:
    cmp r14d, THEMES
    jae .other
    imul eax, r14d, 24
    lea r15, [themes]
    add r15, rax
    mov rdi, [r15]
    call str_len
    mov rcx, rax
    mov rdx, [r15]
    mov rdi, r12
    mov rsi, r13
    call str_eq
    test eax, eax
    jnz .found
    inc r14d
    jmp .next
.found:
    mov rax, [r15 + 8]
    mov [th_css], rax
    mov rax, [r15 + 16]
    mov [th_css + 8], rax
    jmp .dark
.other:
    mov rdi, r12
    mov rsi, r13
    LSTR rdx, rcx, "system"
    call str_eq
    test eax, eax
    jnz .none
    ; an unknown theme: the Rust default palette
    lea rax, [css_sysdark]
    mov [th_css], rax
    mov qword [th_css + 8], css_sysdark_len
    jmp .dark
.none:
    mov byte [th_system], 1
    lea rax, [css_sysdark]
    mov [th_css], rax
    mov qword [th_css + 8], css_sysdark_len
    call light_terminal
    test eax, eax
    jz .dark
    lea rax, [css_syslight]
    mov [th_css], rax
    mov qword [th_css + 8], css_syslight_len
.dark:
    ; which side of its surfaces the theme writes on
    LSTR rdi, rsi, "selectedBg"
    call value
    mov rdi, rax
    mov rsi, rdx
    call hex_rgb
    test edx, edx
    jz .done
    mov edi, eax
    call luminance
    xor ecx, ecx
    mov rdx, 1800000000000          ; 0.18
    cmp rax, rdx
    setb cl
    mov [th_dark], cl
.done:
    LEAVE

; value: a token's value in the theme. in rdi, rsi = name
; out rax, rdx = value text; rax = 0 when the theme has none. An empty value has rdx = 0.
PRIV value
    ENTER 32
    mov r12, rdi
    mov r13, rsi
    cmp byte [th_blind], 0
    je .system
    lea rdx, [blind_green]
    xor ecx, ecx
    call list_find
    test rax, rax
    jz .panel
    LSTR r12, r13, "mdLink"
    jmp .system
.panel:
    mov rdi, r12
    mov rsi, r13
    LSTR rdx, rcx, "toolSuccessBg"
    call str_eq
    test eax, eax
    jz .system
    LSTR r12, r13, "toolPendingBg"
.system:
    cmp byte [th_system], 0
    je .css
    mov rdi, r12
    mov rsi, r13
    lea rdx, [sys_tokens]
    mov ecx, 1
    call list_find
    test rax, rax
    jz .background
    movzx eax, byte [rax]
    cmp al, 'd'
    je .thirteen
    mov [L(0)], al
    lea rax, [L(0)]
    mov edx, 1
    jmp .static
.thirteen:
    LSTR rax, rdx, "13"
    LEAVE
.static:
    ; a digit of the palette: give it from a constant so that it outlives the frame
    movzx eax, byte [L(0)]
    sub eax, '0'
    lea rcx, [digits]
    add rax, rcx
    mov edx, 1
    LEAVE
.background:
    mov rdi, r12
    mov rsi, r13
    lea rdx, [panels]
    xor ecx, ecx
    call list_find
    test rax, rax
    jz .css
    lea rax, [digits]
    xor edx, edx
    LEAVE
.css:
    mov r14, [th_css]
    mov r15, r14
    add r15, [th_css + 8]
.line:
    cmp r14, r15
    jae .none
    mov rdi, r14
    mov rsi, r15
    sub rsi, r14
    mov dl, 10
    call str_find_byte
    mov rbx, r15
    sub rbx, r14
    cmp rax, -1
    cmovne rbx, rax                 ; line length
    lea rax, [r13 + 3]
    cmp rbx, rax
    jb .skip
    cmp word [r14], "--"
    jne .skip
    cmp byte [r14 + r13 + 2], ':'
    jne .skip
    lea rdi, [r14 + 2]
    mov rsi, r13
    mov rdx, r12
    mov rcx, r13
    call str_eq
    test eax, eax
    jz .skip
    lea rdi, [r14 + r13 + 3]
    lea rsi, [rbx - 3]
    sub rsi, r13
    call str_trim
    test rdx, rdx
    jz .out
    cmp byte [rax + rdx - 1], ';'
    jne .out
    dec rdx
    mov rdi, rax
    mov rsi, rdx
    call str_trim
.out:
    LEAVE
.skip:
    lea r14, [r14 + rbx + 1]
    jmp .line
.none:
    xor eax, eax
    xor edx, edx
    LEAVE

section .rodata
digits: db "0123456789"
section .text

; hex_rgb: "#rrggbb". in rdi, rsi = text  out eax = 0xrrggbb, edx = 1 when it is one
PRIV hex_rgb
    ENTER
    xor edx, edx
    xor eax, eax
    cmp rsi, 7
    jne .no
    cmp byte [rdi], '#'
    jne .no
    mov rbx, rdi
    mov r12d, 1
    xor r13d, r13d
.next:
    movzx edi, byte [rbx + r12]
    call hex_value
    cmp eax, -1
    je .no
    shl r13d, 4
    or r13d, eax
    inc r12d
    cmp r12d, 7
    jb .next
    mov eax, r13d
    mov edx, 1
    LEAVE
.no:
    xor edx, edx
    LEAVE

; luminance: in edi = 0xrrggbb  out rax = luminance * 1e13. clobbers rcx, rdx
PRIV luminance
    lea rdx, [lum_table]
    mov eax, edi
    shr eax, 16
    mov eax, [rdx + rax * 4]
    imul rax, rax, 2126
    mov ecx, edi
    shr ecx, 8
    movzx ecx, cl
    mov ecx, [rdx + rcx * 4]
    imul rcx, rcx, 7152
    add rax, rcx
    movzx ecx, dil
    mov ecx, [rdx + rcx * 4]
    imul rcx, rcx, 722
    add rax, rcx
    ret

; palette_rgb: in edi = index 16..255  out eax = 0xrrggbb
PRIV palette_rgb
    cmp edi, 232
    jb .cube
    lea eax, [rdi - 232]
    imul eax, eax, 10
    add eax, 8
    imul eax, eax, 0x010101
    ret
.cube:
    lea eax, [rdi - 16]
    lea r8, [cube]
    mov ecx, 36
    xor edx, edx
    div ecx
    movzx r9d, byte [r8 + rax]
    shl r9d, 8
    mov eax, edx
    mov ecx, 6
    xor edx, edx
    div ecx
    movzx eax, byte [r8 + rax]
    or r9d, eax
    shl r9d, 8
    movzx eax, byte [r8 + rdx]
    or eax, r9d
    ret

; distance: in eax, ebx = colours  out ecx = weighted squared distance. clobbers rdx, rsi, rdi
PRIV distance
    xor ecx, ecx
    xor esi, esi                    ; channel: 0 blue, 1 green, 2 red
    mov r8d, eax
    mov r9d, ebx
.next:
    movzx edx, r8b
    movzx edi, r9b
    sub edx, edi
    imul edx, edx
    lea rdi, [weights + 2]
    neg rsi
    movzx edi, byte [rdi + rsi]
    neg rsi
    imul edx, edi
    add ecx, edx
    shr r8d, 8
    shr r9d, 8
    inc esi
    cmp esi, 3
    jb .next
    ret

; palette_index: the nearest of entries 16..255, never lighter or darker than asked.
; in  edi = 0xrrggbb, esi = 1 lighter or equal, 0 darker or equal  out eax
PRIV palette_index
    ENTER 16
    mov ebx, edi
    mov r12d, esi
    call luminance
    mov r13, rax                    ; wanted
    mov r14d, 16                    ; best index
    mov r15d, -1                    ; best distance
    mov qword [L(0)], 16
.next:
    mov edi, [L(0)]
    call palette_rgb
    mov [L(8)], eax
    mov edi, eax
    call luminance
    test r12d, r12d
    jz .darker
    cmp rax, r13
    jb .skip
    jmp .take
.darker:
    cmp rax, r13
    ja .skip
.take:
    mov eax, [L(8)]
    call distance
    cmp ecx, r15d
    jae .skip
    mov r15d, ecx
    mov r14d, [L(0)]
.skip:
    inc qword [L(0)]
    cmp qword [L(0)], 256
    jb .next
    mov eax, r14d
    LEAVE

; scr_fg / scr_bg: append a token's colour sequence to a buffer; nothing when unstyled or
; unknown.  in rdi = BUF*, rsi, rdx = token name
FUNC scr_bg
    mov ecx, 1
    jmp colour
FUNC scr_fg
    xor ecx, ecx
colour:
    ENTER 16
    cmp byte [th_styled], 0
    je .done
    mov rbx, rdi
    mov r12, rsi
    mov r13, rdx
    mov r15d, ecx                   ; as background
    mov rdi, rsi
    mov rsi, rdx
    lea rdx, [panels]
    xor ecx, ecx
    call list_find
    xor r14d, r14d                  ; a background token
    test rax, rax
    setnz r14b
    mov rdi, r12
    mov rsi, r13
    call value
    test rax, rax
    jz .done
    mov r12, rax
    mov r13, rdx
    ; the layer digit: 3 for text, 4 for a surface
    mov eax, 3
    add eax, r15d
    mov r15d, eax
    test rdx, rdx
    jnz .value
    mov eax, 3
    add eax, r14d                   ; "39" or "49"
    cmp r15d, 4
    jne .default
    mov eax, 4
.default:
    mov [L(0)], rax
    BFMT rbx, "%c[%u9m", 27, qword [L(0)]
    jmp .done
.value:
    cmp byte [r12], '#'
    je .hex
    mov rdi, r12
    mov rsi, r13
    call str_to_u64
    test edx, edx
    jz .done
    cmp rax, 15
    ja .done
    mov ecx, 30
    cmp rax, 8
    jb .ansi
    mov ecx, 82                     ; 90 + index - 8
.ansi:
    add rcx, rax
    test r14d, r14d
    jnz .ansi_bg
    cmp r15d, 4
    jne .put
.ansi_bg:
    add rcx, 10
.put:
    mov [L(0)], rcx
    BFMT rbx, "%c[%um", 27, qword [L(0)]
    jmp .done
.hex:
    mov rdi, r12
    mov rsi, r13
    call hex_rgb
    test edx, edx
    jz .done
    mov r12d, eax
    cmp byte [th_true], 0
    je .palette
    mov ecx, eax
    shr ecx, 16
    mov [L(0)], rcx
    mov ecx, eax
    shr ecx, 8
    movzx ecx, cl
    mov [L(8)], rcx
    movzx r12d, al
    BFMT rbx, "%c[%u8;2;%u;%u;%um", 27, r15, qword [L(0)], qword [L(8)], r12
    jmp .done
.palette:
    movzx esi, byte [th_dark]
    xor esi, r14d
    mov edi, r12d
    call palette_index
    mov r12d, eax
    BFMT rbx, "%c[%u8;5;%um", 27, r15, r12
.done:
    LEAVE

; scr_styled / scr_links: what the terminal can show. out eax
FUNC scr_styled
    movzx eax, byte [th_styled]
    ret
FUNC scr_links
    movzx eax, byte [th_links]
    ret

; scr_color: the escape sequence of a theme colour.  in rdi, rsi = token name
; out rax, rdx = sequence, valid until four more calls
FUNC scr_color
    ENTER
    mov r12, rdi
    mov r13, rsi
    call scr_theme_load
    mov eax, [color_turn]
    inc dword [color_turn]
    and eax, 3
    imul eax, eax, BUF_size
    lea rbx, [color_bufs]
    add rbx, rax
    mov qword [rbx + BUF.len], 0
    mov rdi, rbx
    mov rsi, r12
    mov rdx, r13
    call scr_fg
    mov rax, [rbx + BUF.ptr]
    mov rdx, [rbx + BUF.len]
    LEAVE

section .bss
color_turn: resd 2
color_bufs: resb BUF_size * 4
