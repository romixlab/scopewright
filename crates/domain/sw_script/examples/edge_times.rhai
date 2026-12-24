// scopewright 45
// Makes a track with the time between two rising edges.

fn settings() {
    #{ level: "1.65 V" }
}

fn analyse(input, settings) {
    let periods = track("time between edges", "s");
    if input.start == () { return; }

    let level = q(settings.level).value();
    let last = ();
    let from = input.start;
    let to = from;
    while to <= input.end {
        // One call gives at most 5,000 crossings, so the time is read in steps, each from the last crossing on.
        to = to + q("100 ms");
        for edge in input.edges(from, to, level) {
            from = edge.at;
            if !edge.rising { continue; }
            if last != () { periods.put(last, (edge.at - last).value()); }
            last = edge.at;
        }
    }
}
