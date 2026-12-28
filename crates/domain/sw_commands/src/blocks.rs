//! `capture.create_block_tracks`, `append_levels` and `append_frames`: tracks of generated data, filled in blocks
//! (SCR-13). They are made, owned, limited and ended as the tracks of [crate::made] are; what they hold is kept as a
//! recording of it is, so a sound plays and a filter reads the frames of a bus.

use crate::made::{answer, append_payloads, append_values, make_run, not_made};
use crate::process::Process;
use std::sync::Arc;
use sw_api_types::{SessionTime, TrackRef};
use sw_capture_api::{
    Appended, BLOCK_LINES_MAX, BlockKindOwned, BusFrameOwned, BusRate, CaptureError, FRAME_ID_MAX, MADE_CHANNELS_MAX, MADE_TRACKS_MAX,
    NewBlockTrackOwned, NewBlockTracksOwned,
};
use sw_session::{
    BusSpans, Levels, MadePayload, MadeSamples, MadeTrack, NewKind, NewMade, PlainElement, SampleValues, Unmade, plain_series,
};
use sw_session_host::calls::invalid;
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::{MaxLen, SerializeShrinkWrapOwned as _};
use ww_can_bus::{CanId, FrameKind, FrameOwned, RxFrameOwned};
use ww_si::Nanos;

/// What a command of these tracks answers.
type Reply<T> = Result<T, CallError<CaptureError>>;

/// Makes `tracks` on one run and answers a reference to each, in order.
pub(crate) fn create(
    process: &Arc<Process>,
    cx: &CallContext,
    tracks: &NewBlockTracksOwned,
) -> Reply<MaxLen<Vec<TrackRef>, MADE_TRACKS_MAX>> {
    let new = |(track, nth)| new_block(track).map_err(|unmade| not_made(unmade, nth));
    let new = tracks.tracks.iter().zip(1..).map(new).collect::<Reply<Vec<_>>>()?;
    make_run(process, cx, (tracks.tape.as_ref(), &new))
}

/// `track` as the session makes it.
fn new_block(track: &NewBlockTrackOwned) -> Result<NewMade, Unmade> {
    let name = track.name.trim();
    if name.is_empty() {
        return Err(Unmade::Why("its name is empty".to_owned()));
    }
    let kind = match &track.holds {
        BlockKindOwned::Levels(sampled) => NewKind::Plain(plain_series(sampled, (PlainElement::Level, BLOCK_LINES_MAX))?),
        BlockKindOwned::Numbers(sampled) => NewKind::Plain(plain_series(sampled, (PlainElement::Single, MADE_CHANNELS_MAX))?),
        BlockKindOwned::CanFrames(rate) if rate.get() == 0 => return Err(Unmade::Why("a bus has a bit rate above 0".to_owned())),
        BlockKindOwned::CanFrames(rate) => NewKind::Bus(BusSpans {
            shape: sw_can::frame_track(&[]),
            named_by: sw_can::BUS_DIMENSION,
            rate: *rate,
        }),
        BlockKindOwned::Unknown(_) => return Err(Unmade::Why("a kind of a later version".to_owned())),
    };
    Ok(NewMade { name: name.to_owned(), kind, unit: String::new() })
}

/// Appends `levels`, a byte a sample, to `track` from `at` or from where its samples end: all or none.
pub(crate) fn append_levels(
    process: &Arc<Process>,
    cx: &CallContext,
    track: TrackRef,
    (levels, at): (&[u8], Option<SessionTime>),
) -> Reply<Appended> {
    let session = process.session(cx)?;
    let caller = crate::actors::caller(&session.actors, cx)?;
    let lines = session.tapes().made_track(track, caller.id).map(MadeTrack::channels).map_err(answer)?;
    let levels = Levels::of(levels, lines);
    append_values(process, cx, track, &MadeSamples { values: SampleValues::Levels(&levels), at })
}

/// Appends `frames` to `track`, each as long as the bus takes for it: none when one does not fit the track.
pub(crate) fn append_frames(process: &Arc<Process>, cx: &CallContext, track: TrackRef, frames: &[BusFrameOwned]) -> Reply<Appended> {
    let session = process.session(cx)?;
    let caller = crate::actors::caller(&session.actors, cx)?;
    let rate = {
        let tapes = session.tapes();
        tapes.made_track(track, caller.id).and_then(MadeTrack::bus_rate).map_err(answer)?
    };
    let payload = |(nth, frame)| payload(frame, rate).map_err(|why| not_a_frame(why, nth));
    let payloads = (0..).zip(frames).map(payload).collect::<Reply<Vec<_>>>()?;
    append_payloads(&session, &caller, track, &payloads)
}

/// Why a frame is not written.
enum NotAFrame {
    /// Its identifier has more bits than a standard frame's.
    Id,
    /// It ends past the end of the session's clock.
    PastClock,
    /// It does not encode.
    Internal(String),
}

/// The answer to frame `nth` of the call, from 0, which is not written for `why`.
fn not_a_frame(why: NotAFrame, nth: u32) -> CallError<CaptureError> {
    match why {
        NotAFrame::Id => invalid(1, &format!("frame {nth} (from 0): a standard identifier is 0 to {FRAME_ID_MAX}")),
        NotAFrame::PastClock => invalid(1, &format!("frame {nth} (from 0) ends past the end of the session's clock")),
        NotAFrame::Internal(error) => Error::internal(error).into(),
    }
}

/// `frame` as the track of a bus of `rate` holds it.
fn payload(frame: &BusFrameOwned, rate: BusRate) -> Result<MadePayload, NotAFrame> {
    let id = CanId::standard(frame.id).ok_or(NotAFrame::Id)?;
    let data = MaxLen::new(frame.data.to_vec()).map_err(|error| NotAFrame::Internal(format!("its data does not fit: {error:?}")))?;
    let sent = FrameOwned { id, kind: FrameKind::Data, data };
    let takes = sw_can::wire::frame_time(&sent, rate).ok_or(NotAFrame::PastClock)?;
    let end = frame.at.raw().checked_add(takes.get()).ok_or(NotAFrame::PastClock)?;
    let bytes = RxFrameOwned { frame: sent, filter: None }.to_ww_bytes_owned();
    let bytes = bytes.map_err(|error| NotAFrame::Internal(format!("the frame does not encode: {error:?}")))?;
    Ok(MadePayload {
        start: frame.at,
        end: Some(SessionTime::new(Nanos::new(end))),
        bytes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(id: u16, at: i64) -> BusFrameOwned {
        BusFrameOwned {
            at: SessionTime::new(Nanos::new(at)),
            id,
            data: MaxLen::new(vec![b'S'; 8]).expect("8 bytes"),
        }
    }

    #[test]
    fn a_frame_ends_when_its_last_bit_passed() {
        let slow = payload(&frame(0x100, 1_000), BusRate::new(500_000)).ok().expect("a frame");
        let fast = payload(&frame(0x100, 1_000), BusRate::new(1_000_000)).ok().expect("a frame");
        let takes = |of: &MadePayload| of.end.expect("it has an end").raw() - of.start.raw();
        assert_eq!(takes(&slow), 2 * takes(&fast), "half the rate, twice as long");
        assert_eq!(slow.bytes, fast.bytes);
    }

    #[test]
    fn an_identifier_of_more_bits_and_an_end_past_the_clock_are_refused() {
        assert!(matches!(payload(&frame(0x800, 0), BusRate::new(500_000)), Err(NotAFrame::Id)));
        assert!(matches!(payload(&frame(0, i64::MAX), BusRate::new(500_000)), Err(NotAFrame::PastClock)));
    }
}
