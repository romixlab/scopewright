//! The edges of a pin as items of a track, told as text (GPIO-2).

use std::sync::Arc;
use sw_describe::{Describe, Description, FieldDef, Holds, ItemKind};
use ww_api::shrink_wrap::DeserializeShrinkWrapOwned as _;
use ww_gpio::IoPinEvent;

/// Class of an edge from low to high.
pub const EDGE_RISING: u8 = 0;
/// Class of an edge from high to low.
pub const EDGE_FALLING: u8 = 1;
/// Class of an event of the device's own.
pub const EDGE_CUSTOM: u8 = 2;

/// The fields of an edge.
const FIELDS: &[FieldDef] = &[FieldDef::text("level")];

/// Tells an [IoPinEvent] in shrink_wrap bytes, as a pin's track stores it.
#[derive(Clone, Copy, Debug, Default)]
pub struct EdgeDescriber;

inventory::submit!(sw_describe::Linked { make: || Arc::new(EdgeDescriber) });

impl Describe for EdgeDescriber {
    fn kind(&self) -> ItemKind {
        ItemKind { krate: "ww_gpio", path: "IoPinEvent" }
    }

    fn fields(&self) -> Option<&'static [FieldDef]> {
        Some(FIELDS)
    }

    fn holds(&self) -> Option<Holds> {
        Some(Holds {
            text: "pin edges",
            hover: "Each time the pin went high or low, at the device's own time.",
        })
    }

    fn describe(&self, payload: &[u8], _flags: u32, _digits: u8) -> Option<Description> {
        let (line, short, class, level) = match IoPinEvent::from_ww_bytes_owned(payload).ok()? {
            IoPinEvent::RisingEdge => ("goes high".to_owned(), "high".to_owned(), EDGE_RISING, Some("high")),
            IoPinEvent::FallingEdge => ("goes low".to_owned(), "low".to_owned(), EDGE_FALLING, Some("low")),
            IoPinEvent::Custom(id) => (format!("event {} of the device", id.get()), format!("event {}", id.get()), EDGE_CUSTOM, None),
        };
        let mut told = Description::new(line, short, class);
        if let Some(level) = level {
            told.row("level", level.to_owned()).mark();
            told.text("level", level.to_owned());
        }
        Some(told)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_describe::Describers;
    use ww_api::shrink_wrap::SerializeShrinkWrapOwned as _;
    use ww_gpio::Index;

    fn told(event: IoPinEvent) -> Description {
        let payload = event.to_ww_bytes_owned().expect("the event encodes");
        EdgeDescriber.describe(&payload, 0, 3).expect("an event")
    }

    #[test]
    fn an_edge_is_told_by_the_level_it_goes_to() {
        let rising = told(IoPinEvent::RisingEdge);
        assert_eq!((rising.line.as_str(), rising.short.as_str(), rising.class), ("goes high", "high", EDGE_RISING));
        let falling = told(IoPinEvent::FallingEdge);
        assert_eq!((falling.line.as_str(), falling.short.as_str(), falling.class), ("goes low", "low", EDGE_FALLING));
        let rows: Vec<_> = falling.rows().iter().map(|row| (&*row.name, row.text.as_str())).collect();
        assert_eq!(rows, [("level", "low")]);
    }

    #[test]
    fn an_event_of_the_device_keeps_its_number() {
        let custom = told(IoPinEvent::Custom(Index::new(4)));
        assert_eq!((custom.line.as_str(), custom.class), ("event 4 of the device", EDGE_CUSTOM));
    }

    #[test]
    fn an_empty_payload_is_no_edge() {
        assert!(EdgeDescriber.describe(&[], 0, 3).is_none());
    }

    #[test]
    fn the_app_finds_the_describer() {
        let mut all = Describers::default();
        all.register_linked();
        assert!(all.of("ww_gpio", "IoPinEvent").is_some());
    }

    #[test]
    fn it_declares_every_field_it_tells() {
        let told = told(IoPinEvent::RisingEdge);
        assert!(told.fields().iter().all(|field| FIELDS.iter().any(|def| def.takes(field))), "{told:?}");
    }
}
