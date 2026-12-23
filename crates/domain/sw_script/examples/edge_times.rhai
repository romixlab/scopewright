// scopewright 45
// Makes a track with the time between two rising edges.

fn settings() {
    #{ level: "1.65 V" }
}

fn analyse(input, settings) {
    let periods = track("time between edges", "s");
    if input.start == () { return; }

    let last = ();
    for edge in input.edges(input.start, input.end, q(settings.level).value()) {
        if !edge.rising { continue; }
        if last != () {
            periods.put(last, (edge.at - last).value());
        }
        last = edge.at;
    }
}
