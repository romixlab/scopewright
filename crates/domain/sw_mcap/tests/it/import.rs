//! Files of others, by the reader as a module of the app has it.

use crate::recorded::{frames, labels, left_out, lines, numbers, quantities, read, starts_at, states};
use eventfull_table_testkit::{Sample, check_recordings};
use std::collections::BTreeMap;
use sw_mcap::container::{ChannelText, SchemaText, Writer};
use ww_can_bus::{CanId, FrameKind};
use ww_si::Nanos;

const BY_HAND: &[u8] = include_bytes!("../../../../../fuzz/corpus/mcap/by_hand");
const CUT: &[u8] = include_bytes!("../../../../../fuzz/corpus/mcap/cut");
const LZ4: &[u8] = include_bytes!("../../../../../fuzz/corpus/mcap/lz4");
const ZSTD: &[u8] = include_bytes!("../../../../../fuzz/corpus/mcap/zstd");
const ROS: &[u8] = include_bytes!("../../../../../fuzz/corpus/mcap/ros2");
const SECOND: i64 = 1_000_000_000;

/// A file with one topic of JSON messages, each at its second.
fn json(topic: &str, messages: &[(u64, &str)]) -> Vec<u8> {
    let mut file = Vec::new();
    let mut writer = Writer::new(&mut file, "test").expect("a head");
    let none = BTreeMap::new();
    let schema = writer.schema(SchemaText { name: "Any", encoding: "jsonschema", data: b"{}" }).expect("a schema");
    let channel = ChannelText { schema, topic, encoding: "json", metadata: &none };
    let channel = writer.channel(channel).expect("a channel");
    for (at, text) in messages {
        writer.message(channel, Nanos::new(at * 1_000_000_000), text.as_bytes()).expect("a message");
    }
    writer.finish().expect("an end");
    file
}

#[test]
fn numbers_become_graphs_and_a_topic_a_group() {
    let whole = read(BY_HAND).expect("it reads");
    assert_eq!(labels(&whole), ["bench.on", "bench.v", "p.x"]);
    assert_eq!(starts_at(&whole), Some(1_763_200_000_000_000_000), "the clock starts at the first message");
    assert_eq!(numbers(&whole, "bench.v"), [(0, 1.5), (2 * SECOND, 2.0)]);
    assert_eq!(states(&whole, "bench.on"), [(0, "true".to_owned()), (2 * SECOND, "false".to_owned())]);
    assert_eq!(quantities(&whole, "p.x"), [(SECOND, "2.5 V".to_owned())]);
    assert_eq!(left_out(&whole), [""; 0]);
    assert!(whole.rest.notes.is_empty(), "{:?}", whole.rest.notes);
}

/// `lz4` and `zstd` are chunks that the programs of those names compressed.
#[test]
fn chunks_that_other_programs_compressed_read() {
    for file in [LZ4, ZSTD] {
        let whole = read(file).expect("it reads");
        assert_eq!(numbers(&whole, "bench.v").len(), 21);
        assert_eq!(quantities(&whole, "p.x").len(), 20);
        assert_eq!(left_out(&whole), [""; 0]);
    }
}

#[test]
fn a_cut_file_gives_what_is_whole_and_says_that_it_is_cut() {
    let whole = read(CUT).expect("it reads");
    assert_eq!(labels(&whole), ["bench.on", "bench.v"], "the message of the other topic is cut");
    assert_eq!(numbers(&whole, "bench.v"), [(0, 1.5), (2 * SECOND, 2.0)]);
    let left = left_out(&whole);
    assert!(left.iter().any(|text| text.contains("ends without its end mark")), "{left:?}");
}

#[test]
fn messages_of_ros_2_are_values_log_lines_and_frames() {
    let whole = read(ROS).expect("it reads");
    assert_eq!(
        labels(&whole),
        [
            "can0",
            "robot/state.name",
            "robot/state.points[0].z",
            "robot/state.points[1].z",
            "robot/state.x",
            "rosout"
        ]
    );
    assert_eq!(numbers(&whole, "robot/state.x"), [(0, 4.5)]);
    assert_eq!(numbers(&whole, "robot/state.points[0].z"), [(0, -1.0)]);
    assert_eq!(states(&whole, "robot/state.name"), [(0, "ab".to_owned())]);
    assert_eq!(
        lines(&whole, "rosout"),
        [(SECOND, "no answer level=ERROR message=no answer name=node line=12".to_owned())]
    );
    let frames = frames(&whole, "can0");
    let [(at, frame)] = frames.as_slice() else {
        panic!("one frame: {frames:?}")
    };
    assert_eq!((*at, frame.frame.id), (2 * SECOND, CanId::standard(0x123).expect("11 bits")));
    assert_eq!((frame.frame.kind, frame.frame.data.to_vec()), (FrameKind::Data, vec![0x11, 0x22]));
    let left = left_out(&whole);
    assert!(
        left.iter().any(|text| text.contains("odd") && text.contains("cbor")),
        "a topic that is not read is told: {left:?}"
    );
}

#[test]
fn what_has_no_track_is_told_with_the_reason() {
    let long = format!("{{\"scan\": {:?}, \"v\": 1}}", [0; 40]);
    let whole = read(&json("/lidar", &[(1, &long), (2, "{\"v\": "), (3, "{\"v\": \"high\"}")])).expect("it reads");
    assert_eq!(numbers(&whole, "lidar.v"), [(0, 1.0)]);
    let left = left_out(&whole);
    assert!(left.iter().any(|text| text.contains("lidar.scan") && text.contains("40 values")), "{left:?}");
    assert!(left.iter().any(|text| text.contains("do not read to their end: 1")), "{left:?}");
    let notes: Vec<_> = whole.rest.notes.iter().map(|note| note.text.as_str()).collect();
    assert!(notes.iter().any(|text| text.contains("another kind")), "a text among numbers: {notes:?}");
}

#[test]
fn an_item_behind_a_later_one_stands_where_that_does() {
    let whole = read(&json("t", &[(5, "3"), (9, "4")])).expect("it reads");
    assert_eq!(numbers(&whole, "t"), [(0, 3.0), (4 * SECOND, 4.0)], "a message that is one value");
    assert_eq!(starts_at(&whole), None, "5 s after 1970 is no date");
}

#[test]
fn a_file_without_anything_to_show_says_why() {
    for (file, why) in [
        (json("t", &[]), "no messages"),
        (json("t", &[(1, "{\"a\": [")]), "do not read"),
        (b"\x89MCAP0\r\n\x01".to_vec(), "end mark"),
    ] {
        let refused = read(&file).err().map(|error| error.to_string()).unwrap_or_default();
        assert!(refused.contains(why), "{refused:?} does not say {why:?}");
    }
}

#[test]
fn the_reader_keeps_the_contract() {
    let module = sw_mcap::add(eventfull_reader_module::Module::new("test.mcap", "MCAP", "1.0.0", "MIT"));
    let link = eventfull_table_host::FeedLink::in_app(|request, carrier| module.attach(request, carrier));
    let files = [BY_HAND, CUT, LZ4, ZSTD, ROS].map(|bytes| Sample { reader: sw_mcap::MCAP, name: "run.mcap", bytes });
    check_recordings(&module, link, &files, &[]);
}
