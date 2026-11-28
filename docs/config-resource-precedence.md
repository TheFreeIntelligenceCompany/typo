# Configuration and resource precedence (B15)

Case mapping from pinned Pi 1.0.0 (`/tmp/pi-v100-tag-current`) to this port.
Executable evidence is `tests/reference/config-resource-precedence.py`
(run with the official Pi binary first, then the Rust binary) and the Rust
regression `config_resource_precedence_matches_pi_ranking` in
[resources.rs](../tests/resources.rs), backed by the fixture logic in that
reference script. Verified results are recorded in the B15 commit message /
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
templates (`Templates`), and themes (`theme_files` entry-or-insert), and
determines extension load / command numbering order.

Rust implementation: `crate::resource_paths::roots` in
[src/resource_paths.rs](../src/resource_paths.rs) must emit roots in that
order. Before the B15 fix it emitted configured packages before all
top-level roots, inverting ranks 0–3 vs 4.

## Upstream cases mapped

| Upstream file / case | Rust / differential evidence |
| --- | --- |
| `resource-loader.test.ts`: should prefer project resources over user on name collisions | Reference script cases 1–2; Rust regression (project skill + prompt beat package and user) |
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
| Session dir: CLI > `PI_CODING_AGENT_SESSION_DIR` > settings `sessionDir` (project over global) > default | `src/startup_session.rs:resolve_launch_paths` and `Session::directory` |
| `PI_OFFLINE` truthiness (`1`/`true`/`yes`, case-insensitive) in `main.ts:isTruthyEnvFlag` | `resources::offline` |

## Invalid configurations

- Broken `settings.json` in either scope: startup continues with defaults /
  the other scope, prints `Warning: Invalid settings file <path>: …` once,
  and strict writers (`update_json` via `config`) refuse to overwrite it.
- Broken `models.json`: parse/schema error is surfaced as
  `Failed to parse models.json:` / `Invalid models.json schema:` with the
  file path; listing recovers (see Rust test above).
- Invalid trust store (non-object, or values other than boolean/null):
  `saved_trust` returns `Invalid trust store`; upstream `readTrustFile`
  throws the equivalent `Invalid trust store <path>: …`.
- Invalid package manifest JSON: package resource collection treats a
  missing/unparseable `package.json` as no `pi` manifest for conventional
  discovery; extension package parse failures are reported by the
  extension loader (existing package tests).

## Remaining gaps

- Native Windows trust prompt, session-dir, and file-URL behaviour are
  code-mapped (`cfg(windows)` paths in `path_input`) but not executed on
  native Windows in this assignment; macOS is the executed platform.
- Self-update / install-method detection in upstream `config.test.ts`
  (`detectInstallMethod`, npm/pnpm/yarn/bun prefixes) is a distribution
  concern owned by the distribution assignment, not B15.
- The public `SettingsManager` class is available from the extension-host
  `@earendil-works/pi-coding-agent` module and backs the in-memory and
  filesystem storage used by extensions and SDK packages. The native Rust
  config paths remain authoritative for CLI and resource loading. Pi 1.0.0's
  original 51-case settings-manager suite is run through the real extension
  host in `tests/reference/upstream-suites/DF71-public-settings-manager.json`.
