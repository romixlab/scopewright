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
    FileOpened, FileTimeSource, JobStateOwned, Jobs as _, OpenedFile, RunDate, Session as _, SessionError, SourceKind, Spill, Tapes as _,
};
use ww_api::prelude::MaxLen;
use ww_si::Nanos;

inventory::submit!(sw_decode::Linked(&sw_decode_net::DECODER));

/// When the first packet came: 13:25 on the day the bench's session starts, 2026-12-17, in seconds of UTC.
const FIRST: u32 = 1_797_513_900;
/// The same on the clock of the session, whose zero is midnight.
const FIRST_AT: i64 = (13 * 3600 + 25 * 60) * 1_000_000_000;

/// The Ethernet frame of a datagram that says `data`, from the port 5000 of 192.0.2.1 to 53 of 192.0.2.2, or back.
pub(crate) fn datagram(is_answer: bool, data: &[u8]) -> Vec<u8> {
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

/// The Ethernet frame of `ether_type` that carries `data`.
pub(crate) fn ethernet(ether_type: u16, data: &[u8]) -> Vec<u8> {
    let mut frame = vec![2, 0, 0, 0, 0, 2, 2, 0, 0, 0, 0, 1];
    frame.extend(ether_type.to_be_bytes());
    frame.extend(data);
    frame
}

/// The IPv4 packet of `protocol` that carries `data` from 192.0.2.1 to 192.0.2.2, or back.
pub(crate) fn ipv4(is_answer: bool, protocol: u8, data: &[u8]) -> Vec<u8> {
    let (from, to) = if is_answer { (2, 1) } else { (1, 2) };
    let mut packet = vec![0x45, 0, 0, 20 + data.len() as u8, 0, 1, 0, 0, 64, protocol, 0, 0];
    packet.extend([192, 0, 2, from, 192, 0, 2, to]);
    packet.extend(data);
    packet
}

/// The TCP segment from port `from` to `to` with the numbers `sequence` and `acknowledgement`, `flags` and `data`.
pub(crate) fn segment((from, to): (u16, u16), (sequence, acknowledgement): (u32, u32), flags: u8, data: &[u8]) -> Vec<u8> {
    let mut segment = [from.to_be_bytes(), to.to_be_bytes()].concat();
    segment.extend([sequence.to_be_bytes(), acknowledgement.to_be_bytes()].concat());
    // a header of 5 words, a window of 1024 bytes, no checksum and nothing urgent
    segment.extend([0x50, flags, 4, 0, 0, 0, 0, 0]);
    segment.extend(data);
    segment
}

/// An ARP question, an echo request in VLAN 5, one of IPv6, and a TCP connection that opens and carries 5 bytes.
fn one_of_each() -> Vec<Vec<u8>> {
    let mut question = vec![
        0, 1, 8, 0, 6, 4, 0, 1, 2, 0, 0, 0, 0, 1, 192, 0, 2, 1, 0, 0, 0, 0, 0, 0, 192, 0, 2, 2,
    ];
    // as short as an Ethernet frame may be
    question.resize(46, 0);

    let mut tagged = vec![0x60, 5, 8, 0];
    tagged.extend(ipv4(false, 1, &[8, 0, 0, 0, 0, 7, 0, 1, b'p', b'i', b'n', b'g']));

    // 8 bytes of ICMPv6, at most 64 hops, from 2001:db8::1 to 2001:db8::2
    let mut echo = vec![0x60, 0, 0, 0, 0, 8, 58, 64];
    for end in [1, 2] {
        echo.extend([0x20, 0x01, 0x0d, 0xb8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, end]);
    }
    echo.extend([128, 0, 0, 0, 0, 7, 0, 1]);

    let (syn, syn_ack, psh_ack) = (0x02, 0x12, 0x18);
    let opens = segment((50_000, 80), (100, 0), syn, b"");
    let answers = segment((80, 50_000), (900, 101), syn_ack, b"");
    let carries = segment((50_000, 80), (101, 901), psh_ack, b"hello");
    vec![
        ethernet(0x0806, &question),
        ethernet(0x8100, &tagged),
        ethernet(0x86dd, &echo),
        ethernet(0x0800, &ipv4(false, 6, &opens)),
        ethernet(0x0800, &ipv4(true, 6, &answers)),
        ethernet(0x0800, &ipv4(false, 6, &carries)),
    ]
}

/// Writes a pcap file of the Ethernet `frames` to `file`, one each millisecond; of each that says so, `kept` bytes.
pub(crate) fn capture(file: &Path, frames: &[(Vec<u8>, usize)]) {
    capture_of(file, 1, frames);
}

/// [capture] of `frames` of the link type `link`.
fn capture_of(file: &Path, link: u32, frames: &[(Vec<u8>, usize)]) {
    let mut all: Vec<u8> = [0xa1b2_c3d4_u32, 0x0004_0002, 0, 0, 65_535, link]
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
pub(crate) async fn opened(bench: &Bench, file: &Path) -> Option<RunDate> {
    opened_file(bench, file).await.1
}

/// [opened], with the file as the command answers it.
pub(crate) async fn opened_file(bench: &Bench, file: &Path) -> (OpenedFile, Option<RunDate>) {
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
            return (opened, crate::onto::listed(bench, run).await.dated);
        }
        tokio::time::advance(Duration::from_millis(100)).await;
        tokio::task::yield_now().await;
    }
    panic!("the packets are not decoded");
}

/// The track whose name holds `name`.
pub(crate) async fn track(bench: &Bench, name: &str) -> TrackRef {
    let tracks = listed(bench, everything()).await;
    let found = tracks.iter().find(|info| info.name.to_lowercase().contains(name));
    found
        .unwrap_or_else(|| panic!("no track {name}: {:?}", tracks.iter().map(|info| info.name.as_str()).collect::<Vec<_>>()))
        .track
}

/// The items of the track `name` as an agent reads them, each with its time from the first packet in microseconds.
pub(crate) async fn told(bench: &Bench, name: &str) -> Vec<String> {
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
    assert_eq!(crate::defined::undefined(&bench), [""; 0], "every type is defined in its run");
}

/// The decoder has a track for each layer it knows. Those of layers that no packet has stay on the list and take no room on
/// the timeline.
#[tokio::test(start_paused = true)]
async fn a_layer_that_no_packet_has_gets_no_lane() {
    let bench = Bench::new();
    let file = bench.root.path().join("dump.pcap");
    capture(&file, &[(datagram(false, b"ping"), 46), (datagram(true, b"pong!"), 47)]);
    opened(&bench, &file).await;
    let has_lane = async |name: &str| !crate::onto::layers(&bench, track(&bench, name).await.track).is_empty();
    for name in ["packets", "ethernet", "ipv4", "udp", "connections"] {
        assert!(has_lane(name).await, "{name} holds items");
    }
    for name in ["vlan", "arp", "ipv6", "icmp", "tcp", "usb", "troubles"] {
        assert!(!has_lane(name).await, "{name} holds nothing");
    }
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

/// Each header gets to its track at its time. Its wording is held by the tests of its describer, not here.
#[tokio::test(start_paused = true)]
async fn each_protocol_comes_the_whole_way_to_its_track_and_the_filter() {
    let bench = Bench::new();
    let file = bench.root.path().join("dump.pcap");
    let frames: Vec<_> = one_of_each().into_iter().map(|frame| (frame.clone(), frame.len())).collect();
    capture(&file, &frames);
    opened(&bench, &file).await;

    let tracks: [(&str, &[u32]); 7] = [
        ("ethernet", &[0, 1, 2, 3, 4, 5]),
        ("vlan", &[1]),
        ("arp", &[0]),
        ("ipv4", &[1, 3, 4, 5]),
        ("ipv6", &[2]),
        // both versions of it
        ("icmp", &[1, 2]),
        ("tcp", &[3, 4, 5]),
    ];
    for (name, at) in tracks {
        let told = told(&bench, name).await;
        let times: Vec<_> = told.iter().filter_map(|line| line.split_once(" us: ")).map(|(time, _)| time.to_owned()).collect();
        let expected: Vec<_> = at.iter().map(|ms| (ms * 1_000).to_string()).collect();
        assert_eq!(times, expected, "{name}: {told:?}");
    }
    let connections = told(&bench, "connections").await;
    let [connection] = connections.as_slice() else {
        panic!("one connection: {connections:?}")
    };
    assert!(
        connection.starts_with("3000 us: TCP 192.0.2.1:50000 - 192.0.2.2:80, 3 packets, 5 B"),
        "{connection}"
    );

    let (net, cx, track) = (bench.served.net(), Bench::agent(), track(&bench, "packets").await);
    let filter = |text: &str| MaxLen::new(text.to_owned()).expect("short");
    let all = net.packets(&cx, track, filter(""), None, 10).await.expect("a page");
    let lines: Vec<_> = all.packets.iter().map(|line| (line.protocol.as_str(), line.is_damaged)).collect();
    let protocols = ["ARP", "ICMP", "ICMPv6", "TCP", "TCP", "TCP"];
    assert_eq!(lines, protocols.map(|protocol| (protocol, false)), "nothing is wrong with any");
    let ends: Vec<_> = all.packets.iter().skip(1).map(|line| (line.source.as_str(), line.destination.as_str())).collect();
    let (there, back) = (("192.0.2.1", "192.0.2.2"), ("192.0.2.2", "192.0.2.1"));
    assert_eq!(ends, [there, ("2001:db8::1", "2001:db8::2"), there, back, there]);

    let filters: [(&str, &[u64]); 8] = [
        ("vlan.id == 5", &[2]),
        ("arp.opcode == 1", &[1]),
        ("ipv6.hlim == 64", &[3]),
        ("icmp.type == 8", &[2]),
        ("icmpv6.type == 128", &[3]),
        ("tcp.port == 80", &[4, 5, 6]),
        ("tcp.flags.syn == 1", &[4, 5]),
        ("tcp.len == 5", &[6]),
    ];
    for (text, numbers) in filters {
        let page = net.packets(&cx, track, filter(text), None, 10).await.expect("a page");
        let passed: Vec<_> = page.packets.iter().map(|line| line.number.get()).collect();
        assert_eq!(passed, numbers, "{text}");
    }

    let tagged = all.packets.iter().nth(1).expect("the frame of VLAN 5");
    let whole = net.packet(&cx, tagged.packet).await.expect("the packet");
    let layers = whole.rows.iter().filter(|row| row.kind == PacketRowKind::Layer).map(|row| row.label.as_str());
    assert_eq!(layers.collect::<Vec<_>>(), ["Frame", "Ethernet", "VLAN tag", "IPv4", "ICMP"]);
}

/// A USB packet of the corpus of the dissectors, whose first three bytes are its link type and what is cut.
fn usb(seed: &[u8]) -> (Vec<u8>, usize) {
    let frame = seed.get(3..).expect("a frame").to_vec();
    let length = frame.len();
    (frame, length)
}

/// USB captured on Linux and on Windows comes to one kind of track, and the same filter finds both.
#[tokio::test(start_paused = true)]
async fn usb_packets_of_either_system_come_to_a_track_and_the_filter() {
    let linux = [
        usb(include_bytes!("../../../../../fuzz/corpus/dissect/usb_ask")),
        usb(include_bytes!("../../../../../fuzz/corpus/dissect/usb_answer")),
    ];
    let windows = [
        usb(include_bytes!("../../../../../fuzz/corpus/dissect/usbpcap_ask")),
        usb(include_bytes!("../../../../../fuzz/corpus/dissect/usbpcap_mouse")),
    ];
    let ask = "0 us: 1.5.0 in GET_DESCRIPTOR device, submit,";
    for (link, frames, second) in [
        (189, linux, "1000 us: 1.5.0 in control, complete, 4 B"),
        (249, windows, "1000 us: 1.6.1 in interrupt, complete, 3 B"),
    ] {
        let bench = Bench::new();
        let file = bench.root.path().join("usb.pcap");
        capture_of(&file, link, &frames);
        opened(&bench, &file).await;
        let told = told(&bench, "usb").await;
        assert!(told.first().is_some_and(|line| line.starts_with(ask)), "{link}: {told:?}");
        assert_eq!(told.get(1).map(String::as_str), Some(second), "{link}");

        let (net, cx, track) = (bench.served.net(), Bench::agent(), track(&bench, "packets").await);
        let filter = MaxLen::new(r#"usb.setup.bRequest == 6 and usb.dst == "1.5.0""#.to_owned()).expect("short");
        let page = net.packets(&cx, track, filter, None, 10).await.expect("a page");
        let lines: Vec<_> = page.packets.iter().map(|line| (line.number.get(), line.source.as_str())).collect();
        assert_eq!(lines, [(1, "host")], "{link}");
        assert_eq!(crate::defined::undefined(&bench), [""; 0], "every type is defined in its run");
    }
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
