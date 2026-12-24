// scopewright 45, reads i2c
// Decodes the time read from a DS3231 clock chip at address 0x68.

fn start() { this.register = (); }

// The two decimal digits of `value`, one in each half of the byte.
fn two(value) {
    let digits = value.to_hex();
    if digits.len() < 2 { "0" + digits } else { digits }
}

fn feed(chunk, out) {
    if chunk.address != 0x68 || !chunk.ack { return; }
    let data = chunk.data;
    if !chunk.read {
        // the first byte written selects the register that is read next
        if !data.is_empty() { this.register = data[0]; }
        return;
    }
    if this.register == 0 && data.len() >= 7 {
        let time = `${two(data[2] & 0x3F)}:${two(data[1] & 0x7F)}:${two(data[0] & 0x7F)}`;
        let date = `20${two(data[6])}-${two(data[5] & 0x1F)}-${two(data[4] & 0x3F)}`;
        out.put(chunk, `${date} ${time}`, #{ date: date, time: time });
    }
    this.register = ();
}
