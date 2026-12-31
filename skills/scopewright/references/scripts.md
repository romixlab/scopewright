# Scripts for Scopewright

A script is a file in Rhai, which reads like JavaScript. It calls the commands of the app and of its devices: switch, wait,
record, measure, judge. It has no files, no network and no other programs.

## The way

1. Read the topic, and look up the commands that the job needs.
2. Write the file. Take the one below as a pattern.
3. Check it, and mend each line that the check names.
4. Try it on the pretend dongle, which has the role `pw0`.
5. Give it to the person, or run it in the app.

```sh
scopewright guide scripts
scopewright guide --find "scan an I2C bus"
scopewright script check supply_test.rhai
scopewright script test supply_test.rhai --time 30s
```

Both end with 0 when all is well. `check` ends with 2 when it found an error, `test` with 1 when the script failed. With
`--json` each event is an object on a line of its own.

## A whole test

It records, measures and judges, and leaves the supply off:

<!-- text:from example supply_test.rhai -->

```rhai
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
```

<!-- text:end -->

## What misleads

- **A pass on the pretend dongle says that the script works, not that the person's device does.** Its values are made up.
- A device with another role is unknown to `check` on the command line: it warns, and does not list the command. In the app
  the check knows each connected device.
- A command answers before the voltage is there. Wait until the value settled, in a loop with a limit.
- A meter measures one place. That of the dongle sees the current of the plug's VBUS, not that of VIO.
- A recording lags a moment behind. `capture.wait_item` waits until it holds what you will measure.
- `safe(..)` names the values that outputs get however the script ends. Put it first, with the values written out.
- A quantity has its unit: `q("3.3 V")`. A bare number is refused. An answer of `capture.ask` has plain numbers beside a `unit`.
- A failed test ends with `throw`, so the run counts as failed. A printed "FAIL" alone does not.
- The first line names the version of the commands. `check` warns with the right one when it is missing.

## On the real device

A script reaches a real device only in the open app. With the MCP tools, `scripts.create` takes the text, `scripts.check`
checks it there and `scripts.run` starts it. Each call in it needs the permission that you would need. Without them, the
person opens a Script tile, pastes the text and presses Run.

## Other kinds of scripts

An analysis makes tracks from a track, a decoder reads the bytes of a bus. Topic `tracks` has both. Check one with its use:

```sh
scopewright guide tracks
scopewright script check dips.rhai --use analysis
scopewright script check pmbus.rhai --use decoder
```
