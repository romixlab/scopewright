//! A bursts lane's menu offers Analyse ▸ Groups of bursts: a lane under it shows each burst again with its group, and that
//! lane's menu says what they are compared by; a change measures them again and Remove takes the lane away (TL-388).

use crate::bursts::{ticked, with_bursts};
use crate::spectrogram::{choose, choose_far, open_menu};
use crate::{State, settle};
use egui::accesskit::Toggled;
use egui_kittest::Harness;
use std::time::{Duration, Instant};
use sw_api::Scopewright as _;
use sw_api::sw_analyses_api::{Analyses as _, AnalysesByKind, BurstGroupsInfo, BurstGroupsSettings, BurstsAlike};
use sw_api::sw_session_api::{JobId, JobStateOwned, Jobs as _, Session as _};
use sw_commands::Commands;
use wire_weaver::CallContext;

/// Against a hang only: the bursts of the clip are measured well under a second.
const WAIT: Duration = Duration::from_secs(60);

/// The groups of bursts the session lists.
fn listed(commands: &Commands) -> Vec<BurstGroupsInfo> {
    let served = commands.clone().served();
    let all = futures_lite::future::block_on(served.session().analyses().list(&CallContext::local()));
    AnalysesByKind::of(all.expect("listed").into_inner()).burst_groups
}

/// Steps the window until the session's one result is measured by a job other than `before` and its lane is drawn.
fn measured(h: &mut Harness<'_, State>, commands: &Commands, before: Option<JobId>) -> BurstGroupsInfo {
    let served = commands.clone().served();
    let started = Instant::now();
    while started.elapsed() < WAIT {
        h.step();
        let jobs = futures_lite::future::block_on(served.session().jobs().list(&CallContext::local())).expect("listed");
        let done = jobs.iter().all(|job| job.state != JobStateOwned::Running);
        let found = listed(commands).first().copied();
        if let Some(one) = found.filter(|one| done && one.job.is_some() && one.job != before) {
            settle(h);
            if h.state().panel.lane_rect(one.output.track).is_some() {
                return one;
            }
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("the bursts were not measured");
}

#[test]
fn a_bursts_lane_gets_its_groups_and_their_menu_changes_and_removes_them() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let (mut h, commands, _, bursts) = with_bursts(dir.path());
    // Room for the whole menu.
    h.set_size(egui::vec2(900.0, 1_000.0));
    settle(&mut h);

    open_menu(&mut h, bursts.output.track);
    choose_far(&mut h, "Groups of bursts");
    let first = measured(&mut h, &commands, None);
    assert_eq!((first.input, first.settings), (bursts.output, BurstGroupsSettings::DEFAULT));
    assert_eq!(first.bursts.get(), 4, "a burst for each of the lane above");

    open_menu(&mut h, first.output.track);
    choose(&mut h, "Compare by ⏵");
    assert_eq!(ticked(&h, "Peak"), Some(Toggled::True), "compared at first");
    assert_eq!(ticked(&h, "Shape"), Some(Toggled::False), "not compared at first");
    choose(&mut h, "Shape");
    let second = measured(&mut h, &commands, first.job);
    assert_eq!(second.settings.by, BurstsAlike::Both, "the shape beside the sizes");
    assert_eq!(second.bursts.get(), 4, "measured again");

    open_menu(&mut h, second.output.track);
    choose_far(&mut h, "Remove groups");
    assert_eq!(listed(&commands), [], "removed");
}
