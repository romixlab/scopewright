//! The filter of a lane (TL-380) over a million CAN frames and a million packets: from the command that sets it until every item
//! is judged, by comparisons alone and with a part that runs as a script.

use crate::demo::{millis, process};
use futures_lite::future::block_on;
use std::fmt::Write as _;
use std::fs::File;
use std::io::{self, BufWriter, Write as _};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};
use sw_api::Scopewright as _;
use sw_api_types::{DataPathOwned, TrackId};
use sw_capture_api::{Capture as _, TrackFilterOwned};
use sw_commands::Commands;
use sw_data_api::{Data as _, NewPartOwned, PartContentOwned};
use sw_script_rhai::Rhai;
use sw_session_api::{
    FileOpened, FilePathOwned, JobStateOwned, Jobs as _, LaneFilterCount, LaneFilters as _, Session as _, Spill, Tapes as _,
};
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;
use ww_si::units::Item;
use ww_si::{Bytes, Count};

/// Items of each track.
const ITEMS: Count<Item, u32> = Count::new(1_000_000);
/// How often each filter is set; the shortest time counts.
const ROUNDS: usize = 5;
/// How often it is asked whether all is judged.
const LOOK: Duration = Duration::from_millis(1);

/// A signal of the frames, and the file that gives it to the bus of the log.
const DBC: &str = "VERSION \"\"\nBU_: Ecu\nBO_ 291 Engine: 8 Ecu\n SG_ EngineSpeed : 0|16@1+ (0.25,0) [0|16000] \"rpm\" Ecu\n";
const DBC_AT: &str = "files/can/engine.dbc";
const BUS: &str = "format = \"scopewright-can-bus\"\nversion = 1\ndbc = \"files/can/engine.dbc\"\n";
const BUS_AT: &str = "files/can/frames.log/can0.toml";

/// Filters of three terms over the frames, the last with a part that runs.
const OF_FRAMES: [&str; 3] = [
    "id == 0x123 && EngineSpeed > 3000 && length == 8",
    "id in 0x100..=0x1FF && !extended && data.contains(\"01:02\")",
    "id == 0x123 && length == 8 && EngineSpeed * 2 > 6000",
];
/// The same over the packets.
const OF_PACKETS: [&str; 3] = [
    "ip.addr == 192.0.2.0/24 && udp.port == 53 && udp.length > 8",
    "udp && udp.port in [53, 5353] && ip.ttl == 64",
    "udp.port == 53 && ip.ttl == 64 && udp.length * 2 > 16",
];

/// A log of candump, a frame each 100 µs, every other one of the engine.
fn frames(file: &Path) -> io::Result<()> {
    let mut to = BufWriter::new(File::create(file)?);
    for nth in 0..ITEMS.get() {
        let (seconds, micros) = (nth / 10_000, nth % 10_000 * 100);
        let id = if nth % 2 == 0 { 0x123 } else { 0x200 + nth % 64 };
        let [low, high] = (nth as u16).to_le_bytes();
        writeln!(to, "({}.{micros:06}) can0 {id:03X}#{low:02X}{high:02X}010203040506", 1_797_513_900 + seconds)?;
    }
    to.flush()
}

/// A pcap file of datagrams, one each 100 µs, every other one to port 53.
fn packets(file: &Path) -> io::Result<()> {
    let mut to = BufWriter::new(File::create(file)?);
    for value in [0xa1b2_c3d4_u32, 0x0004_0002, 0, 0, 65_535, 1] {
        to.write_all(&value.to_le_bytes())?;
    }
    for nth in 0..ITEMS.get() {
        for value in [1_797_513_900 + nth / 10_000, nth % 10_000 * 100, 46, 46] {
            to.write_all(&value.to_le_bytes())?;
        }
        let port = if nth % 2 == 0 { 53 } else { 80 };
        to.write_all(&[2, 0, 0, 0, 0, 2, 2, 0, 0, 0, 0, 1, 8, 0, 0x45, 0, 0, 32, 0, 0, 0, 0, 64, 17, 0, 0])?;
        to.write_all(&[192, 0, 2, 1, 192, 0, 2, 2, 0x13, 0x88, 0, port, 0, 12, 0, 0, b'p', b'i', b'n', b'g'])?;
    }
    to.flush()
}

/// Puts the file `to` with `content` into the project of `commands`.
fn put(commands: &Commands, to: &str, content: &str) {
    let part = NewPartOwned {
        path: DataPathOwned(MaxLen::new(to.to_owned()).expect("short")),
        at: Bytes::new(0),
        content: PartContentOwned::Text(MaxLen::new(content.to_owned()).expect("short")),
        is_last: true,
        replace: false,
        whole: None,
    };
    block_on(commands.clone().served().data().put_file(&CallContext::local(), part)).expect("put in");
}

/// Opens `file` in a session of its own; the session, and the track whose name holds `name`.
fn opened(file: &Path, name: &str) -> (Commands, TrackId) {
    let commands = process(Some(Arc::new(Rhai)));
    let (served, cx) = (commands.clone().served(), CallContext::local());
    let session = served.session();
    let path = FilePathOwned(MaxLen::new(file.to_str().expect("text").to_owned()).expect("short"));
    let reply = block_on(session.tapes().open_file(&cx, path, None, Spill::Ask)).expect("opened");
    assert!(matches!(reply, FileOpened::Items(_)), "a file of items");
    loop {
        let jobs = block_on(session.jobs().list(&cx)).expect("the jobs");
        assert!(jobs.iter().all(|job| !matches!(job.state, JobStateOwned::Failed { .. })), "{jobs:?}");
        if jobs.iter().all(|job| job.state == JobStateOwned::Done) {
            break;
        }
        std::thread::sleep(LOOK);
    }
    let all = TrackFilterOwned { tape: None, source: None, name: None };
    let tracks = block_on(served.capture().tracks(&cx, all, None, 100)).expect("the tracks").tracks;
    let found = tracks.iter().find(|info| info.name.to_lowercase().contains(name));
    let track = found.unwrap_or_else(|| panic!("no track {name}")).track.track;
    (commands, track)
}

/// How long `text` took to judge every item of `track`, and how many match.
fn judged(commands: &Commands, track: TrackId, text: &str) -> (Duration, u64) {
    let (served, cx) = (commands.clone().served(), CallContext::local());
    let session = served.session();
    let filters = session.lane_filters();
    let from = Instant::now();
    let set = MaxLen::new(text.to_owned()).expect("short");
    block_on(filters.set(&cx, track, set)).unwrap_or_else(|error| panic!("{text}: {error}"));
    let matches = loop {
        let listed = block_on(filters.list(&cx)).expect("listed");
        let info = listed.first().expect("the lane has a filter");
        assert_eq!(info.fault, None, "{text}");
        if let Some(LaneFilterCount::Items { matches, judged, is_final: true, .. }) = info.count {
            assert_eq!(judged.get(), u64::from(ITEMS.get()), "{text}");
            break matches.get();
        }
        std::thread::sleep(LOOK);
    };
    let took = from.elapsed();
    block_on(filters.clear(&cx, track)).expect("taken off");
    (took, matches)
}

/// The table of all filters.
///
/// # Errors
///
/// Those of writing the files.
pub(crate) fn run() -> io::Result<String> {
    let dir = tempfile::tempdir()?;
    let (log, dump) = (dir.path().join("frames.log"), dir.path().join("packets.pcap"));
    frames(&log)?;
    packets(&dump)?;
    let mut table = String::from("| A million | Filter | Matches | Shortest | Longest |\n|---|---|---:|---:|---:|\n");
    let (can, of_can) = opened(&log, "can0");
    put(&can, DBC_AT, DBC);
    put(&can, BUS_AT, BUS);
    let (net, of_net) = opened(&dump, "packets");
    for (what, (commands, track), texts) in [("CAN frames", (&can, of_can), OF_FRAMES), ("packets", (&net, of_net), OF_PACKETS)] {
        for text in texts {
            let rounds: Vec<(Duration, u64)> = (0..ROUNDS).map(|_| judged(commands, track, text)).collect();
            let times = || rounds.iter().map(|(took, _)| *took);
            let (shortest, longest) = (times().min().unwrap_or_default(), times().max().unwrap_or_default());
            let matches = rounds.first().map_or(0, |(_, matches)| *matches);
            writeln!(table, "| {what} | `{text}` | {matches} | {} | {} |", millis(shortest), millis(longest)).expect("a String takes it");
        }
    }
    Ok(table)
}
