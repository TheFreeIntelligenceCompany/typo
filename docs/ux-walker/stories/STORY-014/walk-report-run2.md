# STORY-014 run 2 (real model, openrouter/openai/gpt-4o-mini, tmux 120x36 unless stated)

Verdict: warn. Previous findings: fixed 1, open 3, unverified 1.

Real model openrouter/openai/gpt-4o-mini, tmux 120x36. A 15-line streamed answer rendered live; footer showed tokens, cost, context percent, tok/s and timestamp; /copy confirmed "Copied last agent message to clipboard". Footer line 2 now shows "(openrouter) openai/gpt-4o-mini" (F-014-005 fixed). A 3-word prompt cost 15k input tokens with the host skill list loaded (not a typo bug, but the user sees "↑15k").
Still open: a double Ctrl+C within ~250 ms exits typo with no hint (the session died on my first attempt; I hit it by accident again while clearing a draft). A single Ctrl+C on an empty editor shows no "press again to exit" hint. With --no-skills, /copy leaves 16 blank rows between the Welcome Card and the echo box and the card's top two rows are clipped (screens-run2/copy-noskills.txt).
Not walked: /exit variants beyond observing exit, Ctrl+D (brief limited calls). Download-notice finding (F-014-001) not reproduced: with PATH lacking rg/fd and a fresh agent dir, rg and fd were installed into agent/bin with no visible notice.

Flow: steps needed matched the story except where noted; tmux cannot send Shift+Enter or Ctrl+Shift+F.
Evidence: screens-run2/.
