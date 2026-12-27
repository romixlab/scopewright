// scopewright 47
// Marks each dip of the plug's current while a recording is made, and says so. Set it to "while recording".

let filter = #{ tape: (), source: #{ role: "pw0", path: "plug.current" }, name: () };
let track = ();
let place = ();
loop {
    let page = capture.tracks(filter, place, 100);
    for info in page.tracks { if info.open { track = info.track; } }
    place = page.next;
    if place == () { break; }
}
if track == () { throw "the current of the plug is not recorded: record it too"; }

// The first value after `after` that is less or greater than `level`; `()` once the recording ended.
fn next_value(track, after, op, level) {
    let test = #{ types: [], text: (), field: #{ field: "value", op: op, value: level } };
    loop {
        let wait = #{ tracks: [track], filter: test, after: after, at_most: q("60 s"), detail: "Line" };
        let waited = capture.wait_item(wait);
        if waited == "Ended" { return (); }
        if "Item" in waited { return waited.Item; }
        after = waited.TimedOut.until;
    }
}

let after = now();
loop {
    // The current has to be there first: one that never rose has no dip.
    let high = next_value(track, after, "Gt", "100 mA");
    if high == () { break; }
    let dip = next_value(track, high.at, "Lt", "50 mA");
    if dip == () { break; }
    after = dip.at;
    // Ask before you act: past ten dips a minute the answer is no, and the lane counts what was left out.
    if !scripts.entries.fire() { continue; }
    view.mark(#{ Time: dip.at }, `dip to ${dip.line}`, "Flag");
    // One notice a second is the most. The marker is there without it.
    try { session.notify(`The current fell to ${dip.line}`); } catch { }
}
