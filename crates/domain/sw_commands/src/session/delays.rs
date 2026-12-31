//! How far what is drawn of the session's sources is behind (REC-26): of those it records, and of those its open panels
//! show live.

use crate::state::Session;
use sw_api_types::{RoleOwned, SOURCE_PATH_MAX, SourceRefOwned};
use sw_capture::Tick;
use sw_delay::{Delay, Delays, Reader, Spread, track_name};
use sw_session_api::{DELAYS_MAX, DelaySpread, SourceDelayOwned};
use sw_session_host::lock::locked;
use ww_api::prelude::MaxLen;
use ww_si::prefix::Micro;
use ww_si::units::Second;
use ww_si::{Micros, Nanos, Rounding};

/// The delays of the sources of `session` over the last seconds, at most [DELAYS_MAX]. One that records and shows live is
/// told as it records.
pub(super) fn delays(session: &Session) -> Vec<SourceDelayOwned> {
    let now = Tick(session.clock.now().raw());
    let recorded = session.tapes().captures().delays().clone();
    let live = locked(&session.live).as_ref().map(|live| live.captures().delays().clone());
    let live = live.as_ref().map(Delays::readers).unwrap_or_default();
    let readers = recorded.readers().into_iter().map(|reader| (reader, true));
    let mut told: Vec<SourceDelayOwned> = Vec::new();
    for (reader, records) in readers.chain(live.into_iter().map(|reader| (reader, false))) {
        let Some(delay) = reader.delay(now).and_then(|delay| of(&reader, delay, records)) else {
            continue;
        };
        if told.len() < DELAYS_MAX && told.iter().all(|known| known.source != delay.source) {
            told.push(delay);
        }
    }
    told
}

/// `delay` of the source `reader` reads, which `records` or is only shown; `None` for a name no source can have.
fn of(reader: &Reader, delay: Delay, records: bool) -> Option<SourceDelayOwned> {
    Some(SourceDelayOwned {
        source: source(reader.role(), reader.name())?,
        behind: spread(delay.behind),
        to_pc: delay.to_pc.map(spread),
        clock_error: delay.error.map(micros),
        to_store: spread(delay.to_store),
        to_frame: delay.to_frame.map(spread),
        grows: delay.grows,
        track: records.then(|| source(reader.role(), &track_name(reader.name()))).flatten(),
    })
}

/// The source at `path` of the device under `role`; `None` for one longer than the wire takes.
fn source(role: &str, path: &str) -> Option<SourceRefOwned> {
    if path.len() > SOURCE_PATH_MAX {
        return None;
    }
    Some(SourceRefOwned {
        role: RoleOwned(MaxLen::new(role.to_owned()).ok()?),
        path: MaxLen::new(path.to_owned()).ok()?,
    })
}

fn spread(spread: Spread) -> DelaySpread {
    DelaySpread { median: micros(spread.median), most: micros(spread.most) }
}

/// `time` in whole microseconds; the most a number holds for one longer than an hour.
fn micros(time: Nanos<i64>) -> Micros<u32> {
    let whole = time.max(Nanos::new(0)).convert_rounded::<Second, Micro, u32>(Rounding::Floor);
    whole.unwrap_or(Micros::new(u32::MAX))
}
