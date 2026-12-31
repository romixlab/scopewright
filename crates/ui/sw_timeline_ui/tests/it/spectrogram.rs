//! A sound lane's menu offers Analyse ▸ Spectrogram: the spectrogram is computed in the background and shows as a
//! heat-map lane right under its sound, its settings ticked in its own lane's menu; a change computes it again (TL-10).

use crate::session::TestSession;
use crate::sound::{RATE, SECONDS, opened_channels, opened_in, opened_with, person_at_held, press_with};
use crate::{State, harness_of, settle};
use egui::PointerButton;
use egui::accesskit::{Role, Toggled};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use eventfull_timeline::widget::{DISCARD_LABEL, SAVE_LABEL, UNSAVED_TIP};
use std::path::Path;
use std::time::{Duration, Instant};
use sw_api::Scopewright as _;
use sw_api::sw_analyses_api::{Analyses as _, AnalysesByKind, SpectrogramInfo};
use sw_api::sw_session_api::{JobStateOwned, Jobs as _, PROJECT_PATH_MAX, Project as _, ProjectPathOwned, Session as _};
use sw_api_types::TrackId;
use sw_commands::{Commands, Tick};
use sw_sound::TrackSound;
use sw_timeline_ui::TimelinePanel;
use ve_widget::Widget as _;
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;
use ww_si::Nanos;

/// Frames a menu takes to scroll to an entry.
const SCROLL_FRAMES: usize = 30;
/// Against a hang only: a spectrogram of the clip takes well under a second.
const WAIT: Duration = Duration::from_secs(60);

/// The clip: a steady tone of 1 kHz, a sweep from 200 Hz to 3.8 kHz every 4 s, and a crackle every half second: a
/// burst of noise that dies away in a few milliseconds.
pub(crate) fn crackling() -> Vec<i64> {
    let rate = f64::from(RATE);
    let mut noise: u32 = 0x1234_5678;
    (0..RATE * SECONDS)
        .map(|k| {
            let t = f64::from(k) / rate;
            let tone = 2_000.0 * (std::f64::consts::TAU * 1_000.0 * t).sin();
            let sweep_t = t % 4.0;
            let sweep = 5_000.0 * (std::f64::consts::TAU * (200.0 * sweep_t + 450.0 * sweep_t * sweep_t)).sin();
            noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let since = f64::from(k % (RATE / 2)) / rate;
            let crackle = 20_000.0 * (-since / 0.002).exp() * (f64::from(noise >> 16) / 32_768.0 - 1.0);
            #[expect(clippy::cast_possible_truncation, reason = "within the 16 bits of the clip")]
            let sample = (tone + sweep + crackle).clamp(-32_768.0, 32_767.0) as i64;
            sample
        })
        .collect()
}

/// Right-clicks the head of `track`'s lane on its name, on the gear's row left of it, clear of the source badge and
/// the light: its menu opens.
pub(crate) fn open_menu(h: &mut Harness<'_, State>, track: TrackId) {
    let head = h.state().panel.head_rect(track).expect("the lane's head is on screen");
    let gear = h
        .query_all_by_label("Lane settings")
        .filter_map(|n| n.accesskit_node().bounding_box())
        .map(|b| egui::pos2(b.x0 as f32, ((b.y0 + b.y1) / 2.0) as f32))
        .find(|p| head.contains(*p))
        .expect("the lane's gear");
    let at = egui::pos2((head.left() + gear.x) / 2.0, gear.y);
    h.hover_at(at);
    press_with(h, at, true, PointerButton::Secondary);
    press_with(h, at, false, PointerButton::Secondary);
    h.run_steps(2);
}

/// Clicks the entry `label` of an open menu.
pub(crate) fn choose(h: &mut Harness<'_, State>, label: &str) {
    h.get_by_label(label).click();
    h.run_steps(2);
}

/// Scrolls an open menu longer than the window to its entry `label`, and picks it.
pub(crate) fn choose_far(h: &mut Harness<'_, State>, label: &str) {
    h.get_by_label(label).scroll_to_me();
    h.run_steps(SCROLL_FRAMES);
    choose(h, label);
}

/// The slider `name` of an open menu.
fn slider<'h>(h: &'h Harness<'_, State>, name: &'h str) -> egui_kittest::Node<'h> {
    h.get_by_role_and_label(Role::Slider, name)
}

/// The stop the slider `name` of an open menu is at.
pub(crate) fn stop(h: &Harness<'_, State>, name: &str) -> String {
    slider(h, name).accesskit_node().value().unwrap_or_default()
}

/// Picks the first stop whose text starts with `to` in the list that the number of slider `name` opens. The slider
/// shows it once the result computed with it is there.
pub(crate) fn pick_stop(h: &mut Harness<'_, State>, name: &str, to: &str) {
    let shown = format!("{name}: ");
    h.get_by(|n| n.role() == Role::ComboBox && n.label().is_some_and(|l| l.starts_with(&shown))).click();
    h.run_steps(2);
    h.get_by(|n| n.role() == Role::Button && n.label().is_some_and(|l| l.starts_with(to))).click();
    h.run_steps(2);
}

/// Steps the window until the session's one spectrogram is computed and its lane drawn; that spectrogram.
pub(crate) fn computed(h: &mut Harness<'_, State>, commands: &Commands) -> SpectrogramInfo {
    let [one] = computed_n(h, commands);
    one
}

/// Steps the window until the session's `N` spectrograms are computed and their lanes drawn; those spectrograms, in
/// the order of their lanes.
pub(crate) fn computed_n<const N: usize>(h: &mut Harness<'_, State>, commands: &Commands) -> [SpectrogramInfo; N] {
    let served = commands.clone().served();
    let cx = CallContext::local();
    let started = Instant::now();
    while started.elapsed() < WAIT {
        h.step();
        // The jobs before the results: a job that ends between the two reads must not pass for done with a result
        // read while it ran.
        let (jobs, mut listed) = futures_lite::future::block_on(async {
            let session = served.session();
            let jobs = session.jobs().list(&cx).await.expect("listed");
            (
                jobs,
                AnalysesByKind::of(session.analyses().list(&cx).await.expect("listed").into_inner()).spectrograms,
            )
        });
        let done = jobs.iter().all(|job| job.state != JobStateOwned::Running);
        listed.sort_by_key(|s| s.lane);
        if let Some(all) = <[SpectrogramInfo; N]>::try_from(listed).ok().filter(|_| done) {
            for one in &all {
                let job = jobs.iter().find(|job| Some(job.id) == one.job).expect("its job");
                assert_eq!(job.state, JobStateOwned::Done, "{job:?}");
            }
            settle(h);
            return all;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("the spectrograms were not computed");
}

#[test]
fn analyse_spectrogram_shows_a_heat_map_under_the_sound_and_its_settings_rerun_it() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let (commands, sound) = opened_with(dir.path(), &crackling());
    let mut h = harness_of(commands.clone(), TimelinePanel::default());
    settle(&mut h);

    open_menu(&mut h, sound);
    choose(&mut h, "Spectrogram");
    let first = computed(&mut h, &commands);
    assert_eq!(h.state().panel.error(), None);
    let output = first.output.track;
    let (above, under) = (
        h.state().panel.lane_rect(sound).expect("the sound's lane"),
        h.state().panel.lane_rect(output).expect("the spectrogram's lane"),
    );
    assert!(
        under.top() >= above.bottom() && under.top() - above.bottom() < 40.0,
        "right under: {above:?} {under:?}"
    );
    h.snapshot_options("spectrogram_track", &sw_ui_testkit::snapshot_options());

    open_menu(&mut h, sound);
    assert!(!h.get_by_label("Spectrogram").accesskit_node().is_disabled(), "a sound takes another");
    h.key_press(egui::Key::Escape);
    h.run_steps(2);

    open_menu(&mut h, output);
    choose(&mut h, "for samples and events");
    for other in ["Spectrogram", "Bursts", "XY with", "Rate"] {
        let off = h.get_all_by_label(other).any(|n| n.accesskit_node().is_disabled());
        assert!(off, "{other} reads no spectrogram (TL-305)");
    }
    h.get_by_label("Rate").hover();
    h.run_steps(60);
    assert!(h.query_by_label_contains("Only events are counted").is_some(), "the reason on hover");
    h.key_press(egui::Key::Escape);
    h.run_steps(2);

    open_menu(&mut h, output);
    assert_eq!(stop(&h, "FFT size"), "4096 · 512 ms", "the size that holds, and its frame's length");
    pick_stop(&mut h, "FFT size", "1024 ");
    let second = computed(&mut h, &commands);
    assert_eq!(
        (second.settings.fft.get(), second.settings.overlap.get()),
        (1024, 768),
        "a new run, the overlap's share kept"
    );
    assert_ne!(second.job, first.job, "computed again");
    let output = second.output.track;
    assert!(h.state().panel.lane_rect(output).is_some(), "drawn again");

    open_menu(&mut h, output);
    choose(&mut h, "Remove spectrogram");
    let served = commands.served();
    let left = AnalysesByKind::of(
        futures_lite::future::block_on(served.session().analyses().list(&CallContext::local()))
            .expect("listed")
            .into_inner(),
    )
    .spectrograms;
    assert!(left.is_empty(), "removed");
}

/// Analyse ▸ Spectrogram on a sound that has one adds a second lane under it. A change of its FFT size computes it
/// alone again, and each lane's head names the setting it differs in.
#[test]
fn a_second_spectrogram_of_a_sound_is_a_lane_of_its_own_whose_head_names_what_differs() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let (commands, sound) = opened_with(dir.path(), &crackling());
    let mut h = harness_of(commands.clone(), TimelinePanel::default());
    settle(&mut h);
    for _ in 0..2 {
        open_menu(&mut h, sound);
        choose(&mut h, "Spectrogram");
    }
    let [one, two] = computed_n(&mut h, &commands);
    assert_ne!(one.output.track, two.output.track, "a lane each");
    assert!(h.state().panel.lane_rect(two.output.track).is_some(), "the second drawn");
    assert!(h.query_by_label("FFT 4096").is_none(), "nothing differs yet: the heads say their numbers");

    open_menu(&mut h, two.output.track);
    pick_stop(&mut h, "FFT size", "1024 ");
    let [still, again] = computed_n(&mut h, &commands);
    assert_eq!(still, one, "the first lane untouched");
    assert_eq!(
        (again.settings.fft.get(), again.output.track),
        (1024, two.output.track),
        "the second computed again"
    );
    assert_ne!(again.job, two.job, "by a job of its own");
    let named = |h: &Harness<'_, State>, label: &str, track: TrackId| {
        let head = h.state().panel.head_rect(track).expect("the lane's head is on screen");
        let found = h.query_all_by_label(label).filter_map(|n| n.accesskit_node().bounding_box());
        found
            .map(|b| egui::pos2(((b.x0 + b.x1) / 2.0) as f32, ((b.y0 + b.y1) / 2.0) as f32))
            .any(|p| head.contains(p))
    };
    assert!(named(&h, "FFT 4096", one.output.track), "the first lane's head names its FFT size");
    assert!(named(&h, "FFT 1024", two.output.track), "the second lane's head names its own");
    assert_eq!(h.state().panel.error(), None);

    open_menu(&mut h, two.output.track);
    choose(&mut h, "Remove spectrogram");
    let [left] = computed_n(&mut h, &commands);
    assert_eq!(left, one, "the first lane is left");
    assert!(named(&h, "FFT 4096", one.output.track), "alone again: its head still says its FFT size");
}

/// A spectrogram is left out of a save by default (TL-230): its lane's head shows the hatched band of a run kept in
/// RAM, and the band's Discard drops the spectrogram and lets its RAM go.
#[test]
fn an_unsaved_spectrogram_shows_the_hatched_band_and_discard_drops_it() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let (commands, sound) = opened_with(dir.path(), &crackling());
    let mut h = harness_of(commands.clone(), TimelinePanel::default());
    settle(&mut h);
    assert!(h.query_by_label(UNSAVED_TIP).is_none(), "nothing unsaved yet");

    open_menu(&mut h, sound);
    choose(&mut h, "Spectrogram");
    let made = computed(&mut h, &commands);
    let store = commands.captures().store().clone();
    assert!(store.is_unsaved(made.output.run), "kept in RAM only");
    h.get_by_label(UNSAVED_TIP).click();
    h.run_steps(2);
    choose(&mut h, DISCARD_LABEL);
    let served = commands.clone().served();
    let started = Instant::now();
    let left = loop {
        h.step();
        let left = AnalysesByKind::of(
            futures_lite::future::block_on(served.session().analyses().list(&CallContext::local()))
                .expect("listed")
                .into_inner(),
        )
        .spectrograms;
        if left.is_empty() || started.elapsed() > WAIT {
            break left;
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    assert!(left.is_empty(), "the session lists it no more");
    assert!(store.unsaved_runs().is_empty(), "its RAM is let go");
    settle(&mut h);
    assert!(h.query_by_label(UNSAVED_TIP).is_none(), "no band is left");
    assert_eq!(h.state().panel.error(), None);
}

/// A session on files under `dir` in project `dir/ice.wwt`, saved with the clip and opened again, and the clip's
/// track: its store lies on disk, where an unsaved run can be saved into the project.
pub(crate) fn on_disk(dir: &Path) -> (TestSession, TrackId) {
    let file = dir.join("ice.wwt").to_str().expect("a scratch path is text").to_owned();
    let path = || ProjectPathOwned(MaxLen::<String, PROJECT_PATH_MAX>::new(file.clone()).expect("a short path"));
    let on_files = |home: &str| {
        let (actors, clock) = person_at_held();
        let folders = sw_paths::Folders::under(dir.join(home));
        TestSession::on_files(actors, clock, folders)
    };
    let cx = CallContext::local();
    let first = on_files("first");
    opened_in(&first, dir, RATE, &crackling());
    futures_lite::future::block_on(first.clone().served().session().project().save_as(&cx, path())).expect("saved");
    // Dropped alone, a thread of its own may hold the file a moment longer, and the next open is read-only.
    first.quit();
    let commands = on_files("second");
    futures_lite::future::block_on(commands.clone().served().session().open(&cx, path())).expect("opened");
    let current = futures_lite::future::block_on(commands.clone().served().session().current(&cx)).expect("the session");
    assert!(!current.read_only, "the first session let go of the file");
    let sound = TrackSound::at(&commands.captures(), Tick(1)).expect("a read").expect("the clip is there");
    (commands, sound.track())
}

/// In a project on disk the band's Save keeps an unsaved spectrogram with the project through `session.analyses.keep`
/// (TL-242): the band goes and the spectrogram stays listed.
#[test]
fn the_bands_save_keeps_an_unsaved_spectrogram_with_the_project() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let (commands, sound) = on_disk(dir.path());
    let mut h = harness_of(commands.clone(), TimelinePanel::default());
    settle(&mut h);
    open_menu(&mut h, sound);
    choose(&mut h, "Spectrogram");
    let made = computed(&mut h, &commands);
    let store = commands.captures().store().clone();
    assert!(store.is_unsaved(made.output.run), "kept in RAM only");
    h.get_by_label(UNSAVED_TIP).click();
    h.run_steps(2);
    choose(&mut h, SAVE_LABEL);
    settle(&mut h);
    assert!(!store.is_unsaved(made.output.run), "saved into the project");
    let served = commands.clone().served();
    let listed = AnalysesByKind::of(
        futures_lite::future::block_on(served.session().analyses().list(&CallContext::local()))
            .expect("listed")
            .into_inner(),
    )
    .spectrograms;
    assert_eq!(listed.iter().map(|s| s.output).collect::<Vec<_>>(), [made.output], "still listed");
    assert!(h.query_by_label(UNSAVED_TIP).is_none(), "no band is left");
    assert_eq!(h.state().panel.error(), None);
}

/// The window's height that shows a spectrogram lane's whole menu.
const MENU_ROOM_PX: f32 = 1_440.0;

/// A right click on the spectrogram's lane body opens its lane's menu (TL-257). The menu offers colour maps, not a
/// lane colour; a map picked there stays with the lane's settings and draws the lane anew.
#[test]
fn a_right_click_on_a_spectrogram_opens_its_menu_with_colour_maps_not_a_colour() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let (commands, sound) = opened_with(dir.path(), &crackling());
    let mut h = harness_of(commands.clone(), TimelinePanel::default());
    // tall enough for the whole lane menu, the colour maps at its end
    h.set_size(egui::vec2(900.0, MENU_ROOM_PX));
    settle(&mut h);
    open_menu(&mut h, sound);
    choose(&mut h, "Spectrogram");
    let output = computed(&mut h, &commands).output.track;
    let open_on_body = |h: &mut Harness<'_, State>| {
        let at = h.state().panel.lane_rect(output).expect("the spectrogram's lane").center();
        h.hover_at(at);
        press_with(h, at, true, PointerButton::Secondary);
        press_with(h, at, false, PointerButton::Secondary);
        h.run_steps(2);
    };

    open_on_body(&mut h);
    assert!(h.query_all_by_label("FFT size").next().is_some(), "the spectrogram's own settings: its lane's menu");
    assert!(h.query_by_label("own colour").is_none(), "no lane colour: a heat map draws none");
    let picked = |h: &Harness<'_, State>, map: &str| h.get_by_label(map).accesskit_node().toggled();
    assert_eq!(picked(&h, "magma"), Some(Toggled::True), "the dark theme's map");
    for map in ["red-purple", "viridis", "inferno", "plasma", "cividis", "grey"] {
        assert_eq!(picked(&h, map), Some(Toggled::False), "{map} offered");
    }
    h.snapshot_options("spectrogram_lane_menu", &sw_ui_testkit::snapshot_options());

    choose(&mut h, "viridis");
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    open_on_body(&mut h);
    assert_eq!(picked(&h, "viridis"), Some(Toggled::True), "kept with the lane");
    h.key_press(egui::Key::Escape);
    settle(&mut h);
    h.snapshot_options("spectrogram_viridis", &sw_ui_testkit::snapshot_options());

    // it makes no sound: what is heard is not chosen on its lane, and it says so (FILE-19)
    h.ctx.all_styles_mut(|style| style.interaction.tooltip_delay = 0.0);
    open_on_body(&mut h);
    choose_far(&mut h, crate::sounds::MUTE_AND_SOLO);
    for entry in ["Mute", "Solo", "Solo alone"] {
        assert!(h.get_by_label(entry).accesskit_node().is_disabled(), "{entry} is off");
    }
    let mute = h.get_by_label("Mute").rect().center();
    // egui shows no tooltip within 0.1 s of a click: past it, not on its edge
    h.run_steps(10);
    h.hover_at(mute);
    h.run_steps(40);
    h.get_by_label_contains("The lane holds no sound, so the timeline plays nothing of it");
}

/// A stereo sound's spectrogram reads channel 1 until its menu's Channel says another; the choice computes it
/// again (TL-284).
#[test]
fn a_stereo_sounds_spectrogram_takes_its_channel_from_its_menu() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let (actors, clock) = person_at_held();
    let commands = TestSession::new(actors, clock);
    let both: Vec<i64> = crackling().into_iter().flat_map(|left| [left, left / 2]).collect();
    let sound = opened_channels(&commands, dir.path(), (RATE, 2), &both, Nanos::new(0));
    let mut h = harness_of(commands.clone(), TimelinePanel::default());
    settle(&mut h);
    open_menu(&mut h, sound);
    choose(&mut h, "Spectrogram");
    let first = computed(&mut h, &commands);
    assert_eq!(first.settings.channel, 0, "the first channel");

    open_menu(&mut h, first.output.track);
    assert_eq!(h.get_by_label("1").accesskit_node().toggled(), Some(Toggled::True), "the one that holds");
    choose(&mut h, "2");
    let second = computed(&mut h, &commands);
    assert_eq!(second.settings.channel, 1, "the second channel");
    assert_ne!(second.job, first.job, "computed again");
    assert_eq!(h.state().panel.error(), None);
}

/// The switch in a stereo sound's spectrogram's head picks the channel without the menu (TL-284): the spectrogram is
/// computed again from it, and a mono sound's head has no switch.
#[test]
fn a_stereo_sounds_spectrogram_switches_its_channel_in_its_head() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let (actors, clock) = person_at_held();
    let commands = TestSession::new(actors, clock);
    let both: Vec<i64> = crackling().into_iter().flat_map(|left| [left, left / 2]).collect();
    let sound = opened_channels(&commands, dir.path(), (RATE, 2), &both, Nanos::new(0));
    let mut h = harness_of(commands.clone(), TimelinePanel::default());
    settle(&mut h);
    open_menu(&mut h, sound);
    choose(&mut h, "Spectrogram");
    let first = computed(&mut h, &commands);

    h.run_steps(2);
    let head = h.state().panel.head_rect(first.output.track).expect("on screen");
    let switch = h.get_by_label(CHANNEL_SWITCH).rect();
    assert!(
        switch.top() >= head.top() + NAME_LINE_PX,
        "under the lane's name, which it would cut (TL-215): {switch:?} in {head:?}"
    );
    choose(&mut h, CHANNEL_SWITCH);
    assert_eq!(h.get_by_label("Channel 1").accesskit_node().toggled(), Some(Toggled::True), "the one that holds");
    choose(&mut h, "Channel 2");
    let second = computed(&mut h, &commands);
    assert_eq!(second.settings.channel, 1, "the second channel");
    assert_ne!(second.job, first.job, "computed again");
    assert_eq!(second.output.track, first.output.track, "the same lane");
    assert_eq!(h.state().panel.error(), None);
}

/// The bar of the levels a heat map's colours cover, in its lane's menu.
const LEVELS: &str = "Levels shown";

/// The height of a head's first line, which holds the lane's name.
const NAME_LINE_PX: f32 = 20.0;

/// What the head's channel switch is called.
const CHANNEL_SWITCH: &str = "Spectrogram channel";

/// The levels a spectrogram shows by default are the app's setting, which its lane's menu shows; the lane's own choice
/// stands whatever the setting becomes (TL-304).
#[test]
fn a_spectrogram_lane_follows_the_levels_setting_until_its_menu_sets_its_own() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let (commands, sound) = opened_with(dir.path(), &crackling());
    let mut h = harness_of(commands.clone(), TimelinePanel::default());
    // the levels follow the colour maps
    h.set_size(egui::vec2(900.0, 1.5 * MENU_ROOM_PX));
    settle(&mut h);
    open_menu(&mut h, sound);
    choose(&mut h, "Spectrogram");
    let output = computed(&mut h, &commands).output.track;
    let quietest = |h: &Harness<'_, State>| h.get_by_label("Quietest area").accesskit_node().toggled();

    open_menu(&mut h, output);
    assert_eq!(stop(&h, LEVELS), "120", "from the data's quietest area unless asked");
    assert_eq!(quietest(&h), Some(Toggled::False));
    sw_timeline_ui::give_levels(&h.ctx, sw_settings::SpectrogramLevels::Quietest);
    h.run_steps(2);
    assert_eq!(quietest(&h), Some(Toggled::True), "the setting's");

    h.get_by_role_and_label(Role::RadioButton, "60").click();
    h.run_steps(3);
    sw_timeline_ui::give_levels(&h.ctx, sw_settings::SpectrogramLevels::All);
    h.run_steps(2);
    assert_eq!(stop(&h, LEVELS), "60", "the lane's own stands");
    assert_eq!(quietest(&h), Some(Toggled::False));
    assert_eq!(h.state().panel.error(), None);
}

#[test]
fn a_mono_sounds_spectrogram_has_no_channel_menu() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let (commands, sound) = opened_with(dir.path(), &crackling());
    let mut h = harness_of(commands.clone(), TimelinePanel::default());
    settle(&mut h);
    open_menu(&mut h, sound);
    choose(&mut h, "Spectrogram");
    let made = computed(&mut h, &commands);
    open_menu(&mut h, made.output.track);
    assert!(h.query_all_by_label("FFT size").next().is_some(), "its menu is open");
    assert!(h.query_by_label("Channel").is_none(), "one channel: nothing to choose");
    assert!(h.query_by_label(CHANNEL_SWITCH).is_none(), "nor in its head");
}

/// The person's way (TL-278): a spectrogram computed, the project saved, closed and opened again in the same app. The
/// spectrogram is drawn again, and asking for another draws that too.
#[test]
fn a_project_saved_closed_and_opened_again_draws_its_spectrogram_and_computes_another() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let (commands, sound) = on_disk(dir.path());
    let mut h = harness_of(commands.clone(), TimelinePanel::default());
    settle(&mut h);
    open_menu(&mut h, sound);
    choose(&mut h, "Spectrogram");
    let made = computed(&mut h, &commands);

    let cx = CallContext::local();
    let served = commands.clone().served();
    let session = served.session();
    let path = futures_lite::future::block_on(session.current(&cx)).expect("the session").path.expect("on disk");
    futures_lite::future::block_on(session.project().save(&cx)).expect("saved");
    futures_lite::future::block_on(session.project().close(&cx)).expect("closed");
    futures_lite::future::block_on(session.open(&cx, path)).expect("opened again");

    let again = computed(&mut h, &commands);
    assert_eq!((again.input, again.steps), (made.input, made.steps), "computed from its recipe");
    assert!(h.state().panel.lane_rect(again.output.track).is_some(), "drawn again");
    open_menu(&mut h, sound);
    choose(&mut h, "Spectrogram");
    let [_, other] = computed_n(&mut h, &commands);
    assert!(h.state().panel.lane_rect(other.output.track).is_some(), "the one asked for is drawn");
    assert_eq!(h.state().panel.frame_spec().led.map(|(_, said)| said), None, "nothing failed");
}

/// A spectrogram asked for in a project open read-only is refused, and the panel says why (TL-278).
#[test]
fn a_spectrogram_a_read_only_project_refuses_says_so() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let (writer, sound) = on_disk(dir.path());
    let cx = CallContext::local();
    let path = futures_lite::future::block_on(writer.clone().served().session().current(&cx))
        .expect("the session")
        .path;
    let (actors, clock) = person_at_held();
    let reader = TestSession::on_files(actors, clock, sw_paths::Folders::under(dir.path().join("reader")));
    futures_lite::future::block_on(reader.clone().served().session().open(&cx, path.expect("on disk"))).expect("opened");
    let mut h = harness_of(reader, TimelinePanel::default());
    settle(&mut h);
    open_menu(&mut h, sound);
    choose(&mut h, "Spectrogram");
    settle(&mut h);
    let (_, said) = h.state().panel.frame_spec().led.expect("the panel says it");
    assert!(said.contains("read-only"), "{said}");
}
