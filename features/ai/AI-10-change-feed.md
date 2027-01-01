---
id: AI-10
title: Change feed
status: done
summary: "`session.history.changes` streams what changed in the session, never the data."
code:
  - crates/domain/sw_session/src/changes.rs
  - crates/domain/sw_session_host/src/feed.rs
  - crates/domain/sw_recording/src/arrivals.rs
agents:
  area: project
  can: Follow what changes in a project as it happens, without the data.
  reach: [session.history.changes]
  words: [watch, notify, feed]
---

It resumes from a cursor; a resume from before the kept changes starts with a gap (`sw_session/src/changes.rs`,
`sw_session_host/src/feed.rs`).

- Every area served notes its changes: tapes, recording and acts, comments and markers, the view, the layouts, the
  devices and roles, the actors, grants and approvals. A policy change counts as one of the actors. A refused call,
  or one that changes nothing, is no change.
- Appends to one track fold into one change per 250 ms.
- The sources change as a device under a role comes, goes or serves another API (`sw_recording/src/arrivals.rs`).
