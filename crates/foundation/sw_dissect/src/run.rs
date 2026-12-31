//! A frame dissected, layer by layer.

use crate::layer::Facts;
use crate::layers::DISSECTORS;
use crate::{Claim, Dissector, Layer, Next, Sink};
use sw_net_items::{FrameNumber, LinkType, TroubleKind};
use ww_si::Bytes;

/// Most layers read in one another: a frame made to hold more is no traffic.
pub const LAYERS_MAX: usize = 32;

/// A frame to dissect.
#[derive(Debug, Clone, Copy)]
pub struct Input<'b> {
    /// Its number.
    pub number: FrameNumber,
    /// What its bytes begin with.
    pub link: LinkType,
    /// How long it was on the wire.
    // spirit-level: allow(exact-units-bounds) any length is one: 8 is the least a UDP header says
    pub length: Bytes<u32>,
    /// Its bytes as captured.
    pub data: &'b [u8],
}

/// Dissects `frame` and tells `sink` all of it. Any bytes will do: what is wrong is told as a trouble, and what was read before
/// it stands.
pub fn dissect(frame: Input<'_>, sink: &mut dyn Sink) {
    let mut facts = Facts { link: frame.link, addresses: None };
    let mut rest = Rest {
        frame: frame.data,
        at: 0,
        wire_end: frame.data.len().max(frame.length.get() as usize),
        is_cut: frame.data.len() < frame.length.get() as usize,
    };
    let mut next = Next::Carries(Claim::Link(frame.link));
    let mut layer = "frame";
    for _ in 0..LAYERS_MAX {
        let Some(dissector) = claimed(next) else {
            return rest.tell(sink);
        };
        if rest.is_empty() && !rest.is_cut {
            return;
        }
        layer = dissector.name;
        sink.enter(dissector, rest.at);
        let mut reads = Layer {
            frame: rest.frame,
            at: rest.at,
            wire_end: rest.wire_end,
            is_cut: rest.is_cut,
            number: frame.number,
            name: dissector.name,
            facts: &mut facts,
            sink: &mut *sink,
        };
        let read = (dissector.dissect)(&mut reads);
        rest = Rest {
            frame: reads.frame,
            at: reads.at,
            wire_end: reads.wire_end,
            is_cut: reads.is_cut,
        };
        next = match read {
            Ok(next) => next,
            Err(stop) => {
                sink.trouble(layer, stop.kind, stop.at);
                sink.leave(rest.at);
                return rest.tell(sink);
            }
        };
        sink.leave(rest.at);
    }
    sink.trouble(layer, TroubleKind::Deep, rest.at);
    rest.tell(sink);
}

/// What the layers read so far left of a frame.
#[derive(Clone, Copy)]
struct Rest<'b> {
    frame: &'b [u8],
    at: usize,
    wire_end: usize,
    is_cut: bool,
}

impl Rest<'_> {
    fn is_empty(self) -> bool {
        self.at >= self.frame.len()
    }

    /// Tells it as data.
    fn tell(self, sink: &mut dyn Sink) {
        if let Some(bytes) = self.frame.get(self.at..).filter(|bytes| !bytes.is_empty()) {
            sink.data(self.at..self.frame.len(), bytes);
        }
    }
}

/// The dissector of what follows; `None` for data.
fn claimed(next: Next) -> Option<&'static Dissector> {
    match next {
        Next::Done => None,
        Next::Carries(claim) => of_claim(claim),
        Next::Either(first, second) => of_claim(first).or_else(|| of_claim(second)),
    }
}

/// The dissector that has `claim`.
pub fn of_claim(claim: Claim) -> Option<&'static Dissector> {
    DISSECTORS.iter().copied().find(|dissector| dissector.claims.contains(&claim))
}
