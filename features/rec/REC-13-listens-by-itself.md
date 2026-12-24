---
id: REC-13
title: Listening before a recording
status: planned
summary: The panel listens to a sound card while it is visible and no other program uses the card, and lets it go after.
related: [REC-2, REC-16, DEV-19]
---

- Listening opens the card's stream for its levels alone. Its samples are read and dropped.
- A card another program uses is left alone. Show level takes it over.
- A recording at the same rate and bits joins the running stream.
- The card is let go once the panel is hidden or closed.
- Two panels or agents that listen share one stream.
