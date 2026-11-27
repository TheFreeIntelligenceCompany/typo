#!/usr/bin/env python3
"""Case-level upstream reconciliation generator (B20).

Enumerates literal test titles in the pinned tree. Reviewed assertion mappings
are explicit. Other test names and file-level references are leads for review.

Usage:
  python3 tests/reference/reconcile_upstream_cases.py \
      --upstream /tmp/pi-v100-tag-current \
      --inventory docs/upstream-compatibility-inventory.md \
      --out docs/upstream-case-reconciliation.md \
      --unverified docs/unverified-upstream-cases.txt

"""
import argparse
import pathlib
import re
import sys

TREES = ["coding-agent/test", "agent/test", "ai/test", "tui/test"]
PKG_OF = {
    "coding-agent/test": "packages/coding-agent/test",
    "agent/test": "packages/agent/test",
    "ai/test": "packages/ai/test",
    "tui/test": "packages/tui/test",
}

# Compare the assertions and inputs in the pinned test body before adding a mapping.
WIDTH_FILE = "packages/tui/test/regression-regional-indicator-width.test.ts"
REVIEWED = {
    (WIDTH_FILE, "treats partial flag grapheme as full-width to avoid streaming render drift"):
        "src/width.rs::pi_visible_width_cases",
    **{(WIDTH_FILE, title): "src/width.rs::regional_indicators_and_streaming_emoji_match_pi"
       for title in ("treats all regional-indicator singleton graphemes as width 2",
                     "keeps full flag pairs at width 2",
                     "keeps common streaming emoji intermediates at stable width")},
}

# Pinned input vectors and field assertions verified against the Rust parser tests.
ARGUMENT_CASES = {
    "parses --version flag": "parses_version_flag_1",
    "parses -v shorthand": "parses_v_shorthand_2",
    "--version takes precedence over other args": "_version_takes_precedence_over_other_args_3",
    "parses --help flag": "parses_help_flag_4",
    "parses -h shorthand": "parses_h_shorthand_5",
    "parses --print flag": "parses_print_flag_6",
    "parses -p shorthand": "parses_p_shorthand_7",
    "parses prompt after -p even when it starts with YAML frontmatter": "parses_prompt_after_p_even_when_it_starts_with_yaml_frontmatter_8",
    "does not consume options after -p as prompts": "does_not_consume_options_after_p_as_prompts_9",
    "parses --continue flag": "parses_continue_flag_10",
    "parses -c shorthand": "parses_c_shorthand_11",
    "parses --resume flag": "parses_resume_flag_12",
    "parses -r shorthand": "parses_r_shorthand_13",
    "parses --provider": "parses_provider_14",
    "parses --model": "parses_model_15",
    "parses --api-key": "parses_api_key_16",
    "parses --system-prompt": "parses_system_prompt_17",
    "parses --append-system-prompt": "parses_append_system_prompt_18",
    "parses multiple --append-system-prompt flags": "parses_multiple_append_system_prompt_flags_19",
    "parses --session": "parses_session_20",
    "parses --session-id": "parses_session_id_21",
    "parses --fork": "parses_fork_22",
    "parses --export": "parses_export_23",
    "parses --thinking": "parses_thinking_24",
    "parses --models as comma-separated list": "parses_models_as_comma_separated_list_25",
}
REVIEWED.update({
    ("packages/coding-agent/test/args.test.ts", title): f"tests/arguments.rs::{symbol}"
    for title, symbol in ARGUMENT_CASES.items()
})

# These checks drive the real before_agent_start hook and render the same
# options as the pinned test. The implicit default-tool case is separate.
PROMPT_CASES = {
    "shows (none) for empty tools list": "empty",
    "shows file paths guideline even with no tools": "paths",
    "keeps the default and custom prompt prefixes exact": "defaultPrefix and customPrefix",
    "preserves an exact forced prompt without sections": "forced",
    "maps appended instructions and project context to stable sections": "sections",
    "instructs models to resolve pi docs and examples under absolute base paths": "docs",
    "includes custom tools in available tools section when promptSnippet is provided": "snippet",
    "omits custom tools from available tools section when promptSnippet is not provided": "noSnippet",
    "appends promptGuidelines to default guidelines": "guideline",
    "deduplicates and trims promptGuidelines": "trim",
    "omits skills without read or bash": "noSkills",
}
REVIEWED.update({
    ("packages/coding-agent/test/system-prompt.test.ts", title):
        f"tests/reference/prompt-hook-resources.py (pinned: {field})"
    for title, field in PROMPT_CASES.items()
})

# The first seven titles occur in both directional suites. Each Rust table
# row checks the complete forward and backward cursor sequences.
WORD_FILE = "packages/tui/test/word-navigation.test.ts"
for title in ("basic words: hello world", "dotted: foo.bar", "colon: foo:bar",
              "path: path/to/file", "CJK mixed", "whitespace at boundaries",
              "punctuation run: foo...bar", "cursor at 0 returns 0", "cursor at end returns end"):
    REVIEWED[WORD_FILE, title] = "src/editor.rs::word_navigation_stops_at_punctuation_and_skips_whitespace"
for title in ("backward skips word then stops before atomic marker",
              "backward skips whitespace then atomic marker as one unit",
              "forward skips atomic marker as one unit"):
    REVIEWED[WORD_FILE, title] = "src/editor.rs::word_navigation_treats_paste_markers_as_atomic_segments"

TREE_FILE = "packages/coding-agent/test/session-manager/tree-traversal.test.ts"
for title in ("keeps chat reads independent from the all-model catalog",
              "swallows provider source failures for both all-provider and single-provider listing"):
    REVIEWED["packages/ai/test/models-runtime.test.ts", title] = "tests/reference/package-sdk-surface.py (mutableCatalog)"
FILE_OPS = "packages/coding-agent/test/session-manager/file-operations.test.ts"
FRAMING = "packages/coding-agent/test/rpc-jsonl.test.ts"
PROMPT_SEMANTICS = "packages/coding-agent/test/rpc-prompt-response-semantics.test.ts"
for title in ("returns full path from root to leaf", "returns path from specified entry to root",
              "returns single entry path", "returns entry by id", "returns undefined for non-existent id"):
    REVIEWED[TREE_FILE, title] = "tests/reference/session-storage.py::case_extension_branch"
for title in ("returns empty array for empty session", "returns single root for linear session",
              "returns tree with branches after branch", "handles multiple branches at same point",
              "leaf pointer advances after each append", "new appends become children of branch point"):
    REVIEWED[TREE_FILE, title] = "src/session.rs::tree_appends_navigation_and_effective_branch_match_pi"
for title in ("returns null for empty directory", "returns null for non-existent directory",
              "ignores non-jsonl files", "ignores jsonl files without valid session header",
              "returns single valid session file", "returns most recently modified session",
              "skips invalid files and returns valid one", "filters most recent session by cwd"):
    REVIEWED[FILE_OPS, title] = "src/session.rs::recent_session_uses_file_mtime_and_skips_invalid_candidates"
for title in ("serializes strict JSONL records without escaping Unicode separators",
              "splits on LF only and preserves U+2028/U+2029 inside payloads",
              "handles CRLF-delimited input", "emits a final line without trailing LF"):
    REVIEWED[FRAMING, title] = "tests/rpc.rs::rpc_jsonl_handles_crlf_unicode_separators_and_final_eof_line"
REVIEWED.update({
    (TREE_FILE, "preserves tool and summary usage across a file-backed reload"):
        "src/session.rs::file_backed_load_preserves_tool_and_summary_usage",
    (TREE_FILE, "writes file immediately when forking at a user message"):
        "src/session.rs::forking_at_a_user_message_writes_only_that_branch_immediately",
    (FILE_OPS, "does not create a file for a session with only setup entries"):
        "src/session.rs::setup_entries_wait_for_the_first_user_message_before_creating_a_file",
    (FILE_OPS, "throws and preserves non-empty file without valid header"):
        "tests/sessions.rs::invalid_explicit_session_file_reports_upstream_error_and_preserves_bytes",
    (FILE_OPS, "throws and preserves non-session JSONL files"):
        "tests/sessions.rs::invalid_explicit_session_file_reports_upstream_error_and_preserves_bytes",
    (PROMPT_SEMANTICS, "emits one success response when prompt is queued during streaming"):
        "tests/rpc.rs::rpc_prompt_queued_during_streaming_gets_one_success_response",
    (PROMPT_SEMANTICS, "emits one failure response when prompt preflight rejects"):
        "tests/rpc.rs::preflight_failure_returns_a_prompt_error_without_starting_generation",
})

CASE_RE = re.compile(
    r"""\b(?:test|it)(?:\.(?:skip|only|todo|concurrent|sequential))?\s*\(\s*(['"`])((?:\\.|(?!\1).)*)\1"""
)
DESCRIBE_RE = re.compile(
    r"""\bdescribe(?:\.(?:skip|only|todo))?\s*\(\s*(['"`])((?:\\.|(?!\1).)*)\1"""
)
RUST_TEST_RE = re.compile(
    r"#\[(?:tokio::)?test[^\]]*\]\s*(?:pub\s+)?(?:async\s+)?fn\s+(\w+)"
)
INV_ROW_RE = re.compile(r"\| `([^`]+)` \| (\d+) \| ([A-Z][A-Z /-]*) \| (.*) \|")
INV_SECTION_RE = re.compile(r"### `packages/([^/]+)/test`")


def norm_title(title: str) -> str:
    """Normalize an upstream case title to a Rust-fn-like snake key."""
    t = title.lower()
    t = re.sub(r"[^a-z0-9]+", "_", t)
    t = re.sub(r"_+", "_", t).strip("_")
    return t


def extract_cases(path: pathlib.Path):
    text = path.read_text(errors="ignore")
    cases = []
    for m in CASE_RE.finditer(text):
        title = m.group(2).replace("\\n", " ").replace("\\'", "'")
        line = text[: m.start()].count("\n") + 1
        cases.append((title, line))
    return cases


def parse_inventory(path: pathlib.Path):
    rows = {}  # (pkg_dir, relpath) -> (cases_approx, status, evidence)
    cur = None
    for line in path.read_text(errors="ignore").splitlines():
        m = INV_SECTION_RE.match(line)
        if m:
            cur = m.group(1)
            continue
        m2 = INV_ROW_RE.match(line)
        if m2 and cur:
            rows[(cur, m2.group(1))] = (
                int(m2.group(2)),
                m2.group(3).strip(),
                m2.group(4).strip(),
            )
    return rows


def parse_rust_tests(repo: pathlib.Path):
    tests = {}  # norm_key -> "path::fn"
    files = list((repo / "tests").glob("*.rs")) + list((repo / "src").rglob("*.rs"))
    for f in files:
        text = f.read_text(errors="ignore")
        for m in RUST_TEST_RE.finditer(text):
            fn = m.group(1)
            rel = str(f.relative_to(repo))
            tests[norm_title(fn)] = f"{rel}::{fn}"
            # Also index fn with trailing _N stripped (generated ports).
            stripped = re.sub(r"_\d+$", "", fn)
            if stripped != fn:
                tests.setdefault(norm_title(stripped), f"{rel}::{fn}")
    return tests


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--upstream", required=True)
    ap.add_argument("--inventory", default="docs/upstream-compatibility-inventory.md")
    ap.add_argument("--repo", default=".")
    ap.add_argument("--out", required=True)
    ap.add_argument("--unverified", required=True)
    args = ap.parse_args()

    upstream = pathlib.Path(args.upstream)
    repo = pathlib.Path(args.repo)
    inv = parse_inventory(repo / args.inventory)
    rust = parse_rust_tests(repo)

    out_lines = []
    unverified = []
    stats = {"REVIEWED": 0, "RUST": 0, "DIFF": 0, "TS-ONLY": 0, "UNVERIFIED": 0}
    file_rows = []
    total_files = 0
    total_cases = 0

    out_lines.append("# Upstream case reconciliation — Pi 1.0.0 (B20)")
    out_lines.append("")
    out_lines.append(
        "The extractor indexes literal test titles. Parameterized and generated cases need a separate review. "
        "REVIEWED identifies cases checked against specific Rust assertions. A matching Rust name, a "
        "file-level differential, or a TypeScript exclusion is a review lead. The pending list includes "
        "every extracted case without a reviewed mapping here. Other parity documents may already contain evidence."
    )
    out_lines.append("")
    out_lines.append(f"- Upstream tree: `{args.upstream}` (`packages/*/test`)")
    out_lines.append(f"- Inventory: `{args.inventory}`")
    out_lines.append(f"- Rust tests indexed: {len(rust)} normalized keys")
    out_lines.append("")

    for tree in TREES:
        base = upstream / "packages" / tree
        pkg_label = PKG_OF[tree]
        pkg_dir = tree.split("/")[0]
        files = sorted(base.rglob("*.test.ts")) if base.exists() else []
        out_lines.append(f"## {pkg_label} ({len(files)} files)")
        out_lines.append("")
        out_lines.append("| Upstream file | Cases | File verdict | Reviewed / Rust name / differential lead / TS-only lead / no lead |")
        out_lines.append("| --- | ---: | --- | --- |")
        for f in files:
            rel = str(f.relative_to(base))
            full = f"{pkg_label}/{rel}"
            cases = extract_cases(f)
            total_files += 1
            total_cases += len(cases)
            inv_entry = inv.get((pkg_dir, rel))
            if inv_entry is None:
                file_verdict, evidence = "NOT-IN-INVENTORY", ""
            else:
                file_verdict, evidence = inv_entry[1], inv_entry[2]
            counts = {"REVIEWED": 0, "RUST": 0, "DIFF": 0, "TS-ONLY": 0, "UNVERIFIED": 0}
            case_lines = []
            for title, line in cases:
                key = norm_title(title)
                if (full, title) in REVIEWED:
                    verdict, ev = "REVIEWED", REVIEWED[full, title]
                elif file_verdict.startswith("TS-ONLY"):
                    verdict, ev = "TS-ONLY", evidence or "TypeScript internals; no CLI/RPC surface."
                elif key in rust:
                    verdict, ev = "RUST", rust[key]
                elif file_verdict in ("DIFF",) or "DIFF:" in evidence:
                    verdict, ev = "DIFF", evidence
                else:
                    verdict, ev = "UNVERIFIED", "—"
                if verdict != "REVIEWED":
                    unverified.append(f"{full}:{line} :: {title}")
                counts[verdict] += 1
                stats[verdict] += 1
                case_lines.append((title, line, verdict, ev))
            cell = f"{counts['REVIEWED']}/{counts['RUST']}/{counts['DIFF']}/{counts['TS-ONLY']}/{counts['UNVERIFIED']}"
            file_rows.append((full, len(cases), file_verdict, cell))
            out_lines.append(f"| `{rel}` | {len(cases)} | {file_verdict} | {cell} |")
            # Per-case detail only for files with any RUST/TS-ONLY hit or few cases,
            # to keep the document reviewable; every UNVERIFIED case is in the txt list.
            if counts["REVIEWED"] or counts["RUST"] or counts["TS-ONLY"] or len(cases) <= 12:
                out_lines.append("")
                out_lines.append(f"Cases in `{full}`:")
                out_lines.append("")
                for title, line, verdict, ev in case_lines:
                    out_lines.append(f"- L{line} `{title}` → **{verdict}** {ev}")
                out_lines.append("")
        out_lines.append("")

    # Inventory files missing from the tree (stale index entries).
    actual = set()
    for tree in TREES:
        base = upstream / "packages" / tree
        pkg_dir = tree.split("/")[0]
        for f in base.rglob("*.test.ts"):
            actual.add((pkg_dir, str(f.relative_to(base))))
    missing = sorted(set(inv.keys()) - actual)
    out_lines.append("## Inventory entries with no file in this tree")
    out_lines.append("")
    if missing:
        for pkg_dir, rel in missing:
            out_lines.append(f"- `packages/{pkg_dir}/test/{rel}` (inventory-only; absent from `{args.upstream}`)")
    else:
        out_lines.append("- None.")
    out_lines.append("")
    out_lines.append("## Summary")
    out_lines.append("")
    out_lines.append(f"- Upstream test files walked: {total_files}")
    out_lines.append(f"- Upstream cases extracted: {total_cases}")
    for k in ("REVIEWED", "RUST", "DIFF", "TS-ONLY", "UNVERIFIED"):
        out_lines.append(f"- {k}: {stats[k]}")
    out_lines.append(f"- Auditable unverified list: `{args.unverified}` ({len(unverified)} entries)")
    out_lines.append("")

    pathlib.Path(args.out).write_text("\n".join(out_lines) + "\n")
    pathlib.Path(args.unverified).write_text("\n".join(unverified) + ("\n" if unverified else ""))
    print(f"files={total_files} cases={total_cases} stats={stats} unverified={len(unverified)} missing={len(missing)}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
