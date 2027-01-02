# sw_keeps

The keep rules of recorded tracks at work (REC-27): a long recording keeps a track for its last minutes or up to a size, and all
of it around what a decoder found.

- `Keeps`: the rules of a session's tracks and the decoders that read these, shared by all that hold its captures.
- `Keeps::follow`: has the store apply the rules as the project has them now.
- `lets_go_by`: whether a store lets go of data by a rule, as not every rule can work in a file.
- `Reads`: what a decoder reads, so that no data goes before it is read.
- `KeepReader`: what a decoder tells the tracks it reads: what of them to keep, and how far it is.

Layer `domain`. `sw_capture` puts a new track under its rule and hands out the reader; the store of eventfull does the keeping.
