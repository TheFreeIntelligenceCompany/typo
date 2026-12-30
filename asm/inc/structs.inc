; Structure layouts shared between files.
%ifndef STRUCTS_INC
%define STRUCTS_INC

; Bump arena. All zero is a valid empty arena, so `resb ARENA_size` is enough.
struc ARENA
    .chunk  resq 1          ; newest chunk, or 0
endstruc

; Growable buffer. All zero is a valid empty buffer.
struc BUF
    .ptr    resq 1
    .len    resq 1
    .cap    resq 1
endstruc

; Pointer + length pair; argument vectors are arrays of these.
struc STR
    .ptr    resq 1
    .len    resq 1
endstruc

; One row of dir_list.
struc DIRENT
    .ptr    resq 1          ; name, NUL-terminated
    .len    resq 1
    .type   resq 1          ; DT_DIR, DT_REG, DT_LNK, ... or DT_UNKNOWN
endstruc
DT_UNKNOWN equ 0
DT_FIFO equ 1
DT_CHR  equ 2
DT_DIR  equ 4
DT_BLK  equ 6
DT_REG  equ 8
DT_LNK  equ 10
DT_SOCK equ 12

; struct stat of x86-64
struc STAT
    .dev        resq 1
    .ino        resq 1
    .nlink      resq 1
    .mode       resd 1
    .uid        resd 1
    .gid        resd 1
    .pad0       resd 1
    .rdev       resq 1
    .size       resq 1
    .blksize    resq 1
    .blocks     resq 1
    .atime      resq 1
    .atime_ns   resq 1
    .mtime      resq 1
    .mtime_ns   resq 1
    .ctime      resq 1
    .ctime_ns   resq 1
    .unused     resq 3
endstruc
S_IFMT  equ 0o170000
S_IFDIR equ 0o040000
S_IFREG equ 0o100000
S_IFLNK equ 0o120000
S_IFIFO equ 0o010000
S_IFCHR equ 0o020000

; Calendar date from time_civil, all qwords. weekday: 0 = Sunday.
struc CIVIL
    .year    resq 1
    .month   resq 1
    .day     resq 1
    .hour    resq 1
    .minute  resq 1
    .second  resq 1
    .ms      resq 1
    .weekday resq 1
endstruc

; JSON node. Read it through the json_* functions, or directly for iteration:
;   mov rbx, [node + JN.ptr]      first child of an array or object
;   mov rbx, [rbx + JN.next]      next sibling, 0 at the end
struc JN
    .type   resb 1          ; JT_*
    .flag   resb 1          ; the value of a JT_BOOL
    .pad    resw 1
    .hash   resd 1          ; hash of the key
    .ptr    resq 1          ; text of a string (unescaped) or number; first child
    .len    resq 1          ; bytes of text; number of children
    .next   resq 1          ; next sibling
    .key    resq 1          ; member name (unescaped), 0 outside objects
    .klen   resq 1
    .tail   resq 1          ; last child
    .tab    resq 1          ; hash table of a large object, or 0
endstruc
JT_NULL equ 0
JT_BOOL equ 1
JT_NUM  equ 2
JT_STR  equ 3
JT_ARR  equ 4
JT_OBJ  equ 5
JSON_MAX_DEPTH equ 512      ; nesting accepted by json_parse, as in the Rust version
JSON_MAX_WRITE equ 2048     ; nesting accepted by json_write

; What to start, for proc_spawn. Zero it, then fill in what you need.
struc SPAWN
    .path   resq 1          ; NUL-terminated program path; 0 = look argv[0] up in PATH
    .argv   resq 1          ; NULL-ended array of NUL-terminated strings
    .envp   resq 1          ; NULL-ended array; 0 = proc_child_env
    .cwd    resq 1          ; NUL-terminated folder; 0 = inherit
    .flags  resq 1          ; SP_*
    .in     resq 1          ; fd for stdin  (used unless SP_PIPE_IN or SP_NULL_IN)
    .out    resq 1          ; fd for stdout (used unless SP_PIPE_OUT); 0 = ours
    .err    resq 1          ; fd for stderr (unless SP_PIPE_ERR, SP_MERGE_ERR); 0 = ours
    .extra  resq 1          ; pointer to pairs of qwords {child fd >= 3, own fd}
    .nextra resq 1          ; number of pairs
    ; results
    .pid    resq 1
    .in_fd  resq 1          ; our end of each pipe asked for, close-on-exec; else -1
    .out_fd resq 1
    .err_fd resq 1
endstruc
SP_PIPE_IN   equ 1          ; make a pipe; the write end is returned in .in_fd
SP_PIPE_OUT  equ 2
SP_PIPE_ERR  equ 4
SP_MERGE_ERR equ 8          ; stderr goes where stdout goes
SP_NULL_IN   equ 16         ; stdin is /dev/null
SP_GROUP     equ 32         ; new process group led by the child
SP_SESSION   equ 64         ; new session led by the child (setsid)
SP_LISTED    equ 128        ; end the child's process group when typo exits
SP_NONBLOCK  equ 256        ; our pipe ends are O_NONBLOCK

; Input and result of proc_capture. Zero it, then fill in what you need.
struc CAPTURE
    .argv    resq 1
    .envp    resq 1
    .cwd     resq 1
    .in      resq 1         ; text for stdin
    .in_len  resq 1
    .out     resq 1         ; BUF* for stdout, or 0 to discard it
    .err     resq 1         ; BUF* for stderr, or 0 to discard it
    .max     resq 1         ; most bytes kept of each; 0 = 16 MiB
    .timeout resq 1         ; milliseconds; 0 = none
    ; results
    .status  resq 1         ; wait status
    .over    resq 1         ; 1 when stdout held more than .max bytes
endstruc

; Parsed command line, filled by args_parse (src/args.asm). Text fields are STR and are
; unset when .ptr is 0; an empty argument has a non-zero pointer and length 0. Lists are
; BUF of STR rows: count = len / STR_size.
struc ARGS
    .help                resb 1
    .version             resb 1
    .describe            resb 1
    .continue_session    resb 1
    .resume              resb 1
    .no_session          resb 1
    .no_tools            resb 1
    .no_builtin_tools    resb 1
    .no_extensions       resb 1
    .no_skills           resb 1
    .no_prompt_templates resb 1
    .no_themes           resb 1
    .no_context_files    resb 1
    .subagents           resb 1
    .no_subagents        resb 1
    .peer_bus            resb 1
    .freehand            resb 1
    .allow_self_exec     resb 1
    .verbose             resb 1
    .offline             resb 1
    .print               resb 1
    .device_login        resb 1
    .timp                resb 1
    .tool_allowlist      resb 1      ; --tools was given
    .has_max_depth       resb 1      ; .max_subagent_depth is set
    .trust               resb 1      ; 0 unset, 1 --approve, 2 --no-approve
    .list_models         resb 1      ; --list-models; .list_query may be unset
    .fresh               resb 1      ; --new
    alignb 8
    .max_subagent_depth  resq 1
    .import_source       resb STR_size  ; empty text opens the chooser
    .coordinator         resb STR_size
    .agent               resb STR_size
    .service_tier        resb STR_size
    .hot_reload_policy   resb STR_size
    .spend_limit         resb STR_size
    .permission_mode     resb STR_size
    .reload_handoff      resb STR_size
    .provider            resb STR_size
    .model               resb STR_size
    .api_key             resb STR_size
    .system_prompt       resb STR_size
    .session             resb STR_size
    .session_id          resb STR_size
    .fork                resb STR_size
    .session_dir         resb STR_size
    .export              resb STR_size
    .mode                resb STR_size
    .tui_mode            resb STR_size
    .use_theme           resb STR_size
    .name                resb STR_size
    .thinking            resb STR_size
    .redeem              resb STR_size
    .referral_code       resb STR_size
    .signup_src          resb STR_size
    .list_query          resb STR_size
    .append_system_prompt resb BUF_size
    .extension           resb BUF_size
    .skill               resb BUF_size
    .prompt_template     resb BUF_size
    .theme               resb BUF_size
    .models              resb BUF_size
    .tools               resb BUF_size
    .exclude_tools       resb BUF_size
    .messages            resb BUF_size
    .file_args           resb BUF_size
    .unknown_flags       resb BUF_size  ; rows of two STR: name, value (ptr 0 = none)
    .diagnostics         resb BUF_size  ; rows of ARGDIAG in argument order
    .errors              resq 1         ; number of rows that are errors
    .raw                 resq 1         ; STR array of the arguments as given
    .raw_count           resq 1
endstruc
struc ARGDIAG
    .is_error resq 1
    .text     resb STR_size
endstruc

%endif
