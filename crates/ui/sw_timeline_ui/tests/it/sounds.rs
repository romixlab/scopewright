//! All sound tracks play together, and M and S on their heads choose which are heard (FILE-19). Two files of one value
//! each overlap, so every sum is known; the sound device takes samples only as a test says.

use crate::runs::{cursor_at, first};
use crate::session::TestSession;
use crate::sound::{RATE, person_at_held, read};
use crate::spectrogram::{choose, choose_far, open_menu};
use crate::{State, harness_of, settle};
use egui::accesskit::Role;
use egui::{Event, Key, Modifiers, PointerButton, Pos2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use eventfull_player::FakeAudioOut;
use eventfull_view::ManualPlayClock;
use std::num::{NonZeroU16, NonZeroU32};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;
use sw_api::Scopewright as _;
use sw_api::sw_session_api::{FilePathOwned, PROJECT_PATH_MAX, Session as _, Tapes as _};
use sw_api::sw_view_api::View as _;
use sw_api_types::{SessionTime, TrackId};
use sw_sound::SoundShape;
use sw_sound_testkit::Clip;
use sw_timeline_ui::TimelinePanel;
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;
use ww_si::Nanos;

/// The submenu of a lane's menu, as its button says it.
pub(crate) const MUTE_AND_SOLO: &str = "Mute and solo ⏵";
/// Samples the fake device takes at one callback: a tenth of a second.
const CALLBACK_SAMPLES: usize = 800;
/// Samples of a shorter callback: four of them fit into the time both files sound together.
const SHORT_SAMPLES: usize = 400;
/// Samples over which a changed sound takes over from the one before: 10 ms.
const FADE_SAMPLES: usize = 80;
/// More callbacks than both files fill.
const CALLBACKS_MAX: usize = 60;
/// Against a hang only.
const WAIT: Duration = Duration::from_secs(60);
const SEC_NS: i64 = 1_000_000_000;
/// Each file's length.
const FILE_NS: i64 = 3 * SEC_NS / 2;
/// Where the first file starts: right of the lane heads.
const FIRST_NS: i64 = 4 * SEC_NS;
/// Where the second file starts: while the first one plays, which ends before it.
const SECOND_NS: i64 = FIRST_NS + SEC_NS;
/// A quarter and a half of full scale, exact in 16 bits: neither they nor their sum is turned down.
const QUIET: [f32; 2] = [0.25, 0.5];
/// Both together go past full scale.
const LOUD: [f32; 2] = [0.75, 0.75];

/// The panel over two sound tracks of a file each, and the device they play on.
struct Rig {
    h: Harness<'static, State>,
    commands: sw_commands::Commands,
    device: Arc<FakeAudioOut>,
    tracks: [TrackId; 2],
}

/// Opens a file that holds `value` throughout into the session of `commands` at `start`: its track.
fn open(commands: &TestSession, dir: &Path, (value, start): (f32, i64)) -> TrackId {
    let file = dir.join(format!("from {start}.wav"));
    #[expect(clippy::cast_possible_truncation, reason = "a part of full scale, whole in 16 bits")]
    let sample = (f64::from(value) * 32_768.0) as i64;
    let samples = usize::try_from(i64::from(RATE) * FILE_NS / SEC_NS).expect("a short clip");
    Clip { rate: RATE, bytes: 2 }.wav(&file, &vec![sample; samples]).expect("the clip written");
    let path = file.to_str().expect("a scratch path is text").to_owned();
    let path = FilePathOwned(MaxLen::<String, PROJECT_PATH_MAX>::new(path).expect("a short path"));
    let served = commands.clone().served();
    let session = served.session();
    let at = Some(SessionTime::new(Nanos::new(start)));
    let opened = futures_lite::future::block_on(session.tapes().open_sound(&CallContext::local(), path, at, false)).expect("opened");
    read(commands, opened.job);
    let found = sw_sound::sound_track(commands.captures().store(), opened.run).expect("readable");
    found.expect("a sound track").0
}

impl Rig {
    fn new(dir: &Path, values: [f32; 2]) -> Self {
        let (actors, clock) = person_at_held();
        let session = TestSession::new(actors, clock);
        let tracks = [(values[0], FIRST_NS), (values[1], SECOND_NS)].map(|file| open(&session, dir, file));
        let commands = (*session).clone();
        // the files' own rate, so no resampler blurs their edges
        let shape = SoundShape {
            rate: NonZeroU32::new(RATE).expect("not 0"),
            channels: NonZeroU16::MIN,
        };
        let device = Arc::new(FakeAudioOut::new(shape, 0, WAIT));
        let mut panel = TimelinePanel::default();
        panel.set_sound_out(device.clone(), Arc::new(ManualPlayClock::new()));
        panel.set_play_clock(Arc::new(ManualPlayClock::new()));
        let mut h = harness_of(session, panel);
        h.ctx.all_styles_mut(|style| style.interaction.tooltip_delay = 0.0);
        settle(&mut h);
        assert_eq!(h.state().panel.error(), None);
        Self { h, commands, device, tracks }
    }

    /// Plays all the way from near session time `ns`.
    fn play_from(&mut self, ns: i64) {
        cursor_at(&mut self.h, (first, self.tracks[0]), ns);
        self.h.key_press_modifiers(Modifiers::SHIFT, Key::Space);
        self.h.run_steps(2);
        assert!(self.h.state().panel.plays(), "Shift+Space plays");
    }

    /// What the device plays at its next callback.
    fn heard(&mut self) -> Vec<f32> {
        self.h.run_steps(2);
        self.device.clear_played();
        assert_eq!(self.device.play(CALLBACK_SAMPLES), CALLBACK_SAMPLES, "it plays on");
        self.h.run_steps(2);
        self.device.played()
    }

    /// Whether the next callback gives `value` throughout.
    fn is_heard(&mut self, value: f32) -> bool {
        self.heard().iter().all(|heard| *heard == value)
    }

    /// The middle of what is called `label` on the head of track `on`; none where nothing there is.
    fn on_head(&self, on: usize, label: &str) -> Option<Pos2> {
        self.on_head_as(on, label, |_any| true)
    }

    /// [Self::on_head], of a role that `is_role` takes: the card of a button may lie over the next head.
    fn on_head_as(&self, on: usize, label: &str, is_role: fn(Role) -> bool) -> Option<Pos2> {
        let head = self.h.state().panel.head_rect(self.tracks[on]).expect("the head is on screen");
        let nodes = self.h.query_all_by_label_contains(label);
        let boxes = nodes
            .filter(|node| is_role(node.accesskit_node().role()))
            .filter_map(|node| node.accesskit_node().bounding_box());
        #[expect(clippy::cast_possible_truncation, reason = "a place on screen")]
        let mut middles = boxes.map(|b| egui::pos2(b.x0.midpoint(b.x1) as f32, b.y0.midpoint(b.y1) as f32));
        middles.find(|at| head.contains(*at))
    }

    /// Clicks the button that `does` something on the head of track `on`, `modifiers` held.
    fn click(&mut self, (on, does): (usize, &str), modifiers: Modifiers) {
        let label = format!("{does} ");
        let at = self.on_head_as(on, &label, |role| role == Role::Button).expect("the button is on the head");
        self.h.hover_at(at);
        self.h.step();
        for pressed in [true, false] {
            let button = PointerButton::Primary;
            self.h.event_modifiers(Event::PointerButton { pos: at, button, pressed, modifiers }, modifiers);
            self.h.step();
        }
        self.h.run_steps(3);
    }

    fn mute(&mut self, on: usize) {
        self.click((on, "Mute"), Modifiers::NONE);
    }

    fn solo(&mut self, on: usize) {
        self.click((on, "Solo"), Modifiers::NONE);
    }

    /// The tracks the session's view holds as muted, and those soloed.
    fn chosen(&self) -> (Vec<TrackId>, Vec<TrackId>) {
        let chosen = self.commands.sounds_chosen();
        let ids = |tracks: &[sw_api_types::TrackRef]| tracks.iter().map(|track| track.track).collect();
        (ids(&chosen.muted), ids(&chosen.soloed))
    }
}

/// The second track starts while the first plays, and plays on when that has ended: each as loud as alone.
#[test]
fn tracks_play_together_and_start_and_end_at_their_own_times() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let mut rig = Rig::new(dir.path(), QUIET);
    rig.play_from(FIRST_NS + SEC_NS / 2);
    rig.device.clear_played();
    for _ in 0..CALLBACKS_MAX {
        rig.device.play(CALLBACK_SAMPLES);
        rig.h.step();
        if !rig.h.state().panel.plays() {
            break;
        }
    }
    assert!(!rig.h.state().panel.plays(), "it stops at the end of the project");
    let played = rig.device.played();
    let count = |value: f32| played.iter().filter(|heard| **heard == value).count();
    let mut parts: Vec<f32> = played.clone();
    parts.dedup();
    assert_eq!(parts.get(..3), Some(&[0.25, 0.75, 0.5][..]), "the first, both, the second: {parts:?}");
    assert!(parts.iter().skip(3).all(|value| *value == 0.0), "then silence at most: {parts:?}");
    let second_ns = |samples: usize| i64::try_from(samples).expect("few") * SEC_NS / i64::from(RATE);
    let near = |ns: i64, wanted: i64| (ns - wanted).abs() < SEC_NS / 1_000;
    assert!(near(second_ns(count(0.75)), FILE_NS - SEC_NS), "both sound for half a second: {}", count(0.75));
    assert!(near(second_ns(count(0.5)), SEC_NS), "then the second alone for a second: {}", count(0.5));
    assert_eq!(rig.h.state().panel.error(), None);
}

/// Mute silences its track; solo leaves only the soloed heard, several of them too; mute wins over solo.
#[test]
fn mute_and_solo_choose_what_is_heard_at_once() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let mut rig = Rig::new(dir.path(), QUIET);
    let [one, two] = rig.tracks;
    // chosen at rest, each heard from where both sound
    let mut heard_with = |act: &dyn Fn(&mut Rig), value: f32, what: &str| {
        act(&mut rig);
        rig.play_from(SECOND_NS + SEC_NS / 8);
        assert!(rig.is_heard(value), "{what}: {:?}", rig.device.played().first());
        rig.h.key_press(Key::Space);
        rig.h.run_steps(2);
        rig.chosen()
    };
    assert_eq!(heard_with(&|_| (), 0.75, "both"), (vec![], vec![]));
    assert_eq!(heard_with(&|rig| rig.mute(0), 0.5, "the first is muted"), (vec![one], vec![]));
    assert_eq!(heard_with(&|rig| rig.solo(0), 0.0, "mute wins over solo"), (vec![one], vec![one]));
    assert_eq!(heard_with(&|rig| rig.mute(0), 0.25, "soloed, no longer muted"), (vec![], vec![one]));
    assert_eq!(heard_with(&|rig| rig.solo(1), 0.75, "both are soloed"), (vec![], vec![one, two]));
    let alone: &dyn Fn(&mut Rig) = &|rig| rig.click((1, "Solo"), Modifiers::ALT);
    assert_eq!(heard_with(alone, 0.5, "Alt+click solos this one alone"), (vec![], vec![two]));
    assert_eq!(heard_with(&|rig| rig.solo(1), 0.75, "and a click ends it"), (vec![], vec![]));
}

/// A track muted, let back in and soloed while it plays: each is heard at the next callback, over a short fade, and the
/// sound has no gap and no jump anywhere.
#[test]
fn a_choice_made_as_it_plays_is_heard_at_once_and_without_a_gap() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let mut rig = Rig::new(dir.path(), QUIET);
    rig.play_from(SECOND_NS + SEC_NS / 8);
    rig.device.clear_played();
    let mut heard_with = |act: &dyn Fn(&mut Rig), value: f32, what: &str| {
        act(&mut rig);
        let before = rig.device.played().len();
        assert_eq!(rig.device.play(SHORT_SAMPLES), SHORT_SAMPLES, "it plays on");
        rig.h.run_steps(2);
        let played = rig.device.played();
        let faded = played.iter().skip(before + FADE_SAMPLES);
        assert!(faded.clone().all(|heard| *heard == value), "{what}: {:?}", faded.clone().next());
        played
    };
    heard_with(&|_| (), 0.75, "both");
    heard_with(&|rig| rig.mute(1), 0.25, "the second is muted");
    heard_with(&|rig| rig.mute(1), 0.75, "and let back in");
    let played = heard_with(&|rig| rig.solo(1), 0.5, "the second is soloed");

    assert_eq!(played.len(), 4 * SHORT_SAMPLES);
    assert!(played.iter().all(|value| (0.25..=0.75).contains(value)), "no gap, and never louder than both");
    let steps = played.iter().zip(played.iter().skip(1)).map(|(value, next)| (next - value).abs());
    let steepest = steps.fold(0.0f32, f32::max);
    // the largest change is half of full scale, spread over the fade
    assert!(steepest < 0.007, "a jump of {steepest}");
    assert_eq!(rig.h.state().panel.error(), None);
}

/// The heads tell the tracks heard, muted, and silent as another one is soloed apart, and say why.
#[test]
fn the_heads_say_what_is_heard_and_why_not() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let mut rig = Rig::new(dir.path(), QUIET);
    assert_eq!(rig.on_head(0, ": Heard"), None, "nothing plays");
    rig.play_from(FIRST_NS + SEC_NS / 2);
    rig.h.run_steps(2);
    assert!(rig.on_head(0, ": Heard").is_some(), "the first is under the playhead");
    assert_eq!(rig.on_head(1, ": Heard"), None, "the second is still to come");
    rig.h.key_press(Key::Space);
    rig.h.run_steps(2);
    assert_eq!(rig.on_head(0, ": Heard"), None, "it pauses");

    rig.solo(0);
    let why = rig.on_head(1, ": Silent: another track is soloed").expect("the second is silent by it");
    rig.h.hover_at(why);
    rig.h.run_steps(3);
    rig.h
        .get_by_label_contains("Only the tracks with S on are heard. S here lets this one be heard with them.");
    rig.mute(1);
    assert!(rig.on_head(1, ": Muted").is_some(), "muted says so, also while another is soloed");
    assert_eq!(rig.on_head(1, ": Silent"), None);
}

/// What goes past full scale is turned down, not cut, and the heads say so while it is; a single track is not.
#[test]
fn a_sum_past_full_scale_is_turned_down_and_the_heads_say_so() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let mut rig = Rig::new(dir.path(), LOUD);
    rig.solo(0);
    rig.play_from(SECOND_NS + SEC_NS / 8);
    assert!(rig.is_heard(0.75), "one alone is as loud as it is");
    assert_eq!(rig.on_head(0, "turned down"), None);
    rig.solo(0);
    let heard = rig.heard();
    assert!(heard.iter().all(|value| *value <= 1.0), "never past full scale");
    assert!(heard.iter().skip(CALLBACK_SAMPLES / 2).all(|value| *value > 0.75), "louder than one alone");
    assert!(rig.on_head(0, ": Heard, turned down").is_some(), "the heads say so");
    assert!(rig.on_head(1, ": Heard, turned down").is_some());
}

/// The lane's menu has the same choices, and what an agent sets by command shows there and is heard.
#[test]
fn the_menu_and_the_commands_choose_the_same() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let mut rig = Rig::new(dir.path(), QUIET);
    let [one, two] = rig.tracks;
    open_menu(&mut rig.h, one);
    choose_far(&mut rig.h, MUTE_AND_SOLO);
    choose(&mut rig.h, "Mute");
    rig.h.run_steps(2);
    assert_eq!(rig.chosen(), (vec![one], vec![]), "the menu mutes the track");

    let served = rig.commands.clone().served();
    let cx = CallContext::local();
    let first_track = rig.commands.sounds_chosen().muted[0];
    let none = MaxLen::new(Vec::new()).expect("none");
    futures_lite::future::block_on(served.view().silence(&cx, none)).expect("set");
    let second = sw_api_types::TrackRef { track: two, ..first_track };
    let second = MaxLen::new(vec![second]).expect("one");
    futures_lite::future::block_on(served.view().solo(&cx, second)).expect("set");
    rig.h.run_steps(3);
    assert!(rig.on_head(0, ": Silent: another track is soloed").is_some(), "the head shows the command's choice");
    rig.play_from(SECOND_NS + SEC_NS / 8);
    assert!(rig.is_heard(0.5), "and it is what is heard");
}
