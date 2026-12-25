// scopewright 45
// Decodes the answers of Modbus RTU devices. Bytes that are no answer, such as a request, are one bad item.

fn start() { this.rest = blob(); }
fn gap(lost, out) { this.rest = blob(); }

// How long an answer with the function `code` is, 0 for one not known here; `next` is the byte after the code.
fn size_of(code, next) {
    if code in [1, 2, 3, 4, 0x11, 0x14, 0x17] { return 5 + next; }
    if code > 0x80 { 5 } else if code in [5, 6, 15, 16] { 8 } else { 0 }
}

// Where the first whole answer in `rest` is, () without one: with its own checksum at the end its sum is 0.
fn answer_in(rest) {
    for at in 0..rest.len() - 4 {
        let size = size_of(rest[at + 1], rest[at + 2]);
        if size == 0 || at + size > rest.len() { continue; }
        if crc16_modbus(rest.extract(at, size)) == 0 { return #{ at: at, size: size }; }
    }
}
fn put_bad(bytes, from, to, out) { out.put(from, to, "no answer", #{ bytes: bytes.extract(0, 512), ok: false }); }

fn feed(chunk, out) {
    if this.rest.is_empty() { this.first = chunk; }
    this.last = chunk;
    this.rest += chunk.data;
    loop {
        let found = answer_in(this.rest);
        // an answer has at most 260 bytes: what stands before the last 260 starts none
        let before = if found == () { this.rest.len() - 260 } else { found.at };
        if before > 0 { put_bad(this.rest.take(before), this.first, chunk, out); }
        if this.rest.len() <= chunk.data.len() { this.first = chunk; }      // nothing is left of an earlier chunk
        if found == () { break; }
        let frame = this.rest.take(found.size);
        let values = #{ device: frame[0], bytes: frame, ok: true };
        if frame[1] in [3, 4] && frame[2] >= 2 { values.first = frame.u16_be(3); }
        out.put(this.first, chunk, if frame[1] > 0x80 { "refused" } else { `function ${frame[1]}` }, values);
    }
}
fn finish(out) { if !this.rest.is_empty() { put_bad(this.rest, this.first, this.last, out); } }
