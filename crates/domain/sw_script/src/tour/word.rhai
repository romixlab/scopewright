// scopewright 47
// Leads the view over the word of the demo: along as it is recorded, then all of it, then into one column of its O, where
// the word is written again, and back out. Put it over a stretch that begins where the recording begins.

// What to change for a recording of your own: the lanes to show, by the start of their names, how long the recording lasts,
// when the dive begins, and its legs. A leg takes some seconds and ends at a place, `to`: a start and a length in seconds
// from the beginning of the stretch.
let names = ["GPIO port"];
let lasts = 6.145664;
let dive = 9.0;
let legs = [
    #{ takes: 2.8, to: [1.132096, 0.080864] },
    #{ takes: 2.8, to: [1.146992, 0.001064] },
    #{ takes: 1.4, to: [1.147174, 0.000056] },
    #{ takes: 1.0, to: [0.0, lasts] },
];

// The 3 s around the playhead, which stands at 80 %. The view adds 5 % of room on each side by itself.
fn along(t) {
    let length = 3.0 / 1.1;
    [t - 0.9 - length / 2.0, length]
}

// `part` once it was shown for `seconds`: a little more of it each second, so the picture never stands still.
fn crept(part, seconds) {
    let more = part[1] * 0.01 * seconds;
    [part[0] - more / 2.0, part[1] + more]
}

// The view on its way from `a` to `b`, `share` of the way from 0 to 1: slow at both ends, zooming evenly.
fn between(a, b, share) {
    let eased = share * share * (3.0 - 2.0 * share);
    let length = a[1] * (b[1] / a[1]) ** eased;
    let across = (b[0] - a[0]) / (a[1] - b[1]);
    [a[0] + across * (a[1] - length), length]
}

// The place `t` seconds into `legs`, which begin at `from`.
fn dived(from, legs, t) {
    for leg in legs {
        if t < leg.takes { return between(from, leg.to, t / leg.takes); }
        t -= leg.takes;
        from = leg.to;
    }
    from
}

let here = scripts.entries.here();
if here == () || !("Stretch" in here.place) { throw "put this script over a stretch of the timeline"; }
let start = here.place.Stretch.start;

let lanes = [];
for info in capture.tracks(#{ tape: (), source: (), name: () }, (), 100).tracks {
    for name in names { if info.name.starts_with(name) { lanes.push(info.track); } }
}

let is_shown = false;
let was_whole = false;
loop {
    let here = scripts.entries.here();
    if here.is_playing {
        let t = (here.playhead - start).value("s");
        // the view glides to the whole recording once and has half a second for it
        let is_whole = t >= lasts && t < lasts + 0.5;
        let part = if t < lasts { along(t) } else if is_whole { [0.0, lasts] } else {
            let held = crept([0.0, lasts], min(t, dive) - lasts - 0.5);
            if t < dive { held } else { dived(held, legs, t - dive) }
        };
        let range = #{ start: start + q("1 s") * part[0], end: start + q("1 s") * (part[0] + part[1]) };
        // refused once you move the view yourself: it is yours then
        try {
            if !is_shown { view.show(range, lanes); is_shown = true; }
            if !is_whole { view.glide(range, q("0 ms")); } else if !was_whole { view.glide(range, q("300 ms")); }
        } catch { }
        was_whole = is_whole;
    }
    sleep(q("16 ms"));
}
