// scopewright 47
// Checks that a signal reaches a level within a time from the start of the stretch.

fn settings() {
    #{ level: "3 V", within: "10 ms" }
}

fn analyse(input, settings) {
    let failed = track("too slow");
    if input.start == () { return; }

    let level = q(settings.level);
    let within = q(settings.within);
    if within <= q("0 s") { throw "`within` is a time above 0 s"; }
    let deadline = input.start + within;
    // a sample right at the end of the time counts
    let highest = input.max(input.start, deadline + q("1 ns"));
    if highest >= level.value(input.unit) { return; }
    // Too short a stretch says nothing: that is no pass and no failure.
    if input.end < deadline { throw `the stretch ends before ${within} are over: select a longer one`; }
    failed.item(input.start, deadline, "too slow", #{
        value: q(`${highest} ${input.unit}`).to_string(), limit: level.to_string(), within: within, ok: false,
    });
}
