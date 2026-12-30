//! The decoder: frames in, messages and the values of signals out.

use crate::MESSAGES;
use crate::lane::Lane;
use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;
use sw_dbc::{Database, Message, Signal};
use sw_decode_api::{Decoder, Input, NotAnItem, Output, Span};
use sw_items::can::{CanMessage, CanProblem, CanSignal, RawNumber};
use ww_api::prelude::{DeserializeShrinkWrap as _, MaxLen, RefVec, SerializeShrinkWrap as _};
use ww_can_bus::{CanId, FrameKind, RxFrame};
use ww_si::units::Item;
use ww_si::{Bytes, Count, Nanos};

/// Bytes of the longest item: what a decoder may put at once.
const ITEM_MAX: usize = 65_536;

/// Decodes the frames of a bus by a file.
pub(crate) struct Messages {
    database: Arc<Database>,
    lanes: Vec<Lane>,
    /// The end of the last frame.
    seen: Option<Nanos<i64>>,
    /// Where an item is made.
    buffer: Vec<u8>,
}

impl Messages {
    pub(crate) fn new(database: Arc<Database>, lanes: Vec<Lane>) -> Self {
        Self { database, lanes, seen: None, buffer: vec![0; ITEM_MAX] }
    }
}

impl Decoder for Messages {
    fn feed(&mut self, input: Input<'_>, out: &mut dyn Output) -> Result<(), NotAnItem> {
        let received = RxFrame::from_ww_bytes(input.item).ok().ok_or(NotAnItem)?;
        self.seen = self.seen.max(Some(input.span.end));
        // a decoder has no clock: any frame tells the time, also one the file does not know
        for lane in &mut self.lanes {
            lane.expire(input.span.end, out);
        }
        let frame = &received.frame;
        // a remote frame asks for the message and carries none of it
        if matches!(frame.kind, FrameKind::Remote { .. }) {
            return Ok(());
        }
        let database = Arc::clone(&self.database);
        let Some(message) = database.messages.get(&frame.id) else {
            return Ok(());
        };
        let data = frame.data.as_slice();
        let found: Vec<_> = message.picked(data).filter_map(|signal| Some((signal, signal.raw(data)?))).collect();
        self.put_message((frame.id, message), (&found, data.len()), input.span, out);
        for lane in self.lanes.iter_mut().filter(|lane| lane.id == frame.id) {
            lane.wait_from(input.span.end);
            // a frame with another page leaves the value as it is
            if let Some((signal, raw)) = found.iter().find(|(signal, _)| signal.name == lane.signal) {
                lane.tell((signal, *raw), input.span.end, out);
            }
        }
        Ok(())
    }

    fn gap(&mut self, _port: &str, _lost: Option<Count<Item, u64>>, out: &mut dyn Output) {
        let Some(seen) = self.seen else { return };
        for lane in &mut self.lanes {
            lane.lose(seen.saturating_add(Nanos::new(1)), out);
        }
    }

    fn finish(&mut self, out: &mut dyn Output) {
        for lane in &mut self.lanes {
            lane.give_up(out);
        }
    }
}

impl Messages {
    /// Writes the item of `message`, whose frame has `length` bytes and carries `found`.
    fn put_message(
        &mut self,
        (id, message): (CanId, &Message),
        (found, length): (&[(&Signal, RawNumber)], usize),
        span: Span,
        out: &mut dyn Output,
    ) {
        let got = u8::try_from(length).unwrap_or(u8::MAX);
        let problem = (got < message.length.get()).then_some(CanProblem::Short { wanted: message.length, got: Bytes::new(got) });
        let signals: Vec<_> = found.iter().map(|(signal, raw)| signal_item(signal, *raw)).collect();
        let item = |signals, problem| CanMessage {
            id,
            // the names of a file are cut to what an item holds
            name: MaxLen::new_unchecked(&message.name),
            signals: MaxLen::new_unchecked(RefVec::Slice { slice: signals }),
            problem,
        };
        let mut written = item(&signals, problem).to_ww_bytes(&mut self.buffer).map(|bytes| bytes.len());
        if written.is_err() {
            written = item(&[], Some(CanProblem::TooLong)).to_ww_bytes(&mut self.buffer).map(|bytes| bytes.len());
        }
        if let Some(bytes) = written.ok().and_then(|length| self.buffer.get(..length)) {
            out.put(&MESSAGES.name, span, bytes);
        }
    }
}

/// The item of `signal` with the number `raw`.
fn signal_item(signal: &Signal, raw: RawNumber) -> CanSignal<'_> {
    let value = signal.value(raw);
    CanSignal {
        name: MaxLen::new_unchecked(&signal.name),
        raw,
        value,
        unit: MaxLen::new_unchecked(&signal.unit),
        label: signal.label(raw).map(MaxLen::new_unchecked),
        outside: signal.is_outside(value),
    }
}
