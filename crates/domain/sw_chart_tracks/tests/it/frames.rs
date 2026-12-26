//! Charts of a CAN bus's frames.

use crate::{Made, led};
use sw_chart_tracks::{ChartKind, NoChart, Spec};
use ww_api::prelude::{MaxLen, U11};
use ww_api::shrink_wrap::SerializeShrinkWrapOwned as _;
use ww_can_bus::{CanId, FrameKind, FrameOwned, RxFrameOwned};

fn frame(at: [i64; 2], id: u16) -> ([i64; 2], Vec<u8>) {
    let id = CanId::Standard(U11::new(id).expect("11 bits"));
    let frame = FrameOwned {
        id,
        kind: FrameKind::Data,
        data: MaxLen::new(vec![0xAB]).expect("one byte"),
    };
    (at, RxFrameOwned { frame, filter: None }.to_ww_bytes_owned().expect("the frame encodes"))
}

#[test]
fn the_load_of_a_bus_leads_from_a_bar_to_its_frames() {
    let mut made = Made::new(&sw_can::frame_track(&[]));
    // 250 us of every 1 ms: 200 us of 0x100 and 50 us of 0x200
    made.push((0..100).flat_map(|n| {
        [
            frame([n * 1_000, n * 1_000 + 200], 0x100),
            frame([n * 1_000 + 500, n * 1_000 + 550], 0x200),
        ]
    }));
    let mut spec = Spec::new(ChartKind::BusLoad, made.track());
    spec.settings.window = Some(0.01);
    let figure = made.figure(spec).expect("a load");
    let taken = figure.read["taken"].as_f64().expect("a number");
    assert!((taken - 0.25).abs() < 0.002, "{taken}");
    assert_eq!(figure.read["owners"][0]["name"], "0x100");
    let first = led(&figure, (0, "0x100"));
    assert_eq!(first[0], (0..10).map(|n| n * 2).collect::<Vec<u64>>(), "the frames of 0x100 in the first 10 ms");
    let notes = figure.chart.notes.join("\n");
    assert!(notes.contains("count as free time"), "the chart says what it does not know: {notes}");
}

#[test]
fn a_ladder_of_many_identifiers_draws_the_busiest_and_says_so() {
    let mut made = Made::new(&sw_can::frame_track(&[]));
    let ids = (0..20_i64).flat_map(|id| (0..=id).map(move |_| id));
    made.push((0..).zip(ids).map(|(n, id)| frame([n * 1_000, n * 1_000 + 200], 0x100 + id as u16)));
    let figure = made.figure(Spec::new(ChartKind::MessageLadder, made.track())).expect("a ladder");
    let partners = figure.read["partners"].as_array().expect("a list");
    assert_eq!((partners.len(), &partners[0]), (16, &"0x104".into()));
    let notes = figure.chart.notes.join("\n");
    assert!(notes.contains("4 others with 10 frames are left out"), "{notes}");
    assert!(notes.contains("does not name its sender"), "{notes}");
    assert_eq!(figure.read["messages"], 200);
}

#[test]
fn a_can_frame_answers_nobody() {
    let made = Made::new(&sw_can::frame_track(&[]));
    let refused = made.figure(Spec::new(ChartKind::AnswerTimes, made.track()));
    assert!(matches!(refused, Err(NoChart::Lacks(ChartKind::AnswerTimes, _))));
}
