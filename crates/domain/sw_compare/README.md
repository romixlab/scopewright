# sw_compare

The projects a comparison attaches: where each lies in time, how they line up, and what of theirs shows.

- `attach` adds a project to the captures of a comparison, `members` lists those attached.
- `shifted` and `fitted` give the calls that move one: by a shift, or along the map that `fit` makes of two tracks' events.
- `attached_span`, `attached_item` and `attached_on_session` tell where an attached run or item lies in session time.
- `follow_attached` takes what the attached projects added since the last look.

Every function takes the comparison's `sw_capture::Captures`.

Layer `domain`. `sw_session` makes and lines up comparisons with it; `sw_links` and `sw_commands` look up what a link or
a command names in an attached project.
