; Error codes. Functions return them negated in rax: -ENOENT, -E_MSG and so on.
; err_text (src/err.asm) turns any of them into words.
%ifndef ERRORS_INC
%define ERRORS_INC
%include "inc/errno.inc"

E_MSG        equ 5000   ; the message is in g_err (set with ERRF)
E_NOTIMPL    equ 5001   ; the module behind this entry point is not written yet
E_CANCELLED  equ 5002   ; stopped by the user
E_TIMEOUT    equ 5003   ; a deadline passed
E_TOOBIG     equ 5004   ; more data than the caller allows
E_RANGE      equ 5005   ; a number is malformed or out of range
E_UTF8       equ 5006   ; text is not valid UTF-8

E_JSON_CHAR  equ 5010   ; unexpected character, see json_err_char / _line / _col
E_JSON_EOF   equ 5011   ; the text ends inside a value
E_JSON_DEPTH equ 5012   ; more than JSON_MAX_DEPTH nested containers
%endif
