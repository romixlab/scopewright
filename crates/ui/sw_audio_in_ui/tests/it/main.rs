//! The sound cards' parts of the Record panel and the toasts of their takes, headless through `egui_kittest`, over the
//! real command API behind its gate and eventfull's fake UMC202HD listed beside a hub in memory: what the person picks
//! and clicks reaches the card, and what the card does shows.
//!
//! After an intended visual change: `just snapshots`, then commit the PNG files under `tests/snapshots/`.

mod details;
mod questions;
mod set_up;
mod toasts;

use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use eventfull_audio_in::{Container, EventOwned, FakeEndpoint, FakeInput, Format, Gain, StopCauseOwned, UMC202HD_ID};
use futures_lite::future::block_on;
use std::sync::Arc;
use std::time::{Duration, Instant};
use sw_actors::{Actors, Settings as Grants};
use sw_api::sw_api_types::{DeviceKeyOwned, RoleOwned};
use sw_api::sw_devices_api::Hub as _;
use sw_audio_in::{Act, Card, Reach, Readings};
use sw_commands::{Commands, SettledTasks};
use sw_devices::{FakeHub, SOUND_KEY_PREFIX, SoundPort};
use sw_session_host::{Clock as _, SystemClock};
use ve_basics::calls::im_promise::Manual;
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;

/// The role the card is bound to.
const ROLE: &str = "audio0";

/// What the UMC202HD delivers at 96 kHz.
const AT_96K: Format = Format::int(96_000, 2, Container::bounded(32), 24).with_mask(0x3);

/// Most frames a test waits for a condition: each frame ends once the session's work it started ended, so a request
/// answers within a few frames and a read on a timer of the panel within a few hundred.
const STEPS_MAX: usize = 10_000;

/// Longest a test waits for the fake card's own thread to come to an event, such as its device gone: the thread runs
/// beside the frames, so only the wall clock bounds it.
const CARD_WAIT_MAX: Duration = Duration::from_secs(60);

/// How often a test reads the fake card again while it waits for its thread.
const CARD_READ_EVERY: Duration = Duration::from_millis(2);

/// A level in decibels.
fn db(level: f32) -> Gain {
    Gain::try_new(level).expect("finite")
}

/// A session of the person with the fake card `endpoint` under [`ROLE`], its library in a scratch folder.
struct Bench {
    api: sw_api::Caller,
    commands: Commands,
    /// The session's background work, which each frame of the harness waits for.
    tasks: Arc<SettledTasks>,
    _root: tempfile::TempDir,
}

impl Bench {
    fn new(endpoint: FakeEndpoint) -> Self {
        let clock = Arc::new(SystemClock::new());
        let actors = Actors::new("roman", Grants::default(), clock.now()).expect("the person joins");
        let tasks = Arc::new(SettledTasks::new());
        let commands = Commands::new(Arc::new(actors), clock, tasks.clone(), [1; 16]);
        let root = tempfile::tempdir().expect("a scratch folder");
        commands.use_folders(sw_paths::Folders::under(root.path().to_owned()));
        let mut input = FakeInput::new(endpoint);
        input.endpoints.push(second());
        let port = SoundPort::new(Arc::new(FakeHub::new()), Arc::new(input));
        commands.use_hub(Arc::new(port));
        let api = commands.caller();
        let (cx, role) = (CallContext::local(), RoleOwned(MaxLen::new(ROLE.to_owned()).expect("short")));
        let key = DeviceKeyOwned(MaxLen::new(format!("{SOUND_KEY_PREFIX}{UMC202HD_ID}")).expect("short"));
        block_on(api.hub().bind(&cx, role.clone(), key)).expect("the card is found");
        block_on(api.hub().connect(&cx, role)).expect("bound");
        Self { api, commands, tasks, _root: root }
    }

    /// The card as an agent reads it.
    fn card(&self) -> Card {
        match block_on(sw_audio_in::read::card(self.api.clone(), ROLE.to_owned())).expect("reads") {
            Reach::Up(card) => *card,
            other => panic!("the card is connected: {other:?}"),
        }
    }

    /// Asks `act` of the card as an agent does.
    fn act(&self, act: Act) {
        block_on(sw_audio_in::act::act(self.api.clone(), ROLE.to_owned(), act)).expect("the card takes it");
    }

    /// Waits until the card's readings show what `done` holds of them: what the card's own thread does, such as
    /// the levels of a window or the end of a take, comes beside the frames.
    fn until_card(&self, what: &str, done: impl Fn(&Readings) -> bool) {
        let start = Instant::now();
        loop {
            let read = block_on(sw_audio_in::read::readings(self.api.clone(), ROLE.to_owned())).expect("reads");
            if read.as_ref().is_some_and(&done) {
                return;
            }
            if start.elapsed() > CARD_WAIT_MAX {
                let take = read.as_ref().map(|read| (read.take.as_ref().map(|take| &take.marks), read.running()));
                panic!("{what}: not within {CARD_WAIT_MAX:?}; the take's marks, and whether it runs: {take:?}");
            }
            std::thread::sleep(CARD_READ_EVERY);
        }
    }

    /// Waits until the card's stream stopped for `cause` and, for a cause the take marks, its take holds the mark.
    fn until_stopped(&self, cause: &StopCauseOwned) {
        self.until_card(&format!("stopped for {cause:?}"), |read| {
            let stopped = read.counters.as_ref().and_then(|counters| counters.stopped.as_ref()) == Some(cause);
            let marks = read.take.as_ref().map_or(&[][..], |take| &take.marks);
            let marked = marks.iter().any(|mark| matches!(&mark.event, EventOwned::Stopped { cause: told } if told == cause));
            stopped && (marked || *cause == StopCauseOwned::Caller)
        });
    }

    /// A harness of `size` drawing `state` with `ui`; its calls run on `manual`, and each frame ends once the calls
    /// and the session's work it started ended.
    fn settled<S: 'static>(
        &self,
        size: egui::Vec2,
        manual: Manual,
        ui: impl FnMut(&mut S, &mut egui::Ui) + 'static,
        state: S,
    ) -> Harness<'static, S> {
        let h = sw_ui_testkit::settled_with(size, (manual, self.tasks.clone()), ui, state);
        h
    }
}

/// The UMC202HD's other input, an endpoint of its own.
fn second() -> FakeEndpoint {
    let mut endpoint = FakeEndpoint::umc202hd();
    endpoint.endpoint.id = "umc-second".to_owned();
    endpoint.endpoint.name = "IN 2".to_owned();
    endpoint
}

/// The UMC202HD with its gain at −12 dB on both channels.
fn turned_down() -> FakeEndpoint {
    let mut endpoint = FakeEndpoint::umc202hd();
    if let Some(volume) = &mut endpoint.state.volume {
        volume.master = db(-12.0);
        volume.channels = vec![db(-12.0); 2];
    }
    endpoint
}

/// Runs frames until `done` holds of the harness.
fn until<S>(h: &mut Harness<'_, S>, what: &str, mut done: impl FnMut(&Harness<'_, S>) -> bool) {
    for _ in 0..STEPS_MAX {
        if done(h) {
            return;
        }
        h.step();
    }
    panic!("{what}: not within {STEPS_MAX} frames");
}

/// Runs frames until the text `label` shows.
fn until_shown<S>(h: &mut Harness<'_, S>, label: &str) {
    until(h, label, |h| h.query_all_by_label_contains(label).next().is_some());
}

/// Clicks the one button named `label` and lets what it asked for end.
fn click<S>(h: &mut Harness<'_, S>, label: &str) {
    h.get_by_role_and_label(Role::Button, label).click();
    h.run_steps(6);
}
