//! The demo's data (SCR-13): the script `demo data` makes the tracks that the Rust scenes of `sw_demo` make, each compared
//! whole, and the same ones at every run.
//!
//! Both demos open through `session.demo` with the setting `start.script_tour` on. A process that knows no language for scripts
//! takes the Rust scenes.

use crate::gate::person;
use futures_lite::future::block_on;
use std::path::Path;
use std::sync::{Arc, LazyLock};
use sw_actors::{Actors, Settings as ActorSettings};
use sw_api::Scopewright as _;
use sw_api::sw_capture_api::{Capture as _, Detail, ItemFilterOwned, ItemQueryOwned, ItemViewOwned, TrackFilterOwned, TrackInfoOwned};
use sw_api::sw_session_api::{Session as _, Tapes as _};
use sw_api_types::{SessionId, SessionTime, TimeRange, TrackRef};
use sw_capture::Captures;
use sw_commands::{Commands, Served};
use sw_script::Language;
use sw_script_rhai::Rhai;
use sw_session_host::{Clock as _, SystemClock, Threads};
use sw_settings::project_keys::Base;
use sw_settings::{ScriptsSettings, Settings};
use ww_api::prelude::MaxLen;
use ww_si::Nanos;
use ww_snapshots::Resolver;

/// The snapshots a build of this workspace sees, from its `Cargo.lock` only: a CAN frame's fields are read with them.
pub(crate) static SNAPSHOTS: LazyLock<Resolver> =
    LazyLock::new(|| Resolver::offline(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..")));
/// How far a number of the script may be from that of the Rust scene: the rounding of its sums. The sound reaches about 0.8.
pub(crate) const NUMBERS_OFF_MAX: f32 = 1e-5;
/// Items of a page.
const PAGE: u16 = 200;

/// What a track is, but for its items.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Shape {
    tape: String,
    name: String,
    /// How its items lie and what each is, with the unit and the lines of a sample.
    kind: String,
    items: u64,
    /// From the start of the demo to the first item and to the last, in nanoseconds.
    reaches: Option<(i64, i64)>,
}

/// A process of its own with the setting `start.script_tour` on, whose scripts are in `language`, if it knows one.
pub(crate) fn process(language: Option<Arc<dyn Language>>) -> Commands {
    let clock = Arc::new(SystemClock::new());
    let actors = Actors::new("roman", ActorSettings::default(), clock.now()).expect("the person joins");
    let commands = Commands::new(Arc::new(actors), clock, Arc::new(Threads), [7; 16]);
    let mut settings = Settings::default();
    settings.start.script_tour = true;
    commands.use_settings(Base::new(settings, &[]));
    commands.set_snapshots(&SNAPSHOTS);
    if let Some(language) = language {
        commands.use_scripts(language, ScriptsSettings::default());
    }
    commands
}

/// The scenes of a demo in a process of its own.
pub(crate) struct Demo {
    pub(crate) served: Served,
    captures: Captures,
    /// When its first scene begins.
    pub(crate) from: i64,
    /// The tracks of its scenes, by tape and name.
    tracks: Vec<(Shape, TrackRef)>,
}

impl Demo {
    /// One whose data a script makes, or the Rust scenes.
    pub(crate) fn open(by_script: bool) -> Self {
        let commands = process(by_script.then(|| Arc::new(Rhai) as Arc<dyn Language>));
        let id = block_on(commands.clone().served().session().demo(&person(), None)).expect("the demo opens");
        Self::of(&commands, id)
    }

    /// The scenes in the session `id` of `commands`.
    pub(crate) fn of(commands: &Commands, id: SessionId) -> Self {
        let served = commands.clone().served();
        let captures = commands.captures_of(id).expect("it is open");
        let mut demo = Self { served, captures, from: 0, tracks: Vec::new() };
        demo.find();
        demo
    }

    /// Reads which tracks its tapes hold.
    fn find(&mut self) {
        let tapes = block_on(self.served.session().tapes().list(&person())).expect("readable");
        self.from = tapes.first().expect("a tape a scene").start.raw();
        // the parts are made side by side, and still lie in this order
        let names: Vec<&str> = tapes.iter().map(|tape| tape.name.as_str()).collect();
        assert_eq!(names, ["Bits", "Sound", "PWM to XY", "CAN bus"]);
        for tape in tapes.iter() {
            let filter = TrackFilterOwned { tape: Some(tape.tape), source: None, name: None };
            let page = block_on(self.served.capture().tracks(&person(), filter, None, 100)).expect("readable");
            assert!(page.next.is_none(), "a scene has a few tracks");
            // the analyses that run over the scenes may be done or not
            for info in page.tracks.iter().filter(|info| info.computed_from.is_empty()) {
                self.tracks.push((self.shape(tape.name.as_str(), info), info.track));
            }
        }
        self.tracks.sort_by(|(a, _), (b, _)| (&a.tape, &a.name).cmp(&(&b.tape, &b.name)));
    }

    fn shape(&self, tape: &str, info: &TrackInfoOwned) -> Shape {
        let summary = block_on(self.served.capture().summary(&person(), info.track, None)).expect("readable");
        let held = self.captures.store().read_run(info.track.run).expect("its run reads");
        let chain = held.chain_of(info.track.track);
        let def = chain.described().track_by_id(info.track.track).expect("it is defined");
        let since = |at: SessionTime| at.raw() - self.from;
        Shape {
            tape: tape.to_owned(),
            name: info.name.as_str().to_owned(),
            kind: format!("{:?} of {:?}", info.kind, def.items),
            items: summary.items.get(),
            reaches: summary.first.map(since).zip(summary.last.map(since)),
        }
    }

    /// Every level of a track of digital lines, the lines of a sample side by side.
    fn levels(&self, track: TrackRef) -> Vec<bool> {
        let held = self.captures.store().read_run(track.run).expect("its run reads");
        let read = held.chain_of(track.track).samples::<bool>(track.track, None).expect("its levels read");
        assert!(read.stopped.is_none(), "every chunk reads");
        read.runs.into_iter().flat_map(|run| run.values).collect()
    }

    /// Every number of a series in single precision.
    fn numbers(&self, track: TrackRef) -> Vec<f32> {
        let held = self.captures.store().read_run(track.run).expect("its run reads");
        let read = held.chain_of(track.track).samples::<f32>(track.track, None).expect("its numbers read");
        assert!(read.stopped.is_none(), "every chunk reads");
        read.runs.into_iter().flat_map(|run| run.values).collect()
    }

    /// Every item of a track of events: when it starts and ends after the start of the demo, its line and its fields.
    fn events(&self, track: TrackRef) -> Vec<(i64, Option<i64>, String, Vec<(String, String)>)> {
        let since = |at: SessionTime| at.raw() - self.from;
        let told = |item: &ItemViewOwned| {
            let fields = item.fields.as_ref().expect("asked for").iter();
            let fields = fields.map(|field| (field.name.as_str().to_owned(), field.value.as_str().to_owned()));
            (since(item.at), item.end.map(since), item.line.as_str().to_owned(), fields.collect())
        };
        let all = TimeRange::new(SessionTime::new(Nanos::new(0)), SessionTime::new(Nanos::new(i64::MAX))).expect("a range");
        let (mut events, mut after) = (Vec::new(), None);
        loop {
            let filter = ItemFilterOwned {
                types: MaxLen::new(Vec::new()).expect("every type"),
                text: None,
                field: None,
            };
            let query = ItemQueryOwned {
                track,
                range: all,
                filter,
                after,
                limit: PAGE,
                detail: Detail::Fields,
            };
            let page = block_on(self.served.capture().items(&person(), query)).expect("readable");
            events.extend(page.items.iter().map(told));
            after = page.next;
            if after.is_none() {
                return events;
            }
        }
    }
}

/// Holds `one` and `other` to the same tracks, whose numbers are at most `off_max` apart and whose levels and events are equal.
#[track_caller]
pub(crate) fn check_same(one: &Demo, other: &Demo, off_max: f32) {
    let shapes = |demo: &Demo| demo.tracks.iter().map(|(shape, _)| format!("{shape:?}")).collect::<Vec<_>>();
    assert_eq!(shapes(one), shapes(other));
    assert_eq!(one.tracks.len(), 7, "the lines, the sound, the two outputs with their filters, and the bus");
    for ((shape, a), (_, b)) in one.tracks.iter().zip(&other.tracks) {
        let name = format!("{} of {}", shape.name, shape.tape);
        match (shape.tape.as_str(), shape.name.as_str()) {
            ("Bits", _) | (_, "PWM X" | "PWM Y") => {
                let (a, b) = (one.levels(*a), other.levels(*b));
                assert_eq!(a.len(), b.len(), "{name}");
                let apart = a.iter().zip(&b).filter(|(a, b)| a != b).count();
                let first = a.iter().zip(&b).position(|(a, b)| a != b);
                assert_eq!(apart, 0, "{name}: levels that differ, the first at {first:?} of {}", a.len());
            }
            ("CAN bus", _) => {
                let (a, b) = (one.events(*a), other.events(*b));
                assert!(!a.is_empty(), "{name} has frames");
                assert_eq!(a.len(), b.len(), "{name}");
                let first = a.iter().zip(&b).find(|(a, b)| a != b);
                assert!(first.is_none(), "{name}: {first:?}");
            }
            _ => {
                let (a, b) = (one.numbers(*a), other.numbers(*b));
                assert_eq!(a.len(), b.len(), "{name}");
                assert!(a.iter().any(|number| number.abs() > 0.1), "{name} is no silence");
                let off = a.iter().zip(&b).map(|(a, b)| (a - b).abs()).enumerate();
                let most = off.max_by(|(_, a), (_, b)| a.total_cmp(b)).expect("it has samples");
                assert!(most.1 <= off_max, "{name}: the sample {} is {} off", most.0, most.1);
            }
        }
    }
}

#[test]
fn the_script_makes_each_track_of_the_rust_scenes() {
    check_same(&Demo::open(true), &Demo::open(false), NUMBERS_OFF_MAX);
}

#[test]
fn the_script_makes_the_same_tracks_at_every_run() {
    check_same(&Demo::open(true), &Demo::open(true), 0.0);
}
