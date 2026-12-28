# sw_questions

The answers of `capture.ask` in a shape an agent can afford (AI-36).

Layer `domain`. eventfull answers the questions; `answer` gives the answers their shape:

- Rows that are evenly spaced (buckets, samples, the steps of `tones`) come as columns, in stretches with one start and
  one exact step each. Bands have the hertz where they start and their width. Rows that are not evenly spaced keep a
  time each.
- `fields` picks the columns, `bytes` limits the answer, and `cursor` goes on where one was cut.
- The question `tones` is this crate's own: per step of time the strongest tone and the level in a few bands.
- `listed` tells every question in one line; the question `questions` tells one of them in full.

`rounded` gives the numbers of an answer six significant digits, but never a time or a whole number. The MCP face rounds
with it; answers of the API stay as they are.
