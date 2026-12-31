//! The ways from the lanes to the Packets panel (NET-6): the menu of a capture's lane, and that of a connection on its span,
//! as the selection and on its row in a table.

use crate::session::TestSession;
use crate::sound::person_at_held;
use crate::span::right_click;
use crate::spectrogram::{choose, choose_far, open_menu};
use crate::views::{beside, click, row_at};
use crate::{Side, State, harness, settle};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use std::path::Path;
use std::time::{Duration, Instant};
use sw_api::Scopewright as _;
use sw_api::sw_api_types::WidgetSourceOwned;
use sw_api::sw_layouts_api::Layouts as _;
use sw_api::sw_session_api::{FilePathOwned, JobStateOwned, Jobs as _, Session as _, Spill, Tapes as _};
use sw_api_types::TrackRef;
use sw_capture_api::{Capture as _, TrackFilterOwned};
use sw_commands::Commands;
use sw_net::Asked;
use sw_timeline_ui::EventTableWidget;
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;

inventory::submit!(sw_decode::Linked(&sw_decode_net::DECODER));

/// Against a hang only: a few packets are read and decoded well under a second.
const WAIT: Duration = Duration::from_secs(60);
/// Against a hang only: a command is answered within a few frames.
const FRAMES_MAX: usize = 64;
/// A window that shows the lanes of every layer.
const HIGH: egui::Vec2 = egui::vec2(900.0, 900.0);
/// The entry of a connection.
const OF_ONE: &str = "Packets of this connection";

/// A pcap file of datagrams from the port 5000 to 53 at 0 s and 110 s, and to 80 at 20 s and 30 s: two connections, the first
/// over the middle of the window that the timeline shows.
fn capture() -> Vec<u8> {
    let head = [0xa1b2_c3d4_u32, 0x0004_0002, 0, 0, 65_535, 1];
    let mut file: Vec<u8> = head.iter().flat_map(|value| value.to_le_bytes()).collect();
    for (seconds, port) in [(0_u32, 53), (20, 80), (30, 80), (110, 53)] {
        file.extend([seconds, 0, 46, 46].iter().flat_map(|value| value.to_le_bytes()));
        file.extend([2, 0, 0, 0, 0, 2, 2, 0, 0, 0, 0, 1, 8, 0, 0x45, 0, 0, 32, 0, 0, 0, 0, 64, 17, 0, 0]);
        file.extend([192, 0, 2, 1, 192, 0, 2, 2, 0x13, 0x88, 0, port, 0, 12, 0, 0, b'p', b'i', b'n', b'g']);
    }
    file
}

/// The timeline of a session with [capture] read and decoded; the tracks of its packets and of its connections.
pub(crate) fn with_capture(dir: &Path) -> (Harness<'static, State>, TestSession, [TrackRef; 2]) {
    let file = dir.join("dump.pcap");
    std::fs::write(&file, capture()).expect("written");
    let (actors, clock) = person_at_held();
    let commands = TestSession::new(actors, clock);
    commands.set_widget_kinds(["packets".to_owned()]);
    let (served, cx) = (commands.clone().served(), CallContext::local());
    let session = served.session();
    let path = FilePathOwned(MaxLen::new(file.to_str().expect("text").to_owned()).expect("short"));
    futures_lite::future::block_on(session.tapes().open_file(&cx, path, None, Spill::Ask)).expect("opened");

    let mut h = harness(commands.clone());
    h.set_size(HIGH);
    let since = Instant::now();
    let is_running = || {
        let jobs = futures_lite::future::block_on(session.jobs().list(&cx)).expect("the jobs");
        // the decoder's follows the reader's
        jobs.len() < 2 || jobs.iter().any(|job| job.state == JobStateOwned::Running)
    };
    while is_running() {
        assert!(since.elapsed() < WAIT, "the capture is still read");
        h.step();
    }
    settle(&mut h);
    let filter = TrackFilterOwned { tape: None, source: None, name: None };
    let tracks = futures_lite::future::block_on(served.capture().tracks(&cx, filter, None, 100))
        .expect("the tracks")
        .tracks;
    let track = |name: &str| {
        let found = tracks.iter().find(|info| info.name.to_lowercase().contains(name));
        found.unwrap_or_else(|| panic!("no track {name}")).track
    };
    (h, commands, [track("packets"), track("connections")])
}

/// Where connection `nth` of [capture] is drawn: in a row of its own, at 25 s, which both last over.
fn connection(h: &Harness<'_, State>, connections: TrackRef, nth: u8) -> egui::Pos2 {
    let lane = h.state().panel.lane_rect(connections.track).expect("its lane is on screen");
    egui::pos2(lane.left() + lane.width() * 0.25, lane.top() + lane.height() * (0.25 + 0.5 * f32::from(nth)))
}

/// Steps until a Packets panel is in the layout, and checks that it is on `track` and shows `asked`.
fn panel_opened(h: &mut Harness<'_, State>, commands: &Commands, track: TrackRef, (filter, asks): (&str, bool)) {
    let served = commands.clone().served();
    for _ in 0..FRAMES_MAX {
        h.step();
        let widgets = futures_lite::future::block_on(served.layouts().widgets(&CallContext::local())).expect("listed");
        if let Some(widget) = widgets.iter().find(|widget| widget.kind.as_str() == "packets") {
            assert_eq!(widget.source, Some(WidgetSourceOwned::Track(track)));
            let asked = Asked { filter: filter.to_owned(), asks };
            assert_eq!(commands.packet_panels().take(track), Some(asked));
            return;
        }
    }
    panic!("no panel was opened: {:?}", h.state().panel.error());
}

#[test]
fn the_menu_of_a_captures_lane_opens_its_packets() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let (mut h, commands, [packets, _]) = with_capture(dir.path());
    open_menu(&mut h, packets.track);
    assert!(h.query_by_label(OF_ONE).is_none(), "a packet is no connection");
    choose_far(&mut h, "Packets...");
    panel_opened(&mut h, &commands, packets, ("", false));
}

#[test]
fn the_menu_of_a_captures_lane_asks_for_the_filter_of_a_lane() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let (mut h, commands, [packets, _]) = with_capture(dir.path());
    open_menu(&mut h, packets.track);
    choose_far(&mut h, "Lane of a filter...");
    panel_opened(&mut h, &commands, packets, ("", true));
}

#[test]
fn a_right_click_on_a_connection_opens_its_packets() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let (mut h, commands, [packets, connections]) = with_capture(dir.path());
    let at = connection(&h, connections, 0);
    right_click(&mut h, at);
    choose_far(&mut h, OF_ONE);
    panel_opened(&mut h, &commands, packets, ("udp.stream == 0", false));
}

#[test]
fn a_connection_selected_opens_its_packets_from_the_menu_of_the_selection() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let (mut h, commands, [packets, connections]) = with_capture(dir.path());
    let at = connection(&h, connections, 1);
    click(&mut h, at);
    settle(&mut h);
    right_click(&mut h, at);
    choose_far(&mut h, OF_ONE);
    panel_opened(&mut h, &commands, packets, ("udp.stream == 1", false));
}

#[test]
fn the_head_of_the_lane_of_connections_says_that_one_is_to_be_picked() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let (mut h, _, [_, connections]) = with_capture(dir.path());
    open_menu(&mut h, connections.track);
    assert!(h.get_by_label(OF_ONE).accesskit_node().is_disabled(), "the head is of no connection");
}

#[test]
fn the_row_of_a_connection_in_a_table_opens_its_packets() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let (mut h, commands, [packets, connections]) = with_capture(dir.path());
    beside(&mut h, Side::Table(Box::new(EventTableWidget::on(connections))));
    let at = row_at(&h, 1);
    right_click(&mut h, at);
    choose(&mut h, OF_ONE);
    panel_opened(&mut h, &commands, packets, ("udp.stream == 1", false));
}
