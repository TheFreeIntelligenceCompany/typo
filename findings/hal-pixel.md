# Pixel-perfect review of typo 0.1.26 (hal)

Paths below: shots are under `~/develop/typo-lab/naive/users/`; source is under `~/develop/typo-ux/src/` unless it starts with `assets/`.
Checker: `~/develop/typo-lab/naive/hal_check.py file.ans...` (snap helper `hal_snap.sh`, theme sweep `hal_themes.sh`). Positions are terminal cells, 1-based rows. Source lines come from reading the code; no fix was built or tested.

## Severity list

No blockers.

### Major

M1. **Resizing leaves old rows on screen.** Every dialog. 100x30 <-> 80x24 / 60x18, obsidian and paper.
- Measured: row 1 keeps a previous frame (ghost `╭ Connect a provider (1/129) ───`, `│ → moonshotai/kimi-k2.6  MoonshotAI: Kimi K2.6 · d`, or `│ OpenRouter   account or key │`). It survives later redraws and, after growing back, columns 81-100 of that row are not painted in the canvas colour. Expected: every row outside the box is blank.
- Shots: hal1/shots/ob2-80x24.png, hal1/shots/groqerr-100x30.png, hal2/shots/model-60x18.png.
- Source: modal.rs:148-150. `CLEARED` stays true across a resize, so only the old box rows are blanked.
- Fix: keep `(term.width, term.height)` next to `ON_SCREEN`; when it differs, blank `1..term.height+1`.
- Related: the approval dialog (`over_chat`) does not reflow the chat below it after a resize (`…users/hal3/projec`, `execute it exactly as`). hal3/shots/approve-60x18.png. Repaint the transcript on resize while the dialog is open.

M2. **`/skills` + Enter runs an unrelated skill and spends money.** 100x30, paper.
- Typed `/skills`, pressed Enter once; `/skill:sandbox-migrate-to-next` was submitted and the model started running bash. Expected: `Unknown command "/skills"`, or `/panel skills`.
- Shot: hal3/shots/skills.png. Source: editor.rs:2950-2961 (Enter submits the highlighted fuzzy match); editor_completion.rs:493-512 ranks skills for any query; editor_completion.rs:475 already guards one such case (`claude`).
- Fix: Enter applies a match only when it is a prefix of the command name; a fuzzy `skill:` match needs Tab. Add `/skills` as an alias of `/panel skills`.
- Caveat: the lab home sees 100+ skills from the real `~/.agents`, so which skill wins depends on what is installed.

M3. **NO_COLOR has no effect in the interactive UI.** 100x30, paper.
- Launched with `NO_COLOR=1`: home, slash menu, model, settings, theme and permissions are all fully coloured. Expected: no SGR colour.
- Shots: hal4/shots/nc-home.png, hal4/shots/nc-settings.png.
- Source: interactive/markdown.rs:209-213 sets `styled` back to true on a TTY (comment says this copies Pi). markdown.rs:148 honours it elsewhere.
- Fix: delete lines 211-213, or keep them and document that NO_COLOR is ignored in the TUI. Owner decision, because the code is deliberate.

M4. **Session list and tree show raw skill XML.** All sizes.
- Text: `→ <skill name="sandbox-migrate-to-next" lo…`, `• user: <skill name="sandbox-migrate-to-next" location="/Users/…`. Expected: `/skill:sandbox-migrate-to-next` (the chat already shows that).
- Shots: hal3/shots/sessions-100x30.png, hal3/shots/tree-full-100x30.png.
- Source: the block is built at skills.rs:638; printed by interactive/tree.rs:212 (area) and the session row in session_picker.rs.
- Fix: one helper that turns a leading `<skill name="X"…>…</skill>` into `/skill:X <rest>`, used by both lists.

M5. **Command output is not re-wrapped on resize.** `/help`, 100x30 -> 80x24.
- Rows wrap by terminal cut: `sessions`, `subagents`, `session`, `/redeem, /invite,` land in column 1. Growing 80 -> 120 keeps the 80-column wrap. Fresh output at any width is correct.
- Shot: hal3/shots/help-80x24.png. Source: interactive.rs:3488 (`row` wraps once, at print time) and the stored notice path (editor_viewport.rs:590-600).
- Fix: store the help as a notice that is rendered from width on every reload.

M6. **Borders and dividers are close to invisible.** All sizes. Expected at least 3.0.

| Theme | Element | Colour | Ratio | Source |
|---|---|---|---|---|
| freepi-day | input rules | #e6e6e3 on white | 1.25 | assets/export/freepi-day.css:2 |
| freepi | input rules | #2c2c32 | 1.43 | assets/export/freepi.css:2 |
| paper | input rules, banner | #c9c3b8 | 1.62 | assets/export/paper.css:2 |
| freepi-day | dialog box | #b9b9b4 | 1.97 | assets/export/freepi-day.css:3 |
| obsidian | input rules | #384354 | 2.10 | assets/export/obsidian.css:2 |
| freepi | dialog box | #4a4a52 | 2.27 | assets/export/freepi.css:3 |

- Shots: hal2/shots/freepi-day-chat.png, hal2/shots/sheet-fp.png.
- Fix (`--border` / `--borderAccent`): freepi-day `#94948e`; paper `#8f887b`; freepi `#5e5e68` / `#6b6b75`; obsidian `#556277`. Check each with the checker.
- Text just under 4.5: selected row blue on #e6eefe 4.44 (freepi-day); green `assistant:` on the selected tree row 4.11 (paper); selected row in `/theme light` 4.38.

### Minor

| # | Screen, size, theme | Measured -> expected; exact text | Source | Exact fix | Picture |
|---|---|---|---|---|---|
| m1 | Slash menu with skills, 100x30, freepi-day | description starts at col 27, 22, 30, 28, 24 -> one column; `skill:agentmail-toolkit  [p] Add…` | editor_completion.rs:1148,1158 | pad to the longest visible label (cap 30) instead of 16 | hal2/shots/slash-skill-100x30.png |
| m2 | Slash menu | `[p]` is unexplained | editor_completion.rs:247-258 | drop the tag, or write `project ·` | same |
| m3 | Slash menu | 5 rows, no count or "more" mark -> `(1/N)` as dialogs have | editor_completion.rs:1121-1170 | append a muted `  1/N` row | hal2/shots/slash-100x30.png |
| m4 | Slash menu, 80x24 and 100x30 | `…nord, paper,…` cut inside a list of themes | editor_completion.rs theme entry | `[name] — Change the colour theme` | hal2/shots/slash-100x30.png |
| m5 | Panel Now, 100x30 only (fits at 80 and 60) | `Run everything without ask…` | interactive/panel/now.rs:97-99; view.rs:141 | use a short label here, e.g. `never ask` | hal3/shots/panel-100x30.png |
| m6 | Panel Skills vs every dialog | description column moves per row | interactive/panel/view.rs:137-150 | align notes to the longest title in the list | hal3/shots/panel6.png |
| m7 | Panel Now footer and cost | `$0.0047`, `$0.01`, `$0.00`, footer `$0.014` / `$0.000` | panel/now.rs:182; footer.rs:609 | one formatter, 3 decimals | hal3/shots/panel-100x30.png |
| m8 | Trust dialog, 100x30 | single word `it.` on its own line | session_picker.rs:781 | `Do you trust this project? Trusting it lets Typo load and run what is in it.` (76 cells) | hal1/shots/own-100.png |
| m9 | Provider picker and first-run colour mode | `(1/129)`, `(1/7)` beside `Step 1 of 2` elsewhere; `Color Mode (1/7)` reads as step 1 of 7 | interactive/settings/theme.rs:230; interactive/auth.rs:901 | hide the position on the first-run screen | hal1/shots/providers-100x30.png |
| m10 | First-run preview | indents: prompt col 3, prose and code col 1, diff col 3 -> follow the real transcript | interactive/settings/theme.rs:309-312 | use the same indent as the chat tool block | hal1/shots/providers-100x30.png |
| m11 | Theme names | first run `Obsidian`, `Freepi Day`; `/theme` `obsidian`, `freepi-day`; product is `FreePi`, art says `by Freepi`; descriptions differ between the two pickers | canvas.rs:103-115; interactive.rs:3588 | one table for name and description; write `FreePi` | hal2/shots/theme-100x30.png |
| m12 | Thinking pickers | `→ ✓ medium …tokens) default` vs model picker `· default`; per-model step 2 is `→   off` (3 spaces) | session_picker.rs:1371; settings_thinking.rs:195 | `· default`; drop the empty check column when nothing is checked | hal2/shots/thinking-100x30.png |
| m13 | Titles | `Thinking Level`, `Per-Model Thinking Level`, `Resume Session`, `Session Tree` vs `Select model`, `Connect a provider` | lib.rs:336; settings_thinking.rs:147,195; interactive/tree.rs:457 | sentence case | several |
| m14 | Tree title | `Session Tree   default` (3 spaces) | interactive/tree.rs:457,553 | `Session tree · default` | hal3/shots/tree-full-100x30.png |
| m15 | Caution dialogs | orange border, blue title | modal.rs:119 | use the tone colour for the title | hal1/shots/trust-60x18.png |
| m16 | Approval | title `Allow bash to run this command?`, chat says `Bash` | permissions.rs:1784,2014 | `Allow Bash…`, `Allow Bash for this session` | hal3/shots/sheet-ap.png |
| m17 | Settings | values `true/false`, `on/off`, `Ask` vs `ask` | interactive/settings.rs | `on`/`off` everywhere, lower case | hal2/shots/settings-100x30.png |
| m18 | Chat after parallel agents | two boxes report the same run: `Parallel tasks · 2/2 completed · 1.0s` (rows `worker`, pad 2) then `Agents All done · 2 done 0:00` (names, pad 1), no blank row above the second | interactive/transcript.rs:438; interactive/tasks.rs:1290 | do not draw the live box once the batch is done; the receipt stays | hal3/shots/agents-chat.png |
| m19 | Agents heading | `All done · 2 done` says it twice | interactive/tasks.rs:265-275 | `2 done` | hal3/shots/agents-tab-100x30.png |
| m20 | Thinking vs answer, paper | differs only by #4e5563 vs #1a1c20, no label or italic | interactive/transcript.rs:1881 (area) | italic, or a muted `Thinking` line | hal2/shots/chat-100x55.png |
| m21 | Chat error | `Error: 400: nope/nope-9 is not a valid model ID` gives no next step; banner still shows a green `●` | interactive/transcript.rs:137-140 | append `Pick another with /model.` for model errors | hal4/shots/badmodel-100x30.png |
| m22 | Provider menus | `Log out of a provider` / `Remove` / `/logout`; `Options` is a vague title with `API format · …` rows | interactive/auth.rs:1193; provider_setup.rs | one verb (`Remove`); title `Connection details` | hal3/shots/logout.png |

## Shared causes (fix these first)

1. **Nothing tracks terminal size for already drawn content** (M1, approval background, M5).
2. **Theme border tokens were never checked for contrast** (M6). Add one test over `assets/export/*.css`: border >= 3.0, text >= 4.5, including `selectedBg`.
3. **Four separate list renderers** (slash menu, dialogs, panel, help) each pad their two columns differently (m1, m5, m6, part of M5). One "label + note" row function that pads to the longest label covers them.
4. **Stored model-facing text is shown to people** (M4).
5. **Strings written per screen** (m7, m11-m14, m16, m17, m19, m22): one cost formatter, one theme table, sentence case.

## What measured clean

- Dialog boxes at 80x24, 100x30, 60x18 and 120x36: left and right margins equal, edges aligned, 1 cell inner padding, no text touching a border, no line wider than the terminal (apart from the resize cases above).
- Dialog truncation uses `…` consistently.
- Body text contrast passes in obsidian, freepi, paper and freepi-day, apart from the rows listed.

## Not covered

- Themes ember, nord, system, dark, light (light seen only in the picker), and color-blind mode.
- 120x36 only for panel, model picker and help. freepi and freepi-day only for home, chat, slash menu, model, thinking, settings.
- Sign-in flows that open a browser, a successful new key, real MCP servers, a populated MCP or Schedule section, git Changes with a diff, `/tasks` while agents are still running, the FreePi hosted mode and its ads or credits screens.
- Settings sub-pages: only the per-model thinking pages and the theme page were opened.
- Mouse, hover, images, and a real terminal emulator (all captures are tmux; pictures are redrawn from the captures).
- Ignored as lab artefacts: skills from the real `~/.agents` shown as "This project" (the fake HOME causes that).
