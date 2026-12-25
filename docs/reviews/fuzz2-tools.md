# Second fuzz and review round: tools (0.1.41)

Branch `claude/fuzz2-tools`, from `origin/main` at `9a4e1bb3`. Four agents fuzzed and read one area each, and a separate agent per area tried to disprove its findings. Generated input went only to Typo's own functions and binary. No model provider or key was used.

## What was fuzzed

| Area | Inputs run |
| --- | --- |
| `edit::apply`, line endings and patches, against an independent reference | 1,500,000 random files with 1-3 edits; 1,000,000 perturbed `oldText` for fuzzy matching |
| freehand transcript adoption and rollback | 30,000 corrupted transcripts |
| `typo mcp serve` edit and write | about 40 hand-made cases (parallel edits, BOM, CR, invalid UTF-8, UTF-16, FIFO, links, odd names, 5 MB line, held lock) |
| image reading | 1,500,000 mutated PNG, JPEG, GIF, WebP and BMP files, plus crafted large and thin ones |
| read offsets and limits | 3,000 random files, 50,795 pages |
| grep against a reference, `.gitignore` against git | 3,000 files; 6,000 patterns |
| streamed tool arguments | 20,000 argument strings, 1,022,732 truncations, 16,337 with one escape removed |
| Code Mode with the real Node and QuickJS worker | 1,500 random programs and about 50 targeted ones |
| argument coercion, strict schema, deferred tool search | 100,000 schema and value pairs |
| wrapping | 200,000 texts at widths 1-40 |
| Markdown render | 40,000 sources, 457,236 renders |
| LaTeX render | 300,000 inputs |
| `StdinBuffer` chunking | 1,000,000 key and paste sequences |

The last round's changes to `unicode.rs`, `markdown.rs`, `latex.rs`, `editor.rs`, `editor_viewport.rs` and `session_picker.rs` were read.

## Fixed

Each has a regression test. All 17 new tests failed when run against the original code with only the tests added.

| # | Trigger and fault | Fix | Test |
| --- | --- | --- | --- |
| 1 | `oldText` ending in a line break plus indentation the file does not have (spaces for a tab, say) matched fuzzily; `newText`'s indentation was added to the line's own, and success was reported | the next line must start with that indentation unless it is blank (a departure from Pi) | `edit::indentation_ending_old_text_is_not_dropped` |
| 2 | whitespace-only `oldText` absent from a file of up to 2 characters inserted `newText` at the start | matched only as written | `edit::whitespace_that_is_not_in_the_file_is_not_found` |
| 3 | `edit`/`write` on a file locked by another process blocked for ever, past cancel | wait ends on cancel or after 30 s | `edit::a_file_another_program_has_locked_can_be_cancelled` |
| 4 | a 59 KB PNG claiming 22000x22000 used 2.6 GB, and aborted the program under a memory limit | refused above 128 megapixels from the header | `image::a_small_file_claiming_a_huge_image_is_not_decoded` |
| 5 | a 5000x1 image was refused as too large to resize | scaled side is at least 1 | `image::a_very_thin_image_is_scaled_to_one_pixel_high` |
| 6 | with `images.autoResize` off, a truncated image was sent to the model | decoded first | `image::a_damaged_image_is_not_sent_when_resizing_is_off` |
| 7 | grep with context printed garbage for a UTF-16 file | context lines decoded by byte order mark | `search::grep_context_reads_utf16_the_way_ripgrep_does` |
| 8 | one unreadable folder made grep drop every match and return only the error | matches returned with a note | `search::grep_keeps_its_matches_when_one_folder_cannot_be_read` |
| 9 | `build**` in a resource folder's `.gitignore` was silently dropped | stars beside text read as one star | `ignore::stars_beside_other_characters_still_ignore` |
| 10 | arguments with an unescaped quote before `}` (`"print("}")…`) passed the cut-off guard, so half a file was written or half a command run | a quote left after the value counts as cut off | `stream_json::arguments_that_break_off_are_told_from_whole_ones` |
| 11 | Code Mode: calls not awaited were cancelled, and failed edits went unseen, under "Script completed" | the output names them | `codemode::calls_the_script_did_not_see_the_end_of_are_named` |
| 12 | a `write` cancelled just after creating its file left it empty | a newly created file is written through | `tools::a_cancelled_write_never_leaves_a_new_file_empty` |
| 13 | many model-catalog lookups at once held every reply in host memory (1.9 GB at 400) | answered one at a time | `codemode::catalog_lookups_made_at_once_are_not_all_held_at_once` |
| 14 | math after a URL showed as source in Chinese text and before `\)` (from last round) | URLs end at CJK sentence punctuation and may end on a delimiter | `markdown::a_url_does_not_swallow_the_formula_after_it` |
| 15 | many URLs without spaces took quadratic time (from last round) | URLs inside the previous one are skipped | `markdown::many_urls_in_one_word_are_measured_once` |
| 16 | a 4,000-character matrix cell with 4,000 rows rendered 16 MB | padded size capped | `latex::a_wide_cell_and_many_rows_are_not_padded_to_megabytes` |
| 17 | quotes nested with lists ran one column past the window | indent takes what is left | `markdown::quotes_and_lists_together_stay_inside_the_window` |

## Found and left

| Finding | Why |
| --- | --- |
| `ls` with `limit` 0 or -1 says "(empty directory)" | a test pins it as Pi's behaviour (the refuter had upheld it) |
| `null` for a required string becomes the text `"null"` in `write` and `edit` | the vendored Pi validator does the same; changing it is an owner decision |
| `write` creates a new file where only `read`'s apostrophe fallback would find the old one | Pi parity, documented for `read` only |
| a 20,000-character `oldText` in 10 MB of one letter takes over 30 s, uncancellable | needs that artificial input; realistic repeats take under 1 s |
| fuzzy offset drift with a ligature, halfwidth voiced mark and combining accent together | not text a file would contain; the mapping flaw remains in `edit::first_segment` |

A failed `bash` or extension call that a Code Mode script did not await is still not named in the output; only `edit` and `write` are.

## Test results

`cargo test --locked --no-fail-fast` was run on this branch and on `origin/main` in the same container; both ran all 57 test binaries. No test fails on the branch that does not also fail on `main`. The branch has 137 failing tests and `main` 140; the three that failed only on `main` (two `native_*` tests and `skills_match_reference_expectations`) were not examined. The branch run was made after the last code change.

So the suite does not pass here, and these failures verify nothing about the fixes:

- Extension tests need Node.js 24; this container has 22.
- The tests run as root and `fd` is not installed, which accounts for some of the four failing library tests.
- Many tests in `tests/events.rs` stop with "Expected HTTP response status" from their stand-in `curl` scripts, on `main` too. They include tests of edit, grep and cut-off tool calls. For edit with BOM and CRLF, a failed edit batch, and grep errors, the behaviour was checked through `typo mcp serve` instead.
- The other failures were not examined.

## Not covered

- `find`: `fd` is not installed here, so it was neither run nor fuzzed. Reading suggests names with leading or trailing spaces are trimmed (`src/search.rs`), not reproduced.
- Anything that needs a model: the TUI driving tools, freehand inside a live turn, `models.classify` and image generation end to end. Finding 10 was run against the parser, not a provider.
- Read-only files and permission errors (the container runs as root), full disk and size limits.
- MCP and extension tools as nested calls, permission prompts and hooks during them.
- `media_file.rs` was read in part only; editor key loops, `editor_layout` and completion were not fuzzed again.
- Windows, macOS, PowerShell.
- No fuzz loop was kept in the tests.
