//! An interface of a capture.

use super::{Told, WELL, described, integer};
use sw_describe::{Description, FieldDef, FieldValue, Holds, Linked};
use sw_net_items::{INTERFACE_PATH, ITEMS_CRATE, Interface};
use ww_api::prelude::DeserializeShrinkWrap as _;

inventory::submit!(Linked { make: || TOLD.linked() });

const TOLD: Told = Told {
    krate: ITEMS_CRATE,
    path: INTERFACE_PATH,
    holds: Holds {
        text: "interfaces",
        hover: "Each interface of the capture, at its start.",
    },
    fields: &[
        FieldDef::integer("number", ""),
        FieldDef::text("name"),
        FieldDef::text("link"),
        FieldDef::text("description"),
        FieldDef::text("comment"),
    ],
    about: &[
        ("number", "Its number, as the file counts them from 0."),
        ("name", "Its name, where the file says it."),
        ("link", "What its frames begin with."),
        ("description", "What it is, in the words of the file."),
        ("comment", "What people noted on it."),
    ],
    tell,
    row: None,
};

fn tell(payload: &[u8]) -> Option<Description> {
    let interface = Interface::from_ww_bytes(payload).ok()?;
    let name = interface.name.as_ref().map(|name| name.to_string());
    let description = interface.description.as_ref().map(|description| description.to_string());
    let comment = interface.comment.as_ref().map(|comment| comment.to_string());
    let short = name.clone().unwrap_or_else(|| format!("interface {}", interface.number));
    let parts = [
        Some(short.clone()),
        Some(interface.link.to_string()),
        description.clone(),
        comment.clone(),
    ];
    let line = parts.into_iter().flatten().collect::<Vec<_>>().join(", ").replace('\n', " ");
    let texts = [
        ("name", name),
        ("link", Some(interface.link.to_string())),
        ("description", description),
        ("comment", comment),
    ];
    let mut fields = vec![("number", integer(interface.number.into(), ""))];
    fields.extend(texts.into_iter().filter_map(|(name, text)| Some((name, FieldValue::Text(text?)))));
    Some(described((line, short, WELL), "Interface", fields))
}
