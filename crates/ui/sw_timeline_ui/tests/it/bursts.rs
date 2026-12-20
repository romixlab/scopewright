//! A series lane's menu offers Analyse ▸ Bursts: the bursts are found in the background and show as an events lane
//! right under the series, a span per burst. Its thresholds are ticked in its own lane's menu, a change finds them
//! again, and a preset of the settings applies all of them at once (TL-15).

use crate::session::TestSession;
use crate::sound::opened_at;
use crate::spectrogram::{choose, open_menu};
use crate::{State, harness_of, settle};
use egui::accesskit::Toggled;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use std::time::{Duration, Instant};
use sw_api::Scopewright as _;
use sw_api::sw_session_api::{Analyses as _, AnalysesByKind, BurstsInfo, JobId, JobStateOwned, Jobs as _, Session as _};
use sw_api_types::TrackId;
use sw_commands::Commands;
use sw_timeline_ui::TimelinePanel;
use wire_weaver::CallContext;

/// Against a hang only: the bursts of the clip are found well under a second.
const WAIT: Duration = Duration::from_secs(60);
/// Samples a second of the clip.
const RATE: u32 = 48_000;
/// Seconds of the clip: from 0 it covers the window around the held session time.
const SECONDS: usize = 20;
/// Where the clip's clicks start, in seconds.
const CLICKS: [usize; 4] = [2, 4, 6, 8];
/// Samples of a click: 2 ms.
const CLICK: usize = 96;

/// Steps the window until the session's one bursts result is found by a job other than `before` and its lane is
/// drawn; that result.
pub(crate) fn found(h: &mut Harness<'_, State>, commands: &Commands, before: Option<JobId>) -> BurstsInfo {
    let served = commands.clone().served();
    let cx = CallContext::local();
    let started = Instant::now();
    while started.elapsed() < WAIT {
        h.step();
        let (listed, jobs) = futures_lite::future::block_on(async {
            let session = served.session();
            (
                AnalysesByKind::of(session.analyses().list(&cx).await.expect("listed").into_inner()).bursts,
                session.jobs().list(&cx).await.expect("listed"),
            )
        });
        let done = jobs.iter().all(|job| job.state != JobStateOwned::Running);
        if let Some(one) = listed.first().copied().filter(|one| done && one.job.is_some() && one.job != before) {
            let job = jobs.iter().find(|job| Some(job.id) == one.job).expect("its job");
            assert_eq!(job.state, JobStateOwned::Done, "{job:?}");
            settle(h);
            return one;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("the bursts were not found");
}

/// Whether the entry `label` of an open menu is ticked.
fn ticked(h: &Harness<'_, State>, label: &str) -> Option<Toggled> {
    h.get_by_label(label).accesskit_node().toggled()
}

/// The timeline over a sound file in `dir` of a click at 2, 4, 6 and 8 s, with the app's default presets, whose
/// bursts were found from its lane's menu: the window, the session, the sound's track and the bursts.
pub(crate) fn with_bursts(dir: &std::path::Path) -> (Harness<'static, State>, TestSession, TrackId, BurstsInfo) {
    let at: Vec<usize> = CLICKS.iter().map(|s| s * RATE as usize).collect();
    let samples = sw_sound_testkit::clicks(16, SECONDS * RATE as usize, &at, CLICK);
    let (commands, sound) = opened_at(dir, RATE, &samples);
    let presets = sw_settings::BurstsSettings::default();
    assert!(commands.use_bursts_presets(&presets).is_empty(), "the default presets are taken");
    let mut h = harness_of(commands.clone(), TimelinePanel::default());
    settle(&mut h);

    open_menu(&mut h, sound);
    choose(&mut h, "Analyse ⏵");
    choose(&mut h, "Bursts");
    let first = found(&mut h, &commands, None);
    assert_eq!(h.state().panel.error(), None);
    (h, commands, sound, first)
}

#[test]
fn analyse_bursts_shows_a_span_per_click_under_the_sound_and_its_thresholds_and_presets_rerun_it() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let (mut h, commands, sound, first) = with_bursts(dir.path());
    let presets = sw_settings::BurstsSettings::default();
    assert_eq!(first.found.get(), 4, "a burst per click");
    let output = first.output.track;
    let (above, under) = (
        h.state().panel.lane_rect(sound).expect("the sound's lane"),
        h.state().panel.lane_rect(output).expect("the bursts' lane"),
    );
    assert!(
        under.top() >= above.bottom() && under.top() - above.bottom() < 40.0,
        "right under: {above:?} {under:?}"
    );
    h.snapshot_options("bursts_track", &sw_ui_testkit::snapshot_options());

    open_menu(&mut h, sound);
    choose(&mut h, "Analyse ⏵");
    assert!(!h.get_by_label("Bursts").accesskit_node().is_disabled(), "a series takes bursts again (TL-249)");
    h.key_press(egui::Key::Escape);
    h.run_steps(2);

    open_menu(&mut h, output);
    choose(&mut h, "Ratio on ⏵");
    assert_eq!(ticked(&h, "12 dB"), Some(Toggled::True), "the threshold that holds");
    assert_eq!(ticked(&h, "15 dB"), Some(Toggled::False));
    choose(&mut h, "15 dB");
    let second = found(&mut h, &commands, first.job);
    let ratio = second.settings.ratio.expect("a ratio criterion");
    assert_eq!((ratio.on.get(), ratio.off.get()), (150, 60), "a new start, the end kept");
    assert_eq!(second.found.get(), 4, "found again");
    assert!(h.state().panel.lane_rect(second.output.track).is_some(), "drawn again");

    let output = second.output.track;
    open_menu(&mut h, output);
    choose(&mut h, "Presets ⏵");
    assert_eq!(ticked(&h, "Ice crackle"), Some(Toggled::False), "not its settings yet");
    choose(&mut h, "Ice crackle");
    let third = found(&mut h, &commands, second.job);
    let ice = presets.presets.first().expect("the first preset");
    let ratio = third.settings.ratio.expect("a ratio criterion");
    assert_eq!(
        (third.settings.short.get(), third.settings.gap.get(), ratio.on.get(), third.settings.level),
        (ice.short.get(), ice.gap.get(), ice.ratio.expect("its ratio").on.get(), None),
        "every threshold of the preset"
    );
    assert_eq!(third.found.get(), 4, "the clicks again");
    let output = third.output.track;
    open_menu(&mut h, output);
    choose(&mut h, "Presets ⏵");
    assert_eq!(ticked(&h, "Ice crackle"), Some(Toggled::True), "the preset that holds");
    h.key_press(egui::Key::Escape);
    h.run_steps(2);

    open_menu(&mut h, output);
    choose(&mut h, "Remove bursts");
    let served = commands.served();
    let left = AnalysesByKind::of(
        futures_lite::future::block_on(served.session().analyses().list(&CallContext::local()))
            .expect("listed")
            .into_inner(),
    )
    .bursts;
    assert!(left.is_empty(), "removed");
}
