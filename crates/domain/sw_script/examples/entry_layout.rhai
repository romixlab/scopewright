// scopewright 47
// Shows the event table large with a caption, for as long as play is in its stretch. Put it over a stretch.

// The start of the title of the tile to show: open it before you play.
let title = "Event table";
let text = "The table lists the events of the recording, one in each row.";

let tile = ();
for node in layouts.tiles.get() {
    if !("Tile" in node["is"]) { continue; }
    let place = node["is"].Tile;
    if place.title.starts_with(title) { tile = place.tile; break; }
}
if tile == () { throw `no tile with the title ${title} is open`; }

// The tiles need no line here: they come back by themselves when play leaves the stretch, unless you moved one.
on_end(|| { view.caption(""); });

layouts.tiles.arrange([
    #{ Front: tile },
    #{ Shares: #{ shares: [#{ tile: tile, share: q("60 %") }] } },
]);
view.caption(text);

// Play stops the script at the end of the stretch. Without this wait it would end here, and the caption with it.
loop { sleep(q("1 s")); }
