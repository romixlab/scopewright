//! The shipped start page as a script (SCR-13), in the place of the demo loop (PLAT-56): it draws the word, a click, a key and a
//! scroll pause it, Stop puts it back to its start, and one that fails leaves the plain page.
//!
//! The commands run on a real clock and on threads of their own, as in the app. The script of the picture has a time of its own,
//! so the picture does not depend on them.

use super::sound::press_with;
use super::{PERSON, State, harness_stepped};
use crate::demo::SNAPSHOTS;
use crate::session::TestSession;
use egui::{Event, Key, Modifiers, MouseWheelUnit, PointerButton, TouchPhase, pos2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use std::sync::Arc;
use std::time::{Duration, Instant};
use sw_actors::{Actors, Settings};
use sw_api::Scopewright as _;
use sw_api::sw_session_api::Session as _;
use sw_api_types::SessionTime;
use sw_api_types::ww_si::Nanos;
use sw_commands::{Commands, Tick};
use sw_script::shipped::START_PAGE;
use sw_script::{AtLast, Language, Pacing, Stepped};
use sw_script_rhai::Rhai;
use sw_session_host::{Clock, SystemClock, Threads};
use sw_settings::StartPlays;
use sw_timeline_ui::{DEMO_TITLE, EMPTY_TITLE, OWN_TITLE, StartShows, TimelinePanel};
use wire_weaver::CallContext;
use wire_weaver::call::BoxFuture;

/// The size and the step of the pictures of the loop.
const SIZE: [f32; 2] = [900.0, 640.0];
const STEP: f32 = 0.1;
/// Against a hang only.
const WAIT_MAX: Duration = Duration::from_secs(60);
/// So many frames alike: the page has drawn all it reads.
const ALIKE: usize = 10;
/// What the page's own controls say.
const ANEW: &str = "Play from the start";
/// A page that plays until it is ended.
const PLAYS: &str = "loop { sleep(q(\"20 ms\")); }";

/// The real clock on a day of its own: the pictures show the day and the time of day.
struct Dated(SystemClock);

impl Clock for Dated {
    fn now(&self) -> SessionTime {
        self.0.now()
    }

    fn wall_zero(&self) -> Tick {
        Tick(0)
    }

    fn sleep_until(&self, at: SessionTime) -> BoxFuture<'static, ()> {
        self.0.sleep_until(at)
    }
}

/// An empty session whose shipped start page is the script `text` in `language`.
fn page(language: Arc<dyn Language>, text: &str) -> (Harness<'static, State>, TestSession) {
    let clock = Arc::new(Dated(SystemClock::new()));
    let actors = Actors::new(PERSON, Settings::default(), clock.now()).expect("the person joins");
    let commands = Commands::new(Arc::new(actors), clock, Arc::new(Threads), [7; 16]);
    commands.set_snapshots(&SNAPSHOTS);
    commands.use_scripts(language, sw_settings::ScriptsSettings::default());
    let commands = TestSession::driven(commands);
    let h = harness_stepped(commands.clone(), TimelinePanel::default(), (SIZE, STEP));
    sw_timeline_ui::allow_demo(&h.ctx, true);
    let shows = StartShows {
        plays: StartPlays::Shipped,
        shipped: Some(text.into()),
        ..StartShows::default()
    };
    sw_timeline_ui::give_start_page(&h.ctx, shows);
    (h, commands)
}

/// Steps until `done` holds of the harness; the script runs on a thread beside it.
#[track_caller]
fn until(h: &mut Harness<'_, State>, what: &str, done: impl Fn(&Harness<'_, State>) -> bool) {
    let from = Instant::now();
    while !done(h) {
        assert!(from.elapsed() < WAIT_MAX, "{what} did not come");
        h.step();
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// A page that plays, its first frames drawn.
fn playing() -> (Harness<'static, State>, TestSession) {
    let (mut h, commands) = page(Arc::new(Rhai), PLAYS);
    until(&mut h, "the page", |h| paused(h) == Some(false));
    h.run_steps(2);
    (h, commands)
}

fn paused(h: &Harness<'_, State>) -> Option<bool> {
    h.state().panel.page_paused()
}

/// Steps until the window looks the same for [ALIKE] frames.
fn settle(h: &mut Harness<'_, State>) {
    let from = Instant::now();
    let mut last = h.render().expect("the window renders");
    let mut alike = 0;
    while alike < ALIKE {
        assert!(from.elapsed() < WAIT_MAX, "the page comes to rest");
        std::thread::sleep(Duration::from_millis(10));
        h.step();
        let now = h.render().expect("the window renders");
        alike = if now == last { alike + 1 } else { 0 };
        last = now;
    }
}

/// The script at 8 s, when the loop's picture `demo_word` shows the same: the whole word, above the start card.
#[test]
fn the_script_draws_the_word_as_the_loop_does() {
    let pacing = Pacing {
        frame: Nanos::new(100_000_000),
        last: Nanos::new(8_000_000_000),
        then: AtLast::Waits,
    };
    let language = Arc::new(Stepped::new(Arc::new(Rhai), pacing, []));
    let (mut h, _commands) = page(language.clone(), START_PAGE.text);
    until(&mut h, "the script at 8 s", |_| language.is_last());
    until(&mut h, "the word's lane", |h| h.query_by_label(sw_demo::GPIO_LABEL).is_some());
    settle(&mut h);
    let lane = h.get_by_label(sw_demo::GPIO_LABEL).rect();
    let title = h.get_by_label(DEMO_TITLE).rect();
    assert!(title.min.y > lane.max.y, "the start card under the lane: {title:?} under {lane:?}");
    assert!(h.query_by_label_contains("The timeline follows").is_none(), "the person follows nobody here");
    assert!(h.query_by_label("Stop following").is_none(), "nothing to stop");
    h.snapshot_options("start_script_word", &sw_ui_testkit::snapshot_options());
}

#[test]
fn the_script_plays_in_place_of_the_loop() {
    let (h, commands) = playing();
    h.get_by_label(DEMO_TITLE);
    assert!(h.query_by_label(OWN_TITLE).is_none(), "it is not the person's");
    assert_eq!(h.state().panel.demo_at(), None, "the loop rests");
    let id = commands.focused();
    assert!(sw_timeline_ui::demo_plays_over(&h.ctx, id), "the session's tab says that the demo plays");
}

#[test]
fn a_click_a_key_and_a_scroll_pause_the_page() {
    let (mut h, _commands) = playing();
    let at = pos2(SIZE[0] / 2.0, 200.0);
    let resume = |h: &mut Harness<'_, State>| {
        // the page's own control stands above the bar of the timeline on it
        let all = h.query_all_by_label("Play");
        all.min_by(|a, b| a.rect().min.y.total_cmp(&b.rect().min.y)).expect("Play over the page").click();
        h.run_steps(3);
        assert_eq!(paused(h), Some(false), "Play lets it go on");
    };
    press_with(&mut h, at, true, PointerButton::Primary);
    press_with(&mut h, at, false, PointerButton::Primary);
    h.run_steps(2);
    assert_eq!(paused(&h), Some(true), "a click");
    resume(&mut h);
    h.key_press(Key::Escape);
    h.run_steps(2);
    assert_eq!(paused(&h), Some(true), "a key");
    h.key_press(Key::Space);
    h.run_steps(2);
    assert_eq!(paused(&h), Some(false), "Space plays it on, as the loop");
    h.event(Event::MouseWheel {
        source: egui::MouseWheelSource::Unknown,
        unit: MouseWheelUnit::Point,
        delta: vec2(0.0, 20.0),
        phase: TouchPhase::Move,
        modifiers: Modifiers::NONE,
    });
    h.run_steps(2);
    assert_eq!(paused(&h), Some(true), "a scroll");
    h.run_steps(5);
    assert_eq!(paused(&h), Some(true), "it stays paused");
}

#[test]
fn a_minimized_window_holds_the_page_without_a_pause_of_the_persons() {
    let (mut h, _commands) = playing();
    let minimize = |h: &mut Harness<'_, State>, is: bool| {
        let id = h.input().viewport_id;
        h.input_mut().viewports.entry(id).or_default().minimized = Some(is);
        h.run_steps(3);
    };
    minimize(&mut h, true);
    assert_eq!(paused(&h), Some(false), "the person paused nothing");
    minimize(&mut h, false);
    assert_eq!(paused(&h), Some(false), "it goes on");
}

#[test]
fn a_page_that_fails_leaves_the_plain_page_with_one_line() {
    let (mut h, commands) = page(Arc::new(Rhai), "let a = 1;\nthrow \"no good\";\n");
    until(&mut h, "the line", |h| h.query_by_label_contains("The demo stopped at line 2").is_some());
    h.run_steps(5);
    h.get_by_label(EMPTY_TITLE);
    assert_eq!(h.state().panel.demo_at(), None, "the loop does not take its place");
    assert!(!sw_timeline_ui::demo_plays_over(&h.ctx, commands.focused()), "nothing plays");
    assert!(h.query_by_label("Edit page").is_none(), "the text is not the person's");
    h.get_by_label("Play again").click();
    h.run_steps(1);
    until(&mut h, "the line again", |h| h.query_by_label_contains("The demo stopped at line 2").is_some());
}

#[test]
fn a_session_with_a_track_ends_the_page() {
    let (mut h, commands) = playing();
    let served = commands.clone().served();
    futures_lite::future::block_on(served.session().demo(&CallContext::local(), None)).expect("a project with tracks opens");
    until(&mut h, "the page's end", |h| h.query_by_label(ANEW).is_none());
    assert_eq!(paused(&h), None);
}
