//! The Packets panel over a capture opened in a session, through the command API.

mod lane;
mod link;
mod panel;

use egui::{Key, vec2};
use egui_kittest::kittest::Queryable as _;
use sw_api::Scopewright as _;
use sw_api::sw_api_types::{TrackRef, WidgetSourceOwned};
use sw_api::sw_capture_api::{Capture as _, TrackFilterOwned};
use sw_api::sw_session_api::{FileOpened, FilePathOwned, JobStateOwned, Jobs as _, Session as _, Spill, Tapes as _};
use sw_net_ui::PACKETS_VIEW;
use sw_panel_testkit::{Bench, shows, until};
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;

/// Most looks at the job that reads the file.
const LOOKS_MAX: usize = 2_000;

/// A pcap file of datagrams of four bytes from the port 5000, one to each of `ports`, a microsecond apart.
fn capture(ports: impl Iterator<Item = u8>) -> Vec<u8> {
    let head = [0xa1b2_c3d4_u32, 0x0004_0002, 0, 0, 65_535, 1];
    let mut file: Vec<u8> = head.iter().flat_map(|value| value.to_le_bytes()).collect();
    for (nth, port) in (0..).zip(ports) {
        file.extend([1_797_513_900_u32, nth, 46, 46].iter().flat_map(|value| value.to_le_bytes()));
        file.extend([2, 0, 0, 0, 0, 2, 2, 0, 0, 0, 0, 1, 8, 0, 0x45, 0, 0, 32, 0, 0, 0, 0, 64, 17, 0, 0]);
        file.extend([192, 0, 2, 1, 192, 0, 2, 2, 0x13, 0x88, 0, port, 0, 12, 0, 0, b'p', b'i', b'n', b'g']);
    }
    file
}

/// Opens the pcap file `bytes` in the session of `bench`; the track of its frames.
fn opened(bench: &Bench, bytes: &[u8]) -> TrackRef {
    let folder = tempfile::tempdir().expect("a folder");
    let file = folder.path().join("dump.pcap");
    std::fs::write(&file, bytes).expect("written");
    let (served, cx) = (bench.commands.clone().served(), CallContext::local());
    let session = served.session();
    let path = FilePathOwned(MaxLen::new(file.to_str().expect("text").to_owned()).expect("short"));
    let answer = futures_lite::future::block_on(session.tapes().open_file(&cx, path, None, Spill::Ask));
    let FileOpened::Items(opened) = answer.expect("opened") else {
        panic!("a file of items")
    };
    for _ in 0..LOOKS_MAX {
        let job = futures_lite::future::block_on(session.jobs().one(&cx, opened.job)).expect("the job");
        if job.state != JobStateOwned::Running {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    let filter = TrackFilterOwned { tape: None, source: None, name: None };
    let tracks = futures_lite::future::block_on(served.capture().tracks(&cx, filter, None, 100)).expect("the tracks");
    tracks.tracks.iter().find(|info| info.name.as_str().contains("Packets")).expect("the packets").track
}

#[test]
fn a_click_on_a_packet_shows_its_fields_and_a_filter_leaves_the_others_out() {
    let bench = Bench::start();
    // no worker lies beside a test
    bench.commands.use_importer(sw_data::import::Importer::in_place());
    let source = WidgetSourceOwned::Track(opened(&bench, &capture([53, 80].into_iter())));
    let kind = sw_panels::widget_kind(PACKETS_VIEW).expect("the kind is linked");
    let mut h = bench.show((kind.spawn)(Some(&source)), vec2(760.0, 700.0));
    until(&mut h, "the packets", |h| shows(h, "5000 > 53, 4 B") && shows(h, "5000 > 80, 4 B"));

    h.get_by_label("2").click();
    until(&mut h, "the packet", |h| shows(h, "Destination port: 80"));
    assert!(shows(&h, "0020  "), "its bytes, three lines of them");

    let filter = h.get_by_label("Packet filter");
    filter.click();
    filter.type_text("udp.prot");
    until(&mut h, "what is wrong", |h| shows(h, "no field is called udp.prot"));
    for _ in 0.."prot".len() {
        h.key_press(Key::Backspace);
    }
    h.get_by_label("Packet filter").type_text("port == 80");
    h.key_press(Key::Enter);
    until(&mut h, "the one that passes", |h| shows(h, "5000 > 80, 4 B") && !shows(h, "5000 > 53, 4 B"));
}
