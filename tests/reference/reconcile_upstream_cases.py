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
import io
import json
import pathlib
import re
import subprocess
import sys
import tarfile

PI_REVISION = "a13d35a742c6ef8462812a28fbe1d8c8b7431c32"
TREES = ["coding-agent/test", "agent/test", "ai/test", "tui/test"]
PKG_OF = {
    "coding-agent/test": "packages/coding-agent/test",
    "agent/test": "packages/agent/test",
    "ai/test": "packages/ai/test",
    "tui/test": "packages/tui/test",
}

# Compare the assertions and inputs in the pinned test body before adding a mapping.
REVIEWED = {}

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
    "reports a missing --mode value": "reports_a_missing_mode_value_31",
    "does not consume another option as a --mode value": "does_not_consume_another_option_as_a_mode_value_32",
    "reports an invalid --mode value after a valid one": "reports_an_invalid_mode_value_after_a_valid_one_33",
    "parses --name flag with value": "parses_name_flag_with_value_34",
    "parses -n shorthand": "parses_n_shorthand_35",
    "preserves empty values for main validation": "preserves_empty_values_for_main_validation_36",
    "normalizes display names and rejects whitespace-only values": "normalizes_display_names_and_rejects_whitespace_only_values_37",
    "reports missing value": "reports_missing_value_38",
    "works alongside other flags": "works_alongside_other_flags_39",
    "parses --no-session flag": "parses_no_session_flag_40",
    "preserves custom session IDs for non-persisting commands": "preserves_custom_session_ids_for_non_persisting_commands_41",
    "parses single --extension": "parses_single_extension_42",
    "parses -e shorthand": "parses_e_shorthand_43",
    "parses multiple --extension flags": "parses_multiple_extension_flags_44",
    "parses --no-extensions flag": "parses_no_extensions_flag_45",
    "parses --no-extensions with explicit -e flags": "parses_no_extensions_with_explicit_e_flags_46",
    "parses single --skill": "parses_single_skill_47",
    "parses multiple --skill flags": "parses_multiple_skill_flags_48",
    "parses single --prompt-template": "parses_single_prompt_template_49",
    "parses multiple --prompt-template flags": "parses_multiple_prompt_template_flags_50",
    "parses single --theme": "parses_single_theme_51",
    "parses multiple --theme flags": "parses_multiple_theme_flags_52",
    "parses --use-theme": "parses_use_theme_53",
    "reports when the theme name value is missing": "reports_when_the_theme_name_value_is_missing_54",
    "parses --no-skills flag": "parses_no_skills_flag_55",
    "parses --no-prompt-templates flag": "parses_no_prompt_templates_flag_56",
    "parses --no-themes flag": "parses_no_themes_flag_57",
    "parses --no-context-files flag": "parses_no_context_files_flag_58",
    "parses -nc shorthand": "parses_nc_shorthand_59",
    "parses --approve": "parses_approve_60",
    "parses -a shorthand": "parses_a_shorthand_61",
    "parses --no-approve": "parses_no_approve_62",
    "parses -na shorthand": "parses_na_shorthand_63",
    "parses --verbose flag": "parses_verbose_flag_64",
    "parses --offline flag": "parses_offline_flag_65",
    "rejects invalid modes": "rejects_invalid_modes_68",
    "requires a mode": "requires_a_mode_69",
    "does not recognize the old --ui-mode flag": "does_not_recognize_the_old_ui_mode_flag_70",
    "parses --no-tools flag": "parses_no_tools_flag_71",
    "parses -nt shorthand": "parses_nt_shorthand_72",
    "parses --no-builtin-tools flag": "parses_no_builtin_tools_flag_73",
    "parses -nbt shorthand": "parses_nbt_shorthand_74",
    "parses --tools flag": "parses_tools_flag_75",
    "parses -t shorthand": "parses_t_shorthand_76",
    "parses --exclude-tools flag": "parses_exclude_tools_flag_77",
    "parses -xt shorthand": "parses_xt_shorthand_78",
    "parses --no-tools with explicit --tools flags": "parses_no_tools_with_explicit_tools_flags_79",
    "parses --no-builtin-tools with explicit --tools flags": "parses_no_builtin_tools_with_explicit_tools_flags_80",
    "parses plain text messages": "parses_plain_text_messages_81",
    "parses @file arguments": "parses_file_arguments_82",
    "parses mixed messages and file args": "parses_mixed_messages_and_file_args_83",
    "captures unknown long flags with string values": "captures_unknown_long_flags_with_string_values_84",
    "captures unknown boolean long flags": "captures_unknown_boolean_long_flags_85",
    "captures unknown long flags with equals syntax": "captures_unknown_long_flags_with_equals_syntax_86",
    "parses multiple flags together": "parses_multiple_flags_together_87",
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

CACHE_CASES = {
    "sets prompt_cache_key for direct OpenAI requests when caching is enabled": "cache-openai, default",
    "sets prompt_cache_retention to 24h for direct OpenAI requests when cacheRetention is long": "cache-openai, long",
    "clamps prompt_cache_key to OpenAI's 64-character limit": "cache-openai, long session ID",
    "omits prompt cache fields when cacheRetention is none": "cache-openai, none",
    "omits prompt cache fields for non-OpenAI base URLs without compatible long retention": "cache-disabled",
    "uses PI_CACHE_RETENTION for direct OpenAI requests": "cache-openai, environment long",
    "sends known session-affinity headers when compat.sendSessionAffinityHeaders is enabled": "cache-affinity, default",
    "sends Baseten session affinity for built-in catalog models": "baseten/zai-org/GLM-5.2",
    "uses OpenAI no-session format when configured": "cache-nosession",
    "uses OpenRouter session-affinity header when configured": "cache-openrouter",
    "sends OpenRouter session-affinity header by default for built-in OpenRouter models": "openrouter/auto",
    "omits OpenRouter session-affinity data when disabled": "no-affinity",
    "omits session-affinity headers when cacheRetention is none": "cache-affinity, none",
    "lets explicit headers override generated session-affinity headers": "cache-affinity, explicit headers"
}
for title, scenario in CACHE_CASES.items():
    REVIEWED["packages/ai/test/openai-completions-prompt-cache.test.ts", title] = (
        f"tests/reference/direct-provider-loopback.py::cache_requests ({scenario})"
    )
REVIEWED["packages/ai/test/azure-openai-base-url.test.ts", "clamps prompt_cache_key to OpenAI's 64-character limit"] = (
    "tests/reference/direct-provider-loopback.py::cache_requests (local-azure, long session ID)"
)

OAUTH_CASES = {
    "identifies only subscription-backed OAuth flows as subscriptions": "authShapes",
    "anthropic toAuth derives the api key from the access token": "oauth:anthropic",
    "OpenAI exposes ChatGPT OAuth alongside API-key auth": "authShapes, oauth:openai",
    "openai-codex toAuth derives the api key from the access token": "oauth:openai-codex",
    "openrouter derives the api key and keeps the permanent credential on refresh": "openrouterPermanentCredential",
    "xAI toAuth derives the api key from the access token": "oauth:xai",
    "github-copilot toAuth derives baseUrl from the token proxy endpoint": "oauth:github-copilot",
    "github-copilot toAuth falls back to the enterprise domain, then the individual endpoint": "oauth:github-copilot",
    "resolves stored anthropic oauth credentials via the lazy flow import": "oauth:anthropic stored",
    "resolves stored github-copilot oauth credentials including per-credential baseUrl": "oauth:github-copilot stored",
}
for title, record in OAUTH_CASES.items():
    REVIEWED["packages/ai/test/oauth-auth.test.ts", title] = (
        f"tests/reference/package-sdk-provider-callbacks.py ({record})"
    )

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

MIGRATION_FILE = "packages/coding-agent/test/session-manager/migration.test.ts"
for title in ("should add id/parentId to v1 entries", "should be idempotent (skip already migrated)"):
    REVIEWED[MIGRATION_FILE, title] = "tests/reference/session-storage.py (v1 and v2 session replay)"

TREE_FILE = "packages/coding-agent/test/session-manager/tree-traversal.test.ts"
TEMPLATE_FILE = "packages/coding-agent/test/prompt-templates.test.ts"
# The Rust test replays all 110 assertion operands from the pinned parsing,
# expansion and substitution suites. CASE_RE retains the backslash in a
# TypeScript template literal containing a literal dollar and opening brace.
for row in pathlib.Path(__file__).with_name("template-cases.jsonl").read_text().splitlines():
    title = json.loads(row)["name"].replace("${", "\\${")
    REVIEWED[TEMPLATE_FILE, title] = "src/templates.rs::upstream_template_examples"
for title in ("should parse required argument-hint from frontmatter",
              "should parse optional argument-hint from frontmatter",
              "should leave argumentHint undefined when not specified", "should ignore empty argument-hint",
              "should preserve argument-hint with special characters",
              "reports invalid YAML frontmatter and keeps valid siblings"):
    REVIEWED[TEMPLATE_FILE, title] = "tests/reference/prompt-template-hints.py::check"
for title in ("parses keys, strips quotes, and returns body", "normalizes newlines and handles CRLF",
              "throws on invalid YAML frontmatter", "parses | multiline yaml syntax",
              "returns original content when frontmatter is missing or unterminated",
              "returns empty object for empty or comment-only frontmatter",
              "removes frontmatter and trims body", "returns body when no frontmatter present"):
    REVIEWED["packages/coding-agent/test/frontmatter.test.ts", title] = (
        "src/resources.rs::frontmatter_matches_upstream_fields_newlines_and_body_boundaries")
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
    return extract_titles(path.read_text(errors="ignore"))


def extract_titles(text: str):
    cases = []
    for m in CASE_RE.finditer(text):
        title = m.group(2).replace("\\n", " ").replace("\\'", "'")
        line = text[: m.start()].count("\n") + 1
        cases.append((title, line))
    return cases


def pinned_suites(upstream: pathlib.Path):
    patterns = [f":(glob)packages/{tree}/**/*.test.ts" for tree in TREES]
    data = subprocess.check_output(["git", "-C", upstream, "archive", PI_REVISION, "--", *patterns])
    with tarfile.open(fileobj=io.BytesIO(data)) as archive:
        return {member.name: extract_titles(archive.extractfile(member).read().decode("utf-8"))
                for member in archive if member.isfile() and member.name.endswith(".test.ts")}


# Reviewed suites that verify the Node extension-host / vendored JS compatibility
# surface without exercising a native Rust implementation of the tested feature.
# Keeping this set explicit lets the reconciliation report distinguish Native
# Rust parity from Extension-host/Vendored JS parity.
JS_SDK_ONLY_SUITES = {
    "Sfd0e125e70",  # packages/agent/test/agent-loop.test.ts (src/extensions/agent-core.mjs)
    "S08f85356a0",  # packages/agent/test/agent.test.ts (src/extensions/agent-core.mjs)
    "Sd6c79c9bdd",  # packages/coding-agent/test/settings-manager.test.ts (src/extensions/core-api.mjs)
    "S0083a13919",  # packages/ai/test/models-runtime.test.ts (vendor/pi-ai/models.mjs)
    "S65559470f4",  # packages/tui/test/input.test.ts (src/extensions/render-components.mjs)
    "S8c2d7d4caf",  # packages/coding-agent/test/plan-mode-utils.test.ts (upstream TS plan-mode)
    "S58a6cec990",  # packages/coding-agent/test/session-manager/tree-traversal.test.ts (session-manager.mjs)
    "S292d81af2d",  # packages/coding-agent/test/session-manager/file-operations.test.ts (session-manager.mjs)
    "S1447781930",  # packages/ai/test/assistant-message-frame.test.ts (vendor/pi-ai/assistant-message-frame.mjs)
    "S01ccbba207",  # packages/tui/test/truncate-to-width.test.ts (vendor/pi-tui/text.mjs)
    "Scf3c4be43b",  # packages/tui/test/regression-slice-by-column-ansi-order.test.ts (vendor/pi-tui/text.mjs)
    "S90f42ce8bf",  # packages/tui/test/truncated-text.test.ts (render-components.mjs)
    "Sc6cb6b5218",  # packages/tui/test/select-list.test.ts (render-components.mjs)
    "S22ed1243a8",  # packages/tui/test/settings-list.test.ts (render-components.mjs)
    "S1db1fbf501",  # packages/ai/test/system-message-replay.test.ts (vendor/pi-ai/transcript.mjs)
    "S2dbf17b8c5",  # packages/ai/test/anthropic-adaptive-thinking-models.test.ts (vendor/pi-ai/models.mjs)
    "S4a2c98d4ef",  # packages/ai/test/zai-coding-plan-models.test.ts (vendor/pi-ai/models.mjs)
    "S5e2ef690a9",  # packages/ai/test/event-stream.test.ts (host.cjs)
    "S666b8a56c5",  # packages/ai/test/validation.test.ts (vendor/typebox/validation.mjs)
    "S978d807f9b",  # packages/ai/test/text.test.ts (vendor/pi-ai/model-utils.mjs)
    "S2467507f83",  # packages/ai/test/compat-env.test.ts (builtin-catalog.mjs)
    "S3406ba6b67",  # packages/ai/test/together-models.test.ts (vendor/pi-ai/models.mjs)
    "S99a6d2ac92",  # packages/ai/test/env-api-keys.test.ts (host.cjs)
    "S7540b12cfe",  # packages/tui/test/editor.test.ts public SDK (vendor/pi-tui/editor.mjs; paired with native Rust S7c1a0a9c6f)
}


def reviewed_suite_cases(repo: pathlib.Path, suites):
    reports = repo / "tests/reference/upstream-suites"
    reviewed = {}  # (suite, line, title) -> {"evidences": [...], "rust_backed": bool, "layers": set()}
    for label in (reports / "reviewed.txt").read_text().splitlines():
        if not re.fullmatch(r"[A-Za-z0-9_-]+", label):
            raise ValueError(f"invalid reviewed suite ID {label!r}")
        report = json.loads((reports / f"{label}.json").read_text())
        suite = report["suite"]
        if (report["pin"] != PI_REVISION
                or not suite.endswith(".test.ts") or ".." in pathlib.Path(suite).parts
                or not any(suite.startswith(f"packages/{tree}/") for tree in TREES)):
            raise ValueError(f"{label}: unexpected suite or upstream revision")
        layer = "js-sdk" if label in JS_SDK_ONLY_SUITES else "rust"
        literals = set(suites[suite])
        seen = set()
        for case in report["cases"]:
            key = case["title"], case["line"]
            if key not in literals or key in seen:
                raise ValueError(f"{label}: unknown or duplicate literal {key}")
            seen.add(key)
            if case["status"] in {"divergent", "blocked", "ts-only"}:
                if not case.get("reason"):
                    raise ValueError(f"{label}: missing reason for {key}")
                continue
            if case["status"] != "verified":
                raise ValueError(f"{label}: unknown status for {key}")
            evidence = case["evidence"]
            path = pathlib.Path(evidence.split("::")[0])
            if path.is_absolute() or ".." in path.parts or not (repo / path).is_file():
                raise ValueError(f"{label}: missing repository evidence for {key}")
            full_key = suite, case["line"], case["title"]
            entry = reviewed.get(full_key)
            if entry is not None:
                if layer in entry["layers"]:
                    raise ValueError(f"{label}: repeated {layer} reviewed case {key}")
                entry["layers"].add(layer)
                entry["evidences"].append(evidence)
                if layer == "rust":
                    entry["rust_backed"] = True
            else:
                reviewed[full_key] = {
                    "evidences": [evidence],
                    "rust_backed": layer == "rust",
                    "layers": {layer},
                }
        if literals != seen:
            raise ValueError(f"{label}: missing dispositions for {len(literals - seen)} literal cases")
    return {
        full_key: (
            " + ".join(entry["evidences"]),
            entry["rust_backed"],
        )
        for full_key, entry in reviewed.items()
    }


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
    revision = subprocess.check_output(["git", "-C", upstream, "rev-parse", "HEAD"], text=True).strip()
    if revision != PI_REVISION:
        ap.error(f"expected upstream Pi at {PI_REVISION}, found {revision}")
    repo = pathlib.Path(args.repo)
    inv = parse_inventory(repo / args.inventory)
    rust = parse_rust_tests(repo)
    suites = pinned_suites(upstream)
    suite_reviews = reviewed_suite_cases(repo, suites)

    out_lines = []
    unverified = []
    stats = {"REVIEWED": 0, "RUST": 0, "DIFF": 0, "TS-ONLY": 0, "UNVERIFIED": 0}
    reviewed_layers = {"rust": 0, "js_sdk_only": 0}
    file_rows = []
    total_files = 0
    total_cases = 0

    out_lines.append("# Upstream case reconciliation — Pi 1.0.0 (B20)")
    out_lines.append("")
    out_lines.append(
        "The extractor indexes literal test titles. Parameterized and generated cases need a separate review. "
        "REVIEWED identifies cases with an approved parity receipt or assertion mapping, split in the summary "
        "between Native Rust verified (exercising Rust production code directly or via binary/IPC differential) "
        "and Extension-host/Vendored JS only (exercising Node extension-host or vendored Pi JS modules without a "
        "Rust feature path). A matching Rust name, a file-level differential, or a TypeScript exclusion is a review "
        "lead. The pending list includes every extracted case without a reviewed mapping here. Other parity "
        "documents may already contain evidence."
    )
    out_lines.append("")
    out_lines.append(f"- Upstream tree: `{args.upstream}` (`packages/*/test`)")
    out_lines.append(f"- Inventory: `{args.inventory}`")
    out_lines.append(f"- Rust tests indexed: {len(rust)} normalized keys")
    out_lines.append("")

    actual = set()
    for tree in TREES:
        pkg_label = PKG_OF[tree]
        pkg_dir = tree.split("/")[0]
        files = sorted(pathlib.PurePosixPath(name) for name in suites if name.startswith(pkg_label + "/"))
        out_lines.append(f"## {pkg_label} ({len(files)} files)")
        out_lines.append("")
        out_lines.append("| Upstream file | Cases | File verdict | Reviewed / Rust name / differential lead / TS-only lead / no lead |")
        out_lines.append("| --- | ---: | --- | --- |")
        for f in files:
            rel = str(f.relative_to(pkg_label))
            full = str(f)
            actual.add((pkg_dir, rel))
            cases = suites[full]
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
                if (full, line, title) in suite_reviews:
                    ev, rust_backed = suite_reviews[full, line, title]
                    verdict = "REVIEWED"
                    if rust_backed:
                        reviewed_layers["rust"] += 1
                    else:
                        reviewed_layers["js_sdk_only"] += 1
                        ev = f"[js-sdk-only] {ev}"
                elif (full, title) in REVIEWED:
                    verdict, ev = "REVIEWED", REVIEWED[full, title]
                    reviewed_layers["rust"] += 1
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
    out_lines.append(f"- REVIEWED: {stats['REVIEWED']}")
    out_lines.append(f"  - Native Rust verified: {reviewed_layers['rust']}")
    out_lines.append(f"  - Extension-host / vendored JS only: {reviewed_layers['js_sdk_only']}")
    for k in ("RUST", "DIFF", "TS-ONLY", "UNVERIFIED"):
        out_lines.append(f"- {k}: {stats[k]}")
    out_lines.append(f"- Auditable unverified list: `{args.unverified}` ({len(unverified)} entries)")
    out_lines.append("")

    pathlib.Path(args.out).write_text("\n".join(out_lines) + "\n")
    pathlib.Path(args.unverified).write_text("\n".join(unverified) + ("\n" if unverified else ""))
    print(
        f"files={total_files} cases={total_cases} stats={stats} "
        f"reviewed_layers={reviewed_layers} unverified={len(unverified)} missing={len(missing)}"
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
