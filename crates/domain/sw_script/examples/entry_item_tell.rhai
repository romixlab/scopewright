// scopewright 47
// Shows a notice for the item that its place on the timeline waited for, with the condition and the item's time.

// Put it there with "When an item matches" in the menu of a lane. Each match starts the script once, with the item's time
// as its place.
let here = scripts.entries.here();
if here == () || !("Moment" in here.place) { throw "put this script on the timeline, where it waits for an item"; }

// the condition is in the settings of the place
let condition = "what it waited for";
for entry in scripts.entries.list().entries {
    if entry.entry != here.entry || entry.settings == "" { continue; }
    let waits = parse_json(entry.settings);
    if "filter" in waits { condition = waits.filter; }
}
// a notice holds 256 bytes
while condition.bytes > 180 { condition.pop(); }

let told = `An item matches ${condition}, at ${here.place.Moment}`;
// refused when another notice came within the last second: the output keeps it
try { session.notify(told); } catch (why) { print(`${told}. Not shown: ${why}`); }
