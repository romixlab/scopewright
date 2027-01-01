// scopewright 47
// Makes a track with the mean of each second, which tells how far the samples lie from it.

fn analyse(input, settings) {
    let means = track("mean per second", input.unit);
    if input.start == () { return; }

    let from = input.start;
    while from < input.end {
        let to = from + q("1 s");
        // A second without a sample gets no value: its mean is an error.
        try { means.average(input, from, to); } catch { }
        from = to;
    }
}
