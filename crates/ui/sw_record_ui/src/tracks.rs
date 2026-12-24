//! The tracks of an input's next recording: one or a track each, the last ones or new ones. Which channels it keeps is
//! ticked at the level of each (REC-2), so no row here asks for them.

use crate::model::Ask;
use crate::parts::Input;
use egui::Ui;
use sw_api::sw_session_api::{SourceTakesOwned, TakeOnto, TakeSpread};
use sw_panels::{NEW_TRACKS, SAME_TRACKS, TRACK_EACH, TRACKS};
use ve_theme::Tip;
use ve_theme::props::{PropertyRow, Segmented};
use ww_si::Count;
use ww_si::units::Channel;

/// The segment that puts every ticked channel on one track.
const ON_ONE_TRACK: &str = "On one track";
/// Why the ticked channels need no choice of tracks.
const ONE_TICKED: &str = "Only one channel is ticked";

/// Why the tracks of an input whose device is not open wait.
const NOT_OPEN: &str = "The input is not connected yet: its tracks can be chosen once it is";

/// Draws how the next recording of `input` is laid out on tracks; the layout a click asks for. An input with one
/// channel has no choice between one track and a track each.
pub(crate) fn tracks(ui: &mut Ui, input: Input<'_>) -> Option<Ask> {
    let takes = input.source.takes.as_ref()?;
    let mut layout = takes.layout.clone();
    Tip::new(TRACKS)
        .text("The tracks the next recording of this input goes onto")
        .show(ui.strong(TRACKS));
    if takes.channels.is_some_and(|channels| channels.get() > 1) {
        let why = off(input).or((ticked(takes).get() < 2).then_some(ONE_TICKED));
        PropertyRow::new("Channels")
            .tooltip("Whether the ticked channels share a track or get one each")
            .inline()
            .show(ui, |ui| spread(ui, &mut layout.spread, why));
    }
    let why = off(input);
    PropertyRow::new("Next time")
        .tooltip("Which tracks the next recording of this input goes onto")
        .inline()
        .show(ui, |ui| onto(ui, &mut layout.onto, why));
    (layout != takes.layout).then(|| Ask::LayOut(input.source.source.clone(), layout))
}

/// Why the tracks of `input` do not change now; `None` when they do. The session lays out only an open input.
fn off(input: Input<'_>) -> Option<&str> {
    input.off.or((!input.source.live).then_some(NOT_OPEN))
}

/// How many channels of `takes` the next recording keeps.
fn ticked(takes: &SourceTakesOwned) -> Count<Channel, u16> {
    let count = takes.channels.map_or(0, |channels| channels.get());
    let on = (0..count).filter(|channel| takes.layout.off.iter().all(|off| off.get() != *channel));
    Count::new(on.fold(0, |on, _channel| on + 1))
}

/// Whether the ticked channels share a track; with `why` nothing changes.
fn spread(ui: &mut Ui, spread: &mut TakeSpread, why: Option<&str>) {
    Segmented::new(spread)
        .item_if(TakeSpread::Together, ON_ONE_TRACK, "All ticked channels share one track", why)
        .item_if(TakeSpread::Apart, TRACK_EACH, "Each ticked channel gets its own track", why)
        .show(ui);
}

/// Whether the next recording goes on the last one's tracks; with `why` nothing changes.
fn onto(ui: &mut Ui, onto: &mut TakeOnto, why: Option<&str>) {
    let same = "The next recording continues on these tracks. The time between shows as not recorded";
    Segmented::new(onto)
        .item_if(TakeOnto::Last, SAME_TRACKS, same, why)
        .item_if(TakeOnto::New, NEW_TRACKS, "The next recording gets tracks of its own", why)
        .show(ui);
}
