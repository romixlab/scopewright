// scopewright 46
// Decodes binary frames: a start byte 0xA5, a length, that many bytes, and a CRC-8 over all before it.

fn start() { this.rest = blob(); }

fn gap(lost, out) { this.rest = blob(); }

fn feed(chunk, out) {
    if this.rest.is_empty() { this.first = chunk; }
    this.rest += chunk.data;
    loop {
        // what stands before a start byte belongs to no frame
        let begin = this.rest.find(0xA5, 0);
        if begin < 0 {
            this.rest = blob();
            break;
        }
        this.rest.take(begin);

        if this.rest.len() < 2 { break; }
        let size = this.rest[1] + 3;
        if this.rest.len() < size { break; }
        let frame = this.rest.extract(0, size);
        let body = frame.extract(2, size - 3);
        let is_whole = crc8(frame.extract(0, size - 1)) == frame[size - 1];
        out.put(this.first, chunk, "frame", #{ length: body.len(), bytes: body, ok: is_whole });
        // After a wrong checksum the start byte may be a false one, with a frame behind it: go on one byte later.
        if is_whole {
            this.rest.take(size);
            this.first = chunk;
        } else {
            this.rest.take(1);
        }
    }
}
