//! How the items of a capture are told as text: one module per type, registered by itself.
//!
//! A type is a [Told] in a module of its own, submitted there. What it cannot read it does not tell, and the timeline
//! shows the bytes.

mod arp;
mod connection;
mod ethernet;
mod frame;
mod icmp;
mod interface;
mod ipv4;
mod ipv6;
mod tcp;
mod trouble;
mod udp;
mod usb;
mod vlan;

use std::sync::Arc;
use sw_describe::{Describe, Description, FieldDef, FieldValue, Holds, ItemKind};

/// Class of an item that is as it should be.
const WELL: u8 = 0;
/// Class of an item that something is wrong with.
const WRONG: u8 = 1;

/// How the items of one type are told.
#[derive(Clone, Copy, Debug)]
struct Told {
    /// The crate that names the type.
    krate: &'static str,
    /// The path of the type in it.
    path: &'static str,
    /// What a lane of them holds.
    holds: Holds,
    /// Their fields, in the order told.
    fields: &'static [FieldDef],
    /// What each field is.
    about: &'static [(&'static str, &'static str)],
    /// Tells one from its bytes; `None` for bytes that are none.
    tell: fn(&[u8]) -> Option<Description>,
    /// Names the row of a lane that one lies in; `None` packs those that overlap into the fewest rows.
    row: Option<fn(&[u8]) -> Option<String>>,
}

impl Told {
    fn linked(self) -> Arc<dyn Describe> {
        Arc::new(self)
    }
}

impl Describe for Told {
    fn kind(&self) -> ItemKind {
        ItemKind { krate: self.krate, path: self.path }
    }

    fn describe(&self, payload: &[u8], _flags: u32, _digits: u8) -> Option<Description> {
        (self.tell)(payload)
    }

    fn holds(&self) -> Option<Holds> {
        Some(self.holds)
    }

    fn fields(&self) -> Option<&'static [FieldDef]> {
        Some(self.fields)
    }

    fn has_rows(&self) -> bool {
        self.row.is_some()
    }

    fn row_of(&self, payload: &[u8]) -> Option<String> {
        self.row.and_then(|row| row(payload))
    }

    fn about(&self, name: &str) -> Option<&str> {
        self.about.iter().find(|(field, _)| *field == name).map(|(_, about)| *about)
    }
}

/// The whole number `value` of the unit `unit`; the empty one for a plain number.
fn integer(value: u64, unit: &'static str) -> FieldValue {
    FieldValue::Integer {
        value: i64::try_from(value).unwrap_or(i64::MAX),
        unit: unit.into(),
    }
}

/// The description of `line`, `short` on a narrow item, with a row and a field for each of `fields`.
fn described((line, short, class): (String, String, u8), title: &str, fields: Vec<(&'static str, FieldValue)>) -> Description {
    let mut told = Description::new(line, short, class).titled(title.to_owned()).trouble(class == WRONG);
    for (name, value) in fields {
        match value {
            FieldValue::Integer { .. } => {
                told.measured(name, value, sw_describe::Decimals::Places(0));
            }
            value => {
                told.row(name, value.to_string());
                told.field(name, value);
            }
        }
    }
    told
}

#[cfg(test)]
mod tests {
    use sw_describe::{Describers, FieldValue};
    use sw_net_items::ITEMS_CRATE;
    use sw_net_items::{FrameNumber, UDP_PATH, Udp};
    use ww_api::prelude::SerializeShrinkWrap as _;
    use ww_si::Bytes;

    #[test]
    fn a_header_is_told_with_the_fields_its_type_declares() {
        let mut all = Describers::default();
        all.register_linked();
        let number = FrameNumber::try_new(7).expect("from 1");
        let udp = Udp {
            frame: number,
            stream: None,
            source_port: 53,
            destination_port: 5000,
            length: Bytes::new(20),
        };
        let mut buffer = [0; 64];
        let item = udp.to_ww_bytes(&mut buffer).expect("a header");
        let describer = all.of(ITEMS_CRATE, UDP_PATH).expect("told");
        let told = describer.describe(item, 0, 3).expect("a header");
        assert_eq!(told.line, "53 > 5000, 12 B");
        let declared = describer.fields().expect("declared");
        assert!(told.fields().iter().all(|field| declared.iter().any(|def| def.takes(field))), "{:?}", told.fields());
        assert!(told.fields().iter().any(|field| field.name == "frame" && field.value == super::integer(7, "")));
        assert!(!told.fields().iter().any(|field| matches!(&field.value, FieldValue::Text(text) if text.is_empty())));
        assert_eq!(describer.describe(&[], 0, 3).map(|told| told.line), None, "no bytes are no header");
    }
}
