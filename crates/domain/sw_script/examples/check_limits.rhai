// scopewright 47
// Checks that a signal stays between two limits: marks each stretch outside, with its worst value.

fn settings() { #{ low: "4.75 V", high: "5.25 V" } }

// Marks what lies from `from` to `to` when it is above `limit`, or below it.
fn mark(failed, input, from, to, limit, is_high) {
    let last = to + q("1 ns");
    let worst = if is_high { input.max(from, last) } else { input.min(from, last) };
    // a value at the limit is within it
    let over = if is_high { worst - limit.value(input.unit) } else { limit.value(input.unit) - worst };
    if over <= 0.0 { return; }
    let title = if is_high { "too high" } else { "too low" };
    failed.item(from, to, title, #{ value: q(`${worst} ${input.unit}`).to_string(), limit: limit.to_string(), ok: false });
}

fn check(failed, input, limit, is_high) {
    let from = input.start; let to = from; let step = q("100 ms");
    while to <= input.end {
        // One call gives at most 5,000 crossings, so a fast signal is read in shorter steps.
        let edges = [];
        try { edges = input.edges(from, to + step, limit); } catch (error) {
            if step < q("1 us") { throw error; }
            step = step / 2; continue;
        }
        to = to + step;
        for edge in edges {
            if edge.rising != is_high { mark(failed, input, from, edge.at, limit, is_high); }
            from = edge.at;
        }
    }
    mark(failed, input, from, input.end, limit, is_high);
}

fn analyse(input, settings) {
    let failed = track("outside the limits");
    if input.start == () { return; }
    check(failed, input, q(settings.low), false); check(failed, input, q(settings.high), true);
}
