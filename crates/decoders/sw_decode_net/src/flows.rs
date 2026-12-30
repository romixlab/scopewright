//! The connections of a capture (NET-4).

use alloc::collections::BTreeMap;
use alloc::vec::Vec;
use sw_decode_api::Span;
use sw_dissect::Segment;
use sw_items::net::{Connection, ConnectionState, Endpoint, FlowProtocol, Side, StreamNumber, TcpFlags, Traffic};
use ww_si::{Bytes, Count, Index};

/// Most connections followed in one capture. The packets of any past them have no stream number.
pub const CONNECTIONS_MAX: usize = 32_768;

/// The two ends of a connection in their one order, the lower first.
type Ends = (FlowProtocol, Endpoint, Endpoint);

/// A connection as far as it was seen.
#[derive(Debug)]
struct Flow {
    /// From its first packet to its last.
    span: Span,
    connection: Connection,
    /// The end that said first that it sends no more.
    first_to_end: Option<Side>,
}

impl Flow {
    /// Whether nothing more belongs to it, so that its two ends may open another.
    fn is_over(&self) -> bool {
        matches!(self.connection.state, ConnectionState::Closed | ConnectionState::Reset)
    }

    /// Takes the state to where a TCP segment with `flags` that `from` sent brings it. One that is over stays as it
    /// ended.
    fn hear(&mut self, flags: TcpFlags, from: Side) {
        if self.is_over() {
            return;
        }
        let state = &mut self.connection.state;
        if flags.has(TcpFlags::RST) {
            *state = ConnectionState::Reset;
        } else if flags.has(TcpFlags::FIN) {
            // the same end says it again when its FIN was lost
            let is_first = *self.first_to_end.get_or_insert(from) == from;
            *state = if is_first {
                ConnectionState::Closing
            } else {
                ConnectionState::Closed
            };
        } else if *state == ConnectionState::Opening && flags.has(TcpFlags::ACK) {
            // the answer, or what follows one the capture missed
            *state = ConnectionState::Open;
        }
    }
}

/// Whether a segment with `flags` asks to open a connection: a SYN that answers none.
fn asks_to_open(flags: TcpFlags) -> bool {
    flags.has(TcpFlags::SYN) && !flags.has(TcpFlags::ACK) && !flags.has(TcpFlags::RST)
}

/// Who opened a connection whose first packet seen is one with `flags` that `from` sent, and its state before that
/// packet.
fn beginning(flags: Option<TcpFlags>, from: Side) -> (Option<Side>, ConnectionState) {
    let Some(flags) = flags else {
        return (Some(from), ConnectionState::Stateless);
    };
    if asks_to_open(flags) {
        return (Some(from), ConnectionState::Opening);
    }
    let answers = flags.has(TcpFlags::SYN) && flags.has(TcpFlags::ACK);
    let receiver = if from == Side::A { Side::B } else { Side::A };
    (answers.then_some(receiver), ConnectionState::Open)
}

/// The connections seen so far.
#[derive(Debug, Default)]
pub(crate) struct Flows {
    /// The place in `all` of the latest connection between two ends.
    latest: BTreeMap<Ends, usize>,
    /// Every connection, in the order of their starts.
    all: Vec<Flow>,
    tcp_streams: u32,
    udp_streams: u32,
}

impl Flows {
    /// Counts the packet `segment` at `span` to its connection, a new one when it has none or opens one; gives the
    /// connection's number, or `None` past [CONNECTIONS_MAX].
    pub(crate) fn follow(&mut self, segment: &Segment, span: Span) -> Option<StreamNumber> {
        let (from, a, b) = if segment.from <= segment.to {
            (Side::A, segment.from, segment.to)
        } else {
            (Side::B, segment.to, segment.from)
        };
        let ends = (segment.protocol, a, b);
        let at = match self.latest.get(&ends).copied() {
            Some(at) if !self.is_opened_again(at, segment) => at,
            _ => self.open(ends, segment.flags, (from, span))?,
        };
        let flow = self.all.get_mut(at)?;
        flow.span.end = flow.span.end.max(span.end);
        if let Some(flags) = segment.flags {
            flow.hear(flags, from);
        }
        let connection = &mut flow.connection;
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

    /// Whether `segment` opens another connection between the ends of the one at `at` in `all`, which is over.
    fn is_opened_again(&self, at: usize, segment: &Segment) -> bool {
        segment.flags.is_some_and(asks_to_open) && self.all.get(at).is_some_and(Flow::is_over)
    }

    /// Begins a connection between `ends`, whose first packet, one with `flags`, `from` sent at `span`; its place in
    /// `all`.
    fn open(&mut self, ends: Ends, flags: Option<TcpFlags>, (from, span): (Side, Span)) -> Option<usize> {
        let at = self.all.len();
        if at >= CONNECTIONS_MAX {
            // what follows belongs to the one not followed, not to the one before it
            self.latest.remove(&ends);
            return None;
        }
        let (protocol, a, b) = ends;
        let is_tcp = protocol == FlowProtocol::Tcp;
        let next = if is_tcp { &mut self.tcp_streams } else { &mut self.udp_streams };
        let stream = Index::new(*next);
        *next = next.saturating_add(1);
        let (opened_by, state) = beginning(flags, from);
        let (from_a, from_b) = (Traffic::default(), Traffic::default());
        let connection = Connection { protocol, stream, a, b, opened_by, from_a, from_b, state };
        self.all.push(Flow { span, connection, first_to_end: None });
        self.latest.insert(ends, at);
        Some(at)
    }

    /// Every connection with its span, in the order of their starts; none is followed any more.
    pub(crate) fn end(&mut self) -> Vec<(Span, Connection)> {
        let all = core::mem::take(self).all;
        all.into_iter().map(|flow| (flow.span, flow.connection)).collect()
    }
}
