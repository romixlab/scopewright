// scopewright 45
// Makes a track with the duty cycle of a PWM signal: the part of each period it is high, in percent.

fn settings() {
    #{ level: "1.65 V" }
}

fn analyse(input, settings) {
    let duty = track("duty cycle", "%");
    if input.start == () { return; }

    // A period goes from one rising edge to the next, with a falling one between them.
    let rose = ();
    let fell = ();
    for edge in input.edges(input.start, input.end, q(settings.level).value()) {
        if !edge.rising {
            fell = edge.at;
            continue;
        }
        if rose != () && fell != () {
            let high = (fell - rose).value();
            let period = (edge.at - rose).value();
            duty.put(rose, 100.0 * high / period);
        }
        rose = edge.at;
        fell = ();
    }
}
