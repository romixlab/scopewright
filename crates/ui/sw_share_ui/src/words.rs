//! What the panel says in words: times, amounts, and the line for the bottom bar.

use sw_settings::{ShareRelay, ShareSettings};
use sw_share_api::{GuestPresence, SharePhase, ShareStateOwned};
use ww_si::{Bytes, Secs};

/// `time` in its two largest units: "3 h 59 min", "2 days 4 h", "40 s".
pub(crate) fn time(time: Secs<u32>) -> String {
    let all = time.get();
    let (days, hours, minutes) = (all / 86_400, all / 3_600 % 24, all / 60 % 60);
    let of_days = match days {
        1 => "1 day".to_owned(),
        _ => format!("{days} days"),
    };
    match (days, hours, minutes) {
        (0, 0, 0) => format!("{all} s"),
        (0, 0, minutes) => format!("{minutes} min"),
        (0, hours, 0) => format!("{hours} h"),
        (0, hours, minutes) => format!("{hours} h {minutes} min"),
        (_, 0, _) => of_days,
        (_, hours, _) => format!("{of_days} {hours} h"),
    }
}

/// `len` with the unit a person reads it in: "3.4 MB".
pub(crate) fn bytes(len: Bytes<u64>) -> String {
    let len = len.get();
    let tenths = |unit: u64| format!("{}.{}", len / unit, len % unit * 10 / unit);
    match len {
        0..1_000 => format!("{len} B"),
        1_000..1_000_000 => format!("{} kB", tenths(1_000)),
        1_000_000..1_000_000_000 => format!("{} MB", tenths(1_000_000)),
        _ => format!("{} GB", tenths(1_000_000_000)),
    }
}

/// Where the two PCs meet by `settings`, and what that place sees.
pub(crate) fn relay(settings: &ShareSettings) -> String {
    let sees = "It sees the IP addresses of both PCs, their one-time keys, how much is sent and when. It cannot read what is sent.";
    match &settings.relay {
        ShareRelay::Public => format!("The two PCs find each other through a public relay of the iroh project. {sees}"),
        ShareRelay::Url(url) => format!("The two PCs find each other through the relay {}. {sees}", sw_panels::shown(url)),
        ShareRelay::Off => "No relay is used: only a PC that reaches this one directly, such as one in the same network, can look. The \
                            link holds the addresses of this PC."
            .to_owned(),
    }
}

/// The line of the bottom bar about the links.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Summary {
    /// Its words: "1 guest asks to look".
    pub text: String,
    /// Whether somebody waits for the person's answer.
    pub is_asked: bool,
}

/// What the bottom bar says of `state`; `None` while no link lives.
pub(crate) fn summary(state: &ShareStateOwned) -> Option<Summary> {
    let mut live = state.shares.iter().filter(|share| share.phase == SharePhase::Live).peekable();
    live.peek()?;
    let guests: Vec<_> = live.flat_map(|share| share.guests.iter()).collect();
    let count = |presence| guests.iter().filter(|guest| guest.presence == presence).count();
    let (asking, looking) = (count(GuestPresence::Asks), count(GuestPresence::Looks));
    let text = match (asking, looking) {
        (1, _) => "1 guest asks to look".to_owned(),
        (2.., _) => format!("{asking} guests ask to look"),
        (0, 0) => "Shared, nobody looks".to_owned(),
        (0, 1) => "Shared, 1 looks".to_owned(),
        (0, looking) => format!("Shared, {looking} look"),
    };
    Some(Summary { text, is_asked: asking > 0 })
}

#[cfg(test)]
mod tests {
    use super::{bytes, time};
    use ww_si::{Bytes, Secs};

    #[test]
    fn a_time_is_said_in_its_two_largest_units() {
        let said = [0, 59, 60, 3_600, 14_399, 86_400, 187_200].map(|secs| time(Secs::new(secs)));
        assert_eq!(said, ["0 s", "59 s", "1 min", "1 h", "3 h 59 min", "1 day", "2 days 4 h"]);
    }

    #[test]
    fn an_amount_is_said_with_its_unit() {
        let said = [999, 1_000, 3_450_000, 2_000_000_000].map(|len| bytes(Bytes::new(len)));
        assert_eq!(said, ["999 B", "1.0 kB", "3.4 MB", "2.0 GB"]);
    }
}
