//! The ways from the lanes to the Packets panel (NET-6): the entries of a frames lane that open it on a capture, and those
//! of a connection that open it on the packets of that one, from its span or its selection. The rows of a table have a menu of
//! their own (module `packet_rows`).
//!
//! Each entry sends `net.open`; which packets are of a connection, `net.connection` says.

use crate::analysis_calls::{Call, Done, opened};
use crate::packet_rows::{HOVER, LABEL, PACKETS, is_connections, open_connection};
use egui::{Popup, Ui};
use eventfull_timeline::widget::{LaneAction, LaneActionChosen, LaneActions};
use eventfull_view::Selection;
use std::sync::{Arc, Mutex, PoisonError};
use sw_api::Caller;
use sw_api::sw_api_types::WidgetSourceOwned;
use sw_api_types::ww_si::Count;
use sw_api_types::ww_si::units::Item;
use sw_api_types::{ItemRef, RunId, TrackId, TrackRef};
use sw_capture::Captures;
use sw_capture::eventfull_store::{LaneTrack, Store};
use sw_net_api::Net as _;
use sw_panels::Failed;

/// What the id of a connection's entry starts with; its run, track and ordinal follow.
const PREFIX: &str = "connection.packets/";
/// Why the entry of a lane is off.
const NONE_MEANT: &str = "Right-click a connection on the lane, or select one: the packets are of one connection";
const SEVERAL: &str = "Several connections lie under the pointer: zoom in until they part";

/// The first item under the pointer and how many there are.
pub(crate) type Under = (ItemRef, Count<Item, u32>);

/// Which connection a lane's menu is about; shared with the menus the timeline draws.
#[derive(Clone, Default)]
pub(crate) struct Meant(Arc<Mutex<Which>>);

#[derive(Clone, Copy, Default)]
struct Which {
    /// What the last right click was on, while its menu may be open.
    clicked: Option<Under>,
    /// The one item selected.
    selected: Option<ItemRef>,
}

impl Meant {
    /// Takes what a right click of this frame is on, `clicked`, and what is selected. Call it before the timeline draws.
    pub(crate) fn follow(&self, ui: &Ui, clicked: Option<Under>, selection: &Selection) {
        let (is_menu, is_other) = ui.input(|input| (input.pointer.secondary_clicked(), input.pointer.primary_pressed()));
        let mut which = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if is_menu {
            which.clicked = clicked;
        } else if is_other && !Popup::is_any_open(ui.ctx()) {
            // the gear of a lane opens its menu too, and that is about no item
            which.clicked = None;
        }
        which.selected = one_of(selection);
    }

    /// The connection the menu of `lane` is about, or why it is about none.
    fn on(&self, lane: LaneTrack) -> Result<ItemRef, &'static str> {
        let which = *self.0.lock().unwrap_or_else(PoisonError::into_inner);
        match which.clicked.filter(|(item, _)| item.track == lane.track) {
            Some((item, count)) if count.get() == 1 => Ok(item),
            Some(_) => Err(SEVERAL),
            None => which.selected.filter(|item| item.track == lane.track).ok_or(NONE_MEANT),
        }
    }
}

/// The item `selection` holds, where it is one.
fn one_of(selection: &Selection) -> Option<ItemRef> {
    match selection.items() {
        [item] => Some(*item),
        _ => None,
    }
}

/// The entries `rest` of a lane's menu; before them, on a lane of connections in the store of `captures`, the packets of the
/// one `meant`.
pub(crate) fn on_lanes(meant: Meant, captures: Captures, rest: LaneActions) -> LaneActions {
    Box::new(move |lane| {
        let store = captures.store();
        let is_connections = sw_jobs::rate::events_of(store, lane.track).is_some_and(|track| is_connections(store, track));
        let own = is_connections.then(|| entry(meant.on(lane)));
        own.into_iter().chain(rest(lane)).collect()
    })
}

/// The entry of the menu of `selection` where it is one connection of `store`.
pub(crate) fn on_selection(store: &Store, selection: &Selection) -> Option<LaneAction> {
    let item = one_of(selection)?;
    is_connections(store, TrackRef { run: item.run, track: item.track }).then(|| entry(Ok(item)))
}

/// The entry for the packets of `connection`, or off with why there is none.
fn entry(connection: Result<ItemRef, &'static str>) -> LaneAction {
    LaneAction {
        id: connection.map_or_else(|_| PREFIX.to_owned(), id_of),
        label: LABEL.to_owned(),
        hover: HOVER.to_owned(),
        off: connection.err().map(str::to_owned),
        ..LaneAction::default()
    }
}

/// The id of the entry of `connection`.
fn id_of(ItemRef { run, track, ordinal }: ItemRef) -> String {
    format!("{PREFIX}{:032x}/{}/{}/{ordinal}", u128::from_be_bytes(run.record), run.nonce, track.0)
}

/// The connection of the entry `id`; `None` for another entry.
fn read_id(id: &str) -> Option<ItemRef> {
    let mut parts = id.strip_prefix(PREFIX)?.split('/');
    let record = u128::from_str_radix(parts.next()?, 16).ok()?.to_be_bytes();
    let mut number = || parts.next()?.parse().ok();
    let (nonce, track, ordinal) = (number()?, TrackId(number()?), number()?);
    Some(ItemRef { run: RunId { record, nonce }, track, ordinal })
}

/// The entry `id` of the selection's menu as one of its connection's lane, which runs the same; `None` for another entry.
pub(crate) fn of_lane(id: Option<&str>) -> Option<LaneActionChosen> {
    let id = id?;
    let item = read_id(id)?;
    Some(LaneActionChosen { track: item.track.into(), id: id.to_owned() })
}

/// The command of the entry `chosen` in the menu of a lane of packets, of CAN frames, of a camera or of a connection, said in
/// words, as a call to send; `None` for another entry, or for a track or a connection that went.
pub(crate) fn command(api: Caller, captures: &Captures, chosen: &LaneActionChosen) -> Option<(String, Call)> {
    let is_asking = chosen.id == sw_jobs::packets::ASK;
    if is_asking || chosen.id == sw_jobs::packets::OPEN {
        let track = sw_jobs::rate::events_of(captures.store(), chosen.track.track)?;
        return Some((PACKETS.to_owned(), Box::pin(async move { sent(open_all(api, track, is_asking).await) })));
    }
    if let Some((track, kind, what)) = panel_of(captures, chosen) {
        return Some(opened(api, kind, WidgetSourceOwned::Track(track?), what));
    }
    let place = sw_net::place_of(captures, read_id(&chosen.id)?).ok()??;
    Some((PACKETS.to_owned(), Box::pin(async move { sent(open_connection(api, place).await) })))
}

/// What the entry `chosen` opens a panel on, with the panel's kind and name; `None` for another entry. The track is `None`
/// where it went.
fn panel_of(captures: &Captures, chosen: &LaneActionChosen) -> Option<(Option<TrackRef>, &'static str, &'static str)> {
    let (store, track) = (captures.store(), chosen.track.track);
    match chosen.id.as_str() {
        sw_jobs::can::SIGNALS => Some((sw_jobs::can::frames_of(store, track), sw_jobs::can::PANEL, "The CAN panel")),
        sw_jobs::camera::OPEN => Some((sw_jobs::camera::camera_of(store, track), sw_jobs::camera::PANEL, "The Camera view")),
        _ => None,
    }
}

fn sent(result: Result<(), Failed>) -> Done {
    Done::Sent {
        what: PACKETS.to_owned(),
        result: result.map_err(|failure| failure.to_string()),
    }
}

/// Opens the panel on every packet of `track`; one that `asks` waits for the filter of a lane.
async fn open_all(api: Caller, track: TrackRef, asks: bool) -> Result<(), Failed> {
    api.net().open(&api.cx(), track, ww_api::prelude::MaxLen::default(), asks, None).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(track: u64, ordinal: u64) -> ItemRef {
        ItemRef {
            run: RunId { record: [0xa7; 16], nonce: u64::MAX },
            track: TrackId(track),
            ordinal,
        }
    }

    #[test]
    fn an_entry_names_its_connection() {
        for of in [item(3, 0), item(u64::MAX, u64::MAX)] {
            assert_eq!(read_id(&id_of(of)), Some(of));
        }
        for other in ["marker.place", PREFIX, "connection.packets/a7/1/2"] {
            assert_eq!(read_id(other), None, "{other}");
        }
    }

    #[test]
    fn a_menu_is_about_the_connection_clicked_else_the_one_selected() {
        let meant = Meant::default();
        let which = |clicked, selected| *meant.0.lock().expect("whole") = Which { clicked, selected };
        let on = |track| meant.on(LaneTrack::of(TrackId(track)));
        assert_eq!(on(3), Err(NONE_MEANT));
        which(None, Some(item(3, 5)));
        assert_eq!((on(3), on(4)), (Ok(item(3, 5)), Err(NONE_MEANT)));
        which(Some((item(3, 6), Count::new(1))), Some(item(3, 5)));
        assert_eq!(on(3), Ok(item(3, 6)));
        which(Some((item(3, 6), Count::new(2))), Some(item(3, 5)));
        assert_eq!(on(3), Err(SEVERAL));
    }
}
