//! How one dongle stands, in a word and with its reason.

use super::Presence;
use portwright_api::{GuardTrip, VbusState};
use serde::{Deserialize, Serialize};
use sw_portwright::power::{HELD, Power, trip_reason, trip_word};
use sw_tree::live::Link;
use ww_si::prefix::Milli;
use ww_si::units::Ampere as AmpereUnit;
use ww_si::{Ampere, Fixed};

/// From this current on a device counts as drawing: below it the meter shows its own offset.
const DRAWING_FROM: Fixed<AmpereUnit, Milli, i32> = Fixed::new(1);

/// How a dongle stands: what its tile says before any number.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Standing {
    /// Found, but this session has not connected it.
    Unconnected,
    /// Another program has it: its name, where the hub says one.
    Busy(Option<String>),
    /// Connected, its first values are on their way.
    Reading,
    /// It answers, and its plug is as it was switched.
    Live,
    /// Its guard cut the plug.
    Tripped(GuardTrip),
    /// The plug's switch went off on its own.
    Fault,
    /// Its firmware is too old for this app.
    Old,
    /// It could not be followed, with the reason.
    Failed(String),
    /// It left.
    Gone,
}

impl Standing {
    /// How a dongle stands that the session has as `presence` and the farm follows as `link`. `is_old` says that it
    /// answers no introspection.
    pub fn of(presence: &Presence, (link, is_old): (&Link, bool), power: &Power) -> Self {
        match presence {
            Presence::Gone(_) => return Self::Gone,
            Presence::Found => return Self::Unconnected,
            Presence::Busy(holder) => return Self::Busy(holder.clone()),
            Presence::Open if is_old => return Self::Old,
            Presence::Open => {}
        }
        match (link, power.vbus) {
            (Link::Reading | Link::Absent, _) => Self::Reading,
            (Link::Away, _) => Self::Gone,
            (Link::Failed(why), _) => Self::Failed(why.clone()),
            (Link::Live, Some(VbusState::Tripped(trip))) => Self::Tripped(trip),
            (Link::Live, Some(VbusState::Fault)) => Self::Fault,
            (Link::Live, _) => Self::Live,
        }
    }

    /// The word on the tile; empty for one that is just live.
    pub fn word(&self) -> &'static str {
        match self {
            Self::Unconnected => "not connected",
            Self::Busy(_) => "in use",
            Self::Reading => "reading",
            Self::Live => "",
            Self::Tripped(trip) => trip_word(*trip),
            Self::Fault => "fault",
            Self::Old => "old",
            Self::Failed(_) => "failed",
            Self::Gone => "gone",
        }
    }

    /// Why it stands so and what that means, in a sentence; empty for one that is just live.
    pub fn reason(&self) -> String {
        match self {
            Self::Unconnected => "This session has not connected it.".to_owned(),
            Self::Busy(Some(holder)) => format!("{holder} has it open."),
            Self::Busy(None) => "Another program has it open.".to_owned(),
            Self::Reading => "Its first values are on their way.".to_owned(),
            Self::Live => String::new(),
            Self::Tripped(trip) => trip_reason(*trip).to_owned(),
            Self::Fault => "The plug's switch went off on its own.".to_owned(),
            Self::Old => "This firmware is too old for this app and answers none of its requests.".to_owned(),
            Self::Failed(why) => why.clone(),
            Self::Gone => "It is not connected: these are its last values.".to_owned(),
        }
    }

    /// Whether it answers now, also with its plug cut.
    pub fn is_answering(&self) -> bool {
        matches!(self, Self::Live | Self::Tripped(_) | Self::Fault)
    }

    /// Whether its plug was cut by other than a person.
    pub fn is_cut(&self) -> bool {
        matches!(self, Self::Tripped(_) | Self::Fault)
    }

    /// Whether it needs a person's look: the tile's ground is red for all of these but an old firmware.
    pub fn is_trouble(&self) -> bool {
        self.is_cut() || matches!(self, Self::Old | Self::Failed(_) | Self::Gone)
    }

    /// Why the plug's switch of this dongle takes no click; `None` when it takes one. `missing` is the reason the
    /// firmware does not serve the switch.
    pub fn holds_switch(&self, power: &Power, missing: Option<&str>) -> Option<String> {
        if !self.is_answering() {
            return Some(self.reason());
        }
        if let Some(why) = missing {
            return Some(format!("Plug VBUS cannot be switched: {why}."));
        }
        if power.is_held() {
            return Some(HELD.to_owned());
        }
        if power.vbus.is_none() || power.mode.is_none() {
            return Some("Not read from the device yet.".to_owned());
        }
        None
    }
}

/// Which tiles show.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Filter {
    /// Every dongle.
    #[default]
    All,
    /// Those whose device draws current.
    Drawing,
    /// Tripped, gone, failed, or with an old firmware.
    Trouble,
}

impl Filter {
    /// Whether a dongle shows that stands so; `is_behind` says that a newer firmware is there.
    pub fn passes(self, standing: &Standing, power: &Power, is_behind: bool) -> bool {
        match self {
            Self::All => true,
            Self::Drawing => {
                let current = power.meter.reading.as_ref().map(|reading| reading.current.to_f64());
                standing.is_answering() && current.is_some_and(|current| current >= Ampere::from(DRAWING_FROM).to_f64())
            }
            Self::Trouble => standing.is_trouble() || is_behind,
        }
    }
}
