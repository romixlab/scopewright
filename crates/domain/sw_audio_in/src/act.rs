//! What the panel asks of the card.
//!
//! Its settings, its gain and mute, a probe, and a recording. Each goes through the
//! session's commands and so passes the gate as an agent's would; the gain and mute setters and the probe are the
//! card's actuate methods, Record and Stop the session's `capture.record` and `capture.stop`, as the Sources tool
//! sends them.

use crate::read::{self, SAMPLES};
use eventfull_audio_in::{Format, Gain, Period, ProbeOwned, SetupOwned};
use exact_units::Index;
use exact_units::units::Channel;
use sw_api::Caller;
use sw_api::sw_api_types::{RoleOwned, SourceRefOwned};
use sw_api::sw_capture_api::{RecordOntoOwned, RecordSpecOwned};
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
    /// The device's mute.
    Mute(bool),
    /// A new probe of the device.
    Probe,
    /// A recording of the card's samples onto the gathering tape, as the Sources tool starts one.
    Record,
    /// The end of the session's recording.
    Stop,
}

impl Act {
    /// The name of the request, for the promise client.
    pub fn name(&self) -> &'static str {
        match self {
            Self::Format(_) => "audio-in.format",
            Self::Period(_) => "audio-in.period",
            Self::Setup(_) => "audio-in.setup",
            Self::Gain { .. } => "audio-in.gain",
            Self::Mute(_) => "audio-in.mute",
            Self::Probe => "audio-in.probe",
            Self::Record => "audio-in.record",
            Self::Stop => "audio-in.stop",
        }
    }
}

/// What an [Act] came to.
#[derive(Debug, Clone, PartialEq)]
pub enum Acted {
    /// The card took the setting, gain or mute.
    Set,
    /// The card was probed again.
    Probed(Box<ProbeOwned>),
    /// The recording started.
    Recording,
    /// The recording stopped.
    Stopped,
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
    let (name, op) = match act {
        Act::Record => return record(&api, role).await,
        Act::Stop => {
            let stopped = api.capture().stop(&api.cx()).await;
            return stopped.map(|_tape| Acted::Stopped).map_err(|e| e.to_string());
        }
        Act::Format(format) => ("format", PathOp::Write(encode(&format)?)),
        Act::Period(period) => ("period", PathOp::Write(encode(&period)?)),
        Act::Setup(setup) => {
            setup.check().map_err(|e| e.to_string())?;
            ("setup", PathOp::Write(encode(&setup)?))
        }
        Act::Gain { gain, channel } => ("set_device_gain", PathOp::Call(encode(&GainArgs { gain, channel })?)),
        Act::Mute(mute) => ("set_mute", PathOp::Call(encode(&MuteArgs { mute })?)),
        Act::Probe => ("reprobe", PathOp::Call(Vec::new())),
    };
    let model = read::model(&api, &role).await?.ok_or_else(|| "no device is connected".to_owned())?;
    let call = matches!(op, PathOp::Call(_));
    let bytes = read::request(&api, &role, &model, name, op).await?;
    match name {
        "reprobe" => read::answer::<ProbeOwned>(&bytes).map(|probe| Acted::Probed(Box::new(probe))),
        _ if call => read::answer::<()>(&bytes).map(|()| Acted::Set),
        _ => Ok(Acted::Set),
    }
}

/// Starts a recording of the card's samples onto the gathering tape.
async fn record(api: &Caller, role: String) -> Result<Acted, String> {
    let role = RoleOwned(MaxLen::new(role).map_err(|e| format!("the role's name is too long: {e:?}"))?);
    let path = MaxLen::new(SAMPLES.to_owned()).map_err(|e| format!("the source's path is too long: {e:?}"))?;
    let sources = MaxLen::new(vec![SourceRefOwned { role, path }]).map_err(|e| format!("too many sources: {e:?}"))?;
    let spec = RecordSpecOwned { sources: Some(sources), onto: RecordOntoOwned::Gathering };
    let recorded = api.capture().record(&api.cx(), spec).await;
    recorded.map(|_tape| Acted::Recording).map_err(|e| e.to_string())
}

/// `value` as the card decodes it.
fn encode(value: &impl SerializeShrinkWrapOwned) -> Result<Vec<u8>, String> {
    value.to_ww_bytes_owned().map_err(|e| format!("the value does not encode: {e:?}"))
}
