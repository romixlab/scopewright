// scopewright 45
// Reads the temperature register of a sensor at 0x48 every 100 ms for 10 s, into a track.
// Before the first run: VIO is on, and i2c[0] is a master.

let made = capture.create_tracks(#{ tape: (), tracks: [
    #{ name: "temperature", kind: "Series", unit: "K" },
] });

let count = 100;
let due = now();
for reading in 0..count {
    // The times are fixed ahead: how long a read takes does not add up.
    sleep_until(due);
    due = due + q("100 ms");

    let at = now();
    let answer = pw0.i2c[0].i2c_read(#{ Seven: 0x48 }, #{ RepeatedStart: #{ write: [0x00] } }, 2, ());
    // 12 bits, left in two bytes, the high one first; one step is 0.0625 K.
    let steps = from_hex(answer.data).i16_be(0) >> 4;
    let temperature = q("273.15 K") + q("62.5 mK") * steps;
    capture.append(made[0], [#{ at: at, end: (), value: #{ Quantity: temperature } }]);
    progress(reading + 1, count);
}
