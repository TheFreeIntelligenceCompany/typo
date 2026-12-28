# TUI visual pass, 2026-12-06

Scope: typo's interactive TUI, every dialog and screen at 100x30, 40x15 and 30x10,
driven through tmux in the boat.dev sandbox (Linux, OpenRouter `openai/gpt-4o-mini`).
Three inspectors captured and rendered each screen:

- va: the transcript, approvals and onboarding;
- vb: command dialogs;
- vc: sessions and fullscreen.

Findings are in `pages/va-findings.md`, `pages/vb-findings.md` and `pages/vc-findings.md`.
Design-level clusters went to one Opus design pass (`decisions/2026-12-06.md`). The lead
implemented them and checked every changed screen by rendering it.

The external second opinions (MUSE, Gemini) and the separate verifier agents were not run.

## Counts

| Inspector | Findings | Fixed | Partly fixed | Kept (Pi parity or by design) | Open |
|---|---:|---:|---:|---:|---:|
| va (transcript, approvals, onboarding) | 23 | 12 | 0 | 2 | 9 |
| vb (command dialogs) | 24 | 13 (VB-12 and VB-19 through the system-palette fix) | 1 (VB-07) | 0 | 10 |
| vc (sessions, fullscreen) | 18 | 10 | 1 (vc-13) | 1 | 6 |

Each findings file ends with a "Dispositions" table, which is the record behind these counts. `decisions/2026-12-06.md` has an "Implementation status" table for the design clusters.

## What changed, by surface

- **Approvals:**
  - Edits show as `- old` / `+ new` lines.
  - Short dialogs keep the command row.
  - Hidden commands start on Deny.
- **Trust prompt:**
  - Lists plain project settings.
  - Keeps its explanation at 40x15.
- **Narrow dialogs:**
  - Selector hints drop the arrow-key part first.
  - Titles keep their `(k/N)` count.
  - `/theme` and `/shells` fit at 30x10.
  - The `/model` box leaves no ghost corner after a resize.
  - `/help` stacks its rows below 60 columns.
- **Session views** (Pi parity):
  - `/resume` shows `◉`/`○` scopes, `Name:` and `Sort:`.
  - `/fork` uses Pi's layout.
  - The rename and label inputs show what they are naming.
  - `/tree` uses Pi's role colours and puts labels before the text.
- **Goal mode:** the injected prompt shows as one `◆ Goal: <objective>` line, live and in lists.
- **Themes:**
  - In terminals that do not report a background, the system theme uses the terminal's palette.
  - The curated scrollbars meet 3:1 contrast.
  - The first-run picker shows a real colour chip for each mode.
- **Smaller fixes:**
  - `/hotkeys` survives a resize.
  - `/tasks` with no tasks prints one line.
  - `/todo add` prints only the added item.
  - The custom-provider wizard shows a cursor and "Enter next".
  - In the slash popup, `/re` lists `/rename`, `/resume` and `/reload` before `/referrals`.

## Verification

- **Automated checks** (one run each, in the sandbox):
  - lib: 945;
  - rpc: 169;
  - sessions: 34;
  - terminal: 55;
  - slash_commands: 2.
- **The three OAuth terminal tests** fail under `--test-threads 2` and pass serially. This is a known load flake.
- **Platform CI** (five jobs) is dispatched on each push.
- **Live checks:** every changed screen was captured in tmux, rendered to PNG and inspected.

## Not verified

- **Fullscreen scrollbar timing:** the decision asks that the thumb appear within 300 ms of PageUp. This was not checked.
- **Terminals that do report a background** (an OSC 11 reply): they use the generated palette, which is unchanged. Only tmux without a reply was observed.

## Deferred

| Id | Problem |
|---|---|
| VB-07 | Some list rows (settings labels, model ids) are still cut without "…" at 30 columns |
| VB-14, VB-15 | `/tasks` at 30x10 and the empty `/shells` output box |
| VB-17 | `/scoped-models` has no position count |
| va-03 | `/goal stop` takes effect only after the current turn |
