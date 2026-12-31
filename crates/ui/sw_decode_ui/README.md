# sw_decode_ui

Decoders attached to tracks, their parameters, and decoded items as tables.

Layer `ui`. `panel` is the Decoders panel (DEC-1), `model` its calls to the session, `view` how it is
drawn. A decoder of logic lines gets a channel for each line, and any decoder with parameters a form of them (DEC-10):
`lanes` reads the digital lanes of the project, `lines` is the choice of the channels, `params` the form.
