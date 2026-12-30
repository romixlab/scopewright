//! Every dissector, one module each. The list below is the only place that names them.

use crate::Dissector;
use sw_decode_api::{ItemType, Port};
use sw_items::ITEMS_CRATE;
use sw_items::net::{CONNECTION_PATH, TROUBLE_PATH};

/// The track of the connections.
pub const CONNECTIONS: Port = Port::linked("connections", ItemType::linked(ITEMS_CRATE, CONNECTION_PATH));
/// The track of what is wrong with the frames.
pub const TROUBLES: Port = Port::linked("troubles", ItemType::linked(ITEMS_CRATE, TROUBLE_PATH));

/// Makes a module of each name, and lists its dissector, and of those with a track of their own, its port.
macro_rules! layers {
    (tracks: [$($tracked:ident),* $(,)?], plain: [$($plain:ident),* $(,)?] $(,)?) => {
        $(mod $tracked;)*
        $(mod $plain;)*

        /// Every dissector.
        pub static DISSECTORS: &[&Dissector] = &[$(&$tracked::DISSECTOR,)* $(&$plain::DISSECTOR,)*];

        /// The tracks a capture is dissected onto: one for each layer that has one, then [CONNECTIONS] and [TROUBLES].
        pub static TRACKS: &[Port] = &[$($tracked::PORT,)* CONNECTIONS, TROUBLES];
    };
}

layers! {
    tracks: [ethernet, vlan, arp, ipv4, ipv6, icmp, tcp, udp],
    plain: [icmpv6],
}
