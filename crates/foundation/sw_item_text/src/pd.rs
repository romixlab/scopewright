//! A USB PD message as text: one line and its facts, the same wherever a person or an agent reads them.

use crate::{ItemText, bytes_text};
use sw_items::pd::{
    PdAbility, PdAsked, PdBodyOwned, PdCurrent, PdDataRole, PdDirection, PdHeader, PdMessageOwned, PdPacket, PdPort, PdPowerRole,
    PdReceipt, PdRevision, PdSender, PdStep, PdSupply, PdTaken, PdTrouble, PdVendor, PdWish,
};
use ww_si::{Bytes, Rounding, prefix};

/// The ID under which the specification defines its own commands.
const PD_SVID: u16 = 0xff00;
/// The commands every vendor's ID shares, from code 1.
const COMMANDS: [&str; 6] = [
    "Discover Identity",
    "Discover SVIDs",
    "Discover Modes",
    "Enter Mode",
    "Exit Mode",
    "Attention",
];

impl ItemText for PdMessageOwned {
    /// The message with what matters most of it: `Request: takes offer 1, 5 V, with 0.50 A`.
    fn line(&self) -> String {
        let mut line = self.kind.name().to_owned();
        let said = body_text(&self.body);
        if !said.is_empty() {
            line.push_str(": ");
            line.push_str(&said);
        }
        match self.receipt {
            PdReceipt::Missing => line.push_str(" (no receipt)"),
            PdReceipt::NotSent => line.push_str(" (not sent)"),
            _ => {}
        }
        line
    }

    /// What the message's details show below its line, by name: the way it went, its sender, what it says, its bytes.
    fn facts(&self) -> Vec<(&'static str, String)> {
        let mut facts = vec![("way", way(self.direction, self.port).to_owned())];
        if let Some(packet) = self.packet {
            facts.push(("with", receiver(packet).to_owned()));
        }
        if let Some(header) = self.header {
            facts.extend(header_facts(header));
        }
        if let Some(receipt) = receipt(self.receipt) {
            facts.push(("receipt", receipt));
        }
        facts.extend(body_facts(&self.body));
        if !self.bytes.is_empty() {
            facts.push(("bytes", bytes_text(&self.bytes)));
        }
        facts
    }
}

/// The body in a few words; empty when the kind says it all.
fn body_text(body: &PdBodyOwned) -> String {
    match body {
        PdBodyOwned::Nothing => String::new(),
        PdBodyOwned::Offer { supplies, .. } | PdBodyOwned::Need { supplies, .. } => {
            let supplies: Vec<String> = supplies.iter().filter(|supply| **supply != PdSupply::Empty).map(supply_text).collect();
            supplies.join(", ")
        }
        PdBodyOwned::Take { place, offer, asked, .. } => take_text(*place, *offer, *asked),
        PdBodyOwned::Vendor { vendor, .. } => vendor_text(*vendor),
        PdBodyOwned::Objects { objects } => objects_text(objects),
        PdBodyOwned::Data { data } => Bytes::new(data.len() as u64).to_string(),
        PdBodyOwned::Part { part, size } => format!("part {} of {size}", u16::from(*part) + 1),
        PdBodyOwned::PartAsked { part } => format!("asks for part {}", u16::from(*part) + 1),
        PdBodyOwned::Unreadable { trouble } => trouble_text(*trouble).to_owned(),
        PdBodyOwned::Unknown(_) => "of a later version".to_owned(),
    }
}

/// What the body shows below the line of its message, by name.
fn body_facts(body: &PdBodyOwned) -> Vec<(&'static str, String)> {
    match body {
        PdBodyOwned::Offer { supplies, abilities } => list_facts("offer", supplies, abilities),
        PdBodyOwned::Need { supplies, abilities } => list_facts("need", supplies, abilities),
        PdBodyOwned::Take { place, offer, asked, wishes } => {
            let mut facts = vec![("takes", take_text(*place, *offer, *asked))];
            facts.extend(limit_text(*asked, wishes.contains(&PdWish::CanGiveBack)));
            facts.extend(wishes.iter().map(|wish| ("says", wish_text(*wish).to_owned())));
            facts
        }
        PdBodyOwned::Vendor { vendor, objects } => {
            let mut facts = vec![("command", vendor_text(*vendor))];
            if !objects.is_empty() {
                facts.push(("objects", objects_text(objects)));
            }
            facts
        }
        PdBodyOwned::Data { data } => vec![("data", bytes_text(data))],
        PdBodyOwned::Unreadable { trouble } => vec![("trouble", trouble_text(*trouble).to_owned())],
        _ => Vec::new(),
    }
}

fn way(direction: PdDirection, port: PdPort) -> &'static str {
    match (direction, port) {
        (PdDirection::Received, PdPort::Plug) => "heard on the plug",
        (PdDirection::Received, PdPort::Host) => "heard on the PC's connector",
        (PdDirection::Received, _) => "heard",
        (PdDirection::Sent, PdPort::Plug) => "sent on the plug",
        (PdDirection::Sent, PdPort::Host) => "sent on the PC's connector",
        (PdDirection::Sent, _) => "sent",
        (PdDirection::Unknown(_), _) => "of a later version",
    }
}

fn receiver(packet: PdPacket) -> &'static str {
    match packet {
        PdPacket::Sop => "the other port",
        PdPacket::SopPrime => "the near plug of the cable",
        PdPacket::SopDoublePrime => "the far plug of the cable",
        PdPacket::SopPrimeDebug => "the near plug of the cable, debugging",
        PdPacket::SopDoublePrimeDebug => "the far plug of the cable, debugging",
        PdPacket::Other | PdPacket::Unknown(_) => "someone this version has no name for",
    }
}

fn header_facts(header: PdHeader) -> [(&'static str, String); 3] {
    let sender = match header.sender {
        PdSender::Port { power, data } => format!("the {}, USB {}", power_text(power), data_text(data)),
        PdSender::PortToCable => "a port".to_owned(),
        PdSender::CablePlug => "a plug of the cable".to_owned(),
        PdSender::Unknown(_) => "of a later version".to_owned(),
    };
    let revision = match header.revision {
        PdRevision::R1 => "1.0",
        PdRevision::R2 => "2.0",
        PdRevision::R3 => "3.x",
        PdRevision::Reserved | PdRevision::Unknown(_) => "unknown",
    };
    [
        ("from", sender),
        ("number", header.number.to_string()),
        ("revision", revision.to_owned()),
    ]
}

fn power_text(role: PdPowerRole) -> &'static str {
    match role {
        PdPowerRole::Sink => "sink",
        PdPowerRole::Source => "source",
        PdPowerRole::Unknown(_) => "port",
    }
}

fn data_text(role: PdDataRole) -> &'static str {
    match role {
        PdDataRole::Device => "device",
        PdDataRole::Host => "host",
        PdDataRole::Unknown(_) => "role unknown",
    }
}

fn receipt(receipt: PdReceipt) -> Option<String> {
    match receipt {
        PdReceipt::NotExpected => None,
        PdReceipt::Came { after } => {
            let after = after.to_saturating::<prefix::Micro, i64>(Rounding::NearestEven);
            Some(format!("came {after} later"))
        }
        PdReceipt::Missing => Some("none came".to_owned()),
        PdReceipt::Unseen => Some("not seen, the log broke off".to_owned()),
        PdReceipt::NotSent => Some("none, the message was not sent".to_owned()),
        PdReceipt::Unknown(_) => Some("of a later version".to_owned()),
    }
}

fn supply_text(supply: &PdSupply) -> String {
    match supply {
        PdSupply::Fixed { voltage, current } => format!("{voltage:#} {current:#.2}"),
        PdSupply::Battery { lowest, highest, power } => format!("battery {lowest:#} to {highest:#} {power:#}"),
        PdSupply::Variable { lowest, highest, current } => format!("{lowest:#} to {highest:#} {current:#.2}"),
        PdSupply::Programmable { lowest, highest, current, limited } => {
            let limited = if *limited { ", less at high voltage" } else { "" };
            format!("PPS {lowest:#} to {highest:#} {current:#.2}{limited}")
        }
        PdSupply::AdjustableEpr { lowest, highest, power } => format!("AVS {lowest:#} to {highest:#} {power:#}"),
        PdSupply::AdjustableSpr { low, high } => adjustable_text(*low, *high),
        PdSupply::Empty => "none".to_owned(),
        PdSupply::Reserved { object } => format!("unknown supply {object:#010x}"),
        PdSupply::Unknown(_) => "of a later version".to_owned(),
    }
}

/// An adjustable supply of the standard range: `low` up to 15 V, `high` up to 20 V, zero when it ends at 15 V.
fn adjustable_text(low: PdCurrent, high: PdCurrent) -> String {
    if high.get() == 0 {
        format!("AVS 9 V to 15 V {low:#.2}")
    } else {
        format!("AVS 9 V to 15 V {low:#.2}, to 20 V {high:#.2}")
    }
}

/// A supply per place, then the abilities.
fn list_facts(name: &'static str, supplies: &[PdSupply], abilities: &[PdAbility]) -> Vec<(&'static str, String)> {
    let places = (1u8..).zip(supplies).filter(|(_, supply)| **supply != PdSupply::Empty);
    let mut facts: Vec<_> = places.map(|(place, supply)| (name, format!("{place}: {}", supply_text(supply)))).collect();
    facts.extend(abilities.iter().map(|ability| ("says", ability_text(*ability).to_owned())));
    facts
}

// spirit-level: allow(function-complexity) a list of names, one per ability, that the compiler keeps complete
fn ability_text(ability: PdAbility) -> &'static str {
    match ability {
        PdAbility::DualRolePower => "can give and take power",
        PdAbility::UsbSuspend => "the sink saves power in USB suspend",
        PdAbility::Unconstrained => "has power from outside",
        PdAbility::UsbData => "has USB data",
        PdAbility::DualRoleData => "can be USB host and device",
        PdAbility::LongMessages => "takes long messages in one piece",
        PdAbility::ExtendedRange => "can go above 20 V",
        PdAbility::NeedsMore => "needs more than 5 V to work fully",
        PdAbility::FastSwapDefault => "takes over the supply at once, at the USB default current",
        PdAbility::FastSwap1500 => "takes over the supply at once, at 1.5 A",
        PdAbility::FastSwap3000 => "takes over the supply at once, at 3 A",
        PdAbility::Unknown(_) => "something of a later version",
    }
}

/// `takes offer 1, 5 V, with 0.50 A`.
fn take_text(place: u8, offer: PdTaken, asked: PdAsked) -> String {
    let offer = match offer {
        PdTaken::Offer { supply: PdSupply::Fixed { voltage, .. } } => format!(", {voltage:#}"),
        PdTaken::Offer { .. } => String::new(),
        PdTaken::NotHeard => ", the offers were not heard".to_owned(),
        PdTaken::NoSuchOffer => ", which does not exist".to_owned(),
        PdTaken::Unknown(_) => ", of a later version".to_owned(),
    };
    let asked = match asked {
        PdAsked::Current { now, .. } => format!(", with {now:#.2}"),
        PdAsked::Power { now, .. } => format!(", with {now:#}"),
        PdAsked::Adjusted { voltage, current } => format!(", set to {voltage:#}, with {current:#.2}"),
        PdAsked::Unread { .. } | PdAsked::Unknown(_) => String::new(),
    };
    format!("takes offer {place}{offer}{asked}")
}

/// The other number of a request: the most the sink could use, or the least it goes down to.
fn limit_text(asked: PdAsked, gives_back: bool) -> Option<(&'static str, String)> {
    let limit = match asked {
        PdAsked::Current { limit, .. } => format!("{limit:#.2}"),
        PdAsked::Power { limit, .. } => format!("{limit:#}"),
        _ => return None,
    };
    Some((if gives_back { "can go down to" } else { "could use" }, limit))
}

fn wish_text(wish: PdWish) -> &'static str {
    match wish {
        PdWish::CanGiveBack => "goes down when the source asks",
        PdWish::Mismatch => "no offer gives all it needs",
        PdWish::UsbData => "has USB data",
        PdWish::NoUsbSuspend => "wants to keep the power in USB suspend",
        PdWish::LongMessages => "takes long messages in one piece",
        PdWish::ExtendedRange => "can go above 20 V",
        PdWish::Unknown(_) => "something of a later version",
    }
}

fn vendor_text(vendor: PdVendor) -> String {
    match vendor {
        PdVendor::Structured { svid, command, step, place } => {
            let step = match step {
                PdStep::Ask => "",
                PdStep::Ack => ", answered yes",
                PdStep::Nak => ", answered no",
                PdStep::Busy => ", answered later",
                PdStep::Unknown(_) => ", of a later version",
            };
            let known = usize::from(command).checked_sub(1).and_then(|at| COMMANDS.get(at));
            let command = known.map_or_else(|| format!("command {command}"), |name| (*name).to_owned());
            let whose = if svid == PD_SVID {
                String::new()
            } else {
                format!(" of {svid:#06x}")
            };
            let mode = if place == 0 { String::new() } else { format!(", mode {place}") };
            format!("{command}{whose}{mode}{step}")
        }
        PdVendor::Unstructured { svid, word } => format!("{svid:#06x}, {word:#06x}"),
        PdVendor::Unknown(_) => "of a later version".to_owned(),
    }
}

fn objects_text(objects: &[u32]) -> String {
    let objects: Vec<String> = objects.iter().map(|object| format!("{object:#010x}")).collect();
    objects.join(" ")
}

fn trouble_text(trouble: PdTrouble) -> &'static str {
    match trouble {
        PdTrouble::Broken => "it arrived broken",
        PdTrouble::TooShort => "too short for a message",
        PdTrouble::WrongLength => "its length is not what its header says",
        PdTrouble::ReservedRevision => "it names a revision that does not exist",
        PdTrouble::ReservedType => "it names a type that does not exist",
        PdTrouble::TooLong => "it says it is longer than a message can be",
        PdTrouble::PartMissing => "an earlier part was not heard",
        PdTrouble::Unknown(_) => "of a later version",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_items::pd::{PdKind, PdVoltage};
    use ww_api::prelude::MaxLen;
    use ww_si::Nanos;

    fn message(kind: PdKind, body: PdBodyOwned) -> PdMessageOwned {
        PdMessageOwned {
            start: Nanos::new(0),
            end: Nanos::new(0),
            port: PdPort::Plug,
            direction: PdDirection::Received,
            packet: Some(PdPacket::Sop),
            kind,
            header: None,
            receipt: PdReceipt::NotExpected,
            body,
            bytes: MaxLen::new_unchecked(Vec::new()),
        }
    }

    fn five_volts() -> PdSupply {
        PdSupply::Fixed { voltage: PdVoltage::new(5000), current: PdCurrent::new(500) }
    }

    fn request(offer: PdTaken, asked: PdAsked) -> PdMessageOwned {
        let body = PdBodyOwned::Take {
            place: 1,
            offer,
            asked,
            wishes: MaxLen::new_unchecked(vec![PdWish::Mismatch]),
        };
        message(PdKind::Request, body)
    }

    #[test]
    fn a_list_names_each_supply_with_its_place() {
        let body = PdBodyOwned::Offer {
            supplies: MaxLen::new_unchecked(vec![five_volts(), PdSupply::Empty, five_volts()]),
            abilities: MaxLen::new_unchecked(vec![PdAbility::UsbData]),
        };
        let offer = message(PdKind::SourceCapabilities, body);
        assert_eq!(offer.line(), "Source Capabilities: 5 V 0.50 A, 5 V 0.50 A");
        let facts = offer.facts();
        assert!(facts.contains(&("offer", "3: 5 V 0.50 A".to_owned())), "{facts:?}");
        assert!(facts.contains(&("says", "has USB data".to_owned())), "{facts:?}");
    }

    #[test]
    fn a_request_says_what_it_takes_and_what_it_could_use() {
        let asked = PdAsked::Current { now: PdCurrent::new(500), limit: PdCurrent::new(3000) };
        let request = request(PdTaken::Offer { supply: five_volts() }, asked);
        assert_eq!(request.line(), "Request: takes offer 1, 5 V, with 0.50 A");
        assert!(request.facts().contains(&("could use", "3.00 A".to_owned())));
    }

    #[test]
    fn an_adjustable_supply_names_20_v_only_where_it_goes_there() {
        let text = |high| supply_text(&PdSupply::AdjustableSpr { low: PdCurrent::new(3000), high: PdCurrent::new(high) });
        assert_eq!(text(0), "AVS 9 V to 15 V 3.00 A");
        assert_eq!(text(2250), "AVS 9 V to 15 V 3.00 A, to 20 V 2.25 A");
    }

    #[test]
    fn a_part_says_how_long_the_whole_is() {
        let part = message(PdKind::Status, PdBodyOwned::Part { part: 0, size: Bytes::new(30) });
        assert_eq!(part.line(), "Status: part 1 of 30 B");
        let whole = PdBodyOwned::Data { data: MaxLen::new_unchecked(vec![0; 30]) };
        assert_eq!(message(PdKind::Status, whole).line(), "Status: 30 B");
    }

    #[test]
    fn a_request_without_its_offers_says_so() {
        let request = request(PdTaken::NotHeard, PdAsked::Unread { object: 0x1700_c92c });
        assert_eq!(request.line(), "Request: takes offer 1, the offers were not heard");
    }

    #[test]
    fn a_message_without_a_receipt_says_so_in_its_line() {
        let mut accept = message(PdKind::Accept, PdBodyOwned::Nothing);
        assert_eq!(accept.line(), "Accept");
        accept.receipt = PdReceipt::Missing;
        assert_eq!(accept.line(), "Accept (no receipt)");
    }

    #[test]
    fn a_standard_command_goes_by_its_name() {
        let vendor = PdVendor::Structured { svid: PD_SVID, command: 1, step: PdStep::Ack, place: 0 };
        assert_eq!(vendor_text(vendor), "Discover Identity, answered yes");
    }
}
