// scopewright 47
// Powers the device on the plug, records its current, and fails when the mean is outside the limits.
safe(#{ "pw0.plug.vbus_mode": "ForceOff" });

let low = 1.0; // A
let high = 2.0;

// The recording starts before the supply, so the start of the device is on the timeline too.
let meter = #{ role: "pw0", path: "meter.reading" };
pw0.plug.pd.source = "Off"; // a USB PD contract would hold VBUS
pw0.plug.vbus_mode = "ForceOff";
capture.record(#{ sources: [meter], onto: "Gathering" });
pw0.plug.vbus_mode = #{ ForceOn: #{ max_voltage: q("5.5 V") } };
sleep(q("3 s")); // the device started and draws a steady current
let start = now();
sleep(q("1 s"));
let end = now();

// A reading is on the track a moment after it was taken: wait for the first one after the span.
let found = capture.tracks(#{ tape: (), source: meter, name: () }, (), 100).tracks;
if found.len() == 0 { throw "the current was not recorded"; }
let any = #{ types: [], text: (), field: () };
let next = capture.wait_item(#{ tracks: [found[0].track], filter: any, after: end, at_most: q("5 s"), detail: "Line" });
if !("Item" in next) { throw `no reading after the span: ${next}`; }

let question = `{"question":"stats","track":"${found[0].name}","from":"${start}","to":"${end}"}`;
let currents = parse_json(capture.ask(#{ json: question }).json).fields.filter(|field| field.name == "current");
capture.stop();
if currents.len() == 0 { throw "no current in the span"; }
let current = currents[0];
let line = `mean current ${current.mean} ${current.unit} over ${current.count} readings, from ${low} to ${high}`;
if current.mean < low || current.mean > high { throw `FAIL ${line}`; }
print(`PASS ${line}`);
