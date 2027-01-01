//! The filters of the lanes through the gate (TL-380): packets and the signals of a CAN bus judged off the caller's thread,
//! kept with the project, undone, and going on with a recording.

use crate::Bench;
use crate::can_project::{DBC, ENGINE, FRAMES, receive, records, with_bus_file};
use crate::data_files::part;
use crate::packet_lane::with_capture;
use crate::project::at;
use crate::reads::everything;
use crate::record::recorded;
use crate::session::refused;
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use sw_api::Scopewright as _;
use sw_api::sw_data_api::{Data as _, NewPartOwned};
use sw_api_types::{LookupError, TapeRun, TrackId};
use sw_capture_api::Capture as _;
use sw_commands::Listening;
use sw_fake_can_bus::FakeCanBus;
use sw_script_rhai::Rhai;
use sw_session_api::{History as _, LaneFilterCount, LaneFilterInfoOwned, LaneFilters as _, Project as _, Session as _, SessionError};
use sw_settings::ScriptsSettings;
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;
use ww_can_bus::{CanId, FrameKind, FrameOwned};
use ww_si::Second;

/// Longest a test waits for a result that has to come: only a broken test gets there.
const PATIENCE: Duration = Duration::from_secs(30);

/// Tells of each new result of the filters of a bench.
struct News {
    woken: Receiver<()>,
    _listening: Listening,
}

impl News {
    /// Those of `bench`, whose expressions are read as the app reads them.
    fn of(bench: &Bench) -> Self {
        bench.commands.use_scripts(Arc::new(Rhai), ScriptsSettings::default());
        let (wake, woken) = channel();
        let wake = Mutex::new(wake);
        let listening = bench.commands.on_filters(Arc::new(move || {
            // the test may be over when the last one comes
            wake.lock().expect("no test panicked").send(()).ok();
        }));
        Self { woken, _listening: listening }
    }

    /// The one filter of `bench` once `is_there` holds for it.
    async fn until(&self, bench: &Bench, is_there: impl Fn(&LaneFilterInfoOwned) -> bool) -> LaneFilterInfoOwned {
        loop {
            let mut all = listed(bench).await;
            assert_eq!(all.len(), 1, "one filter: {all:?}");
            let one = all.remove(0);
            if is_there(&one) {
                return one;
            }
            self.woken.recv_timeout(PATIENCE).unwrap_or_else(|_| panic!("it never came, the last is {one:?}"));
        }
    }

    /// How many items match and how many there are, once `judged` of them are judged.
    async fn counted(&self, bench: &Bench, judged: u64) -> u64 {
        let is_counted = |info: &LaneFilterInfoOwned| match info.count {
            Some(LaneFilterCount::Items { judged: now, is_final, .. }) => is_final && now.get() == judged,
            _ => false,
        };
        match self.until(bench, is_counted).await.count {
            Some(LaneFilterCount::Items { matches, .. }) => matches.get(),
            other => panic!("items are counted: {other:?}"),
        }
    }
}

async fn listed(bench: &Bench) -> Vec<LaneFilterInfoOwned> {
    bench.served.session().lane_filters().list(&Bench::person()).await.expect("listed").into_inner()
}

async fn set(bench: &Bench, track: TrackId, text: &str) -> Result<(), CallError<SessionError>> {
    let text = MaxLen::new(text.to_owned()).expect("short");
    bench.served.session().lane_filters().set(&Bench::person(), track, text).await
}

#[tokio::test(start_paused = true)]
async fn packets_are_judged_in_either_language() {
    let bench = Bench::new();
    let news = News::of(&bench);
    let track = with_capture(&bench).await.track;
    // the display filters of the packets panel, a connection by its number, and an expression
    for (text, matches) in [
        ("tcp", 4),
        ("tcp.stream == 0", 2),
        ("tcp.port in [50000, 50001] && !udp", 4),
        ("not tcp", 2),
    ] {
        set(&bench, track, text).await.unwrap_or_else(|error| panic!("{text}: {error}"));
        news.until(&bench, |info| info.text.as_str() == text).await;
        assert_eq!(news.counted(&bench, 6).await, matches, "{text}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_wrong_text_says_where_and_leaves_the_filter_there_was() {
    let bench = Bench::new();
    let _news = News::of(&bench);
    let track = with_capture(&bench).await.track;
    set(&bench, track, "tcp").await.expect("set");
    let wrong = set(&bench, track, "tcp.prot == 80").await.expect_err("no such field");
    assert!(wrong.to_string().contains("byte 0"), "{wrong}");
    assert!(set(&bench, track, "  ").await.is_err(), "an empty text is no filter");
    let texts: Vec<String> = listed(&bench).await.into_iter().map(|info| info.text.into_inner()).collect();
    assert_eq!(texts, ["tcp"]);
    let lookup = LookupError::UnknownTrack;
    assert_eq!(refused(set(&bench, TrackId(1), "tcp").await), Some(SessionError::Lookup { lookup }));
}

#[tokio::test(start_paused = true)]
async fn a_series_says_that_it_takes_none() {
    let bench = Bench::new();
    let _news = News::of(&bench);
    let samples = crate::bursts::clicks(&bench).await;
    let refused = set(&bench, samples.track, "value > 1").await.expect_err("samples have no fields");
    assert!(refused.to_string().contains("series"), "{refused}");
    assert!(listed(&bench).await.is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_filter_is_undone_and_done_again() {
    let bench = Bench::new();
    let news = News::of(&bench);
    let track = with_capture(&bench).await.track;
    let (session, cx) = (bench.served.session(), Bench::person());
    set(&bench, track, "tcp").await.expect("set");
    set(&bench, track, "udp").await.expect("another");
    session.history().undo(&cx).await.expect("the second");
    news.until(&bench, |info| info.text.as_str() == "tcp").await;
    assert_eq!(news.counted(&bench, 6).await, 4);
    session.lane_filters().clear(&cx, track).await.expect("taken off");
    assert!(listed(&bench).await.is_empty());
    session.history().undo(&cx).await.expect("the taking off");
    assert_eq!(news.counted(&bench, 6).await, 4, "judged anew");
}

#[tokio::test(start_paused = true)]
async fn texts_tried_while_typing_show_on_the_lane_and_make_no_step() {
    let bench = Bench::new();
    let news = News::of(&bench);
    let track = with_capture(&bench).await.track;
    set(&bench, track, "tcp").await.expect("set");
    let first = bench.commands.try_filter(track, "udp".to_owned());
    let second = bench.commands.try_filter(track, "not tcp".to_owned());
    drop(first);
    news.until(&bench, |info| info.text.as_str() == "not tcp").await;
    assert_eq!(news.counted(&bench, 6).await, 2, "a tried text is judged");
    set(&bench, track, "not tcp").await.expect("kept");
    drop(second);
    news.until(&bench, |info| info.text.as_str() == "not tcp").await;
    bench.served.session().history().undo(&Bench::person()).await.expect("one step");
    news.until(&bench, |info| info.text.as_str() == "tcp").await;
    a_try_leaves_a_bare_lane_bare(&bench, track).await;
}

/// A try of a lane without a filter leaves it without one.
async fn a_try_leaves_a_bare_lane_bare(bench: &Bench, track: TrackId) {
    bench.served.session().lane_filters().clear(&Bench::person(), track).await.expect("taken off");
    let tried = bench.commands.try_filter(track, "udp".to_owned());
    assert_eq!(listed(bench).await.len(), 1);
    assert!(!bench.commands.keeps_filter(track));
    drop(tried);
    assert!(listed(bench).await.is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_saved_filter_is_judged_again_once_the_project_opens() {
    let bench = Bench::on_files();
    let news = News::of(&bench);
    let track = with_capture(&bench).await.track;
    set(&bench, track, "tcp").await.expect("set");
    assert_eq!(news.counted(&bench, 6).await, 4);
    let file = bench.root.path().join("net.wwt");
    bench.served.session().project().save_as(&Bench::person(), at(&file)).await.expect("saved");

    let other = Bench::on_files();
    let news = News::of(&other);
    other.served.session().open(&Bench::person(), at(&file)).await.expect("opened");
    assert_eq!(news.counted(&other, 6).await, 4);
}

/// The track of the frames recorded onto `tape`.
pub(crate) async fn frames_of(bench: &Bench, tape: TapeRun) -> TrackId {
    let is_frames = |info: &sw_capture_api::TrackInfoOwned| {
        info.track.run == tape.run && info.source.as_ref().is_some_and(|source| source.path.as_str() == FRAMES)
    };
    crate::reads::listed(bench, everything())
        .await
        .into_iter()
        .find(is_frames)
        .expect("the frames")
        .track
        .track
}

#[tokio::test(start_paused = true)]
async fn the_signals_of_a_bus_filter_its_frames_while_they_are_recorded() {
    let (bench, device) = with_bus_file(Some(DBC)).await;
    let news = News::of(&bench);
    let tape = records(&bench, FRAMES).await;
    receive(&device);
    recorded(&bench, tape, 1).await;
    let track = frames_of(&bench, tape).await;
    set(&bench, track, "id == 0x100 && Speed > 700").await.expect("the DBC file names the signal");
    receive(&device);
    recorded(&bench, tape, 2).await;
    assert_eq!(
        news.counted(&bench, 2).await,
        2,
        "800 turns a minute, and the one that came later, while it records"
    );
    // the numbers of the frames are final now
    bench.served.capture().stop(&Bench::person(), None).await.expect("it records");
    assert_eq!(news.counted(&bench, 2).await, 2);

    // the file says ten times less now: the frames are judged again
    let slower = NewPartOwned {
        replace: true,
        ..part(ENGINE, 0, &DBC.replace("0.25", "0.025"), true)
    };
    bench.served.data().put_file(&Bench::person(), slower).await.expect("put in");
    let none = |info: &LaneFilterInfoOwned| matches!(info.count, Some(LaneFilterCount::Items { matches, judged, .. }) if matches.get() == 0 && judged.get() == 2);
    news.until(&bench, none).await;
}

/// An engine with a speed of a quarter of the raw number, and a gear with names; a motor with a speed of the same name. The
/// file of the bus shows `Engine.Speed`.
const TWO_MESSAGES: &str = r#"
BO_ 291 Engine: 4 ECU
 SG_ EngineSpeed : 0|16@1+ (0.25,0) [0|16000] "rpm" ECU
 SG_ Gear : 16|8@1+ (1,0) [0|8] "" ECU
 SG_ Speed : 24|8@1+ (1,0) [0|255] "" ECU
BO_ 512 Motor: 2 ECU
 SG_ EngineSpeed : 0|16@1+ (1,0) [0|16000] "rpm" ECU
VAL_ 291 Gear 0 "Park" 1 "Drive" ;
"#;
/// Texts by whether the first frame passes them: 0x3000 / 4 is 3072 rpm, in Drive.
const OF_THE_ENGINE: [(&str, u64); 15] = [
    ("id == 0x123 && EngineSpeed > 3000", 1),
    ("Engine.EngineSpeed == 3072", 1),
    ("name == \"Engine\"", 1),
    ("Gear == \"Drive\"", 1),
    ("Gear == 1", 1),
    ("Gear != \"Park\"", 1),
    ("id in 0x100..=0x1FF && length == 4", 1),
    ("!extended", 1),
    ("id == 0x123 && EngineSpeed * 2 > 6000", 1),
    ("EngineSpeed > 3072", 0),
    ("Motor.EngineSpeed > 0", 0),
    ("Gear != 1", 0),
    ("Gear != \"Drive\"", 0),
    ("id == 0x200", 0),
    ("kind == \"remote\"", 0),
];
/// Texts by how many pass of that frame and one of the motor, which has a speed of 16 and no gear.
const OF_BOTH: [(&str, u64); 4] = [("EngineSpeed == 16", 1), ("Gear == 1", 1), ("Gear != 1", 0), ("!(Gear == 1)", 1)];

/// The first bus receives the frame `id` with `data`.
fn receive_frame(device: &FakeCanBus, id: u16, data: &[u8]) {
    let frame = FrameOwned {
        id: CanId::standard(id).expect("11 bits"),
        kind: FrameKind::Data,
        data: MaxLen::new(data.to_vec()).expect("short"),
    };
    device.buses()[0].receive(Second::milli(1_u16), frame);
}

/// Sets each of `texts` on `track` and compares how many of its `frames` pass.
async fn judged(bench: &Bench, news: &News, track: TrackId, (frames, texts): (u64, &[(&str, u64)])) {
    for (text, matches) in texts {
        set(bench, track, text).await.unwrap_or_else(|error| panic!("{text}: {error}"));
        news.until(bench, |info| info.text.as_str() == *text).await;
        assert_eq!(news.counted(bench, frames).await, *matches, "{text}");
    }
}

#[tokio::test(start_paused = true)]
async fn an_expression_judges_frames_by_identifier_and_signals() {
    let (bench, device) = with_bus_file(Some(TWO_MESSAGES)).await;
    let news = News::of(&bench);
    let tape = records(&bench, FRAMES).await;
    receive_frame(&device, 0x123, &[0x00, 0x30, 0x01, 0x00]);
    recorded(&bench, tape, 1).await;
    let track = frames_of(&bench, tape).await;
    judged(&bench, &news, track, (1, &OF_THE_ENGINE)).await;
    receive_frame(&device, 0x200, &[0x10, 0x00]);
    recorded(&bench, tape, 2).await;
    judged(&bench, &news, track, (2, &OF_BOTH)).await;
}
