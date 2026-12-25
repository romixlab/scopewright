// scopewright 46
// Switches the supply of the plug on, waits until it settled, and prints voltage and current.

// The supply goes off however the script ends.
on_end(|| { pw0.plug.vbus_mode = "ForceOff"; });
pw0.plug.vbus_mode = #{ ForceOn: #{ max_voltage: q("5.5 V") } };

// Settled: above the lowest voltage that counts, and two readings in a row within 20 mV.
let settled = false;
let before = q("0 V");
for attempt in 0..100 {
    sleep(q("20 ms"));
    let volts = pw0.meter.vbus_plug;
    let step = if volts > before { volts - before } else { before - volts };
    if volts > q("4.5 V") && step < q("20 mV") {
        settled = true;
        break;
    }
    before = volts;
}
if !settled {
    throw "the supply did not settle within 2 s";
}

let reading = pw0.meter.reading;
print(`voltage: ${pw0.meter.vbus_plug}`);
print(`current: ${q(reading.current)}`);
