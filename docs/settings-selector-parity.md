# `/settings` selector parity — Pi 1.0.0

The comparison runs the Rust and official Pi 1.0.0 selectors in fresh PTYs with matching settings, then checks changed values on disk and after restart. It also exercises the conditional image controls.

```sh
cargo build --locked
python3 tests/reference/settings-selector-parity.py --port "$PWD/target/debug/pi-port" --pi "$PI_BINARY"
python3 tests/reference/fullscreen-mouse-parity.py "$PI_BINARY" "$PWD/target/debug/pi-port"
```

## Exposed rows

Rows appear in this order, matching Pi's supported subset. Values are persisted
under the global user settings file (`$PI_CODING_AGENT_DIR/settings.json`).
"Next render" means the already-running UI picks the value up on its next
editor/transcript refresh; "next startup" means the value is read when the
process starts.

| Label | JSON path | Values (default) | Effect |
| --- | --- | --- | --- |
| Auto-compact | `compaction.enabled` | `true`, `false` (`true`) | Immediately updates compaction enablement through `EnabledSetting`; next turn uses it. |
| Show images | `terminal.showImages` | `true`, `false` (`true`) | Immediately updates the `showImages` value passed to image-aware tool/extension renderers. The native transcript does not paint inline images, so this is a compatibility metadata control rather than a native image view toggle. Only shown when the terminal reports image support. |
| Image width | `terminal.imageWidthCells` | `60`, `80`, `120` (`60`, floored at `1` on load) | Immediately updates the `imageWidthCells` value passed to image-aware tool/extension renderers. Only shown when the terminal reports image support. |
| Auto-resize images | `images.autoResize` | `true`, `false` (`true`) | Immediately updates image resize behaviour for subsequent image sends. |
| Block images | `images.blockImages` | `true`, `false` (`false`) | Immediately prevents/allows image content being sent to providers. |
| Skill commands | `enableSkillCommands` | `true`, `false` (`true`) | Immediately updates skill-command registration for the current session. |
| Show hardware cursor | `showHardwareCursor` | `true`, `false` (`false`, `PI_HARDWARE_CURSOR=1` at startup) | Next render; every frame still parks the caret on the input cell, then shows or hides the terminal cursor (`?25h`/`?25l`) like upstream. |
| Editor padding | `editorPaddingX` | `0`, `1`, `2`, `3` (`0`) | Next render; the editor is reconfigured before the next prompt. |
| Output padding | `outputPad` | `0`, `1` (`1`) | Next render/redraw of user, assistant, and thinking output. |
| Autocomplete max items | `autocompleteMaxVisible` | `3`, `5`, `7`, `10`, `15`, `20` (`5`, clamped `3..=20` on load) | Next render; the completion menu reads it before the next prompt. |
| Clear on shrink | `terminal.clearOnShrink` | `true`, `false` (`false`, `PI_CLEAR_ON_SHRINK=1` at startup) | Persisted and live-applied. The native renderer clears and repaints its region every frame, so no stale rows survive a shrink and the setting has no visible effect. |
| Terminal progress | `terminal.showTerminalProgress` | `true`, `false` (`false`) | Immediately reconfigures OSC 9;4 progress emission. |
| Steering mode | `steeringMode` | `one-at-a-time`, `all` (`one-at-a-time`) | Immediately updates queue delivery for subsequent steering messages. |
| Follow-up mode | `followUpMode` | `one-at-a-time`, `all` (`one-at-a-time`) | Immediately updates queue delivery for subsequent follow-up messages. |
| Transport | `transport` | `sse`, `websocket`, `websocket-cached`, `auto` (`auto`) | Immediately updates the live connection and is used by the next provider request/restart. |
| HTTP idle timeout | `httpIdleTimeoutMs` | `30000`, `60000`, `120000`, `300000`, `0` (`300000`) shown as `30 sec`, `1 min`, `2 min`, `5 min`, `disabled` | Immediately updates the live connection timeouts and future requests. |
| Cache warming | `cacheWarming` | `off`, `streaming`, `idle` (`streaming`) | Immediately reconciles the cache warmer. |
| Hide thinking | `hideThinkingBlock` | `true`, `false` (`false`) | Immediately updates transcript rendering for new/redrawn messages. |
| Quiet startup | `quietStartup` | `true`, `header`, `false` (`false`) | Updates startup flags immediately; the visible effect is on the **next startup** (`true`: no header/details, `header`: header only, `false`: full startup details). |
| Default project trust | `defaultProjectTrust` | `ask`, `always`, `never` (`ask`) shown as `Ask`, `Always trust`, `Never trust` | Updates trust fallback immediately for undecided projects; read on the next startup. Loaded from **global** settings only, matching Pi. |
| Double-escape action | `doubleEscapeAction` | `tree`, `fork`, `none` (`tree`) | Next double Escape on an empty editor. |
| Tree filter mode | `treeFilterMode` | `default`, `no-tools`, `user-only`, `labeled-only`, `all` (`default`) | Next `/tree` invocation. |
| TUI mode | `tuiMode` | `regular`, `fullscreen` (`fullscreen`) | Immediately switches the editor/alternate-screen mode after `/settings` returns, prints ` TUI mode: <mode>`, recreates the editor, and redraws the transcript. Also the startup default when `--tui-mode` is absent. |
| Fullscreen exit output | `fullscreenExitOutput` | `transcript`, `resume-hint` (`transcript`) | Next fullscreen exit. |
| Fullscreen scrollbar | `fullscreenScrollbar` | `auto`, `always`, `hidden` (`auto`) | Next render; the editor scrollbar is reconfigured before the next prompt. |
| Fullscreen copy on select | `fullscreenCopyOnSelect` | `true`, `false` (`true`) | Immediately changes whether releasing a fullscreen drag selection copies it: `pbcopy`/`clip`/`xclip`/`termux-clipboard-set` when available, otherwise OSC 52. |
| Fullscreen wheel scrolling | `fullscreenWheelScrollLines` | `auto`, `1`, `2`, `3`, `5`, `10`, `<current>` (`auto`, clamped `1..=100` on load) | Immediately changes lines per mouse-wheel report in fullscreen; `auto` accelerates fast spins, matching upstream `WheelScrollAccelerator`. |
| Theme | `theme` | dynamic: `system`, `<current>/<current>`, `dark`, `light`, ordinary theme names | Immediately updates the settings theme and clears an extension-selected active theme; next render uses it. |

Theme values build from the current explicit or extension theme. An explicit
`a/b` theme appears as that value; otherwise the automatic value is rendered as
`<current>/<current>`. Custom theme files without `/` are appended.

## Conditional and platform conditions

- **Show images** and **Image width** are present only when the terminal looks
  image-capable. Detection mirrors Pi: `TMUX`/`tmux`/`screen` disable it;
  kitty, ghostty, WezTerm, Warp, iTerm2, and their feature environment variables
  enable it.
- **Editor padding**, **Autocomplete max items**, and **Skill commands** are
  compiled only for Unix/Windows, matching the terminal-mode code paths.
- **Default project trust** deliberately reads only global settings. A project
  `.pi/settings.json` value does not override it, matching Pi.

## Persistence and live state

Each change writes one nested value with `update_global_settings`, preserving
unrelated keys and creating missing parent objects. After a successful write,
the live `AgentSettings` value is mutated so the row reflects the chosen value
even when a project setting would otherwise win on a later load. Theme changes
also clear the extension-selected active theme.

`Auto-compact` is special-cased through `EnabledSetting::set`, which preserves
the user/project layering semantics. Extension-visible settings changes are
published through `settings_changed` with the changed JSON path.

## Remaining controls

These Pi controls still require implementation and verification.

| Pi control | Why absent |
| --- | --- |
| Mermaid rendering | No Mermaid renderer in the native transcript. |
| Cache-miss notices | No cache-miss notice UI. |
| Collapse changelog | No changelog auto-display/collapse state to control. |
| Install telemetry | Native build has no install telemetry or update-install prompt. |
| Warnings toggles | No corresponding startup warning subsystem/toggles. |
| Per-model thinking overrides | Native thinking selection is session/model-driven without Pi's per-model override table. |

## Fullscreen mouse controls

Mouse reporting is enabled only while the fullscreen editor owns the terminal.
Entering writes `\x1b[?1049h\x1b[?7l` plus `?1003h?1006h` (all-motion SGR) and
leaving disables the reports, restores autowrap (`?7h`), and shows the cursor
again. tmux, zellij, and screen get button-motion-only reporting (`?1000h`),
matching upstream. Selectors and the inline editor never emit mouse sequences.
The first fullscreen frame is painted at the height the draw loop uses, so the
prompt box is appended without scrolling the transcript and mouse rows line up
from the first click.

Wheel reports (SGR and legacy X10) map to `WheelScrollLines`: negative is up,
SGR modifier bit 8 (Alt) multiplies by five, and `auto` uses upstream's
accelerator constants (100 ms reference gap, 200 ms gesture gap, 5 ms burst
gap, six-line cap).

Selection is character-granular inside the transcript: press starts at the
cell, motion extends, and release copies when `fullscreenCopyOnSelect` is on.
Highlights are painted with `\x1b[7m` and rows that do not hold the focus are
padded to the right edge, like upstream. The selection survives typing and is
replaced on the next press. Copy feedback is the upstream reverse-video flash
(` Copied! `, one second, five seconds for errors) instead of an inline print.

Deliberate gaps: word/line selection, double- and triple-click, URL click
activation, right-click paste, and auto-scroll when dragging past the viewport
edges are not implemented. Copying itself uses the native clipboard helpers, or
OSC 52 when connected over SSH or when no helper exists.

`tests/reference/fullscreen-mouse-parity.py` compares wheel deltas and
drag-selection cells against Pi 1.0.0 and verifies the port's OSC 52 payload
and `Copied!` flash. The copy step stays port-only: Pi's darwin build writes
NSPasteboard through a native helper, so a shared run would clobber the real
clipboard.

## Theme navigation

Pi opens a submenu with separate choices for light and dark terminal appearances. The Rust selector cycles through the available theme values in a single row. The direct comparison checks persistence of an explicit theme. Submenu navigation, preview and configuring the automatic pair still need comparison.
