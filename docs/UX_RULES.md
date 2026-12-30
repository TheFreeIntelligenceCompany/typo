# Interface rules

Every screen in Typo follows these rules, so that a user who has learned one screen knows them all.
They come from watching first-time users (December 2026). Check a new or changed screen against them.

1. **Footer.** `↑↓ move   Enter <verb>   <other keys>   Esc <word>`: three spaces between items, key
   first, then a plain verb. No `·`, no "to". `Modal::draw` checks this in debug builds.
2. **Esc tells the truth.** `Esc back` when the previous screen returns, `Esc cancel` when it drops a
   question or an edit, `Esc close` when it leaves a screen that only shows things (or whose changes
   are already saved), `Esc deny` on approvals, `Esc skip` on the first-start questions, which go on to
   the next one. No other word. On those questions `Ctrl+C` leaves Typo and saves no answer.
   An approval also names `Ctrl+C stop the reply`, for a user who has changed their mind about all of it.
   **Enter** is `choose` in a list, `open` when it leads to another screen, `next` in a form with more
   steps, `save` on the last step, and otherwise the exact verb (`delete`, `exit`, `allow`, `undo`).
   Hints are ordered: arrows, Enter, other keys, Esc.
   **Permission modes** read `Run freely`, `Ask when risky`, `Ask me first` and `Look only`, with the
   typed value beside the name where it is typed or edited: `Run freely (unrestricted)`.
3. **Esc goes back one screen,** and what was typed there is still there.
4. **Typing is never an answer.** A dialog that opens while the user is typing keeps the text in the
   message box and does not take Enter as a choice until an arrow key is pressed.
5. **Removing, stopping and signing out ask first.** Title `Remove Groq?`, body says what is lost,
   footer `Enter remove   Esc cancel`.
6. **Never claim what was not checked.** "Connected" means the provider answered. Otherwise say
   `key saved, not checked`.
7. **One word per thing.** *Connect* and *Remove* a provider. *Sign in* and *Sign out* of an account.
   *Agent* for a helper that works for you. *Favourites* for the short list of models.
8. **Errors say what happened and what to do next,** in one sentence each, naming one command. No raw
   `curl` or `os error` text. Keep what the user typed so it can be corrected.
   A saved failure reads the same when resumed or listed in `/tree`, and names the provider that was asked.
   `Could not reach Acme (127.0.0.1:9999). Start it, or change its address in /provider.`
9. **Close to a match, ask; never guess.** A list search ignores hyphens, dots and spaces and shows a name
   with one wrong letter after the real matches, for the user to choose. A mistyped name changes nothing and suggests:
   `No theme "blorp". Did you mean ember?` Common other names for a thing are found by search.
   Text that could be a message is held once: `Press Enter again to send it as a message.`
10. **Empty screens teach the next step.** `No <things> yet. <the key or command that adds one>.`
    A search with no result: `No <things> match. Ctrl+U clears the search.`
11. **Lists.** The cursor is `→`, the current item is marked `✓`, more than 8 rows have a search line,
    and `(n/m)` appears only when the list does not fit. Steps are written `Step 1 of 2`.
12. **Results name the thing and end with a period.** `Removed Groq.` Titles use sentence case, with the
    subject after ` · `: `API key · Groq`. Switches read `on` and `off`.
    A command answers in the conversation: text printed past the full screen is painted over.
    What a service returns is shown as lines of text, never as raw JSON or an internal id.
13. **An approval shows all of what it allows,** with its indentation, wrapped for the terminal's
    size at every draw. What does not fit is read with PgUp, PgDn, Home and End, and while a line of a
    command or edit is out of sight the dialog starts on *Deny*. A command that keeps running after
    the turn says so in the question. Only writing counts as typing, not a cursor key or a shortcut.
14. **One layout.** Header rows (explanation, tabs, search), one blank row, then the list; extra keys
    and status below. Text a person must read to decide wraps and is never cut. A long path loses its
    start, so the folder's name stays. Every text field, a search line included, starts with `›`. Text has a contrast of at
    least 4.5 in every bundled theme. Check at 60x18, 80x24, 100x30 and 120x36.
