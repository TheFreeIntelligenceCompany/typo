# Voice input plan

Plan for [issue #53](https://github.com/TheFreeIntelligenceCompany/typo/issues/53).
Nothing here is built yet. Code references are to branch `ux/clear-everywhere` at
`44cbd188`; the issue was written against `main` at `470ee3e`.

## Recommendation

1. **Ship local dictation only, on Apple silicon Macs and x86-64 Linux (glibc), in English.**
   Press `Ctrl+S`, speak, press `Ctrl+S`. The text appears at the cursor. Enter stays a
   separate press.
2. **Ship no new programs in the first release.** Typo runs two that the user installs: a
   recorder (`rec` from SoX on macOS, `parecord` on Linux) and `whisper-cli` from
   [whisper.cpp](https://github.com/ggml-org/whisper.cpp). Typo downloads only the speech
   model, after asking.
3. **Model `base.en-q5_1`**, run once per take with audio on standard input, subject to the
   measurement in step 1. Nothing stays running between takes.
4. **Nothing is checked, downloaded or started until the user runs `/voice`** or presses the key.
5. **Typo gains no audio library, no FFI and no `unsafe`.**

Two things can change this, both found in step 1: if `rec` does not release the microphone
reliably, or a refusal cannot be told from silence, add the small Swift recorder that
`examples/chromatic` already shows how to build. If installing by hand puts people off, ship
the programs from Typo releases in a second release.

Try this first, today, with no code: macOS Dictation and Windows voice typing (`Win+H`)
type into the focused terminal. If that is good enough for the owner, the right release is
one paragraph in the user guide. Nobody has tested it with Typo, and a spoken "new line"
might arrive as Enter and send the prompt, so test that before recommending it.

## Cut or postponed

| Epic item | Decision | Reason |
|---|---|---|
| Remote models (U9, U10, checklist step 6) | Postpone to a second release | Doubles the consent, credential, retry and privacy work. Both models the epic names are marked deprecated with shutdown on 2027-02-26 ([SDK source](https://github.com/openai/openai-python/blob/main/src/openai/types/audio_model.py)). |
| Versioned helper, trusted manifest, installer, own release archives | Postpone | Not needed to dictate. The user installs two well-known programs; Typo checks the one file it downloads. |
| Offline install and import (U2) | The user installs the programs and copies one model file | `/voice` names the folder. The same digest check applies. |
| Setup wizard, mic-check screen, repair and remove screens | One `/voice` box | The mic check is pressing `Ctrl+S`. Removal is deleting one folder, which `/voice` names. |
| Delayed result with Insert here or Discard (U5) | Cut | The draft is locked for the seconds it takes to turn speech into text; Esc unlocks it. Editing while recording stays. Nothing can land at a moved cursor. |
| Retrying a failed take | Cut | The engine gets a generous time limit; a failure says so and drops the audio. |
| Windows, Linux musl and arm64, Intel Macs | Postpone | Not measured. `Win+H` already types into the terminal. |
| Language choice, auto-detect (U7) | English only | One model, one test set. |
| Microphone picker (U7) | System default input | The system already has a picker. |
| Idle eviction, thread settings, voice activity model | Cut. One process per take | Nothing to evict. A silence check covers the empty case. |
| "Require a choice" at 120 s | Warn at 1:45, stop and transcribe at 2:00 | Nothing is sent by stopping, and the text can be deleted. |
| Tracking dictated words across edits | One flag | See "It can never run a command". |
| Performance gates: ready in 300 ms, 30 warm takes, cold start, second language | Replaced by step 1's two gates | There is no warm device or second language in this release. |
| CPAL capture | Postpone to Windows | Running a recorder is less code. |

Kept in full: U1, U3, U4, U6, U8, U11, U12 and A1 to A5. Kept in part: U2 (no inspect,
repair or remove screens), U5 (editing while recording only) and U7 (no choice of input or
language).

## Claims in the issue, checked

| Claim | Finding |
|---|---|
| "Reuse the editor change queue in `src/events.rs`" | Partly. `EditorChange` (`src/events.rs:25`) has `Set`, `Paste` and `Restore`. `Paste` does insert at the cursor as one undo step (`src/editor.rs:554-562`), but it folds large text. The result is delivered inside the editor loop, so no queue change is needed: insert literally in `src/editor.rs`. |
| Large transcripts keep "paste placeholders" | Dictation must **not** use paste. `src/editor.rs:105-126` folds more than 10 lines or 1,000 characters into `[paste #n …]`, and under FreePi 4 lines or 400 characters. A long take would be hidden when the user wants to read it. |
| Undo with `Ctrl+-` | Correct (`src/keybindings.rs:227`). The undo stack survives a turn ending (`continued_input`, saved at `src/editor.rs:3021`, restored at `:2812`), not a submit. |
| Wake the idle and streaming loops | Needed. The idle loop blocks with no timeout (`src/editor.rs:2720`). Add "take in progress" to the 80 ms case in the interval chain just above it. Queued editor changes are drained only on entry to `read` (idle) and by `sync_draft` (during a turn, `src/turn_input.rs:267`), so deliver the result inside the editor loop. |
| Esc cancels only dictation | Needs care. During a turn `Key::Cancel` is rewritten to `AbortTurn` (`src/turn_input.rs:115`, applied at `src/editor.rs:2502` and `:2723`). Voice must take Esc before that, before the empty-prompt double Esc (`src/editor.rs:3135`) and before the offer to stop agents. |
| Reuse the installer in `src/interactive/llama/download.rs` | **Wrong.** It asks a llama.cpp server to download a model and shows progress. It writes no files, checks no digest and no disk space. The closer starting point is `src/tools_manager.rs`: download (`:642`), SHA-256 check (`:760`), rename into place (`:355`). Its lock is per process only (`:254`) and its digest comes from the release API, so voice needs pinned digests and a cross-process lock. |
| Command dispatch: check the whole line | Correct, and wider. `!` and `!!` at `src/interactive.rs:1518` and `:2796`, during a turn at `src/turn_input.rs:764`; slash commands in `drive` (`src/turn_input.rs:891`) and the idle loop. `exit`, `quit`, `bye` and `:q` also leave Typo (`src/interactive.rs:1513`). The editor trims the line before submit, so a leading space protects nothing. |
| "Ignore project overrides" | Needed. Project settings are merged over the user's (`src/resources.rs:1547-1551`). Read voice settings from `user_settings` only, as at `src/agent.rs:538-540`. |
| Settings and command wiring | Settings are a table in `src/interactive/settings.rs`; built-in command names are at `src/editor_completion.rs:32`; `/sound` (`src/interactive.rs:2186`) is a good model. Also update `/help` (`src/interactive.rs:3998`), `/hotkeys` (`src/keybindings.rs:740`) and `--describe` (`src/lib.rs:1305`). |
| Register the key in `keybindings.rs` and `keybinding_config.rs` | Correct. Add it to the editor action table (`src/keybindings.rs:17`), the defaults (`:168` on) and `ORDER` in `src/keybinding_config.rs`. |
| Detect SSH | Use `media_file::remote()` (`src/media_file.rs:50`). It reads only this process's environment, which misses a tmux session attached later over SSH; also ask `tmux show-environment SSH_CONNECTION` (unverified). |
| Release the mic on suspend (U12) | Typo has no suspend action: `app.suspend` has a default key (`src/keybindings.rs:171`) but nothing handles it, and raw mode turns off `Ctrl+Z`. An outside `SIGTSTP` is possible; Typo must end the take before stopping. |
| Cancel on approval UI | Not enough. Only built-in approvals guard against typing (`request["approval"]`, `src/session_picker.rs:464`, `:855`). An extension's yes/no starts on *Yes* (`:453`) and `confirm` (`:934`) takes Enter. Keys typed under an approval are replayed into the editor afterwards (`src/editor.rs:2451-2454`), which would include `Ctrl+S`. |
| Not mentioned in the issue | A custom editor from an extension sees every text change and can submit (`reply["submit"]`, `src/editor.rs:3052`). Voice is off while one is active. A rebuilt binary or `/reload` replaces the process (`src/hot_reload.rs:406`). A scheduled `/loop` prompt can submit itself while the draft is empty (`src/editor.rs:3345`). Both wait while a take is active. |

`examples/chromatic` is a working precedent, not a library: Swift records with
`AVAudioRecorder` to a temporary WAV, skips silence, runs a bundled `whisper-cli` with
`-f -`, drops stale results with a generation counter and never sends without review. This
plan keeps all of that except the temporary file.

## The user's journey

Status lines sit directly above the prompt box. Dialogs use `src/modal.rs`. Text below is
the exact wording. Borders are not drawn; only the words and order are part of the plan.
"Terminal" is replaced by the terminal's name from `TERM_PROGRAM`, or "your terminal".
Any line wider than the screen wraps between words and is never cut.

### Before setup

`/help` has `/voice   Dictate a message`. `/hotkeys` has `Ctrl+S   Dictate (set up with /voice)`.
Pressing `Ctrl+S` shows, and does nothing else:

```text
Voice input is not set up. Type /voice to set it up.
```

### First setup: `/voice`

Programs missing, on macOS, 100 columns:

```text
 Voice input

 Two programs are needed. In another terminal, run:
   brew install sox whisper-cpp
 Then run /voice again.

 Enter close   Esc close
```

At 60 columns:

```text
 Voice input

 Two programs are needed. In another terminal, run:
   brew install sox whisper-cpp
 Then run /voice again.

 Enter close   Esc close
```

On Linux the two middle lines read
`Install pulseaudio-utils and whisper.cpp (see docs/GETTING_STARTED.md).`
The Homebrew formula names are to be confirmed in step 1.

Programs found, model missing, 100 columns:

```text
 Voice input

 Speech is turned into text on this computer. No audio leaves it.
 Download the English speech model, <size>, MIT licence.

 Enter download   Esc cancel
```

60 columns:

```text
 Voice input

 Speech is turned into text on this computer.
 No audio leaves it.
 Download the English speech model, <size>, MIT licence.

 Enter download   Esc cancel
```

While downloading (the numbers are an example):

```text
 Voice input

 Downloading speech model: 31 MB of 60 MB (52%)

 Esc cancel
```

Ready, 100 columns (60 columns wraps the paths):

```text
 Voice input

 Ready. Press Ctrl+S to dictate, and Ctrl+S again to finish.
 Recorder: /opt/homebrew/bin/rec
 Engine: /opt/homebrew/bin/whisper-cli
 Model: ~/.typo/agent/voice. Delete that folder to remove voice input.

 Enter close   Esc close
```

The folder shown is the real agent directory. `<size>` is the pinned file's size.

### Recording and finishing

"Recording" appears only after the first audio arrives, so early words are not lost. On
first use macOS asks here whether the terminal may use the microphone.

```text
Starting the microphone…   Esc cancel
● Recording 0:08   Ctrl+S finish   Esc cancel
● Recording 1:45   stops at 2:00   Ctrl+S finish   Esc cancel
Turning speech into text…   Esc cancel
Added your words. Ctrl+- undoes.
```

On Linux the recording line ends with the input's name, because `pactl` gives it. At 60
columns the long line wraps:

```text
● Recording 1:45   stops at 2:00
  Ctrl+S finish   Esc cancel
```

Finished, at 100 and 60 columns, with the cursor between "Fix " and " in src/editor.rs":

```text
Added your words. Ctrl+- undoes.
› Fix the undo bug in src/editor.rs
```

Typo adds a space between the dictated words and a neighbouring word, and nothing else.
During a turn the working line stops saying "esc to interrupt" while a take is active,
because Esc then cancels the take. Output keeps streaming.

### Silence

100 and 60 columns (the second wraps after "Ctrl+S"):

```text
Heard nothing. Check your microphone, then press Ctrl+S to try again.
```

### No microphone

```text
No microphone found. Connect one, then press Ctrl+S.
```

On Linux this also covers a default source that is only a copy of the speakers
(`*.monitor`), which would otherwise record the computer's own sound.

### Permission denied (macOS)

A refused microphone can deliver pure zeros with no error, so a take that is exactly zero
gets this instead of "Heard nothing".

100 columns:

```text
The microphone sent only silence. Allow Terminal in System Settings, Privacy & Security,
Microphone, then restart Terminal.
```

60 columns:

```text
The microphone sent only silence. Allow Terminal in
System Settings, Privacy & Security, Microphone, then
restart Terminal.
```

Some terminals cannot ask at all (see [agterm #142](https://github.com/umputun/agterm/issues/142));
`docs/CONFIGURATION.md` says to use Apple's Terminal then.

### Over SSH

100 columns:

```text
Voice input is off over SSH, because the microphone there is not yours. Dictate on your own
computer instead.
```

60 columns:

```text
Voice input is off over SSH, because the microphone there
is not yours. Dictate on your own computer instead.
```

### Other endings

| Cause | Wording |
|---|---|
| Unsupported system | `Voice input does not run here yet. Use your system's dictation.` |
| Recorder ended early | `The microphone stopped. Check it, then press Ctrl+S.` (words captured so far are still added) |
| Engine failed or too slow | `Could not turn that into text. Run /voice to check the setup.` |
| Model missing or damaged | `The speech model is damaged or missing. Run /voice.` |
| Download failed or disk full | `Could not download the speech model. Free some space or check the network, then run /voice.` |
| Draft replaced mid-take | `Your draft changed, so the dictated words were dropped.` |

### A command or exit word that includes dictation

```text
This includes dictated text. Press Enter again to run it as a command.
This includes dictated text. Press Enter again to close Typo.
```

### A question opens while recording

The microphone closes at once, and the words are added after the answer:

```text
Recording stopped for the question.
```

## Engine, capture and packaging

### Measurements

Machine: cloud VM, Intel Xeon at 2.10 GHz, 4 vCPU (AVX-512), 15 GiB RAM, Ubuntu 24.04, no
GPU. Engine: [sherpa-onnx](https://github.com/k2-fsa/sherpa-onnx) 2.0.4 with int8 ONNX
models from its GitHub releases, 4 threads. Speech: 7 English recordings of people, 46 s and
115 words in all (3 LibriSpeech clips shipped with those models, one of them 8 kHz; 3 from
the [DeepSpeech sample audio](https://github.com/mozilla/DeepSpeech/releases/tag/v0.9.3);
`jfk.wav` from whisper.cpp). Each clip was decoded 5 times; times are medians. The
references for `jfk.wav` and the DeepSpeech clips were typed in by hand.

**These are not whisper.cpp numbers.** The official whisper.cpp weights are on Hugging Face,
which this session could not reach.

| Model | Files loaded | Peak memory | 11 s clip | 16.7 s clip | Wrong words |
|---|---:|---:|---:|---:|---:|
| Whisper tiny.en | 104 MB | 483 MB | 0.45 s | 0.83 s | 5/115 |
| Whisper base.en | 161 MB | 607 MB | 0.78 s | 1.72 s | 4/115 |
| Whisper base (multilingual) | 161 MB | 607 MB | 0.84 s | 1.65 s | 4/115 |
| Whisper small.en | 376 MB | 1,251 MB | 2.39 s | 5.63 s | 0/115 |
| Moonshine tiny en | 124 MB | 351 MB | 0.31 s | 0.50 s | 3/115 |
| Moonshine base en | 287 MB | 571 MB | 0.40 s | 0.85 s | 3/115 |
| Parakeet TDT 0.6b v2 | 661 MB | 1,217 MB | 0.72 s | 1.26 s | 1/115 |
| Parakeet TDT 0.6b v3 | 672 MB | 1,224 MB | 0.60 s | 1.17 s | 0/115 |
| Zipformer small en (no punctuation, all capitals) | 28 MB | 391 MB | 0.21 s | 0.24 s | 2/115 |
| Zipformer 20M, streaming | 44 MB | 133 MB | 0.55 s | 1.01 s | 18/115 |

With 2 threads the 11 s clip took 0.90 s (Whisper base.en), 0.38 s (Moonshine base) and
0.91 s (Parakeet v2). Models loaded in 0.5 to 2.9 s. A 115-word test is far too small
to rank engines: a difference of a few words is noise, and several "errors" are spelling
("for ever"). Most of the streaming model's errors are missing first words, which may be how
the test fed it; do not rank it.

What did separate them:

| Input | Whisper base.en | Moonshine base | Parakeet v2 | Zipformer small |
|---|---|---|---|---|
| 1, 5 or 30 s of digital silence | Invented text: `(buzzing)`, `you`, `[ [ [` | Empty | Empty | Invented `AND` |
| 60 s of speech (clips joined) | Silently kept only the first 30 s (this wrapper's limit) | 108 words, 1.5 GB | 157 words, 1.7 GB | 124 words, 1.3 GB |
| 120 s | Same 30 s limit | Failed: 1 word, 4.3 GB | 296 words, 10.7 s, 2.5 GB | 167 words, 5.1 GB |
| Zero samples | not tried | Error | Error | not tried |

On a 30 s join of the same clips, Parakeet v3 silently dropped most of a 17 s sentence that
it transcribed correctly on its own. So: **check for silence before the engine, never trust
a long take without testing it, and reject empty audio.**

Other facts measured here:

- `whisper-cli` 1.9.6, static, CPU only: 3.3 MB (3.0 MB stripped), built in 51 s. It still
  links the system C++ library.
- The sherpa-onnx static `sherpa-onnx-offline` program: 41 MB.
- A CPAL 0.18.2 program that only lists devices: 384 KB. It needs `libasound2-dev` to build
  and `libasound.so.2` to run. With no sound card it still reported a default input and only
  failed on opening it, while ALSA printed to standard error.
- Capture through a PulseAudio null sink (a real sound server, a real recording played into
  it): a first naive `parecord` run lost the first words. With `--raw --latency-msec=20` to a
  pipe, 3 of 3 runs captured the whole clip and Parakeet v2 got all 22 words. `parecord`
  also ended when the reader of its pipe went away. With no hardware, the default source was
  the monitor of a null sink, so a plain `parecord` records the computer's own sound.

**Blocked here, so unknown:** `huggingface.co` (whisper.cpp speed, accuracy, memory and
exact download size); `openslr.org`, Common Voice, Wikimedia and archive.org (a larger
speech sample); `alphacephei.com` (Vosk); `download.moonshine.ai`; OpenAI's documentation
sites. Apple's engines need a Mac. **No recording with file paths or identifiers was
available, so accuracy on the words that matter most for a coding agent is unknown.**

### Engines considered

| Engine | Licence (code / weights) | Verdict |
|---|---|---|
| [whisper.cpp](https://github.com/ggml-org/whisper.cpp) 1.9.6 | MIT / [MIT](https://github.com/openai/whisper) | **Chosen.** A program, not a binding; official weights; already used in this repository; suppresses non-speech and takes a vocabulary prompt; multilingual later. It also ships `parakeet-cli`, so Parakeet can be tried without a second runtime. Base model 142 MiB and about 388 MB of memory [per its README](https://github.com/ggml-org/whisper.cpp#memory-usage); the quantized file is smaller. |
| [sherpa-onnx](https://github.com/k2-fsa/sherpa-onnx) with Parakeet | Apache-2.0 / CC-BY-4.0 per the model package | Best words in this small test, but 660 MB to download, 1.2 GB of memory and ONNX Runtime. Fallback if Whisper fails step 1. |
| [Moonshine](https://github.com/moonshine-ai/moonshine) | MIT / MIT for English | Fast and empty on silence, but broke on a 120 s take. |
| [Vosk](https://github.com/alphacep/vosk-api) | Apache-2.0 | Needs FFI; [small English model](https://alphacephei.com/vosk/models) 40 MB (not measured). Its maker's error rates are far worse than the large model's. |
| [faster-whisper](https://github.com/SYSTRAN/faster-whisper) | MIT | Needs Python. |
| Apple [SpeechAnalyzer](https://developer.apple.com/documentation/speech/speechanalyzer) | System | Nothing to download and takes custom words, but macOS 26 or later only, needs a Swift program, and Linux still needs another engine. |
| Apple [SFSpeechRecognizer](https://developer.apple.com/documentation/speech/sfspeechrecognizer) | System | Uses Apple's servers unless [on-device is forced](https://developer.apple.com/documentation/speech/sfspeechrecognitionrequest/requiresondevicerecognition), and needs a second permission. |
| Windows [speech recognition](https://github.com/MicrosoftDocs/windows-dev-docs/blob/docs/uwp/ui-input/speech-recognition.md) | System | Its dictation grammar is online. Not a local engine. |

### Capture considered

| Choice | Verdict |
|---|---|
| `rec` (SoX) on macOS | **Chosen, to be proven in step 1.** Writes raw audio to a pipe. Cannot report permission; a refusal shows as silence. |
| `parecord` on Linux | **Chosen.** Works on PulseAudio and PipeWire's PulseAudio service; proven above. |
| Swift recorder on macOS | The fallback. Can ask for permission and name the device; `examples/chromatic` builds and signs one. Costs a new program to release. |
| [CPAL](https://github.com/RustAudio/cpal) 0.18.2 (Apache-2.0) | For Windows later. It gives no macOS permission status, needs ALSA headers on Linux, and its CoreAudio backend needs macOS 14.2. |
| `arecord`, `ffmpeg` | ALSA direct is busy or absent under a sound server; `ffmpeg` is a much larger thing to ask for. |
| [miniaudio](https://github.com/mackron/miniaudio), [cubeb](https://github.com/mozilla/cubeb-rs), PortAudio | C or C++ bindings; the Rust miniaudio and PortAudio crates are old. |

### How the programs are run

- `/voice` finds each program on `PATH`, saves its absolute path in the user's settings and
  refuses one inside the project folder. Project settings cannot set them.
- macOS: `rec -q -t raw -r 16000 -c 1 -e signed -b 16 - trim 0 120` (unverified on a Mac).
  Linux: `timeout 125 parecord --raw --rate=16000 --channels=1 --format=s16le --latency-msec=20`.
- Engine: `whisper-cli -m <model> -f - -l en -nt -np -sns`, as `examples/chromatic` does.
- Cleared environment as `media_file::command` does (keeping what the sound server needs),
  private pipes, no agent keys. Standard error is captured and never reaches the screen.
- The model is `ggml-base.en-q5_1.bin` from the whisper.cpp project on Hugging Face at a
  fixed revision, with the SHA-256 already in `examples/chromatic/build.sh:15`. It is
  downloaded beside its final name, checked, then renamed into place.
- Typo does not pin the versions of the two programs. That is the price of shipping none.

### Microphone permission

- **macOS** normally charges the request to the app responsible for the process, which is the
  terminal. The prompt names the terminal, and the grant covers everything run in it
  ([Claude Code's docs](https://code.claude.com/docs/en/voice-dictation) say the same of
  theirs). The terminal must declare a microphone use and, if hardened, have the audio input
  entitlement; otherwise it is denied without a prompt
  ([rio #2191](https://github.com/raphamorim/rio/issues/2191)). Under tmux it is likely the
  app that started the tmux server (unverified). Reset with
  `tccutil reset Microphone <bundle id>`. Because Typo ships no program, signing and
  notarisation do not arise. If the Swift recorder is added: sign it (at least ad hoc on
  Apple silicon); a file fetched with `curl` is not quarantined, a browser download would
  need notarisation ([Apple forum](https://developer.apple.com/forums/thread/706442)).
- **Linux** has no per-program prompt on a normal desktop. Containers need the sound server's
  socket; WSL has sound only through [WSLg's PulseAudio](https://github.com/microsoft/WSL/issues/5816).
- **Windows** (later) has Settings, Privacy & security, Microphone, including "Let desktop
  apps access your microphone", with no per-program prompt. What capture returns when it is
  off is unverified.

### Other tools

| Tool | Keys and state | Text lands | Notes |
|---|---|---|---|
| [Claude Code](https://code.claude.com/docs/en/voice-dictation) | Hold Space, or tap; `listening…` / `● REC` | At the cursor; tap mode sends | Remote only, not over SSH. Common complaints: [Space types spaces](https://github.com/anthropics/claude-code/issues/31341), ["No speech detected"](https://github.com/anthropics/claude-code/issues/30293). |
| [GitHub Copilot CLI](https://docs.github.com/en/copilot/how-tos/copilot-cli/use-copilot-cli/voice-input) (search summary only) | `/voice`, then `Ctrl+X V` | At the cursor | Local model, downloaded on setup. |
| [Gemini CLI](https://github.com/google-gemini/gemini-cli/pull/24174) | Hold Space | In the prompt | Cloud by default, local whisper.cpp optional, SoX for capture. |
| [Aider](https://aider.chat/docs/usage/voice.html) | `/voice`, Enter stops | Sent as typed | |
| [Warp](https://docs.warp.dev/agent-platform/warp-agents/interacting-with-agents/voice) (search summary) | Hold a key or press a button | Input | Remote. |
| [VS Code](https://code.visualstudio.com/docs/configure/accessibility/voice) | Button or key | Chat, editor, terminal | On-device, model on first use. |

Lessons: toggle, do not hold (a terminal cannot reliably report release); do not use a key
that types; never send on stop; handle Esc without aborting anything.

**Why `Ctrl+S`:** no prompt action uses it (only dialogs do), it types nothing, raw mode
already turns off flow control (`src/terminal.rs:806`), and it does not depend on macOS
Option-as-Meta. `Ctrl+Space` switches input source on many Macs. The risk is someone
pressing it to "save": the result is a visible recording that Esc ends and that stays on
the computer. It can be rebound as `app.voice.toggle`. An extension shortcut on `Ctrl+S`
keeps the key, and `/voice` says so.

## States of a take

| State | Editing | Leaves it by |
|---|---|---|
| idle | yes | `Ctrl+S` typed by the user at the prompt → starting |
| starting | yes | first audio → recording; recorder exits or 30 s without audio, Esc, a question opens → idle |
| recording | yes | `Ctrl+S`, 2:00, a question opens, recorder exits → transcribing; Esc → idle |
| transcribing | locked | result → inserted, idle; silence, error, time limit, Esc → idle |

One take exists at a time, with an id and the draft's identity (a counter that changes when
the session or draft is replaced). A result that does not match both is dropped. The text
goes at the cursor as it was at Stop. Audio is a buffer in memory, at most 3.84 MB, cleared
on every exit from transcribing. The engine's time limit is 30 s plus the length of the take.

**It can never send itself.** The only output of a take is an insertion into the draft.
Enter and Alt+Enter do not submit in any state but idle, and Enter is ignored for half a
second after words arrive. The engine's text has control characters removed and is inserted
literally, so it cannot act as keys, a paste or a file attachment. Voice is off with a
custom extension editor, which can submit.

**It can never run a command.** Inserting sets a flag. While it is set, submitting a draft
that starts with `/` or `!`, or is an exit word, is held once. The flag clears on submit or
a new session, **not** when the draft empties: `Ctrl+C` then `Ctrl+-` brings dictated text
back. The check sits in the editor's submit arm, so it covers idle and mid-turn routing.

**It can never answer a permission question.** Any dialog that opens during a take, of any
kind, closes the recorder at the source (the dialog counter in
`src/working_indicator.rs`, not the editor loop, which may be asleep). Such a dialog takes
no Enter until an arrow is pressed (or, with no list, until a second Enter), and no Esc for
its first half second, with a note saying why. `Ctrl+S` is dropped from the keys replayed
afterwards. No take can start while a dialog is open.

**It can never land in another conversation.** `/new`, `/resume`, `/tree`, `/fork`, a
provider or model screen, the external editor, `/reload`, exit and any replacement of the
draft cancel the take. A turn ending does not: the draft carries over. Scheduled `/loop`
prompts wait.

**It can never leave a microphone on.** The recorder runs only while starting or recording.
Typo kills its process group (`proc::kill_group`) on every path out, including a panic,
`SIGTERM`, `SIGHUP` and `SIGTSTP`. If Typo is killed outright the recorder's pipe breaks and
it exits (checked for `parecord`); its own time limit (120 s with `rec`, 125 s on Linux) is
the backstop.

Extensions, RPC, MCP, ACP, SDK, print mode and subagents get no action that starts a take
and no way to read one.

## Privacy

- Audio and text stay on the computer. The engine and recorder need no network and get no
  environment that holds keys.
- Audio is never written to disk by Typo. (The sound system and the operating system's
  swap are outside its control.)
- Only the draft the user submits reaches the model, history and extension hooks. An
  extension with a custom editor or `editor_context` can read the draft as it can typed text.
- Logs and bug reports never contain audio or transcripts.
- The only network use is the download the user confirms in setup.

**Later opt-in remote service.** A separate choice from the coding model. Before first use
and after any change of host or model, show the host, the model, that audio is uploaded
after Stop, that it may cost money, and where the provider's retention policy is. A separate
key, bound to that origin, no redirects. A local failure never uploads. After a failure keep
the audio 60 s, and retry only on request, saying a retry may bill twice. Start with the
provider's current file model (`gpt-transcribe` in the SDK source, which returns only
`json` and takes `languages`). One problem to solve first: Typo's `curl` transport puts
bodies over 32 KiB into a private temporary file (`docs/ARCHITECTURE.md`), which breaks
"audio is never written to disk". Send the multipart body another way, or say so.

## Work, in pull-request-sized steps

Tests use real recordings, real programs and no mocks. **The gate for steps 2 and 3 is a
real microphone on the owner's machine**, as `AGENTS.md` requires. Automated runs may also
play a real recording through a PulseAudio null sink with a remapped source
(`module-remap-source`, checked here); that is extra evidence, not a substitute. Each step
updates the docs it changes.

**1. Prove the two programs on the owner's Mac.** No product code.
Files: this document (add the results).
Test: `brew install sox whisper-cpp`; run the two commands above. Record at least 20 coding
sentences with paths, identifiers, acronyms and numbers, one 2-minute take and a quiet room.
Refuse and allow the permission in the terminal the owner uses, and in tmux. Kill the parent
of `rec` and watch the microphone indicator.
Done: with machine and sample size written down, `base.en-q5_1` gets no more than 10% of
words wrong and returns a 10 s take within 3 s, with exact-path matches reported; the long
take keeps its first and last words. If the model fails, try `small.en` and Parakeet (through
`parakeet-cli`). If `rec` fails, add the Swift recorder step before step 2.

**2. Setup and the engine.**
Files: `src/voice/mod.rs`, `src/voice/setup.rs`, `src/voice/transcribe.rs`, `src/lib.rs`,
`src/interactive.rs`, `src/editor_completion.rs`, `src/help.txt`, `tests/voice.rs`,
`docs/CONFIGURATION.md`, `docs/GETTING_STARTED.md`.
`/voice` box, model download and check, silence and empty-audio checks, WAV header, engine
run with time limit and cancel, control-character removal.
Test: real `whisper-cli` and model on freely licensed clips, a recorded quiet room, zero
samples, a 120 s take (first and last words), cancel mid-run. The real binary in a
pseudo-terminal at 100 and 60 columns: programs missing, canceled and corrupted download,
full disk, model copied in by hand with the network blocked. Project settings naming voice
keys change nothing. Nothing touches the network or a microphone before Enter.
Done: the setup screens above; correct words; nothing for silence; no audio file; no process left.

**3. Dictate in the editor.**
Files: `src/voice/take.rs` (recorder and states), `src/editor.rs`, `src/keybindings.rs`,
`src/keybinding_config.rs`, `src/turn_input.rs`, `src/working_indicator.rs`,
`src/session_picker.rs`, `README.md`, `docs/ARCHITECTURE.md`,
`docs/RPC_AND_EMBEDDING.md`, `CHANGELOG.md`.
Test, in a pseudo-terminal with the real engine and a real provider: regular and fullscreen,
with a resize during a take; middle of a multiline draft with Unicode, a large paste and an
image; one undo; cursor moves while recording; Enter and Alt+Enter in each state; a turn
ending during a take; steer once and queue once; a built-in approval and an extension
confirm during recording, with Enter, Esc and `Ctrl+S`; Esc during a turn leaves the turn
running; dictated "quit" and "/new", also after `Ctrl+C` then `Ctrl+-`; `/new`, `/reload`
and exit during a take; `SIGTSTP` and `SIGKILL`; sound server stopped mid-take. `SIGSTOP` on
the real recorder or engine holds a state open for races and time limits. The whole path with
the network blocked (`unshare -n` on Linux). Print, JSON, RPC, ACP, MCP, SDK and extensions
behave as before, also with neither program installed.
Done: every guarantee above has a test, and the owner has used it with a real microphone.

Remote transcription, shipped programs, Windows with CPAL, more languages and more
platforms are separate later proposals.

## Risks

| Risk | What we do |
|---|---|
| The model gets paths and identifiers wrong | Step 1 measures it before anything is built. Later: a vocabulary prompt from local file names. |
| Text invented from noise or silence | Silence check and non-speech suppression; the user reads before sending. |
| A refused microphone looks like silence | Treat exact zeros as a permission problem; step 1 checks what `rec` really gets. |
| Programs installed by the user differ or change | `/voice` runs both once and names the one that fails. |
| The terminal cannot get microphone permission | Say so in the docs; use Apple's Terminal. |
| Early words lost while the device opens | Show "Recording" only after audio arrives; test the first word. |
| Weak laptops | Small quantized model, a time limit that grows with the take, typing always works. |
| The model download moves or is blocked | Fixed revision and digest; the file can be copied in by hand. |

## Open questions for the owner

| Question | Recommended answer |
|---|---|
| Is macOS Dictation in the terminal already enough? | Try it for a day before approving step 2. |
| Mac and Linux first, or Mac only? | Both. Linux differs by one command line and lets most changes be tested without a Mac. |
| Is it acceptable to ask users to install SoX and whisper.cpp? | Yes for the first release. Ship them from Typo only if that stops people. |
| May automated tests use a virtual sound cable playing real recordings? | Yes, as extra evidence; a real microphone remains the gate. |
| Is `Ctrl+S` acceptable? | Yes; rebindable. |
| How large a model download is acceptable? | Up to 200 MB. Larger only if step 1 shows small models fail on identifiers. |
| English only at first? | Yes. |
| Remote transcription in the first release? | No. |
| Will you record about 20 sentences for step 1, and may they be committed as test audio? | Record them; keep them private unless you choose to publish. The repository is public. |

## What only a real microphone can verify

- That macOS prompts, names the right app and remembers, in each terminal, under tmux and
  after an update; what a denied or muted microphone delivers.
- That the menu bar microphone indicator goes off after stop, Esc, exit and a killed Typo.
- Accuracy in a real room, with a headset, quiet speech and an accent.
- Time from key press to first captured word, and Bluetooth headset switching delay.
- Unplugging or switching the input during a take, and sleep during a take.
- What Linux does with a real card under PipeWire, including with no microphone plugged in.
