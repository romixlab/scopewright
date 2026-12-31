//! An ICMP message, of either version of IP.

use super::{Told, WELL, described, integer};
use sw_describe::{Description, FieldDef, FieldValue, Holds, Linked};
use sw_net_items::{ICMP_PATH, ITEMS_CRATE, Icmp, IpVersion};
use ww_api::prelude::DeserializeShrinkWrap as _;

inventory::submit!(Linked { make: || TOLD.linked() });

const TOLD: Told = Told {
    krate: ITEMS_CRATE,
    path: ICMP_PATH,
    holds: Holds {
        text: "ICMP messages",
        hover: "The ICMP messages of IPv4 and IPv6: echoes, their replies and errors.",
    },
    fields: &[
        FieldDef::integer("frame", ""),
        FieldDef::text("protocol"),
        FieldDef::text("message"),
        FieldDef::integer("type", ""),
        FieldDef::integer("code", ""),
        FieldDef::integer("id", ""),
        FieldDef::integer("sequence", ""),
    ],
    about: &[
        ("frame", "The number of the frame it is in."),
        ("protocol", "ICMP for IPv4, ICMPv6 for IPv6: their types and codes differ."),
        ("message", "What it is, by its type."),
        ("type", "The number of what it is."),
        ("code", "The number of what it is more closely, such as why a destination is unreachable."),
        ("id", "The number of who asks, the same in an echo request and its reply."),
        ("sequence", "The number of the echo request, the same in its reply."),
    ],
    tell,
    row: None,
};

fn tell(payload: &[u8]) -> Option<Description> {
    let message = Icmp::from_ww_bytes(payload).ok()?;
    let protocol = match message.version {
        IpVersion::V4 => "ICMP",
        IpVersion::V6 => "ICMPv6",
        IpVersion::Unknown(_) => "ICMP of another version",
    };
    let name = name(message.version, message.message_type);
    let what = name.map_or_else(|| format!("type {}", message.message_type), str::to_owned);
    let line = match message.echo {
        Some(echo) => format!("{what}, id {}, sequence {}", echo.id, echo.sequence),
        None => format!("{what}, code {}", message.code),
    };
    let mut fields = vec![
        ("frame", integer(message.frame.get(), "")),
        ("protocol", FieldValue::Text(protocol.to_owned())),
    ];
    fields.extend(name.map(|name| ("message", FieldValue::Text(name.to_owned()))));
    fields.push(("type", integer(message.message_type.into(), "")));
    fields.push(("code", integer(message.code.into(), "")));
    if let Some(echo) = message.echo {
        fields.push(("id", integer(echo.id.into(), "")));
        fields.push(("sequence", integer(echo.sequence.into(), "")));
    }
    Some(described((line, protocol.to_owned(), WELL), "ICMP message", fields))
}

/// What a message of type `message_type` is, by RFC 792 and RFC 4443; `None` for a type of another standard.
fn name(version: IpVersion, message_type: u8) -> Option<&'static str> {
    let names: &[(u8, &str)] = match version {
        IpVersion::V4 => &[
            (0, "echo reply"),
            (3, "destination unreachable"),
            (4, "source quench"),
            (5, "redirect"),
            (8, "echo request"),
            (11, "time exceeded"),
            (12, "parameter problem"),
            (13, "timestamp request"),
            (14, "timestamp reply"),
            (15, "information request"),
            (16, "information reply"),
        ],
        IpVersion::V6 => &[
            (1, "destination unreachable"),
            (2, "packet too big"),
            (3, "time exceeded"),
            (4, "parameter problem"),
            (128, "echo request"),
            (129, "echo reply"),
        ],
        IpVersion::Unknown(_) => &[],
    };
    names.iter().find(|(number, _)| *number == message_type).map(|(_, name)| *name)
}

#[cfg(test)]
mod tests {
    use super::{TOLD, tell};
    use sw_net_items::{FrameNumber, Icmp, IcmpEcho, IpVersion};
    use ww_api::prelude::SerializeShrinkWrap as _;

    /// The line of a message, whose fields must be those declared.
    fn line(version: IpVersion, (message_type, code): (u8, u8), echo: Option<IcmpEcho>) -> String {
        let frame = FrameNumber::try_new(7).expect("from 1");
        let message = Icmp { frame, version, message_type, code, echo };
        let mut buffer = [0; 64];
        let told = tell(message.to_ww_bytes(&mut buffer).expect("a message")).expect("told");
        assert!(
            told.fields().iter().all(|field| TOLD.fields.iter().any(|def| def.takes(field))),
            "{:?}",
            told.fields()
        );
        assert_eq!(told.fields().iter().any(|field| field.name == "sequence"), echo.is_some());
        told.line
    }

    #[test]
    fn a_message_is_named_by_the_types_of_its_version() {
        let echo = Some(IcmpEcho { id: 258, sequence: 5 });
        assert_eq!(line(IpVersion::V4, (8, 0), echo), "echo request, id 258, sequence 5");
        assert_eq!(line(IpVersion::V6, (129, 0), echo), "echo reply, id 258, sequence 5");
        assert_eq!(line(IpVersion::V4, (3, 1), None), "destination unreachable, code 1");
        assert_eq!(line(IpVersion::V6, (3, 1), None), "time exceeded, code 1");
        assert_eq!(line(IpVersion::V6, (200, 2), None), "type 200, code 2");
    }
}
