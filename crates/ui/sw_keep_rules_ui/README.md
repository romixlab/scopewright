# sw_keep_rules_ui

The keep rules of the tracks (REC-27): the dialog that sets one, its entry in a lane's menu, and the sign on a lane's head.

Layer `ui`. `KeepRules` is held by the timeline, which hands it each frame: `follow` reads the rules before the lanes
draw, `on_lanes` adds the entry to a lane's menu, `sign` draws how a rule stands, `chosen` and `show` open and draw the
dialog, and `send` sends a change as a command of the session.

`form` is a rule as the dialog changes it and in words, `dialog` draws it, `sign` is the part on the head, and `calls`
holds the commands. The timeline's own tests drive the dialog as a person does.
