//! The decoder: records in, messages out, each with its receipt.
//!
//! A message waits for its `GoodCRC` before it is written. The wait ends with the next frame on the same connector or
//! after [RECEIPT_WAIT], so an item is never held for long.

use crate::frame::Frame;
use crate::port::{Heard, Lists, PortState, list};
use alloc::collections::VecDeque;
use alloc::vec;
use alloc::vec::Vec;
use portwright_api::{PdEvent, PdRecord, PdSop, PdTxOutcome};
use sw_decode_api::{Decoder, Input, NotAnItem, Output, Span};
use sw_items::pd::{PdBody, PdDirection, PdHeader, PdKind, PdMessage, PdPacket, PdPort, PdReceipt, PdTrouble};
use ww_api::prelude::{DeserializeShrinkWrap, MaxSize, SerializeShrinkWrap};
use ww_si::units::Item;
use ww_si::{Count, Nanos};

/// Most messages that wait to be written: one on a quiet connector holds back those of the others.
const WAITING_MAX: usize = 16;
/// How long after a message its receipt can be logged. The wire allows 1.1 ms; the rest is for a slow log.
const RECEIPT_WAIT: Nanos<i64> = Nanos::new(10_000_000);
/// Bytes of the longest item.
const ITEM_MAX: usize =
    MaxSize::buffer_len_of(<PdMessage<'static> as SerializeShrinkWrap>::MAX_SIZE).expect("every list of a message has a limit");

/// The messages of a device's log.
#[derive(Debug, Default)]
pub(crate) struct Messages {
    plug: PortState,
    host: PortState,
    other: PortState,
    /// The messages not written yet, in the order of their starts.
    waiting: VecDeque<Held>,
}

/// A message that waits to be written.
#[derive(Debug)]
struct Held {
    span: Span,
    port: PdPort,
    direction: PdDirection,
    packet: Option<PdPacket>,
    header: Option<PdHeader>,
    /// Its receipt; none while it can still come.
    receipt: Option<PdReceipt>,
    /// The item, but for its receipt.
    item: Vec<u8>,
}

impl Decoder for Messages {
    fn feed(&mut self, input: Input<'_>, out: &mut dyn Output) -> Result<(), NotAnItem> {
        let Ok(record) = PdRecord::from_ww_bytes(input.item) else {
            return Err(NotAnItem);
        };
        self.give_up(|held| input.span.start.saturating_sub(held.span.end) > RECEIPT_WAIT, PdReceipt::Missing);
        self.take(input.span, &record);
        self.write(out);
        Ok(())
    }

    fn gap(&mut self, _port: &'static str, _lost: Option<Count<Item, u64>>, out: &mut dyn Output) {
        self.plug = PortState::default();
        self.host = PortState::default();
        self.other = PortState::default();
        self.finish(out);
    }

    fn finish(&mut self, out: &mut dyn Output) {
        self.give_up(|_| true, PdReceipt::Unseen);
        self.write(out);
    }
}

impl Messages {
    fn take(&mut self, span: Span, record: &PdRecord<'_>) {
        let port = match record.port {
            portwright_api::PdPort::Plug => PdPort::Plug,
            portwright_api::PdPort::Host => PdPort::Host,
            portwright_api::PdPort::Other(_) => PdPort::Other,
        };
        let heard = |direction, sop, delivered, bytes| Heard {
            span,
            port,
            direction,
            packet: Some(packet(sop)),
            delivered,
            bytes,
        };
        match &record.event {
            PdEvent::Rx { sop, bytes } => self.frame(&heard(PdDirection::Received, *sop, true, bytes.as_slice())),
            PdEvent::Tx { sop, outcome, bytes } => {
                self.frame(&heard(PdDirection::Sent, *sop, *outcome == PdTxOutcome::Sent, bytes.as_slice()));
            }
            PdEvent::Attached { .. } | PdEvent::Detached => *self.state(port) = PortState::default(),
            PdEvent::RxDiscarded => self.event(span, port, PdDirection::Received, PdKind::Unread),
            PdEvent::HardResetRx => self.event(span, port, PdDirection::Received, PdKind::HardReset),
            PdEvent::HardResetTx => self.event(span, port, PdDirection::Sent, PdKind::HardReset),
            PdEvent::CableResetRx => self.event(span, port, PdDirection::Received, PdKind::CableReset),
            PdEvent::Vbus { .. } | PdEvent::Unknown(_) => {}
        }
    }

    /// Something on the wire that has no bytes in the log: a reset or a broken frame.
    fn event(&mut self, span: Span, port: PdPort, direction: PdDirection, kind: PdKind) {
        if kind == PdKind::HardReset {
            *self.state(port) = PortState::default();
        }
        let body = if kind == PdKind::Unread {
            PdBody::Unreadable { trouble: PdTrouble::Broken }
        } else {
            PdBody::Nothing
        };
        let heard = Heard {
            span,
            port,
            direction,
            packet: None,
            delivered: true,
            bytes: &[],
        };
        self.hold(&heard, kind, None, body);
    }

    fn frame(&mut self, heard: &Heard<'_>) {
        let Some(frame) = Frame::read(heard.packet, heard.bytes) else {
            let trouble = PdTrouble::TooShort;
            return self.hold(heard, PdKind::Unread, None, PdBody::Unreadable { trouble });
        };
        let receipt = frame.kind == PdKind::GoodCrc && heard.delivered && frame.trouble().is_none();
        if receipt && self.confirm(heard, frame.header) {
            return;
        }
        let mut lists = Lists::default();
        let body = self.state(heard.port).read(heard, &frame, &mut lists);
        self.hold(heard, frame.kind, Some(frame.header), body);
    }

    /// Gives the receipt `heard` to the message it answers; false when none waits for it.
    fn confirm(&mut self, heard: &Heard<'_>, header: PdHeader) -> bool {
        let Some(held) = self.waiting.iter_mut().rev().find(|held| held.answered_by(heard, header)) else {
            return false;
        };
        let after = heard.span.start.saturating_sub(held.span.start);
        held.receipt = Some(PdReceipt::Came { after });
        true
    }

    /// Queues a message; one before it on the same connector gets no receipt any more.
    fn hold(&mut self, heard: &Heard<'_>, kind: PdKind, header: Option<PdHeader>, body: PdBody<'_>) {
        self.give_up(|held| held.port == heard.port, PdReceipt::Missing);
        let receipt = if !heard.delivered {
            Some(PdReceipt::NotSent)
        } else if header.is_none() || kind == PdKind::GoodCrc {
            Some(PdReceipt::NotExpected)
        } else {
            None
        };
        let message = PdMessage {
            start: heard.span.start,
            end: heard.span.end,
            port: heard.port,
            direction: heard.direction,
            packet: heard.packet,
            kind,
            header,
            receipt: PdReceipt::NotExpected,
            body,
            bytes: list(heard.bytes),
        };
        self.waiting.push_back(Held {
            span: heard.span,
            port: heard.port,
            direction: heard.direction,
            packet: heard.packet,
            header,
            receipt,
            item: encode(&message),
        });
    }

    /// Those of the waiting messages that `which` names wait no longer: their receipt is `receipt`.
    fn give_up(&mut self, which: impl Fn(&Held) -> bool, receipt: PdReceipt) {
        for held in self.waiting.iter_mut().filter(|held| held.receipt.is_none()) {
            if which(held) {
                held.receipt = Some(receipt);
            }
        }
    }

    /// Writes the messages whose receipt is known, up to the first that still waits.
    fn write(&mut self, out: &mut dyn Output) {
        while let Some(held) = self.waiting.front() {
            let receipt = match held.receipt {
                Some(receipt) => receipt,
                None if self.waiting.len() > WAITING_MAX => PdReceipt::Unseen,
                None => return,
            };
            let mut message = PdMessage::from_ww_bytes(&held.item).expect("an item this decoder wrote");
            message.receipt = receipt;
            out.put(crate::MESSAGES.name, held.span, &encode(&message));
            self.waiting.pop_front();
        }
    }

    fn state(&mut self, port: PdPort) -> &mut PortState {
        match port {
            PdPort::Plug => &mut self.plug,
            PdPort::Host => &mut self.host,
            PdPort::Other | PdPort::Unknown(_) => &mut self.other,
        }
    }
}

impl Held {
    /// The receipt `heard` with `header` is for this message, which still waits for one.
    fn answered_by(&self, heard: &Heard<'_>, header: PdHeader) -> bool {
        let Some(own) = self.header else {
            return false;
        };
        // the device only listens to the talk of a port with the cable: both sides of it are received
        let overheard = heard.packet != Some(PdPacket::Sop) && own.sender != header.sender;
        self.receipt.is_none()
            && self.port == heard.port
            && self.packet == heard.packet
            && own.number == header.number
            && (self.direction != heard.direction || overheard)
    }
}

fn packet(sop: PdSop) -> PdPacket {
    match sop {
        PdSop::Sop => PdPacket::Sop,
        PdSop::SopPrime => PdPacket::SopPrime,
        PdSop::SopDoublePrime => PdPacket::SopDoublePrime,
        PdSop::SopPrimeDebug => PdPacket::SopPrimeDebug,
        PdSop::SopDoublePrimeDebug => PdPacket::SopDoublePrimeDebug,
        PdSop::Other(_) => PdPacket::Other,
    }
}

/// `message` in shrink_wrap bytes.
fn encode(message: &PdMessage<'_>) -> Vec<u8> {
    let mut buffer = vec![0; ITEM_MAX];
    message.to_ww_bytes(&mut buffer).expect("the buffer holds the longest message").to_vec()
}
