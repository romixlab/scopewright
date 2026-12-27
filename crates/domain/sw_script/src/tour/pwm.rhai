// scopewright 47
// Leads the view along two PWM outputs and their filtered levels as they are recorded, then zooms into a few periods. Put it
// over a stretch that begins where the recording begins.

// What to change for a recording of your own: the lanes to show, by the start of their names, how many seconds the recording
// lasts, how many the zoom takes, and where it ends: a start and a length in seconds from the beginning of the stretch.
let names = ["PWM X", "X out", "PWM Y", "Y out"];
let lasts = 8.0;
let zoom = 2.0;
let periods = [4.0, 0.0008];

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

let here = scripts.entries.here();
if here == () || !("Stretch" in here.place) { throw "put this script over a stretch of the timeline"; }
let start = here.place.Stretch.start;

let lanes = [];
for info in capture.tracks(#{ tape: (), source: (), name: () }, (), 100).tracks {
    for name in names { if info.name.starts_with(name) { lanes.push(info.track); } }
}

let is_shown = false;
loop {
    let here = scripts.entries.here();
    if here.is_playing {
        let t = (here.playhead - start).value("s");
        let zoomed = t - lasts;
        let part = if zoomed < 0.0 { along(t) } else if zoomed < zoom { between([0.0, lasts], periods, zoomed / zoom) } else {
            crept(periods, zoomed - zoom)
        };
        let range = #{ start: start + q("1 s") * part[0], end: start + q("1 s") * (part[0] + part[1]) };
        // refused once you move the view yourself: it is yours then
        try {
            if !is_shown { view.show(range, lanes); is_shown = true; }
            view.glide(range, q("0 ms"));
        } catch { }
    }
    sleep(q("16 ms"));
}
