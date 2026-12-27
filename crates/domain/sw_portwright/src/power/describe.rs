//! The state and the mode of a VBUS switch on a track: why a guard cut it, and what it cuts above.

use super::{Limits, TIME_UP, state_text, trip_reason};
use portwright_api::{VbusMode, VbusState};
use std::sync::Arc;
use sw_describe::{Describe, Description, FieldDef, Holds, ItemKind};
use wire_weaver::by_path;

/// The crate of the described types.
const API: &str = "portwright_api";

/// Class of a switch that is off.
pub const SWITCH_OFF: u8 = 0;
/// Class of a switch that is on.
pub const SWITCH_ON: u8 = 1;
/// Class of a switch that was cut, or that this app does not understand.
pub const SWITCH_CUT: u8 = 2;

/// Class of a switch that is kept off.
pub const MODE_OFF: u8 = 0;
/// Class of a switch that only a voltage limit guards.
pub const MODE_ON: u8 = 1;
/// Class of a switch that current and power limits guard too.
pub const MODE_LIMITED: u8 = 2;

inventory::submit!(sw_describe::Linked { make: || Arc::new(StateDescriber) });
inventory::submit!(sw_describe::Linked { make: || Arc::new(ModeDescriber) });

/// The fields of a state.
const STATE_FIELDS: &[FieldDef] = &[FieldDef::text("VBUS"), FieldDef::text("why")];

/// Tells a [VbusState]: on, off, or what cut it.
#[derive(Clone, Copy, Debug, Default)]
pub struct StateDescriber;

impl Describe for StateDescriber {
    fn kind(&self) -> ItemKind {
        ItemKind { krate: API, path: "VbusState" }
    }

    fn fields(&self) -> Option<&'static [FieldDef]> {
        Some(STATE_FIELDS)
    }

    fn holds(&self) -> Option<Holds> {
        Some(Holds {
            text: "states of a VBUS switch",
            hover: "When the switch went on or off, and what cut it.",
        })
    }

    fn describe(&self, payload: &[u8], _flags: u32, _digits: u8) -> Option<Description> {
        let state: VbusState = by_path::decode(payload).ok()?;
        let (short, class) = match state {
            VbusState::Off | VbusState::TimeUp => ("off", SWITCH_OFF),
            VbusState::On => ("on", SWITCH_ON),
            VbusState::Fault => ("fault", SWITCH_CUT),
            VbusState::Tripped(_) => ("cut", SWITCH_CUT),
            VbusState::Unknown(_) => ("?", SWITCH_CUT),
        };
        let mut told = Description::new(state_text(state), short.to_owned(), class);
        told.row("VBUS", state_text(state)).mark();
        told.text("VBUS", state_text(state));
        let why = match state {
            VbusState::Tripped(trip) => Some(trip_reason(trip)),
            VbusState::TimeUp => Some(TIME_UP),
            _ => None,
        };
        if let Some(why) = why {
            told.row("why", why.to_owned());
            told.text("why", why.to_owned());
        }
        Some(told)
    }
}

/// The fields of a mode: its limits.
const MODE_FIELDS: &[FieldDef] = &[FieldDef::text("voltage"), FieldDef::text("current"), FieldDef::text("power")];

/// Tells a [VbusMode]: off, or what the switch cuts above.
#[derive(Clone, Copy, Debug, Default)]
pub struct ModeDescriber;

impl Describe for ModeDescriber {
    fn kind(&self) -> ItemKind {
        ItemKind { krate: API, path: "VbusMode" }
    }

    fn fields(&self) -> Option<&'static [FieldDef]> {
        Some(MODE_FIELDS)
    }

    fn holds(&self) -> Option<Holds> {
        Some(Holds {
            text: "settings of a VBUS switch",
            hover: "How the switch was set, and the limits it cuts above.",
        })
    }

    fn describe(&self, payload: &[u8], _flags: u32, _digits: u8) -> Option<Description> {
        let mode: VbusMode = by_path::decode(payload).ok()?;
        let Some(limits) = Limits::of(&mode) else {
            let text = if mode == VbusMode::ForceOff {
                "off"
            } else {
                "a mode this app does not know"
            };
            return Some(Description::new(text.to_owned(), "off".to_owned(), MODE_OFF));
        };
        let texts = [
            ("voltage", Some(format!("{:.1} V", limits.voltage.to_f64()))),
            ("current", limits.current.map(|current| format!("{:.2} A", current.to_f64()))),
            ("power", limits.power.map(|power| format!("{:.1} W", power.to_f64()))),
        ];
        let set: Vec<&str> = texts.iter().filter_map(|(_, text)| text.as_deref()).collect();
        let class = if limits.current.is_some() { MODE_LIMITED } else { MODE_ON };
        let mut told = Description::new(format!("on, cuts above {}", set.join(", ")), "on".to_owned(), class);
        for (name, text) in texts {
            let Some(text) = text else { continue };
            told.row(name, text.clone());
            told.text(name, text);
        }
        Some(told)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use portwright_api::GuardTrip;
    use sw_describe::Describers;
    use ww_si::Ampere;

    fn state(state: VbusState) -> Description {
        let payload = by_path::encode(&state).expect("a state");
        StateDescriber.describe(&payload, 0, 3).expect("a state")
    }

    fn mode(mode: &VbusMode) -> Description {
        let payload = by_path::encode(mode).expect("a mode");
        ModeDescriber.describe(&payload, 0, 3).expect("a mode")
    }

    #[test]
    fn a_cut_says_why() {
        let cut = state(VbusState::Tripped(GuardTrip::OverCurrent));
        assert_eq!((cut.line.as_str(), cut.short.as_str(), cut.class), ("cut: over-current", "cut", SWITCH_CUT));
        assert!(cut.rows().iter().any(|row| row.text == "The current went above its limit."));
        assert_eq!(state(VbusState::On).class, SWITCH_ON);
    }

    #[test]
    fn a_plug_whose_time_ran_out_is_off_and_says_why() {
        let off = state(VbusState::TimeUp);
        assert_eq!((off.line.as_str(), off.short.as_str(), off.class), ("off: its time ran out", "off", SWITCH_OFF));
        assert!(off.rows().iter().any(|row| row.text == TIME_UP));
    }

    #[test]
    fn a_mode_says_its_limits() {
        assert_eq!(mode(&Limits::default().mode().expect("it fits")).line, "on, cuts above 5.5 V");
        let limited = mode(
            &Limits::default()
                .with_current(Ampere::milli(2_000))
                .and_then(|limits| limits.mode())
                .expect("it fits"),
        );
        assert_eq!((limited.line.as_str(), limited.class), ("on, cuts above 5.5 V, 2.00 A, 11.0 W", MODE_LIMITED));
        assert_eq!(mode(&VbusMode::ForceOff).class, MODE_OFF);
    }

    #[test]
    fn the_app_finds_both() {
        let mut all = Describers::default();
        all.register_linked();
        assert!(all.of(API, "VbusState").is_some());
        assert!(all.of(API, "VbusMode").is_some());
    }

    #[test]
    fn they_declare_every_field_they_tell() {
        let cut = state(VbusState::Tripped(GuardTrip::OverCurrent));
        assert!(cut.fields().iter().all(|field| STATE_FIELDS.iter().any(|def| def.takes(field))), "{cut:?}");
        let on = mode(&Limits::default().mode().expect("it fits"));
        assert!(on.fields().iter().all(|field| MODE_FIELDS.iter().any(|def| def.takes(field))), "{on:?}");
    }
}
