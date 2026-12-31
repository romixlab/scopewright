//! How far what is drawn of an input is behind its device (REC-26): one number in its row, the parts on hover, a warning
//! once it grows, and the button that records it as a track.

use crate::drawn::{BUSY, Drawn, STOPS};
use crate::model::{self, Ask, Key};
use egui::{Context, Ui};
use std::collections::BTreeMap;
use sw_api::Caller;
use sw_api::sw_api_types::SourceRefOwned;
use sw_api::sw_session_api::{DelaySpread, SourceDelayOwned, SourceInfoOwned};
use sw_capture::delay::track_name;
use sw_panels::{Api, Changes, Failed};
use ve_basics::calls::Feed;
use ve_basics::calls::im_promise::Spec;
use ve_theme::icons::ph;
use ve_theme::{ActionButton, Tip, Tone, UiExt as _};
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;
use ww_si::{Micros, Millis};

/// What the number is.
const TITLE: &str = "Behind the device";
/// What a part of the delay says that nobody can tell.
const NOT_KNOWN: &str = "not known";
/// The button that records the delay.
const RECORD: &str = "Record this";
/// The button that ends that.
const STOP: &str = "Stop this track";
/// Why the delay of an input that does not record is not recorded.
const NOT_RECORDED: &str = "The input itself does not record: start it first";

/// How often the panel reads the delays while an input has one or records.
const EVERY: Millis<u32> = Millis::new(1_000);
/// How often it looks for the first one otherwise: no change tells that another panel begins to show an input live.
const IDLE_EVERY: Millis<u32> = Millis::new(5_000);

/// Microseconds in a tenth of a millisecond.
const TENTH: u32 = 100;
/// Microseconds in a millisecond.
const MILLI: u32 = 1_000;
/// Microseconds in a hundredth of a second.
const HUNDREDTH: u32 = 10_000;
/// Microseconds in a second.
const SECOND: u32 = 1_000_000;

/// The delays as the session told them last, and the calls that read them.
pub(crate) struct Delays {
    api: Api,
    feed: Feed<Vec<SourceDelayOwned>, Failed, Changes>,
    told: BTreeMap<Key, SourceDelayOwned>,
    /// Why the last read failed; `None` once one succeeds.
    pub(crate) unread: Option<String>,
}

impl Delays {
    /// Those of the session of `api`.
    pub(crate) fn new(api: Api) -> Self {
        Self {
            feed: sw_panels::following(api.clone(), model::shows),
            api,
            told: BTreeMap::new(),
            unread: None,
        }
    }

    /// Reads them again and again while the panel is drawn, oftener while the session `records`; never blocks.
    pub(crate) fn poll(&mut self, ctx: &Context, records: bool) {
        let api = &self.api;
        for told in self.feed.poll(ctx, || sw_panels::run(api, Spec::read("record.delays"), read)).into_iter().flatten() {
            self.told = told.into_iter().map(|delay| (Key::of(&delay.source), delay)).collect();
            self.unread = None;
        }
        if let Some(why) = sw_panels::failed_read(&mut self.feed, ctx, IDLE_EVERY) {
            // an old number would read as the one now
            self.told.clear();
            self.unread = Some(format!("How far the inputs are behind could not be read: {why}"));
            return;
        }
        let every = if records || !self.told.is_empty() { EVERY } else { IDLE_EVERY };
        self.feed.read_within(ctx, every.into());
    }

    fn of(&self, input: &SourceRefOwned) -> Option<&SourceDelayOwned> {
        self.told.get(&Key::of(input))
    }
}

/// The delays the session tells; none from a session that does not measure them.
async fn read(api: Caller) -> Result<Vec<SourceDelayOwned>, Failed> {
    match api.session().sources().delays(&api.cx()).await {
        Ok(delays) => Ok(delays.into_inner()),
        Err(CallError::Unavailable(_)) => Ok(Vec::new()),
        Err(error) => Err(error.into()),
    }
}

/// Draws how far `source` is behind and the button that records it; nothing while nobody can tell and nothing records it.
pub(crate) fn delay(ui: &mut Ui, drawn: &Drawn<'_>, source: &SourceInfoOwned) -> Option<Ask> {
    let track = track_of(&source.source)?;
    let is_recorded = drawn.shown.delay_tracks.contains(&Key::of(&track));
    let delay = drawn.delays.of(&source.source);
    if delay.is_none() && !is_recorded {
        return None;
    }
    if let Some(delay) = delay.filter(|delay| delay.grows) {
        ve_theme::props::notice(ui, Tone::Warn, growing(delay));
    }
    ui.horizontal_wrapped(|ui| {
        let text = delay.map_or_else(|| format!("behind: {NOT_KNOWN}"), behind);
        let about = delay.map_or_else(|| "Nothing came from the input lately.".to_owned(), parts);
        Tip::new(TITLE).text(about).show(ui.muted_label(text));
        let name = source.name.as_str();
        if is_recorded {
            let tip = "Stops the track of how far the input is behind. The input goes on.";
            let button = ActionButton::icon(format!("{} {STOP}", ph::STOP), format!("Stop the delay of {name}"), tip);
            let button = button.disabled_because(drawn.stopping.then_some(STOPS));
            return ui.add(button).clicked().then(|| Ask::Stop(Some(vec![track])));
        }
        let tip = "Records how far the input is behind as a track of its own, until the input stops.";
        let button = ActionButton::icon(format!("{} {RECORD}", ph::RECORD), format!("Record the delay of {name}"), tip);
        let off = if drawn.shown.records(&source.source) {
            drawn.busy.then_some(BUSY)
        } else {
            Some(NOT_RECORDED)
        };
        ui.add(button.disabled_because(off)).clicked().then(|| Ask::Record(vec![track]))
    })
    .inner
}

/// The source that records the delay of `input`; `None` for one whose name leaves no room.
fn track_of(input: &SourceRefOwned) -> Option<SourceRefOwned> {
    let path = MaxLen::new(track_name(input.path.as_str())).ok()?;
    Some(SourceRefOwned { role: input.role.clone(), path })
}

/// The one number: "12 ms behind", with "at least" where a part of it is not known.
fn behind(delay: &SourceDelayOwned) -> String {
    let is_whole = delay.to_pc.is_some() && delay.to_frame.is_some();
    let least = if is_whole { "" } else { "at least " };
    format!("{least}{} behind", time(delay.behind.median))
}

/// The warning of a delay that grows.
fn growing(delay: &SourceDelayOwned) -> String {
    format!("Falling behind: {} now and growing. The PC does not keep up.", time(delay.behind.most))
}

/// The parts of `delay`, one on each line.
fn parts(delay: &SourceDelayOwned) -> String {
    let error = delay.clock_error.map(|error| format!(", known to ± {}", time(error))).unwrap_or_default();
    let to_pc = delay.to_pc.map_or_else(|| NOT_KNOWN.to_owned(), |part| format!("{}{error}", spread(part)));
    let to_frame = delay.to_frame.map_or_else(|| "not drawn now".to_owned(), spread);
    format!(
        "Over the last 10 s: half took no longer than the first time, 95 % no longer than the second.\n\
         Together: {}\nDevice to PC: {to_pc}\nPC to store: {}\nStore to the first frame with it: {to_frame}",
        spread(delay.behind),
        spread(delay.to_store),
    )
}

/// The median and the 95 %: "4.0 ms, 6.2 ms".
fn spread(part: DelaySpread) -> String {
    format!("{}, {}", time(part.median), time(part.most))
}

/// `time` in the unit that fits it: "0.4 ms", "12 ms", "1.50 s".
fn time(time: Micros<u32>) -> String {
    match time.get() {
        ..TENTH => "under 0.1 ms".to_owned(),
        short @ ..HUNDREDTH => format!("{}.{} ms", short / MILLI, short % MILLI / TENTH),
        middle @ ..SECOND => format!("{} ms", middle / MILLI),
        long => format!("{}.{:02} s", long / SECOND, long % SECOND / HUNDREDTH),
    }
}

#[cfg(test)]
mod tests {
    use super::{behind, growing, parts, time, track_of};
    use sw_api::sw_api_types::{RoleOwned, SourceRefOwned};
    use sw_api::sw_session_api::{DelaySpread, SourceDelayOwned};
    use ww_api::prelude::MaxLen;
    use ww_si::Micros;

    fn source(path: &str) -> SourceRefOwned {
        SourceRefOwned {
            role: RoleOwned(MaxLen::new("pw0".to_owned()).expect("a short role")),
            path: MaxLen::new(path.to_owned()).expect("a path that fits"),
        }
    }

    fn spread(median: u32, most: u32) -> DelaySpread {
        DelaySpread { median: Micros::new(median), most: Micros::new(most) }
    }

    fn delay() -> SourceDelayOwned {
        SourceDelayOwned {
            source: source("plug.current"),
            behind: spread(12_300, 21_000),
            to_pc: Some(spread(4_000, 6_200)),
            clock_error: Some(Micros::new(400)),
            to_store: spread(50, 300),
            to_frame: Some(spread(8_300, 16_000)),
            grows: false,
            track: None,
        }
    }

    #[test]
    fn one_number_says_how_far_and_hover_has_the_parts() {
        let delay = delay();
        assert_eq!(behind(&delay), "12 ms behind");
        let parts = parts(&delay);
        let lines: Vec<&str> = parts.lines().skip(1).collect();
        assert_eq!(
            lines,
            [
                "Together: 12 ms, 21 ms",
                "Device to PC: 4.0 ms, 6.2 ms, known to ± 0.4 ms",
                "PC to store: under 0.1 ms, 0.3 ms",
                "Store to the first frame with it: 8.3 ms, 16 ms",
            ]
        );
    }

    #[test]
    fn a_part_that_is_not_known_makes_it_the_least() {
        let unknown = SourceDelayOwned { to_pc: None, clock_error: None, ..delay() };
        assert_eq!(behind(&unknown), "at least 12 ms behind");
        assert!(parts(&unknown).contains("Device to PC: not known\n"), "{}", parts(&unknown));
        let hidden = SourceDelayOwned { to_frame: None, ..delay() };
        assert_eq!(behind(&hidden), "at least 12 ms behind");
        assert!(parts(&hidden).ends_with("not drawn now"), "{}", parts(&hidden));
    }

    #[test]
    fn a_delay_that_grows_warns() {
        let text = growing(&delay());
        assert_eq!(text, "Falling behind: 21 ms now and growing. The PC does not keep up.");
    }

    #[test]
    fn a_time_reads_in_the_unit_that_fits_it() {
        let read = [99, 100, 9_990, 10_000, 999_999, 1_500_000].map(|micros| time(Micros::new(micros)));
        assert_eq!(read, ["under 0.1 ms", "0.1 ms", "9.9 ms", "10 ms", "999 ms", "1.50 s"]);
    }

    #[test]
    fn a_name_without_room_has_no_track() {
        assert!(track_of(&source("plug.current")).is_some());
        assert!(track_of(&source(&"x".repeat(128))).is_none());
    }
}
