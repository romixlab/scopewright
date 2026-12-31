//! A heat map whose settings put the lowest bin on top draws its lane so as it first shows; a turn in the lane's menu
//! after that stands (TL-266).

use crate::bursts::with_bursts;
use crate::demo::SNAPSHOTS;
use crate::spectrogram::open_menu;
use crate::{State, settle};
use egui::accesskit::Toggled;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use std::time::{Duration, Instant};
use sw_api::Scopewright as _;
use sw_api::sw_analyses_api::{Analyses as _, AnalysesByKind, HEAT_MAP_FIELD_MAX, HeatMapInfoOwned, HeatMapSettingsOwned};
use sw_api::sw_session_api::{JobStateOwned, Jobs as _, Session as _};
use sw_api_types::TrackRef;
use sw_commands::Commands;
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;
use ww_si::{Count, Nanos};

/// Against a hang only: the clip's bursts are counted well under a second.
const WAIT: Duration = Duration::from_secs(60);

/// Starts a heat map of the peaks of `bursts`, its lowest bin on top, and steps the window until it is counted and
/// its lane drawn; that heat map.
fn started(h: &mut Harness<'_, State>, commands: &Commands, bursts: TrackRef) -> HeatMapInfoOwned {
    commands.set_snapshots(&SNAPSHOTS);
    let served = commands.clone().served();
    let cx = CallContext::local();
    let settings = HeatMapSettingsOwned {
        window: Nanos::new(1_000_000_000),
        step: Nanos::new(1_000_000_000),
        field: MaxLen::<String, HEAT_MAP_FIELD_MAX>::new("peak".to_owned()).expect("short"),
        origin: 0,
        width: 3,
        bins: Count::new(4),
        pow10: -1,
        label: None,
        low_end_on_top: true,
    };
    futures_lite::future::block_on(served.session().analyses().start(&cx, bursts, None, settings.into())).expect("begun");
    let started = Instant::now();
    while started.elapsed() < WAIT {
        h.step();
        let (listed, jobs) = futures_lite::future::block_on(async {
            let session = served.session();
            (
                AnalysesByKind::of(session.analyses().list(&cx).await.expect("listed").into_inner()).heat_maps,
                session.jobs().list(&cx).await.expect("listed"),
            )
        });
        let done = jobs.iter().all(|job| job.state != JobStateOwned::Running);
        if let Some(one) = listed.first().filter(|_| done) {
            settle(h);
            if h.state().panel.lane_rect(one.output.track).is_some() {
                return one.clone();
            }
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("the heat map was not counted");
}

/// Whether the lane menu has the axis start at the top.
fn on_top(h: &Harness<'_, State>) -> Option<Toggled> {
    h.get_by_label("Top").accesskit_node().toggled()
}

#[test]
fn a_heat_map_with_its_low_end_on_top_draws_so_until_its_menu_turns_it() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let (mut h, commands, _, bursts) = with_bursts(dir.path());
    let heat_map = started(&mut h, &commands, bursts.output);
    assert!(heat_map.settings.low_end_on_top, "listed as started");
    let lane = heat_map.output.track;
    // Room for the whole menu.
    h.set_size(egui::vec2(900.0, 800.0));
    settle(&mut h);

    open_menu(&mut h, lane);
    assert_eq!(on_top(&h), Some(Toggled::True), "the settings set it as the lane first showed");
    h.get_by_label("Bottom").click();
    h.run_steps(2);
    assert_eq!(on_top(&h), Some(Toggled::False), "turned in the menu");
    h.key_press(egui::Key::Escape);
    settle(&mut h);

    open_menu(&mut h, lane);
    assert_eq!(on_top(&h), Some(Toggled::False), "the menu's turn stands over the settings");
}
