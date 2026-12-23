# First-time user: ana

Program seen: typo 0.1.26. Model picked by the program: openrouter/moonshotai/kimi-k2.6.
Shots are in `/tmp/ux-kit/users/ana/shots/`. `ux reset` erased the home but the shots stayed.

## 1. Every step

| # | Screen | What I wanted | Clear? | What happened |
|---|--------|---------------|--------|---------------|
| 1 | "How should Typo start?" (100x30) | Use my OpenRouter key | yes (FreePi unexplained) | Down, Enter. Worked |
| 2 | "Trust this folder?" | Start talking | partly | Empty folder "contains" 102 skills. Chose "Always trust" |
| 3 | "Color Mode (1/7)" | Get past it | partly ("1/7" means six more?) | Enter |
| 4 | "Connect a provider (1/129)" | Pick OpenRouter | yes | Down, Enter. No 2/7 counter |
| 5 | "Connect OpenRouter" | Use a key | yes | Down, Enter (default is browser sign-in) |
| 6 | "API key - OpenRouter" | Paste | yes | Masked, checked, main screen, model selected |
| 7 | Main screen | Ask a question | yes | Answer in about 1 s |
| 8 | Main screen | Make hello.txt | yes | Showed Write and the content; file is on disk |
| 9 | Main screen | Leave | no | Ctrl+C: nothing visible. "exit": model answered "Goodbye!", program stayed open |
| 10 | /help | Find how to quit | partly | /exit is near the bottom of a long list |
| 11 | /quit | Leave | yes | "To resume this session: typo --session 01a2a37d" |
| 12 | New start | Get the conversation back | partly | Blank "First time in Typo?"; typed /resume, one entry, Enter: all back |
| 13 | `typo --session 01a2a37d` | Same, by the printed command | yes | Conversation back |
| 14 | 80x24 first screen, Free models | Try free | yes | Trust, color, then "Connect FreePi" |
| 15 | "Connect FreePi" | No account | yes | "Try it as a guest" |
| 16 | "Before you use FreePi" | Accept | partly (ads not mentioned on screen 1) | "FreePi guest access is currently unavailable." |
| 17 | Not connected | Ask anyway | yes | Clear notice, my text kept in the box |
| 18 | Same | Do what it says: /login | no | Typed text became "how do I rename a file?/login", same notice again. Esc did nothing; Ctrl+C cleared |
| 19 | /login, OpenRouter, wrong key | Recover | yes | "The provider rejected this key. Paste another one, or press Esc." |
| 20 | Same, real key wrapped in quotes and spaces | Recover | yes | Accepted |
| 21 | 60x18, Esc on first screen | See if I can continue | partly | Goes on to Trust |
| 22 | Esc on Trust, Esc on Color Mode | See if I can continue | partly | Landed "not connected, run /login"; no connect screen |
| 23 | 60x18 question before connecting, Ctrl+C, /login, key | Connect | yes | Connected; the question was gone because I had to clear it |

## 2. Problems, worst first

### P1 (major) The "no model" advice cannot be followed with the message still in the box
- Screen: `No model is connected yet. Run /login to connect a provider, then press Enter to send your message.` with `how do I rename a file?` still in the input.
- Reproduce: not connected; `ux ana type "how do I rename a file?"; ux ana key Enter; ux ana type "/login"; ux ana key Enter`.
- Result: input becomes `how do I rename a file?/login`, the same notice repeats. Escape does nothing. Only clearing the line (Ctrl+C here) lets /login run, and that throws the question away.
- Who: anyone who types before connecting. They loop, then retype.
- Shots: 27-q-noconn.png, 28-login-typed.png.
- Smallest fix: on Enter with no model, open the connect screen directly and keep the text. Wording: `No model connected yet. Press Enter again to connect one; your message is kept.`

### P2 (major) "exit" is sent to the model, which says "Goodbye!" and nothing closes
- Screen: `exit` / `Goodbye!`, prompt still open, 2 extra tenths of a cent billed ($0.004 to $0.006).
- Reproduce: connected; `ux ana type "exit"; ux ana key Enter`.
- Who: a new user who believes they have left, then types shell commands into the AI.
- Shot: 14-exit.png.
- Smallest fix: treat a message that is exactly `exit` or `quit` as /quit.

### P3 (major) FreePi guest is offered, asks me to accept terms, then is unavailable
- Screen: `Try it as a guest, no account needed` then `FreePi guest access is currently unavailable.`
- Reproduce: `ux ana reset; ux ana start 80 24; ux ana key Enter Enter Enter; ux ana key Down Enter; ux ana key Down Enter` (Free models, Don't trust, color, guest, Accept).
- Who: the person who chose free because they have no key. The error gives no reason and no next step, and drops them out of setup.
- Shots: 24-guest.png, 26-accept.png.
- Smallest fix: return to "Connect FreePi" with: `Guest access is unavailable right now. Sign in or create a free account, or press Esc to use your own key.` Better: check before showing the guest row and the terms.

### P4 (minor) Nothing on the main screen says how to leave; Ctrl+C gives no feedback
- Screen hint row: `/model switch  /help commands  /tutorial tour  @ files  ! shell  /panel control`
- Reproduce: `ux ana key C-c` on an empty prompt.
- Shot: 13-ctrlc.png (identical to before the key).
- Smallest fix: on Ctrl+C with an empty box show `Type /quit or press Ctrl+D to exit.`

### P5 (minor) Coming back shows "First time in Typo?" and no way to the old conversation
- Screen: `First time in Typo? Type /tutorial for a hands-on tour.`
- Reproduce: chat, `/quit`, `ux ana start 100 30`.
- Who: a returning user who did not note the `--session` command; they think the chat is lost. I guessed /resume.
- Shot: 17-restart.png.
- Smallest fix, when this folder has a saved session: `Type /resume to continue "In one sentence, what can you do for me?"`
- Also on exit: add `or run typo and type /resume`.

### P6 (minor) Esc on the color screen silently skips connecting too
- Screen footer: `Enter save   Esc skip   ↑↓ preview`
- Reproduce: fresh home, `ux ana key Escape Escape Escape`.
- Who: someone skipping colors; they never see the provider list and land on `not connected, run /login`.
- Shots: 35-60-esc2.png, 36-60-esc3.png.
- Smallest fix: Esc skips only colors and continues to the connect screen. Also Esc on "How should Typo start?" says `Esc cancel` but moves on; word it `Esc skip`.

### P7 (minor) "Color Mode (1/7)" but no steps 2 to 7
- I expected six more screens; the next one was the provider list (`Connect a provider (1/129)`, a different kind of count).
- Shots: 03-after-trust.png, 04-w2.png.
- Smallest fix: remove `(1/7)`.

### P8 (minor) Trust screen says an empty folder "contains" 102 skills from other folders
- Screen: `This folder contains:` / `7 skills from ~/develop/.agents/skills` / `95 skills from ~/.agents/skills`
- Reproduce: fresh home, choose either start option.
- Note: these paths are above the test project, outside the test user's home, so the test setup contributes. A user with a `~/.agents/skills` folder and a project below it would see the same.
- Shot: 02-own.png.
- Smallest fix: `Trusting this folder also loads these skills from parent folders:`

### P9 (minor) FreePi terms screen introduces ads and a second name
- Screen 1 says `FreePi is free: it may use conversations for training.` The later screen says `free-pi is free. In exchange, we show you ads and may train on your data.`
- Shot: 24-guest.png.
- Smallest fix: screen 1 `FreePi is free: it shows ads and may train on your conversations.`; use `FreePi` everywhere.

### P10 (minor) Save message is mostly a file path and breaks mid-word at 60 columns
- Screen: `Credentials saved to /Users/dennis` / `on/develop/.../aut` / `h.json`
- Shot: 39-60-connected.png.
- Smallest fix: `Connected to OpenRouter (moonshotai/kimi-k2.6). Type a question and press Enter.`

Also seen once: the first run showed `thinking off` in the status line, the next new run showed `medium` (10-answer.png, 17-restart.png). I changed nothing.

## 3. Already clear; do not change
- The two-choice first screen and the provider list with "account or key" / "API key" / "this computer".
- Masked key field, checked before saving; the rejected-key message; quotes and spaces around a key are tolerated.
- A model is chosen for you and the first answer is immediate.
- The file write shows path, content and a check mark; "Working - Esc to stop".
- A question typed before connecting is not thrown away by the program.
- /quit prints the resume command; /resume lists the chat by its first question and restores all of it.
- All first screens fit at 80x24 and 60x18 with their footer keys visible.

## 4. Would I keep using it?
Yes. With my own key I was talking within six screens and the file appeared as asked. I would have given up on the free path: if I had no key, "guest access is currently unavailable" followed by a message box that turns "/login" into part of my question is where I would have closed the terminal.
