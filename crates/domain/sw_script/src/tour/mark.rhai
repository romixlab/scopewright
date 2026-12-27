// scopewright 47
// Marks the column of the word that the view dives into, for as long as play is in this stretch.

// What to change: the marked part, a start and a length in seconds from the beginning of the recording, and how long the
// recording runs before this stretch begins.
let marked = [1.132096, 0.080864];
let before = 7.5;

let here = scripts.entries.here();
if here == () || !("Stretch" in here.place) { throw "put this script over a stretch of the timeline"; }
let start = here.place.Stretch.start - q("1 s") * before;
let from = start + q("1 s") * marked[0];
let to = from + q("1 s") * marked[1];

// What you selected yourself stays selected: then there is no mark.
let had = view.get().selection;
let is_free = had.range == () && had.items.is_empty() && had.tracks.is_empty();
if is_free {
    on_end(|| {
        let now = view.get().selection.range;
        if now != () && now.start == from && now.end == to { view.select(#{ items: [], range: (), tracks: [] }); }
    });
    // refused once you move the view yourself
    try { view.select(#{ items: [], range: #{ start: from, end: to }, tracks: [] }); } catch { }
}

// Play stops the script at the end of the stretch, and its `on_end` takes the mark away.
loop { sleep(q("1 s")); }
