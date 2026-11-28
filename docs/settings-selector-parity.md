# `/settings` selector parity — Pi 1.0.0

The comparison runs the Rust and official Pi 1.0.0 selectors in fresh PTYs with matching settings, then checks changed values on disk and after restart. It also exercises the conditional image controls.

```sh
cargo build --locked
python3 tests/reference/settings-selector-parity.py --port "$PWD/target/debug/pi-port" --pi "$PI_BINARY"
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
| Editor padding | `editorPaddingX` | `0`, `1`, `2`, `3` (`0`) | Next render; the editor is reconfigured before the next prompt. |
| Output padding | `outputPad` | `0`, `1` (`1`) | Next render/redraw of user, assistant, and thinking output. |
| Autocomplete max items | `autocompleteMaxVisible` | `3`, `5`, `7`, `10`, `15`, `20` (`5`, clamped `3..=20` on load) | Next render; the completion menu reads it before the next prompt. |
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
| Default thinking level per model | `modelThinkingLevels` | `none`, `N configured` (default `none`); a two-step submenu sets or clears one exact `provider/modelId` key | Persists immediately and applies to the current session when the edited model is active. See [settings-thinking-parity.md](settings-thinking-parity.md). |
| TUI mode | `tuiMode` | `regular`, `fullscreen` (`fullscreen`) | Immediately switches the editor/alternate-screen mode after `/settings` returns, prints ` TUI mode: <mode>`, recreates the editor, and redraws the transcript. Also the startup default when `--tui-mode` is absent. |
| Fullscreen exit output | `fullscreenExitOutput` | `transcript`, `resume-hint` (`transcript`) | Next fullscreen exit. |
| Fullscreen scrollbar | `fullscreenScrollbar` | `auto`, `always`, `hidden` (`auto`) | Next render; the editor scrollbar is reconfigured before the next prompt. |
| Theme | `theme` | persisted setting: `system`, `dark`, `light`, a custom theme name, or an automatic `light/dark` pair | Opens the theme submenu. Single-theme Enter and automatic Apply save immediately, clear an extension-selected active theme, and repaint on the next render. Highlighting previews the theme without writing settings; Esc restores the previous one. |

The theme row shows the effective theme: an extension-selected active theme,
otherwise the persisted setting. The submenu lists `system` and `automatic` first, then sorts the available named themes. A saved automatic pair appears as `light/dark`.

## Conditional and platform conditions

- **Show images** and **Image width** appear for the Kitty protocol in both modes and for the iTerm2 protocol in regular mode. Pi disables iTerm2 images on the alternate screen. An explicit `terminal.images` setting takes precedence over `PI_IMAGE_PROTOCOL`, which in turn takes precedence over terminal detection. Auto-resize and block-image settings appear in both modes regardless of the image protocol.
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
| Hardware cursor | Native editor draws a software cursor and does not switch cursor rendering modes. |
| Clear-on-shrink | No clear-on-shrink status-region behaviour to configure. |
| Fullscreen copy on select | Fullscreen renderer has no mouse reporting, drag selection, or OSC 52 selection-copy path. |
| Fullscreen wheel scrolling | Fullscreen renderer has no mouse-wheel input path; scrolling uses keys. |

## Per-model thinking submenu

Enter on **Default thinking level per model** opens Pi's two-step stepped
submenu: a searchable model list, then the model's supported thinking levels
plus a clear row. The model key is the exact `provider/modelId` reference. The
submenu and its request-level effects are covered by
[settings-thinking-parity.md](settings-thinking-parity.md).

## Theme navigation

The theme submenu matches Pi's two-mode selector:

- **Single theme** lists `system`, `automatic`, then every theme Pi can load.
  Moving the cursor previews each theme; Enter saves it and returns to
  `/settings`. Esc cancels the preview without writing `settings.json`.
- **Automatic theme** edits separate `Light theme` and `Dark theme` values,
  previewing the temporary `light/dark` pair as each half changes. `Apply`
  persists the pair. `Change mode` returns to the single-theme list using the
  half active for the current terminal appearance. Esc inside a light or dark
  picker returns to the staged pair. Esc from the automatic menu discards that
  pair and restores the previously persisted theme.

The [theme automatic comparison](../tests/reference/theme-automatic-parity.py)
checks preview colors, Apply, Cancel, restart, wrapping an 18-entry list, and switching back to the active half of a distinct light/dark pair. It exercises the `COLORFGBG` fallback with terminal background replies disabled.

```sh
python3 tests/reference/theme-automatic-parity.py \
    --port "$PWD/target/debug/pi-port" --pi "$PI_BINARY"
```
