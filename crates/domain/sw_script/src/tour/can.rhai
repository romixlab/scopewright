// scopewright 47
// Leads the view along the frames of a CAN bus with a lane for each group of identifiers, then shows all of them, then the
// heat map of the frames per identifier in place of the groups. Put it over a stretch that begins where the recording begins.

// What to change for a recording of your own: the lanes to show first and those to show later, by the start of their names,
// how many seconds the recording lasts, and after how many the later lanes come.
let first = ["CAN", "IDs "];
let later = ["CAN", "Frames per ID"];
let lasts = 6.0;
let changes = 8.0;

// The tracks among `tracks` whose names begin with one of `names`.
fn named(tracks, names) {
    let found = [];
    for info in tracks {
        for name in names { if info.name.starts_with(name) { found.push(info.track); } }
    }
    found
}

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

let tracks = capture.tracks(#{ tape: (), source: (), name: () }, (), 100).tracks;
first = named(tracks, first);
later = named(tracks, later);

let shown = "none";
let was_whole = false;
loop {
    let here = scripts.entries.here();
    if here.is_playing {
        let t = (here.playhead - start).value("s");
        let lanes = if t < changes { "first" } else { "later" };
        // the view glides to the whole recording once and has half a second for it
        let is_whole = t >= lasts && t < lasts + 0.5;
        let part = if t < lasts { along(t) } else if is_whole { [0.0, lasts] } else { crept([0.0, lasts], t - lasts - 0.5) };
        let range = #{ start: start + q("1 s") * part[0], end: start + q("1 s") * (part[0] + part[1]) };
        // refused once you move the view yourself: it is yours then
        try {
            if lanes != shown { view.show(range, if lanes == "first" { first } else { later }); shown = lanes; }
            if !is_whole { view.glide(range, q("0 ms")); } else if !was_whole { view.glide(range, q("300 ms")); }
        } catch { }
        was_whole = is_whole;
    }
    sleep(q("16 ms"));
}
