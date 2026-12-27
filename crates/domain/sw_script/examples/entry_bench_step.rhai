// scopewright 47
// A step of a bench run: sets VIO, waits until it is there, and holds it. Put it over a stretch.
safe(#{ "pw0.vio.level": q("0 V") });

let wanted = q("3.3 V");
let tolerance = q("100 mV");

// Runs at the end of the stretch, and also when another step fails and the bench run stops.
on_end(|| { pw0.vio.level = q("0 V"); });
pw0.vio.level = wanted;

// Reading the level fails with `Busy` until VIO settled.
let level = ();
let is_there = false;
for attempt in 0..100 {
    sleep(q("10 ms"));
    try { level = pw0.vio.level; } catch { continue; }
    is_there = level >= wanted - tolerance && level <= wanted + tolerance;
    if is_there { break; }
}
// An error of a step fails the whole bench run: no later step is sent.
if !is_there { throw `VIO did not reach ${wanted} within 1 s`; }
print(`VIO is at ${level}`);

loop { sleep(q("1 s")); }
