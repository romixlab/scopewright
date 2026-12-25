//! What the panel reads of the card of a role.
//!
//! Its probe and settings when they change, its readings while it records. Each read goes through the session's commands, so it passes the gate as an agent's would.

use eventfull_audio_in::{
    ClockReadingOwned, CountersOwned, Format, LevelsOwned, NOTICES_MAX, NoticeOwned, Period, ProbeOwned, Probed, RefusalOwned, SetupOwned,
    StateOwned, TakeOwned,
};
use std::sync::Arc;
use sw_api::Caller;
use sw_api::sw_api_types::SourceRefOwned;
use sw_api::sw_devices_api::SOUND_KEY_PREFIX;
use sw_api::sw_session_api::SourceTakesOwned;
use sw_tree::Path;
use sw_tree::device::{self, Reached};
use wire_weaver::by_path::{PathAnswer, PathOp, Written};
use ww_api::prelude::{DeserializeShrinkWrapOwned, MaxLen};
use ww_self::ApiBundleOwned;

/// The path of the card's samples in its API: the source a recording of it takes.
pub const SAMPLES: &str = "samples";

/// What the card says of itself.
#[derive(Debug, Clone, PartialEq)]
pub struct Card {
    /// What its device takes and offers.
    pub probe: ProbeOwned,
    /// When and why the probe was taken; `None` from a card that does not say.
    pub probed: Option<Probed>,
    /// What scales, mutes, holds or limits it now.
    pub state: StateOwned,
    /// What it says now, before and while it records.
    pub notices: Vec<NoticeOwned>,
    /// The format a recording asks for.
    pub format: Option<Format>,
    /// The period a recording asks for.
    pub period: Period,
    /// How the person set up its inputs.
    pub setup: SetupOwned,
    /// Whether the session's own process serves it, an endpoint of the session's PC; `None` when the hub's list does
    /// not say.
    pub here: Option<bool>,
    /// How its recordings are laid out on tracks; `None` while the session does not list its samples.
    pub takes: Option<SourceTakesOwned>,
}

/// The card's readings of its stream: of the one that records, or of the last one after it stopped.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Readings {
    /// The levels of the last window; `None` before one ended.
    pub levels: Option<LevelsOwned>,
    /// The stream's counters; `None` before a stream opened.
    pub counters: Option<CountersOwned>,
    /// The device's clock against the host's; `None` before a stream opened.
    pub clock: Option<ClockReadingOwned>,
    /// The take the recording writes; `None` before one, and from a card that does not say.
    pub take: Option<TakeOwned>,
}

impl Readings {
    /// Whether a stream of the card runs: opened, not stopped.
    pub fn running(&self) -> bool {
        self.counters.as_ref().is_some_and(|counters| counters.stopped.is_none())
    }
}

/// Where the card of a role stands.
#[derive(Debug, Clone, PartialEq)]
pub enum Reach {
    /// No device is connected under the role.
    Absent,
    /// The card is connected and was not asked yet what it takes, because that opens it alone for a moment: nobody asked
    /// for that (REC-23).
    Unasked,
    /// The card is connected and says this.
    Up(Box<Card>),
}

/// Reaches the card of `role` and reads what it says of itself.
///
/// # Errors
///
/// The gate's, the slot's or the card's refusal, in words.
pub async fn card(api: Caller, role: String) -> Result<Reach, String> {
    let Some(model) = model(&api, &role).await? else {
        return Ok(Reach::Absent);
    };
    if opens_to_answer(&api, &role).await {
        return Ok(Reach::Unasked);
    }
    let probe = answered::<ProbeOwned>(&api, &role, &model, "probe").await?;
    let probed = probed_of(&api, &role, &model).await?;
    let state = answered::<StateOwned>(&api, &role, &model, "state").await?;
    let notices = answered::<MaxLen<Vec<NoticeOwned>, NOTICES_MAX>>(&api, &role, &model, "notices").await?;
    let format = property::<Option<Format>>(&api, &role, &model, "format").await?;
    let period = property::<Period>(&api, &role, &model, "period").await?;
    let setup = property::<SetupOwned>(&api, &role, &model, "setup").await?;
    let card = Card {
        probe,
        probed,
        state,
        notices: notices.into_inner(),
        format,
        period,
        setup,
        here: served_here(&api, &role).await,
        takes: takes_of(&api, &role).await,
    };
    Ok(Reach::Up(Box::new(card)))
}

/// Reads the readings of the card of `role`; `None` when no device is connected.
///
/// # Errors
///
/// The gate's, the slot's or the card's refusal, in words.
pub async fn readings(api: Caller, role: String) -> Result<Option<Readings>, String> {
    let Some(model) = model(&api, &role).await? else {
        return Ok(None);
    };
    let levels = answered::<Option<LevelsOwned>>(&api, &role, &model, "levels").await?;
    let counters = answered::<Option<CountersOwned>>(&api, &role, &model, "counters").await?;
    let clock = answered::<Option<ClockReadingOwned>>(&api, &role, &model, "clock").await?;
    let take = take_of(&api, &role, &model).await?;
    Ok(Some(Readings { levels, counters, clock, take }))
}

/// When and why the card of `role` was probed last; `None` from a card whose API does not tell.
async fn probed_of(api: &Caller, role: &str, model: &ApiBundleOwned) -> Result<Option<Probed>, String> {
    if at(model, "probed").is_err() {
        return Ok(None);
    }
    answered::<Option<Probed>>(api, role, model, "probed").await
}

/// The take the card of `role` serves; `None` from a card whose API has none.
pub(crate) async fn take_of(api: &Caller, role: &str, model: &ApiBundleOwned) -> Result<Option<TakeOwned>, String> {
    if at(model, "take").is_err() {
        return Ok(None);
    }
    answered::<Option<TakeOwned>>(api, role, model, "take").await
}

/// Whether the session's own process serves the device of `role`: a sound endpoint of its PC, not a device another
/// program or PC serves. `None` when the hub's list cannot be read or names no device of the role.
async fn served_here(api: &Caller, role: &str) -> Option<bool> {
    let cx = api.cx();
    let devices = api.hub().devices(&cx).await.ok()?.into_inner();
    let device = devices.iter().find(|device| device.role.as_ref().is_some_and(|bound| bound.0.as_str() == role))?;
    Some(device.key.0.starts_with(SOUND_KEY_PREFIX))
}

/// Whether the card of `role` was not asked yet what it takes, because that opens it alone.
async fn opens_to_answer(api: &Caller, role: &str) -> bool {
    let Ok(inputs) = api.session().inputs().list(&api.cx()).await else {
        // the card itself says what is wrong
        return false;
    };
    let samples = |source: &SourceRefOwned| source.role.0.as_str() == role && source.path.as_str() == SAMPLES;
    inputs.into_inner().iter().any(|info| samples(&info.source) && info.asks_rates)
}

/// How the recordings of the card of `role` are laid out on tracks, as the session's sources tell it.
async fn takes_of(api: &Caller, role: &str) -> Option<SourceTakesOwned> {
    let sources = api.session().sources().list(&api.cx()).await.ok()?.into_inner();
    let samples = |source: &SourceRefOwned| source.role.0.as_str() == role && source.path.as_str() == SAMPLES;
    sources.into_iter().find(|info| samples(&info.source))?.takes
}

/// The model of the API of the card of `role`; `None` when no device is connected.
pub(crate) async fn model(api: &Caller, role: &str) -> Result<Option<Arc<ApiBundleOwned>>, String> {
    match device::reach(api.clone(), role.to_owned()).await.map_err(|e| e.to_string())? {
        Reached::Absent => Ok(None),
        Reached::Up { model: None, .. } => Err("the device answers no introspection of its API".to_owned()),
        Reached::Up { model: Some(model), .. } => Ok(Some(model)),
    }
}

/// The wire path of the item `name` of the card's API.
pub(crate) fn at(model: &ApiBundleOwned, name: &str) -> Result<Vec<u32>, String> {
    Path::parse(name, model).map(|path| path.wire()).map_err(|e| format!("{name}: {e}"))
}

/// Calls the method `name` of the card of `role` without arguments; what it gave.
pub(crate) async fn answered<T: DeserializeShrinkWrapOwned>(
    api: &Caller,
    role: &str,
    model: &ApiBundleOwned,
    name: &str,
) -> Result<T, String> {
    answer(&request(api, role, model, name, PathOp::Call(Vec::new())).await?)
}

/// Reads the property `name` of the card of `role`.
async fn property<T: DeserializeShrinkWrapOwned>(api: &Caller, role: &str, model: &ApiBundleOwned, name: &str) -> Result<T, String> {
    decode(&request(api, role, model, name, PathOp::Read).await?)
}

/// Sends `op` to the item `name` of the card of `role`; the answer's bytes.
pub(crate) async fn request(api: &Caller, role: &str, model: &ApiBundleOwned, name: &str, op: PathOp) -> Result<Vec<u8>, String> {
    asked(api, role, model, name, op).await?.into_bytes().map_err(|e| e.to_string())
}

/// Writes `bytes` to the property `name` of the card of `role`.
pub(crate) async fn write(api: &Caller, role: &str, model: &ApiBundleOwned, name: &str, bytes: Vec<u8>) -> Result<(), String> {
    let written = asked(api, role, model, name, PathOp::Write(bytes)).await?.into_written();
    match written.map_err(|e| e.to_string())? {
        Written::Done => Ok(()),
        Written::Refused(refusal) => answer(&refusal),
    }
}

/// Sends `op` to the item `name` of the card of `role`.
async fn asked(api: &Caller, role: &str, model: &ApiBundleOwned, name: &str, op: PathOp) -> Result<PathAnswer, String> {
    let path = at(model, name)?;
    let answer = device::request(api.clone(), role.to_owned(), path, op).await;
    answer.map_err(|e| e.to_string())
}

/// `bytes` as a `T`.
pub(crate) fn decode<T: DeserializeShrinkWrapOwned>(bytes: &[u8]) -> Result<T, String> {
    T::from_ww_bytes_owned(bytes).map_err(|e| format!("the card's answer does not decode: {e:?}"))
}

/// The answer of a method or of a refused write: what it gave, or why the card refused.
pub(crate) fn answer<T: DeserializeShrinkWrapOwned>(bytes: &[u8]) -> Result<T, String> {
    decode::<Result<T, RefusalOwned>>(bytes)?.map_err(|refusal| refusal.to_string())
}
