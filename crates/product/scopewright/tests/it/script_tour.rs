//! A tour of a recording (SCR-13): scripts over stretches of the timeline show captions and arrange the tiles, wait for the
//! person's Next, and leave the tiles as they were, unless the person moved one.

use egui::accesskit::Role;
use egui::{Event, Modifiers, PointerButton, pos2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use futures_lite::future::block_on;
use std::sync::Arc;
use std::time::{Duration, Instant};
use sw_api::Scopewright as _;
use sw_api::sw_api_types::{RoleOwned, SessionTime, SourceRefOwned, TileNumber, TimeRange, WidgetSourceOwned};
use sw_api::sw_layouts_api::{Layouts as _, TileNodeIsOwned, TilePlaceOwned, Tiles as _, WidgetPlace};
use sw_api::sw_view_api::View as _;
use sw_script_api::entries::Entries as _;
use sw_script_api::{
    EntryPasses, EntryPlace, EntryRuns, EntryWays, EntryWhen, NewEntryOwned, NewScriptOwned, ScriptEntryStateOwned, ScriptUse, Scripts as _,
};
use wire_weaver::CallContext;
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

/// A tour in the app, and the tile it arranges.
struct Tour {
    session: TestSession,
    h: App,
    tile: TileNumber,
}

impl Tour {
    /// The app with a sound, a tile beside the timeline, and a script over each stretch, which the person agreed to.
    fn new() -> Self {
        let session = TestSession::on_clock("roman", [1; 16], Arc::new(StillClock));
        let dir = tempfile::tempdir().expect("a folder");
        let clicks = sw_sound_testkit::clicks(16, SAMPLES, &[SAMPLES / 4], 96);
        clip(&session, &dir.path().join("sound.wav"), millis(0), &clicks);
        worker_beside();
        let mut h = app_on(session.clone());
        h.run_steps(4);
        let tile = opened(&mut h, &session);
        let mut tour = Self { session, h, tile };
        let texts = [
            shows(tile, 60, "Here it starts"),
            "view.wait_next(\"Look at the dip\");\nloop { sleep(q(\"1 h\")); }".to_owned(),
            shows(tile, 60, "Here it ends"),
        ];
        for (nth, text) in texts.iter().enumerate() {
            tour.put(nth, text);
        }
        let (cx, served) = (CallContext::local(), tour.session.served());
        let scripts = served.scripts();
        let report = block_on(scripts.entries().check(&cx)).expect("read");
        block_on(scripts.entries().agree(&cx, report.list)).expect("the person agrees");
        tour.h.run_steps(4);
        tour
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
        self.play(None);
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

    /// How wide the tile is, in points.
    fn width(&mut self) -> f32 {
        let tiles = tiles(&mut self.h, &self.session);
        let place = tiles.iter().find(|place| place.tile == self.tile).expect("it is open");
        place.size.expect("it was drawn").width.into()
    }

    /// Steps until the tile is about as wide as `width`.
    fn until_wide(&mut self, what: &str, width: f32) {
        let from = Instant::now();
        while (self.width() - width).abs() > 1.5 {
            assert!(from.elapsed() < WAIT_MAX, "{what}: {} is not {width}", self.width());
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
