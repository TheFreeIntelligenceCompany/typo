# Configuration and resource precedence (B15)

Case mapping from pinned Pi 1.0.0 (`/tmp/pi-v100-tag-current`) to this port.
Executable evidence is `tests/reference/config-resource-precedence.py`
(run with the official Pi binary first, then the Rust binary) and the Rust
regression `config_resource_precedence_matches_pi_ranking` in
[resources.rs](../tests/resources.rs), backed by the fixture logic in that
reference script. Startup/reload and built-in selection use
`tests/reference/resource-loader-reload.py`; that script also runs both CLIs
with private agent directories and no provider calls. Verified results are recorded in the B15 commit message /
final report, not assumed here.

## Precedence ranking (upstream source)

`packages/coding-agent/src/core/package-manager.ts:resourcePrecedenceRank`
plus `DefaultResourceLoader.reload` in `resource-loader.ts`:

| Rank | Source |
| --- | --- |
| CLI first | temporary (`-e` package sources and builtin CLI loads), via `mergePaths(cli, enabled)` |
| 0 | project + settings entry (`local`, scope `project`) |
| 1 | project + auto-discovered (`.pi/<kind>`, project `.agents/skills`) |
| 2 | user + settings entry (`local`, scope `user`) |
| 3 | user + auto-discovered (agent `<kind>`, `~/.agents/skills`) |
| 4 | package resource (`origin: package`, project packages before user packages) |
| 5 | builtin extensions |
| last | raw `--skill` / `--prompt-template` / `--theme` paths (loader appends `additional*Paths` after enabled paths) |

First-loaded wins name collisions for skills (`loadSkills`), prompt
templates (`Templates`), and themes (`theme_files` root-level merge), and
determines extension load / command numbering order. Theme files within one
auto-discovered directory keep the last sorted JSON file, matching the winner
Pi reports for duplicate declared names.

Rust implementation: `crate::resource_paths::roots` in
[src/resource_paths.rs](../src/resource_paths.rs) must emit roots in that
order. Before the B15 fix it emitted configured packages before all
top-level roots, inverting ranks 0–3 vs 4.

## Resource reloads and built-in extensions

`tests/reference/resource-loader-reload.py` starts each binary in RPC mode with
`--no-session --approve`, registers an extension command that calls
`ctx.reload()`, and compares `get_commands` before and after three successive
reloads. The fixture changes on disk between reloads:

1. add a user skill and a package skill, edit a user skill, and delete a
   project prompt;
2. remove all packages from user settings;
3. add the package back.

Both CLIs show the added resources, drop the deleted project prompt, pick up
the edited description, keep the trusted project skill, then remove and
re-add package resources through settings. Names, descriptions, `source`,
`sourceInfo.source`, `sourceInfo.scope`, `sourceInfo.origin`, and normalized
`sourceInfo.baseDir`/`path` match.

The same script checks built-in selection at startup: default `llama` and
`mcp`; `-builtin:mcp` disabled by user settings; a trusted
`+builtin:mcp -builtin:llama.cpp` project override; `-ne`; and
`-ne -e builtin:llama.cpp`. It also checks that an unknown
`-e builtin:missing` exits unsuccessfully with
`Unknown built-in extension: builtin:missing`, that a third-party `/mcp`
command replaces the built-in command with the same replacement warning, and
that an unparsable configured package manifest aborts startup in both CLIs.
Official Pi reports a JSON `SyntaxError` for the last case; Rust returns
`Invalid package config <path>.` Both fail before commands are listed.

`DefaultResourceLoader` exposes pre-reload collections and override callbacks through Pi's public SDK. These cases remain open in the Rust port. The native discovery tests cover filesystem and selection behavior. The case ledger also tracks the SDK error type, factory order and hidden source metadata separately. [Resource loader case report](../tests/reference/upstream-suites/S06c654b176.json).

## Upstream cases mapped

| Upstream file / case | Rust / differential evidence |
| --- | --- |
| `resource-loader.test.ts`: should prefer project resources over user on name collisions | Reference script cases 1–2; Rust regression (project skill + prompt beat package and user) |
| `resource-loader.test.ts`: should fail when an extension package manifest cannot be parsed | `invalid_extension_package_manifest_fails_resource_loading`; `resource-loader-reload.py` invalid-manifest case |
| `resource-loader.test.ts`: built-in settings, project override, `noExtensions`, explicit `-e builtin:<name>`, and replaceable `/mcp` | `builtin_extension_settings_follow_scope_and_explicit_selection`, `unknown_explicit_builtin_extension_is_reported`, `third_party_mcp_command_replaces_builtin_mcp`; `resource-loader-reload.py` built-in cases |
| `resource-loader.test.ts`: repeated reload after user/project/package/settings edits | `resource-loader-reload.py` three-reload scenario (same process, `ctx.reload()`) |
| `resource-loader.test.ts`: should keep package metadata for skills, prompts, and themes | Existing `packages_supply_scoped_extensions_prompts_skills_and_export_themes` (`tests/fixtures/package_resources.py`) |
| `resource-loader.test.ts`: should skip project resources that require trust when project is not trusted | `project_trust_controls_prompt_discovery_and_templates`; reference script untrusted case |
| `resource-loader.test.ts`: should honor overrides for auto-discovered resources (`-extensions/...`, `-skills/...`, …) | `Root::enabled` in `src/resource_paths.rs`; package fixture `!`/`+`/`-` filters |
| `resource-loader.test.ts`: should still load additional skill paths when noSkills is true | `skills_use_yaml_metadata…` explicit `--skill` with `--no-skills`; roots appends raw extra paths even when disabled |
| `resource-loader.test.ts`: should prefer explicit CLI extensions over discovered | Package fixture transient `-e` case (`source == "cli"`) |
| `settings-manager.test.ts`: project trust skips / reloads project settings; default trust read from global only | `nearest_remembered_trust_decision_controls_project_configuration`; `Resources::resolve` reads `defaultProjectTrust` from user settings only |
| `settings-manager.test.ts`: deep merge, `defaultTools` `+`/`-` layering | Unit tests in `src/resources.rs` (`nested_settings_inherit…`, `initial_tool_names` via `default_tool_modifiers_merge_trusted_settings_before_cli_selection`) |
| `settings-manager.test.ts`: invalid file keeps previous settings and reports path | `rpc_starts_with_a_damaged_settings_scope_and_preserves_its_contents`; `read_runtime_settings` warns once per dir/message |
| `settings-manager.test.ts` + `settings-manager-bug.test.ts`: external edits preserved on unrelated save | `update_json` re-reads under the file lock and applies only the callback field (`EnabledSetting::set`, package config `settings::update`) |
| `settings-manager-compaction.test.ts`: compaction getters merge global+project per field | `EnabledSetting` + compaction settings consumers; unit migration tests |
| `trust-manager.test.ts`: stores decisions and inherits from parent; detects trust-requiring resources | `saved_trust` ancestor walk in `src/resources.rs`; `has_resources` check in `Resources::resolve` (`.pi` entries + ancestor `.agents/skills` excluding home) |
| `config.test.ts` / `config.ts:getAgentDir`: `PI_CODING_AGENT_DIR` with `~` and file URL | `agent_dir()` now uses `path_input::normalize` (tilde + `file://`); same for `PI_CODING_AGENT_SESSION_DIR` in `Session::directory` |
| `model-config.ts` + `config-value-migration.test.ts`: commented / malformed `models.json`, schema errors, literal uppercase keys | `src/model_config.rs` unit tests; `model_listing_accepts_commented_files_and_recovers_from_invalid_configuration` |
| `resolve-config-value.test.ts`: literals, `$ENV`/`${ENV}`, `$$`/`$!` escapes, `!command`, credential-scoped env first | `src/connection.rs:expand_environment` / `resolve_value` (credential `env` map checked before process env, empty treated as missing) |
| Session dir: CLI > `PI_CODING_AGENT_SESSION_DIR` > settings `sessionDir` (project over global, project outside its own folder only when trust was decided before the run, never when refused) > default | `src/startup_session.rs:resolve_launch_paths` and `Session::directory` |
| `PI_OFFLINE` truthiness (`1`/`true`/`yes`, case-insensitive) in `main.ts:isTruthyEnvFlag` | `resources::offline` |

## Invalid configurations

- Broken `settings.json` in either scope: startup continues with defaults /
  the other scope, prints `Warning: Invalid settings file <path>: …` once,
  and strict writers (`update_json` via `config`) refuse to overwrite it.
  The permission mode is the exception: without `--permission-mode` the session
  runs in `ask` (or `read-only`, if chosen elsewhere). A `permissionMode` that
  is not text does the same.
- Broken `models.json`: parse/schema error is surfaced as
  `Failed to parse models.json:` / `Invalid models.json schema:` with the
  file path; listing recovers (see Rust test above).
- Invalid trust store (non-object, or values other than boolean/null):
  `saved_trust` returns `Invalid trust store`; upstream `readTrustFile`
  throws the equivalent `Invalid trust store <path>: …`.
- Invalid package manifest JSON: conventional package discovery treats a
  missing/unparseable `package.json` as having no `pi` manifest. A configured
  package whose manifest is unparsable instead aborts loading: official Pi
  throws `SyntaxError: JSON Parse error`, while Rust returns
  `Failed to load extension "<extension>": Failed to load extension: Invalid
  package config <package.json>.` The `pi-port -ne` hint is retained.

## Remaining gaps

- Native Windows trust prompt, session-dir, and file-URL behaviour are
  code-mapped (`cfg(windows)` paths in `path_input`) but not executed on
  native Windows in this assignment; macOS is the executed platform.
- Self-update / install-method detection in upstream `config.test.ts`
  (`detectInstallMethod`, npm/pnpm/yarn/bun prefixes) is a distribution
  concern owned by the distribution assignment, not B15.
- Extensions can import `SettingsManager` from `@earendil-works/pi-coding-agent`.
  Its in-memory and file-backed settings are exercised by Pi's original settings
  manager suite through the public extension host.
- Package and extension theme source metadata, loader override callbacks, and
  pre-reload loader getters still need verification through the public SDK.
