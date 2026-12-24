---
id: AI-34
title: Lasso for an agent
status: done
summary: The person draws around anything in any window, and an agent gets it as a link on its prompt.
code:
  - crates/product/scopewright/src/lasso.rs
  - crates/product/scopewright/src/app/lassoed.rs
  - crates/domain/sw_commands/src/pictures/lassos.rs
tests:
  - crates/product/scopewright/tests/it/lasso.rs
  - crates/domain/sw_commands/tests/it/pictures.rs
---

- Edit > Lasso for an agent, `Ctrl+Shift+L` or the command palette lets the person draw once, in any OS window of the app.
  Esc cancels.
- The project's only agent gets one line on its prompt, as `[sw:31 lasso on Timeline: ch 1, 12 to 13 ms]`. The app never
  presses Enter. The agent's tile comes to the front with the keyboard, so the person types the question.
- With several agents a chooser opens at the lasso. With none it offers to open an agent, and the lasso waits for it.
- The link keeps the picture of the area and what lay under it at that moment (AI-33). `view.linked` answers the text,
  `picture.take` the picture. Only the agent that got it and the person see it.
- The outline stays with the link's number until the message is sent, the lasso is dropped in its menu, or the agent ends.
  It hides while the tile it was drawn on is hidden or elsewhere. The pointer over the outline or the link lights both.
- Named limits hold the count and the bytes of the kept lassos; the oldest go.
