//! What reads the digital signals of a file that was imported, which are a bank of signals: an agent, a filter, a decoder and
//! an export (FILE-38, FILE-39).

use crate::Bench;
use crate::data_importers::{bench, disk, import, named, new};
use crate::exports::{id, settings};
use crate::ogg::phase;
use crate::reads::{everything, field, listed, page, query, span};
use crate::saved_levels::{add_items, stored};
use crate::sound::path;
use crate::uart_lines::{characters, sent};
use crate::vcd_files::{begun, in_nanoseconds};
use core::fmt::Write as _;
use sw_api::Scopewright as _;
use sw_api_types::{RoleOwned, SourceRefOwned, TrackRef};
use sw_capture_api::{FieldOp, ItemFilterOwned, ItemQueryOwned};
use sw_decode_uart_lines::{DECODER, UartParams};
use sw_exports_api::{ExportWhatOwned, Exports as _, LevelsExportOwned};
use sw_session_api::{DecoderParamsOwned, JobStateOwned, LaneFilters as _, LineWireOwned, READ_BUT, Session as _, Sources as _};
use ww_api::prelude::MaxLen;
use ww_si::{Fixed, Index};

/// The time of a sample of [sent]: 100 MHz.
const PERIOD_NS: usize = 10;

/// The CSV that Logic 2 exports of the two channels `CLK` and `RX` in `words`: a row where one changes, and one at the end.
fn csv(words: &[u32]) -> String {
    let mut text = "Time [s],CLK,RX\n".to_owned();
    let mut last = None;
    for (place, word) in words.iter().enumerate() {
        if last.replace(*word) != Some(*word) || place + 1 == words.len() {
            writeln!(text, "0.{:09},{},{}", place * PERIOD_NS, word & 1, word >> 1 & 1).expect("a text takes it");
        }
    }
    text
}

/// A bench with a capture of Logic 2 in which `ok` is sent, and the lane of its channels.
async fn captured() -> (Bench, TrackRef) {
    let bench = bench();
    let file = bench.root.path().join("uart.csv");
    std::fs::write(&file, csv(&sent(b"ok"))).expect("written");
    let importer = named(&bench, "Saleae Logic 2").await;
    let job = import(&bench, &Bench::person(), new(disk(&file), importer, "")).await.expect("begun");
    assert_eq!(bench.ended(job).await, JobStateOwned::Done);
    let lanes = listed(&bench, everything()).await;
    let lane = lanes.iter().find(|info| info.name.as_str().contains("logic:0-1")).expect("the lane");
    let track = lane.track;
    (bench, track)
}

async fn lines(bench: &Bench, track: TrackRef, filter: ItemFilterOwned) -> Vec<String> {
    let found = page(bench, ItemQueryOwned { filter, ..query(track, span(-1_000, 3_600_000)) }).await;
    found.items.iter().map(|item| item.line.as_str().to_owned()).collect()
}

#[tokio::test(start_paused = true)]
async fn an_agent_finds_the_edges_of_one_channel_by_its_name() {
    let (bench, track) = captured().await;
    // o is 0x6F and k is 0x6B, the lowest bit first: the edges of the line from its rest on
    let edges = lines(&bench, track, field("signal", FieldOp::Eq, "RX")).await;
    let expected = [
        "RX=1", "RX=0", "RX=1", "RX=0", "RX=1", "RX=0", "RX=1", "RX=0", "RX=1", "RX=0", "RX=1", "RX=0", "RX=1", "RX=0", "RX=1",
    ];
    assert_eq!(edges, expected);
}

#[tokio::test(start_paused = true)]
async fn a_filter_on_the_lane_is_refused_with_the_reason() {
    let (bench, track) = captured().await;
    let text = MaxLen::new("signal == \"RX\"".to_owned()).expect("short");
    let set = bench.served.session().lane_filters().set(&Bench::person(), track.track, text).await;
    assert!(set.is_err(), "each signal of the bank has a row of its own");
}

#[tokio::test(start_paused = true)]
async fn a_decoder_reads_a_channel_of_an_imported_capture() {
    let (bench, _) = captured().await;
    let wire = LineWireOwned {
        line: MaxLen::new("rx".to_owned()).expect("a short name"),
        source: SourceRefOwned {
            role: RoleOwned(MaxLen::new("file".to_owned()).expect("a short role")),
            path: MaxLen::new("logic:0-1[uart.csv]".to_owned()).expect("a short path"),
        },
        channel: Index::new(1),
    };
    let params = UartParams { baud: Fixed::new(1_000_000), ..UartParams::default() };
    let params = DecoderParamsOwned {
        type_hash: DECODER.params().hash,
        bytes: MaxLen::new(params.encode()).expect("short parameters"),
    };
    let (id, wires) = (MaxLen::new("uart".to_owned()).expect("a short id"), MaxLen::new(vec![wire]).expect("one line"));
    let session = bench.served.session();
    let sources = session.sources();
    sources.attach_lines(&Bench::person(), id, wires, params).await.expect("it attaches");
    let told = characters(&bench, 2).await;
    let told: Vec<&str> = told.iter().map(|(_, line)| line.as_str()).collect();
    assert_eq!(told, ["o", "k"]);
}

#[tokio::test(start_paused = true)]
async fn an_imported_capture_goes_out_as_vcd_and_as_csv_with_its_names() {
    let (bench, track) = captured().await;
    let what = ExportWhatOwned::Levels(LevelsExportOwned { tracks: MaxLen::new(vec![track]).expect("one"), span: None });
    for format in ["vcd", "csv"] {
        let to = bench.root.path().join(format!("out.{format}"));
        let target = path(to.to_str().expect("text"));
        let session = bench.served.session();
        let exports = session.exports();
        let job = exports
            .start(&Bench::person(), what.clone(), id(format), settings(""), target, MaxLen::default())
            .await;
        assert_eq!(bench.ended(job.expect("started")).await, JobStateOwned::Done, "{format}");
        let text = std::fs::read_to_string(&to).expect("written");
        assert!(
            text.contains("CLK") && text.contains("RX"),
            "{format}: {}",
            text.chars().take(400).collect::<String>()
        );
    }
}

/// A project of an earlier version has a lane for each signal of the file. Read again, the file is a bank beside them.
#[tokio::test(start_paused = true)]
async fn a_file_read_again_beside_its_older_lanes_says_so() {
    let bench = Bench::new();
    stored(&bench.commands.captures(), 31, add_items);
    let again = begun(&bench, in_nanoseconds().as_bytes()).await;
    bench.read(again).await;
    assert_eq!(phase(&bench, again).await, format!("{READ_BUT}lanes of an earlier import stay beside it"));
}

#[tokio::test(start_paused = true)]
async fn a_bank_read_again_stays_on_its_lane() {
    let bench = Bench::new();
    for _ in 0..2 {
        let opened = begun(&bench, in_nanoseconds().as_bytes()).await;
        bench.read(opened).await;
        assert!(!phase(&bench, opened).await.contains("earlier import"), "it goes on the lanes there are");
    }
    let mut lanes: Vec<_> = listed(&bench, everything()).await.iter().map(|info| info.track.track).collect();
    lanes.sort_unstable();
    lanes.dedup();
    assert_eq!(lanes.len(), 4, "both runs are on the same four lanes");
}
