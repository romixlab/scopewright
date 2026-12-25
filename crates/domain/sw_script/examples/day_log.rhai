// scopewright 46
// Logs the current for a day: a reading each minute, and a line with the lowest and the highest each hour.

let minutes = 24 * 60;
let due = now();
let low = ();
let high = ();

for minute in 0..minutes {
    let amps = q(pw0.meter.reading.current);
    if low == () || amps < low { low = amps; }
    if high == () || amps > high { high = amps; }

    let done = minute + 1;
    progress(done, minutes);
    if done % 60 == 0 {
        print(`hour ${done / 60}: ${low} to ${high}`);
        low = ();
        high = ();
    }

    due = due + q("60 s");
    sleep_until(due);
}
