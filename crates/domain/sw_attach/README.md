# sw_attach

Decoders attached to the sources of a session: attaching, detaching, how fast they decode, and their tracks as sources.

Layer `domain`. The commands of `session.sources` call it. It reaches the session and the scripts of a project through two
traits, `SessionHost` and `Texts`, and knows neither the process nor who may call.

A decoder can read the output of another one (DEC-11). `chain` tells where the runs of an input come from: the tapes, a
decoder that is attached, or what a project kept of one.

A project keeps its attached decoders (DEC-12). `kept` writes one down, `again` attaches them when the project opens, and
`absent` stands for one that does not run here.

Data under a keep rule goes only once every decoder attached has read it (REC-27): `decoding/keeping.rs` registers each
decoder with the session's captures, and a pass names what it found before it says how far it is.
