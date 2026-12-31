# sw_own_types_testkit

A made item type, `Status`, with every shape a program of its own may send: a bool, a plain enum, an enum with fields,
an option, a result, a short and a long array, a list and nested structs.

Layer `tests`. `api()` is the bundle that defines it, `status_type()` the type in it, `Status::bytes` one item of it, and
`item_crate()` what a run carries so that its file defines the type. No crate of the app knows the type, so its lanes
come from the bundle alone.
