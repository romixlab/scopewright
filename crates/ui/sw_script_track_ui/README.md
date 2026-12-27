# sw_script_track_ui

The scripts tied to places of the timeline, as the timeline shows them: their lane, their menus, and the card that asks
before their first play.

`ScriptTrack` is a timeline's part in it. The timeline gives it each frame its view and its session. It tells the session
how the timeline plays, which is how scripts start on time, and it holds play until the person saw what the scripts do.
Everything it changes is a command of `scripts.entries` or `view`.
