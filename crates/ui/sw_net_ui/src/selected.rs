//! The packet shown in full: read when it is selected, with the field chosen in it.

use crate::fields;
use std::collections::BTreeSet;
use sw_api::sw_capture_api::ItemPlace;
use sw_net_api::{Net as _, PacketDetailOwned, PacketRowKind};
use sw_panels::{Api, Failed};
use ve_basics::calls::im_promise::{Promise, Spec};

/// The selected packet.
#[derive(Default)]
pub(crate) struct Selected {
    packet: Option<ItemPlace>,
    reading: Option<Promise<PacketDetailOwned, Failed>>,
    /// The packet read last, or why it does not show. It stays until the next one is there.
    shown: Option<Result<PacketDetailOwned, String>>,
    /// What is chosen in it.
    pub(crate) look: Look,
}

/// How the tree and the bytes of a packet are looked at.
#[derive(Default)]
pub(crate) struct Look {
    /// The row of the tree whose bytes are marked, from 0.
    pub(crate) chosen: Option<usize>,
    /// The row under the pointer, or whose bytes are, as the tree drew it last.
    pub(crate) lit: Option<usize>,
    /// The names of the layers and groups whose rows are folded away, in every packet.
    pub(crate) folded: BTreeSet<String>,
    /// The tree scrolls to the row chosen.
    pub(crate) reveals_row: bool,
    /// The bytes scroll to those of the row chosen.
    pub(crate) reveals_bytes: bool,
}

/// What links the row `row` of the tree of `detail` with its bytes.
pub(crate) fn link(detail: &PacketDetailOwned, row: usize) -> (&'static str, ItemPlace, usize) {
    ("packet field", detail.line.packet, row)
}

impl Selected {
    /// The packet selected.
    pub(crate) fn packet(&self) -> Option<ItemPlace> {
        self.packet
    }

    /// Selects `packet` and reads it. The read of the one before is cancelled.
    pub(crate) fn select(&mut self, api: &Api, packet: ItemPlace) {
        if self.packet == Some(packet) && !matches!(self.shown, Some(Err(_))) {
            return;
        }
        self.packet = Some(packet);
        self.reading = Some(sw_panels::run(api, Spec::read("net.packet"), move |caller| async move {
            Ok(caller.net().packet(&caller.cx(), packet).await?)
        }));
    }

    /// Takes the packet once it is read. The field chosen before stays chosen, by its name.
    pub(crate) fn poll(&mut self) {
        let Some(reading) = &mut self.reading else { return };
        if reading.is_waiting() {
            return;
        }
        let answer = reading.take();
        self.reading = None;
        let Some(answer) = answer else { return };
        let answer = answer.map_err(|failure| failure.to_string());
        self.look.chosen = match (&self.shown, &answer) {
            (Some(Ok(old)), Ok(new)) => self.look.chosen.and_then(|row| fields::same_row(old, row, new)),
            _ => None,
        };
        self.shown = Some(answer);
    }

    /// The packet read last with how it is looked at; `None` before the first.
    pub(crate) fn parts(&mut self) -> Option<(Result<&PacketDetailOwned, &str>, &mut Look)> {
        let shown = self.shown.as_ref()?;
        Some((shown.as_ref().map_err(String::as_str), &mut self.look))
    }
}

impl Look {
    /// Chooses the row `row` of `detail` from its bytes: the tree unfolds what holds it and scrolls to it.
    pub(crate) fn choose_in_tree(&mut self, detail: &PacketDetailOwned, row: usize) {
        self.chosen = Some(row);
        self.reveals_row = true;
        let Some(mut depth) = detail.rows.get(row).map(|row| row.depth.get()) else {
            return;
        };
        for above in detail.rows.iter().take(row).rev().filter(|above| above.kind != PacketRowKind::Trouble) {
            if above.depth.get() < depth {
                depth = above.depth.get();
                self.folded.remove(above.name.as_str());
            }
        }
    }

    /// Chooses the row `row` in the tree: the bytes scroll to its own.
    pub(crate) fn choose_in_bytes(&mut self, row: usize) {
        self.chosen = Some(row);
        self.reveals_bytes = true;
    }
}
