//! The connections of a capture (NET-4).

use alloc::collections::BTreeMap;
use alloc::vec::Vec;
use sw_decode_api::Span;
use sw_dissect::Segment;
use sw_items::net::{Connection, ConnectionState, Endpoint, FlowProtocol, Side, StreamNumber, Traffic};
use ww_si::{Bytes, Count, Index};

/// Most connections followed in one capture. The packets of any past them have no stream number.
pub const CONNECTIONS_MAX: usize = 32_768;

/// The two ends of a connection in their one order, the lower first.
type Ends = (FlowProtocol, Endpoint, Endpoint);

/// The connections seen so far.
#[derive(Debug, Default)]
pub(crate) struct Flows {
    /// The place in `all` of the latest connection between two ends.
    latest: BTreeMap<Ends, usize>,
    /// Every connection, in the order of their starts.
    all: Vec<(Span, Connection)>,
    tcp_streams: u32,
    udp_streams: u32,
}

impl Flows {
    /// Counts the packet `segment` at `span` to its connection, a new one when it has none; gives the connection's
    /// number, or `None` past [CONNECTIONS_MAX].
    pub(crate) fn follow(&mut self, segment: &Segment, span: Span) -> Option<StreamNumber> {
        let (from, a, b) = if segment.from <= segment.to {
            (Side::A, segment.from, segment.to)
        } else {
            (Side::B, segment.to, segment.from)
        };
        let ends = (segment.protocol, a, b);
        let at = match self.latest.get(&ends) {
            Some(at) => *at,
            None => self.open(ends, (from, span))?,
        };
        let (lasts, connection) = self.all.get_mut(at)?;
        lasts.end = lasts.end.max(span.end);
        let traffic = if from == Side::A {
            &mut connection.from_a
        } else {
            &mut connection.from_b
        };
        *traffic = Traffic {
            packets: Count::new(traffic.packets.get().saturating_add(1)),
            bytes: Bytes::new(traffic.bytes.get().saturating_add(segment.length.get().into())),
        };
        Some(connection.stream)
    }

    /// Begins a connection between `ends`, whose first packet `from` sent at `span`; its place in `all`.
    // TODO(NET-4): the states of TCP by the flags of its segments, who opened it, and a new connection on ports used again
    fn open(&mut self, ends: Ends, (from, span): (Side, Span)) -> Option<usize> {
        let at = self.all.len();
        if at >= CONNECTIONS_MAX {
            return None;
        }
        let (protocol, a, b) = ends;
        let is_tcp = protocol == FlowProtocol::Tcp;
        let next = if is_tcp { &mut self.tcp_streams } else { &mut self.udp_streams };
        let stream = Index::new(*next);
        *next = next.saturating_add(1);
        let (opened_by, state) = if is_tcp {
            (None, ConnectionState::Open)
        } else {
            (Some(from), ConnectionState::Stateless)
        };
        let (from_a, from_b) = (Traffic::default(), Traffic::default());
        self.all.push((span, Connection { protocol, stream, a, b, opened_by, from_a, from_b, state }));
        self.latest.insert(ends, at);
        Some(at)
    }

    /// Every connection with its span, in the order of their starts; none is followed any more.
    pub(crate) fn end(&mut self) -> Vec<(Span, Connection)> {
        core::mem::take(self).all
    }
}
