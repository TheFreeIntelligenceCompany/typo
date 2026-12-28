# STORY-052 walk report, run 2 (live, real model)

Verdict: warn
Terminal size(s): 100x30
Binary: target/debug/typo (HEAD). Walker w5.

Run-1 findings: 5 fixed, 1 open, 0 unverified. New findings: 5.

Walked with `env -i` and empty agent dirs, then `--offline`. Real binary, no key.

Run-1 re-checks: F-052-001 (layout collapse after /bug) fixed: after the offline refusal and after Export as Zip the Welcome card and footer stay in place. F-052-002 (summary question naming `unknown`) fixed: Step 2 now goes straight to `Summary: none`. F-052-003 (silent /logout) fixed: `No stored credentials to remove. /logout only removes credentials saved by /login; environment variables and models.json config are unchanged.` F-052-004 (export path clipped) fixed at 100 cols: path wraps onto the next line. F-052-005 (/tree modal on an empty session) fixed: prints `No entries in session`. F-052-006 still open: launching on an empty dir writes `auth.json` (`{}`) and `settings.json` (`lastChangelogVersion`); closing a wizard did not add models.json.

Story steps: `/foo` gives the exact warning; `//foo` and `hello` both give a missing-key error and a usable prompt; `/model` opens the Provider & Model Setup list and Esc prints `No models available. Run /setup or /provider ...`; `/fork` -> `No messages to fork from`; `/copy` -> `No agent messages to copy yet.`; `/provider` > Add custom provider > `my-local` > Step 2 > Esc left no models.json; `/theme` Esc left settings.json unchanged; `--offline` skipped onboarding; `/bug` Upload Report gave `Uploading bug reports requires online mode. Use Export as Zip instead.`; Export as Zip wrote a zip into the cwd.

New problems: `/clone` renders its message inside the editor frame (see finding 1). Missing-key text says `selected model` when no model is selected. Offline `/bug` still defaults to `Upload Report` and describes sending to radius.pi.dev. Resizing the window clears the `Bug report exported to:` path, which then cannot be recovered. The zip is named `pi-bug-report-<uuid>.zip` and the form says reports go to "the Pi developers at Earendil" in a product called typo.

Not walked: `/login` and `/trust` Esc flows, Ctrl+C/Ctrl+D wizard cancel variants, corrupt settings.json, `!env` offline env vars.

Flow log: story steps ~25, needed ~28.
