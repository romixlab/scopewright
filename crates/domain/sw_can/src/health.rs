//! The errors on a bus as a person and an agent read them (CAN-9): each item of a bus's `bus_errors` stream.

use std::sync::Arc;
use sw_describe::{Describe, Description, Holds, ItemKind, Tone};
use ww_api::prelude::DeserializeShrinkWrapOwned as _;
use ww_can_bus::{BusError, Direction, Phase, ProtocolError};

/// The type of the items of `bus_errors` in [CAN_CRATE](crate::CAN_CRATE).
pub const BUS_ERROR_PATH: &str = "BusError";
/// Class of an error on the bus.
pub const BUS_ERROR: u8 = 0;

// TODO(CAN-9): tell the bus's status too, so that a lane shows when it was passive or off
inventory::submit!(sw_describe::Linked { make: || Arc::new(BusErrorDescriber) });

/// Tells a [BusError].
#[derive(Clone, Copy, Debug, Default)]
pub struct BusErrorDescriber;

impl Describe for BusErrorDescriber {
    fn kind(&self) -> ItemKind {
        ItemKind { krate: crate::CAN_CRATE, path: BUS_ERROR_PATH }
    }

    fn holds(&self) -> Option<Holds> {
        Some(Holds {
            text: "CAN bus errors",
            hover: "Each error that the controller saw on the bus, with its kind and whether it was sending.",
        })
    }

    fn describe(&self, payload: &[u8], _flags: u32, _digits: u8) -> Option<Description> {
        let error = BusError::from_ww_bytes_owned(payload).ok()?;
        let kind = kind_text(error.kind);
        let direction = match error.dir {
            Direction::Tx => "sending",
            Direction::Rx => "receiving",
        };
        let phase = match error.phase {
            Phase::Arbitration => "arbitration",
            Phase::Data => "data",
        };
        let title = format!("{kind} error");
        let mut told = Description::new(format!("{title} while {direction}"), kind.to_owned(), BUS_ERROR)
            .titled(title)
            .like(kind.to_owned());
        told.row("kind", kind.to_owned()).outcome(Tone::Error);
        told.row("while", direction.to_owned());
        told.row("phase", phase.to_owned());
        told.text("kind", kind.to_owned());
        told.text("while", direction.to_owned());
        told.text("phase", phase.to_owned());
        Some(told)
    }
}

/// The name of a protocol error.
#[must_use]
pub const fn kind_text(kind: ProtocolError) -> &'static str {
    match kind {
        ProtocolError::Stuff => "stuff",
        ProtocolError::Form => "form",
        ProtocolError::Ack => "no acknowledge",
        ProtocolError::Bit1 => "recessive bit",
        ProtocolError::Bit0 => "dominant bit",
        ProtocolError::Crc => "CRC",
        ProtocolError::Exception => "protocol exception",
        ProtocolError::Unknown(_) => "unknown",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ww_api::shrink_wrap::SerializeShrinkWrapOwned as _;

    #[test]
    fn an_error_says_its_kind_and_what_the_controller_did() {
        let error = BusError {
            kind: ProtocolError::Ack,
            phase: Phase::Arbitration,
            dir: Direction::Tx,
        };
        let told = BusErrorDescriber
            .describe(&error.to_ww_bytes_owned().expect("it encodes"), 0, 0)
            .expect("it is told");
        assert_eq!(told.line, "no acknowledge error while sending");
    }
}
