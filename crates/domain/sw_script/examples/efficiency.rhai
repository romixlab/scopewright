// scopewright 47
// Measures the power of a target over its supply, and keeps it as a table with a plot.

// Reading the level fails with `Busy` until VIO settled.
fn wait_for_vio() {
    let level = ();
    for attempt in 0..100 {
        sleep(q("10 ms"));
        try { level = pw0.vio.level; } catch { }
        if level != () { return q(level); }
    }
    throw "VIO did not settle within 1 s";
}

on_end(|| { pw0.vio.level = q("0 V"); });

// The first column is what is set, the others are what is measured. A number is written with its unit.
let table = data.table("supply-power", [
    #{ name: "supply", unit: "V" },
    #{ name: "current", unit: "mA" },
    #{ name: "power", unit: "mW" },
], #{ conditions: #{ settled_for: q("50 ms") }, replace: true });

let level = q("1.8 V");
while level <= q("3.3 V") {
    pw0.vio.level = level;
    let volts = wait_for_vio();
    sleep(q("50 ms"));
    let amps = q(pw0.meter.reading.current);
    // the row shows on the Data page at once
    table.row(volts, amps, volts * amps);
    level = level + q("300 mV");
}
table.finish();
table.plot("supply", ["current", "power"]);
print(`${table.len()} rows in ${table.path}`);
