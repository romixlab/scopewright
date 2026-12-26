# sw_attach

Decoders attached to the sources of a session: attaching, detaching, how fast they decode, and their tracks as sources.

Layer `domain`. The commands of `session.sources` call it. It reaches the session and the scripts of a project through two
traits, `SessionHost` and `Texts`, and knows neither the process nor who may call.
