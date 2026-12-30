; Declarations shared by the files of module "mcp" (src/mcp*.asm). Specification: ../src/mcp.
%ifndef MCP_INC
%define MCP_INC
%include "inc/typo.inc"
%include "src/session.inc"

; exposures, in the order of mcf_exposures
EX_CODEMODE equ 0
EX_DEFERRED equ 1
EX_DIRECT   equ 2
EX_HIDDEN   equ 3

; connection states
ST_IDLE   equ 0
ST_BUSY   equ 1             ; handshake in flight
ST_READY  equ 2
ST_FAILED equ 3             ; .err says why
ST_AUTH   equ 4             ; the server asks for a sign-in
ST_CLOSED equ 5             ; was ready, the transport is gone

; One configured server and its connection. Zeroed memory is a valid idle one.
struc SRV
    .name     resb STR_size
    .cfg      resq 1            ; node
    .scope    resq 1            ; NUL-terminated "global" / "project"
    .source   resb STR_size     ; path of the mcp.json
    .state    resq 1
    .http     resq 1            ; 1 = streamable HTTP
    .arena    resq 1            ; ARENA: tools, instructions; reset on reconnect
    .err      resb BUF_size     ; why it failed
    .status   resq 1            ; HTTP status of a failed handshake
    .instr    resb STR_size
    .caps     resq 1            ; capabilities node
    .tools    resq 1            ; array node, or 0
    .pages    resq 1            ; array being collected by a paginated list
    .cursors  resq 1            ; object of seen cursors
    .npages   resq 1
    .next_id  resq 1
    .timeout  resq 1            ; milliseconds
    .reqs     resq 1            ; pending REQ list
    .done     resq 1            ; handshake callback(rdi = context, rsi = SRV*)
    .ctx      resq 1
    .attempt  resq 1
    .retry    resq 1            ; timer of a delayed retry
    ; stdio
    .pid      resq 1
    .in_fd    resq 1
    .out_fd   resq 1
    .err_fd   resq 1
    .rbuf     resb BUF_size
    .ebuf     resb BUF_size     ; the last of stderr
    .wbuf     resb BUF_size
    ; HTTP
    .url      resb STR_size
    .headers  resq 1            ; object node of configured headers
    .session  resb BUF_size     ; mcp-session-id
    .version  resb STR_size     ; negotiated protocol version
    .token    resb STR_size     ; stored OAuth access token
    .changed  resq 1            ; tools/list_changed arrived
    .onchange resq 1            ; (rdi = SRV*) told from the loop when tools changed
endstruc

; One JSON-RPC request.
struc REQ
    .next     resq 1
    .srv      resq 1
    .id       resq 1            ; 0 for a notification
    .cb       resq 1            ; (rdi = context, rsi = result or 0, rdx, rcx = error text)
    .ctx      resq 1
    .timer    resq 1
    .arena    resq 1            ; ARENA of the request and its reply
    .method   resb STR_size
    .params   resq 1
    .curl     resq 1            ; transfer handle, 0 for stdio
    .body     resb BUF_size     ; HTTP body so far
    .status   resq 1
    .sse      resq 1            ; 1 event stream, 0 one JSON document, -1 other
    .ctype    resb STR_size
    .scan     resq 1            ; consumed bytes of .body (event stream)
    .done     resq 1
    .retried  resq 1            ; already sent again on a fresh session
    .progress resq 1            ; (rdi = context, rsi = params of notifications/progress)
    .challenge resq 1           ; 1 = the failure asks for a sign-in
    .expired  resq 1            ; 404 on a known session
    .kind     resq 1            ; RQ_*
endstruc
RQ_NORMAL equ 0
RQ_NOTIFY equ 1                 ; no reply is expected

; src/mcp_config.asm
API mcf_load, mcf_validate, mcf_exposure, mcf_exposure_name
API mcf_uses, mcf_needs_script, mcf_url_ok, mcf_url_secure, mcf_url_norm, mcf_same_tools_name
API mcf_trusted, mcf_project_dir
; src/mcp_client.asm
API mcc_connect, mcc_request, mcc_cancel, mcc_close, mcc_close_all, mcc_call, mcc_pages
API mcc_err_text, mcc_log_dir, mcc_relist
; src/mcp_result.asm
API mcr_convert, mcr_visible, mcr_text_block, mcr_sha256
; src/mcp_serve.asm
API mcs_serve

%endif
