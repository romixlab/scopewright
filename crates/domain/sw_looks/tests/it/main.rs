//! Lanes shown by looks: what is asked of a script, when it starts again, and what a lane says of one that does not run.

mod language;

use eventfull_store::describe::Described;
use eventfull_view::Texts;
use eventfull_view::decode::{Decoders, TrackDecoder};
use language::{Counts, Words};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use sw_api_types::{SessionId, TrackId};
use sw_capture::{Capture, Captures, Tick, TrackHints};
use sw_looks::{Chosen, Listening, Looks};
use sw_script::Language;
use sw_script_api::{ScriptId, ScriptInfoOwned, ScriptRevision, ScriptTextOwned, ScriptUse};
use sw_session_clock::SessionClock;
use ww_api::prelude::MaxLen;

const SESSION: SessionId = SessionId(1);
const SCRIPT: ScriptId = ScriptId(3);
/// Longest a test waits for an answer that has to come: only a broken test gets there.
const PATIENCE: Duration = Duration::from_secs(30);

/// A run with two tracks of frames, and the looks over them.
struct Bench {
    looks: Looks,
    counts: Arc<Counts>,
    language: Arc<dyn Language>,
    described: Arc<Described>,
    tracks: [TrackId; 2],
    woken: Receiver<()>,
    _listening: Listening,
    _capture: Capture,
}

impl Bench {
    fn new() -> Self {
        let captures = Captures::in_memory(SessionClock::new([1; 16], Tick(0))).expect("a store in memory");
        let captures = sw_can::carrying_frames(captures);
        let mut capture = captures.begin(1).expect("a run");
        let tracks = ["can0", "can1"].map(|bus| {
            let dimensions = [(sw_can::BUS_DIMENSION, bus)];
            let made = capture.add_events(&sw_can::frame_track(&dimensions), TrackHints::default());
            made.expect("a track").0
        });
        let described = captures.store().described(capture.id()).expect("the run is described");
        let (looks, (wake, woken)) = (Looks::default(), channel());
        let wake = Mutex::new(wake);
        // the test may be over when the last one comes
        let listening = looks.listen(Arc::new(move || {
            wake.lock().expect("kept").send(()).ok();
        }));
        let counts = Arc::new(Counts::default());
        Self {
            looks,
            language: Arc::new(Words(Arc::clone(&counts))),
            counts,
            described,
            tracks,
            woken,
            _listening: listening,
            _capture: capture,
        }
    }

    /// The decoder of track `at`, with the look `text` chosen for each of the first `count` tracks.
    fn decoders(&self, count: usize, text: &str) -> Decoders {
        self.chosen(self.tracks.iter().take(count).map(|track| (*track, SCRIPT, Some(script(text)))).collect())
    }

    fn chosen(&self, chosen: Vec<Chosen>) -> Decoders {
        let mut decoders = Decoders::default();
        for (track, by) in self.looks.of(SESSION, chosen, Some(&self.language)) {
            decoders.show_track(track, by);
        }
        decoders
    }

    fn decoder(&self, decoders: &Decoders, at: usize) -> TrackDecoder {
        let def = self.described.track_by_id(self.tracks[at]).expect("described");
        decoders.for_described_def(def, &self.described)
    }

    /// The first label of the item `payload` on track `at`, once the look answered.
    fn label(&self, decoders: &Decoders, at: usize, payload: &[u8]) -> String {
        let decoder = self.decoder(decoders, at);
        let before = decoders.answered();
        let plain = label(&decoder, payload);
        if !decoders.is_asking() && decoders.answered() == before {
            return plain;
        }
        while decoders.is_asking() {
            self.woken.recv_timeout(PATIENCE).expect("an answer");
        }
        label(&decoder, payload)
    }
}

fn label(decoder: &TrackDecoder, payload: &[u8]) -> String {
    let mut texts = Texts::default();
    let start = texts.list_start();
    decoder.labels(payload, 0, &mut texts);
    texts.list(texts.list_since(start)).next().unwrap_or_default().to_owned()
}

/// The look `text`, which may run.
fn script(text: &str) -> ScriptTextOwned {
    ScriptTextOwned {
        info: ScriptInfoOwned {
            script: SCRIPT,
            name: MaxLen::new("bus".to_owned()).expect("short"),
            used_as: ScriptUse::Look,
            revision: ScriptRevision(1),
            changed_by: None,
            waits: false,
            is_old: false,
        },
        text: MaxLen::new(text.to_owned()).expect("short"),
    }
}

#[test]
fn answers_stay_while_the_text_is_the_same() {
    let bench = Bench::new();
    let decoders = bench.decoders(1, "say one");
    assert_eq!(bench.label(&decoders, 0, b"a"), "one");
    // a timeline makes its decoders again after any change
    let decoders = bench.decoders(1, "say one");
    assert_eq!(label(&bench.decoder(&decoders, 0), b"a"), "one", "at once");
    assert_eq!((bench.counts.made(), bench.counts.shown()), (1, 1), "asked once");
    let decoders = bench.decoders(1, "say two");
    assert_eq!(bench.label(&decoders, 0, b"a"), "two");
    assert_eq!(bench.counts.made(), 2, "another text is another look");
}

#[test]
fn tracks_share_a_look_and_not_its_failure() {
    let bench = Bench::new();
    let decoders = bench.decoders(2, "fail at 2");
    assert_eq!(bench.label(&decoders, 0, b"good"), "shown");
    let plain = label(&bench.decoder(&Decoders::default(), 1), b"bad");
    assert_eq!(bench.label(&decoders, 1, b"bad"), plain, "plain fields");
    let fault = bench.decoder(&decoders, 1).fault();
    assert_eq!(fault.as_deref(), Some("line 2: batch 2"));
    assert_eq!(bench.label(&decoders, 0, b"other"), "shown", "the other track goes on, by a new look");
    assert_eq!(bench.decoder(&decoders, 0).fault(), None);
    assert_eq!(bench.counts.made(), 2, "the one that failed was let go");
}

#[test]
fn a_look_chosen_again_after_a_failure_runs_again() {
    let bench = Bench::new();
    let decoders = bench.decoders(1, "fail at 1");
    bench.label(&decoders, 0, b"bad");
    let decoders = bench.decoders(1, "fail at 1");
    assert!(bench.decoder(&decoders, 0).fault().is_some(), "the failure stays with the text");
    bench.looks.again(SESSION, bench.tracks[0]);
    let decoders = bench.decoders(1, "fail at 1");
    assert_eq!(bench.label(&decoders, 0, b"good"), "shown");
}

#[test]
fn a_look_that_may_not_run_is_never_asked_and_its_lane_says_why() {
    let bench = Bench::new();
    let of = |change: &dyn Fn(&mut ScriptInfoOwned)| {
        let mut script = script("say one");
        change(&mut script.info);
        Some(script)
    };
    let cases = [
        (None, "gone"),
        (of(&|info| info.waits = true), "waits for a first Run"),
        (of(&|info| info.is_old = true), "older version"),
        (of(&|info| info.used_as = ScriptUse::Decoder), "no look"),
    ];
    for (script, says) in cases {
        let decoders = bench.chosen(vec![(bench.tracks[0], SCRIPT, script)]);
        let decoder = bench.decoder(&decoders, 0);
        label(&decoder, b"a");
        let fault = decoder.fault().expect("it says why");
        assert!(fault.contains(says), "{fault}");
    }
    assert_eq!(bench.counts.made(), 0, "nothing ran");
    // the first Run came
    assert_eq!(bench.label(&bench.decoders(1, "say one"), 0, b"a"), "one");
}

#[test]
fn a_closed_project_stops_a_look_in_the_middle_of_a_batch() {
    let bench = Bench::new();
    let decoders = bench.decoders(1, "loop");
    label(&bench.decoder(&decoders, 0), b"a");
    bench.counts.wait_for_loop(PATIENCE);
    let before = bench.looks.revision();
    bench.looks.forget(SESSION);
    assert_ne!(bench.looks.revision(), before, "who shows its lanes asks again");
    while decoders.is_asking() {
        bench.woken.recv_timeout(PATIENCE).expect("the look ended");
    }
    assert_eq!(bench.decoder(&decoders, 0).fault().as_deref(), Some("stopped"));
}

#[test]
fn a_window_that_went_is_not_woken() {
    let (looks, (tell, woken)) = (Looks::default(), channel());
    let tell = Mutex::new(tell);
    let listening = looks.listen(Arc::new(move || tell.lock().expect("kept").send(()).expect("the test listens")));
    looks.moved();
    drop(listening);
    looks.moved();
    assert_eq!(woken.iter().count(), 1);
}
