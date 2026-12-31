//! What can be captured, and why something can't.

use crate::{Traffic, cut};
use sw_api_types::SessionId;
use sw_os_traffic::{Found, Link, State, Way, why_none};
use sw_traffic_api::{TRAFFIC_LISTED_MAX, TRAFFIC_PROGRAMS_MAX, TrafficProgramOwned, TrafficSourceOwned, TrafficSourcesOwned, TrafficWay};
use ww_api::prelude::MaxLen;

impl Traffic {
    /// What this PC can capture, for `session`, with the `programs` in use that make packets of it. It opens nothing.
    pub fn sources(&self, session: SessionId, mut programs: Vec<TrafficProgramOwned>) -> TrafficSourcesOwned {
        let pc = self.pc();
        let (way, mut found) = (pc.way(), pc.sources());
        let left_out = found.len().saturating_sub(TRAFFIC_LISTED_MAX);
        found.truncate(TRAFFIC_LISTED_MAX);
        programs.truncate(TRAFFIC_PROGRAMS_MAX);
        let note = match (found.is_empty(), left_out) {
            (true, _) => Some(why_none().unwrap_or("This PC has no network card and no USB bus.").to_owned()),
            (false, 0) => None,
            (false, more) => Some(format!("This PC has {more} sources more than the list takes.")),
        };
        TrafficSourcesOwned {
            way: told_way(way),
            about: cut(way.about()),
            sources: MaxLen::new(found.iter().map(|found| told(found, way)).collect()).expect("no more than the limit"),
            note: note.map(|note| cut(&note)),
            programs: MaxLen::new(programs).expect("no more than the limit"),
            running: self.running(session),
            ended: self.ended(session).map(|why| cut(&why)),
        }
    }
}

const fn told_way(way: Way) -> TrafficWay {
    match way {
        Way::Asks => TrafficWay::Asks,
        Way::Group => TrafficWay::Group,
        Way::NotInGroup => TrafficWay::NotInGroup,
        Way::None => TrafficWay::NotInstalled,
    }
}

fn told(found: &Found, way: Way) -> TrafficSourceOwned {
    TrafficSourceOwned {
        id: cut(&found.source.id()),
        name: cut(&found.name),
        about: cut(&found.about),
        link: found.link.map(|link| cut(&link_name(link))),
        is_up: found.state == State::Up,
        refused: refused(found, way).map(|why| cut(why)),
    }
}

/// Why `found` can't be captured where captures get their rights by `way`, and what to do.
pub(crate) fn refused(found: &Found, way: Way) -> Option<&'static str> {
    match (found.state, found.link) {
        (State::Missing { why }, _) => Some(why),
        (_, None) => Some("Its packets begin in a way that Scopewright does not read."),
        _ => matches!(way, Way::None | Way::NotInGroup).then(|| way.about()),
    }
}

/// What packets with the link type `link` are called.
fn link_name(link: Link) -> String {
    let name = match link {
        Link::ETHERNET => "Ethernet",
        Link::RAW => "IP",
        Link::RADIOTAP => "Wi-Fi",
        Link::USB_LINUX => "USB",
        Link::CAN_SOCKETCAN => "CAN",
        Link(other) => return format!("link type {other}"),
    };
    name.to_owned()
}
