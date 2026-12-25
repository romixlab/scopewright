// scopewright 47
// Decodes the lines of a text log with their level; a line with ERROR is marked as bad.

fn start() { this.rest = blob(); }

// Bytes are missing: the start of a line has no end any more.
fn gap(lost, out) { this.rest = blob(); }

fn put_line(line, chunk, out) {
    if line.is_empty() { return; }
    let level = "none";
    for word in ["ERROR", "WARN", "INFO", "DEBUG"] {
        if line.contains(word) { level = word; break; }
    }
    let values = #{ level: level };
    if level == "ERROR" { values.ok = false; }
    // a title is short, so a long line is cut
    out.put(chunk, line.sub_string(0, 60), values);
}

fn feed(chunk, out) {
    this.last = chunk;
    this.rest += chunk.data;
    for line in this.rest.take_lines() {
        put_line(line, chunk, out);
    }
    // no line is that long: this is no text
    if this.rest.len() > 4096 { this.rest = blob(); }
}

// The last line may have no end.
fn finish(out) {
    if !this.rest.is_empty() {
        put_line(text(this.rest), this.last, out);
    }
}
