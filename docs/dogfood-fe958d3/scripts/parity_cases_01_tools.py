"""Round 1: built-in tool edges and malformed tool calls."""
import base64
import os

T = ("-t", "read,bash,edit,write,ls")
PNG = base64.b64decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==")
CASES = []


def add(name, calls=None, **kw):
    kw.setdefault("args", T)
    CASES.append(Case(name, calls=calls, **kw))


def one(name, tool, arguments, **kw):
    add(name, [[tool, arguments]], **kw)


lines = "".join(f"line {n}\n" for n in range(1, 21))
# read
one("read_missing", "read", {"path": "nope.txt"})
one("read_directory", "read", {"path": "d"}, files={"d/a": "x"})
one("read_offset_past_end", "read", {"path": "f", "offset": 100}, files={"f": lines})
one("read_offset_zero", "read", {"path": "f", "offset": 0, "limit": 2}, files={"f": lines})
one("read_offset_negative", "read", {"path": "f", "offset": -5, "limit": 2}, files={"f": lines})
one("read_limit_zero", "read", {"path": "f", "limit": 0}, files={"f": lines})
one("read_limit_negative", "read", {"path": "f", "limit": -1}, files={"f": lines})
one("read_fractional", "read", {"path": "f", "offset": 2.7, "limit": 1.5}, files={"f": lines})
one("read_empty", "read", {"path": "f"}, files={"f": ""})
one("read_only_newline", "read", {"path": "f"}, files={"f": "\n"})
one("read_no_final_newline", "read", {"path": "f", "offset": 2}, files={"f": "a\nb"})
one("read_nul_bytes", "read", {"path": "f"}, files={"f": b"a\x00b\x00c\n"})
one("read_invalid_utf8", "read", {"path": "f"}, files={"f": b"ok \xff\xfe\xc3 end\n"})
one("read_crlf", "read", {"path": "f"}, files={"f": "a\r\nb\r\n"})
one("read_lone_cr", "read", {"path": "f", "limit": 1}, files={"f": "a\rb\rc"})
one("read_bom", "read", {"path": "f"}, files={"f": b"\xef\xbb\xbfhello\n"})
one("read_giant_first_line", "read", {"path": "f"}, files={"f": "x" * 70000 + "\nsecond\n"})
one("read_giant_later_line", "read", {"path": "f"}, files={"f": "first\n" + "y" * 70000 + "\nthird\n"})
one("read_over_line_limit", "read", {"path": "f"}, files={"f": "".join(f"{n}\n" for n in range(2500))})
one("read_over_byte_limit", "read", {"path": "f"}, files={"f": ("z" * 99 + "\n") * 800})
one("read_multibyte_at_limit", "read", {"path": "f"}, files={"f": ("é€😀" * 20 + "\n") * 700})
one("read_at_prefix", "read", {"path": "@f"}, files={"f": "via-at"})
one("read_tilde", "read", {"path": "~/missing-in-home"})
one("read_symlink", "read", {"path": "link"}, files={"real": "through-link"},
    setup=lambda p: os.symlink("real", p / "link"))
one("read_dangling_symlink", "read", {"path": "link"}, setup=lambda p: os.symlink("gone", p / "link"))
one("read_symlink_loop", "read", {"path": "a"},
    setup=lambda p: (os.symlink("b", p / "a"), os.symlink("a", p / "b")))
one("read_no_permission", "read", {"path": "f"}, files={"f": "secret"}, setup=lambda p: os.chmod(p / "f", 0))
one("read_png_named_txt", "read", {"path": "pic.txt"}, files={"pic.txt": PNG})
one("read_text_named_png", "read", {"path": "fake.png"}, files={"fake.png": "just text"})
one("read_truncated_png", "read", {"path": "cut.png"}, files={"cut.png": PNG[:20]})
one("read_narrow_nbsp_name", "read", {"path": "shot 10.00 AM.txt"},
    files={"shot 10.00 AM.txt": "screenshot-name"})
one("read_nfd_name", "read", {"path": "café.txt"}, files={"café.txt": "nfd"})
one("read_curly_quote_name", "read", {"path": "it's.txt"}, files={"it’s.txt": "curly"})
one("read_path_spaces", "read", {"path": "  f  "}, files={"f": "trimmed?"})
one("read_empty_path", "read", {"path": ""})

# write
one("write_nested", "write", {"path": "a/b/c/d.txt", "content": "deep"})
one("write_over_directory", "write", {"path": "d", "content": "x"}, files={"d/a": "x"})
one("write_under_file", "write", {"path": "f/child", "content": "x"}, files={"f": "x"})
one("write_empty_content", "write", {"path": "f", "content": ""})
one("write_readonly_file", "write", {"path": "f", "content": "new"}, files={"f": "old"},
    setup=lambda p: os.chmod(p / "f", 0o444))
one("write_keeps_mode", "write", {"path": "f", "content": "new"}, files={"f": "old"},
    setup=lambda p: os.chmod(p / "f", 0o751))
one("write_through_symlink", "write", {"path": "link", "content": "new"}, files={"real": "old"},
    setup=lambda p: os.symlink("real", p / "link"))
one("write_empty_path", "write", {"path": "", "content": "x"})
one("write_unicode_content", "write", {"path": "f", "content": "é€😀\u0000tail"})
one("write_trailing_slash", "write", {"path": "newdir/", "content": "x"})


# edit
def edit(name, content, edits, **kw):
    one(name, "edit", {"path": "f", "edits": edits}, files={"f": content}, **kw)


edit("edit_not_found", "alpha\n", [{"oldText": "beta", "newText": "x"}])
edit("edit_duplicate", "a\na\na\n", [{"oldText": "a", "newText": "b"}])
edit("edit_overlap", "abcdef\n", [{"oldText": "abcd", "newText": "1"}, {"oldText": "cdef", "newText": "2"}])
edit("edit_adjacent", "abcdef\n", [{"oldText": "abc", "newText": "1"}, {"oldText": "def", "newText": "2"}])
edit("edit_empty_old", "alpha\n", [{"oldText": "", "newText": "x"}])
edit("edit_identical", "alpha\n", [{"oldText": "alpha", "newText": "alpha"}])
edit("edit_delete_all", "alpha", [{"oldText": "alpha", "newText": ""}])
edit("edit_no_edits", "alpha\n", [])
edit("edit_one_good_one_bad", "alpha\nbeta\n", [{"oldText": "alpha", "newText": "A"}, {"oldText": "zzz", "newText": "Z"}])
edit("edit_depends_on_earlier", "alpha\n", [{"oldText": "alpha", "newText": "beta"}, {"oldText": "beta", "newText": "gamma"}])
edit("edit_fuzzy_trailing_space", "alpha   \nbeta\t\ngamma\n", [{"oldText": "alpha\nbeta\n", "newText": "done\n"}])
edit("edit_fuzzy_smart_quotes", "say “hello” and ‘bye’\n", [{"oldText": 'say "hello" and \'bye\'', "newText": "said"}])
edit("edit_fuzzy_dashes", "a – b — c\n", [{"oldText": "a - b - c", "newText": "dashes"}])
edit("edit_fuzzy_nbsp", "a b c\n", [{"oldText": "a b c", "newText": "spaces"}])
edit("edit_fuzzy_nfc", "café ﬁne\n", [{"oldText": "café fine", "newText": "nfkc"}])
edit("edit_fuzzy_ambiguous", "x = 1 \nx = 1\t\n", [{"oldText": "x = 1\n", "newText": "y\n"}])
edit("edit_fuzzy_keeps_other_lines", "keep “quotes”   \ntarget  \nend — here\n", [{"oldText": "target\n", "newText": "hit\n"}])
edit("edit_crlf_multi", "a\r\nb\r\nc\r\n", [{"oldText": "a\nb", "newText": "1\n2"}])
edit("edit_mixed_endings", "a\r\nb\nc\r\n", [{"oldText": "b\nc", "newText": "B\nC"}])
edit("edit_old_has_crlf", "a\nb\n", [{"oldText": "a\r\nb", "newText": "z"}])
edit("edit_bom_match_start", "﻿alpha\n", [{"oldText": "alpha", "newText": "beta"}])
edit("edit_no_final_newline", "alpha", [{"oldText": "alpha", "newText": "beta\n"}])
edit("edit_leading_indent_differs", "    deep()\n", [{"oldText": "\tdeep()", "newText": "x"}])
edit("edit_large_diff", "".join(f"{n}\n" for n in range(400)), [{"oldText": "\n200\n", "newText": "\nTWO\n"}])
one("edit_missing_file", "edit", {"path": "gone", "edits": [{"oldText": "a", "newText": "b"}]})
one("edit_directory", "edit", {"path": "d", "edits": [{"oldText": "a", "newText": "b"}]}, files={"d/a": "x"})
one("edit_readonly", "edit", {"path": "f", "edits": [{"oldText": "a", "newText": "b"}]}, files={"f": "a"},
    setup=lambda p: os.chmod(p / "f", 0o444))
one("edit_legacy_shape", "edit", {"path": "f", "oldText": "alpha", "newText": "beta"}, files={"f": "alpha"})
one("edit_edits_as_string", "edit", {"path": "f", "edits": '[{"oldText":"alpha","newText":"beta"}]'}, files={"f": "alpha"})
one("edit_edits_single_object", "edit", {"path": "f", "edits": {"oldText": "alpha", "newText": "beta"}}, files={"f": "alpha"})
one("edit_edits_string_invalid_items", "edit", {"path": "f", "edits": "[1]"}, files={"f": "alpha"})
one("edit_edits_string_garbage", "edit", {"path": "f", "edits": "not json"}, files={"f": "alpha"})
one("edit_edits_empty_string", "edit", {"path": "f", "edits": ""}, files={"f": "alpha"})
one("edit_edits_number", "edit", {"path": "f", "edits": 7}, files={"f": "alpha"})
one("edit_legacy_plus_array", "edit",
    {"path": "f", "edits": [{"oldText": "alpha", "newText": "A"}],
     "oldText": "beta", "newText": "B"}, files={"f": "alpha\nbeta\n"})
one("edit_invalid_utf8", "edit", {"path": "f", "edits": [{"oldText": "ok", "newText": "OK"}]}, files={"f": b"ok \xff\xfe\n"})
add("edit_two_calls_same_file", [["edit", {"path": "f", "edits": [{"oldText": "a", "newText": "A"}]}],
                                 ["edit", {"path": "f", "edits": [{"oldText": "b", "newText": "B"}]}]], files={"f": "a b"})


# bash
def sh(name, command, **extra):
    one(name, "bash", dict({"command": command}, **extra.pop("params", {})), **extra)


sh("bash_nonzero", "echo out; echo err >&2; exit 3")
sh("bash_silent", "true")
sh("bash_silent_failure", "false")
sh("bash_not_found", "definitely-not-a-command")
sh("bash_syntax_error", "if then")
sh("bash_signal", "kill -TERM $$")
sh("bash_sigkill", "echo before; kill -KILL $$")
sh("bash_invalid_utf8", "printf 'a\\377\\376b\\n'")
sh("bash_split_utf8", "printf '\\342'; sleep 0.2; printf '\\202\\254\\n'")
sh("bash_nul", "printf 'a\\0b\\n'")
sh("bash_carriage_returns", "printf '10%%\\r50%%\\r100%%\\ndone\\r\\n'")
sh("bash_ansi", "printf '\\033[31mred\\033[0m \\033]0;title\\007 \\033[2Kx\\n'")
sh("bash_control_chars", "printf 'a\\001b\\010c\\013d\\177e\\n'")
sh("bash_private_use", "printf '\\357\\277\\271 \\356\\200\\200\\n'")
sh("bash_many_lines", "seq 1 5000")
sh("bash_exact_line_limit", "seq 1 2000")
sh("bash_one_over_line_limit", "seq 1 2001")
sh("bash_long_single_line", "head -c 120000 /dev/zero | tr '\\0' q")
sh("bash_byte_limit_multibyte", "for i in $(seq 1 900); do printf '€%.0s' $(seq 1 40); echo; done")
sh("bash_big_then_fail", "seq 1 5000; exit 7")
sh("bash_timeout", "echo start; sleep 20", params={"timeout": 1})
sh("bash_timeout_zero", "echo z", params={"timeout": 0})
sh("bash_timeout_negative", "echo n", params={"timeout": -1})
sh("bash_timeout_fraction", "sleep 2; echo late", params={"timeout": 0.5})
sh("bash_background_holds_pipe", "(sleep 4; echo late) & echo now", timeout=30)
sh("bash_detached_background", "(sleep 4 >/dev/null 2>&1 &) ; echo now")
sh("bash_reads_stdin", "cat; echo after-cat", timeout=30)
sh("bash_cwd_removed", "cd .. && rm -rf project && echo gone")
sh("bash_no_trailing_newline", "printf nonewline")
sh("bash_blank_lines", "printf '\\n\\n\\nx\\n\\n\\n'")
sh("bash_env_markers", "env | grep -E '^(PI_|AI_AGENT)' | grep -vE 'SESSION_ID|AGENT_DIR' | sort")
sh("bash_empty_command", "")
add("bash_parallel_order", [["bash", {"command": "sleep 0.4; echo slow"}], ["bash", {"command": "echo fast"}]])

# ls
one("ls_missing", "ls", {"path": "nope"})
one("ls_file", "ls", {"path": "f"}, files={"f": "x"})
one("ls_empty", "ls", {})
one("ls_mixed_case", "ls", {}, files={"b": "", "A": "", "a2": "", "a10": "", ".hidden": "", "_x": "", "dir/f": "", "Z/f": ""})
one("ls_unicode_order", "ls", {}, files={"é": "", "e": "", "z": "", "É2": "", "ß": "", "10": "", "9": ""})
one("ls_limit", "ls", {"limit": 2}, files={"a": "", "b": "", "c": ""})
one("ls_limit_zero", "ls", {"limit": 0}, files={"a": "", "b": ""})
one("ls_symlinks", "ls", {}, files={"d/f": "x"},
    setup=lambda p: (os.symlink("d", p / "to-dir"), os.symlink("none", p / "dangling")))
one("ls_many", "ls", {}, files={f"n{n:04}": "" for n in range(600)})


# malformed calls
def raw(name, tool, text, **kw):
    kw.setdefault("args", T)
    CASES.append(Case(name, raw=[[tool, text]], files={"f": lines}, **kw))


raw("args_invalid_json", "read", "{\"path\": \"f\"")
raw("args_empty_string", "read", "")
raw("args_array", "read", "[\"f\"]")
raw("args_string", "read", "\"f\"")
raw("args_null", "read", "null")
raw("args_missing_required", "read", "{}")
raw("args_null_required", "read", "{\"path\": null}")
raw("args_number_as_string", "read", "{\"path\": \"f\", \"offset\": \"3\", \"limit\": \"2\"}")
raw("args_number_as_junk", "read", "{\"path\": \"f\", \"offset\": \"three\"}")
raw("args_path_number", "read", "{\"path\": 42}")
raw("args_path_bool", "read", "{\"path\": true}")
raw("args_path_object", "read", "{\"path\": {}}")
raw("args_extra_field", "read", "{\"path\": \"f\", \"limit\": 1, \"surprise\": 1}")
raw("args_optional_null", "read", "{\"path\": \"f\", \"offset\": null, \"limit\": 1}")
raw("args_trailing_comma", "read", "{\"path\": \"f\", \"limit\": 1,}")
raw("args_raw_newline_in_string", "write", "{\"path\": \"o\", \"content\": \"a\nb\"}")
raw("args_bad_escape", "write", "{\"path\": \"o\", \"content\": \"a\\qb\"}")
raw("args_lone_surrogate", "write", "{\"path\": \"o\", \"content\": \"a\\ud800b\"}")
raw("args_duplicate_key", "read", "{\"path\": \"gone\", \"path\": \"f\", \"limit\": 1}")
raw("args_huge_number", "read", "{\"path\": \"f\", \"limit\": 1e400}")
raw("args_unknown_tool", "teleport", "{}")
raw("args_case_tool_name", "Read", "{\"path\": \"f\"}")
raw("args_empty_tool_name", "", "{}")
raw("args_write_missing_content", "write", "{\"path\": \"o\"}")
raw("args_bash_array_command", "bash", "{\"command\": [\"echo\", \"x\"]}")
raw("args_inactive_tool", "grep", "{\"pattern\": \"line\"}")
