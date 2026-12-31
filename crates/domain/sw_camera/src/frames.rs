//! The frame at a time, the ones beside it, and where none is.
//!
//! Packets lie in the order they are decoded, and with pictures predicted from later ones that is not the order they show in.
//! So a read takes the packets around the time, as many as one can be away from its place, and puts them in the order shown.

use core::ops::Range;
use eventfull_core::{ItemRef, Packet, StreamMedia};
use sw_api_types::{SessionTime, TrackRef};
use sw_camera_api::{CameraErrorOwned, CameraFrame, CameraMoment};
use sw_capture::eventfull_store::StoreError;
use sw_capture::{Tick, Ticks};
use sw_capture_api::CaptureError;
use sw_reader::{ALL_TIME, PlacedItem, TrackReader};
use sw_track_reads::{Opened, TrackHost, find, tick, time, unread};
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::DeserializeShrinkWrap as _;
use ww_si::{Bytes, IndexFrom1};

/// Packets read each way of a time where each shows as it is decoded: the frame there and the one before it.
const NEAR: usize = 2;
/// Packets read each way where some show later than they are decoded. H.264 and H.265 hold back 16 at most, and as many can
/// be decoded between a frame and its place.
const NEAR_REORDERED: usize = 34;
/// How long a frame is on where neither the packets nor the stream say it: a thirtieth of a second.
const FRAME_TIME: Ticks = Ticks(33_333_333);
/// Nanoseconds of a second.
const SECOND_NS: i64 = 1_000_000_000;

/// What a read answers.
pub type Reply<T> = Result<T, CallError<CameraErrorOwned>>;

/// What the camera `track` of `session` saw at `at`.
///
/// # Errors
///
/// [CameraErrorOwned::NotACamera] for a track of anything else, a lookup error for one that is not there.
pub fn moment(session: &impl TrackHost, track: TrackRef, at: SessionTime) -> Reply<CameraMoment> {
    let placed = find(session, track).map_err(of_capture)?;
    // the clone shares the store, so no lock of the tapes is held while it reads
    let captures = session.tapes().captures().clone();
    if !super::is_camera(captures.store(), track).map_err(|error| of_capture(unread(&error)))? {
        return Err(CallError::Api(CameraErrorOwned::NotACamera));
    }
    let opened = Opened::new(&placed).map_err(of_capture)?;
    let frames = Frames::of(&opened.reader, placed.shift).map_err(|error| of_capture(unread(&error)))?;
    let frames = frames.ok_or(CallError::Api(CameraErrorOwned::NotACamera))?;
    frames.at(tick(at)).map_err(|error| of_capture(unread(&error)))
}

/// A read of a track that failed, as this area tells it.
fn of_capture(error: CallError<CaptureError>) -> CallError<CameraErrorOwned> {
    match error {
        CallError::Api(CaptureError::Lookup { lookup }) => CallError::Api(CameraErrorOwned::Lookup { lookup }),
        CallError::Api(other) => Error::unavailable(other.to_string()).into(),
        CallError::Common(error) => CallError::Common(error),
        other => Error::internal(other.to_string()).into(),
    }
}

/// The frames of a camera, read from its packets.
#[derive(Debug)]
pub struct Frames<'a, 'r> {
    reader: &'a TrackReader<'r>,
    /// How far the track's own clock is before the session's.
    shift: Ticks,
    /// What its first packet says of the stream.
    stream: Stream,
}

/// What a packet with the stream's setup says of it.
#[derive(Clone, Copy, Debug, Default)]
struct Stream {
    /// The width and height of its pictures.
    size: Option<(u32, u32)>,
    /// How long a frame is on.
    frame_time: Option<Ticks>,
    /// Every frame shows as it is decoded.
    is_in_order: bool,
}

/// A packet, without its bytes.
#[derive(Clone, Copy, Debug)]
struct Seen {
    /// Its place among the packets: its start, and which of those that start then it is.
    place: (Tick, u64),
    /// When its frame shows.
    shown: Tick,
    /// How long it says it lasts; none for a packet that does not say.
    lasts: Option<Ticks>,
    is_key: bool,
    bytes: u64,
    /// The packet that holds the setup in force for it.
    setup: Option<ItemRef>,
}

impl<'a, 'r> Frames<'a, 'r> {
    /// The frames of the packet track that `reader` reads, whose clock is `shift` before the session's. `None` where its first
    /// packet is no picture.
    ///
    /// # Errors
    ///
    /// The store's.
    pub fn of(reader: &'a TrackReader<'r>, shift: Ticks) -> Result<Option<Self>, StoreError> {
        let first = reader.items(&ALL_TIME)?.next().transpose()?;
        let stream = first.map_or(Some(Stream::default()), |first| Stream::of(&first));
        Ok(stream.map(|stream| Self { reader, shift, stream }))
    }

    /// What the camera saw at `at`.
    ///
    /// # Errors
    ///
    /// The store's.
    pub fn at(&self, at: Tick) -> Result<CameraMoment, StoreError> {
        let (first, frames) = self.around(at)?;
        // how many began by then: the last of them is the one on, where none is missing
        let begun = frames.partition_point(|frame| frame.shown <= at);
        let (past, coming) = frames.split_at(begun);
        let after = coming.first().map(|frame| frame.shown);
        let mut moment = CameraMoment { at: time(at), frame: None, before: None, after: after.map(time) };
        let Some(last) = past.last() else { return Ok(moment) };
        let before = past.iter().rev().map(|frame| frame.shown).find(|shown| *shown < last.shown);
        let end = self.end_of(last, (before, after));
        if at >= end {
            moment.before = Some(time(last.shown));
            return Ok(moment);
        }
        moment.before = before.map(time);
        let number = first.saturating_add(begun as u64);
        moment.frame = Some(self.told(last, (number, end))?);
        Ok(moment)
    }

    /// Until when `frame` is on, between the frame that began `before` it and the one `after` it.
    fn end_of(&self, frame: &Seen, (before, after): (Option<Tick>, Option<Tick>)) -> Tick {
        let from_before = || before.map(|before| Ticks(frame.shown.0.saturating_sub(before.0)));
        let time = frame.lasts.or(self.stream.frame_time).or_else(from_before).unwrap_or(FRAME_TIME);
        let alone = frame.shown.0.saturating_add(time.0);
        match after {
            // less than two frame times on: a camera that wavers, and none is missing between them
            Some(after) if after.0 < alone.saturating_add(time.0) => after,
            _ => Tick(alone),
        }
    }

    /// `frame` as an answer, the `number`th of the recording and on until `end`.
    fn told(&self, frame: &Seen, (number, end): (u64, Tick)) -> Result<CameraFrame, StoreError> {
        let own = frame.setup.map(|setup| self.reader.named(setup)).transpose()?.flatten();
        let own = own.and_then(|packet| Stream::of(&packet)?.size);
        let (width, height) = own.or(self.stream.size).unzip();
        Ok(CameraFrame {
            number: IndexFrom1::try_new(number.max(1)).expect("from 1"),
            start: time(frame.shown),
            end: time(end),
            is_key: frame.is_key,
            size: Bytes::new(frame.bytes),
            width,
            height,
        })
    }

    /// The frames around `at` in the order shown, and how many of the track are before the first of them.
    fn around(&self, at: Tick) -> Result<(u64, Vec<Seen>), StoreError> {
        let near = if self.stream.is_in_order { NEAR } else { NEAR_REORDERED };
        let mut frames = self.back(at, near)?;
        let first = frames.last().map(|frame| self.place_of(frame.place)).transpose()?;
        let from = Tick(at.0.saturating_add(1));
        for packet in self.reader.items(&(from..ALL_TIME.end))?.take(near) {
            frames.push(self.seen(&packet?));
        }
        frames.sort_by_key(|frame| (frame.shown, frame.place));
        Ok((first.unwrap_or(0), frames))
    }

    /// The last `near` packets decoded by `at`, the last first.
    fn back(&self, at: Tick, near: usize) -> Result<Vec<Seen>, StoreError> {
        let mut seen = Vec::with_capacity(near.saturating_mul(2));
        let mut next = self.reader.last_at(at)?;
        while let Some(packet) = next.take() {
            seen.push(self.seen(&packet));
            if seen.len() >= near {
                break;
            }
            next = match packet.nth.checked_sub(1) {
                Some(nth) => self.reader.item(packet.start, nth)?,
                None => packet.start.0.checked_sub(1).map(|before| self.reader.last_at(Tick(before))).transpose()?.flatten(),
            };
        }
        Ok(seen)
    }

    /// How many packets of the track are before the one at `place`.
    fn place_of(&self, (start, nth): (Tick, u64)) -> Result<u64, StoreError> {
        let before: Range<Tick> = ALL_TIME.start..start;
        Ok(self.reader.count(&before)?.get().saturating_add(nth))
    }

    /// `item` as a frame. One whose bytes are no packet still is one, damaged: it shows when it was decoded.
    fn seen(&self, item: &PlacedItem) -> Seen {
        let lasts = Some(Ticks(item.end.0.saturating_sub(item.start.0))).filter(|lasts| lasts.0 > 0);
        let place = (item.start, item.nth);
        let Ok(packet) = Packet::from_ww_bytes(&item.payload) else {
            let bytes = item.payload.len() as u64;
            return Seen {
                place,
                shown: item.start,
                lasts,
                is_key: false,
                bytes,
                setup: None,
            };
        };
        Seen {
            place,
            shown: packet.frame.map_or(item.start, |own| Tick(own.0.saturating_add(self.shift.0))),
            lasts,
            is_key: packet.keyframe,
            bytes: bytes_of(&packet),
            setup: item.lasting.map(|item| ItemRef { ordinal: packet.setup_item, ..item }),
        }
    }
}

#[cfg(test)]
impl Frames<'_, '_> {
    /// The packets as stored.
    pub(crate) fn payloads(&self) -> Vec<Vec<u8>> {
        let items = self.reader.items(&ALL_TIME).expect("readable");
        items.map(|item| item.expect("the item reads").payload).collect()
    }
}

/// The bytes of a packet, without the padding stored after them.
pub(crate) fn bytes_of(packet: &Packet<'_>) -> u64 {
    packet.padded.len().saturating_sub(eventfull_core::PACKET_PADDING) as u64
}

impl Stream {
    /// What `packet` says of its stream; `None` where it says that the stream is no video.
    fn of(packet: &PlacedItem) -> Option<Self> {
        let Ok(packet) = Packet::from_ww_bytes(&packet.payload) else {
            return Some(Self::default());
        };
        let Some(setup) = packet.setup else { return Some(Self::default()) };
        let StreamMedia::Video(video) = setup.params.media else {
            return None;
        };
        let rate = video.frame_rate.map(|rate| (i64::from(rate.num), i64::from(rate.den)));
        let frame_time = rate.filter(|(num, den)| *num > 0 && *den > 0).map(|(num, den)| Ticks(SECOND_NS * den / num));
        Some(Self {
            size: Some((video.width, video.height)),
            frame_time: frame_time.filter(|time| time.0 > 0),
            is_in_order: video.video_delay == 0,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::{Camera, FRAME, reading};

    /// Pseudo-random numbers, the same each time.
    fn numbers() -> impl Iterator<Item = i64> {
        let mut state = 0x2545_f491_4f6c_dd1d_u64;
        core::iter::repeat_with(move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state >> 1).cast_signed()
        })
    }

    #[test]
    fn at_100_random_places_the_frame_is_the_one_the_camera_counted() {
        for camera in [Camera::of_frames(200), Camera::of_frames(200).reordered()] {
            reading(&camera, |frames| {
                for at in numbers().take(100).map(|number| number % (200 * FRAME.0)) {
                    let found = frames.at(Tick(camera.start().0 + at)).expect("readable");
                    let frame = found.frame.unwrap_or_else(|| panic!("a frame at {at}"));
                    assert_eq!(frame.number.get(), (at / FRAME.0 + 1).cast_unsigned(), "at {at} of {camera:?}");
                    assert_eq!(frame.start.raw(), camera.start().0 + at / FRAME.0 * FRAME.0);
                }
            });
        }
    }

    #[test]
    fn a_step_leads_from_each_frame_to_the_next_and_back() {
        for camera in [Camera::of_frames(70), Camera::of_frames(70).reordered()] {
            reading(&camera, |frames| {
                let mut at = camera.start();
                for number in 1..=70 {
                    let found = frames.at(at).expect("readable");
                    assert_eq!(found.frame.map(|frame| frame.number.get()), Some(number));
                    assert_eq!(found.before.map(SessionTime::raw), (number > 1).then(|| at.0 - FRAME.0));
                    let Some(after) = found.after else {
                        assert_eq!(number, 70, "only the last has none after it");
                        break;
                    };
                    at = tick(after);
                }
            });
        }
    }

    #[test]
    fn no_frame_is_told_in_a_gap_nor_before_the_first_nor_after_the_last() {
        let camera = Camera::of_frames(10).without(4..7);
        reading(&camera, |frames| {
            let at = |frame: i64, more: i64| frames.at(Tick(camera.start().0 + frame * FRAME.0 + more)).expect("readable");
            let last = at(3, FRAME.0 - 1);
            assert_eq!(
                last.frame.map(|frame| frame.number.get()),
                Some(4),
                "the last before the gap is on for a frame time"
            );
            for within in [at(4, 0), at(5, 100), at(6, FRAME.0 - 1)] {
                assert_eq!(within.frame, None, "at {:?}", within.at);
                assert_eq!(within.before, last.frame.map(|frame| frame.start), "back leads to the end before the gap");
                assert_eq!(within.after, at(7, 0).frame.map(|frame| frame.start), "on leads to the end after it");
            }
            assert_eq!(at(7, 0).frame.map(|frame| frame.number.get()), Some(5), "the lost ones have no number");
            let early = at(-1, 0);
            assert_eq!((early.frame, early.before), (None, None));
            assert_eq!(early.after, at(0, 0).frame.map(|frame| frame.start));
            let late = at(10, 0);
            assert_eq!((late.frame, late.after), (None, None));
            assert_eq!(late.before, at(9, 0).frame.map(|frame| frame.start));
        });
    }

    #[test]
    fn a_camera_that_wavers_has_no_gap() {
        let camera = Camera::of_frames(5).late_by(Ticks(FRAME.0 / 2));
        reading(&camera, |frames| {
            // every second frame comes half a frame time late
            let before_late = Tick(camera.start().0 + FRAME.0 + FRAME.0 / 4);
            let found = frames.at(before_late).expect("readable").frame.expect("the first one still is on");
            assert_eq!((found.number.get(), found.end.raw()), (1, camera.start().0 + FRAME.0 + FRAME.0 / 2));
        });
    }

    #[test]
    fn a_frame_tells_its_size_and_whether_it_is_a_key() {
        let camera = Camera::of_frames(40).reordered();
        reading(&camera, |frames| {
            let of = |frame: i64| frames.at(Tick(camera.start().0 + frame * FRAME.0)).expect("readable").frame.expect("one");
            assert_eq!((of(0).is_key, of(1).is_key, of(30).is_key), (true, false, true));
            assert_eq!((of(5).width, of(5).height), (Some(640), Some(480)));
            assert!(of(0).size > of(1).size, "a key is larger");
        });
    }

    #[test]
    fn a_camera_without_a_frame_has_none_at_any_time() {
        reading(&Camera::of_frames(0), |frames| {
            let found = frames.at(Tick(0)).expect("readable");
            assert_eq!((found.frame, found.before, found.after), (None, None, None));
        });
    }
}
