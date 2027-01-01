//! The logic analyzer panel, headless through `egui_kittest`, over the real command API behind its gate and the fake probe:
//! the person ticks channels, chooses the trigger, the rate and the depth, captures and cancels by clicking and typing.
//!
//! After an intended visual change: `just snapshots`, then commit the PNG under `tests/snapshots/`.

use egui::{Key, Modifiers, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use std::sync::Arc;
use sw_actors::{Actors, Settings as Grants};
use sw_api::sw_session_api::{JobInfoOwned, JobStateOwned, Jobs as _, Session as _};
use sw_commands::{Commands, Limits};
use sw_fake_logic::FakeProbe;
use sw_logic_ui::{Draft, LogicPanel};
use sw_session_host::{Clock as _, SystemClock, Threads};
use ve_basics::calls::im_promise::{Runtime, Settings as PromiseSettings, Wake};
use wire_weaver::CallContext;
use ww_self::ApiBundleOwned;
use ww_si::Second;

/// The role the probe is mounted under.
const ROLE: &str = "la0";
/// Most frames a test waits for a condition: far more than a capture through the session's threads takes.
const STEPS_MAX: usize = 10_000;
/// The made name of the person in every test and picture.
const PERSON: &str = "ada";
/// The levels of the pins while chip select, pin 0, is high and then low.
const SELECTS: [u32; 2] = [0b0001, 0b0000];
/// How many samples chip select keeps each of them.
const HELD: usize = 100;

/// The panel of the probe's analyzer, its capabilities read.
struct Bench {
    probe: Arc<FakeProbe>,
    commands: Commands,
    h: Harness<'static, LogicPanel>,
    _root: tempfile::TempDir,
}

impl Bench {
    fn new() -> Self {
        Self::of(FakeProbe::new())
    }

    /// The panel of the analyzer of `probe`.
    fn of(probe: FakeProbe) -> Self {
        let clock = Arc::new(SystemClock::new());
        let actors = Actors::new(PERSON, Grants::default(), clock.now()).expect("the person joins");
        let root = tempfile::tempdir().expect("a scratch folder");
        let folders = sw_paths::Folders::under(root.path().to_owned());
        let commands = Commands::on_files(Arc::new(actors), clock, Arc::new(Threads), folders, [1; 16], Limits::default())
            .expect("an untitled project");
        let probe = Arc::new(probe);
        let signal = SELECTS.iter().flat_map(|level| [*level; HELD]).collect();
        probe.analyzer().set_signal(Second::milli(0_u32), signal);
        commands.mount(ROLE, probe.clone()).expect("the role is free");
        let (runtime, manual) = Runtime::manual(Wake::None, PromiseSettings::default());
        let panel = LogicPanel::new(commands.caller().promises(runtime), ROLE, "logic", Draft::default());
        let frame = |panel: &mut LogicPanel, ui: &mut egui::Ui| {
            panel.logic(ui.ctx());
            panel.ui(ui);
        };
        let h = sw_ui_testkit::settled(vec2(760.0, 720.0), manual, frame, panel);
        let mut bench = Self { probe, commands, h, _root: root };
        bench.until("the settings fit", |bench| bench.is_on("Capture"));
        bench
    }

    /// Runs frames until `done`; `what` names the wait in the panic.
    fn until(&mut self, what: &str, done: impl Fn(&Self) -> bool) {
        for _ in 0..STEPS_MAX {
            if done(self) {
                return;
            }
            self.h.step();
        }
        panic!("not within {STEPS_MAX} frames: {what}");
    }

    fn says(&self, text: &str) -> bool {
        self.h.query_all_by_label_contains(text).next().is_some()
    }

    fn until_says(&mut self, text: &str) {
        self.until(text, |bench| bench.says(text));
    }

    /// Whether the control `label` is there and can be used.
    fn is_on(&self, label: &str) -> bool {
        self.h.query_by_label(label).is_some_and(|control| !control.accesskit_node().is_disabled())
    }

    fn click(&mut self, label: &str) {
        self.h.get_by_label(label).click();
        self.h.run_steps(4);
    }

    /// Types `text` in place of what `field` holds, and sets it with Enter.
    fn set(&mut self, field: &str, text: &str) {
        self.h.get_by_label(field).focus();
        self.h.run_steps(2);
        self.h.key_press_modifiers(Modifiers::COMMAND, Key::A);
        self.h.run_steps(2);
        self.h.get_by_label(field).type_text(text);
        self.h.run_steps(2);
        self.h.key_press(Key::Enter);
        self.h.run_steps(4);
    }

    /// The jobs of the session, asked past the panel.
    fn jobs(&self) -> Vec<JobInfoOwned> {
        let api = self.commands.caller();
        let listed = futures_lite::future::block_on(async { api.session().jobs().list(&CallContext::local()).await });
        listed.expect("listed").into_inner()
    }
}

#[test]
fn a_click_captures_once_the_trigger_comes() {
    let mut bench = Bench::new();
    bench.click("CS falls");
    bench.set("Samples before the trigger", "10");
    bench.set("Samples", "150");
    bench.until_says("1.5 µs");
    bench.click("Capture");
    bench.until_says("Captured");
    let jobs = bench.jobs();
    let told: Vec<_> = jobs.iter().map(|job| (job.path.as_str(), &job.state)).collect();
    assert_eq!(told, [("session.logic.capture", &JobStateOwned::Done)]);
    bench.until("the next capture can start", |bench| bench.is_on("Capture"));
    assert!(!bench.is_on("Cancel"), "nothing runs");
}

#[test]
fn a_rate_too_high_for_the_channels_shows_at_its_field() {
    let mut bench = Bench::new();
    let refused = "5 channels sample at up to 50 MHz";
    assert!(!bench.says(refused), "four channels sample at 100 MHz");
    bench.click("D4");
    bench.until_says(refused);
    assert!(!bench.is_on("Capture"), "nothing is sent that would be refused");
    bench.click("Sample rate");
    assert!(!bench.is_on("100 MHz"), "a rate for fewer channels is off");
    bench.click("50 MHz");
    bench.until("the rate fits", |bench| bench.is_on("Capture"));
    assert!(!bench.says(refused), "nothing is wrong any more");
    assert!(bench.jobs().is_empty(), "nothing was asked of the analyzer");
}

#[test]
fn a_waiting_capture_is_cancelled() {
    let mut bench = Bench::new();
    bench.probe.analyzer().hold(true);
    bench.click("Capture");
    bench.until_says("armed, waiting for the trigger");
    assert!(!bench.is_on("Capture"), "the analyzer takes one at a time");
    bench.until("it can be cancelled", |bench| bench.is_on("Cancel"));
    bench.click("Cancel");
    bench.until_says("Cancelled: nothing was kept");
    assert_eq!((bench.probe.analyzer().aborts(), bench.probe.analyzer().is_armed()), (1, false));
}

/// The model of the probe without the stream of its analyzer.
fn without_stream(model: &mut ApiBundleOwned) {
    model.root.items.retain(|item| item.ident != "streamer");
}

#[test]
fn an_analyzer_that_does_not_stream_has_the_button_off_with_the_answer_of_the_session() {
    let mut bench = Bench::of(FakeProbe::with_model(without_stream));
    bench.h.get_by_label("Stream").hover();
    bench.until_says("does not stream");
    assert!(!bench.is_on("Stream"), "the analyzer takes captures alone");
    assert!(bench.jobs().is_empty(), "asking starts nothing");
}

#[test]
fn a_stream_runs_until_it_is_cancelled() {
    let mut bench = Bench::new();
    bench.until("the session answered that it streams", |bench| bench.is_on("Stream"));
    assert!(bench.jobs().is_empty(), "asking starts nothing");
    bench.click("Sample rate");
    bench.click("50 MHz");
    bench.until("the rate is set", |bench| bench.is_on("Stream"));
    bench.click("Stream");
    bench.until("the stream is open", |bench| bench.probe.streamer().is_open());
    bench.until("it can be cancelled", |bench| bench.is_on("Cancel"));
    assert!(!bench.is_on("Capture"), "the analyzer does one at a time");
    bench.click("Cancel");
    bench.until("the device stops sending", |bench| !bench.probe.streamer().is_open());
    bench.until("the next one can start", |bench| bench.is_on("Stream"));
}

#[test]
fn a_text_that_is_no_number_stays_in_its_field_and_stops_the_capture() {
    let mut bench = Bench::new();
    bench.set("Samples", "ten");
    bench.until_says("no number of samples");
    assert!(!bench.is_on("Capture"), "it is not known how many samples are wanted");
    bench.set("Samples", "64k");
    bench.until("the depth is read", |bench| bench.is_on("Capture"));
    bench.until_says("640 µs");
}

#[test]
fn samples_before_a_trigger_need_a_trigger() {
    let mut bench = Bench::new();
    assert!(!bench.is_on("Samples before the trigger"), "nothing is waited for");
    assert!(!bench.is_on("D4 rises"), "a channel that is not captured triggers nothing");
    bench.click("SCK rises");
    assert!(bench.is_on("Samples before the trigger"));
    bench.click("SCK");
    assert!(!bench.is_on("Samples before the trigger"), "its channel was unticked");
}

#[test]
fn the_panel_looks_as_drawn() {
    let mut bench = Bench::new();
    bench.click("CS falls");
    bench.click("D4");
    bench.h.remove_cursor();
    bench.h.run_steps(30);
    bench.h.snapshot_options("panel", &sw_ui_testkit::snapshot_options());
}
