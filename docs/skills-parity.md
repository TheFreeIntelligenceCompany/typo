# Skills parity (C15)

Case mapping from pinned Pi 1.0.0 (`/tmp/pi-v100-tag-current`) to this port.
Executable evidence:

- `tests/reference/skills-parity.py` — differential probe. It runs both
  binaries against the same isolated fixture tree and compares RPC skill
  commands/provenance, the generated skills system-prompt section, and
  `/skill:name` expansion in the provider payload.
- `tests/resources.rs` — `skills_match_reference_expectations`,
  `explicit_skills_inherit_discovered_provenance_and_report_bad_paths`,
  `explicit_skill_fallbacks_follow_pi_source_roots`,
  `skill_metadata_warnings_preserve_usable_skills_and_skip_plain_markdown`.
- `tests/terminal.rs` — `startup_surfaces_ordered_skill_diagnostics_even_when_quiet`,
  backed by `tests/fixtures/skill_diagnostics.py`.

The official binary is run first for the differential; the Rust binary is then
run with identical inputs. The recorded reference results are asserted in the
script and run directly in the Rust-only regression.

## Upstream cases mapped

| Upstream case | Evidence |
| --- | --- |
| `skills.test.ts`: discover user and project skills, direct root markdown, and nested skills | Reference script command set; prompt section; Rust discovery regressions |
| `skills.test.ts`: declared `SKILL.md` stops recursion; nested plain markdown only in `.agents` mode | Reference script (Pi mode: `top` loads, nested `deep` does not); direct `.agents` comparison during this work; Rust `Scan::PiRoot`/`Declared`/`AgentsRoot`/`AgentsChild` |
| `skills.test.ts`: `.gitignore` / `.ignore` / `.fdignore` hide skills | Reference script `.gitignore` case; `ignore_files_apply_to_templates_and_nested_skills` |
| `skills.test.ts`: frontmatter fallbacks, XML escaping, unknown fields, multiline descriptions | Reference script prompt section; `skills_use_yaml_metadata_xml_escaping_and_explicit_invocation` |
| `skills.test.ts`: invalid names still load with diagnostics; missing descriptions are skipped; malformed `SKILL.md` warns | PTY fixture diagnostic order/messages; `skill_metadata_warnings…` |
| `skills.test.ts`: `disable-model-invocation` hides from prompt but keeps `/skill:` invocation | Reference script (`manual` absent from section, still expandable) |
| `skills.test.ts`: unknown `/skill:` text stays literal | Reference script `/skill:missing` payload |
| `sdk-skills.test.ts`: resource-loader skill list and prompt exposure | Covered by the same discovery and prompt-section path as the reference script; no separate SDK-only surface was added |
| `2781-skill-collision-precedence.test.ts`: first-loaded skill wins and collision is reported | Collision PTY fixture (`[Skill conflicts]`, `same` winner, skipped loser); command set in reference script |
| `resource-loader.test.ts`: project/user precedence, trust, `--no-skills` + explicit paths | `explicit_skills_inherit_discovered_provenance…`; reference/provenance probes |
| `autocomplete-skill-slash.test.ts`: slash command source comes from loaded skill commands | RPC `get_commands` command set in reference script (the autocomplete UI itself is not exercised) |

## Behaviour implemented

- Discovery follows OS directory order (`read_dir` / `readdirSync`); skill
  paths are no longer sorted.
- Skill commands are exposed through RPC with Pi-compatible `sourceInfo`.
- Explicit `--skill` paths:
  - inherit `auto`, scope, origin, and `baseDir` only when Pi's automatic
    discovery recorded that exact file (including package/local sources);
  - fall back to `local`/`user` or `local`/`project` for paths below
    `<agent>/skills` and `<cwd>/.pi/skills`, with the skill directory as
    `baseDir`;
  - fall back to `local`/`temporary` elsewhere;
  - report `skill path does not exist` and
    `skill path is not a markdown file` as diagnostics.
- Missing descriptions emit `description is required`; invalid names emit the
  same length/character/hyphen diagnostics as Pi. A skill is not loaded after
  a missing description, even though name diagnostics are still emitted.
- Non-declared plain markdown without a description is skipped silently, as
  in Pi. Parse errors are reported only for `SKILL.md`; read errors are
  reported for any skill file.
- Interactive startup prints ordered `[Skill conflicts]` entries after the
  resource listings, including when `quietStartup` is true. Collisions are
  grouped first, with winner and `(skipped)` loser lines.
- `formatSkillsForPrompt` output is wrapped in the same `<skills>` section and
  omits disabled skills; `/skill:name` expansion uses the same skill body and
  location format.

## Remaining gaps

- **Ignore-rule edge cases**: common `.gitignore`/`.ignore`/`.fdignore`
  patterns, negation, leading `/`, directory patterns, and escapes are
  implemented and the common case is differentially tested. The full
  `ignore` npm package grammar is not exhaustively replicated; whitespace-
  prefixed comments, escaped leading `!`/`#`, and unusual character-class or
  glob combinations remain unverified.
- **Package-root explicit skills**: explicit paths inherit provenance from
  top-level project/user roots and local settings entries. Exact provenance
  for a path beneath a configured package root is not separately
  differentially tested.
- **Native Windows**: discovery, provenance, and PTY evidence were executed on
  macOS; the code paths are platform-neutral but native Windows was not run.
