//! The decoder: frames in, headers, troubles and connections out.

use crate::flows::Flows;
use alloc::vec;
use sw_decode_api::{Decoder, Input, NotAnItem, Output, Span};
use sw_dissect::{CONNECTIONS, Segment, Sink, TROUBLES, dissect};
use sw_items::net::{Frame, FrameNumber, StreamNumber, Trouble, TroubleKind};
use ww_api::prelude::{DeserializeShrinkWrap as _, MaxLen, SerializeShrinkWrap};
use ww_si::units::Item;
use ww_si::{Bytes, Count};

/// Most bytes of a connection or a trouble.
const ITEM_BYTES_MAX: usize = 256;

/// The frames of a capture, dissected.
#[derive(Debug, Default)]
pub(crate) struct Packets {
    flows: Flows,
}

impl Decoder for Packets {
    fn feed(&mut self, input: Input<'_>, out: &mut dyn Output) -> Result<(), NotAnItem> {
        let Ok(frame) = Frame::from_ww_bytes(input.item) else {
            return Err(NotAnItem);
        };
        let told = sw_dissect::Input {
            number: frame.number,
            link: frame.link,
            length: frame.length,
            data: frame.data.as_slice(),
        };
        dissect(
            told,
            &mut Writer {
                frame: frame.number,
                span: input.span,
                flows: &mut self.flows,
                out,
            },
        );
        Ok(())
    }

    /// Each frame is read by itself, and a connection goes on over what is missing: it counts the packets it saw.
    fn gap(&mut self, _port: &str, _lost: Option<Count<Item, u64>>, _out: &mut dyn Output) {}

    fn finish(&mut self, out: &mut dyn Output) {
        for (span, connection) in self.flows.end() {
            put(out, (&CONNECTIONS.name, span), &connection);
        }
    }
}

/// Writes what the layers of one frame tell.
struct Writer<'p> {
    frame: FrameNumber,
    span: Span,
    flows: &'p mut Flows,
    out: &'p mut dyn Output,
}

impl Sink for Writer<'_> {
    fn takes_items(&self) -> bool {
        true
    }

    fn item(&mut self, track: &'static str, item: &[u8]) {
        self.out.put(track, self.span, item);
    }

    fn segment(&mut self, segment: &Segment) -> Option<StreamNumber> {
        self.flows.follow(segment, self.span)
    }

    fn trouble(&mut self, layer: &'static str, kind: TroubleKind, at: usize) {
        // every layer's name is a few letters, and a frame is far shorter than a u32 counts
        let Ok(layer) = MaxLen::new(layer) else { return };
        let at = Bytes::new(u32::try_from(at).unwrap_or(u32::MAX));
        put(self.out, (&TROUBLES.name, self.span), &Trouble { frame: self.frame, layer, kind, at });
    }
}

/// Writes `item` to the output `port`.
fn put(out: &mut dyn Output, (port, span): (&str, Span), item: &impl SerializeShrinkWrap) {
    let mut buffer = vec![0; ITEM_BYTES_MAX];
    let written = item.to_ww_bytes(&mut buffer);
    debug_assert!(written.is_ok(), "an item takes less than {ITEM_BYTES_MAX} bytes");
    if let Ok(bytes) = written {
        out.put(port, span, bytes);
    }
}
