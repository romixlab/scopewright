// scopewright 45
// Draws the track "current" against the track "VIO" in an XY view.

// The channel of the last series in the list called `name`.
fn channel(name) {
    let after = ();
    let found = ();
    loop {
        let page = capture.tracks(#{ tape: (), source: (), name: name }, after, 100);
        for info in page.tracks {
            if info.kind == "Series" && info.name == name {
                found = #{ run: info.track.run, track: info.track.track, channel: 0 };
            }
        }
        if page.next == () { break; }
        after = page.next;
    }
    if found == () {
        throw `no series is called "${name}"`;
    }
    found
}

let pair = #{ x: channel("VIO"), y: channel("current") };
layouts.open_widget("xy-view", #{ Pair: pair }, "Beside");
print("drawn: VIO across, current up");
