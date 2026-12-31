//! A capture through the command API: what comes onto the tape, what is refused, and how it ends.

use crate::made::{App, LOST, Module, PACKETS, spec, until};
use futures_lite::future::block_on;
use sw_api::Scopewright as _;
use sw_api::sw_api_types::{RunId, TrackRef};
use sw_api::sw_capture_api::{Capture as _, CaptureState, TrackFilterOwned};
use sw_api::sw_net_api::Net as _;
use sw_api::sw_session_api::{FileOpened, FilePathOwned, Session as _, Spill, Tapes as _};
use sw_api::sw_traffic_api::{TrafficErrorOwned, TrafficWay};
use sw_os_traffic::Way;
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;

/// The tracks of packets, each with its run.
fn packets(app: &App) -> Vec<TrackRef> {
    let served = app.bench.commands.clone().served();
    let all = TrackFilterOwned { tape: None, source: None, name: None };
    let page = block_on(served.capture().tracks(&CallContext::local(), all, None, 100)).expect("listed");
    let is_packets = |name: &str| name.to_lowercase().contains("packets");
    page.tracks.iter().filter(|info| is_packets(info.name.as_str())).map(|info| info.track).collect()
}

/// The packets of `track` as the Packets panel lists them.
fn lines(app: &App, track: TrackRef) -> Vec<String> {
    let served = app.bench.commands.clone().served();
    let all = MaxLen::new(String::new()).expect("short");
    let page = block_on(served.net().packets(&CallContext::local(), track, all, None, 100)).expect("a page");
    let line = |line: &sw_api::sw_net_api::PacketLineOwned| {
        let (number, length) = (line.number.get(), line.length.get());
        format!(
            "{number}: {} > {} {length} B, {}",
            line.source.as_str(),
            line.destination.as_str(),
            line.info.as_str()
        )
    };
    page.packets.iter().map(line).collect()
}

fn is_idle(app: &App) -> bool {
    let served = app.bench.commands.clone().served();
    matches!(block_on(served.capture().state(&CallContext::local())), Ok(CaptureState::Idle))
}

#[test]
fn a_capture_is_on_the_tape_as_its_file_would_be() {
    let app = App::new();
    let served = app.bench.commands.clone().served();
    let started = app.record(spec(&["eth0"])).expect("it starts");
    assert_eq!(started.what.as_str(), "What all programs of this PC send and receive over eth0.");
    assert!(
        started.goes_to.as_str().ends_with("The module has no access to the network."),
        "{:?}",
        started.goes_to
    );

    let running = || app.sources().running;
    // the packets and the card, and what the kernel lost
    until("all came and the loss is told", || {
        running().is_some_and(|run| (run.items.get(), run.lost.get()) == (PACKETS as u64 + 1, LOST))
    });
    let run = running().expect("it runs");
    assert!(run.is_open);
    assert!(!run.is_loss_unknown, "the kernel counted it");
    assert!(!is_idle(&app), "it is a recording");
    let again = app.record(spec(&["eth0"])).expect_err("one at a time");
    assert_eq!(again.api(), Some(&TrafficErrorOwned::Running));

    let sources = MaxLen::new(vec![started.source.clone()]).expect("one");
    block_on(served.capture().stop(&CallContext::local(), Some(sources))).expect("it stops");
    until("the recording is over", || is_idle(&app) && running().is_none());
    assert_eq!(app.sources().ended, None, "a stop is no failure");
    until("the packets are on the tape", || packets(&app).len() == 1);
    let live = packets(&app)[0];
    let captured = lines(&app, live);
    assert_eq!(captured.len(), PACKETS, "{captured:?}");
    assert_eq!(app.pc.asked().len(), 1, "one helper was started");

    let path = FilePathOwned(MaxLen::new(app.file.to_str().expect("text").to_owned()).expect("short"));
    let opened = block_on(served.session().tapes().open_file(&CallContext::local(), path, None, Spill::Ask));
    let Ok(FileOpened::Items(opened)) = opened else {
        panic!("a file of items: {opened:?}")
    };
    let of = |run: RunId| packets(&app).into_iter().find(|track| track.run == run);
    until("the file is read", || of(opened.run).is_some_and(|track| lines(&app, track).len() == PACKETS));
    assert_eq!(lines(&app, of(opened.run).expect("read")), captured, "live and file share one path");
}

#[test]
fn packets_for_other_pcs_are_asked_for_by_name_alone() {
    let app = App::new();
    let bad = app.record(spec(&["eth0", "reach:all"])).expect_err("not among the sources");
    assert!(matches!(bad.api(), Some(TrafficErrorOwned::BadSpec { .. })), "{bad:?}");
    // neither do the settings of the program choose what is opened
    let settings = |app: &App| {
        let found = app.bench.commands.traffic_settings(app.sources().programs[0].id.as_str()).expect("it has some");
        let (group, field) = found.sources;
        format!(r#"{{"{group}":{{"{field}":["eth1"]}}}}"#)
    };
    let settings = Some(MaxLen::new(settings(&app)).expect("short"));
    let bad = app
        .record(sw_api::sw_traffic_api::TrafficSpecOwned { settings, ..spec(&["eth0"]) })
        .expect_err("not by a setting");
    assert!(matches!(bad.api(), Some(TrafficErrorOwned::BadSpec { .. })), "{bad:?}");
    assert_eq!(app.pc.asked().len(), 0, "nothing was opened");

    let started = app
        .record(sw_api::sw_traffic_api::TrafficSpecOwned { others: true, ..spec(&["eth0"]) })
        .expect("it starts");
    assert!(started.what.as_str().contains("what other PCs send"), "{:?}", started.what);
    until("the helper was asked", || app.pc.asked().len() == 1);
}

#[test]
fn what_cannot_be_captured_is_refused_with_the_reason() {
    let app = App::new();
    let odd = app.record(spec(&["odd0"])).expect_err("nothing reads it");
    assert!(matches!(odd.api(), Some(TrafficErrorOwned::Refused { .. })), "{odd:?}");
    assert!(app.record(spec(&["gone0"])).is_err());
    assert!(app.record(spec(&[])).is_err());
    assert!(is_idle(&app), "nothing records");

    let app = App::of(Way::None, "exit 1", Module::Allowed);
    let seen = app.sources();
    assert_eq!(seen.way, TrafficWay::NotInstalled);
    assert!(seen.sources.iter().all(|source| source.refused.is_some()), "{seen:?}");
    assert!(app.record(spec(&["eth0"])).is_err());
}

#[test]
fn a_program_without_the_permission_gets_no_traffic() {
    let app = App::of(Way::Asks, "exit 1", Module::WithoutTraffic);
    assert!(app.sources().programs.is_empty(), "it is not offered");
    let refused = app.record(spec(&["eth0"])).expect_err("nobody allowed it");
    assert_eq!(refused.api(), Some(&TrafficErrorOwned::NoProgram));
    assert_eq!(app.pc.asked().len(), 0, "nothing was opened");
}

#[test]
fn a_password_not_entered_ends_the_capture_and_says_so() {
    let app = App::dismissed();
    app.record(spec(&["eth0"])).expect("it asks");
    until("it is over", || app.sources().ended.is_some() && is_idle(&app));
    let why = app.sources().ended.expect("told");
    assert!(why.as_str().contains("nobody entered the password"), "{why:?}");
}
