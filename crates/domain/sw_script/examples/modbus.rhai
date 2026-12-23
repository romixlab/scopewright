// scopewright 45
// Decodes the answers of Modbus RTU devices, with their checksum.

fn start() { this.rest = blob(); }

fn gap(lost, out) { this.rest = blob(); }

// How long the answer at the start of `rest` is, () while that is not known yet.
fn size_of(rest) {
    if rest.len() < 3 { return (); }
    let code = rest[1];
    if code >= 0x80 { 5 } else if code <= 4 { 5 + rest[2] } else { 8 }
}

fn feed(chunk, out) {
    // an answer may start in one chunk and end in a later one
    if this.rest.is_empty() { this.first = chunk; }
    this.rest += chunk.data;
    loop {
        let size = size_of(this.rest);
        if size == () || this.rest.len() < size { break; }
        let frame = this.rest.take(size);
        let code = frame[1];
        let title = switch code {
            3 => "holding registers",
            4 => "input registers",
            6 => "register written",
            _ => if code >= 0x80 { "refused" } else { `function ${code}` },
        };
        // over a frame with its own checksum at the end the sum is 0
        let values = #{ device: frame[0], bytes: frame, ok: crc16_modbus(frame) == 0 };
        if (code == 3 || code == 4) && frame[2] >= 2 {
            values.first = frame.u16_be(3);
        }
        out.put(this.first, chunk, title, values);
        this.first = chunk;
    }
}
