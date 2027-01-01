//! A sound card as the system shares it among programs (REC-23), as an input of the session tells it.

use super::{clipped, format};
use eventfull_audio_in::{EndpointOwned, EngineLevels, Mode};
use sw_api::sw_analyses_api::Db;
use sw_api::sw_session_api::{InputSharingOwned, SOURCE_NAME_MAX};
use wire_weaver::shrink_wrap::MaxLen;

/// How the system shares `endpoint`, with the `levels` its sound settings apply; `None` where it does not.
pub fn sharing(endpoint: &EndpointOwned, levels: Option<EngineLevels>) -> Option<InputSharingOwned> {
    let shared = endpoint.shared()?;
    Some(InputSharingOwned {
        engine: MaxLen::new(clipped::<SOURCE_NAME_MAX>(&shared.engine)).expect("clipped to it"),
        rate: format::rate(shared.format.rate),
        gain: levels.map(|levels| tenths(levels.gain.get())),
        is_muted: levels.is_some_and(|levels| levels.mute),
        switches_profile: shared.switches_profile,
        is_only: !endpoint.offers(Mode::Exclusive),
    })
}

/// `gain`, in decibels, to the tenth.
fn tenths(gain: f32) -> Db {
    let tenths = (gain * 10.0).round().clamp(f32::from(i16::MIN), f32::from(i16::MAX));
    #[expect(clippy::cast_possible_truncation, reason = "clamped to the range of an i16")]
    let tenths = tenths as i16;
    Db::new(tenths)
}
