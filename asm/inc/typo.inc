; The one include every source file starts with: numbers, layouts, macros and the core
; functions. The comment above each function's definition describes it.
%ifndef TYPO_INC
%define TYPO_INC

%include "inc/syscalls.inc"
%include "inc/errors.inc"
%include "inc/structs.inc"
%include "inc/macros.inc"

; src/dense.asm: only the macros use it
API leave_all, str_eq_k, json_get_k, json_get_str_k, json_is_k, json_set_k, json_set_str_k
API json_set_i64_k, json_set_bool_k

; src/mem.asm
API arena_perm, arena_turn, arena_tmp
API mem_oom, mem_map, mem_unmap
API arena_alloc, arena_zalloc, arena_dup, arena_mark, arena_release, arena_reset, arena_free
API buf_reserve, buf_append, buf_byte, buf_fill, buf_z, buf_u64, buf_i64, buf_reset
API buf_free, buf_consume, buf_dup, buf_str, buf_fmt
API mem_copy, mem_move, mem_zero, mem_sort

; src/str.asm
API str_len, str_eq, str_eq_ci, str_cmp, str_starts, str_ends
API str_find_byte, str_rfind_byte, str_find, str_trim, str_trim_js, str_lower
API char_is_js_space, u64_text, u64_hex, str_to_u64, str_to_i64
API hex_encode, hex_value, hex_digits
API utf8_check, utf8_decode, utf8_encode, buf_char, utf8_lossy, utf8_count, utf8_floor
API path_base, path_dir, path_join, path_resolve, path_from_input

; src/num.asm
API num_parts, num_f64, str_to_f64, f64_parts
API buf_num, buf_f64, buf_f64_json, buf_f64_fixed

; src/err.asm
API g_err
API err_fmt, err_text, err_print, err_report, str_strip_controls

; src/sys.asm
API g_argc, g_argv, g_envp
API sys_read, sys_write, sys_write_all, sys_poll1, out_write, out_line, fd_read_all
API sys_open, sys_close, file_open_read, file_read, file_stat, file_lstat, file_kind
API file_exists, path_canonical, file_readlink, file_write_atomic, file_create
API file_append, file_temp, file_unlink, file_chmod, file_access, file_rename
API file_symlink, file_link, file_lock, dir_make, dir_make_all, dir_remove, dir_list
API str_order, sys_chdir, sys_cwd, sys_isatty, sys_term_size, sys_random
API env_get, env_home, env_agent_dir
API time_now_ms, time_mono_ms, time_sleep_ms, time_civil, time_from_civil, time_iso
API uuid_v4, uuid_v7, exit_add, sys_exit

; src/json.asm
API json_err_pos, json_err_line, json_err_col, json_err_char
API json_parse, json_parse_copy, json_parse_file, json_err_text
API json_get, json_path, json_at, json_len, json_first, json_type, json_str
API json_get_str, json_is, json_bool, json_i64, json_f64, json_eq
API json_new_null, json_new_arr, json_new_obj, json_new_bool, json_new_str
API json_new_str_copy, json_new_num, json_new_i64, json_new_f64
API json_push, json_set, json_set_str, json_set_i64, json_set_bool, json_set_f64
API json_remove, json_clone, json_write, json_write_pretty, json_write_str

; src/proc.asm
API proc_child_env, proc_env_add, proc_env_set, proc_which, proc_spawn
API proc_list, proc_unlist, proc_end_listed, proc_kill, proc_kill_group
API proc_try_wait, proc_wait, proc_exit_code, proc_capture

; src/loop.asm
API loop_fd_add, loop_fd_mod, loop_fd_del, loop_timer_add, loop_timer_del
API loop_child_add, loop_child_del, loop_signal_add, loop_signal_del, loop_defer
API loop_stop, loop_run, loop_run_until, loop_once

; src/args.asm
API g_args
API args_parse, args_check, args_check_id, args_interactive
API args_permission_mode, args_unknown_flags, args_spend_limit

; src/main.asm
API main_dispatch, main_run, guide_cli
API help_text, typo_version, typo_version_len

%include "src/hooks.inc"
%endif
