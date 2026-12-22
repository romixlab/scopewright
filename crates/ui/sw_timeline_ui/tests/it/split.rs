//! Any series lane's menu offers Operators ▸ Split channels (TL-283): a track per channel shows, named after it, and
//! its own menu removes it. A lane of one channel shows the choice off, with the reason.

use crate::session::TestSession;
use crate::sound::{opened_at, opened_channels, person_at_held};
use crate::spectrogram::{choose, open_menu};
use crate::{harness_of, settle};
use egui_kittest::kittest::{NodeT, Queryable};
use std::time::{Duration, Instant};
use sw_api::Scopewright as _;
use sw_api::sw_session_api::{Analyses as _, AnalysesByKind, JobStateOwned, Jobs as _, OperatorInfoOwned, Session as _};
use sw_commands::Commands;
use sw_timeline_ui::TimelinePanel;
use wire_weaver::CallContext;
use ww_si::Nanos;

/// Against a hang only: the clip is split well under a second.
const WAIT: Duration = Duration::from_secs(60);
/// Samples a second of the clips.
const RATE: u32 = 8_000;

/// The session's operators once no job runs.
pub(crate) fn split(commands: &Commands, count: usize) -> Vec<OperatorInfoOwned> {
    let served = commands.clone().served();
    let cx = CallContext::local();
    let started = Instant::now();
    while started.elapsed() < WAIT {
        let (operators, jobs) = futures_lite::future::block_on(async {
            let session = served.session();
            let listed = session.analyses().list(&cx).await.expect("listed").into_inner();
            (AnalysesByKind::of(listed).operators, session.jobs().list(&cx).await.expect("listed"))
        });
        if operators.len() == count && jobs.iter().all(|job| job.state != JobStateOwned::Running) {
            return operators;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("the lane was not split into {count}");
}

#[test]
fn split_channels_shows_a_lane_per_channel_and_remove_takes_one_off() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let (actors, clock) = person_at_held();
    let commands = TestSession::new(actors, clock);
    let saw = sw_sound_testkit::saw(16).take(80_000);
    let frames: Vec<i64> = saw.enumerate().flat_map(|(n, v)| [v / 2, if n % 800 < 400 { 8_000 } else { -8_000 }]).collect();
    let track = opened_channels(&commands, dir.path(), (RATE, 2), &frames, Nanos::new(0));
    let mut h = harness_of(commands.clone(), TimelinePanel::default());
    settle(&mut h);

    open_menu(&mut h, track);
    choose(&mut h, "Operators ⏵");
    choose(&mut h, "Split channels");
    h.step();
    let made = split(&commands, 2);
    settle(&mut h);
    assert_eq!(h.state().panel.error(), None);
    for part in &made {
        assert!(h.state().panel.lane_rect(part.output.track).is_some(), "{part:?} is drawn");
    }
    h.snapshot_options("split_channels", &sw_ui_testkit::snapshot_options());

    open_menu(&mut h, track);
    choose(&mut h, "Operators ⏵");
    assert!(h.get_by_label("Split channels").accesskit_node().is_disabled(), "each channel has its track");
    h.key_press(egui::Key::Escape);
    h.run_steps(2);

    let gone = made.first().expect("the first channel").output.track;
    open_menu(&mut h, gone);
    choose(&mut h, "Remove track");
    h.step();
    let left = split(&commands, 1);
    settle(&mut h);
    assert!(left.iter().all(|part| part.output.track != gone), "{left:?}");
    assert!(h.state().panel.lane_rect(gone).is_none(), "its lane is gone");
}

#[test]
fn a_lane_of_one_channel_shows_split_channels_off() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let samples: Vec<i64> = sw_sound_testkit::saw(16).take(8_000).collect();
    let (commands, track) = opened_at(dir.path(), RATE, &samples);
    let mut h = harness_of(commands, TimelinePanel::default());
    settle(&mut h);
    open_menu(&mut h, track);
    choose(&mut h, "Operators ⏵");
    assert!(h.get_by_label("Split channels").accesskit_node().is_disabled());
}
