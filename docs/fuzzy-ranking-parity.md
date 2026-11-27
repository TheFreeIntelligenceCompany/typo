# Fuzzy ranking parity

Pinned oracle: `/tmp/pi-v100-tag-current/packages/tui/test/fuzzy.test.ts`
(14 tests: 8 `fuzzyMatch`, 6 `fuzzyFilter`).

The editor completion ranker calls the production `fuzzy_filter` in
`src/fuzzy.rs`. The six filter cases exercise that function directly. The
eight match cases use a test adapter to lowercase the inputs and call the
production `score_word` function.

## Reproduction

From this worktree:

```sh
CARGO_TARGET_DIR=/Users/dennison/develop/pi-morph-queue-AUo9Ig/target \
CARGO_INCREMENTAL=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_PROFILE_DEV_DEBUG=0 \
CARGO_BUILD_JOBS=2 \
python3 tests/reference/fuzzy-parity.py \
  --pinned /tmp/pi-v100-tag-current \
  --pi /tmp/pi-v100-darwin-reference/pi/pi \
  --rust-binary /Users/dennison/develop/pi-morph-queue-AUo9Ig/target/debug/pi-port
```

The script runs the pinned Node test, the Rust `fuzzy::tests::upstream_*`
tests in one cargo process, then compares both executables over an isolated
`models.json` fixture. It exits nonzero for a missing title, failing title,
or executable-output mismatch.

Final run:

| stage | elapsed |
| --- | ---: |
| Node pinned test (setup + 14 tests) | 0.14 s |
| Rust `cargo test` warm (setup + 17 upstream tests) | 0.34 s |
| 7 executable comparisons | 4.16 s |
| total wall | 4.64 s |

Cold setup in the shared queue target was measured separately: the first
`cargo test --bin pi-port fuzzy` compile took 49.25 s; a later rebuild under
contention from another queue job took 76.98 s. The debug `pi-port` executable
used by the differential script took 36.99 s to build after the source edits.
The 0.34 s above is the warm test run after that compile. The executable
comparison itself compiles nothing.

## Per-title coverage (14/14)

Every row passed in both the pinned Node test and the Rust adapter.

| source | group | full title | actual inputs | assertions replayed |
| --- | --- | --- | --- | --- |
| L6 | fuzzyMatch | empty query matches everything with score 0 | `fuzzyMatch("", "anything")` | matches `true`; score `0` |
| L12 | fuzzyMatch | query longer than text does not match | `fuzzyMatch("longquery", "short")` | matches `false` |
| L17 | fuzzyMatch | exact match has good score | `fuzzyMatch("test", "test")` | matches `true`; score `< 0` (`-1594` tenths) |
| L23 | fuzzyMatch | characters must appear in order | `fuzzyMatch("abc", "aXbXc")`; `fuzzyMatch("abc", "cba")` | in-order `true`; out-of-order `false` |
| L31 | fuzzyMatch | case insensitive matching | `fuzzyMatch("ABC", "abc")`; `fuzzyMatch("abc", "ABC")` | both match `true` |
| L39 | fuzzyMatch | consecutive matches score better than scattered matches | `fuzzyMatch("foo", "foobar")`; `fuzzyMatch("foo", "f_o_o_bar")` | both match; `-397 < -304` |
| L48 | fuzzyMatch | word boundary matches score better | `fuzzyMatch("fb", "foo-bar")`; `fuzzyMatch("fb", "afbx")` | both match; `-186 < -47` |
| L57 | fuzzyMatch | matches swapped alpha numeric tokens | `fuzzyMatch("codex52", "gpt-5.2-codex")` | matches `true` |
| L64 | fuzzyFilter | empty query returns all items unchanged | `fuzzyFilter(["apple","banana","cherry"], "", x => x)` | result deep-equals input order |
| L70 | fuzzyFilter | filters out non-matching items | `fuzzyFilter(["apple","banana","cherry"], "an", x => x)` | deep-equals `["banana"]` (pinned asserts include/exclude) |
| L78 | fuzzyFilter | sorts results by match quality | `fuzzyFilter(["a_p_p","app","application"], "app", x => x)` | `result[0] === "app"`; adapter additionally pins `["app","application","a_p_p"]` |
| L86 | fuzzyFilter | prioritizes exact matches over longer prefix matches | `fuzzyFilter(["clone","cl"], "cl", x => x)` | deep-equals `["cl","clone"]` |
| L93 | fuzzyFilter | works with custom getText function | `fuzzyFilter([{name:"foo",id:1},{name:"bar",id:2},{name:"foobar",id:3}], "foo", x => x.name)` | length `2`; names include `foo`, `foobar`; adapter pins `["foo","foobar"]` |
| L106 | fuzzyFilter | matches slash-separated provider/model queries against reordered text | `fuzzyFilter([{id:"gpt-5.5",provider:"openai-codex"}], "openai-codex/gpt-5.5", m => \`${m.id} ${m.provider}\`)` | deep-equals `[item]` |

## Exact scores

Original assertions mostly check signs and relative order. To pin the numeric
implementation, the Rust adapter additionally asserts the tenths values emitted
by the pinned TypeScript implementation (Rust stores tenths as integers, so the
table multiplies JS by 10).

| query | text | JS score | Rust tenths |
| --- | --- | ---: | ---: |
| `""` | `anything` | `0` | `0` |
| `longquery` | `short` | no match | `None` |
| `test` | `test` | `-159.4` | `-1594` |
| `abc` | `aXbXc` | `-10.4` | `-104` |
| `abc` | `cba` | no match | `None` |
| `ABC` | `abc` | `-139.7` | `-1397` |
| `abc` | `ABC` | `-139.7` | `-1397` |
| `foo` | `foobar` | `-39.7` | `-397` |
| `foo` | `f_o_o_bar` | `-30.4` | `-304` |
| `fb` | `foo-bar` | `-18.6` | `-186` |
| `fb` | `afbx` | `-4.7` | `-47` |
| `codex52` | `gpt-5.2-codex` | `-65.0` | `-650` |

Filter sums, including slash tokenization:

| query | text | JS score | Rust tenths |
| --- | --- | ---: | ---: |
| `an` | `banana` | `-4.7` | `-47` |
| `app` | `app` | `-139.7` | `-1397` |
| `app` | `application` | `-39.7` | `-397` |
| `app` | `a_p_p` | `-30.4` | `-304` |
| `cl` | `cl` | `-124.9` | `-1249` |
| `cl` | `clone` | `-24.9` | `-249` |
| `foo` | `foo` | `-139.7` | `-1397` |
| `foo` | `foobar` | `-39.7` | `-397` |
| `openai-codex/gpt-5.5` | `gpt-5.5 openai-codex` | `-501.7` | `-5017` |

## Executable comparison

The script writes an isolated `models.json` containing models `a_p_p`, `app`,
`application`, `x-123beta`, and `beta123`, then runs both
`pi --offline --list-models <query>` and
`pi-port --offline --list-models <query>` with a temporary `HOME` and
`PI_CODING_AGENT_DIR`. Standard output matched exactly (trailing spaces
ignored) for:

- empty query
- `app`
- `cl`
- `beta123 / fixture`
- `/ FiXtUrE / beta123 /`
- `beta123/fixture`
- `x-123beta/fixture`

This covers case folding, slash separation, whitespace, empty-token removal,
and the caller-visible filtered table. `--list-models` sorts its final table by
provider/model, so it does not expose raw fuzzy rank order; rank order is
covered by the unit adapter and exact-score assertions above.

## Production caller changes

| caller | before | after |
| --- | --- | --- |
| `src/catalog.rs::list` | local lowercase + whitespace/slash split | `fuzzy::tokens` + `score_tokens` |
| `src/session_picker.rs::select_preference` | `Query::parse` split only whitespace | `Query::parse_filter` uses `fuzzy::tokens` (trim, whitespace, slash) |
| `src/editor_completion.rs::ranked` | `split_whitespace` + per-word `score_word` | `fuzzy::tokens` + `score_tokens` |
| `src/interactive/scoped_models.rs` | `split_whitespace` + per-word sum | `fuzzy::tokens` + `score_tokens` |
| `src/interactive/llama/download.rs` | `split_whitespace` + per-word `score_word` | hoisted `fuzzy::tokens` + `score_tokens` |
| `src/main.rs` fallback `session_picker::select_model` | lowercase + `split_whitespace` | `fuzzy::tokens` + `score_tokens` (non-unix/windows fallback) |

The demonstrated production mismatch was slash-reversed provider/model
queries. Before the change, `session_picker` searched
`openai-codex/gpt-5.5` as one whitespace token and did not match the label
`openai-codex/gpt-5.5  gpt-5.5`'s reordered spelling. Regression coverage:

- `session_picker::tests::preference_filter_splits_provider_model_queries_on_slashes`
  checks both `openai-codex/gpt-5.5` and `gpt-5.5/openai-codex`, plus a
  negative provider.
- `editor_completion::tests::ranked_splits_slash_queries_into_independent_tokens`
  checks the completion ranker with `gpt-5.5/openai-codex`.
- `tests/sessions.rs::list_models_matches_reordered_tokens_and_swapped_numeric_suffixes`
  now also exercises `beta123/FIXTURE` through the real CLI.
- `fuzzy::tests::tokens_fold_and_split_whitespace_and_slashes_like_pi` pins
  empty tokens, mixed case, leading/trailing slashes, and the ECMAScript
  whitespace edge cases FEFF (whitespace) and NEL (not whitespace).

## Unresolved cases and gaps

- None of the 14 pinned titles or 7 executable comparisons is unresolved.
- Rank-order parity is not observable through `--list-models`; it is covered
  by the Rust adapter and exact-score tables, not by an executable transcript.
- The pinned tests are ASCII. UTF-16 position accounting was separately
  pinned for an emoji surrogate pair (`score_word("😀/a", "a") == -97`), but
  full Unicode `toLowerCase` equivalence (for example context-sensitive Greek
  sigma) is not exhaustively compared.
- Interactive TUI callers (`scoped_models`, llama model search) share the
  tested `tokens`/`score_tokens` path but were not driven through a live
  terminal in this comparison.
- No network, credentials, provider calls, pushes, or subagents were used.
