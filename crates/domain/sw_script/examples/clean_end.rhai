// scopewright 46
// Switches the supply off and on three times, and leaves it as it was, also after an error or a stop.

// Read before anything changes. The function given to `on_end` keeps what it uses.
let before = pw0.plug.vbus_mode;
on_end(|| {
    pw0.plug.vbus_mode = before;
    print("the supply is as it was");
});

for cycle in 1..=3 {
    pw0.plug.vbus_mode = "ForceOff";
    sleep(q("100 ms"));
    pw0.plug.vbus_mode = #{ ForceOn: #{ max_voltage: q("5.5 V") } };
    sleep(q("100 ms"));
    let state = pw0.plug.vbus;
    if state != "On" {
        throw `cycle ${cycle}: the supply is ${state}`;
    }
    print(`cycle ${cycle}: on`);
    progress(cycle, 3);
}
