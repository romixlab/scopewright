// scopewright 45
// Sweeps VIO from 1.8 V to 3.3 V and plots the current at each step on a track.

// Reading the level fails with `Busy` until VIO settled.
fn wait_for_vio() {
    let level = ();
    for attempt in 0..100 {
        sleep(q("10 ms"));
        try { level = pw0.vio.level; } catch { }
        if level != () { return level; }
    }
    throw "VIO did not settle within 1 s";
}

on_end(|| { pw0.vio.level = q("0 V"); });

let made = capture.create_tracks(#{ tape: (), tracks: [
    #{ name: "VIO", kind: "Series", unit: "V" },
    #{ name: "current", kind: "Series", unit: "A" },
] });

let level = q("1.8 V");
while level <= q("3.3 V") {
    pw0.vio.level = level;
    let volts = wait_for_vio();
    // the target needs a moment at the new level before its current means something
    sleep(q("50 ms"));
    let amps = q(pw0.meter.reading.current);
    let at = now();
    capture.append(made[0], [#{ at: at, end: (), value: #{ Quantity: volts } }]);
    capture.append(made[1], [#{ at: at, end: (), value: #{ Quantity: amps } }]);
    print(`${volts}: ${amps}`);
    level = level + q("300 mV");
}
