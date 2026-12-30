//! An events lane shown by a script of the project, chosen in its menu (SCR-12).

use crate::bursts::ticked;
use crate::record::Bench;
use crate::spectrogram::{choose, choose_far, open_menu};
use crate::{HELD_AT_NS, State, harness, settle};
use egui::accesskit::Toggled;
use egui_kittest::Harness;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};
use sw_api::Scopewright as _;
use sw_api::sw_script_api::{NewScriptOwned, ScriptUse, Scripts as _};
use sw_api::sw_session_api::{LookStateOwned, Looks as _, Session as _, TrackLookInfoOwned};
use sw_api_types::TrackId;
use sw_capture::{EventsTrack, Tick, TrackHints};
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;

/// Against a hang only: a look of one item answers well under a second.
const WAIT: Duration = Duration::from_secs(10);
/// The submenu, as the menu names it while it is folded.
const LOOK: &str = "Look ⏵";

/// A lane of one text two seconds in, in a session with the looks `fix`, which shows it, and `wrong`, which fails at it.
fn with_looks() -> (Bench, Harness<'static, State>, TrackId) {
    let bench = Bench::new();
    let settings = sw_settings::ScriptsSettings::default();
    bench.commands.use_scripts(Arc::new(sw_script_rhai::Rhai), settings);
    let mut capture = bench.commands.captures().begin(1).expect("a run");
    let shape = EventsTrack {
        label: "fixes",
        dimensions: &[],
        item_crate: sw_items::ITEMS_VERSION,
        item_path: "Text",
        item_wire: sw_items::WIRE,
        spans: false,
    };
    let (track, mut writer) = capture.add_events(&shape, TrackHints::default()).expect("a track");
    let at = Tick(2_000_000_000);
    writer.push(at, at, 0, &[]).expect("written");
    bench.commands.captures().show(capture.id()).expect("on its track");
    drop(writer);
    capture.close().expect("closed");
    let served = bench.commands.clone().served();
    for (name, text) in [
        ("fix", "fn show(item) { #{ label: \"fix\" } }"),
        ("wrong", "fn show(item) { item.no_such() }"),
    ] {
        let new = NewScriptOwned {
            name: MaxLen::new(name.to_owned()).expect("short"),
            used_as: ScriptUse::Look,
            text: MaxLen::new(text.to_owned()).expect("short"),
        };
        bench.run(async { served.scripts().create(&CallContext::local(), new).await }).expect("it is made");
    }
    let mut h = harness(bench.commands.clone());
    bench.clock.now_ns.store(HELD_AT_NS, Ordering::SeqCst);
    settle(&mut h);
    (bench, h, track)
}

fn looks(bench: &Bench) -> Vec<TrackLookInfoOwned> {
    let served = bench.commands.clone().served();
    let listed = bench.run(async { served.session().looks().list(&CallContext::local()).await });
    listed.expect("listed").into_inner()
}

/// Steps the window until the looks are as `wanted` says.
#[track_caller]
fn until(h: &mut Harness<'_, State>, bench: &Bench, wanted: impl Fn(&[TrackLookInfoOwned]) -> bool) {
    let started = Instant::now();
    while !wanted(&looks(bench)) {
        assert!(started.elapsed() < WAIT, "it never came: {:?}, {:?}", looks(bench), h.state().panel.error());
        bench.run(tokio::task::yield_now());
        h.step();
    }
    settle(h);
}

#[test]
fn a_look_is_chosen_in_the_menu_and_runs_once_its_lane_is_drawn() {
    let (bench, mut h, track) = with_looks();
    open_menu(&mut h, track);
    choose_far(&mut h, LOOK);
    assert_eq!(ticked(&h, "Plain fields"), Some(Toggled::True), "no script is chosen");
    choose(&mut h, "wrong");
    // it fails at the item, so it was asked for it
    let failed = |looks: &[TrackLookInfoOwned]| matches!(looks, [one] if matches!(one.state, LookStateOwned::Failed { .. }));
    until(&mut h, &bench, failed);

    open_menu(&mut h, track);
    choose_far(&mut h, LOOK);
    assert_eq!(ticked(&h, "wrong"), Some(Toggled::True), "it is the look, though it failed");
    choose(&mut h, "fix");
    until(
        &mut h,
        &bench,
        |looks| matches!(looks, [one] if one.state == LookStateOwned::Shows && one.name.as_ref().is_some_and(|name| name.as_str() == "fix")),
    );

    open_menu(&mut h, track);
    choose_far(&mut h, LOOK);
    choose(&mut h, "Plain fields");
    until(&mut h, &bench, <[_]>::is_empty);
    assert_eq!(h.state().panel.error(), None);
}
