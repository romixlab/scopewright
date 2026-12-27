// scopewright 47
// Marks its place on the timeline with the current of the plug there. Put it at a moment.

let here = scripts.entries.here();
if here == () || !("Moment" in here.place) {
    throw "this script is for a moment of the timeline: put it there, then play over it";
}
let at = here.place.Moment;

// Each recording has a track of its own. The one meant has the latest value before the place.
let current = #{ tape: (), source: #{ role: "pw0", path: "plug.current" }, name: () };
let found = ();
for info in capture.tracks(current, (), 100).tracks {
    let item = capture.value_at(info.track, at);
    if item != () && (found == () || item.at > found.at) { found = item; }
}
if found == () { throw "the current of the plug was not recorded before this place"; }

// Each play adds a marker: "Once per play" at the flag holds it to one also when a loop plays.
view.mark(#{ Time: at }, `current ${found.line}`, "Note");
print(`marked ${at} with ${found.line}`);
