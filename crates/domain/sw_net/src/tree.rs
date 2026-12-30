//! One packet in full, as the rows of a tree.

use crate::input;
use sw_dissect::{Dissector, FRAME_FIELDS, Field, Place, Sink, Value, dissect};
use sw_items::net::{Frame, TroubleKind};
use sw_net_api::{PACKET_ROWS_MAX, PacketRowKind, PacketRowOwned};
use ww_api::prelude::MaxLen;
use ww_si::{Bytes, Index};

/// The tree of a packet.
#[derive(Debug, Default)]
pub struct Tree {
    /// Its rows, each before those within it; at most [PACKET_ROWS_MAX].
    pub rows: Vec<PacketRowOwned>,
    /// Whether a row had no room.
    pub is_cut: bool,
    /// How deep the next row lies.
    depth: u8,
}

/// Dissects `frame` into its tree.
pub fn tree(frame: &Frame<'_>) -> Tree {
    let mut tree = Tree::default();
    let whole = 0..frame.data.len();
    tree.push(PacketRowKind::Layer, ("frame", "Frame", ""), whole.clone());
    let kept = u64::try_from(frame.data.len()).unwrap_or(u64::MAX);
    for (field, value) in FRAME_FIELDS.iter().zip([frame.number.get(), frame.length.get().into(), kept]) {
        tree.depth = 1;
        tree.push(PacketRowKind::Field, (field.name, field.label, &value.to_string()), whole.clone());
    }
    tree.depth = 0;
    dissect(input(frame), &mut tree);
    tree
}

impl Tree {
    fn push(&mut self, kind: PacketRowKind, (name, label, value): (&str, &str, &str), place: Place) {
        if self.rows.len() >= PACKET_ROWS_MAX {
            self.is_cut = true;
            return;
        }
        let bytes = |count: usize| Bytes::new(u32::try_from(count).unwrap_or(u32::MAX));
        self.rows.push(PacketRowOwned {
            kind,
            depth: Index::new(self.depth),
            name: cut(name),
            label: cut(label),
            value: cut(value),
            at: bytes(place.start),
            length: bytes(place.len()),
        });
    }
}

/// `text` cut to `N` bytes.
pub(crate) fn cut<const N: usize>(text: &str) -> MaxLen<String, N> {
    let text = text.get(..text.floor_char_boundary(N)).unwrap_or(text);
    MaxLen::new(text.to_owned()).expect("cut to N bytes")
}

impl Sink for Tree {
    fn enter(&mut self, dissector: &'static Dissector, at: usize) {
        self.depth = 0;
        self.push(PacketRowKind::Layer, (dissector.name, dissector.title, ""), at..at);
        self.depth = 1;
    }

    fn leave(&mut self, at: usize) {
        self.depth = 0;
        let layer = self.rows.iter_mut().rev().find(|row| row.kind == PacketRowKind::Layer);
        // a layer whose row had no room leaves the one before it as it is
        if let Some(layer) = layer.filter(|_| !self.is_cut) {
            let end = u32::try_from(at).unwrap_or(u32::MAX);
            layer.length = Bytes::new(end.saturating_sub(layer.at.get()));
        }
    }

    fn field(&mut self, field: &'static Field, place: Place, value: Value<'_>) {
        self.push(PacketRowKind::Field, (field.name, field.label, &value.text(field.kind)), place);
        if value == Value::Group {
            self.depth = self.depth.saturating_add(1);
        }
    }

    fn end_group(&mut self) {
        self.depth = self.depth.saturating_sub(1);
    }

    fn trouble(&mut self, layer: &'static str, kind: TroubleKind, at: usize) {
        self.push(PacketRowKind::Trouble, (layer, &kind.to_string(), ""), at..at);
    }

    fn data(&mut self, place: Place, bytes: &[u8]) {
        self.push(PacketRowKind::Data, ("", "Data", &format!("{} B", bytes.len())), place);
    }
}
