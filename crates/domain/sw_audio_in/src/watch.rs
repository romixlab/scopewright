//! The takes of every sound role as they grow, for the toasts of a window.
//!
//! Which roles have a sound endpoint, the take each writes, and what is new in it since the last read.

use crate::read;
use crate::take::{self, Told};
use crate::words;
use eventfull_audio_in::{CountersOwned, EventOwned, Rate, StopCauseOwned, TakeOwned};
use exact_units::Count;
use exact_units::units::{Frame, Item};
use std::collections::BTreeMap;
use sw_api::Caller;
use sw_api::sw_devices_api::SOUND_KEY_PREFIX;

/// What a role's card says of the take it writes.
#[derive(Debug, Clone, PartialEq)]
pub struct Taking {
    /// The take.
    pub take: TakeOwned,
    /// Its rate.
    pub rate: Rate,
    /// Whether its stream runs.
    pub running: bool,
}

/// The roles that have a sound endpoint of this PC.
///
/// # Errors
///
/// The gate's or the hub's refusal, in words.
pub async fn roles(api: Caller) -> Result<Vec<String>, String> {
    let devices = api.hub().devices(&api.cx()).await.map_err(|e| e.to_string())?.into_inner();
    let sound = devices.into_iter().filter(|device| device.key.0.starts_with(SOUND_KEY_PREFIX));
    Ok(sound.filter_map(|device| device.role).map(|role| role.0.into_inner()).collect())
}

/// The take the card of `role` writes or wrote last; `None` without a card or a take.
///
/// # Errors
///
/// The gate's, the slot's or the card's refusal, in words.
pub async fn taking(api: Caller, role: String) -> Result<Option<Taking>, String> {
    let Some(model) = read::model(&api, &role).await? else {
        return Ok(None);
    };
    let counters = read::answered::<Option<CountersOwned>>(&api, &role, &model, "counters").await?;
    let take = read::take_of(&api, &role, &model).await?;
    Ok(counters.zip(take).map(|(counters, take)| {
        // the take is read after the counters, so it may hold a stop they do not tell yet
        let stopped = take.marks.iter().any(|mark| matches!(mark.event, EventOwned::Stopped { .. }));
        Taking {
            take,
            rate: counters.info.format.rate,
            running: counters.stopped.is_none() && !stopped,
        }
    }))
}

/// How far a role's take was told.
#[derive(Debug, Clone, PartialEq)]
struct Seen {
    number: Count<Item, u32>,
    /// The marks told, those the take no longer holds among them.
    marks: u64,
    /// The take as last read while it ran; `None` once it ended.
    running: Option<(Count<Frame, u64>, Rate)>,
}

/// What was told of each role's take, so a mark is told once.
#[derive(Debug, Clone, Default)]
pub struct Watch {
    seen: BTreeMap<String, Option<Seen>>,
}

impl Watch {
    /// The roles whose take still ran when last read: their device may have left the hub's list since.
    pub fn running(&self) -> impl Iterator<Item = &String> {
        self.seen
            .iter()
            .filter(|(_, seen)| seen.as_ref().is_some_and(|seen| seen.running.is_some()))
            .map(|(role, _)| role)
    }

    /// Takes a read of `role`; what happened in its take since the last read, oldest first. The first read of a role
    /// tells nothing: what it holds happened before anyone watched.
    pub fn read(&mut self, role: &str, taking: Option<&Taking>) -> Vec<Told> {
        let first = !self.seen.contains_key(role);
        let before = self.seen.entry(role.to_owned()).or_default();
        let Some(Taking { take, rate, running }) = taking else {
            return before.as_mut().and_then(gone).into_iter().collect();
        };
        let marks = take.marks_dropped.get().saturating_add(take.marks.len() as u64);
        let same = before.as_ref().filter(|seen| seen.number == take.number);
        let told = same.map_or(0, |seen| seen.marks);
        let ended = same.is_some_and(|seen| seen.running.is_none());
        let running = running.then_some((take.length, *rate));
        *before = Some(Seen { number: take.number, marks, running });
        if first {
            return Vec::new();
        }
        let new = usize::try_from(marks.saturating_sub(told)).unwrap_or(usize::MAX);
        let from = take.marks.len().saturating_sub(new);
        let new = take.marks.iter().skip(from).filter(|mark| match &mark.event {
            // the caller asked for the stop, and one told as the device went is not told again
            EventOwned::Stopped { cause } => !ended && !matches!(cause, StopCauseOwned::Caller),
            _ => true,
        });
        new.map(|mark| take::told(mark, *rate)).collect()
    }
}

/// What a take that ran comes to when its card is gone; `None` when it had ended before.
fn gone(seen: &mut Seen) -> Option<Told> {
    let (length, rate) = seen.running.take()?;
    Some(take::stopped(&StopCauseOwned::DeviceGone, &words::length(length, rate)))
}
