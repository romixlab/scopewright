# sw_items

Item types on tracks that no ww_stdlib crate owns: power readings, USB Power Delivery messages, register accesses,
decoded fields, acts on the Who track.

Layer `contracts`, `no_std`. Written so far: `act`, the item type of the Who track (AI-8): an `ActView` of
`sw_api_types` as a span, one track per actor. `schema/v{VERSION}.json` describes each item type.
