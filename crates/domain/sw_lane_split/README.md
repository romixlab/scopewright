# sw_lane_split

How a track of a value of any type splits into lanes, from the description of the type alone.

Layer `domain`, builds for wasm32. `Split::of` walks a type into parts: a state for an enum and a bool, a number, a text,
the errors of a result. A part inside a variant, an option or a result holds nothing where the item does not have it. What
gets no lane (a list, a long array, nesting past the limit) is listed with the reason.

`bands` lays a part's values along the time shown, reading at most a few items per point of the screen. `Source` finds
the type of a track in its run's own file and `with_lane` gives its items as the timeline shows them. `Choice` says which
parts show, and `apply` writes that into a saved layout.

`Arranged` edits how the lanes are arranged in a saved layout: their order, size, and which show and are pinned. A bank of
signals in one lane stands among them at the place of its track. `Edits` tells each edit to the timelines that are open.

`sw_field_views_ui` draws the lanes; `sw_commands` serves the choice and the edits as commands.
