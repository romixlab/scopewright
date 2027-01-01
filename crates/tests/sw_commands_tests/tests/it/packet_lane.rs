//! The packets that pass a display filter as a lane of their own (NET-7), and the ways to the panel of some of them
//! (NET-6).

use crate::Bench;
use crate::analyses::analysed;
use crate::bursts::ended;
use crate::packets::{capture, datagram, ethernet, ipv4, opened, segment, track};
use crate::project::at;
use crate::reads::{page, query};
use std::path::Path;
use sw_analyses_api::{Analyses as _, AnalysisKind, PacketsInfoOwned, PacketsSettingsOwned, ResultLane};
use sw_api::Scopewright as _;
use sw_api_types::{SessionTime, TimeRange, TrackRef, WidgetSourceOwned};
use sw_capture_api::ItemPlace;
use sw_layouts_api::Layouts as _;
use sw_net::Asked;
use sw_net_api::{Net as _, NetErrorOwned};
use sw_session_api::{JobStateOwned, Jobs as _, Project as _, Session as _, SessionError};
use sw_settings::SaveData;
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;
use ww_si::Nanos;

/// The packets of the port 53, and of two TCP connections that take turns.
fn mixed() -> Vec<(Vec<u8>, usize)> {
    let tcp = |from: u16, sequence, data: &[u8]| ethernet(0x0800, &ipv4(false, 6, &segment((from, 80), (sequence, 0), 0x18, data)));
    let frames = [
        datagram(false, b"ping"),
        tcp(50_000, 100, b"a"),
        tcp(50_001, 700, b"other"),
        datagram(true, b"pong!"),
        tcp(50_000, 101, b"b"),
        tcp(50_001, 705, b"more"),
    ];
    frames.into_iter().map(|frame| (frame.clone(), frame.len())).collect()
}

/// A bench with the capture of [mixed] read and decoded; the track of its packets.
pub(crate) async fn with_capture(bench: &Bench) -> TrackRef {
    let file = bench.root.path().join("dump.pcap");
    capture(&file, &mixed());
    opened(bench, &file).await;
    track(bench, "packets").await
}

fn settings(filter: &str, label: Option<&str>) -> PacketsSettingsOwned {
    PacketsSettingsOwned {
        filter: MaxLen::new(filter.to_owned()).expect("short"),
        label: label.map(|label| MaxLen::new(label.to_owned()).expect("short")),
    }
}

/// The numbers of the packets of `track` that pass `filter`, as the panel lists them, a page of two at a time.
async fn numbers(bench: &Bench, track: TrackRef, filter: &str) -> Vec<u64> {
    let (net, cx) = (bench.served.net(), Bench::person());
    let (mut numbers, mut after) = (Vec::new(), None);
    loop {
        let filter = MaxLen::new(filter.to_owned()).expect("short");
        let page = net.packets(&cx, track, filter, after, 2).await.expect("a page");
        numbers.extend(page.packets.iter().map(|line| line.number.get()));
        after = page.next;
        if after.is_none() {
            return numbers;
        }
    }
}

/// Makes a lane of the packets of `track` that pass `settings`, to the end; what the session says of it.
async fn lane(bench: &Bench, track: TrackRef, settings: PacketsSettingsOwned) -> PacketsInfoOwned {
    let session = bench.served.session();
    let job = session.analyses().start(&Bench::agent(), track, None, settings.into()).await.expect("begun");
    assert_eq!(ended(bench, job).await, JobStateOwned::Done);
    let listed = analysed(&session, &Bench::agent()).await.packets;
    listed.into_iter().find(|lane| lane.job == Some(job)).expect("listed")
}

#[tokio::test(start_paused = true)]
async fn a_lane_holds_exactly_the_packets_the_panel_lists() {
    let bench = Bench::new();
    let input = with_capture(&bench).await;
    let store = bench.commands.captures().store().clone();
    let label = |lane: &PacketsInfoOwned| {
        let described = store.described(lane.output.run).expect("the result's run");
        described.track_by_id(lane.output.track).expect("its track").label.clone()
    };
    for (filter, expected) in [
        ("udp.port == 53", vec![1, 4]),
        ("tcp and tcp.srcport == 50001", vec![3, 6]),
        ("tcp.stream == 0", vec![2, 5]),
        ("udp.stream == 0 or tcp.stream == 1", vec![1, 3, 4, 6]),
        ("frame.number > 90", vec![]),
    ] {
        assert_eq!(numbers(&bench, input, filter).await, expected, "the panel, {filter}");
        let lane = lane(&bench, input, settings(filter, None)).await;
        assert_eq!((lane.input, lane.packets.get()), (input, expected.len() as u64), "{filter}");
        assert_eq!(numbers(&bench, lane.output, "").await, expected, "the lane, {filter}");
        assert_eq!(label(&lane), filter, "the lane is called by its filter");
    }
    let named = lane(&bench, input, settings("udp", Some("Questions"))).await;
    assert_eq!(label(&named), "Questions");

    let session = bench.served.session();
    let dropped = session.analyses().drop(&Bench::agent(), input, AnalysisKind::Packets, named.lane).await;
    dropped.expect("dropped");
    assert_eq!(analysed(&session, &Bench::agent()).await.packets.len(), 5, "the others stay");
}

#[tokio::test(start_paused = true)]
async fn a_lane_of_a_lane_knows_the_connections_of_the_capture() {
    let bench = Bench::new();
    let input = with_capture(&bench).await;
    let tcp = lane(&bench, input, settings("tcp", None)).await;
    let one = lane(&bench, tcp.output, settings("tcp.stream == 1", None)).await;
    assert_eq!((numbers(&bench, one.output, "").await, one.lane), (vec![3, 6], ResultLane(0)));
}

/// Saves the lane of a connection with its data or by its settings alone, and opens the project again.
async fn kept(save: SaveData, file: &Path) {
    let kept = settings("tcp.stream == 1", Some("One connection"));
    {
        let bench = Bench::on_files();
        let mut own = sw_settings::AnalysisSettings::default();
        own.packets.save = save;
        bench.commands.use_analysis_settings(own);
        let input = with_capture(&bench).await;
        lane(&bench, input, kept.clone()).await;
        bench.served.session().project().save_as(&Bench::person(), at(file)).await.expect("saved");
    }
    let bench = Bench::on_files();
    let session = bench.served.session();
    session.open(&Bench::person(), at(file)).await.expect("opened");
    let listed = analysed(&session, &Bench::person()).await.packets;
    let [found] = listed.as_slice() else {
        panic!("one lane: {listed:?}")
    };
    assert_eq!(found.settings, kept);
    assert_eq!(found.job.is_some(), save == SaveData::Never, "computed again without its data");
    if let Some(job) = found.job {
        assert_eq!(ended(&bench, job).await, JobStateOwned::Done);
    }
    assert_eq!(numbers(&bench, found.output, "").await, [3, 6]);
}

#[tokio::test(start_paused = true)]
async fn a_lane_opens_with_its_project() {
    let folder = tempfile::tempdir().expect("a folder that outlives the bench");
    kept(SaveData::Always, &folder.path().join("kept.wwt")).await;
}

#[tokio::test(start_paused = true)]
async fn a_lane_saved_without_its_data_is_computed_again() {
    let folder = tempfile::tempdir().expect("a folder that outlives the bench");
    kept(SaveData::Never, &folder.path().join("again.wwt")).await;
}

#[tokio::test(start_paused = true)]
async fn a_filter_that_is_none_makes_no_lane_and_says_where_and_why() {
    let bench = Bench::new();
    let input = with_capture(&bench).await;
    let udp = track(&bench, "udp").await;
    let session = bench.served.session();
    let before = session.jobs().list(&Bench::agent()).await.expect("the jobs");
    let start = async |on, filter| session.analyses().start(&Bench::agent(), on, None, settings(filter, None).into()).await;
    for (filter, why) in [
        ("udp.port == ", "at byte"),
        ("udp.prot == 53", "no field is called udp.prot"),
        ("  ", "the filter is empty"),
    ] {
        let reply = start(input, filter).await;
        let Err(error @ CallError::Common(_)) = reply else {
            panic!("{filter}: {reply:?}")
        };
        assert!(error.to_string().contains(why), "{filter}: {error}");
    }
    let reply = start(udp, "udp").await;
    assert!(matches!(reply, Err(CallError::Api(SessionError::NotEvents))), "headers are no packets: {reply:?}");
    assert_eq!(
        session.jobs().list(&Bench::agent()).await.expect("the jobs"),
        before,
        "nothing refused starts a job"
    );
}

/// The place of the item of connections at `nth`.
async fn connection(bench: &Bench, nth: usize) -> ItemPlace {
    let all = TimeRange::new(SessionTime::new(Nanos::new(0)), SessionTime::new(Nanos::new(i64::MAX))).expect("a range");
    let connections = track(bench, "connections").await;
    let page = page(bench, query(connections, all)).await;
    page.items.get(nth).expect("a connection").item
}

#[tokio::test(start_paused = true)]
async fn a_connection_leads_to_its_packets() {
    let bench = Bench::new();
    let input = with_capture(&bench).await;
    let (net, cx) = (bench.served.net(), Bench::person());
    let mut found = Vec::new();
    for nth in 0..3 {
        let packets = net.connection(&cx, connection(&bench, nth).await).await.expect("its packets");
        assert_eq!(packets.track, input);
        found.push((packets.filter.as_str().to_owned(), numbers(&bench, input, &packets.filter).await));
    }
    found.sort();
    let expected = [
        ("tcp.stream == 0", vec![2, 5]),
        ("tcp.stream == 1", vec![3, 6]),
        ("udp.stream == 0", vec![1, 4]),
    ];
    assert_eq!(found, expected.map(|(filter, numbers)| (filter.to_owned(), numbers)));

    let packets = net.packets(&cx, input, MaxLen::default(), None, 1).await.expect("a page");
    let packet = packets.packets.first().expect("one").packet;
    let refused = net.connection(&cx, packet).await.expect_err("a packet is no connection");
    assert_eq!(refused.api(), Some(&NetErrorOwned::NotAConnection));
}

#[tokio::test(start_paused = true)]
async fn the_panel_opens_on_a_filter_that_reads_and_on_no_other() {
    let bench = Bench::new();
    let input = with_capture(&bench).await;
    let (net, cx) = (bench.served.net(), Bench::person());
    let filter = |text: &str| MaxLen::new(text.to_owned()).expect("short");
    let refused = net.open(&cx, input, filter("udp"), false, None).await.expect_err("no such view");
    assert!(matches!(refused.api(), Some(NetErrorOwned::NotOpened { .. })), "{refused:?}");
    assert_eq!(bench.commands.packet_panels().take(input), None, "nothing waits for a panel that did not open");

    bench.commands.set_widget_kinds(["packets".to_owned()]);
    let refused = net.open(&cx, input, filter("udp.prot"), false, None).await.expect_err("no field");
    assert!(matches!(refused.api(), Some(NetErrorOwned::BadFilter { .. })), "{refused:?}");
    net.open(&cx, input, filter("udp"), true, None).await.expect("opened");
    let widgets = bench.served.layouts().widgets(&cx).await.expect("the widgets");
    let widget = widgets.iter().find(|widget| widget.kind.as_str() == "packets").expect("the panel");
    assert_eq!(widget.source, Some(WidgetSourceOwned::Track(input)));
    let asked = Asked { filter: "udp".to_owned(), asks: true };
    assert_eq!(bench.commands.packet_panels().take(input), Some(asked), "left for the panel that opens");
}
