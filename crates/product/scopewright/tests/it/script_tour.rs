//! A tour of a recording (SCR-13): scripts over stretches of the timeline show captions and arrange the tiles, wait for the
//! person's Next, and leave the tiles as they were, unless the person moved one.

use egui::accesskit::Role;
use egui::{Event, Modifiers, PointerButton, pos2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use futures_lite::future::block_on;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::{Duration, Instant};
use sw_api::Scopewright as _;
use sw_api::sw_api_types::{RoleOwned, SessionTime, SourceRefOwned, TileNumber, TimeRange, WidgetSourceOwned};
use sw_api::sw_layouts_api::{Layouts as _, TileNodeIsOwned, TilePlaceOwned, Tiles as _, WidgetPlace};
use sw_api::sw_view_api::View as _;
use sw_script_api::entries::Entries as _;
use sw_script_api::{
    EntryPasses, EntryPlace, EntryRuns, EntryWays, EntryWhen, NewEntryOwned, NewScriptOwned, ScriptEntryStateOwned, ScriptUse, Scripts as _,
};
use sw_session_host::Clock;
use wire_weaver::CallContext;
use wire_weaver::call::BoxFuture;
use ww_api::prelude::MaxLen;
use ww_si::{Nanos, Percent};

use crate::agents::StillClock;
use crate::keep::{until, while_drawn};
use crate::scripts_run::worker_beside;
use crate::settled::TestSession;
use crate::tabs::clip;
use crate::ui::{Settled, app_on};

type App = Harness<'static, Settled>;

/// The samples of the sound on the timeline: 40 s at 48 kHz.
const SAMPLES: usize = 1_920_000;
/// The stretches of the tour, each from and to, in milliseconds. A frame of the test plays 250 ms, and the session answers
/// some frames later: each stretch, and the room between two, is many frames long.
const STRETCHES: [(i64, i64); 3] = [(2_000, 12_000), (16_000, 26_000), (30_000, 36_000)];
/// The layout a script of the tour loads.
const WIDE: &str = "wide";
/// How much wider the tile is in [WIDE], in points.
const WIDER: f32 = 200.0;
/// A time behind the first stretch and before the second, in milliseconds.
const BEHIND: i64 = 13_000;
/// Longer than the app has to show the tiles of a layout.
const SHOWN: Nanos<i64> = Nanos::new(10_000_000_000);
/// The button of the strip.
const NEXT: &str = "Next";
/// Longest a script takes to wait for the person.
const WAIT_MAX: Duration = Duration::from_secs(20);

fn millis(at: i64) -> SessionTime {
    SessionTime::new(Nanos::new(at * 1_000_000))
}

fn text<const MAX: usize>(text: &str) -> MaxLen<String, MAX> {
    MaxLen::new(text.to_owned()).expect("a short text")
}

/// A script that gives `tile` the share `percent` under the caption `said`, for as long as play is in its stretch.
fn shows(tile: TileNumber, percent: u8, said: &str) -> String {
    let tile = tile.0;
    format!(
        "on_end(|| {{ view.caption(\"\"); }});\n\
         layouts.tiles.arrange([#{{ Shares: #{{ shares: [#{{ tile: {tile}, share: q(\"{percent} %\") }}] }} }}]);\n\
         view.caption(\"{said}\");\n\
         loop {{ sleep(q(\"1 h\")); }}"
    )
}

/// A script that loads the layout [WIDE] under the caption `said`, for as long as play is in its stretch.
fn loads(said: &str) -> String {
    format!(
        "on_end(|| {{ view.caption(\"\"); }});\n\
         layouts.load(\"{WIDE}\");\n\
         view.caption(\"{said}\");\n\
         loop {{ sleep(q(\"1 h\")); }}"
    )
}

/// A session clock that stands where the test puts it.
#[derive(Default)]
struct MovedClock(AtomicI64);

impl Clock for MovedClock {
    fn now(&self) -> SessionTime {
        SessionTime::new(Nanos::new(self.0.load(Ordering::Relaxed)))
    }

    fn wall_zero(&self) -> sw_commands::Tick {
        sw_commands::Tick(0)
    }

    fn sleep_until(&self, _at: SessionTime) -> BoxFuture<'static, ()> {
        Box::pin(futures_lite::future::pending())
    }
}

/// A tour in the app, and the tile it arranges.
struct Tour {
    session: TestSession,
    h: App,
    tile: TileNumber,
    /// What the tile is headed: one laid out again has another number.
    title: String,
}

impl Tour {
    /// The app with a sound, a tile beside the timeline, and a script over each stretch, which the person agreed to.
    fn new() -> Self {
        let mut tour = Self::without_scripts(TestSession::on_clock("roman", [1; 16], Arc::new(StillClock)));
        let tile = tour.tile;
        tour.put_all(&[
            shows(tile, 60, "Here it starts"),
            "view.wait_next(\"Look at the dip\");\nloop { sleep(q(\"1 h\")); }".to_owned(),
            shows(tile, 60, "Here it ends"),
        ]);
        tour
    }

    /// The app on files under `root` at the time of `clock`: the layout [WIDE] is saved, in which the tile is wider than now, and a
    /// script over the first stretch loads it. The width of the tile there too.
    fn of_layout(root: &std::path::Path, clock: Arc<MovedClock>) -> (Self, f32) {
        let place = (root.to_owned(), sw_commands::Limits::default());
        let session = TestSession::on_files_at("roman", [1; 16], place, clock).expect("an untitled project");
        let mut tour = Self::without_scripts(session);
        tour.drags_the_edge(-WIDER);
        let wide = tour.width();
        let served = tour.session.served();
        while_drawn(&mut tour.h, served.layouts().save(&CallContext::local(), text(WIDE))).expect("a new name");
        tour.drags_the_edge(WIDER);
        tour.put_all(&[loads("Another layout")]);
        (tour, wide)
    }

    /// The app on `session` with a sound and a tile beside the timeline.
    fn without_scripts(session: TestSession) -> Self {
        let dir = tempfile::tempdir().expect("a folder");
        let clicks = sw_sound_testkit::clicks(16, SAMPLES, &[SAMPLES / 4], 96);
        clip(&session, &dir.path().join("sound.wav"), millis(0), &clicks);
        worker_beside();
        let mut h = app_on(session.clone());
        h.run_steps(4);
        let tile = opened(&mut h, &session);
        let known = tiles(&mut h, &session);
        let title = known.iter().find(|place| place.tile == tile).expect("it is open").title.to_string();
        Self { session, h, tile, title }
    }

    /// Puts each script of `texts` over its stretch, and the person agrees to all of them.
    fn put_all(&mut self, texts: &[String]) {
        for (nth, text) in texts.iter().enumerate() {
            self.put(nth, text);
        }
        let (cx, served) = (CallContext::local(), self.session.served());
        let scripts = served.scripts();
        let report = block_on(scripts.entries().check(&cx)).expect("read");
        block_on(scripts.entries().agree(&cx, report.list)).expect("the person agrees");
        self.h.run_steps(4);
    }

    /// Puts a script of `script` over the stretch `nth`.
    fn put(&mut self, nth: usize, script: &str) {
        let (cx, served) = (CallContext::local(), self.session.served());
        let scripts = served.scripts();
        let new = NewScriptOwned {
            name: text(&format!("stop {nth}")),
            used_as: ScriptUse::Program,
            text: text(script),
        };
        let script = block_on(scripts.create(&cx, new)).expect("made");
        let (from, to) = STRETCHES[nth];
        let entry = NewEntryOwned {
            place: EntryPlace::Stretch(TimeRange::new(millis(from), millis(to)).expect("a span")),
            script,
            when: EntryWhen {
                runs: EntryRuns::InPlay,
                ways: EntryWays::Forwards,
                passes: EntryPasses::Each,
            },
            settings: text(""),
        };
        block_on(scripts.entries().put(&cx, entry)).expect("put");
    }

    /// Plays from `from`, else from where it paused.
    fn play(&mut self, from: Option<i64>) {
        let served = self.session.served();
        block_on(served.view().play(&CallContext::local(), from.map(millis), None, 1)).expect("asked");
        until(&mut self.h, "it plays", plays);
    }

    fn pause(&mut self) {
        block_on(self.session.served().view().pause(&CallContext::local())).expect("asked");
        until(&mut self.h, "it pauses", |h| !plays(h));
    }

    /// Steps until play started the script of the stretch `nth`.
    fn enters(&mut self, nth: usize) {
        let session = &self.session;
        until(&mut self.h, "play is in the stretch", |_| state(session, nth) != ScriptEntryStateOwned::Idle);
    }

    /// Steps until play started the script of the stretch `nth`, and waits there until the strip shows `said`.
    fn stands_in(&mut self, nth: usize, said: &str) {
        self.enters(nth);
        // the script has all the time it needs: a pause leaves no stretch
        self.pause();
        until(&mut self.h, said, |h| h.query_by_label(said).is_some());
    }

    /// Plays on out of the stretch `nth`, and stands behind it until its script has cleaned up.
    fn leaves(&mut self, nth: usize) {
        self.leaves_from(nth, None);
    }

    /// As [Self::leaves], with a play from `from`, else from where it paused.
    fn leaves_from(&mut self, nth: usize, from: Option<i64>) {
        self.play(from);
        let session = self.session.clone();
        let is_inside = |state: &ScriptEntryStateOwned| matches!(state, ScriptEntryStateOwned::Waiting | ScriptEntryStateOwned::Running(_));
        until(&mut self.h, "play leaves the stretch", |_| !is_inside(&state(&session, nth)));
        self.pause();
        let is_ending = |state: &ScriptEntryStateOwned| matches!(state, ScriptEntryStateOwned::Ending(_));
        until(&mut self.h, "its script ends", |_| !is_ending(&state(&session, nth)));
        let state = state(&session, nth);
        let is_ended = matches!(state, ScriptEntryStateOwned::Ran(_) | ScriptEntryStateOwned::Stopped(_));
        assert!(is_ended, "{state:?}");
        self.h.run_steps(4);
    }

    /// How wide the tile is, in points; `None` while a layout that loads has not drawn it.
    fn drawn_width(&mut self) -> Option<f32> {
        let tiles = tiles(&mut self.h, &self.session);
        let place = tiles.iter().find(|place| place.title.as_str() == self.title)?;
        Some(place.size?.width.into())
    }

    /// How wide the tile is, in points.
    fn width(&mut self) -> f32 {
        self.drawn_width().expect("it is open and was drawn")
    }

    /// Steps until the tile is about as wide as `width`.
    fn until_wide(&mut self, what: &str, width: f32) {
        let from = Instant::now();
        loop {
            let now = self.drawn_width();
            if now.is_some_and(|now| (now - width).abs() <= 1.5) {
                return;
            }
            assert!(from.elapsed() < WAIT_MAX, "{what}: {now:?} is not {width}");
            self.h.step();
        }
    }

    /// The person drags the left edge of the tile by `by` points.
    fn drags_the_edge(&mut self, by: f32) {
        let width = self.width();
        let area = self.h.ctx.content_rect();
        let grip = pos2(area.right() - width, area.center().y);
        let to = pos2(grip.x + by, grip.y);
        let button = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        for event in [
            Event::PointerMoved(grip),
            button(grip, true),
            Event::PointerMoved(to),
            button(to, false),
        ] {
            self.h.event(event);
            self.h.run_steps(2);
        }
    }
}

/// How the entry over the stretch `nth` went last.
fn state(session: &TestSession, nth: usize) -> ScriptEntryStateOwned {
    let from = millis(STRETCHES[nth].0);
    let list = session.commands().script_entries();
    let is_there = |place: &Option<EntryPlace>| matches!(place, Some(EntryPlace::Stretch(range)) if range.start == from);
    list.entries.iter().find(|entry| is_there(&entry.place)).expect("on the timeline").state.clone()
}

fn plays(h: &App) -> bool {
    h.query_by_role_and_label(Role::Button, "Pause").is_some()
}

fn tiles(h: &mut App, session: &TestSession) -> Vec<TilePlaceOwned> {
    let area = session.served().layouts();
    let nodes = while_drawn(h, area.tiles().get(&CallContext::local())).expect("the app told them");
    let tiles = nodes.into_inner().into_iter().filter_map(|node| match node.is {
        TileNodeIsOwned::Tile(tile) => Some(tile),
        _ => None,
    });
    tiles.collect()
}

/// Opens the view of a device beside the timeline, over a quarter of its room; its tile. The answer names no tile to a person,
/// whose window draws it once the call is answered: it is the one that was not there before.
fn opened(h: &mut App, session: &TestSession) -> TileNumber {
    let before = tiles(h, session);
    let lanes = before.iter().find(|place| place.title.as_str() == "Timeline").expect("every project has one").tile;
    let source = WidgetSourceOwned::Device(SourceRefOwned { role: RoleOwned(text("pw0")), path: text("") });
    let (place, share) = (Some(WidgetPlace::Beside), Some(Percent::new(25)));
    let cx = CallContext::local();
    let area = session.served().layouts();
    let open = area.open_widget(&cx, text(sw_panels::DEVICE_API), Some(source), place, Some(lanes), share);
    while_drawn(h, open).expect("a known kind");
    let from = Instant::now();
    loop {
        let is_new = |place: &&TilePlaceOwned| place.size.is_some() && before.iter().all(|known| known.tile != place.tile);
        if let Some(place) = tiles(h, session).iter().find(is_new) {
            return place.tile;
        }
        assert!(from.elapsed() < WAIT_MAX, "the window draws the tile");
        h.step();
    }
}

#[test]
fn a_tour_puts_the_tiles_back_and_waits_for_next() {
    let mut tour = Tour::new();
    let before = tour.width();

    tour.play(Some(0));
    tour.stands_in(0, "Here it starts");
    assert!(tour.width() > 1.5 * before, "the script gave it more room");
    assert!(tour.h.query_by_label("Undo").is_none(), "no notice for a step of a tour");
    tour.leaves(0);
    tour.until_wide("play left the first stretch", before);
    assert!(tour.h.query_by_label("Here it starts").is_none(), "its caption went with it");

    tour.play(None);
    tour.enters(1);
    // no frame until the script waits: play stands still so long
    let from = Instant::now();
    while tour.session.commands().caption_shown().is_none_or(|caption| !caption.waits) {
        assert!(from.elapsed() < WAIT_MAX, "{:?} waits for Next", state(&tour.session, 1));
        std::thread::sleep(Duration::from_millis(1));
    }
    until(&mut tour.h, "the wait pauses play", |h| !plays(h) && h.query_by_label(NEXT).is_some());
    tour.h.get_by_label("Look at the dip");
    tour.h.run_steps(8);
    assert!(!plays(&tour.h), "play waits for the person");
    tour.h.get_by_role_and_label(Role::Button, NEXT).click();
    until(&mut tour.h, "play goes on", plays);
    assert!(tour.h.query_by_label(NEXT).is_none());

    tour.stands_in(2, "Here it ends");
    assert!(tour.width() > 1.5 * before);
    tour.leaves(2);
    tour.until_wide("the layout from before is back", before);
}

#[test]
fn a_tile_moved_by_hand_stays_after_the_tour() {
    let mut tour = Tour::new();
    let before = tour.width();
    tour.play(Some(28_000));
    tour.stands_in(2, "Here it ends");
    let arranged = tour.width();
    tour.drags_the_edge(60.0);
    let by_hand = tour.width();
    assert!((arranged - by_hand - 60.0).abs() < 10.0, "{arranged} to {by_hand}");

    tour.leaves(2);
    let after = tour.width();
    assert!((after - by_hand).abs() <= 1.5, "{after}, by hand {by_hand}, before {before}");
}

#[test]
fn a_layout_a_script_loads_goes_back_to_the_one_before() {
    let root = tempfile::tempdir().expect("a folder");
    let (mut tour, wide) = Tour::of_layout(root.path(), Arc::default());
    let before = tour.width();
    assert!(wide > before + WIDER / 2.0, "{wide} is much wider than {before}");
    tour.play(Some(0));
    tour.stands_in(0, "Another layout");
    tour.until_wide("the script loaded the layout", wide);

    // a layout has its own place of the playhead, so play starts behind the stretch
    tour.leaves_from(0, Some(BEHIND));
    tour.until_wide("the layout from before is back", before);
}

#[test]
fn a_loaded_layout_stays_once_a_tile_was_moved_by_hand() {
    let root = tempfile::tempdir().expect("a folder");
    let clock = Arc::<MovedClock>::default();
    let (mut tour, wide) = Tour::of_layout(root.path(), clock.clone());
    let before = tour.width();
    assert!(wide > before + WIDER / 2.0, "{wide} is much wider than {before}");
    tour.play(Some(0));
    tour.stands_in(0, "Another layout");
    tour.until_wide("the script loaded the layout", wide);
    clock.0.fetch_add(SHOWN.get(), Ordering::Relaxed);
    tour.h.run_steps(4);
    tour.drags_the_edge(60.0);
    let by_hand = tour.width();
    assert!((wide - 60.0 - by_hand).abs() < 10.0, "{by_hand}, before {before}");

    tour.leaves_from(0, Some(BEHIND));
    let after = tour.width();
    assert!((after - by_hand).abs() <= 1.5, "{after}, by hand {by_hand}, before {before}");
}
