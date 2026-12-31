//! Who listens while a frame is dissected.

use crate::{Dissector, Field, Value};
use core::fmt;
use core::ops::Range;
use sw_net_items::{Endpoint, FlowProtocol, StreamNumber, TcpFlags, TroubleKind};
use ww_si::Bytes;

/// Where in a frame something lies, in bytes from its first.
pub type Place = Range<usize>;

/// A packet of a protocol with connections, as the layer that read it tells it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Segment {
    /// The protocol.
    pub protocol: FlowProtocol,
    /// Who sent it.
    pub from: Endpoint,
    /// Whom it is for.
    pub to: Endpoint,
    /// Its flags; none for UDP.
    pub flags: Option<TcpFlags>,
    /// The data it carries, as its headers say.
    // spirit-level: allow(exact-units-bounds) any length is one: 8 is the least a UDP header says
    pub length: Bytes<u32>,
}

/// Who listens while a frame is dissected. Each method does nothing unless it is written, so a listener takes only what it
/// needs, and what nobody listens to costs a call.
pub trait Sink {
    /// The layer `dissector` begins at byte `at`; what follows is in it until [Self::leave].
    fn enter(&mut self, dissector: &'static Dissector, at: usize) {
        let _ = (dissector, at);
    }

    /// The layer entered last ends at byte `at`. The layer it carries comes after it, not within.
    fn leave(&mut self, at: usize) {
        let _ = at;
    }

    /// The layer holds `field` at `place` with `value`.
    fn field(&mut self, field: &'static Field, place: Place, value: Value<'_>) {
        let _ = (field, place, value);
    }

    /// The field told last is the head of a group, which holds the fields that follow until [Self::end_group].
    fn begin_group(&mut self) {}

    /// The group begun last ends.
    fn end_group(&mut self) {}

    /// The header of the layer as the item its track stores, in shrink_wrap bytes; `track` is its port's name.
    fn item(&mut self, track: &'static str, item: &[u8]) {
        let _ = (track, item);
    }

    /// Whether [Self::item] is listened to: a layer encodes no item for nobody.
    fn takes_items(&self) -> bool {
        false
    }

    /// A packet of a connection; gives the connection's number where the listener follows connections.
    fn segment(&mut self, segment: &Segment) -> Option<StreamNumber> {
        let _ = segment;
        None
    }

    /// What the packet says in a few words, where a layer finds some.
    fn summary(&mut self, text: fmt::Arguments<'_>) {
        let _ = text;
    }

    /// Something of layer `layer` is wrong at byte `at`.
    fn trouble(&mut self, layer: &'static str, kind: TroubleKind, at: usize) {
        let _ = (layer, kind, at);
    }

    /// The bytes at `place` that no layer read: the data of the frame, or a protocol nobody claims.
    fn data(&mut self, place: Place, bytes: &[u8]) {
        let _ = (place, bytes);
    }
}
