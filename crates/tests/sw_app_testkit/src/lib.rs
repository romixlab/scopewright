//! The app's command API on a socket in a folder of its own, without a window, for the tests of programs that connect to it
//! (SCR-3).
//!
//! [App::start] is the server the app runs, over a session of its own; [App::tracks] reads back what a program put on the
//! timeline.

use futures_lite::StreamExt as _;
use futures_lite::future::block_on;
use std::path::Path;
use std::sync::Arc;
use sw_actors::{Actors, Connection, Settings};
use sw_api::Scopewright as _;
use sw_api::sw_api_types::{ActorMatch, Decision, DeviceMatchOwned, Effects, RuleOwned, SessionTime, TimeRange, TrackRef};
use sw_api::sw_capture_api::{
    BlockTimesOwned, Capture as _, Detail, ITEMS_PAGE_MAX, ItemFilterOwned, ItemQueryOwned, SamplesSpec, TRACKS_PAGE_MAX, TrackFilterOwned,
    TrackInfoOwned, TrackKind,
};
use sw_commands::Commands;
use sw_mcp::McpFace;
use sw_serve::{McpHost, Net, Outside};
use sw_session_host::{Clock as _, SystemClock, Threads};
use sw_settings::McpSettings;
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;
use ww_si::Nanos;

/// A failed step of the testkit.
pub type Failed = Box<dyn core::error::Error + Send + Sync>;

/// A running app without a window.
pub struct App {
    commands: Commands,
    host: McpHost,
}

/// A track as the timeline has it.
#[derive(Clone, Debug, PartialEq)]
pub struct Shown {
    /// Its name.
    pub name: String,
    /// How its items lie in time.
    pub kind: TrackKind,
    /// The unit of its numbers; empty for none.
    pub unit: String,
    /// When each item lies and its line; none for a series.
    pub items: Vec<(Nanos<i64>, String)>,
    /// When each number of its first channel lies, and the number; none for a track of texts.
    pub numbers: Vec<(Nanos<i64>, f64)>,
}

impl App {
    /// Starts one that listens in `dir`, with an empty session.
    ///
    /// # Errors
    ///
    /// When the session or its socket cannot be made.
    pub fn start(dir: &Path) -> Result<Self, Failed> {
        let clock = Arc::new(SystemClock::new());
        let actors = Actors::new("person", Settings::default(), clock.now()).map_err(|error| format!("no person: {error:?}"))?;
        let commands = Commands::new(Arc::new(actors), clock, Arc::new(Threads), [7; 16]);
        // no worker lies beside a test
        commands.use_importer(sw_data::import::Importer::in_place());
        let outside = Outside { net: Net::Loopback, port: 0 };
        let host = McpHost::start(McpFace::new(&commands, McpSettings::default()), dir, outside)?;
        Ok(Self { commands, host })
    }

    /// Ends it: every connection is over once this returns.
    pub fn close(self) {
        self.host.close();
    }

    /// The time on its session's clock.
    pub fn now(&self) -> SessionTime {
        self.commands.now()
    }

    /// The names of everybody in the session, the person first.
    pub fn actors(&self) -> Vec<String> {
        self.commands.actors().list().iter().map(|actor| actor.name.to_string()).collect()
    }

    /// Asks the person before every edit from now on. Nobody answers, so an edit waits.
    ///
    /// # Errors
    ///
    /// When the policy is refused.
    pub fn ask_for_edits(&self) -> Result<(), Failed> {
        let mut policy = self.commands.actors().policy();
        let rule = RuleOwned {
            actor: ActorMatch::Any,
            device: DeviceMatchOwned::Any,
            effects: Effects::EDIT,
            decision: Decision::Ask,
        };
        let rules = core::iter::once(rule).chain(policy.rules.iter().cloned()).collect();
        policy.rules = MaxLen::new(rules).map_err(|error| format!("too many rules: {error:?}"))?;
        let set = self.commands.actors().set_policy(Connection::LOCAL, policy);
        set.map_err(|error| format!("the policy is refused: {error:?}").into())
    }

    /// Every track of the session.
    ///
    /// # Errors
    ///
    /// When one cannot be read.
    pub fn tracks(&self) -> Result<Vec<Shown>, Failed> {
        block_on(async {
            let served = self.commands.clone().served();
            let filter = TrackFilterOwned { tape: None, source: None, name: None };
            let limit = u16::try_from(TRACKS_PAGE_MAX)?;
            let page = served.capture().tracks(&CallContext::local(), filter, None, limit).await;
            let page = page.map_err(|error| format!("no tracks: {error}"))?;
            let mut shown = Vec::new();
            for track in page.tracks.iter() {
                shown.push(self.shown(track).await?);
            }
            Ok(shown)
        })
    }

    /// `track` with what is on it.
    async fn shown(&self, track: &TrackInfoOwned) -> Result<Shown, Failed> {
        let (mut items, mut unit, mut numbers) = (Vec::new(), String::new(), Vec::new());
        if track.kind == TrackKind::Series {
            (unit, numbers) = self.samples(track.track).await?;
        } else {
            items = self.items(track.track).await?;
        }
        for (at, line) in &items {
            if let Some((number, of)) = number_of(line) {
                numbers.push((*at, number));
                of.clone_into(&mut unit);
            }
        }
        Ok(Shown {
            name: track.name.to_string(),
            kind: track.kind,
            unit,
            items,
            numbers,
        })
    }

    /// The items of `track`, page by page.
    async fn items(&self, track: TrackRef) -> Result<Vec<(Nanos<i64>, String)>, Failed> {
        let served = self.commands.clone().served();
        let (mut items, mut after) = (Vec::new(), None);
        loop {
            let query = ItemQueryOwned {
                track,
                range: always()?,
                filter: ItemFilterOwned { types: MaxLen::default(), text: None, field: None },
                after,
                limit: u16::try_from(ITEMS_PAGE_MAX)?,
                detail: Detail::Line,
            };
            let page = served.capture().items(&CallContext::local(), query).await;
            let page = page.map_err(|error| format!("no items: {error}"))?;
            items.extend(page.items.iter().map(|item| (Nanos::new(item.at.raw()), item.line.to_string())));
            after = page.next;
            if after.is_none() {
                return Ok(items);
            }
        }
    }

    /// The unit and the samples of the series `track`.
    async fn samples(&self, track: TrackRef) -> Result<(String, Vec<(Nanos<i64>, f64)>), Failed> {
        let spec = SamplesSpec { track, channel: 0, range: always()?, after: None };
        let served = self.commands.clone().served();
        let (mut unit, mut numbers) = (String::new(), Vec::new());
        let Ok(((), mut blocks)) = served.capture().samples(&CallContext::local(), spec).await? else {
            return Ok((unit, numbers));
        };
        while let Some(block) = blocks.next().await {
            let block = block?;
            unit = block.unit.to_string();
            let times: Vec<i64> = match &block.times {
                BlockTimesOwned::Even { start, step, .. } => {
                    let step = i64::try_from(step.get())?;
                    (0..).take(block.values.len()).map(|nth: i64| start.raw() + nth * step).collect()
                }
                BlockTimesOwned::Each(each) => each.iter().map(|at| at.raw()).collect(),
                BlockTimesOwned::Unknown(_) => return Err("times of another version".into()),
            };
            numbers.extend(times.into_iter().map(Nanos::new).zip(block.values.iter().copied()));
        }
        Ok((unit, numbers))
    }
}

/// The number the line of an item says, and its unit: 3.3 and V for "3.3 V"; `None` for a text.
fn number_of(line: &str) -> Option<(f64, &str)> {
    let (number, unit) = line.split_once(' ').unwrap_or((line, ""));
    if unit.contains(' ') {
        return None;
    }
    Some((number.parse().ok()?, unit))
}

/// All the time a session has.
fn always() -> Result<TimeRange, Failed> {
    let at = |nanos| SessionTime::new(Nanos::new(nanos));
    TimeRange::new(at(i64::MIN / 2), at(i64::MAX / 2)).map_err(|error| format!("no range: {error:?}").into())
}
