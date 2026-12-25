// scopewright 46
// Scans the I2C bus of the plug and prints the address of each chip that answers.

on_end(|| {
    // the supply first: it goes off also when the next call fails
    pw0.vio.level = q("0 V");
    pw0.i2c[0].i2c_configure(#{ mode: "Disabled", io_level: () });
});

// The bus takes its level from VIO, so VIO comes first; a read fails with `Busy` until it settled.
pw0.vio.level = q("3.3 V");
let level = ();
for attempt in 0..100 {
    sleep(q("10 ms"));
    try { level = pw0.vio.level; } catch { }
    if level != () { break; }
}
if level == () {
    throw "VIO did not settle within 1 s";
}

let master = #{ speed: q("100 kHz"), monitor: false, stretch_timeout: () };
pw0.i2c[0].i2c_configure(#{ mode: #{ Master: master }, io_level: () });

let chips = pw0.i2c[0].i2c_scan();
for chip in chips {
    print(`0x${chip.Seven.to_hex()}`);
}
print(`${chips.len()} found`);
