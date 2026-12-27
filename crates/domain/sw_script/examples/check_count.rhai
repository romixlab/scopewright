// scopewright 47
// Checks that a signal rises through a level so many times, no more and no less.

fn settings() {
    #{ level: "1.65 V", edges: 10 }
}

fn analyse(input, settings) {
    let failed = track("wrong count");
    if input.start == () { return; }

    let level = q(settings.level);
    let count = 0;
    // the first edge that is one too many, else the whole stretch
    let first = input.start;
    let from = input.start; let to = from; let step = q("100 ms");
    while to <= input.end {
        // One call gives at most 5,000 crossings, so a fast signal is read in shorter steps.
        let edges = [];
        try { edges = input.edges(from, to + step, level); } catch (error) {
            if step < q("1 us") { throw error; }
            step = step / 2; continue;
        }
        to = to + step;
        for edge in edges {
            from = edge.at;
            if !edge.rising { continue; }
            count += 1;
            if count == settings.edges + 1 { first = edge.at; }
        }
    }
    if count == settings.edges { return; }
    let title = if count > settings.edges { "too many edges" } else { "too few edges" };
    failed.item(first, input.end, title, #{ value: `${count} edges`, limit: `${settings.edges} edges`, ok: false });
}
