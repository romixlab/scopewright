# sw_record_ui

The Record panel: every input with its live level, its own record button, its set-up and its trouble.

Layer `ui`. `RecordPanel` lists the session's inputs, sound cards, ADCs, power channels and buses alike, from
`session.sources.list`, follows their levels with `session.inputs.readings` and sends every click as a command
through the gate. What one kind of input adds to Set up, to Technical details and to the trouble lines comes in as an
`InputParts`, which the product crate hands over, so this crate knows no sound card.

Each module draws one part: `header`, `list`, `row`, `meter`, `verdict`, `setup`, `tracks`, `trouble`, `delay`,
`empty` and `wide`. `follow` keeps the stream of levels, `model` holds what is read and sent.
