// scopewright 45
// Makes a track with the duty cycle of a PWM signal: the part of each period it is high, in percent.

fn settings() {
    #{ level: "1.65 V" }
}

fn analyse(input, settings) {
    let duty = track("duty cycle", "%");
    if input.start == () { return; }

    let level = q(settings.level).value();
    // A period goes from one rising edge to the next, with a falling one between them.
    let rose = ();
    let fell = ();
    let from = input.start;
    let to = from;
    let step = q("100 ms");
    while to <= input.end {
        // One call gives at most 5,000 crossings, so the time is read in steps, shorter ones for a fast signal.
        let edges = [];
        try {
            edges = input.edges(from, to + step, level);
        } catch (error) {
            if step < q("1 us") { throw error; }
            step = step / 2;
            continue;
        }
        to = to + step;
        for edge in edges {
            from = edge.at;
            if !edge.rising { fell = edge.at; continue; }
            if rose != () && fell != () {
                duty.put(rose, 100.0 * (fell - rose).value() / (edge.at - rose).value());
            }
            rose = edge.at;
            fell = ();
        }
    }
}
