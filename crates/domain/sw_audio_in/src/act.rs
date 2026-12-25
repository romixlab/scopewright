//! What the panel asks of the card.
//!
//! Its settings, its gain and mute, a probe, and a recording. Each goes through the session's commands and so passes
//! the gate as an agent's would; the gain and mute setters and the probe are the card's actuate methods, Record and
//! Stop the session's `capture.record` and `capture.stop` of its samples alone, as the Record panel sends them. Where
//! the role is bound and the device's label are the hub's, as the Devices tool sets them.

use crate::place::{self, Label};
use crate::read::{self, SAMPLES};
use eventfull_audio_in::{Format, Gain, Period, ProbeOwned, SetupOwned};
use exact_units::Index;
use exact_units::units::Channel;
use sw_api::Caller;
use sw_api::sw_api_types::{RoleOwned, SourceRefOwned};
use sw_api::sw_capture_api::{RECORD_SOURCES_MAX, RecordOntoOwned, RecordSpecOwned};
use sw_api::sw_session_api::TakeLayoutOwned;
use wire_weaver::by_path::PathOp;
use wire_weaver::derive_shrink_wrap;
use ww_api::prelude::{MaxLen, SerializeShrinkWrapOwned};

/// What the panel asks of the card.
#[derive(Debug, Clone, PartialEq)]
pub enum Act {
    /// The format a recording asks for; `None` for none.
    Format(Option<Format>),
    /// The period a recording asks for.
    Period(Period),
    /// How the person set up the inputs on the hardware.
    Setup(SetupOwned),
    /// The device's gain: on `channel` alone, or the master gain for `None`.
    Gain {
        /// The gain.
        gain: Gain,
        /// The channel, or `None` for the master gain.
        channel: Option<Index<Channel, u16>>,
    },
    /// How its recordings are laid out on tracks, from the next one on.
    LayOut(TakeLayoutOwned),
    /// The device's mute.
    Mute(bool),
    /// A new probe of the device.
    Probe,
    /// A recording of the card's samples onto the gathering tape, as the Record panel starts one.
    Record,
    /// The end of the recording of the card's samples; the session's other sources go on.
    Stop,
    /// The role on another endpoint, by the key the hub knows it by; the role moves and opens it.
    Bind(String),
    /// The person's label of a device; `None` removes it.
    Label {
        /// The key the hub knows the device by.
        key: String,
        /// The label.
        text: Option<Label>,
    },
}

impl Act {
    /// The name of the request, for the promise client.
    // spirit-level: allow(function-complexity) one name per variant, a split would scatter them
    pub fn name(&self) -> &'static str {
        match self {
            Self::Format(_) => "audio-in.format",
            Self::Period(_) => "audio-in.period",
            Self::Setup(_) => "audio-in.setup",
            Self::Gain { .. } => "audio-in.gain",
            Self::LayOut(_) => "audio-in.lay-out",
            Self::Mute(_) => "audio-in.mute",
            Self::Probe => "audio-in.probe",
            Self::Record => "audio-in.record",
            Self::Stop => "audio-in.stop",
            Self::Bind(_) => "audio-in.bind",
            Self::Label { .. } => "audio-in.label",
        }
    }
}

/// What an [Act] came to.
#[derive(Debug, Clone, PartialEq)]
pub enum Acted {
    /// The card took the setting, gain or mute, or the hub the label.
    Set,
    /// The card was probed again.
    Probed(Box<ProbeOwned>),
    /// The recording started.
    Recording,
    /// The recording stopped.
    Stopped,
    /// The role is bound to the endpoint asked for, and that one is open.
    Bound,
}

/// The arguments of `set_device_gain`, as the card decodes them.
#[derive_shrink_wrap(owned)]
struct GainArgs {
    gain: Gain,
    channel: Option<Index<Channel, u16>>,
}

/// The arguments of `set_mute`, as the card decodes them.
#[derive_shrink_wrap(owned)]
struct MuteArgs {
    mute: bool,
}

/// Asks `act` of the card of `role`.
///
/// # Errors
///
/// What refused it, in words: no device, the gate, the card or the capture.
pub async fn act(api: Caller, role: String, act: Act) -> Result<Acted, String> {
    match act {
        Act::Record => record(&api, role).await,
        Act::Stop => {
            let stopped = api.capture().stop(&api.cx(), Some(samples(role)?)).await;
            stopped.map(|_tape| Acted::Stopped).map_err(|e| e.to_string())
        }
        Act::LayOut(layout) => {
            let laid = api.session().sources().lay_out(&api.cx(), source(role)?, layout).await;
            laid.map(|()| Acted::Set).map_err(|e| e.to_string())
        }
        Act::Bind(key) => place::bind(&api, role, key).await.map(|()| Acted::Bound),
        Act::Label { key, text } => place::label(&api, key, text).await.map(|()| Acted::Set),
        asked => ask(&api, &role, asked).await,
    }
}

/// Asks the card of `role` for a setting, its gain or mute, or a probe.
async fn ask(api: &Caller, role: &str, act: Act) -> Result<Acted, String> {
    let (name, op) = request(act)?;
    let model = read::model(api, role).await?.ok_or_else(|| "no device is connected".to_owned())?;
    if let PathOp::Write(bytes) = op {
        return read::write(api, role, &model, name, bytes).await.map(|()| Acted::Set);
    }
    let bytes = read::request(api, role, &model, name, op).await?;
    match name {
        "reprobe" => read::answer::<ProbeOwned>(&bytes).map(|probe| Acted::Probed(Box::new(probe))),
        _ => read::answer::<()>(&bytes).map(|()| Acted::Set),
    }
}

/// The item of the card's API `act` names, and the write or call that asks it.
fn request(act: Act) -> Result<(&'static str, PathOp), String> {
    let (name, write, bytes) = match act {
        Act::Format(format) => ("format", true, encode(&format)),
        Act::Period(period) => ("period", true, encode(&period)),
        Act::Setup(setup) => ("setup", true, setup.check().map_err(|e| e.to_string()).and_then(|()| encode(&setup))),
        Act::Gain { gain, channel } => ("set_device_gain", false, encode(&GainArgs { gain, channel })),
        Act::Mute(mute) => ("set_mute", false, encode(&MuteArgs { mute })),
        Act::Probe => ("reprobe", false, Ok(Vec::new())),
        Act::Record | Act::Stop | Act::LayOut(_) | Act::Bind(_) | Act::Label { .. } => {
            return Err(format!("{} goes to the session, not the card", act.name()));
        }
    };
    let bytes = bytes?;
    Ok((name, if write { PathOp::Write(bytes) } else { PathOp::Call(bytes) }))
}

/// Starts a recording of the card's samples onto the gathering tape.
async fn record(api: &Caller, role: String) -> Result<Acted, String> {
    let spec = RecordSpecOwned { sources: Some(samples(role)?), onto: RecordOntoOwned::Gathering };
    let recorded = api.capture().record(&api.cx(), spec).await;
    recorded.map(|_tape| Acted::Recording).map_err(|e| e.to_string())
}

/// The samples of the card of `role`, as the one source a record or a stop names: the other sources go on.
fn samples(role: String) -> Result<MaxLen<Vec<SourceRefOwned>, RECORD_SOURCES_MAX>, String> {
    MaxLen::new(vec![source(role)?]).map_err(|e| format!("too many sources: {e:?}"))
}

/// The samples of the card of `role`, as the session names the source.
fn source(role: String) -> Result<SourceRefOwned, String> {
    let role = RoleOwned(MaxLen::new(role).map_err(|e| format!("the role's name is too long: {e:?}"))?);
    let path = MaxLen::new(SAMPLES.to_owned()).map_err(|e| format!("the source's path is too long: {e:?}"))?;
    Ok(SourceRefOwned { role, path })
}

/// `value` as the card decodes it.
fn encode(value: &impl SerializeShrinkWrapOwned) -> Result<Vec<u8>, String> {
    value.to_ww_bytes_owned().map_err(|e| format!("the value does not encode: {e:?}"))
}
