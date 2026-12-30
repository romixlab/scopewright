//! A capture of network packets, from its file to its tracks and one packet in full (NET-1).

use crate::Bench;
use crate::reads::{everything, listed, page, query};
use crate::record::TURNS_MAX;
use crate::session::refused;
use crate::sound::path;
use std::path::Path;
use std::time::Duration;
use sw_api::Scopewright as _;
use sw_api_types::{SessionTime, TimeRange, TrackRef};
use sw_net_api::{Net as _, NetErrorOwned, PacketRowKind};
use sw_session_api::{
    FileOpened, FileTimeSource, JobStateOwned, Jobs as _, RunDate, Session as _, SessionError, SourceKind, Spill, Tapes as _,
};
use ww_api::prelude::MaxLen;
use ww_si::Nanos;

inventory::submit!(sw_decode::Linked(&sw_decode_net::DECODER));

/// When the first packet came: 13:25 on the day the bench's session starts, 2026-12-17, in seconds of UTC.
const FIRST: u32 = 1_797_513_900;
/// The same on the clock of the session, whose zero is midnight.
const FIRST_AT: i64 = (13 * 3600 + 25 * 60) * 1_000_000_000;

/// The Ethernet frame of a datagram that says `data`, from the port 5000 of 192.0.2.1 to 53 of 192.0.2.2, or back.
fn datagram(is_answer: bool, data: &[u8]) -> Vec<u8> {
    let ends = [([192, 0, 2, 1], 5000_u16), ([192, 0, 2, 2], 53)];
    let [(from, from_port), (to, to_port)] = if is_answer { [ends[1], ends[0]] } else { ends };
    let mut frame = vec![
        2,
        0,
        0,
        0,
        0,
        2,
        2,
        0,
        0,
        0,
        0,
        1,
        8,
        0,
        0x45,
        0,
        0,
        28 + data.len() as u8,
        0,
        0,
        0,
        0,
        64,
        17,
        0,
        0,
    ];
    frame.extend(from);
    frame.extend(to);
    frame.extend(from_port.to_be_bytes());
    frame.extend(to_port.to_be_bytes());
    frame.extend([0, 8 + data.len() as u8, 0, 0]);
    frame.extend(data);
    frame
}

/// Writes a pcap file of `frames` to `file`, one each millisecond; of each that says so, `kept` bytes.
fn capture(file: &Path, frames: &[(Vec<u8>, usize)]) {
    let mut all: Vec<u8> = [0xa1b2_c3d4_u32, 0x0004_0002, 0, 0, 65_535, 1]
        .iter()
        .flat_map(|value| value.to_le_bytes())
        .collect();
    for (nth, (frame, kept)) in (0..).zip(frames) {
        let head = [FIRST, nth * 1_000, *kept as u32, frame.len() as u32];
        all.extend(head.iter().flat_map(|value| value.to_le_bytes()));
        all.extend(&frame[..*kept]);
    }
    std::fs::write(file, all).expect("written");
}

/// Opens `file` and lets it be read and decoded; what dates its run.
async fn opened(bench: &Bench, file: &Path) -> Option<RunDate> {
    let session = bench.served.session();
    let text = file.to_str().expect("text");
    let reply = session.tapes().open_file(&Bench::person(), path(text), None, Spill::Ask).await;
    let FileOpened::Items(opened) = reply.expect("opened") else {
        panic!("a file of items")
    };
    let run = bench.read(opened).await.run;
    for _ in 0..TURNS_MAX {
        let jobs = session.jobs().list(&Bench::person()).await.expect("the jobs are listed");
        if jobs.iter().all(|job| job.state != JobStateOwned::Running) && jobs.len() > 1 {
            assert!(jobs.iter().all(|job| job.state == JobStateOwned::Done), "{jobs:?}");
            return crate::onto::listed(bench, run).await.dated;
        }
        tokio::time::advance(Duration::from_millis(100)).await;
        tokio::task::yield_now().await;
    }
    panic!("the packets are not decoded");
}

/// The track whose name holds `name`.
async fn track(bench: &Bench, name: &str) -> TrackRef {
    let tracks = listed(bench, everything()).await;
    let found = tracks.iter().find(|info| info.name.to_lowercase().contains(name));
    found
        .unwrap_or_else(|| panic!("no track {name}: {:?}", tracks.iter().map(|info| info.name.as_str()).collect::<Vec<_>>()))
        .track
}

/// The items of the track `name` as an agent reads them, each with its time from the first packet in microseconds.
async fn told(bench: &Bench, name: &str) -> Vec<String> {
    let all = TimeRange::new(SessionTime::new(Nanos::new(0)), SessionTime::new(Nanos::new(i64::MAX))).expect("a range");
    let page = page(bench, query(track(bench, name).await, all)).await;
    page.items
        .iter()
        .map(|item| format!("{} us: {}", (item.at.raw() - FIRST_AT) / 1_000, item.line.as_str()))
        .collect()
}

#[tokio::test(start_paused = true)]
async fn a_capture_opens_as_packets_headers_and_connections() {
    let bench = Bench::new();
    let file = bench.root.path().join("dump.pcap");
    let (question, answer) = (datagram(false, b"ping"), datagram(true, b"pong!"));
    capture(&file, &[(question.clone(), 46), (answer, 47), (question, 38)]);
    let dated = opened(&bench, &file).await;
    assert_eq!(dated, Some(RunDate::File(FileTimeSource::Packets)), "the packets say when");

    assert_eq!(
        told(&bench, "packets").await,
        [
            "0 us: UDP 5000 > 53, 4 B",
            "1000 us: UDP 53 > 5000, 5 B",
            "2000 us: UDP udp: the capture kept too few bytes of the frame"
        ]
    );
    assert_eq!(told(&bench, "ipv4").await.len(), 3);
    assert_eq!(told(&bench, "udp").await, ["0 us: 5000 > 53, 4 B", "1000 us: 53 > 5000, 5 B"]);
    assert_eq!(told(&bench, "connections").await, ["0 us: UDP 192.0.2.1:5000 - 192.0.2.2:53, 2 packets, 9 B"]);
    assert_eq!(
        told(&bench, "troubles").await,
        ["2000 us: frame 3, udp: the capture kept too few bytes of the frame"]
    );
}

#[tokio::test(start_paused = true)]
async fn packets_are_read_by_a_filter_and_one_in_full() {
    let bench = Bench::new();
    let file = bench.root.path().join("dump.pcap");
    capture(&file, &[(datagram(false, b"ping"), 46), (datagram(true, b"pong!"), 47)]);
    opened(&bench, &file).await;
    let (net, cx, track) = (bench.served.net(), Bench::agent(), track(&bench, "packets").await);
    let filter = |text: &str| MaxLen::new(text.to_owned()).expect("short");

    let answers = net.packets(&cx, track, filter("udp.srcport == 53"), None, 10).await.expect("a page");
    let [line] = answers.packets.as_slice() else {
        panic!("one answer: {answers:?}")
    };
    assert_eq!(
        (line.number.get(), line.source.as_str(), line.destination.as_str(), line.info.as_str()),
        (2, "192.0.2.2", "192.0.2.1", "53 > 5000, 5 B")
    );
    assert_eq!((answers.next, answers.looked_at.get()), (None, 2));

    let first = net.packets(&cx, track, filter(""), None, 1).await.expect("a page");
    let rest = net.packets(&cx, track, filter(""), first.next, 1).await.expect("the next page");
    assert_eq!(rest.packets.as_slice(), std::slice::from_ref(line), "the pages go on");

    let whole = net.packet(&cx, line.packet).await.expect("the packet");
    let layers = whole.rows.iter().filter(|row| row.kind == PacketRowKind::Layer).map(|row| row.label.as_str());
    assert_eq!(layers.collect::<Vec<_>>(), ["Frame", "Ethernet", "IPv4", "UDP"]);
    assert_eq!((whole.bytes.len(), whole.is_whole), (47, true));

    let refused = net.packets(&cx, track, filter("udp.prot == 1"), None, 10).await.expect_err("no such field");
    assert!(matches!(refused.api(), Some(NetErrorOwned::BadFilter { .. })), "{refused:?}");
    let other = self::track(&bench, "udp").await;
    let refused = net.packets(&cx, other, filter(""), None, 10).await.expect_err("no frames");
    assert_eq!(refused.api(), Some(&NetErrorOwned::NotPackets));
}

/// A second file of the same name lies on the same tracks, read by the decoder attached already; one undo takes it off.
#[tokio::test(start_paused = true)]
async fn a_file_opened_twice_has_one_decoder() {
    let bench = Bench::new();
    let file = bench.root.path().join("dump.pcap");
    capture(&file, &[(datagram(false, b"ping"), 46)]);
    opened(&bench, &file).await;
    opened(&bench, &file).await;
    let decoded = crate::sources::sources(&bench).await.into_iter().filter(|info| info.kind == SourceKind::Decoded);
    let roles: std::collections::BTreeSet<_> = decoded.map(|info| info.source.role.0.as_str().to_owned()).collect();
    assert_eq!(roles.len(), 1, "{roles:?}");
}

#[tokio::test(start_paused = true)]
async fn a_file_that_is_no_capture_is_refused() {
    let bench = Bench::new();
    let file = bench.root.path().join("dump.pcapng");
    std::fs::write(&file, b"no packets in here").expect("written");
    let session = bench.served.session();
    let reply = session
        .tapes()
        .open_file(&Bench::person(), path(file.to_str().expect("text")), None, Spill::Ask)
        .await;
    assert_eq!(refused(reply), Some(SessionError::NotOpenable));
}
