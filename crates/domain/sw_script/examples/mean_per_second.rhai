// scopewright 45
// Makes a track with the mean of each second.

fn analyse(input, settings) {
    let means = track("mean per second", input.unit);
    if input.start == () { return; }

    let from = input.start;
    while from < input.end {
        let to = from + q("1 s");
        // A second without a sample gets no value: its mean is an error.
        try {
            means.put(from, input.mean(from, to));
        } catch { }
        from = to;
    }
}
