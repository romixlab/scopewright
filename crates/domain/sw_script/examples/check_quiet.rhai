// scopewright 47
// Checks that a signal is quiet: the spread from its lowest to its highest value stays below a limit.

fn settings() {
    #{ spread: "50 mV" }
}

fn analyse(input, settings) {
    let failed = track("too much spread");
    if input.start == () { return; }

    let limit = q(settings.spread);
    let most = limit.value(input.unit);
    if most <= 0.0 { throw "`spread` is a value above 0"; }
    let last = input.end + q("1 ns");
    let spread = input.max(input.start, last) - input.min(input.start, last);
    if spread < most { return; }

    // Where it got too much: the span up to there grows by a thousandth at a time.
    let step = (last - input.start) / 1000;
    if step < q("1 us") { step = q("1 us"); }
    let from = input.start;
    let to = from + step;
    while to < last && input.max(input.start, to) - input.min(input.start, to) < most {
        from = to;
        to = to + step;
    }
    failed.item(from, input.end, "too much spread", #{
        value: q(`${spread} ${input.unit}`).to_string(), limit: limit.to_string(), ok: false,
    });
}
