---
id: DEC-11
title: Decoder chains
status: wip
summary: A decoder reads the output of another one, so levels become bytes, bytes calls, and calls the registers of a chip.
code:
  - crates/domain/sw_attach/src/chain.rs
  - crates/domain/sw_attach/src/listed.rs
  - crates/domain/sw_attach/src/decoding/inputs.rs
  - crates/domain/sw_decode/src/inputs.rs
  - crates/domain/sw_decode/src/outputs.rs
  - crates/domain/sw_decode/src/tracks.rs
  - crates/ui/sw_decode_ui/src/model.rs
tests:
  - crates/domain/sw_decode/tests/it/chain.rs
  - crates/tests/sw_commands_tests/tests/it/chained.rs
  - crates/ui/sw_decode_ui/tests/it/decoders.rs
related: [DEC-1, DEC-8, DEC-9, DEC-10, DEC-12]
agents:
  area: analyse
  can: Attach a decoder to the output of another, such as registers of a chip to I2C calls read off lines.
  reach: [session.sources.attach_decoder]
  lacks: The outputs of a DBC file saved with a project are no sources once it is opened again.
  words: [stack, layers, protocol]
---

- An output of an attached decoder is a source like any other: `session.sources.list` has it, with the role `decoder-N` and
  the name of the output. The Decoders panel offers it, off with the reason where its items are of another type.
- The second reads each item once the first wrote it, while a recording goes on too. All its inputs come from one decoder.
- The first starts anew, as with another text of its script or another content of its file: what the second made goes, and
  it decodes again.
- The first is detached: the tracks of the second go, and its job says that its source is gone. It stays attached.
- Where the input of the first broke off, or an item could not be read, its tracks of messages have a gap up to the next
  message. The second is told of it, and joins nothing over it.
- A project keeps the chain, and it comes back in order (DEC-12). A saved output whose decoder is not kept is a source too.
- A decoder that would read what is made of its own output is refused, and so is a chain of more than 8.
- An output whose value holds until the next one is no source, as it has no messages.
