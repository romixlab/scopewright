// scopewright 45
// Marks each dip of a supply below a limit, with its lowest value and how long it was.

fn settings() {
    #{ limit: "4.75 V", longest: "10 ms" }
}

// Marks the dip from `from` to `to`; its last sample counts too.
fn mark(dips, input, from, to, longest) {
    let lasted = to - from;
    let lowest = q(`${input.min(from, to + q("1 ns"))} ${input.unit}`);
    // `ok: false` shows the item as bad
    dips.item(from, to, "dip", #{ lowest: lowest, lasted: lasted, ok: lasted <= longest });
}

fn analyse(input, settings) {
    let dips = track("dips");
    if input.start == () { return; }

    let limit = q(settings.limit).value();
    let longest = q(settings.longest);
    // The last crossing, or the start: a dip may be under way there.
    let from = input.start;
    let to = from;
    while to <= input.end {
        // One call gives at most 5,000 crossings, so the time is read in steps.
        to = to + q("100 ms");
        for edge in input.edges(from, to, limit) {
            if edge.rising { mark(dips, input, from, edge.at, longest); }
            from = edge.at;
        }
    }
    // a dip that goes on at the end
    if input.max(from, to) < limit { mark(dips, input, from, input.end, longest); }
}
