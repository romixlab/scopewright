//! The menu of a row in a table of connections (NET-6): it opens the Packets panel on the packets of that connection.

use egui::{Popup, Response, SetOpenCommand, Ui};
use sw_api::Caller;
use sw_api::sw_capture_api::ItemPlace;
use sw_api_types::{ItemRef, TrackRef};
use sw_capture::Captures;
use sw_capture::eventfull_store::Store;
use sw_net_api::Net as _;
use sw_panels::{Api, Failed};
use ve_basics::calls::im_promise::Promise;
use ve_theme::Tip;

/// What opening the panel is called in words.
pub(crate) const PACKETS: &str = "Packets";
/// What the entry of a connection says.
pub(crate) const LABEL: &str = "Packets of this connection";
pub(crate) const HOVER: &str =
    "Opens the Packets panel on the capture with the filter that passes this connection alone, such as tcp.stream == 3.";

/// Whether `track` of `store` holds connections; one that does not read has none to offer.
pub(crate) fn is_connections(store: &Store, track: TrackRef) -> bool {
    sw_net::is_connections(store, track).unwrap_or(false)
}

/// Opens the panel on the packets of the connection at `place`.
pub(crate) async fn open_connection(api: Caller, place: ItemPlace) -> Result<(), Failed> {
    let (net, cx) = (api.net(), api.cx());
    let packets = net.connection(&cx, place).await?;
    net.open(&cx, packets.track, packets.filter, false, None).await?;
    Ok(())
}

/// The menu of a row of a table of connections.
#[derive(Default)]
pub(crate) struct RowMenu {
    /// The connection whose row was right-clicked last.
    asked: Option<ItemRef>,
    /// The panel being opened.
    opening: Option<Promise<(), Failed>>,
}

impl RowMenu {
    /// Opens the menu at a right click on the row of `hovered` in the `table` just drawn, where `track` of `captures` holds
    /// connections, and sends what is chosen over `api`.
    pub(crate) fn show(
        &mut self,
        ui: &Ui,
        (table, hovered): (&Response, Option<ItemRef>),
        (captures, track, api): (&Captures, TrackRef, Option<&Api>),
    ) {
        self.poll(ui);
        let clicked = hovered.filter(|_| ui.input(|input| input.pointer.secondary_clicked()));
        let clicked = clicked.filter(|_| is_connections(captures.store(), track));
        self.asked = clicked.or(self.asked);
        let menu = Popup::menu(table)
            .id(table.id.with("connection menu"))
            .open_memory(clicked.map(|_| SetOpenCommand::Bool(true)))
            .at_pointer_fixed();
        let chosen = menu.show(|ui| Tip::new(LABEL).text(HOVER).show(ui.button(LABEL)).clicked());
        if !chosen.is_some_and(|menu| menu.inner) {
            return;
        }
        let place = self.asked.and_then(|item| sw_net::place_of(captures, item).ok()?);
        match (place, api) {
            (Some(place), Some(api)) => {
                self.opening = Some(sw_panels::spawn(api, "net.open", move |caller| open_connection(caller, place)));
            }
            _ => sw_panels::notice::raise(ui.ctx(), PACKETS, "The connection is no longer there"),
        }
    }

    /// Tells why the panel did not open.
    fn poll(&mut self, ui: &Ui) {
        let Some(opening) = &mut self.opening else { return };
        if opening.is_waiting() {
            return;
        }
        if let Some(Err(failure)) = opening.take() {
            sw_panels::notice::raise(ui.ctx(), PACKETS, failure.to_string());
        }
        self.opening = None;
    }
}
