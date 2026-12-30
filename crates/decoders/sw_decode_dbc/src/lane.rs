//! A signal with a lane of its own: its value, held until it changes.

use alloc::borrow::{Cow, ToOwned as _};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use sw_dbc::{Database, KnownUnit, Signal, known_unit};
use sw_decode_api::{ItemType, Output, Port, Span};
use sw_items::ITEMS_CRATE;
use sw_items::can::{RawNumber, SIGNAL_NUMBER_PATH, SIGNAL_QUANTITY_PATH, SIGNAL_STATE_PATH, SignalNumber, SignalQuantity, SignalState};
use ww_api::prelude::{MaxLen, SerializeShrinkWrap as _};
use ww_api::shrink_wrap::Error;
use ww_can_bus::CanId;
use ww_si::Nanos;

/// Bytes of the longest value: a state's name or a unit's definition.
const VALUE_MAX: usize = 1_024;

/// What the items of a lane are.
#[derive(Debug, Clone, PartialEq)]
enum LaneKind {
    /// Named values.
    State,
    /// A number with a unit that is known.
    Quantity(KnownUnit),
    /// A number.
    Number,
}

/// A signal shown as a lane.
#[derive(Debug, Clone)]
pub(crate) struct Lane {
    /// The message it belongs to.
    pub(crate) id: CanId,
    /// The signal's name in its message.
    pub(crate) signal: String,
    name: String,
    port: Cow<'static, str>,
    kind: LaneKind,
    /// The value it holds; empty while none is known.
    held: Vec<u8>,
}

impl Lane {
    /// The lane of the signal `name` of `database`, `Engine.Speed`; `None` when it has none.
    pub(crate) fn of(database: &Database, name: &str) -> Option<Self> {
        let (id, _, signal) = database.find(name)?;
        let kind = match known_unit(&signal.unit) {
            _ if !signal.labels.is_empty() => LaneKind::State,
            Some(unit) => LaneKind::Quantity(unit),
            None => LaneKind::Number,
        };
        // a unit that its items cannot tell stands in the lane's name
        let port = if kind == LaneKind::Number && !signal.unit.is_empty() {
            format!("{name} ({})", signal.unit)
        } else {
            name.to_owned()
        };
        Some(Self {
            id,
            signal: signal.name.clone(),
            name: name.to_owned(),
            port: Cow::Owned(port),
            kind,
            held: Vec::new(),
        })
    }

    /// The signal as it was asked for: `Engine.Speed`.
    pub(crate) fn name(&self) -> &str {
        &self.name
    }

    /// The output it is written to.
    pub(crate) fn port(&self) -> Port {
        let path = match self.kind {
            LaneKind::State => SIGNAL_STATE_PATH,
            LaneKind::Quantity(_) => SIGNAL_QUANTITY_PATH,
            LaneKind::Number => SIGNAL_NUMBER_PATH,
        };
        Port::held(self.port.clone(), ItemType::linked(ITEMS_CRATE, path))
    }

    /// Writes the number `raw` that `signal` has at `at`, unless the lane holds that value already.
    pub(crate) fn tell(&mut self, (signal, raw): (&Signal, RawNumber), at: Nanos<i64>, out: &mut dyn Output) {
        let mut buffer = [0; VALUE_MAX];
        // a value within the limits of its type fits, so there is always one
        let Ok(item) = self.item(signal, raw, &mut buffer) else { return };
        if self.held != item {
            out.put(&self.port, Span::at(at), item);
            item.clone_into(&mut self.held);
        }
    }

    /// Says that its value is unknown from `at` on, if one is held.
    pub(crate) fn lose(&mut self, at: Nanos<i64>, out: &mut dyn Output) {
        if !self.held.is_empty() {
            out.unknown_from(&self.port, at);
            self.held.clear();
        }
    }

    fn item<'b>(&self, signal: &Signal, raw: RawNumber, buffer: &'b mut [u8]) -> Result<&'b [u8], Error> {
        let value = signal.value(raw);
        match &self.kind {
            LaneKind::State => {
                let label = signal.label(raw).map(MaxLen::new).transpose()?;
                Ok(SignalState { raw, label }.to_ww_bytes(buffer)?)
            }
            LaneKind::Quantity(unit) => Ok(SignalQuantity { value: unit.of(value) }.to_ww_bytes(buffer)?),
            LaneKind::Number => Ok(SignalNumber { value }.to_ww_bytes(buffer)?),
        }
    }
}
