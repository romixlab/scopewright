//! A CC wire as a device logs it, with the decoder at its end.

use portwright_api::{PdEvent, PdPort, PdRecord, PdSop, PdTxOutcome, Second};
use sw_decode_api::{Decoded, Decoder, Input, Span};
use sw_decode_usb_pd::{DECODER, FRAMES, MESSAGES};
use sw_items::pd::PdMessageOwned;
use ww_api::prelude::{DeserializeShrinkWrapOwned as _, MaxLen, RefVec, SerializeShrinkWrap as _};
use ww_si::Nanos;

/// A source offers 5 V with 0.5 A: Source_Capabilities, number 0.
pub const OFFER: &str = "a111 32900100";
/// A sink takes offer 1 with 0.5 A and could use 3 A: Request, number 0.
pub const REQUEST: &str = "8210 2cc90017";
/// The source agrees: Accept, number 1.
pub const ACCEPT: &str = "a303";

/// Records go in, messages come out. Each record is 1 ms after the one before.
pub struct Wire {
    decoder: Box<dyn Decoder>,
    written: Vec<Decoded>,
    now: Nanos<i64>,
}

impl Wire {
    pub fn new() -> Self {
        Self {
            decoder: (DECODER.make)(&(DECODER.params)().initial).expect("its own parameters"),
            written: Vec::new(),
            now: Nanos::new(0),
        }
    }

    /// Lets time pass.
    pub fn wait(&mut self, time: Nanos<i64>) {
        self.now = self.now.saturating_add(time);
    }

    pub fn event_on(&mut self, port: PdPort, event: PdEvent<'_>) {
        self.wait(Nanos::new(1_000_000));
        // the device's own clock, which the decoder leaves alone
        let time = Second::micro(7u32);
        let mut buffer = [0; 128];
        let item = PdRecord { time, port, event }.to_ww_bytes(&mut buffer).expect("a record").to_vec();
        let input = Input {
            port: FRAMES.name,
            span: Span::at(self.now),
            item: &item,
        };
        self.decoder.feed(input, &mut self.written).expect("a record");
    }

    pub fn event(&mut self, event: PdEvent<'_>) {
        self.event_on(PdPort::Plug, event);
    }

    pub fn received_on(&mut self, port: PdPort, sop: PdSop, hex: &str) {
        let bytes = bytes(hex);
        let bytes = MaxLen::new_unchecked(RefVec::new_bytes(&bytes));
        self.event_on(port, PdEvent::Rx { sop, bytes });
    }

    pub fn received(&mut self, hex: &str) {
        self.received_on(PdPort::Plug, PdSop::Sop, hex);
    }

    pub fn sent_with(&mut self, outcome: PdTxOutcome, hex: &str) {
        let bytes = bytes(hex);
        let bytes = MaxLen::new_unchecked(RefVec::new_bytes(&bytes));
        let sop = PdSop::Sop;
        self.event(PdEvent::Tx { sop, outcome, bytes });
    }

    pub fn sent(&mut self, hex: &str) {
        self.sent_with(PdTxOutcome::Sent, hex);
    }

    /// Records are missing here.
    pub fn gap(&mut self) {
        self.decoder.gap(FRAMES.name, None, &mut self.written);
    }

    /// The messages written so far.
    pub fn written(&self) -> Vec<PdMessageOwned> {
        let read = |decoded: &Decoded| {
            assert_eq!(decoded.port, MESSAGES.name);
            let message = PdMessageOwned::from_ww_bytes_owned(&decoded.item).expect("a message");
            assert_eq!(Span { start: message.start, end: message.end }, decoded.span);
            message
        };
        self.written.iter().map(read).collect()
    }

    /// All messages, once no more records come.
    pub fn finish(mut self) -> Vec<PdMessageOwned> {
        self.decoder.finish(&mut self.written);
        self.written()
    }
}

/// The only message of `hex`, received on the plug.
pub fn only(hex: &str) -> PdMessageOwned {
    let mut wire = Wire::new();
    wire.received(hex);
    let mut messages = wire.finish();
    assert_eq!(messages.len(), 1, "{messages:?}");
    messages.remove(0)
}

/// The bytes that `hex` writes, spaces for the reader only.
pub fn bytes(hex: &str) -> Vec<u8> {
    let digits: Vec<u8> = hex.chars().filter_map(|digit| digit.to_digit(16)).map(|digit| digit as u8).collect();
    digits.chunks(2).map(|pair| pair[0] << 4 | pair[1]).collect()
}
