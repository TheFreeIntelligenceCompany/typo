# Terminal images

Pi 1.0.0 renders tool-result images as inline Kitty or iTerm2 images and falls
back to a text indicator when the terminal cannot show them. The Rust port
implements both encoders natively and mirrors the same rendering path for
extensions. This document describes the observable behavior and where each
piece is wired.

## Settings and precedence

The stored `terminal` object is read before extensions initialize and again
after project settings are merged. The relevant fields are:

| Setting | Meaning |
| --- | --- |
| `terminal.images` | `"kitty"`, `"iterm2"`, or `false`. `true` or an unknown value leaves auto-detection in charge. |
| `terminal.trueColor` | Boolean override for 24-bit color. |
| `terminal.hyperlinks` | Boolean override for OSC 8 hyperlinks. |
| `terminal.showImages` | Whether images (or their text fallbacks) appear in the transcript. |
| `terminal.imageWidthCells` | Maximum image width in terminal cells. |

`PI_IMAGE_PROTOCOL` (`kitty`, `iterm2`, `none`/`0`) and `PI_TRUE_COLOR` /
`PI_HYPERLINKS` remain environment-level overrides. Stored `terminal.images`
is applied after the environment settings, so it takes precedence over
`PI_IMAGE_PROTOCOL`; see `ImageProtocol::detect` and
`configure_from_settings` in [src/terminal_image.rs](../src/terminal_image.rs).

The official `/settings` selector does **not** expose a protocol, true-color,
or hyperlink row. It exposes `show-images` and `image-width`; those two are
applied live. Protocol/true-color/hyperlink changes are picked up from stored
settings on startup or reload.

## Local media cards

`typo preview` and `/preview` accept project files. Images can be grouped in a grid of up to four. Video previews show up to four sampled frames, audio displays a waveform and progress, and OBJ/STL models use a software rasterizer with a depth buffer. The regular terminal supports keyboard actions. Fullscreen adds click and drag controls. See [the controls](GETTING_STARTED.md#in-terminal-media-preview) and [format limits](CONFIGURATION.md#terminal-media-terminal-images).

The media renderer in [src/media/view.rs](../src/media/view.rs) uses the existing image protocols, with a truecolor half-block fallback for terminals without native images. Text output keeps the filename and available metadata. The transcript can reconstruct a card from a matching local tool result while its file is present. Typo retains up to eight active cards. Previews use up to two thirds of the available rows on ordinary terminals, capped at 24 rows for images and meshes or 18 for video. Narrow previews keep the keyboard hint. The FreePi tool-output preference keeps media controls visible. A click uses the card's checked local paths. Model text cannot register an arbitrary shell command. Audio playback stops when the player exits or its owning session closes.

These controls are specific to local media. Ordinary Pi tool-result images and extension images keep the behavior below.

## Detection and encoders

[src/terminal_image.rs](../src/terminal_image.rs) contains the native port of
the TUI image module:

- `detect_capabilities` / `get_capabilities` negotiate Kitty and iTerm2 from
  the environment, including the tmux hyperlink probe and the `PI_*`
  overrides.
- `encode_kitty` chunks base64 payloads, emits `C=1` when Pi wants Kitty to
  reserve rows, and registers image metadata used to avoid leaking placements.
- `encode_iterm2` emits `inline=1`, the decoded byte size, width/height
  metadata, and the base64 payload.
- `get_image_dimensions` handles PNG, JPEG, GIF, and WebP; the `Image`
  component uses the native `calculateImageCellSize` logic and the Rust
  renderer's width calculation.
- `Image::render_for(images, width)` is the explicit-protocol entry point used
  by the transcript. It does not re-read capabilities behind the caller's
  back.

`effective_capabilities(fullscreen)` is the single layout-aware view: iTerm2
images are dropped while the alternate screen is active, while Kitty remains
available. This is used by both the native transcript and the extension host.

## Transcript behavior

[src/interactive/transcript.rs](../src/interactive/transcript.rs) centralizes
image handling in `Images`:

- `Images::for_agent` snapshots `showImages`, `imageWidthCells`, and the
  unfiltered protocol from the agent settings.
- `protocol_for(fullscreen)` applies `showImages` and the fullscreen
  suppression at render time, so a live layout switch cannot leave a stale
  iTerm2 protocol behind.
- `fallbacks` renders Pi's text form, for example
  `[Image: [image/png] 20x20]`.
- `rendered` gives each image a logical identity (`toolCallId` plus its
  content index) and delegates to `render_tool_image`. The Kitty ID therefore
  survives repeated transcript renders and width changes for the same tool
  result, while identical bytes in different tool results receive different
  IDs.
- `rendered` inserts the same spacer-before-image structure as Pi. Kitty's
  `C=1` reserves one empty row per image row. iTerm2 emits cursor-up on the
  last reserved row and, for multi-row images, leaves one additional empty row
  so the following transcript line cannot overwrite the image.
- `decorate` appends image rows when the protocol is usable, otherwise appends
  the fallback. It is called from the native `tool_result` renderer and from
  the saved/live extension-renderer paths. The fallback is only appended when
  the renderer output does not already contain it.

Fallbacks are therefore shown when images are disabled, when the terminal has
no image protocol, and for iTerm2 in fullscreen mode. They are not inserted
next to a successful Kitty/iTerm2 placement. Fallback text is valid for both
regular and fullscreen mode.

`render_tool_image` caches encoded rows by identity, width, protocol, mime,
payload hash, and maximum cell width. That mirrors Pi's `Image.render(width)`
cache and prevents every streamed update from retransmitting an unchanged
image. `reset_image_lifecycle` clears IDs and cached rows when Pi would mount a
fresh component tree: entering fullscreen, switching modes, and printing the
regular-screen transcript on exit.

For Kitty, supported non-PNG images (JPEG, GIF, and WebP) are decoded and
re-encoded as PNG before transmission, including EXIF orientation, matching
Pi's `convertToPng` path. Unsupported images retain the text fallback.

## Fullscreen Kitty lifetime

[src/editor_viewport.rs](../src/editor_viewport.rs) owns the alternate-screen
image cache. Its `KittyCache` mirrors Pi's `prepareKittyScreen`:

- The first Kitty frame deletes all images (`d=A`). Later frames with uploads
  delete placements (`d=a`) and reuse the cached transmission through a
  placement-only command.
- A cached image is retransmitted when its rendered transmission generation
  changes, which happens when the width changes. The logical Kitty ID remains
  the same.
- Scrolled-off images are retained up to Pi's limits: 16 offscreen images,
  32 MiB of transmissions, and 64 MiB of estimated decoded data. Older
  offscreen images are removed with `d=I`.
- `Viewport::visible_screen` crops images at the bottom and top viewport
  edges with Pi's `y`/`h`/`r` source controls. The scrollbar skips image rows
  rather than overpainting them.
- `redraw_transcript` updates the existing viewport instead of recreating it,
  so a live transcript refresh does not lose uploads, IDs, or scroll state.
- `Editor::drop` deletes all Kitty images when leaving a fullscreen Kitty
  session, and the regular-screen exit transcript is rendered with fresh IDs.

## Extension host

[src/extensions/terminal-image.mjs](../src/extensions/terminal-image.mjs) is the
vendored, transpiled mirror of the pinned upstream module. It exports `Image`,
`getCapabilities`, `detectCapabilities`, the encoders, dimension readers, and
the cache controls. The host concatenates it with the render-component and key
modules in [build.rs](../build.rs).

The Rust host sends a capability snapshot in the extension initialize request
and on `terminal_capabilities` updates. Both paths call
`setHostTerminalCapabilities`, which applies the snapshot through
`setCapabilityOverrides`. The snapshot is computed with
`effective_capabilities(fullscreen)`, so extension renderers see:

- `images: "kitty"` in regular and fullscreen Kitty sessions;
- `images: "iterm2"` in regular iTerm2 sessions;
- `images: null` in fullscreen iTerm2 sessions and when images are disabled.

A live `/settings` change to `tui-mode` recomputes the snapshot and sends a
`terminal_capabilities` update. No protocol/true-color/hyperlink row is added
to `/settings`; doing so would diverge from official Pi.

## Fallback format

`imageFallback` produces `[Image: <mime> <width>x<height>]`, with the mime type
itself bracketed by the outer `[Image: ...]`. For the 20x20 PNG used by the
tests, the exact string is:

```text
[Image: [image/png] 20x20]
```

Filename links are only emitted when hyperlinks are available.

## Verification

Pinned native/oracle suite:

```bash
python3 tests/reference/terminal-image-suite.py \
  --upstream /path/to/pinned/pi \
  --output /tmp/terminal-image-result.json
```

The suite drives Pi's own pinned image cases through the Rust adapter. The last
recorded run verified 73 cases with 149 adapter calls.

Vendored JavaScript behavior suite:

```bash
node --test tests/reference/terminal-image-js-suite.mjs
```

The 17 tests cover detection, `PI_*` and host overrides, Kitty chunking,
iTerm2 encoding, dimensions, `renderImage`, the `Image` component, fallback
selection, `isImageLine`, and cell sizing.

True-PTY differential:

```bash
python3 tests/reference/terminal-image-pty.py \
  /path/to/pinned/pi/packages/coding-agent/dist/cli.js \
  target/debug/pi-port
```

The eight scenarios cover Kitty and iTerm2 in regular and fullscreen mode,
images disabled, `showImages: false`, and the extension capability snapshot in
regular Kitty and fullscreen iTerm2. The harness checks the transmitted PNG payload and header, the exact fallback
text and its position in the transcript.

Raw Kitty lifetime differential:

```bash
python3 tests/reference/terminal-image-kitty-redraw.py \
  /path/to/pinned/pi/pi target/debug/pi-port
```

This launches each executable in a fullscreen Kitty PTY with two tool results
carrying identical PNG payloads, then scrolls, pages, resizes, redraws, and
quits. It parses Kitty APC commands from raw bytes and asserts stable per-result
IDs, distinct IDs for identical bytes in different results, placement-only
repaints, cropped source controls, retransmission after a width change,
delete-all on exit with fresh regular-screen IDs, and GIF/JPEG-to-PNG
conversion. The script also runs the same invariants against official Pi; it
intentionally does not require byte-identical terminal layout.

Rust unit tests:

```bash
cargo test --bin pi-port interactive::transcript::tests
cargo test --bin pi-port terminal_image::
cargo test --bin pi-port editor_viewport::tests
```

The transcript regressions cover fallback-only behavior, Kitty's reserved
rows, and iTerm2's last-row cursor-up plus fullscreen suppression. The viewport
tests cover edge cropping and the upload/placement/eviction cache, and the
terminal-image tests cover stable IDs plus GIF and EXIF-oriented JPEG
conversion.

## Verification limits

The raw Kitty differential covers stable IDs, repeated repaints, scrolling
crops, resize retransmission, exit cleanup, and non-PNG conversion in the
running CLI. It observes command semantics rather than requiring byte-for-byte
screen output, because the Rust renderer intentionally paints complete frames
while Pi diffs some layouts.

Known limits: the cache-eviction ceiling is covered by the Rust viewport unit
test rather than by a >16-image PTY scenario. The Rust suite separately
exercises the image component and its metadata operations against the pinned
TypeScript assertions.
