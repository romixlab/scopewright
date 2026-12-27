//! Who sees which clip, how one ends, which files stay, the question about the disk, and where a session time is on a clip.

use std::path::{Path, PathBuf};
use sw_api_types::{ActorId, SessionTime};
use sw_devices::{VoiceCard, VoiceSource as _};
use sw_picture_api::video::{
    CLIPS_MAX, ClipEnd, ClipId, ClipSpan, ClipStateOwned, ClipTime, FILMING_MAX, SheetTimesOwned, ShownStretch, Speed, VideoError,
};
use sw_video::{
    Began, ClipReader as _, ClipTeller, Clips, Disk as _, DiskWatch, FREE_MIN, FakeDisk, FakeReader, FakeVoices, Looks, NewClip, Progress,
    Room, RoomSaid, Voice,
};
use ww_api::prelude::MaxLen;
use ww_si::{Bytes, Count, Nanos, Percent};

const SECOND: u64 = 1_000_000_000;

fn begun(clips: &Clips, by: u64) -> Result<ClipTeller, VideoError> {
    clips.begin(NewClip { by: ActorId(by), job: None, stays: ActorId(by) == PERSON })
}

/// The person among the actors; the others are agents.
const PERSON: ActorId = ActorId(9);

/// A clip of `by` with the whole file `/films/NAME.mp4`.
fn filmed(clips: &Clips, by: ActorId, name: &str) -> ClipId {
    let teller = begun(clips, by.0).expect("room");
    teller.began(Began { file: file(name), ..first_frame() });
    let clip = teller.clip();
    teller.ready(ClipEnd::Done);
    clip
}

fn file(name: &str) -> PathBuf {
    PathBuf::from(format!("/films/{name}.mp4"))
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

#[test]
fn a_file_is_told_to_who_sees_the_clip_once_it_is_whole() {
    let clips = Clips::default();
    let teller = begun(&clips, 1).expect("room");
    let clip = teller.clip();
    let own = Looks::Own(ActorId(1));
    teller.began(first_frame());
    assert_eq!(clips.file(own, clip), Err(VideoError::NotReady));
    teller.ready(ClipEnd::Done);
    assert_eq!(clips.file(Looks::Own(ActorId(2)), clip), Err(VideoError::UnknownClip));
    assert_eq!(clips.unwanted(), [file("Timeline")], "a refusal keeps nothing");
    assert_eq!(clips.file(own, clip), Ok(file("Timeline")));
    assert!(clips.unwanted().is_empty(), "somebody asked for it");
}

#[test]
fn only_the_files_of_agents_that_nobody_wanted_go() {
    let clips = Clips::default();
    filmed(&clips, PERSON, "person");
    filmed(&clips, ActorId(1), "looked at");
    let clicked = filmed(&clips, ActorId(1), "clicked");
    clips.keep(clicked);
    let failed = begun(&clips, 1).expect("room");
    failed.began(Began { file: file("failed"), ..first_frame() });
    failed.failed("the disk");
    let made = begun(&clips, 1).expect("room");
    made.began(Began { file: file("being made"), ..first_frame() });
    assert_eq!(clips.unwanted(), [file("looked at")]);
}

#[test]
fn a_clip_that_left_the_list_is_still_unwanted_until_somebody_keeps_it() {
    let clips = Clips::default();
    let first = filmed(&clips, ActorId(1), "first");
    filmed(&clips, PERSON, "person");
    for n in 0..CLIPS_MAX {
        let later = filmed(&clips, ActorId(1), &n.to_string());
        clips.keep(later);
    }
    assert_eq!(clips.one(Looks::Person, first).err(), Some(VideoError::UnknownClip), "it left the list");
    assert_eq!(clips.unwanted(), [file("first")], "the person's left too, and its file stays");
    clips.keep(first);
    assert!(clips.unwanted().is_empty());
}

#[test]
fn only_who_began_a_clip_takes_it_off() {
    let clips = Clips::default();
    let clip = filmed(&clips, ActorId(1), "a");
    assert_eq!(clips.own_file(ActorId(2), clip), Err(VideoError::UnknownClip));
    assert_eq!(clips.own_file(PERSON, clip), Err(VideoError::UnknownClip), "seen is not begun");
    clips.take_off(PERSON, clip);
    assert_eq!(clips.own_file(ActorId(1), clip), Ok(file("a")), "it is still there");
    assert_eq!(clips.unwanted(), [file("a")], "until the trash took its file");
    clips.take_off(ActorId(1), clip);
    assert!(clips.seen(Looks::Person).is_empty());
    assert!(clips.unwanted().is_empty(), "its file is in the trash");
    let made = begun(&clips, 1).expect("room");
    made.began(first_frame());
    assert_eq!(clips.own_file(ActorId(1), made.clip()), Err(VideoError::NotReady));
}

#[test]
fn the_question_about_the_disk_comes_once_and_its_answer_holds() {
    let gib = |n: u64| Bytes::new(n << 30);
    let disk = FakeDisk::new(gib(9));
    let mut watch = DiskWatch::new(gib(10));
    let clips = Clips::default();
    let teller = begun(&clips, 1).expect("room");
    let mut look = || {
        let room = watch.look(disk.free(Path::new("/films")));
        if room == Room::Ask {
            teller.ask_room();
        }
        room
    };
    clips.answer_room(teller.clip(), false);
    assert_eq!(teller.room_said(), RoomSaid::Nothing, "nobody asked yet");
    assert_eq!(look(), Room::Ask, "a film that starts short of room asks at once");
    assert_eq!(clips.asking(), [teller.clip()]);
    clips.answer_room(teller.clip(), true);
    disk.leave(gib(2));
    assert_eq!(look(), Room::Enough);
    teller.ask_room();
    assert!(clips.asking().is_empty(), "it is asked once");
    clips.answer_room(teller.clip(), false);
    assert_eq!(teller.room_said(), RoomSaid::GoOn, "the first answer holds");
    disk.leave(FREE_MIN);
    assert_eq!(look(), Room::Full, "down to the last room");
}

#[test]
fn a_clip_that_ends_takes_its_question_with_it() {
    let clips = Clips::default();
    let ends = begun(&clips, 1).expect("room");
    let goes_on = begun(&clips, 2).expect("room");
    for teller in [&ends, &goes_on] {
        teller.began(first_frame());
        teller.ask_room();
    }
    assert_eq!(clips.asking(), [ends.clip(), goes_on.clip()]);
    ends.ready(ClipEnd::Done);
    assert_eq!(clips.asking(), [goes_on.clip()]);
    clips.answer_room(goes_on.clip(), false);
    assert_eq!(goes_on.room_said(), RoomSaid::Stop);
}
