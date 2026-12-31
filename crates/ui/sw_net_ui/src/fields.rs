//! The names of the fields: those a filter can take, and the filter a row of a packet's tree makes.

use std::collections::BTreeSet;
use sw_net::Filter;
use sw_net_api::{Net as _, PACKET_VALUE_MAX, PacketDetailOwned, PacketFieldKind, PacketFieldOwned, PacketRowKind, PacketRowOwned};
use sw_panels::{Api, Failed};
use ve_basics::calls::im_promise::{Promise, Spec};

/// The fields of `net.fields`, read once.
pub(crate) struct Fields {
    reading: Option<Promise<Vec<PacketFieldOwned>, Failed>>,
    known: Vec<PacketFieldOwned>,
    names: Vec<Name>,
    failed: Option<String>,
}

/// A name a filter can take.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Name {
    pub(crate) text: String,
    /// What it names.
    pub(crate) about: String,
}

impl Fields {
    /// Reads them through `api`.
    pub(crate) fn read(api: &Api) -> Self {
        let read = sw_panels::run(api, Spec::read("net.fields"), |caller| async move {
            Ok(caller.net().fields(&caller.cx()).await?.into_inner())
        });
        Self {
            reading: Some(read),
            known: Vec::new(),
            names: Vec::new(),
            failed: None,
        }
    }

    /// Takes them once they are read.
    pub(crate) fn poll(&mut self) {
        let Some(reading) = &mut self.reading else { return };
        if reading.is_waiting() {
            return;
        }
        let answer = reading.take();
        self.reading = None;
        match answer {
            Some(Ok(known)) => {
                self.names = names(&known);
                self.known = known;
            }
            Some(Err(failure)) => self.failed = Some(failure.to_string()),
            None => {}
        }
    }

    /// The names a filter can take, layer by layer.
    pub(crate) fn names(&self) -> &[Name] {
        &self.names
    }

    /// Why they could not be read.
    pub(crate) fn failed(&self) -> Option<&str> {
        self.failed.as_deref()
    }

    fn of(&self, row: &PacketRowOwned) -> Option<&PacketFieldOwned> {
        self.known.iter().find(|field| field.name.as_str() == row.name.as_str())
    }

    /// The name that the field of `row` shares with others, such as `udp.port`.
    pub(crate) fn shared(&self, row: &PacketRowOwned) -> Option<&str> {
        self.of(row).map(|field| field.shared.as_str()).filter(|shared| !shared.is_empty())
    }

    /// The filter that passes the packets with what `row` says, by the name `shared` instead of its own where one is given.
    ///
    /// # Errors
    ///
    /// Why there is none, in a sentence.
    pub(crate) fn filter_of(&self, row: &PacketRowOwned, shared: Option<&str>) -> Result<String, String> {
        let name = shared.unwrap_or(row.name.as_str());
        let filter = match row.kind {
            PacketRowKind::Layer => name.to_owned(),
            PacketRowKind::Field => {
                let field = self.of(row).ok_or_else(|| match self.failed() {
                    Some(why) => format!("the names of the fields could not be read: {why}"),
                    None => "the names of the fields are not read yet.".to_owned(),
                })?;
                compared(name, field.kind, row.value.as_str())?
            }
            _ => return Err("this row is no field. Click a row that has a name and a value.".to_owned()),
        };
        Filter::parse(&filter).map_err(|error| error.to_string())?;
        Ok(filter)
    }
}

/// The filter that holds the field `name` of kind `kind` to `value`, as a tree writes it.
fn compared(name: &str, kind: PacketFieldKind, value: &str) -> Result<String, String> {
    let value = match kind {
        PacketFieldKind::Group => return Ok(name.to_owned()),
        PacketFieldKind::Flag => u8::from(value == "yes").to_string(),
        PacketFieldKind::Bytes if value.is_empty() => return Err("the field holds no bytes here.".to_owned()),
        // three letters a byte: one more would not have fit
        PacketFieldKind::Bytes if value.len() + 3 > PACKET_VALUE_MAX => {
            return Err("the bytes are too long to be shown whole, so a filter would hold only a part of them.".to_owned());
        }
        PacketFieldKind::Bytes => value.replace(' ', ":"),
        PacketFieldKind::Text => quoted(value),
        _ => value.to_owned(),
    };
    Ok(format!("{name} == {value}"))
}

/// `text` in quotes, as a filter reads it.
fn quoted(text: &str) -> String {
    let text = text.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', "\\n");
    format!("\"{text}\"")
}

/// The names of the layers, the fields and what fields share, each once, in the order of `known`.
fn names(known: &[PacketFieldOwned]) -> Vec<Name> {
    let mut seen = BTreeSet::new();
    let mut names = Vec::new();
    let mut add = |text: &str, about: String| {
        if !text.is_empty() && seen.insert(text.to_owned()) {
            names.push(Name { text: text.to_owned(), about });
        }
    };
    for field in known {
        let (name, label) = (field.name.as_str(), field.label.as_str());
        let layer = name.split('.').next().unwrap_or_default();
        // a layer is not among the fields; its name is where theirs begin
        if Filter::parse(layer).is_ok() {
            add(layer, format!("Packets with the layer {layer}"));
        }
        add(name, format!("{label}, {}", kind_words(field.kind)));
        add(
            field.shared.as_str(),
            format!("Any field of this name, such as {label}, {}", kind_words(field.kind)),
        );
    }
    names
}

/// What a field of `kind` is compared with.
fn kind_words(kind: PacketFieldKind) -> &'static str {
    match kind {
        PacketFieldKind::Number => "a number, as 53 or 0x35",
        PacketFieldKind::Flag => "1 or 0",
        PacketFieldKind::Mac => "a MAC address, as 02:00:5e:10:00:01",
        PacketFieldKind::Ipv4 => "an address, as 192.0.2.1, or a network, as 192.0.2.0/24",
        PacketFieldKind::Ipv6 => "an address, as 2001:db8::1, or a network, as 2001:db8::/32",
        PacketFieldKind::Bytes => "bytes, as de:ad",
        PacketFieldKind::Text => "a text in quotes, as \"eth0\"",
        PacketFieldKind::Group => "a group of fields, named alone",
        _ => "of a kind this version does not know",
    }
}

/// The row of `new` that is what the row `row` of `old` is, by its kind and its name.
pub(crate) fn same_row(old: &PacketDetailOwned, row: usize, new: &PacketDetailOwned) -> Option<usize> {
    let old = old.rows.get(row).filter(|row| !row.name.is_empty())?;
    new.rows.iter().position(|row| row.kind == old.kind && row.name.as_str() == old.name.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ww_api::prelude::MaxLen;
    use ww_si::{Bytes, Index};

    fn known() -> Fields {
        let known = sw_net::fields().into_inner();
        Fields { reading: None, names: names(&known), known, failed: None }
    }

    fn row(kind: PacketRowKind, name: &str, value: &str) -> PacketRowOwned {
        PacketRowOwned {
            kind,
            depth: Index::new(1),
            name: MaxLen::new(name.to_owned()).expect("short"),
            label: MaxLen::new("A field".to_owned()).expect("short"),
            value: MaxLen::new(value.to_owned()).expect("short"),
            at: Bytes::new(0),
            length: Bytes::new(2),
        }
    }

    #[test]
    fn a_field_makes_a_filter_by_its_own_name_and_by_the_shared_one() {
        let (fields, port) = (known(), row(PacketRowKind::Field, "udp.dstport", "53"));
        assert_eq!(fields.filter_of(&port, None).as_deref(), Ok("udp.dstport == 53"));
        assert_eq!(fields.shared(&port), Some("udp.port"));
        assert_eq!(fields.filter_of(&port, fields.shared(&port)).as_deref(), Ok("udp.port == 53"));
        assert_eq!(fields.filter_of(&row(PacketRowKind::Layer, "udp", ""), None).as_deref(), Ok("udp"));
        assert!(fields.filter_of(&row(PacketRowKind::Data, "", "4 B"), None).is_err());
    }

    #[test]
    fn a_value_is_written_as_a_filter_reads_it() {
        assert_eq!(compared("tcp.flags.syn", PacketFieldKind::Flag, "yes").as_deref(), Ok("tcp.flags.syn == 1"));
        assert_eq!(compared("tcp.flags.syn", PacketFieldKind::Flag, "no").as_deref(), Ok("tcp.flags.syn == 0"));
        assert_eq!(
            compared("frame.comment", PacketFieldKind::Text, "a \"b\" \\\nnext").as_deref(),
            Ok(r#"frame.comment == "a \"b\" \\\nnext""#)
        );
        assert_eq!(
            compared("tcp.options", PacketFieldKind::Bytes, "01 a2 ff").as_deref(),
            Ok("tcp.options == 01:a2:ff")
        );
        assert_eq!(compared("ip.flags", PacketFieldKind::Group, "").as_deref(), Ok("ip.flags"));
        assert!(
            compared("tcp.options", PacketFieldKind::Bytes, &"01 ".repeat(342)[..PACKET_VALUE_MAX]).is_err(),
            "cut"
        );
    }

    #[test]
    fn layers_fields_and_shared_names_are_offered_once() {
        let names = names(&sw_net::fields());
        let named = |text: &str| names.iter().filter(|name| name.text == text).count();
        assert_eq!([named("udp"), named("udp.srcport"), named("udp.port"), named("frame")], [1; 4]);
    }
}
