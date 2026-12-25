// scopewright 46
// Decodes the text of a GPS receiver: a sentence each, with its checksum, and the height of a fix.

fn start() { this.rest = blob(); }

// Bytes are missing: the start of a sentence has no end any more.
fn gap(lost, out) { this.rest = blob(); }

// `value` as two digits in base 16.
fn two(value) {
    let digits = value.to_hex();
    if digits.len() < 2 { "0" + digits } else { digits }
}

fn feed(chunk, out) {
    this.rest += chunk.data;
    for line in this.rest.take_lines() {
        // $GPGGA,...*47: the checksum covers what stands between $ and *
        let from = line.index_of("$");
        let cut = line.index_of("*");
        if from < 0 || cut < from { continue; }
        let body = line.sub_string(from + 1, cut - from - 1);
        let told = line.sub_string(cut + 1, 2);
        let fields = body.split(",");
        let values = #{ fields: fields.len(), ok: told.to_lower() == two(xor(body)) };
        if values.ok && fields[0].ends_with("GGA") && fields.len() > 9 && fields[9] != "" {
            // An error ends the decoder for good, and a receiver may leave a field empty.
            try { values.satellites = parse_int(fields[7]); } catch { }
            try { values.height = q(`${fields[9]} m`); } catch { }
        }
        out.put(chunk, fields[0], values);
    }
    // no sentence is that long: this is no text
    if this.rest.len() > 4096 { this.rest = blob(); }
}
