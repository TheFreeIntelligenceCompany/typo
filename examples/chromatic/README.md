# Typo Chromatic

Open **Typo Chromatic.app** on an Apple silicon Mac running macOS 14 or later.
The app runs `Typo.gbc` in Binjgb, the Game Boy Color emulator from GB Studio
4.3.2. The Mac runs the Typo coding assistant, handles FreePi sign-in and
transcribes English speech. The app includes the ROM and the speech model.
You can dictate and edit before signing in.

**Loading just the ROM** in a Game Boy Color emulator or on a compatible
cartridge gives you controls, instructions and a public QR code for
[FreePi sign-in](https://freepi.ai/sign-in) on your phone. The public link
cannot pair the console. Use the Mac app for dictation, pairing and chat.
The [ModRetro preview and cartridge workflow](https://developers.openai.com/blog/build-a-game-with-modretro-chromatic)
can load a compiled GBC file. A stock preview or cartridge does not provide
the Mac app's connection to Typo.

## First conversation

1. Press **Start** (Return). Read the disclosure about ads, training and
   minimum age. Use Left for the [terms](https://freepi.ai/terms) or Right
   for [privacy](https://freepi.ai/privacy). **B** returns from either QR.
2. If you agree, press **A** on the disclosure. FreePi records consent when
   the login starts. Scan the one-time QR, sign in on your phone and
   compare the confirmation codes before approving. Approval also renews
   older consent on your FreePi account. Keep the QR private.
   Press **B** to cancel. If the code expires, start a new login.
3. Press **A** to use the Mac's selected sound input. Allow microphone
   access when macOS asks. Wait for **MIC ON**, speak, then press **A**
   again. Recording stops automatically after 30 seconds. **B** cancels.
4. Read the draft. **B** lets you correct the text. Press **A** for the
   credit notice. FreePi can spend bonus or purchased account credits if
   the free route fails. **Start** on **Send once** confirms this prompt.
   **B** returns to the draft. If you see **Sign in**, press **Start** to
   pair first. After approval you return to review your draft.
5. Page through the answer with the D-pad. Scroll below the controls for
   the complete, selectable text. **B** returns home. The next question
   continues this conversation. **Start** and then **A** signs out here.

| Control | Keyboard | Use |
| --- | --- | --- |
| A | Z | Start or stop dictation, accept the displayed choice or review costs |
| B | X or Escape | Open the editor, go back or cancel |
| Start | Return | Sign in or out from home, or confirm one send on the credit screen |
| Select | Shift | Show help at home or discard a draft on the review screen |
| D-pad | Arrow keys | Change page or open the terms and privacy codes |

**Keyboard and ring.** Press **B** at home to type, paste or use
[Sandbar Stream universal dictation](https://www.sandbar.com/what-stream-can-do)
in the focused text field. Stream uses its own phone Bluetooth pairing and
Mac software. There is no direct ring connection to the cartridge. Use
**Review on screen** or Command-Return to return to the ROM. The limit is
2,048 characters. The 18-column cartridge font substitutes `?` for characters
outside printable ASCII. The Mac keeps the original text for editing and sending.

If the microphone is unavailable, check the input in **System Settings → Sound**
and access under **Privacy & Security → Microphone**, or type with **B**.
If you cancel a request already sent, Typo ends the local session and keeps the
draft. Cancellation cannot retract text that FreePi has received.

## What runs where

- `rom.c` is a 32 KiB, ROM-only Game Boy Color program with no battery save.
  It draws the 160 × 144 screen and handles the buttons. `tiles.py` generates
  the typeface, wordmark and public sign-in QR.
- The local WebKit view loads the packaged Binjgb WebAssembly and ROM.
  `link.js` exchanges a command, a response, an 18 × 11 text page and QR tiles
  with the ROM through the `Mailbox` at `$C800`. The app clears the temporary
  QR buffer after the ROM draws it. The ROM clears the corresponding video
  tiles when you leave the code. No web server or public RPC endpoint runs.
- `Media.swift` uses the default Mac microphone and the bundled whisper.cpp
  model. It removes the temporary recording after handing an open file to
  Whisper. Typo sends text to FreePi only after review. Stream dictation
  follows Sandbar's own data handling.
- `Session.swift` launches the Rust example as a child with a private,
  temporary home, working directory and `TMPDIR`. This keeps large provider
  requests in the same directory that is removed on exit or cancellation.
  `main.rs` uses Typo's FreePi Web
  Connect client and verifies the account and consent version. Only the
  native renderer receives the approval URL. The polling secret and account
  token stay in the worker. There is no saved login or local chat history.
  Quitting or signing out ends this session without revoking other devices.
- The worker uses an in-memory Typo SDK session with tools, extensions,
  project approval and context-file discovery disabled. This build answers coding questions. It cannot
  edit your checkout or run shell commands. It checks the selected FreePi
  model for `free_unlimited` access before each prompt. If that model loses
  free access, the app asks you to sign in again. A catalog timeout keeps
  your draft and chat for a retry. Catalog status cannot guarantee a zero
  charge. FreePi can show ads and may use conversations for training. The
  app opts out of ad context and reports an impression only after WebKit
  sees at least half of a banner in view with the editor closed.

## Build from the Typo repository root

For the ROM, install [GBDK-2020 4.6.0](https://github.com/gbdk-2020/gbdk-2020/releases/tag/4.6.0)
and Python 3 with Segno. Set `GBDK` to the extracted SDK directory containing
`bin/lcc`. The following example uses a virtual environment and puts local
tools in the ignored `target/chromatic` build directory.

```sh
python3 -m venv target/chromatic/venv
```

```sh
source target/chromatic/venv/bin/activate
```

```sh
python3 -m pip install segno==1.6.6
```

With the extracted GBDK in `target/chromatic/gbdk`, set the path once.

```sh
export GBDK="$PWD/target/chromatic/gbdk"
```

For just `target/chromatic/Typo.gbc`, run this command.

```sh
examples/chromatic/build.sh rom
```

### Mac app

Use Apple silicon, the Xcode command line tools, Rust with Cargo, CMake and
Pillow. The build uses [whisper.cpp v1.9.6](https://github.com/ggml-org/whisper.cpp/releases/tag/v1.9.6)
with static libraries and CPU inference. With the tagged source extracted at
`target/chromatic/whisper.cpp-1.9.6`, build its CLI once.

```sh
python3 -m pip install pillow==13.0.0 cmake==3.31.10
```

```sh
cmake -S target/chromatic/whisper.cpp-1.9.6 -B target/chromatic/whisper-build -DCMAKE_BUILD_TYPE=Release -DCMAKE_OSX_DEPLOYMENT_TARGET=14.0 -DBUILD_SHARED_LIBS=OFF -DGGML_NATIVE=OFF -DGGML_OPENMP=OFF -DGGML_METAL=OFF -DWHISPER_BUILD_TESTS=OFF -DWHISPER_BUILD_SERVER=OFF
```

```sh
cmake --build target/chromatic/whisper-build --target whisper-cli -j 6
```

```sh
export WHISPER_CLI="$PWD/target/chromatic/whisper-build/bin/whisper-cli"
```

```sh
export WHISPER_MODEL="$PWD/target/chromatic/ggml-base.en-q5_1.bin"
```

```sh
curl -fL --proto '=https' --proto-redir '=https' https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-base.en-q5_1.bin -o "$WHISPER_MODEL"
```

The build verifies the model and the pinned
[Binjgb files](https://github.com/chrismaltby/gb-studio/tree/ccb891b2670134ba8237416772eea4ed09d34e1e/appData/wasm/binjgb)
with SHA-256. It builds the Rust worker with the repository lockfile,
compiles the Swift window, signs the app locally and checks its signature.
The ZIP has an ad hoc signature and has not been notarized by Apple.

```sh
examples/chromatic/build.sh
```

Unzip `target/chromatic/Typo-Chromatic-macOS-arm64.zip` to get the app.
No external compiler, Python environment or Whisper installation is needed
to use the resulting bundle.

## Check the build

Use Node.js 24 and a Mac with the build prerequisites. The example tests
include one opt-in anonymous GET of FreePi's current model catalog.

```sh
cargo test --locked --example chromatic -- --include-ignored
```

```sh
python3 -m pip install zxing-cpp==3.2.2
```

```sh
xcrun swiftc -O -swift-version 5 -target arm64-apple-macos14.0 examples/chromatic/{Media,Session,VerifyMedia}.swift -o target/chromatic/check-media
```

Check the private child launch and refusal of a request without consent.

```sh
target/chromatic/check-media session "$PWD/target/release/examples/chromatic"
```

Exercise the ROM in Binjgb, including Whisper's recorded JFK speech sample.

```sh
node examples/chromatic/verify.cjs target/chromatic/whisper.cpp-1.9.6/samples/jfk.wav "$WHISPER_CLI" "$WHISPER_MODEL"
```

Decode the original LCD pixels and save enlarged inspection images.

```sh
python3 examples/chromatic/verify.py target/chromatic voice
```

These checks do not grant microphone access, accept terms or authorize an
account. For an end-to-end check, use the first-conversation steps with a
microphone and your own phone. Verify that a declined login restores the
draft and that an approved login waits for **Send once** before submitting it.
