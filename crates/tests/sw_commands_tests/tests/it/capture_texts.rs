//! What people wrote into a pcapng file, its longest frames, and packets kept in a project beside the signals of a bus
//! (NET-2).

use crate::Bench;
use crate::packets::{datagram, ethernet, opened, opened_file, told, track};
use std::path::Path;
use sw_api::Scopewright as _;
use sw_api_types::TrackRef;
use sw_net_api::Net as _;
use sw_net_items::{COMMENT_MAX, FRAME_BYTES_MAX, INTERFACE_NAME_MAX};
use ww_api::prelude::MaxLen;

/// When the packets came, in microseconds since 1970: 13:25 on the day the bench's session starts.
const FIRST: u64 = 1_797_513_900_000_000;
/// The type of an interface's block, and of a packet's.
const INTERFACE: u32 = 1;
const PACKET: u32 = 6;
/// The options of a block that are a comment, the name of an interface and its description.
const COMMENT: u16 = 1;
const NAME: u16 = 2;
const DESCRIPTION: u16 = 3;

/// Longest frames of which the bytes are more than one request to a decoder holds, 8 MiB.
const MANY: u64 = 34;

/// Bytes with zeros after them to a multiple of 4.
fn padded(bytes: &[u8]) -> Vec<u8> {
    let mut padded = bytes.to_vec();
    padded.resize(bytes.len().next_multiple_of(4), 0);
    padded
}

fn words(words: &[u32]) -> Vec<u8> {
    words.iter().flat_map(|word| word.to_le_bytes()).collect()
}

/// A block of a pcapng file of type `kind`, whose `body` the `options` follow.
fn block(kind: u32, body: &[u8], options: &[(u16, &str)]) -> Vec<u8> {
    let mut all = padded(body);
    for (option, text) in options {
        all.extend([*option, text.len() as u16].iter().flat_map(|value| value.to_le_bytes()));
        all.extend(padded(text.as_bytes()));
    }
    let total = all.len() as u32 + 12;
    [words(&[kind, total]), all, words(&[total])].concat()
}

/// The block a file begins with.
fn section() -> Vec<u8> {
    block(0x0a0d_0d0a, &words(&[0x1a2b_3c4d, 1, u32::MAX, u32::MAX]), &[])
}

/// An interface of Ethernet frames.
fn interface(options: &[(u16, &str)]) -> Vec<u8> {
    block(INTERFACE, &words(&[1, 0]), options)
}

/// The packet `data` of `interface`, `after` the first in microseconds.
fn packet((interface, after): (u32, u64), data: &[u8], options: &[(u16, &str)]) -> Vec<u8> {
    let (at, length) = (FIRST + after, data.len() as u32);
    let head = words(&[interface, (at >> 32) as u32, at as u32, length, length]);
    block(PACKET, &[head, data.to_vec()].concat(), options)
}

/// Writes `blocks` as a file of `bench` and opens it; the phase its job ended in.
async fn open(bench: &Bench, blocks: &[Vec<u8>]) -> String {
    let file = bench.root.path().join("dump.pcapng");
    std::fs::write(&file, blocks.concat()).expect("written");
    let (opened, _) = opened_file(bench, &file).await;
    crate::ogg::phase(bench, opened).await
}

/// The numbers of the packets of `track` that pass the filter `text`.
async fn passing(bench: &Bench, track: TrackRef, text: &str) -> Vec<u64> {
    let text = MaxLen::new(text.to_owned()).expect("short");
    let page = bench.served.net().packets(&Bench::agent(), track, text, None, 200).await.expect("a page");
    page.packets.iter().map(|line| line.number.get()).collect()
}

#[tokio::test(start_paused = true)]
async fn names_and_comments_come_the_whole_way_to_the_tree_and_the_filter() {
    let bench = Bench::new();
    let retry = "a \"retry\"\nof the first";
    let phase = open(
        &bench,
        &[
            section(),
            interface(&[
                (NAME, "eth0"),
                (DESCRIPTION, "the port of the bench"),
                (COMMENT, "cable 7"),
                (COMMENT, "moved"),
            ]),
            packet((0, 0), &datagram(false, b"ping"), &[]),
            packet((0, 1_000), &datagram(false, b"ping"), &[(COMMENT, retry)]),
            // an interface may come after packets
            interface(&[]),
            packet((1, 2_000), &datagram(true, b"pong!"), &[]),
        ],
    )
    .await;
    assert_eq!(phase, "reading", "nothing is missing");
    assert_eq!(
        told(&bench, "interfaces").await,
        [
            "0 us: eth0, Ethernet, the port of the bench, cable 7 moved",
            "0 us: interface 1, Ethernet"
        ]
    );
    assert_eq!(crate::defined::undefined(&bench), [""; 0], "every type is defined in its run");

    let track = track(&bench, "packets").await;
    let filters: [(&str, &[u64]); 6] = [
        ("frame.interface_name == \"eth0\"", &[1, 2]),
        ("frame.interface_name", &[1, 2]),
        ("frame.interface_name in {\"eth1\", \"eth0\"} and frame.comment", &[2]),
        ("frame.comment contains \"retry\"", &[2]),
        ("frame.comment == \"a \\\"retry\\\"\\nof the first\"", &[2]),
        ("not frame.comment", &[1, 3]),
    ];
    for (text, numbers) in filters {
        assert_eq!(passing(&bench, track, text).await, numbers, "{text}");
    }

    let net = bench.served.net();
    let all = net.packets(&Bench::agent(), track, MaxLen::default(), None, 10).await.expect("a page");
    let mut texts = Vec::new();
    for line in all.packets.iter() {
        let whole = net.packet(&Bench::agent(), line.packet).await.expect("the packet");
        let of = |name: &str| whole.rows.iter().find(|row| row.name.as_str() == name).map(|row| row.value.as_str().to_owned());
        texts.push((of("frame.interface_name"), of("frame.comment")));
    }
    let name = Some("eth0".to_owned());
    assert_eq!(texts, [(name.clone(), None), (name, Some(retry.to_owned())), (None, None)]);
}

/// More of the longest frames than one request to a decoder holds, each with the longest texts, and one that is longer.
#[tokio::test(start_paused = true)]
async fn the_longest_frames_are_decoded_and_what_is_cut_is_told() {
    let bench = Bench::new();
    let (name, comment) = ("n".repeat(INTERFACE_NAME_MAX), "c".repeat(COMMENT_MAX));
    let longest = ethernet(0x88b5, &vec![0; FRAME_BYTES_MAX - 14]);
    let longer = ethernet(0x88b5, &vec![0; FRAME_BYTES_MAX]);
    let mut blocks = vec![section(), interface(&[(NAME, &name)])];
    blocks.extend((0..MANY).map(|nth| packet((0, nth), &longest, &[(COMMENT, &comment)])));
    let whole = open(&bench, &blocks).await;
    assert_eq!(whole, "reading", "nothing is cut");
    assert_eq!(told(&bench, "ethernet").await.len() as u64, MANY, "each is decoded");
    assert_eq!(told(&bench, "troubles").await, [""; 0]);

    let bench = Bench::new();
    let more = format!("{comment}c");
    let cut = open(&bench, &[section(), interface(&[]), packet((0, 0), &longer, &[(COMMENT, &more)])]).await;
    assert_eq!(cut, "read, but long packets are cut and long texts are cut");
    assert_eq!(told(&bench, "ethernet").await.len(), 1, "it is decoded");
    let track = track(&bench, "packets").await;
    assert_eq!(passing(&bench, track, "frame.cap_len == 262144 and frame.len == 262158").await, [1]);
}

/// Writes a capture of one packet with a comment to `file`.
pub(crate) fn commented(file: &Path) {
    let blocks = [
        section(),
        interface(&[(NAME, "eth0")]),
        packet((0, 0), &datagram(false, b"ping"), &[(COMMENT, "first")]),
    ];
    std::fs::write(file, blocks.concat()).expect("written");
}

/// The items of the track `name` as an agent reads them, without their times: another start has another zero.
async fn lines(bench: &Bench, name: &str) -> Vec<String> {
    let told = told(bench, name).await;
    told.iter().map(|line| line.split_once(": ").expect("a time first").1.to_owned()).collect()
}

/// The packets that [commented] wrote are in `bench`, shown and filtered.
pub(crate) async fn assert_commented(bench: &Bench) {
    assert_eq!(lines(bench, "packets").await, ["UDP 5000 > 53, 4 B"]);
    assert_eq!(lines(bench, "interfaces").await, ["eth0, Ethernet"]);
    let track = track(bench, "packets").await;
    assert_eq!(passing(bench, track, "udp.dstport == 53 and frame.comment == \"first\"").await, [1]);
    assert_eq!(passing(bench, track, "udp.dstport == 54").await, [0; 0]);
}

/// Opens the file at `file` in `bench`, which [commented] wrote.
pub(crate) async fn open_commented(bench: &Bench, file: &Path) {
    opened(bench, file).await;
    assert_commented(bench).await;
}

/// What a reader leaves out or moves is said too.
#[tokio::test(start_paused = true)]
async fn a_capture_cut_short_says_that_some_of_it_is_left_out() {
    let bench = Bench::new();
    let mut last = packet((0, 1), &datagram(false, b"ping"), &[]);
    last.truncate(30);
    let phase = open(&bench, &[section(), interface(&[]), packet((0, 0), &datagram(false, b"ping"), &[]), last]).await;
    assert_eq!(phase, "read, but some of it is left out");
}
