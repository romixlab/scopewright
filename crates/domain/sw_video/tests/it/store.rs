//! Who sees which clip, how one ends, and where a session time is on it.

use std::path::PathBuf;
use sw_api_types::{ActorId, SessionTime};
use sw_devices::{VoiceCard, VoiceSource as _};
use sw_picture_api::video::{
    ClipEnd, ClipId, ClipSpan, ClipStateOwned, ClipTime, FILMING_MAX, SheetTimesOwned, ShownStretch, Speed, VideoError,
};
use sw_video::{Began, ClipReader as _, ClipTeller, Clips, FakeReader, FakeVoices, Looks, NewClip, Progress, Voice};
use ww_api::prelude::MaxLen;
use ww_si::{Bytes, Count, Nanos, Percent};

const SECOND: u64 = 1_000_000_000;

fn begun(clips: &Clips, by: u64) -> Result<ClipTeller, VideoError> {
    clips.begin(NewClip { by: ActorId(by), job: None })
}

fn first_frame() -> Began {
    let file = PathBuf::from("/films/Timeline.mp4");
    Began {
        title: "Timeline".to_owned(),
        file,
        size: [64, 32],
        sounds: Vec::new(),
    }
}

fn at(nanos: i64) -> SessionTime {
    SessionTime::new(Nanos::new(nanos))
}

/// A clip of 4 s: the playhead stands at 10 s for a second, then runs at double speed.
fn ready(clips: &Clips) -> ClipId {
    let teller = begun(clips, 1).expect("room");
    teller.began(first_frame());
    teller.shows(ShownStretch {
        from: Nanos::new(0),
        playhead: Some(at(10_000_000_000)),
        speed: Speed { times: 0, over: 1 },
    });
    teller.shows(ShownStretch {
        from: Nanos::new(SECOND),
        playhead: Some(at(10_000_000_000)),
        speed: Speed { times: 2, over: 1 },
    });
    teller.grew(Progress {
        length: Nanos::new(4 * SECOND),
        bytes: Bytes::new(99),
        frames: Count::new(40),
        missed: Count::new(1),
    });
    let clip = teller.clip();
    teller.ready(ClipEnd::Done);
    clip
}

#[test]
fn an_agent_sees_its_own_clips_and_a_person_all() {
    let clips = Clips::default();
    let own = begun(&clips, 1).expect("room");
    let _other = begun(&clips, 2).expect("room");
    assert_eq!(FILMING_MAX, 2);
    assert_eq!(begun(&clips, 1).err(), Some(VideoError::Busy), "two run");
    assert_eq!(clips.seen(Looks::Own(ActorId(1))).len(), 1);
    assert_eq!(clips.seen(Looks::Person).len(), 2);
    assert_eq!(clips.one(Looks::Own(ActorId(2)), own.clip()).err(), Some(VideoError::UnknownClip));
    assert_eq!(clips.readable(Looks::Person, own.clip()).err(), Some(VideoError::NotReady));
    drop(own);
    assert!(clips.seen(Looks::Own(ActorId(1))).is_empty(), "it had no frame");
    assert!(begun(&clips, 1).is_ok(), "it left its place");
}

#[test]
fn a_clip_nobody_makes_any_more_has_failed_and_wakes_who_waits() {
    let clips = Clips::default();
    let teller = begun(&clips, 1).expect("room");
    let clip = teller.clip();
    teller.began(first_frame());
    let mut settled = clips.settled(clip);
    assert_eq!(settled.try_recv(), Ok(None), "it is still being made");
    drop(teller);
    assert_eq!(settled.try_recv(), Ok(Some(())));
    let state = clips.one(Looks::Person, clip).expect("it stays listed").state;
    assert!(matches!(state, ClipStateOwned::Failed { .. }), "{state:?}");
    assert!(clips.settled(clip).try_recv().is_err(), "nothing to wait for");
}

#[test]
fn a_session_time_finds_the_first_frame_that_shows_it() {
    let clips = Clips::default();
    let clip = ready(&clips);
    let read = clips.readable(Looks::Person, clip).expect("it is ready");
    let place = |time| FakeReader.frame(&read, time, Percent::new(100)).map(|frame| (frame.at.get(), frame.playhead));
    assert_eq!(place(ClipTime::Session(at(10_000_000_000))), Ok((0, Some(at(10_000_000_000)))));
    assert_eq!(place(ClipTime::Session(at(12_000_000_000))), Ok((2 * SECOND, Some(at(12_000_000_000)))));
    assert_eq!(place(ClipTime::Session(at(12_000_000_001))), Ok((2 * SECOND + 1, Some(at(12_000_000_002)))));
    assert_eq!(place(ClipTime::Session(at(9_000_000_000))), Err(VideoError::NoSuchTime));
    assert_eq!(place(ClipTime::Session(at(16_000_000_000))), Err(VideoError::NoSuchTime), "the clip ends there");
    assert_eq!(place(ClipTime::Clip(ClipSpan::new(4 * SECOND))), Err(VideoError::NoSuchTime));
}

#[test]
fn a_sheet_spreads_its_frames_from_the_first_to_the_last() {
    let clips = Clips::default();
    let clip = ready(&clips);
    let read = clips.readable(Looks::Person, clip).expect("it is ready");
    let sheet = FakeReader.sheet(&read, &SheetTimesOwned::Even(Count::new(3)), 100).expect("a sheet");
    let times: Vec<u64> = sheet.cells.iter().map(|cell| cell.at.get()).collect();
    assert_eq!(times, [0, 2 * SECOND - 1, 4 * SECOND - 1]);
    let none = SheetTimesOwned::At(MaxLen::new(Vec::new()).expect("empty"));
    assert_eq!(FakeReader.sheet(&read, &none, 100).err(), Some(VideoError::NoSuchTime));
}

#[test]
fn a_card_is_open_only_once_the_voice_is() {
    let card = VoiceCard {
        key: "sound:mic".to_owned(),
        name: "Microphone".to_owned(),
        is_recorded: true,
    };
    let voices = FakeVoices::new(vec![card]);
    assert_eq!(voices.cards().len(), 1);
    assert_eq!(voices.opened(), 0, "to list is not to listen");
    assert!(Voice::open(&voices, "sound:gone").is_err());
    let voice = Voice::open(&voices, "sound:mic").expect("it is there");
    assert!(voice.is_recorded());
    assert_eq!(voices.opened(), 1);
}
