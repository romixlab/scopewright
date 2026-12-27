// scopewright 47
// Leads the view along a sound as it is recorded, then shows all of it with its spectrogram, in which the word stands. Put it
// over a stretch that begins where the recording begins.

// What to change for a recording of your own: the lanes to show, by the start of their names, and how many seconds it lasts.
let names = ["Sound"];
let lasts = 6.0;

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
        let part = if t < lasts { along(t) } else if is_whole { [0.0, lasts] } else { crept([0.0, lasts], t - lasts - 0.5) };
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
