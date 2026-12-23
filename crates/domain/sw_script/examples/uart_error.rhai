// scopewright 45
// Waits for a line with ERROR on the UART of the header, then saves the second before it as a tape.

let found = capture.tracks(#{ tape: (), source: #{ role: "pw0", path: "uart[1].rx" }, name: () }, (), 1);
if found.tracks.is_empty() {
    throw "no track of uart[1]: start recording it first";
}
let track = found.tracks[0].track;

// One wait lasts at most a minute; the next one goes on where it stopped.
let after = now();
let error = ();
while error == () {
    let waited = capture.wait_item(#{
        tracks: [track],
        filter: #{ types: [], text: "ERROR", field: () },
        after: after,
        at_most: q("60 s"),
        detail: "Line",
    });
    if waited == "Ended" {
        throw "the recording ended without an error";
    }
    if "TimedOut" in waited {
        after = waited.TimedOut.until;
    } else {
        error = waited.Item;
    }
}

let range = #{ start: error.at - q("1 s"), end: error.at + q("1 ms") };
capture.save_span(#{ range: range, tracks: [track], name: "before the error" });
print(`saved the second before: ${error.line}`);
