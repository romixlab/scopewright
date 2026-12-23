// scopewright 45
// Marks each dip of a supply below a limit, with its lowest value and how long it was.

fn settings() {
    #{ limit: "4.75 V", longest: "10 ms" }
}

fn analyse(input, settings) {
    let dips = track("dips");
    if input.start == () { return; }

    let longest = q(settings.longest);
    let fell = ();
    for edge in input.edges(input.start, input.end, q(settings.limit).value()) {
        if !edge.rising {
            fell = edge.at;
        } else if fell != () {
            let lasted = edge.at - fell;
            let lowest = q(`${input.min(fell, edge.at)} ${input.unit}`);
            // `ok: false` shows the item as bad
            dips.item(fell, edge.at, "dip", #{ lowest: lowest, lasted: lasted, ok: lasted <= longest });
            fell = ();
        }
    }
}
