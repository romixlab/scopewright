// scopewright 47
// Marks the item that its place on the timeline waited for, and names the mark after the condition.

// Put it there with "When an item matches" in the menu of a lane. Each match starts the script once, with the item's time
// as its place.
let here = scripts.entries.here();
if here == () || !("Moment" in here.place) { throw "put this script on the timeline, where it waits for an item"; }

// the condition is in the settings of the place
let condition = "match";
for entry in scripts.entries.list().entries {
    if entry.entry != here.entry || entry.settings == "" { continue; }
    let waits = parse_json(entry.settings);
    if "filter" in waits { condition = waits.filter; }
}
// the name of a mark holds 64 bytes
while condition.bytes > 64 { condition.pop(); }

view.mark(#{ Time: here.place.Moment }, condition, "Flag");
