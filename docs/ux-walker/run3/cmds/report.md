# Run 3 walker "cmds" (partial; 30-call budget)
Enumerated 57 slash commands from the completion menu (settings provider setup theme help model tree thinking scoped-models export import share bug copy name session status free usage buy-credits dashboard tos privacy-policy close-other-session invite referrals redeem feedback gift whats-new update copy-code rename tools todos tasks subagents shells todo goal loop permissions peers fast agent mode changelog hotkeys fork clone trust login logout new clear compact resume reload hooks reload-app exit quit dream llama mcp) plus /help and /hotkeys.
Session had 4 real model turns (one ls tool call).
## Tested, 120x36 (text capture; no-arg, valid, invalid, 300-char where it takes args)
Pass: help hotkeys whats-new status session tos privacy-policy invite referrals tools(+full,+bogus,+300) copy copy-code(+1,+abc,+300) update hooks todo(+add,+clear) shells peers(+bogus) permissions(+bogus) fast bogus agent(+bad) mode thinking(+bogus,+high) name(+arg) goal loop(+list,+300,+delete all).
## Dialogs, PNG + ANS rendered
120x36: model scoped-models settings provider theme login resume tree fork trust mcp tasks share(Esc, not confirmed) bug(Esc) feedback(Esc) import llama thinking.
80x24 and 50x20: model scoped-models settings provider theme login resume tree fork trust mcp tasks share bug.
Files are in this directory (names start with _ because / was mapped to _).
## Not covered (budget)
export new clear compact reload reload-app logout free gift redeem close-other-session dream clone exit quit buy-credits dashboard (these open a browser, skipped), setup, long/invalid args for dialog commands, visual inspection of most PNGs (only _model-d50.png and _settings-d80.png were viewed).
/mcp at 120x36 showed no visible output in the text tail: unverified.
## Findings: see findings.json (0 high, 2 medium, 4 low)
