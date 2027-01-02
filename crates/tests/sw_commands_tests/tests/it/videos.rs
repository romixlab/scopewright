//! `picture.video` through the gate (PLAT-82, PLAT-83): who films what, who sees which clip, and what asks the person.

use crate::moved::second_session;
use crate::pictures::{OWN, seated, shown};
use crate::session::refused;
use crate::spectrogram::{sound, sound_named};
use crate::{AGENT, Bench};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use sw_actors::{Connection, Joining};
use sw_actors_api::Actors as _;
use sw_api::Scopewright as _;
use sw_api::sw_api_types::{ActorKind, AnswerOwned, ApprovalOwned, Face, GrantEnd, LookupError, TileNumber, TrackId};
use sw_commands::{FakeVideographer, FilmOf, VOICE_ANSWER_MAX, VOICES_WANTED_MAX, Viewer, VoiceAnswer, VoiceWanted};
use sw_devices::VoiceCard;
use sw_paths::{Folders, Trash};
use sw_picture_api::video::{
    ClipEnd, ClipId, ClipSound, ClipSpan, ClipStateOwned, ClipTime, FILMING_MAX, Filming, RENDERS_WAITING_MAX, Rendering, SavedSounds,
    SceneOwned, SceneSound, SheetTimesOwned, Speed, VideoError, Videos as _, WAIT_MAX,
};
use sw_picture_api::{LanePicture, PictureError, Pictures as _, SubjectOwned};
use sw_session_api::{JobStateOwned, Jobs as _, Project as _, Session as _};
use sw_video::FakeVoices;
use tokio::task::JoinHandle;
use tokio::time::Instant;
use wire_weaver::call::{CallError, ErrorKind};
use wire_weaver::{CallContext, ConnectionId};
use ww_api::prelude::MaxLen;
use ww_si::units::Byte;
use ww_si::{Count, Millis, Percent};

/// What a call that films answers.
type Started = Result<ClipId, CallError<VideoError>>;

/// What the setting `data.keep_free` leaves on the disk as it comes.
const KEPT_FREE: Count<Byte, u64> = Count::new(10 << 30);

pub(crate) const HOW: Filming = Filming {
    longest: None,
    rate: Count::new(30),
    scale: Percent::new(100),
    pointer: false,
    sound: true,
};

/// Drawn at the speed of the recording, without a sound.
pub(crate) const DRAWN: Rendering = Rendering {
    rate: Count::new(30),
    speed: Speed::RECORDED,
    scale: Percent::new(100),
    sound: SceneSound::Silent,
};

pub(crate) fn tile(number: u32) -> SubjectOwned {
    SubjectOwned::Tile(TileNumber(number))
}

/// The bench with its agent in [OWN], and the app that films.
///
/// Its disk has room, so that a save asks nothing.
pub(crate) fn filmed(bench: &Bench) -> (sw_agent::Shown, Arc<FakeVideographer>) {
    bench.commands.answer_disk_left(KEPT_FREE);
    let (seat, app) = shown(bench);
    let films = FakeVideographer::new(app);
    bench.commands.use_videographer(films.clone());
    bench.commands.use_clip_reader(Arc::new(sw_video::FakeReader));
    (seat, films)
}

/// The whole lane of `track`.
fn lane(track: TrackId) -> SceneOwned {
    let picture = LanePicture { track, span: None, width: 640, height: 200, theme: None };
    SceneOwned::Lane { picture, follows: None }
}

fn text<const MAX: usize>(text: &str) -> MaxLen<String, MAX> {
    MaxLen::new(text.to_owned()).expect("short")
}

/// Another agent, which joins the bench.
fn other_agent(bench: &Bench) -> CallContext {
    let joining = Joining {
        name: "codex",
        kind: ActorKind::Agent,
        face: Face::Mcp,
        client: None,
    };
    let now = bench.commands.clock().now();
    bench.commands.actors().join(Connection(9), &joining, now).expect("it joins");
    CallContext::local().with_connection(ConnectionId(9))
}

/// Films [tile] 1 with a voice for the caller of `cx`, on a task of its own.
pub(crate) fn voiced(bench: &Bench, cx: CallContext) -> JoinHandle<Started> {
    let served = bench.served.clone();
    tokio::spawn(async move { served.picture().video().start_with_voice(&cx, tile(1), HOW).await })
}

/// Gives the bench a sound card.
pub(crate) fn card(bench: &Bench) -> Arc<FakeVoices> {
    let card = VoiceCard {
        key: "sound:desk".to_owned(),
        name: "Desk".to_owned(),
        is_recorded: false,
    };
    let voices = Arc::new(FakeVoices::new(vec![card]));
    bench.commands.use_voices(voices.clone());
    voices
}

/// The films that wait for a microphone, once there are `count`.
pub(crate) async fn wanted(bench: &Bench, count: usize) -> Vec<VoiceWanted> {
    for _ in 0..100 {
        let wanted = bench.commands.voices_wanted();
        if wanted.len() == count {
            return wanted;
        }
        tokio::task::yield_now().await;
    }
    panic!("not {count} films wait: {:?}", bench.commands.voices_wanted());
}

/// The one question of the call of `path`, to which no lasting yes is taken, answered with yes for this once.
pub(crate) async fn asked_each_time(bench: &Bench, path: &str) -> ApprovalOwned {
    let approval = bench.pending().await.remove(0);
    assert_eq!(approval.path.as_str(), path);
    let actors = bench.served.actors();
    let always = actors.answer(&Bench::person(), approval.id, AnswerOwned::Always).await;
    assert!(always.is_err(), "no yes covers the next film");
    let session = AnswerOwned::Grant { ends: GrantEnd::SessionEnd };
    let granted = actors.answer(&Bench::person(), approval.id, session).await;
    assert!(granted.is_err(), "nor does one for the session");
    bench.approve_next().await;
    approval
}

/// The files in the folder of the agents' films.
fn agent_films(bench: &Bench) -> Vec<PathBuf> {
    let folder = Folders::under(bench.root.path().to_owned()).agent_videos();
    let files = std::fs::read_dir(folder).into_iter().flatten();
    files.map(|file| file.expect("readable").path()).collect()
}

#[tokio::test(start_paused = true)]
async fn an_agent_films_a_tile_stops_it_and_looks_at_a_sheet() {
    let bench = Bench::on_files();
    let (_seat, films) = filmed(&bench);
    let picture = bench.served.picture();
    let video = picture.video();
    let cx = Bench::agent();
    let clip = video.start(&cx, tile(1), HOW).await.expect("it runs unasked");
    let [wanted] = films.films().try_into().expect("one film");
    assert_eq!(wanted.of, FilmOf::Tile { tile: TileNumber(1), title: None });
    assert!(
        matches!(wanted.viewer, Viewer::Agent { .. }),
        "the app asks for every frame whether the agent sees it"
    );
    assert!(wanted.folder.ends_with("videos/agents"), "{:?}", wanted.folder);

    let even = SheetTimesOwned::Even(Count::new(3));
    assert_eq!(refused(video.sheet(&cx, clip, even.clone(), 600).await), Some(VideoError::NotReady));
    let listed = video.clips(&cx).await.expect("the list");
    assert_eq!(
        listed.iter().map(|info| (info.clip, &info.state)).collect::<Vec<_>>(),
        [(clip, &ClipStateOwned::Filming)]
    );

    let info = video.stop(&cx, clip).await.expect("it ends");
    assert_eq!(info.state, ClipStateOwned::Ready(ClipEnd::Done));
    assert_eq!(info.length.get(), 4_000_000_000);
    assert_eq!(video.stop(&cx, clip).await.expect("again").state, info.state, "a second stop changes nothing");
    let sheet = video.sheet(&cx, clip, even, 600).await.expect("a sheet");
    let times: Vec<u64> = sheet.cells.iter().map(|cell| cell.at.get()).collect();
    assert_eq!(times, [0, 1_999_999_999, 3_999_999_999]);
    assert_eq!(sheet.picture.size.width, 600);
}

#[tokio::test(start_paused = true)]
async fn an_agent_sees_no_clip_of_the_person_who_sees_and_stops_every_one() {
    let bench = Bench::on_files();
    let (_seat, films) = filmed(&bench);
    let picture = bench.served.picture();
    let video = picture.video();
    let (agent, person) = (Bench::agent(), Bench::person());
    let own = video.start(&agent, tile(1), HOW).await.expect("it runs");
    let persons = video.start(&person, tile(5), HOW).await.expect("a person films any tile");
    assert!(films.films()[1].folder.ends_with("videos"), "{:?}", films.films()[1].folder);
    assert_eq!(FILMING_MAX, 2);
    assert_eq!(refused(video.start(&agent, tile(1), HOW).await), Some(VideoError::Busy));

    assert_eq!(video.clips(&agent).await.expect("the list").len(), 1);
    assert_eq!(refused(video.stop(&agent, persons).await), Some(VideoError::UnknownClip));
    assert_eq!(video.clips(&person).await.expect("the list").len(), 2);
    let stopped = video.stop(&person, own).await.expect("the person stops any");
    assert_eq!(stopped.state, ClipStateOwned::Ready(ClipEnd::Stopped));
}

#[tokio::test(start_paused = true)]
async fn what_gives_no_picture_gives_no_film_and_leaves_no_clip() {
    let bench = Bench::on_files();
    let (_seat, _films) = filmed(&bench);
    let picture = bench.served.picture();
    let video = picture.video();
    let cx = Bench::agent();
    for (number, why) in [
        (4, PictureError::Private),
        (7, PictureError::Hidden),
        (99, PictureError::UnknownTile),
    ] {
        assert_eq!(
            refused(video.start(&cx, tile(number), HOW).await),
            Some(VideoError::Picture { picture: why }),
            "tile {number}"
        );
    }
    assert!(video.clips(&cx).await.expect("the list").is_empty());
    assert_eq!(refused(video.stop(&cx, ClipId(1)).await), Some(VideoError::UnknownClip));
}

#[tokio::test(start_paused = true)]
async fn a_session_without_an_app_films_nothing() {
    let bench = Bench::new();
    let _seat = seated(&bench, OWN, Arc::default());
    let refusal = bench.served.picture().video().start(&Bench::agent(), tile(1), HOW).await.expect_err("no app");
    assert_eq!(refusal.kind(), Some(ErrorKind::Unavailable), "{refusal:?}");
}

/// Every command that needs the app tells that there is none.
#[tokio::test(start_paused = true)]
async fn a_session_without_an_app_draws_nothing_and_films_no_window() {
    let bench = Bench::new();
    let picture = bench.served.picture();
    let (video, cx) = (picture.video(), Bench::person());
    let window = video.start_window(&cx, HOW).await.expect_err("no app");
    let voice = video.start_with_voice(&cx, tile(1), HOW).await.expect_err("no app");
    let drawn = video.render(&cx, lane(TrackId(1)), DRAWN).await.expect_err("no app");
    for refusal in [window, voice, drawn] {
        assert_eq!(refusal.kind(), Some(ErrorKind::Unavailable), "{refusal:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn an_agent_films_its_own_terminal_unasked() {
    let bench = Bench::on_files();
    let (_seat, films) = filmed(&bench);
    bench.served.picture().video().start(&Bench::agent(), tile(3), HOW).await.expect("it runs unasked");
    assert_eq!(films.films()[0].viewer, Viewer::Agent { own: Some(OWN) });
}

#[tokio::test(start_paused = true)]
async fn the_window_asks_each_time_and_the_question_names_the_length() {
    let bench = Bench::on_files();
    let (_seat, films) = filmed(&bench);
    let lengths = [(Some(Millis::new(30_000)), "for at most 30 s"), (None, "until it is stopped")];
    for (longest, words) in lengths {
        let served = bench.served.clone();
        let how = Filming { longest, ..HOW };
        let call = tokio::spawn(async move { served.picture().video().start_window(&Bench::agent(), how).await });
        let asked = asked_each_time(&bench, "picture.video.start_window").await;
        assert_eq!(asked.says.as_str(), format!("wants to film the whole window {words}"));
        call.await.expect("the task ends").expect("allowed");
    }
    assert!(films.films().iter().all(|film| film.of == FilmOf::Window && film.viewer == Viewer::Allowed));
    assert_eq!(films.films().len(), 2);
}

/// Another agent's terminal and a tile of no project.
#[tokio::test(start_paused = true)]
async fn a_private_tile_asks_each_time_and_is_the_one_the_person_allowed() {
    let bench = Bench::on_files();
    let (_seat, films) = filmed(&bench);
    let tiles = [
        (4, "Claude 6", None),
        (5, "Settings", None),
        (4, "Timeline", Some(PictureError::WrongTitle)),
    ];
    for (number, title, refusal) in tiles {
        let served = bench.served.clone();
        let call = tokio::spawn(async move {
            let cx = Bench::agent();
            let how = Filming { sound: false, ..HOW };
            served.picture().video().start_private_tile(&cx, text(title), TileNumber(number), how).await
        });
        let asked = asked_each_time(&bench, "picture.video.start_private_tile").await;
        assert!(asked.says.contains(title), "{:?}", asked.says);
        let begun = call.await.expect("the task ends");
        assert_eq!(begun.is_ok(), refusal.is_none(), "{title}: {begun:?}");
        assert_eq!(refused(begun), refusal.map(|picture| VideoError::Picture { picture }));
        for clip in bench.commands.clips().seen(sw_video::Looks::Person) {
            bench.served.picture().video().stop(&Bench::person(), clip.clip).await.expect("it ends");
        }
    }
    assert_eq!(films.films().len(), 3);
}

/// REC-13: a policy that lets an agent do outbound things unasked does not cover the microphone.
#[tokio::test(start_paused = true)]
async fn the_microphone_asks_each_time_and_each_answer_does_what_it_says() {
    let bench = Bench::on_files();
    let (_seat, films) = filmed(&bench);
    let voices = card(&bench);
    let answers = [
        (VoiceAnswer::Card("sound:desk".to_owned()), Some(Some("sound:desk".to_owned()))),
        (VoiceAnswer::WithoutVoice, Some(None)),
        (VoiceAnswer::NoFilm, None),
    ];
    for (answer, voice) in answers {
        let before = films.films().len();
        let call = voiced(&bench, Bench::agent());
        asked_each_time(&bench, "picture.video.start_with_voice").await;
        let film = wanted(&bench, 1).await.remove(0);
        assert_eq!((film.by, film.connection), (Bench::agent_id(), ConnectionId(AGENT.0)));
        assert_eq!((film.what, film.longest), (tile(1), HOW.longest));
        assert_eq!(films.films().len(), before, "nothing is filmed before the answer");
        bench.commands.answer_voice(film.id, answer);
        let begun = call.await.expect("the task ends");
        assert!(bench.commands.voices_wanted().is_empty());
        let filmed = films.films().split_off(before);
        assert_eq!(filmed.first().map(|film| film.voice.clone()), voice);
        match begun {
            Ok(clip) => {
                bench.served.picture().video().stop(&Bench::agent(), clip).await.expect("it ends");
            }
            Err(why) => assert_eq!(why.kind(), Some(ErrorKind::Denied), "{why:?}"),
        }
    }
    assert_eq!(voices.opened(), 0, "only the app opens a card, for the film");
}

#[tokio::test(start_paused = true)]
async fn nobody_is_asked_for_a_microphone_where_no_film_can_be() {
    let bench = Bench::on_files();
    let (_seat, films) = filmed(&bench);
    let picture = bench.served.picture();
    let (video, person) = (picture.video(), Bench::person());
    assert_eq!(refused(video.start_with_voice(&person, tile(1), HOW).await), Some(VideoError::NoMicrophone));
    bench.commands.use_voices(Arc::new(FakeVoices::new(Vec::new())));
    assert_eq!(refused(video.start_with_voice(&person, tile(1), HOW).await), Some(VideoError::NoMicrophone));
    let _voices = card(&bench);
    let hidden = video.start_with_voice(&person, tile(7), HOW).await;
    let picture = PictureError::Hidden;
    assert_eq!(refused(hidden), Some(VideoError::Picture { picture }));
    let still = Filming { rate: Count::new(0), ..HOW };
    let still = video.start_with_voice(&person, tile(1), still).await.expect_err("no rate");
    assert_eq!(still.kind(), Some(ErrorKind::Common), "{still:?}");
    assert!(bench.commands.voices_wanted().is_empty(), "no question");
    assert!(films.films().is_empty(), "no film");
}

#[tokio::test(start_paused = true)]
async fn a_question_for_a_microphone_ends_with_its_time_and_with_its_caller() {
    let bench = Bench::on_files();
    let (_seat, films) = filmed(&bench);
    let _voices = card(&bench);
    let since = Instant::now();
    let unanswered = voiced(&bench, Bench::person()).await.expect("the task ends").expect_err("no answer");
    assert_eq!(unanswered.kind(), Some(ErrorKind::Denied), "{unanswered:?}");
    let longest = u64::try_from(VOICE_ANSWER_MAX.get()).expect("a length");
    assert!(since.elapsed() >= Duration::from_nanos(longest), "{:?}", since.elapsed());

    let calls: Vec<_> = (0..VOICES_WANTED_MAX).map(|_| voiced(&bench, Bench::person())).collect();
    wanted(&bench, VOICES_WANTED_MAX).await;
    let more = voiced(&bench, Bench::person()).await.expect("the task ends");
    assert_eq!(refused(more), Some(VideoError::Busy));
    for call in calls {
        call.abort();
    }
    wanted(&bench, 0).await;
    assert!(films.films().is_empty());
}

#[tokio::test(start_paused = true)]
async fn an_agent_does_nothing_with_a_clip_of_the_person_or_of_another_agent() {
    let bench = Bench::on_files();
    let (_seat, _films) = filmed(&bench);
    let other = other_agent(&bench);
    let picture = bench.served.picture();
    let video = picture.video();
    let cx = Bench::agent();
    for owner in [Bench::person(), other] {
        let clip = video.start(&owner, tile(1), HOW).await.expect("it runs");
        assert_eq!(refused(video.stop(&cx, clip).await), Some(VideoError::UnknownClip));
        video.stop(&owner, clip).await.expect("it ends");
        assert!(video.clips(&cx).await.expect("the list").is_empty());
        let unknown = Some(VideoError::UnknownClip);
        let start = ClipTime::Clip(ClipSpan::new(0));
        assert_eq!(refused(video.wait(&cx, clip, Millis::new(1)).await), unknown);
        assert_eq!(refused(video.frame(&cx, clip, start, Percent::new(100)).await), unknown);
        assert_eq!(refused(video.sheet(&cx, clip, SheetTimesOwned::Even(Count::new(1)), 600).await), unknown);
        assert_eq!(refused(video.file(&cx, clip).await), unknown);
        assert_eq!(refused(video.save(&cx, clip, text("theirs.mp4"), SavedSounds::All).await), unknown);
        assert_eq!(refused(video.remove(&cx, clip).await), unknown);
        assert_eq!(video.clips(&owner).await.expect("the list").len(), 1, "it is still there");
        video.remove(&owner, clip).await.expect("its own");
    }
}

#[tokio::test(start_paused = true)]
async fn a_frame_is_read_and_a_file_that_is_told_is_kept() {
    let bench = Bench::on_files();
    let (_seat, _films) = filmed(&bench);
    let picture = bench.served.picture();
    let (video, cx) = (picture.video(), Bench::agent());
    let clip = video.start(&cx, tile(1), HOW).await.expect("it runs");
    assert_eq!(refused(video.file(&cx, clip).await), Some(VideoError::NotReady));
    video.stop(&cx, clip).await.expect("it ends");

    let at = |nanos| ClipTime::Clip(ClipSpan::new(nanos));
    let frame = video.frame(&cx, clip, at(1_000_000_000), Percent::new(50)).await.expect("a frame");
    assert_eq!((frame.at.get(), frame.picture.size.scale), (1_000_000_000, Percent::new(50)));
    let late = video.frame(&cx, clip, at(4_000_000_000), Percent::new(50)).await;
    assert_eq!(refused(late), Some(VideoError::NoSuchTime));
    for scale in [0, 101] {
        let none = video.frame(&cx, clip, at(0), Percent::new(scale)).await.expect_err("no scale");
        assert_eq!(none.kind(), Some(ErrorKind::Common), "{scale} %: {none:?}");
    }

    let files = agent_films(&bench);
    assert_eq!(bench.commands.clips().unwanted(), files, "nobody asked for its file yet");
    let file = video.file(&cx, clip).await.expect("its file");
    assert_eq!([PathBuf::from(file.path.as_str())], files[..]);
    assert_eq!(file.bytes.get(), std::fs::metadata(&files[0]).expect("it is there").len());
    assert!(!file.pc.is_empty());
    assert!(bench.commands.clips().unwanted().is_empty(), "it is kept");
}

#[tokio::test(start_paused = true)]
async fn a_clip_is_saved_whole_or_with_its_mix_and_replaces_nothing() {
    let bench = Bench::on_files();
    let (_seat, _films) = filmed(&bench);
    let _voices = card(&bench);
    let picture = bench.served.picture();
    let (video, cx) = (picture.video(), Bench::agent());
    let call = voiced(&bench, cx);
    bench.approve_next().await;
    let film = wanted(&bench, 1).await.remove(0);
    bench.commands.answer_voice(film.id, VoiceAnswer::Card("sound:desk".to_owned()));
    let clip = call.await.expect("the task ends").expect("it runs");
    let info = video.stop(&cx, clip).await.expect("it ends");
    assert_eq!(**info.sounds, [ClipSound::Mix, ClipSound::Data, ClipSound::Voice]);

    let save = async |path: &str, sounds| video.save(&cx, clip, text(path), sounds).await;
    let all = save("films/all", SavedSounds::All).await.expect("saved");
    let mix = save("films/mix.mp4", SavedSounds::Mix).await.expect("saved");
    assert!(mix < all, "two sounds are gone: {mix:?} of {all:?}");
    let folder = Folders::under(bench.root.path().to_owned()).projects().join("films");
    for (name, bytes) in [("all.mp4", all), ("mix.mp4", mix)] {
        assert_eq!(std::fs::metadata(folder.join(name)).expect("written").len(), bytes.get(), "{name}");
    }
    let again = save("films/mix.mp4", SavedSounds::All).await;
    assert_eq!(refused(again), Some(VideoError::NotWritten), "it is there already");
    assert_eq!(std::fs::read_dir(&folder).expect("the folder").count(), 2, "no part is left");
    let outside = bench.root.path().join("../film.mp4").display().to_string();
    let outside = save(&outside, SavedSounds::All).await;
    assert_eq!(refused(outside), Some(VideoError::PathRefused));

    bench.commands.answer_disk_left(Count::new(KEPT_FREE.get() - 1));
    let (short, ()) = tokio::join!(save("films/short", SavedSounds::Mix), bench.approve_next());
    assert_eq!(short.expect("the person said yes"), mix, "a disk that runs short asks first");
    assert!(bench.commands.clips().unwanted().is_empty(), "what was saved is kept");
}

#[tokio::test(start_paused = true)]
async fn a_clip_removed_leaves_the_list_and_its_file_goes_to_the_trash() {
    let bench = Bench::on_files();
    let (_seat, _films) = filmed(&bench);
    let picture = bench.served.picture();
    let (video, cx) = (picture.video(), Bench::agent());
    let clip = video.start(&cx, tile(1), HOW).await.expect("it runs");
    video.stop(&cx, clip).await.expect("it ends");
    let [file] = agent_films(&bench).try_into().expect("one file");
    let folders = Folders::under(bench.root.path().to_owned());
    let Trash::Folder(trash) = folders.trash() else {
        panic!("the test has a trash of its own")
    };
    // a file where the trash should be: it takes nothing
    std::fs::write(trash, "").expect("written");
    assert!(video.remove(&cx, clip).await.is_err());
    let listed = video.clips(&cx).await.expect("the list");
    assert_eq!(listed.iter().map(|info| info.clip).collect::<Vec<_>>(), [clip], "it can be removed again");
    std::fs::remove_file(trash).expect("removed");
    video.remove(&cx, clip).await.expect("its own");
    assert!(video.clips(&cx).await.expect("the list").is_empty());
    assert!(agent_films(&bench).is_empty());
    assert!(trash.join(file.file_name().expect("a name")).is_file());
    assert_eq!(refused(video.remove(&cx, clip).await), Some(VideoError::UnknownClip));
}

#[tokio::test(start_paused = true)]
async fn an_agent_draws_its_own_project_and_waits_for_the_film() {
    let bench = Bench::on_files();
    let (_seat, films) = filmed(&bench);
    let track = sound(&bench).await.track;
    let picture = bench.served.picture();
    let (video, cx) = (picture.video(), Bench::agent());
    let drawn = video.render(&cx, lane(track), DRAWN).await.expect("it runs unasked");
    let drawing = films.drawing();
    let [wanted] = &drawing[..] else {
        panic!("one film, not {}", drawing.len())
    };
    assert_eq!((wanted.job, wanted.connection), (drawn.job, cx.connection));
    let SceneOwned::Lane { picture: LanePicture { span: Some(span), .. }, .. } = wanted.scene else {
        panic!("the app is told the span of the whole lane: {:?}", wanted.scene)
    };
    assert!(span.start < span.end);

    films.draw_half(&bench.commands);
    let session = bench.served.session();
    let job = session.jobs().one(&cx, drawn.job).await.expect("listed");
    assert_eq!(
        (job.path.as_str(), job.done.get(), &job.state),
        ("picture.video.render", 500, &JobStateOwned::Running)
    );
    let still = video.wait(&cx, drawn.clip, Millis::new(10)).await.expect("no error for one not ready");
    assert_eq!(still.state, ClipStateOwned::Rendering(drawn.job));

    let since = Instant::now();
    let wait = video.wait(&cx, drawn.clip, WAIT_MAX);
    let draw = async { films.draw(&bench.commands) };
    let (ready, ()) = futures_lite::future::zip(wait, draw).await;
    assert_eq!(ready.expect("it waits").state, ClipStateOwned::Ready(ClipEnd::Done));
    assert_eq!(since.elapsed(), Duration::ZERO, "it wakes with the film");
    assert_eq!(bench.ended(drawn.job).await, JobStateOwned::Done);
}

#[tokio::test(start_paused = true)]
async fn a_wait_ends_at_its_longest() {
    let bench = Bench::on_files();
    let (_seat, _films) = filmed(&bench);
    let picture = bench.served.picture();
    let (video, cx) = (picture.video(), Bench::agent());
    let clip = video.start(&cx, tile(1), HOW).await.expect("it runs");
    for (longest, waited) in [(2_000, 2), (600_000, 60)] {
        let since = Instant::now();
        let info = video.wait(&cx, clip, Millis::new(longest)).await.expect("how it stands");
        assert_eq!(info.state, ClipStateOwned::Filming);
        let waited = Duration::from_secs(waited);
        let took = since.elapsed();
        assert!(took >= waited && took < waited + Duration::from_millis(10), "{took:?} for {longest} ms");
    }
}

#[tokio::test(start_paused = true)]
async fn what_cannot_be_drawn_is_refused_before_a_job_starts() {
    let bench = Bench::on_files();
    let (_seat, films) = filmed(&bench);
    let own = sound(&bench).await.track;
    let other = second_session(&bench).await;
    let foreign = sound_named(&bench, "foreign.wav").await.track;
    assert_eq!(bench.commands.focused(), other, "the person opened it there");
    let picture = bench.served.picture();
    let (video, cx) = (picture.video(), Bench::agent());
    let session = bench.served.session();
    let before = session.jobs().list(&cx).await.expect("the jobs");

    let lookup = LookupError::UnknownTrack;
    let unknown = Some(VideoError::Picture { picture: PictureError::Lookup { lookup } });
    assert_ne!(foreign, own, "a track of its own");
    assert_eq!(refused(video.render(&cx, lane(foreign), DRAWN).await), unknown, "a track of another project");
    let nowhere = TrackId(12_345);
    assert_eq!(refused(video.render(&cx, lane(nowhere), DRAWN).await), unknown);
    let heard = Rendering { sound: SceneSound::Of(nowhere), ..DRAWN };
    assert_eq!(refused(video.render(&cx, lane(own), heard).await), unknown, "nor is one heard");
    let picture = LanePicture { track: own, span: None, width: 4096, height: 4096, theme: None };
    let large = video.render(&cx, SceneOwned::Lane { picture, follows: None }, DRAWN).await;
    assert_eq!(refused(large), Some(VideoError::Picture { picture: PictureError::TooBig }));
    let none = Rendering { rate: Count::new(0), ..DRAWN };
    let none = video.render(&cx, lane(own), none).await.expect_err("no rate");
    assert_eq!(none.kind(), Some(ErrorKind::Common), "{none:?}");

    assert_eq!(session.jobs().list(&cx).await.expect("the jobs"), before);
    assert!(films.drawing().is_empty(), "nothing is drawn");
    assert!(video.clips(&cx).await.expect("the list").is_empty(), "no clip begins");
}

#[tokio::test(start_paused = true)]
async fn a_film_too_many_starts_no_job() {
    let bench = Bench::on_files();
    let (_seat, films) = filmed(&bench);
    let track = sound(&bench).await.track;
    let picture = bench.served.picture();
    let (video, cx) = (picture.video(), Bench::agent());
    for _ in 0..=RENDERS_WAITING_MAX {
        video.render(&cx, lane(track), DRAWN).await.expect("room");
    }
    let session = bench.served.session();
    let before = session.jobs().list(&cx).await.expect("the jobs");
    assert_eq!(refused(video.render(&cx, lane(track), DRAWN).await), Some(VideoError::Busy));
    assert_eq!(session.jobs().list(&cx).await.expect("the jobs"), before);
    assert_eq!(films.drawing().len(), RENDERS_WAITING_MAX + 1);
}

#[tokio::test(start_paused = true)]
async fn a_cancelled_job_fails_its_clip_and_leaves_no_file() {
    let bench = Bench::on_files();
    let (_seat, films) = filmed(&bench);
    let track = sound(&bench).await.track;
    let picture = bench.served.picture();
    let (video, cx) = (picture.video(), Bench::agent());
    let drawn = video.render(&cx, lane(track), DRAWN).await.expect("it runs");
    let stopped = video.stop(&cx, drawn.clip).await.expect_err("a job ends it");
    assert_eq!(stopped.kind(), Some(ErrorKind::Common), "{stopped:?}");
    bench.served.session().jobs().cancel(&cx, drawn.job).await.expect("its own");
    films.draw(&bench.commands);
    assert_eq!(bench.ended(drawn.job).await, JobStateOwned::Cancelled);
    let info = video.wait(&cx, drawn.clip, WAIT_MAX).await.expect("how it stands");
    assert!(matches!(info.state, ClipStateOwned::Failed { .. }), "{:?}", info.state);
    assert!(agent_films(&bench).is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_film_ends_with_its_caller_and_is_kept_on_the_list() {
    let bench = Bench::on_files();
    let (_seat, _films) = filmed(&bench);
    let picture = bench.served.picture();
    let (video, person) = (picture.video(), Bench::person());
    let clip = video.start(&Bench::agent(), tile(1), HOW).await.expect("it runs");
    let persons = video.start(&person, tile(1), HOW).await.expect("it runs");
    bench.commands.actors().leave(AGENT);
    let state = |clip| {
        let clips = bench.commands.clips();
        clips.one(sw_video::Looks::Person, clip).expect("on the list").state
    };
    assert_eq!(state(clip), ClipStateOwned::Ready(ClipEnd::CallerGone));
    assert_eq!(state(persons), ClipStateOwned::Filming, "that of the person goes on");
}

#[tokio::test(start_paused = true)]
async fn a_project_that_closes_ends_its_films_and_cancels_the_drawn_ones() {
    let bench = Bench::on_files();
    let (_seat, films) = filmed(&bench);
    let track = sound(&bench).await.track;
    let picture = bench.served.picture();
    let (video, person) = (picture.video(), Bench::person());
    let clip = video.start(&person, tile(1), HOW).await.expect("it runs");
    video.render(&person, lane(track), DRAWN).await.expect("it runs");
    bench.served.session().project().discard_and_close(&person).await.expect("closed");
    let info = video.wait(&person, clip, WAIT_MAX).await.expect("how it stands");
    assert_eq!(info.state, ClipStateOwned::Ready(ClipEnd::ProjectClosed));
    assert!(films.drawing().iter().all(|wanted| wanted.stop.asked()), "the app gives it up");
    assert_eq!(films.drawing().len(), 1);
}
