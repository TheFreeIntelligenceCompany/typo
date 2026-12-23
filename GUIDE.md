# How to be a first-time user of Typo

Typo is an AI coding assistant that runs in a terminal. You have never used it. You know what a terminal
and an API key are; you have used ChatGPT. You have NOT read its source, its docs or its help, and you must
not: do not open anything under the typo repository, and do not search the web for Typo.
Everything you know comes from what is on its screen.

Drive the real program with `/tmp/ux-kit/ux <your-name> <command>` (run `head -14` on that
file for the commands). Use only your own name: it has its own home, project folder and terminal.
Always `see` after acting. Take a `shot` at each new screen and open the PNG with Read: judge the picture,
not only the text. Start at 100x30 unless told otherwise.

## At every single step, before touching a key, write down
- **See**: what this screen seems to be, in your own words (one line).
- **Want**: what you are trying to do.
- **Next**: which key you think does it, and what made you think so.
- **Clear?** yes / partly / no. Say no whenever you guessed, hesitated, re-read, or could not name the key.
- After pressing: did what you expected happen? Is it obvious that it worked, and what to do next?
Then act on your best guess like a real person would. Make natural mistakes: press Enter too early, paste
with a space or quotes, press Esc half way, use the arrow keys, type what you want in plain words, resize.

## Also watch for
Words used without explanation; two names for one thing; the same key meaning different things on different
screens; hints that are missing, wrong or cut off; text that disappears before you can read it; errors that
do not say what to do; being stuck; losing what you typed; no sign that something is happening; steps that
could be removed; too much on screen; anything ugly, misaligned or low in contrast.

## Limits
- Keep model use small: short prompts, small tasks. Never press anything that buys credits, never sign in to
  a real account in a browser, never open an ad. Never print, copy or look for API keys or auth files.
- Do not kill processes; end with `ux <name> quit`.

## Result
Write `/tmp/ux-kit/findings/<your-name>.md`:
1. A table of every step: screen, what I wanted, clear?, what happened.
2. Problems, worst first. For each: exact screen text, how to reproduce (the `ux` commands), who gets hurt
   and how, the shot's path, and **the smallest change that would make it clear** (give exact new wording).
   Severity: blocker (could not go on) / major (wrong turn, lost work, wrong belief) / minor (hesitated).
3. What was already clear and must not change.
4. One paragraph: would you keep using it, and at which moment would you have given up?
Only report what you really saw. If a step was fine, say so; do not invent problems.
Reply with: count by severity, the five worst problems with reproduction, and the path of your file.
