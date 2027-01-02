//! Films of recorded time, drawn by the real app (PLAT-83): an agent asks for one of the demo project, the thread of the
//! films draws it on a CPU rasteriser, and its file is read back. The window draws on meanwhile.

use egui_kittest::Harness;
use eventfull_export_video::{Movie, MovieFrame};
use futures_lite::future::block_on;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::time::Duration;
use sw_actors::{Connection, Joining};
use sw_api::Scopewright as _;
use sw_api::sw_api_types::{ActorKind, Face, RunId, SeriesChannel, SessionTime, TimeRange, TrackId, TrackPair};
use sw_api::sw_picture_api::video::{
    ClipEnd, ClipInfoOwned, ClipSound, ClipStateOwned, Rendered, Rendering, SceneOwned, SceneSound, Speed, Videos as _,
};
use sw_api::sw_picture_api::{LanePicture, PictureOwned, Pictures as _, SubjectOwned, XyPicture};
use sw_api::sw_session_api::{JobStateOwned, Jobs as _, Session as _};
use sw_commands::Limits;
use wire_weaver::{CallContext, ConnectionId};
use ww_si::{Count, Millis, Nanos, Percent};

use crate::keep::{step_on, until, while_drawn};
use crate::settled::TestSession;
use crate::tabs::focused;
use crate::ui::{Settled, fixed, layered};
use crate::video_live::film_until;

type App = Harness<'static, Settled>;

/// The connection of the agent.
const AGENT: u32 = 1;
/// The size of a lane, in points.
const LANE: (u16, u16) = (480, 160);
/// Both sides of an XY view.
const SIDE: u16 = 240;
/// 30 frames a second that show a third of the time each second.
const SLOW: Rendering = Rendering {
    rate: Count::new(30),
    speed: Speed { times: 1, over: 3 },
    scale: Percent::new(100),
    sound: SceneSound::Silent,
};
/// 60 frames a second at a tenth of the speed: a film that is not done before the test looks.
const LONG: Rendering = Rendering {
    rate: Count::new(60),
    speed: Speed { times: 1, over: 10 },
    ..SLOW
};
/// Recorded time that [SLOW] shows in 9 frames, the last at 266 666 666 ns of the film.
const SHOWN: i64 = 100_000_000;
/// How far the brightness of a frame may be from its picture's on average, of 255: what the encoder loses.
const LOSS_MAX: f64 = 3.0;
/// The same where the picture has no playhead: the frame has its line, its time and the value there too.
const PLAYHEAD_LOSS_MAX: f64 = 5.0;

/// The app on the demo project in the folder `root`, with an agent that works on it.
struct Bench {
    h: App,
    session: TestSession,
    root: tempfile::TempDir,
}

/// The bench with the settings `sets`.
fn bench(sets: &'static [(&'static str, &'static str)]) -> Bench {
    let root = tempfile::tempdir().expect("a scratch folder");
    let session = TestSession::on_files("roman", [1; 16], root.path().to_owned(), Limits::default()).expect("the folder is free");
    let (builder, _state) = eventfull_headless::gpu_harness();
    let mut h: App = builder.with_size(egui::vec2(1100.0, 700.0)).build_eframe(|cc| {
        Settled::new(cc, &session, move |cx, with| scopewright::App::with_session(cx, None, fixed, with, layered(sets)))
    });
    h.run_steps(4);
    let local = CallContext::local();
    block_on(session.served().session().demo(&local, None)).expect("the demo opens");
    until(&mut h, "the demo in front", |h| focused(h, sw_timeline_ui::DEMO_NAME));
    let is_computing = || {
        let jobs = block_on(session.served().session().jobs().list(&local)).expect("the jobs");
        jobs.iter().any(|job| job.state == JobStateOwned::Running)
    };
    // each of its results ends by itself, on a busy machine later
    let mut frames = 0;
    while is_computing() {
        step_on(&mut h, &mut frames);
    }
    let commands = session.commands();
    let joining = Joining {
        name: "claude-code",
        kind: ActorKind::Agent,
        face: Face::Mcp,
        client: None,
    };
    commands.actors().join(Connection(AGENT), &joining, commands.now()).expect("the agent joins");
    Bench { h, session, root }
}

fn agent() -> CallContext {
    CallContext::local().with_connection(ConnectionId(AGENT))
}

fn at(ns: i64) -> SessionTime {
    SessionTime::new(Nanos::new(ns))
}

fn range(start: i64, length: i64) -> TimeRange {
    TimeRange { start: at(start), end: at(start + length) }
}

/// The brightness of each pixel of `rgba`.
fn brightness(rgba: &[u8]) -> Vec<f64> {
    let of = |pixel: &[u8]| 0.299 * f64::from(pixel[0]) + 0.587 * f64::from(pixel[1]) + 0.114 * f64::from(pixel[2]);
    rgba.chunks_exact(4).map(of).collect()
}

/// How far the brightness of `frame` is from that of `picture`, on average.
pub(crate) fn loss(frame: &MovieFrame, picture: &PictureOwned) -> f64 {
    let image = eframe::icon_data::from_png_bytes(&picture.png).expect("a PNG file");
    assert_eq!(frame.size, [image.width, image.height], "as large as its picture");
    let (film, still) = (brightness(&frame.rgba), brightness(&image.rgba));
    film.iter().zip(&still).map(|(film, still)| (film - still).abs()).sum::<f64>() / film.len() as f64
}

/// Each file below `folder` that is a film or a part of one.
fn films(folder: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    let paths = entries.map(|entry| entry.expect("a readable folder").path());
    paths
        .flat_map(|path| if path.is_dir() { films(&path) } else { vec![path] })
        .filter(|path| path.extension().is_some_and(|kind| kind == "mp4"))
        .collect()
}

fn why(info: &ClipInfoOwned) -> &str {
    match &info.state {
        ClipStateOwned::Failed { why } => why.as_str(),
        state => panic!("the film failed: {state:?}"),
    }
}

impl Bench {
    /// The lane named `name` of the demo project, and its run.
    fn lane(&self, name: &str) -> (TrackId, RunId) {
        let captures = self.session.commands().captures();
        let store = captures.store();
        let mut lanes = store.all_layers().into_iter().filter_map(|(track, layers)| {
            let run = layers.first()?.run;
            let described = store.described(run).ok()?;
            let id = sw_capture::eventfull_store::describe::track_def_id;
            let is_it = described.tracks.values().any(|def| id(def) == track && def.label == name);
            is_it.then_some((track, run))
        });
        lanes.next().unwrap_or_else(|| panic!("{name} is a lane of the demo"))
    }

    /// The path the demo's two filtered outputs draw.
    fn pair(&self) -> TrackPair {
        let [x, y] = ["X out", "Y out"].map(|name| {
            let (track, run) = self.lane(name);
            SeriesChannel { run, track, channel: 0 }
        });
        TrackPair { x, y }
    }

    /// The agent's picture of `what`.
    fn taken(&mut self, what: SubjectOwned) -> PictureOwned {
        let (cx, served) = (agent(), self.session.served());
        while_drawn(&mut self.h, served.picture().take(&cx, what, Percent::new(100))).expect("a picture")
    }

    /// All the time the lane of `track` holds.
    fn whole(&mut self, track: TrackId) -> TimeRange {
        let lane = LanePicture { track, span: None, width: LANE.0, height: LANE.1, theme: None };
        self.taken(SubjectOwned::Lane(lane)).about.timelines[0].range.expect("a span")
    }

    /// The middle of what the lane of `track` holds.
    fn middle(&mut self, track: TrackId) -> i64 {
        let whole = self.whole(track);
        whole.start.raw() + (whole.end.raw() - whole.start.raw()) / 2
    }

    /// The agent asks for a film.
    fn render(&mut self, scene: SceneOwned, how: Rendering) -> Rendered {
        let (cx, served) = (agent(), self.session.served());
        while_drawn(&mut self.h, served.picture().video().render(&cx, scene, how)).expect("it is drawn")
    }

    /// How the film `rendered` stands.
    fn info(&self, rendered: Rendered) -> ClipInfoOwned {
        let clips = block_on(self.session.served().picture().video().clips(&agent())).expect("the clips");
        clips.iter().find(|info| info.clip == rendered.clip).expect("the clip is listed").clone()
    }

    fn job(&self, rendered: Rendered) -> JobStateOwned {
        let cx = CallContext::local();
        block_on(self.session.served().session().jobs().one(&cx, rendered.job)).expect("its job").state
    }

    /// The film `rendered` once it is ready or failed; the window draws on until then. One call waits a minute at most, and a
    /// busy machine may draw for longer.
    fn settled(&mut self, rendered: Rendered) -> ClipInfoOwned {
        let (cx, served) = (agent(), self.session.served());
        let wait = served.picture();
        loop {
            let info = while_drawn(&mut self.h, wait.video().wait(&cx, rendered.clip, Millis::new(60_000))).expect("the clip is there");
            if !matches!(info.state, ClipStateOwned::Rendering(_)) {
                return info;
            }
        }
    }

    /// The file of the film `rendered`, to look into.
    fn movie(&self, rendered: Rendered) -> Movie<File> {
        let file = block_on(self.session.served().picture().video().file(&agent(), rendered.clip)).expect("its file");
        Movie::open(File::open(file.path.as_str()).expect("it is there")).expect("a whole film")
    }

    /// The film `rendered` draws: some of its frames are written.
    fn draws(&mut self, rendered: Rendered) {
        film_until(&mut self.h, &self.session, rendered.clip, ("the film grows", |film| film.frames.get() > 0));
    }

    fn cancel(&self, rendered: Rendered) {
        block_on(self.session.served().session().jobs().cancel(&agent(), rendered.job)).expect("its own job");
    }

    /// A film of the lane "X out" that takes long.
    fn long(&mut self) -> Rendered {
        let (track, _) = self.lane("X out");
        let whole = self.whole(track);
        let picture = LanePicture {
            track,
            span: Some(whole),
            width: LANE.0,
            height: LANE.1,
            theme: None,
        };
        self.render(SceneOwned::Lane { picture, follows: None }, LONG)
    }
}

/// The middle of `frame` of a film at 30 frames a second.
pub(crate) fn within(frame: u64) -> Duration {
    Duration::from_nanos((2 * frame + 1) * 1_000_000_000 / 60)
}

/// The recorded time that [SLOW] passes until `frame`.
fn passed(frame: i64) -> i64 {
    (frame * 1_000_000_000 / 30) / 3
}

#[test]
fn each_frame_of_an_xy_film_is_the_picture_of_its_time() {
    let mut bench = bench(&[]);
    let pair = bench.pair();
    let start = bench.middle(pair.x.track);
    let scene = SceneOwned::Xy { pair, span: range(start, SHOWN), width: SIDE, height: SIDE };
    let rendered = bench.render(scene, SLOW);
    let info = bench.settled(rendered);
    assert_eq!(info.state, ClipStateOwned::Ready(ClipEnd::Done));
    assert_eq!((info.frames.get(), info.length.get()), (9, 300_000_000));
    assert_eq!(info.size, [SIDE, SIDE]);
    assert_eq!(info.shows[0].playhead, Some(at(start)));
    assert_eq!(bench.job(rendered), JobStateOwned::Done);

    let mut movie = bench.movie(rendered);
    let frames = [0u8, 4, 8];
    let stills = frames.map(|frame| {
        let at = Some(at(start + passed(frame.into())));
        bench.taken(SubjectOwned::Xy(XyPicture { pair, at, width: SIDE, height: SIDE, theme: None }))
    });
    for (place, frame) in frames.into_iter().enumerate() {
        let shown = movie.frame(within(frame.into())).expect("a frame");
        let begins = Duration::from_nanos(u64::from(frame) * 1_000_000_000 / 30);
        assert!(
            shown.since.abs_diff(begins) < Duration::from_micros(20),
            "frame {frame} stands at {:?}",
            shown.since
        );
        let losses = stills.each_ref().map(|still| loss(&shown, still));
        assert!(losses[place] < LOSS_MAX, "frame {frame} is its picture: {losses:?}");
        let is_nearest = losses.iter().enumerate().all(|(other, loss)| other == place || *loss > losses[place]);
        assert!(is_nearest, "frame {frame} shows its own time: {losses:?}");
    }
}

#[test]
fn a_lane_that_follows_shows_the_time_around_the_playhead() {
    let mut bench = bench(&[]);
    let (track, _) = bench.lane("X out");
    let start = bench.middle(track);
    let shown = SHOWN / 5;
    let lane = |span| LanePicture {
        track,
        span: Some(span),
        width: LANE.0,
        height: LANE.1,
        theme: None,
    };
    let follows = Some(Nanos::new(shown.unsigned_abs()));
    let rendered = bench.render(SceneOwned::Lane { picture: lane(range(start, SHOWN)), follows }, SLOW);
    let info = bench.settled(rendered);
    assert_eq!(info.state, ClipStateOwned::Ready(ClipEnd::Done));
    assert_eq!(info.sounds.len(), 0, "a film without a sound");

    let frame = bench.movie(rendered).frame(within(4)).expect("the middle one");
    let middle = start + passed(4);
    let own = bench.taken(SubjectOwned::Lane(lane(range(middle - shown / 2, shown))));
    let first = bench.taken(SubjectOwned::Lane(lane(range(start, shown))));
    let (own, first) = (loss(&frame, &own), loss(&frame, &first));
    assert!(own < PLAYHEAD_LOSS_MAX, "the time around the playhead: {own}");
    assert!(own < first, "not the start of the span: {own} and {first}");
}

#[test]
fn a_film_at_the_speed_of_the_recording_has_the_sound_of_its_lane() {
    let mut bench = bench(&[]);
    let how = Rendering {
        rate: Count::new(10),
        speed: Speed::RECORDED,
        sound: SceneSound::Own,
        ..SLOW
    };
    for (name, sounds) in [("Sound", &[ClipSound::Data][..]), ("X out", &[])] {
        let (track, _) = bench.lane(name);
        let start = bench.whole(track).start.raw();
        let picture = LanePicture {
            track,
            span: Some(range(start, 2 * SHOWN)),
            width: LANE.0,
            height: LANE.1,
            theme: None,
        };
        let rendered = bench.render(SceneOwned::Lane { picture, follows: None }, how);
        let info = bench.settled(rendered);
        assert_eq!(info.state, ClipStateOwned::Ready(ClipEnd::Done), "{name}");
        assert_eq!(&info.sounds[..], sounds, "{name}");
    }
}

#[test]
fn a_cancelled_film_leaves_no_file_and_no_job_and_the_window_draws_meanwhile() {
    let mut bench = bench(&[]);
    let rendered = bench.long();
    bench.draws(rendered);
    assert_eq!(films(bench.root.path()).len(), 1, "it grows on the disk");
    for _ in 0..5 {
        let before = bench.h.ctx.cumulative_pass_nr();
        bench.h.step();
        assert!(bench.h.ctx.cumulative_pass_nr() > before, "the window draws beside it");
    }
    assert_eq!(bench.job(rendered), JobStateOwned::Running);
    bench.cancel(rendered);
    let info = bench.settled(rendered);
    assert_eq!(why(&info), "It was cancelled");
    assert_eq!(bench.job(rendered), JobStateOwned::Cancelled);
    assert_eq!(films(bench.root.path()), Vec::<PathBuf>::new());
}

#[test]
fn a_second_film_waits_for_the_first_and_one_cancelled_as_it_waits_is_never_drawn() {
    let mut bench = bench(&[]);
    let (track, _) = bench.lane("X out");
    let start = bench.middle(track);
    let picture = LanePicture {
        track,
        span: Some(range(start, SHOWN)),
        width: LANE.0,
        height: LANE.1,
        theme: None,
    };
    let short = SceneOwned::Lane { picture, follows: None };
    let first = bench.long();
    let [given_up, second] = [(); 2].map(|()| bench.render(short.clone(), SLOW));
    bench.draws(first);
    bench.cancel(given_up);
    assert_eq!(why(&bench.settled(given_up)), "It was cancelled", "while the first is drawn");
    assert_eq!(bench.job(first), JobStateOwned::Running);
    assert_eq!(bench.info(second).frames.get(), 0, "it waits");
    assert_eq!(bench.job(second), JobStateOwned::Running, "its job stands meanwhile");
    bench.cancel(first);
    let info = bench.settled(second);
    assert_eq!((info.state, info.frames.get()), (ClipStateOwned::Ready(ClipEnd::Done), 9));
    assert_eq!(films(bench.root.path()).len(), 1, "of the second alone");
}

#[test]
fn a_span_with_more_samples_than_a_view_draws_is_refused_before_a_frame() {
    let mut bench = bench(&[("timeline.xy_samples_max", "1000")]);
    let pair = bench.pair();
    let span = bench.whole(pair.x.track);
    let rendered = bench.render(SceneOwned::Xy { pair, span, width: SIDE, height: SIDE }, SLOW);
    let info = bench.settled(rendered);
    assert!(why(&info).starts_with("This view draws the first 1000 of"), "{}", why(&info));
    assert_eq!(info.frames.get(), 0);
    assert!(matches!(bench.job(rendered), JobStateOwned::Failed { .. }));
    assert_eq!(films(bench.root.path()), Vec::<PathBuf>::new());
}

#[test]
fn a_film_the_disk_is_short_for_waits_for_the_person() {
    // no disk of a test keeps a petabyte free
    let mut bench = bench(&[("data.keep_free", "1000000000000000")]);
    let (track, _) = bench.lane("X out");
    let start = bench.middle(track);
    let picture = LanePicture {
        track,
        span: Some(range(start, SHOWN)),
        width: LANE.0,
        height: LANE.1,
        theme: None,
    };
    let clips = bench.session.commands().clips();
    for goes_on in [false, true] {
        let rendered = bench.render(SceneOwned::Lane { picture, follows: None }, SLOW);
        let asks = |_: &ClipInfoOwned| clips.asking().contains(&rendered.clip);
        film_until(&mut bench.h, &bench.session, rendered.clip, ("the question", asks));
        assert_eq!(bench.info(rendered).frames.get(), 0, "no frame before the answer");
        clips.answer_room(rendered.clip, goes_on);
        let info = bench.settled(rendered);
        if goes_on {
            assert_eq!(info.state, ClipStateOwned::Ready(ClipEnd::Done));
        } else {
            assert_eq!(why(&info), "Given up, as the disk runs short");
            assert_eq!(films(bench.root.path()), Vec::<PathBuf>::new());
        }
    }
}
