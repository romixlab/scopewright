// scopewright 47
// Stops the recording at the item that its place on the timeline waited for.

// Put it there with "When an item matches" in the menu of a lane. What came between the item and the stop is recorded too.
let here = scripts.entries.here();
if here == () || !("Moment" in here.place) { throw "put this script on the timeline, where it waits for an item"; }

// the person may have stopped it first
if capture.state() == "Idle" { print("the recording ended before the match was judged"); return; }
capture.stop(());
print(`stopped by the item at ${here.place.Moment}`);
