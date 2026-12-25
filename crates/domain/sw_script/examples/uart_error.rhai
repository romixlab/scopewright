// scopewright 47
// Waits for a line with ERROR on the UART of the header, then saves the second before it as a tape.

// Older recordings have a track of this UART too: only the one that still records is open.
let rx = #{ tape: (), source: #{ role: "pw0", path: "uart[1].rx" }, name: () };
let track = ();
let place = ();
loop {
    let page = capture.tracks(rx, place, 100);
    for info in page.tracks {
        if info.open { track = info.track; }
    }
    place = page.next;
    if place == () { break; }
}
if track == () { throw "uart[1] is not recorded: start that first"; }

// One wait lasts at most a minute; the next one goes on where it stopped.
// The filter sees one chunk at a time, so it misses a word that came in two.
let after = now();
let error = ();
while error == () {
    let filter = #{ types: [], text: "ERROR", field: () };
    let wait = #{ tracks: [track], filter: filter, after: after, at_most: q("60 s"), detail: "Line" };
    let waited = capture.wait_item(wait);
    if waited == "Ended" { throw "the recording ended without an error"; }
    if "TimedOut" in waited {
        after = waited.TimedOut.until;
    } else {
        error = waited.Item;
    }
}

let range = #{ start: error.at - q("1 s"), end: error.at + q("1 ms") };
capture.save_span(#{ range: range, tracks: [track], name: "before the error" });
print(`saved the second before: ${error.line}`);
