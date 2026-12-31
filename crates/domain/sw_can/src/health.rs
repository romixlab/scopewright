//! The errors on a bus and its state as a person and an agent read them (CAN-9): each item of a bus's `bus_errors`
//! stream, each value of its `status`, and why a device gives one of them no lane.

use crate::{BusItem, item_path};
use core::fmt;
use std::sync::Arc;
use sw_describe::{Decimals, Describe, Description, FieldDef, FieldValue, Holds, ItemKind, Tone};
use ww_api::prelude::DeserializeShrinkWrapOwned as _;
use ww_can_bus::{BusError, Direction, ErrorState, Phase, ProtocolError, Status};
use ww_self::{ApiBundleOwned, ApiItemKindOwned, PropertyAccess};

/// The type of the items of `bus_errors` in [CAN_CRATE](crate::CAN_CRATE).
pub const BUS_ERROR_PATH: &str = "BusError";
/// Class of an error on the bus.
pub const BUS_ERROR: u8 = 0;

/// The type of the values of `status` in [CAN_CRATE](crate::CAN_CRATE).
pub const STATUS_PATH: &str = "Status";
/// Class of a bus that sends and receives as it should.
pub const STATUS_ACTIVE: u8 = 0;
/// Class of a bus with an error counter at 96 or above.
pub const STATUS_WARNING: u8 = 1;
/// Class of a bus with an error counter above 127.
pub const STATUS_PASSIVE: u8 = 2;
/// Class of a bus that its errors took off.
pub const STATUS_BUS_OFF: u8 = 3;
/// Class of a controller that is not on the bus.
pub const STATUS_STOPPED: u8 = 4;
/// Class of a controller that sleeps.
pub const STATUS_SLEEPING: u8 = 5;
/// Class of a state that a later version of the interface adds.
pub const STATUS_UNKNOWN: u8 = 6;

/// The field of the transmit error counter.
const TEC: &str = "tec";
/// The field of the receive error counter.
const REC: &str = "rec";

/// The fields of an error.
const ERROR_FIELDS: &[FieldDef] = &[FieldDef::text("kind"), FieldDef::text("while"), FieldDef::text("phase")];
/// The fields of a status.
const STATUS_FIELDS: &[FieldDef] = &[
    FieldDef::text("state"),
    FieldDef::integer(TEC, ""),
    FieldDef::integer(REC, ""),
    FieldDef::text("last error"),
    FieldDef::text("last data error"),
];

inventory::submit!(sw_describe::Linked { make: || Arc::new(BusErrorDescriber) });
inventory::submit!(sw_describe::Linked { make: || Arc::new(StatusDescriber) });

/// Tells a [BusError].
#[derive(Clone, Copy, Debug, Default)]
pub struct BusErrorDescriber;

impl Describe for BusErrorDescriber {
    fn kind(&self) -> ItemKind {
        ItemKind { krate: crate::CAN_CRATE, path: BUS_ERROR_PATH }
    }

    fn fields(&self) -> Option<&'static [FieldDef]> {
        Some(ERROR_FIELDS)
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

/// Tells a [Status].
#[derive(Clone, Copy, Debug, Default)]
pub struct StatusDescriber;

impl Describe for StatusDescriber {
    fn kind(&self) -> ItemKind {
        ItemKind { krate: crate::CAN_CRATE, path: STATUS_PATH }
    }

    fn fields(&self) -> Option<&'static [FieldDef]> {
        Some(STATUS_FIELDS)
    }

    fn holds(&self) -> Option<Holds> {
        Some(Holds {
            text: "CAN bus state",
            hover: "Whether the controller takes part in the bus, and its error counters, from each change on.",
        })
    }

    fn about(&self, name: &str) -> Option<&str> {
        match name {
            TEC => Some("Transmit error counter: up by 8 for an error, down by 1 for a frame sent. Above 255 the bus is off."),
            REC => Some("Receive error counter: up for an error, down for a frame received. Some controllers stop at 127."),
            _ => None,
        }
    }

    fn describe(&self, payload: &[u8], _flags: u32, _digits: u8) -> Option<Description> {
        let status = Status::from_ww_bytes_owned(payload).ok()?;
        let (state, class, tone) = state(status.state);
        let line = if status.tec == 0 && status.rec == 0 {
            state.to_owned()
        } else {
            format!("{state}, TEC {}, REC {}", status.tec, status.rec)
        };
        let mut told = Description::new(line, state.to_owned(), class)
            .titled(format!("bus {}", in_title(state)))
            .like(state.to_owned());
        let row = told.row("state", state.to_owned());
        if class != STATUS_ACTIVE {
            row.mark();
        }
        row.outcome(tone);
        told.text("state", state.to_owned());
        for (name, counter) in [(TEC, status.tec), (REC, status.rec)] {
            let value = FieldValue::Integer { value: i64::from(counter), unit: "".into() };
            told.measured(name, value, Decimals::Places(0)).main();
        }
        for (name, error) in [("last error", status.last_error), ("last data error", status.last_data_error)] {
            if let Some(kind) = error {
                told.row(name, kind_text(kind).to_owned());
                told.text(name, kind_text(kind).to_owned());
            }
        }
        Some(told)
    }
}

/// The name of a state, its class and how it reads.
const fn state(state: ErrorState) -> (&'static str, u8, Tone) {
    match state {
        ErrorState::Active => ("active", STATUS_ACTIVE, Tone::Plain),
        ErrorState::Warning => ("warning", STATUS_WARNING, Tone::Warn),
        ErrorState::Passive => ("passive", STATUS_PASSIVE, Tone::Error),
        ErrorState::BusOff => ("bus off", STATUS_BUS_OFF, Tone::Error),
        ErrorState::Stopped => ("stopped", STATUS_STOPPED, Tone::Plain),
        ErrorState::Sleeping => ("sleeping", STATUS_SLEEPING, Tone::Plain),
        ErrorState::Unknown(_) => ("unknown", STATUS_UNKNOWN, Tone::Warn),
    }
}

/// `state` after the word `bus`, which one of them begins with.
fn in_title(state: &str) -> &str {
    state.strip_prefix("bus ").unwrap_or(state)
}

/// Why a bus has no lane of its errors or its state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Untold {
    /// The device leaves the item out, or there is no CAN bus.
    LeftOut(BusItem),
    /// The device answers a read of the property and does not tell when it changes.
    ReadOnly(BusItem),
}

impl fmt::Display for Untold {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::LeftOut(BusItem::BusErrors) => f.write_str("the device does not report the errors on its bus"),
            Self::LeftOut(item) => write!(f, "the device has no {} of a CAN bus", item.name()),
            Self::ReadOnly(BusItem::Status) => f.write_str("the device does not tell when the state of its bus changes"),
            Self::ReadOnly(item) => write!(f, "the device does not tell when the {} of its bus changes", item.name()),
        }
    }
}

impl core::error::Error for Untold {}

/// Checks that the device with the API `model` tells `item` of the bus at the item path `bus` as it happens, so that a
/// recording can hold it.
///
/// # Errors
///
/// Why it does not: what a person reads in place of the lane.
pub fn told(model: &ApiBundleOwned, bus: &[u32], item: BusItem) -> Result<(), Untold> {
    let path = item_path(model, bus, item).ok_or(Untold::LeftOut(item))?;
    let chain = model.item_chain(&path).ok_or(Untold::LeftOut(item))?;
    let (found, _) = chain.last().ok_or(Untold::LeftOut(item))?;
    match &found.kind {
        ApiItemKindOwned::Property {
            access: PropertyAccess::ReadOnly { observe: true } | PropertyAccess::ReadWrite { observe: true },
            ..
        }
        | ApiItemKindOwned::Stream { is_up: true, .. }
        // a counted stream, as the frames and the errors are
        | ApiItemKindOwned::StreamFn { .. } => Ok(()),
        _ => Err(Untold::ReadOnly(item)),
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

    fn status(state: ErrorState, tec: u8, rec: u8) -> Description {
        let status = Status {
            state,
            tec,
            rec,
            last_error: Some(ProtocolError::Ack),
            last_data_error: None,
        };
        StatusDescriber
            .describe(&status.to_ww_bytes_owned().expect("it encodes"), 0, 0)
            .expect("it is told")
    }

    #[test]
    fn each_state_has_a_name_and_a_class_of_its_own() {
        let told = [
            (ErrorState::Active, 0, 0),
            (ErrorState::Warning, 0, 96),
            (ErrorState::Passive, 128, 3),
            (ErrorState::BusOff, 248, 0),
            (ErrorState::Stopped, 0, 0),
            (ErrorState::Sleeping, 0, 0),
        ]
        .map(|(state, tec, rec)| status(state, tec, rec));
        let seen: Vec<_> = told.iter().map(|told| (told.line.as_str(), told.class)).collect();
        assert_eq!(
            seen,
            [
                ("active", STATUS_ACTIVE),
                ("warning, TEC 0, REC 96", STATUS_WARNING),
                ("passive, TEC 128, REC 3", STATUS_PASSIVE),
                ("bus off, TEC 248, REC 0", STATUS_BUS_OFF),
                ("stopped", STATUS_STOPPED),
                ("sleeping", STATUS_SLEEPING),
            ]
        );
        assert_eq!(told[3].title.as_deref(), Some("bus off"));
        assert_eq!(told[2].title.as_deref(), Some("bus passive"));
    }

    #[test]
    fn the_counters_of_a_status_are_numbers_and_every_field_is_declared() {
        let told = status(ErrorState::Passive, 128, 3);
        assert_eq!(told.numbers().collect::<Vec<_>>(), [("tec", 128.0, ""), ("rec", 3.0, "")]);
        let texts: Vec<_> = told.fields().iter().map(|field| (&*field.name, field.value.to_string())).collect();
        assert_eq!(texts[0], ("state", "passive".to_owned()));
        assert_eq!(texts[3], ("last error", "no acknowledge".to_owned()));
        assert_eq!(texts.len(), 4, "there was no error in a data phase");
        for field in told.fields() {
            assert!(STATUS_FIELDS.iter().any(|def| def.takes(field)), "{field:?} is no column");
        }
    }
}
