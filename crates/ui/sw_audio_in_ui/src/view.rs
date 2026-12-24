//! What the parts of a sound card draw from, all of it read over the card's API, and what the person asks for in them.

use crate::system::Page;
use eventfull_audio_in::{Format, Period, SetupOwned};
use sw_audio_in::meter::Bars;
use sw_audio_in::place::Place;
use sw_audio_in::{Act, Card, Reach, Readings};

/// Everything the panel shows of the card of one role.
#[derive(Debug, Clone, Default)]
pub struct View {
    /// The role the card is bound to.
    pub role: String,
    /// The card as last read; `None` before the first read, why where it failed.
    pub reached: Option<Result<Reach, String>>,
    /// The card as last seen connected: what a role without its device waits for, its settings kept.
    pub seen: Option<Card>,
    /// The PC's endpoints and the one the role is bound to; `None` before the first read, why where it failed.
    pub place: Option<Result<Place, String>>,
    /// Its levels, counters and clock as last read: live while it records, the last recording's after.
    pub readings: Option<Readings>,
    /// The level bars as they move while it records; `None` draws them at the levels of the readings.
    pub bars: Option<Bars>,
    /// How long a probe asked of it has run, in seconds; `None` while none runs.
    pub probing: Option<f64>,
    /// The request that waits for its answer, by name; `None` while none waits.
    pub waiting: Option<&'static str>,
    /// What the last request came to: done, or why it failed.
    pub last: Option<Result<String, String>>,
}

impl View {
    /// The card when it is connected.
    pub fn card(&self) -> Option<&Card> {
        match &self.reached {
            Some(Ok(Reach::Up(card))) => Some(card),
            _ => None,
        }
    }

    /// Why the hub lists no sound card of this PC; `None` while it lists them or its list is not read.
    pub(crate) fn unlisted(&self) -> Option<&str> {
        self.place.as_ref()?.as_ref().ok()?.unlisted.as_deref()
    }
}

/// The recording settings as the person edits them: they follow the card until edited, and go back as calls.
#[derive(Debug, Clone, PartialEq)]
pub struct Form {
    /// The format a recording asks for.
    pub format: Option<Format>,
    /// The period it asks for.
    pub period: Period,
    /// The period typed for [`Period::Asked`], in milliseconds.
    pub asked: f64,
    /// How the person set up each input on the hardware.
    pub setup: SetupOwned,
    /// Whether a field is being edited: a read of the card then leaves the form as it is.
    pub editing: bool,
}

impl Default for Form {
    fn default() -> Self {
        Self {
            format: None,
            period: Period::Default,
            asked: 0.0,
            setup: SetupOwned::default(),
            editing: false,
        }
    }
}

impl Form {
    /// The form as the card `card` keeps its settings.
    pub fn of(card: &Card) -> Self {
        let asked = match card.period {
            Period::Asked { period } => period.get() as f64 / 1e6,
            Period::Default | Period::Minimum | Period::Unknown(_) => card.probe.periods.default.get() as f64 / 1e6,
        };
        Self {
            format: card.format,
            period: card.period,
            asked,
            setup: card.setup.clone(),
            editing: false,
        }
    }
}

/// What the person asked for in a frame.
#[derive(Debug, Clone, PartialEq)]
pub enum Asked {
    /// A call to the card.
    Act(Act),
    /// A settings page of the system.
    Open(Page),
}
