//! What is wrong with a frame.

use super::{Told, WRONG, described, integer};
use sw_describe::{Description, FieldDef, FieldValue, Holds, Linked};
use sw_net_items::{ITEMS_CRATE, TROUBLE_PATH, Trouble};
use ww_api::prelude::DeserializeShrinkWrap as _;

inventory::submit!(Linked { make: || TOLD.linked() });

const TOLD: Told = Told {
    krate: ITEMS_CRATE,
    path: TROUBLE_PATH,
    holds: Holds {
        text: "damaged packets",
        hover: "What is wrong with a frame: cut, too short, a wrong length or checksum.",
    },
    fields: &[
        FieldDef::integer("frame", ""),
        FieldDef::text("layer"),
        FieldDef::text("trouble"),
        FieldDef::integer("at", "B"),
    ],
    about: &[
        ("frame", "The number of the frame."),
        ("layer", "The layer it is in, by its name in filters."),
        ("trouble", "What is wrong."),
        ("at", "Where in the frame, from its first byte."),
    ],
    tell,
    row: None,
};

fn tell(payload: &[u8]) -> Option<Description> {
    let trouble = Trouble::from_ww_bytes(payload).ok()?;
    let line = format!("frame {}, {}: {}", trouble.frame.get(), *trouble.layer, trouble.kind);
    let fields = vec![
        ("frame", integer(trouble.frame.get(), "")),
        ("layer", FieldValue::Text((*trouble.layer).to_owned())),
        ("trouble", FieldValue::Text(trouble.kind.to_string())),
        ("at", integer(trouble.at.get().into(), "B")),
    ];
    Some(described((line, (*trouble.layer).to_owned(), WRONG), "Damaged packet", fields))
}
