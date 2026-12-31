//! A VLAN tag.

use super::{Told, WELL, described, integer};
use sw_describe::{Description, FieldDef, FieldValue, Holds, Linked};
use sw_net_items::{ITEMS_CRATE, VLAN_PATH, Vlan};
use ww_api::prelude::DeserializeShrinkWrap as _;

/// A number below this in the place of the EtherType is the length of the frame's data.
const TYPES_FROM: u16 = 0x0600;

inventory::submit!(Linked { make: || TOLD.linked() });

const TOLD: Told = Told {
    krate: ITEMS_CRATE,
    path: VLAN_PATH,
    holds: Holds {
        text: "VLAN tags",
        hover: "Each VLAN tag of a frame; a frame may have several.",
    },
    fields: &[
        FieldDef::integer("frame", ""),
        FieldDef::integer("vlan", ""),
        FieldDef::integer("priority", ""),
        FieldDef::flag("drop eligible"),
        FieldDef::text("type"),
        FieldDef::integer("length", "B"),
    ],
    about: &[
        ("frame", "The number of the frame it is in."),
        ("vlan", "The number of the VLAN, 0 to 4095; 0 gives the frame a priority only."),
        ("priority", "The priority of the frame, 0 to 7."),
        ("drop eligible", "Whether the frame may be dropped first when there is no room."),
        ("type", "What follows the tag, by its EtherType."),
        ("length", "How long the data after the tag is, in a frame that says this in place of the type."),
    ],
    tell,
    row: None,
};

fn tell(payload: &[u8]) -> Option<Description> {
    let tag = Vlan::from_ww_bytes(payload).ok()?;
    let short = format!("VLAN {}", tag.id);
    let eligible = if tag.drop_eligible { ", drop eligible" } else { "" };
    let line = format!("{short}, priority {}{eligible}", tag.priority);
    let follows = if tag.ether_type < TYPES_FROM {
        ("length", integer(tag.ether_type.into(), "B"))
    } else {
        ("type", FieldValue::Text(format!("0x{:04x}", tag.ether_type)))
    };
    let fields = vec![
        ("frame", integer(tag.frame.get(), "")),
        ("vlan", integer(tag.id.into(), "")),
        ("priority", integer(tag.priority.into(), "")),
        ("drop eligible", FieldValue::Flag(tag.drop_eligible)),
        follows,
    ];
    Some(described((line, short, WELL), "VLAN tag", fields))
}

#[cfg(test)]
mod tests {
    use super::{TOLD, tell};
    use sw_describe::{Description, FieldValue};
    use sw_net_items::{FrameNumber, Vlan};
    use ww_api::prelude::SerializeShrinkWrap as _;

    fn told(drop_eligible: bool, ether_type: u16) -> Description {
        let frame = FrameNumber::try_new(7).expect("from 1");
        let tag = Vlan { frame, id: 5, priority: 3, drop_eligible, ether_type };
        let mut buffer = [0; 64];
        let told = tell(tag.to_ww_bytes(&mut buffer).expect("a tag")).expect("a tag");
        assert!(
            told.fields().iter().all(|field| TOLD.fields.iter().any(|def| def.takes(field))),
            "{:?}",
            told.fields()
        );
        told
    }

    #[test]
    fn a_tag_is_told_by_its_vlan_and_priority() {
        let tag = told(false, 0x0800);
        assert_eq!(tag.line, "VLAN 5, priority 3");
        let ty = FieldValue::Text("0x0800".to_owned());
        assert!(tag.fields().iter().any(|field| field.name == "type" && field.value == ty), "{:?}", tag.fields());
        assert_eq!(told(true, 0x0800).line, "VLAN 5, priority 3, drop eligible");
    }

    #[test]
    fn a_length_is_not_told_as_a_type() {
        let tag = told(false, 0x05ff);
        let length = super::integer(1535, "B");
        assert!(
            tag.fields().iter().any(|field| field.name == "length" && field.value == length),
            "{:?}",
            tag.fields()
        );
        assert!(!tag.fields().iter().any(|field| field.name == "type"), "{:?}", tag.fields());
    }
}
