// scopewright 45
// Makes a track with the power, from a current and the voltage of its supply.

// An analysis reads one series: here the current. The voltage is a setting.
fn settings() {
    #{ voltage: "5 V", every: "100 ms" }
}

fn analyse(input, settings) {
    if input.unit != "A" {
        throw `this needs a current, not a series in ${input.unit}`;
    }
    let power = track("power", "W");
    if input.start == () { return; }

    let volts = q(settings.voltage).value();
    let every = q(settings.every);
    let from = input.start;
    while from < input.end {
        let to = from + every;
        // a step without a sample gets no value
        try {
            power.put(from, volts * input.mean(from, to));
        } catch { }
        from = to;
    }
}
