// scopewright 47
// Draws one track against another in an XY view beside the timeline, for as long as play is in this stretch.

// What to change: the names of the two tracks, and the share of the width that the view gets.
let x = "X out";
let y = "Y out";
let share = q("45 %");

// The first channel of the track called `name`.
fn channel_of(name) {
    for info in capture.tracks(#{ tape: (), source: (), name: name }, (), 100).tracks {
        if info.name == name { return #{ run: info.track.run, track: info.track.track, channel: 0 }; }
    }
    throw `no track is called ${name}`;
}

let timeline = ();
for node in layouts.tiles.get() {
    if !("Tile" in node["is"]) { continue; }
    let place = node["is"].Tile;
    if place.title == "Timeline" { timeline = place.tile; break; }
}

// An XY view of your own stays as it is: then this script opens none.
let is_open = false;
for widget in layouts.widgets() { if widget.kind == "xy-view" { is_open = true; } }
if !is_open {
    let opened = layouts.open_widget("xy-view", #{ Pair: #{ x: channel_of(x), y: channel_of(y) } }, "Beside", timeline, share);
    // refused when you closed it meanwhile
    on_end(|| { try { layouts.close_widget(opened.widget); } catch { } });
}

// Play stops the script at the end of the stretch, and its `on_end` closes the view.
loop { sleep(q("1 s")); }
