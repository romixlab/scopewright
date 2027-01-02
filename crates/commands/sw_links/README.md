# sw_links

The links of the sessions: `sw:12` in an agent's answer leads to a target of a project. The crate keeps the links given
out, looks up what each leads to and whether it is still there, and shows it in the view.

It also answers `capture.find`, what a caller means by a link, a name or the selection, and puts a stretch of the timeline
into words for an agent.

Layer `commands`, builds for wasm32. It reaches the app through `LinkHost` and a session through `LinkedSession`.
`sw_commands` implements both and serves the commands.
