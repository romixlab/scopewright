---
id: AI-34
title: Lasso for an agent
status: done
summary: The person draws around anything in any window, and an agent gets it as a link on its prompt.
code:
  - crates/product/scopewright/src/areas/
  - crates/product/scopewright/src/app/areas.rs
  - crates/domain/sw_areas/src/store.rs
tests:
  - crates/product/scopewright/tests/it/lasso.rs
  - crates/tests/sw_commands_tests/tests/it/pictures.rs
agents:
  area: views
  can: Get what the person drew around in a window, as a picture and as text.
  reach: [areas.list, areas.look, picture.take#Area]
  words: [lasso, circled, marked area]
---

- The lasso of the window's tools (PLAT-79), `Ctrl+Shift+L` or the command palette draws in any OS window of the app. The
  menu beside the drawing sends it to an agent.
- The only agent gets one line on its prompt, whichever project it works in, as `[sw:31 area on Timeline: ch 1, 12 to 13 ms]`. The app never
  presses Enter. The agent's tile comes to the front with the keyboard, so the person types the question.
- With several agents the menu lists them. With none it starts one, and the area waits for its prompt.
- The link keeps the picture of the area and what lay under it at that moment (AI-33). `view.linked` answers the text,
  `picture.take` the picture. Only the agent that got it and the person see it.
- Another agent's terminal and a tile of no project are blank in what the agent gets, and nothing of them is in the text or
  on the prompt. The tiles of every open project are shown (AI-27). The person's own picture is whole.
- The outline stays with the link's number until the message is sent, the area is dropped in its menu, or the agent ends.
  It hides while the tile it was drawn on is hidden or elsewhere. The pointer over the outline or the link lights both.
- What was drawn is kept as an area (PLAT-79), which holds the limits.
