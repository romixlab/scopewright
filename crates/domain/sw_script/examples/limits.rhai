// scopewright 47
// Tests a powered device against limits: prints a line for each value, and fails when one is outside.

on_end(|| { pw0.plug.vbus_mode = "ForceOff"; });
pw0.plug.vbus_mode = #{ ForceOn: #{ max_voltage: q("5.5 V") } };
let is_on = false;
for attempt in 0..100 {
    sleep(q("20 ms"));
    if pw0.meter.vbus_plug > q("4.5 V") { is_on = true; break; }
}
if !is_on { throw "the supply did not come up within 2 s"; }
// the inrush current is over
sleep(q("200 ms"));

let reading = pw0.meter.reading;
let tests = [
    #{ name: "voltage", value: pw0.meter.vbus_plug, low: q("4.75 V"), high: q("5.25 V") },
    #{ name: "current", value: q(reading.current), low: q("50 mA"), high: q("500 mA") },
];

let failed = 0;
for test in tests {
    let passed = test.value >= test.low && test.value <= test.high;
    let word = if passed { "PASS" } else { "FAIL" };
    print(`${word} ${test.name}: ${test.value}, from ${test.low} to ${test.high}`);
    if !passed { failed += 1; }
}
if failed > 0 {
    throw `${failed} of ${tests.len()} tests failed`;
}
