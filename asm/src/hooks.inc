; Entry points between modules. Every module supplies the functions in its section; until
; it does, its stub in src/<module>.asm answers.
;
; Rules
; - Functions follow the ABI in DESIGN.md. Texts are pointer + length. JSON nodes belong
;   to the arena they were made in: clone what must outlive a turn or a callback.
; - Declarations use API (inc/macros.inc); a function named here is global without more.
; - A stub returns -E_NOTIMPL from every function and prints a message and returns exit code
;   1 from every *_cli function. A caller must treat -E_NOTIMPL as "this part does not
;   exist": skip an optional part (extra tools, compaction), refuse a requested one with a
;   clear error.
; - To replace an entry, delete its STUB line and write the function with FUNC in the same
;   file or in src/<module>_<part>.asm. New functions that other modules need are added
;   here, in the section of the module that owns them.
; - *_cli functions: in rdi = array of STR (arguments after the command name), rsi = count;
;   out eax = exit code.
%ifndef HOOKS_INC
%define HOOKS_INC

; ---- structures that cross modules ----

; A model request, for prov_start. Zero it, then fill in what applies.
struc PROVREQ
    .arena       resq 1             ; ARENA* for the reply; lives until the end event
    .model       resq 1             ; model node: id, name, api, provider, baseUrl,
                                    ; reasoning, input, cost, contextWindow, maxTokens, ...
    .auth        resq 1             ; AUTH*
    .system      resb STR_size      ; system prompt
    .messages    resq 1             ; array node of Pi messages (role user, assistant,
                                    ; toolResult), as sess_context returns them
    .tools       resq 1             ; array node of {name, description, parameters}, or 0
    .thinking    resb STR_size      ; off, minimal, low, medium, high, xhigh, max; or unset
    .service_tier resb STR_size
    .session_id  resb STR_size      ; for prompt caching
    .max_tokens  resq 1             ; 0 = the model's own limit
    .options     resq 1             ; object node with rarer options (tool choice, ...), or 0
    .cb          resq 1             ; callback(rdi = context, rsi = event node)
    .ctx         resq 1
endstruc
; Events are Pi's assistant message events: {type: "start" | "text_start" | "text_delta" |
; "text_end" | "thinking_start" | "thinking_delta" | "thinking_end" | "toolcall_start" |
; "toolcall_delta" | "toolcall_end", contentIndex, delta, content, id, toolName, ...} and
; one last event {type: "done" | "error", reason, message}. prov_message gives the message
; built so far. An event node is only valid during the callback.

; What a request needs to sign in, filled by cfg_auth.
struc AUTH
    .key         resb STR_size      ; API key or token; never log it or put it in argv
    .headers     resq 1             ; object node of extra headers, or 0
    .base_url    resb STR_size      ; overrides the model's baseUrl when set
    .kind        resq 1             ; 0 API key, 1 OAuth access token
endstruc

; One tool call, for tool_start and TOOLSET.start. The caller keeps it until done.
struc TOOLCALL
    .arena       resq 1             ; ARENA* for results; lives until done
    .id          resb STR_size
    .name        resb STR_size
    .args        resq 1             ; arguments node, an object
    .cwd         resb STR_size      ; absolute session folder
    .model       resq 1             ; model node or 0 (image limits)
    .update      resq 1             ; callback(rdi = context, rsi = partial result node), or 0
    .done        resq 1             ; callback(rdi = context, rsi = result node, edx = 1 for
                                    ; an error); called exactly once
    .ctx         resq 1
    .priv        resq 4             ; for the module that runs the call
endstruc
; Result nodes are {content: [{type: "text", text} | {type: "image", data, mimeType}],
; details: {...}}. An error result has its message as the text.

; What a command printed, as shell.rs captures it. Module tools keeps it.
struc CAP
    .arena       resq 1             ; ARENA* for the path of the log
    .user        resq 1             ; 1: a command of the user, whose escapes are left out
    .esc         resq 1             ; where such an escape stopped
    .rawlen      resq 1             ; bytes read (user commands)
    .total       resq 1             ; bytes of decoded text
    .newlines    resq 1
    .ended       resq 1             ; the text ends with a newline
    .last        resq 1             ; bytes of the last line
    .began       resq 1             ; some text was decoded
    .log_fd      resq 1             ; -1 without a log
    .log_path    resq 1             ; NUL-terminated, or 0
    .log_len     resq 1
    .log_gone    resq 1             ; a write failed: no log any more
    .raw         resb BUF_size      ; all bytes until a log takes them (tools)
    .carry       resb BUF_size      ; bytes not yet decoded
    .tail        resb BUF_size      ; the end of the decoded text
    .text        resb BUF_size      ; the last piece of it (user commands)
endstruc

; A command the user typed (`!command`, RPC bash). Zero it, then fill in the first five.
struc USHELL
    .arena       resq 1             ; ARENA*; lives until tool_shell_message's result is used
    .on_text     resq 1             ; (rdi = context, rsi, rdx = text) as output arrives
    .on_done     resq 1             ; (rdi = context) once, when it ended and all is read
    .ctx         resq 1
    .cwd         resb STR_size
    .pid         resq 1
    .fd          resq 1             ; -1 once closed
    .exited      resq 1
    .status      resq 1             ; wait status
    .cancel      resq 1             ; tool_shell_kill was called
    .last_at     resq 1             ; when it ended or last wrote after that
    .timer       resq 1
    .cap         resb CAP_size
endstruc

; A family of tools from another module (MCP, subagents, extensions, FreePi).
struc TOOLSET
    .list        resq 1             ; list(rdi = ARENA*) -> rax = array node of
                                    ; {name, description, parameters}, or negative
    .start       resq 1             ; start(rdi = TOOLCALL*) -> as tool_start
    .cancel      resq 1             ; cancel(rdi = handle)
    .foreign     resq 1             ; 1: tools of an extension; their names prove nothing
                                    ; about them, so the policy trusts none as read-only
endstruc

; One HTTP request through the system curl, for prov_curl. Zero it, then fill in.
struc CURL
    .arena       resq 1             ; ARENA* for the response header node
    .url         resb STR_size
    .headers     resq 1             ; BUF* of STR rows "Name: value", or 0
    .body        resb STR_size      ; sent as it is; over 32 KiB through a 0600 file
    .idle_ms     resq 1             ; longest silence, 0 = no limit
    .headers_ms  resq 1             ; longest wait for the response headers, 0 = no limit
    .total_ms    resq 1             ; longest request, 0 = no limit
    .on_head     resq 1             ; (rdi = context, esi = status, rdx = headers object,
                                    ;  rcx, r8 = reason), or 0
    .on_data     resq 1             ; (rdi = context, rsi, rdx = bytes) out eax = 1: enough
    .on_done     resq 1             ; (rdi = context, rsi = CURLRES*) exactly once, from
                                    ; the loop, never before prov_curl returns
    .ctx         resq 1
endstruc
struc CURLRES
    .result      resq 1             ; 0 the transfer ran, -E_CANCELLED, or -E_MSG
    .status      resq 1             ; HTTP status, 0 when no headers came
    .exit        resq 1             ; curl's exit code (128 + signal when killed)
    .received    resq 1             ; 1 when curl wrote anything
    .stopped     resq 1             ; 1 when on_data asked to stop
    .msg         resb STR_size      ; for -E_MSG
    .stderr      resb STR_size      ; trimmed, credentials in URLs hidden
endstruc

; ---- session (src/session.asm, wave 1) ----
API session_main                 ; in rdi = ARGS* already checked by args_check; opens the
                                    ; session and runs the chosen mode. out eax = exit code
API cfg_load                     ; in rdi = ARGS*, rsi, rdx = project folder. Reads
                                    ; settings, trust, models.json. out rax = 0 / -E_MSG
API cfg_settings                 ; out rax = merged settings, an object node (never 0)
API cfg_save                     ; in rdi, rsi = key, rdx = node or 0 to remove: change
                                    ; the global settings.json. out rax = 0 / error
API cfg_trusted                  ; out eax = 1 when project resources may be used
API cfg_models                   ; in rdi = ARENA*, esi = 1 for usable ones only.
                                    ; out rax = array node of model nodes
API cfg_model_find               ; in rdi, rsi = provider (0 = any), rdx, rcx = id or
                                    ; pattern. out rax = model node or 0
API cfg_models_error             ; out rax, rdx = why models.json was not used, or 0, 0
API cfg_api_notes                ; models hidden for an unknown api. in rdi = BUF*, rsi, rdx
                                    ; = text before each note
API cfg_model_level              ; out rax, rdx = level written with the chosen model or 0, 0
API cfg_provider_name            ; in rdi, rsi = id. out rax, rdx = name in models.json or 0, 0
API cfg_mode_problem             ; out rax = -E_MSG when a settings file may limit the tools
                                    ; but cannot be understood, else 0
API cfg_model_note               ; out rax, rdx = why a continued session has another model
                                    ; or 0, 0 (told in the terminal only)
API cfg_thinking_clamp           ; in rdi = model, rsi, rdx = level. out rax, rdx = nearest
API cfg_model_pick               ; in rdi = ARGS*: flags, session, default, then first
                                    ; usable. out rax = model node or -E_MSG, edx = 1 when
                                    ; the command line is wrong
API cfg_auth                     ; in rdi = model node, rsi = AUTH*, rdx = ARENA*.
                                    ; out rax = 0 / -E_MSG
API sess_open                    ; in rdi = ARGS*. out rax = 0 / -E_MSG; 1 = declined, stop
API sess_cwd                     ; out rax, rdx = folder of the session's project
API sess_leaf                    ; out rax = id node of the current leaf, or 0
API sess_damage                  ; out rax, rdx = note about unreadable lines, or 0, 0
API sess_fork_messages           ; in rdi = ARENA*. out rax = array of {entryId, text}
API sess_new                     ; start a fresh session; in rdi, rsi = parent file or 0.
                                    ; out rax = 0 / error
API sess_switch                  ; in rdi, rsi = path. out rax = 0 / error
API sess_fork                    ; in rdi, rsi = entry id. out rax = 0 / error; on success
                                    ; rdx, rcx = text of the message forked from
API sess_clone                   ; copy the current branch to a new file. out rax
API sess_header                  ; out rax = header node
API sess_id                      ; out rax, rdx = session id
API sess_file                    ; out rax, rdx = path; 0, 0 in memory
API sess_name                    ; out rax, rdx = display name; 0, 0 when unset
API sess_set_name                ; in rdi, rsi = name. out rax = 0 / error
API sess_entries                 ; out rax = array node of all entries
API sess_branch                  ; in rdi = ARENA*. out rax = array node from the root to
                                    ; the leaf (cloned)
API sess_context                 ; in rdi = ARENA*. out rax = array node of the messages
                                    ; the model sees (cloned; after compaction, edits)
API sess_append_message          ; in rdi = message node. out rax, rdx = entry id
API sess_append                  ; in rdi = entry node without id, parentId, timestamp.
                                    ; out rax, rdx = entry id
API sess_hold                    ; keep other Typos from writing into the open session. out
                                    ; rax = token, 0 = nothing to hold, -E_MSG = one is at work
API sess_unhold                  ; in rdi = &token, which is cleared
API sess_busy                    ; out eax = 1 while another Typo works in the session
API sess_busy_text               ; out rax = -E_MSG with the words for it
API sess_tree                    ; in rdi = ARENA*. out rax = array node for get_tree; it
                                    ; refers to the session's nodes: write it at once
API sess_navigate                ; in rdi, rsi = entry id. out rax = 0 / error
API sess_stats                   ; in rdi = ARENA*. out rax = node as get_session_stats
API sess_list                    ; in rdi = ARENA*, rsi = ARGS*, edx = 1 for all folders.
                                    ; out rax = array node, newest first

; ---- provider (src/provider.asm, wave 1) ----
API prov_start                   ; in rdi = PROVREQ*, kept until the last event.
                                    ; out rax = handle (> 0) / error; no event before return
API prov_message                 ; in rdi = handle. out rax = assistant message node
API prov_cancel                  ; in rdi = handle: the last event is an error with
                                    ; stopReason "aborted"
API prov_curl                    ; one HTTP request for any module. in rdi = CURL* (copied).
                                    ; out rax = handle / error
API prov_curl_cancel             ; in rdi = handle of prov_curl; .on_done still follows
API prov_usage                   ; in rdi = handle. out rax = the usage node so far (for
                                    ; message_update), valid until the next event
API prov_history                 ; Pi messages -> the chat-shaped history the adapters send
                                    ; (ids repaired, orphan results handled). in rdi = ARENA*,
                                    ; rsi = messages array, rdx = model node. out rax = array
; prov_start turns every failure into a final "error" event; it fails itself only when
; memory is gone. A "start" event comes once the server accepted the request; a request
; that fails earlier has none. A handle stays usable for prov_message until PROVREQ.arena
; is reset. A handle of prov2_start must begin with two qwords: the functions that
; prov_message and prov_cancel call (rdi = handle).

; ---- tools (src/tools.asm, wave 1) ----
API tool_definitions             ; in rdi = ARENA*, rsi = array of STR names, rdx = count.
                                    ; out rax = array node of {name, description, parameters}
API tool_nul                     ; may a program get this text? in rdi, rsi. out rax = 0, or
                                    ; -E_MSG when it holds a NUL
API tool_known                   ; in rdi, rsi = name. out eax = 1 for a built-in tool
API tool_bash_prepare            ; shell, script, environment and folder of a command:
                                    ; in rdi = TOOLCALL*, rsi, rdx = command, rcx = zeroed
                                    ; SPAWN*. out rax = 0 / -E_MSG
API tool_shell_run               ; start a user's command. in rdi = USHELL*, rsi, rdx =
                                    ; command. out rax = 0 / negative (.on_done never comes)
API tool_shell_kill              ; stop it; .on_done still follows. in rdi = USHELL*
API tool_shell_drop              ; stop it and forget it: no callback. in rdi = USHELL*
API tool_shell_message           ; after .on_done: in rdi = USHELL*, rsi, rdx = command, ecx =
                                    ; excludeFromContext or -1. out rax = the transcript's
                                    ; message, rdx = {output, truncated, ...}
API tool_start                   ; in rdi = TOOLCALL*. out rax = handle (> 0) while it
                                    ; runs, 0 when .done was already called, or an error
                                    ; before anything happened (.done is not called)
API tool_cancel                  ; in rdi = handle; .done still follows
API tool_preview                 ; in rdi = TOOLCALL*. out rax = node {diff, ...} of what
                                    ; an edit or write would change, for approval

; ---- agent (src/agent.asm, wave 1) ----
API agent_describe               ; print the --describe JSON. out eax = exit code
API agent_run_print              ; in rdi = ARGS* (text and json modes). out eax = code
API agent_run_rpc                ; in rdi = ARGS*. out eax = exit code
API agent_init                   ; in rdi = ARGS*, after sess_open. out rax = 0 / error
API agent_subscribe              ; in rdi = callback(rdi = context, rsi = event node),
                                    ; rsi = context. Events are those of json mode
API agent_prompt                 ; in rdi, rsi = text, rdx = array node of images or 0.
                                    ; Starts a run and returns. out rax = 0 / error
API agent_prompts                ; command-line prompts for the terminal. out rax = BUF* of
                                    ; STR rows, rdx = images of the first; -1 after an error
API agent_steer                  ; in as agent_prompt: a message for the running turn
API agent_follow_up              ; in as agent_prompt: a message for after the run
API agent_take_queue             ; in rdi = BUF*: take the queued texts, blank lines between
API agent_tell_cut_off           ; tell the model of a stopped or lost reply (terminal only)
API agent_abort                  ; stop the run; agent_end still follows
API agent_auto_compact           ; out eax = 1 when auto-compaction is on
API agent_busy                   ; out eax = 1 while a run is active
API agent_model                  ; out rax = current model node or 0
API agent_set_model              ; in rdi = model node. out rax = 0 / error
API agent_thinking               ; out rax, rdx = level
API agent_set_thinking           ; in rdi, rsi = level. out rax = 0 / error
API agent_state                  ; in rdi = ARENA*. out rax = node as RPC get_state
API agent_toolset_add            ; in rdi = TOOLSET*: more tools for the model
API agent_session_changed        ; the session was replaced: reload messages and prompt

; ---- tui (src/tui.asm, wave 1) ----
API tui_run                      ; in rdi = ARGS*. out eax = exit code
API tui_notice                   ; in rdi, rsi = text for the transcript
API tui_text_width               ; in rdi, rsi = UTF-8. out rax = terminal columns

; ---- policy (src/policy.asm, wave 2) ----
API policy_init                  ; in rdi = ARGS*. out rax = 0 / error
API policy_secret_cli            ; typo secret
API pol_secret_lookup            ; a vault secret. in rdi = ARENA*, rsi, rdx = name. out rax,
                                 ; rdx = value, or rax = 0
API policy_start                 ; in rdi = TOOLCALL*, rsi = begin, rdx = cancel, ecx = own.
                                 ; out rax = handle, or 0 when .done was called
API policy_cancel                ; in rdi = handle. out eax = 1 when policy_start's
; An event callback gets rdi = context, rsi = result node or 0; the function that takes one
; answers 0 when nothing listens (no callback) and 1 when it will come.
API pol_problems                 ; what is wrong with the rules, a line each. in rdi = BUF*
API pol_over_limit               ; may Typo not start a request on its own? out eax = 1
API pol_hides                    ; is a file kept from grep? in rdi, rsi = absolute path.
                                 ; out eax
API pol_serve_load               ; the rules for typo mcp serve. in rdi, rsi = folder, rdx,
                                 ; rcx = mode of the flag or 0. out rax, rdx = mode
API pol_serve_check              ; in rdi = TOOLCALL*. out rax = 0 allowed / -E_MSG
API pol_serve_swap               ; exchange the rules of the server and of its sessions
API pol_serve_text               ; append the state of the server's rules. in rdi = BUF*

; ---- context (src/context.asm, wave 2) ----
API ctx_compact                  ; in rdi, rsi = instructions or 0, rdx = callback(rdi =
                                    ; context, rsi = result node or 0), rcx = context
API ctx_due                      ; in rdi = usage node. out rax = 1 when it is time to
                                    ; compact, 0 not yet
API ctx_retry                    ; in rdi = failed message node, esi = attempt from 1.
                                    ; out rax = delay in ms, or negative: do not retry;
                                    ; rdx = how many tries this error gets
API ctx_init                     ; registers todo, goal and loop tools. out rax
API ctx_command                  ; /todo /goal /loop /context. in rdi, rsi = name, rdx,
                                    ; rcx = arguments, r8 = BUF* for the answer. out rax
; What the turn loop asks. A "callback" is (rdi = context, rsi = result node or 0) and comes
; from the event loop; a function that answers 1 will call it, one that answers 0 will not.
API ctx_fit                      ; in rdi = PROVREQ*: shorten long tool output, limit the
                                    ; reply to the context budget. out rax = 0 / -E_MSG
API ctx_threshold                ; after a run. in rdi = callback. out rax = 1 compacting
API ctx_before_turn              ; between two turns. in rdi = callback. out as above
API ctx_pre_prompt               ; before a new prompt. in rdi = callback. out as above
API ctx_overflowed               ; in rdi = reply. out rax = 1 overflow, 2 cut off, 0 no
API ctx_recover                  ; in edi = that, rsi = callback; a result: ask again
API ctx_omit_failed              ; take the failed reply out of the context before a retry
API ctx_before_settle            ; goal mode. out rax = follow-up custom message or 0
API ctx_goal_on, ctx_goal_stopped
API ctx_goal_hold                ; a Deny or the spending limit: no more follow-ups until
                                    ; the user's next message, which calls it with edi = 0
API ct_cancel_notice, ct_inject  ; custom messages the next request carries
API ci_arm                       ; a run settled: plan an idle compaction
API cw_start                     ; in rdi = PROVREQ*: plan a replay that keeps its cache warm
API cw_settled, cw_cancel
API ctx_busy, ctx_abort, ctx_error, ctx_session_changed

; ---- mcp (src/mcp.asm, wave 2) ----
API mcp_cli                      ; typo mcp
API mcp_init                     ; start configured servers. out rax = 0 / error
API mcp_tool_name                ; in rdi, rsi = name. out eax = 1 for tool_search and the
                                    ; resource tools
API mcp_section                  ; add the "mcp_servers" prompt section. in rdi = ARENA*,
                                    ; rsi = sections object

; ---- agents (src/agents.asm, wave 2) ----
API agents_init                  ; registers the subagent and bus tools. out rax
API agents_command               ; /tasks /workflow /shells /peers /agent /coordinator;
                                    ; as ctx_command
API agents_rpc                   ; list_subagents, abort_subagent, list_peers,
                                    ; send_bus_message, poll_bus_inbox. in rdi = ARENA*,
                                    ; rsi = command node. out rax = data node / error
API agents_workflow_cli          ; typo workflow
API agents_shell_bash            ; bash with background: true. in rdi = TOOLCALL*, rsi = args.
                                    ; out rax = result node / -E_MSG
API agents_known                 ; in rdi, rsi = name. out eax = 1 for a tool of this module

; ---- screens (src/screens.asm, wave 2) ----
API scr_markdown                 ; in rdi = BUF*, rsi, rdx = Markdown, ecx = columns:
                                    ; append styled lines. out rax = 0 / error
API scr_color                    ; in rdi, rsi = theme colour name. out rax, rdx = escape
                                    ; sequence
API scr_command                  ; slash commands with a screen; as ctx_command
API scr_complete                 ; in rdi = ARENA*, rsi, rdx = editor text, rcx = cursor.
                                    ; out rax = array node of suggestions
API scr_action                   ; in rdi, rsi = decoded key. out rax, rdx = action name
API scr_panel_cli                ; typo panel

; ---- freepi (src/freepi.asm, wave 3) ----
API freepi_init                  ; out rax = 0 / error
API freepi_choose                ; first start: free mode or own account. in rdi = ARGS*
API freepi_command               ; its slash commands; as ctx_command
API freepi_timp_cli              ; typo timp

; ---- signin (src/signin.asm, wave 3) ----
API signin_auth_cli              ; typo auth
API signin_logout_cli            ; typo logout
API signin_refresh               ; in rdi, rsi = provider, rdx = auth.json record node,
                                    ; rcx = ARENA*. out rax = usable record / error
API signin_command               ; /login /logout /provider; as ctx_command

; ---- providers2 (src/providers2.asm, wave 3) ----
API prov2_start                  ; for apis provider.asm does not know. as prov_start

; ---- acp (src/acp.asm, wave 3) ----
API acp_cli                      ; typo acp
API acp_run                      ; --mode acp. in rdi = ARGS*. out eax = exit code
API acp_harnesses_cli            ; typo harnesses
API acp_harness_start            ; run a turn in an external harness. as prov_start

; ---- media (src/media.asm, wave 3) ----
API media_cli                    ; typo preview
API media_image_block            ; in rdi = ARENA*, rsi, rdx = path, rcx = model node.
                                    ; out rax = {type: "image", ...}, 0 not an image, error
API media_command                ; /preview, paste image; as ctx_command

; ---- extensions (src/extensions.asm, wave 4) ----
API ext_cli                      ; typo extension
API ext_help                     ; in rdi = ARGS*: print the flags extensions add to
                                    ; --help. out rax = 0 / error
API ext_init                     ; start the host. in rdi = ARGS*. out rax = 0 / error
API ext_event                    ; in rdi = event node, rsi = callback, rdx = context; as
                                    ; pol_hides says for callbacks

; ---- packages (src/packages.asm, wave 4) ----
API pkg_cli                      ; typo install | remove | uninstall | list | update; the
                                    ; command name is the first argument
API pkg_config_cli               ; typo config
API pkg_skills                   ; in rdi = ARENA*, rsi = ARGS*. out rax = array node of
                                    ; {name, description, filePath, ...}
API pkg_prompts                  ; the same for prompt templates

; ---- automation (src/automation.asm, wave 4) ----
API auto_cron_cli                ; typo cron
API auto_trigger_cli             ; typo trigger
API auto_classify_cli            ; typo classify
API auto_command                 ; /remote /hive; as ctx_command

; ---- history (src/history.asm, wave 4) ----
API hist_export_cli              ; --export. in rdi = ARGS*. out eax = exit code
API hist_export                  ; in rdi, rsi = session file or 0 for the current one,
                                    ; rdx, rcx = output or 0. out rax, rdx = path / error
API hist_dream_cli               ; typo dream
API hist_journal_cli             ; typo journal
API hist_checkpoint              ; before a file changes. in rdi, rsi = path
API hist_command                 ; /undo /import /journal /dream; as ctx_command

; ---- stubs ----
%macro STUB 1                       ; a function that is not written yet
FUNC %1
    mov rax, -E_NOTIMPL
    ret
%endmacro
%macro STUB_CLI 2                   ; a command that is not written yet
FUNC %1
    sub rsp, 8
    %strcat %%text %2, " is not implemented in the assembly build yet"
    ERRLN %%text
    mov eax, 1
    add rsp, 8
    ret
%endmacro

%endif
