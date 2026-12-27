//! The boards of the library through the gate: the app's own, and those that lie in a project (DEV-39).

use crate::Bench;
use crate::data_files::put;
use core::fmt::Write as _;
use sw_api::Scopewright as _;
use sw_library_api::{BOARD_PINS_PAGE_MAX, BoardOrigin, BoardPartKind, Library as _, LibraryError, PinCarries, PinLiveOwned};
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;

const SNAPSHOT: &str = "files/boards/relay.board.toml";
const NAMES: &str = "files/boards/relay.picture.toml";

fn text<const N: usize>(text: &str) -> MaxLen<String, N> {
    MaxLen::new(text.to_owned()).expect("short")
}

/// A board with one connector of `pins` pins.
fn board(pins: usize) -> String {
    let mut board = String::from(
        "format = 1\nboard = \"relay.kicad_pcb\"\n[outline]\nstart = [0.0, 0.0]\nedges = [{ to = [400.0, 0.0] }, { to = [400.0, 9.0] }, \
         { to = [0.0, 9.0] }, { to = [0.0, 0.0] }]\n[[footprint]]\nref = \"J1\"\nvalue = \"Header\"\nlibrary = \"L:H\"\nat = [0.0, \
         0.0]\nbody = [[0.0, 0.0], [400.0, 9.0]]\nconnector = true\npads = [\n",
    );
    for pin in 1..=pins {
        writeln!(
            board,
            "{{ number = \"{pin}\", at = [{pin}.0, 1.0], size = [0.5, 0.5], shape = \"rect\", net = \"/IO/N{pin}\" }},"
        )
        .expect("a string takes it");
    }
    board.push_str("]\n");
    board
}

#[tokio::test]
async fn the_board_of_the_dongle_is_listed_with_its_parts_and_pins() {
    let bench = Bench::on_files();
    let (library, cx) = (bench.served.library(), Bench::agent());
    let boards = library.boards(&cx).await.expect("readable").into_inner();
    let [dongle] = boards.as_slice() else {
        panic!("one board: {boards:?}")
    };
    assert_eq!((dongle.id.as_str(), dongle.name.as_str(), dongle.origin), ("b153b", "Portwright", BoardOrigin::App));
    assert_eq!(dongle.trouble, None);

    let detail = library.board(&cx, text("b153b")).await.expect("readable");
    let plug = detail.parts.iter().find(|part| part.reference.as_str() == "J501").expect("the plug");
    assert_eq!((plug.name.as_str(), plug.kind), ("Plug", BoardPartKind::Plug));

    let page = library.board_pins(&cx, text("b153b"), text("J501"), Some(text("A4"))).await.expect("readable");
    let vbus = page.pins.first().expect("the pin asked for");
    assert_eq!((vbus.number.as_str(), vbus.name.as_str(), vbus.carries), ("A4", "VB", PinCarries::Power));
    assert_eq!(vbus.net.as_ref().map(|net| net.as_str()), Some("/Power Switch/+VBUS_PLUG"));
    assert_eq!(vbus.live, PinLiveOwned::With { property: text("plug.vbus") });
    assert_eq!(page.next, None);
}

#[tokio::test]
async fn a_board_in_the_project_is_read_with_and_without_names() {
    let bench = Bench::on_files();
    let (library, cx) = (bench.served.library(), Bench::person());
    put(&bench, &cx, SNAPSHOT, &board(2)).await;
    let detail = library.board(&cx, text("relay")).await.expect("readable");
    assert_eq!((detail.info.origin, detail.parts.len()), (BoardOrigin::Project, 1));

    let names = "format = 1\nname = \"Relay board\"\n[[part]]\nref = \"J1\"\nname = \"Bench header\"\n[[net]]\nnet = \"/IO/N1\"\nname = \
                 \"H0\"\ncarries = \"signal\"\n";
    put(&bench, &cx, NAMES, names).await;
    let detail = library.board(&cx, text("relay")).await.expect("readable");
    assert_eq!(detail.info.name.as_str(), "Relay board");
    assert_eq!(detail.parts.first().expect("a part").name.as_str(), "Bench header");
    let page = library.board_pins(&cx, text("relay"), text("J1"), None).await.expect("readable");
    let named: Vec<&str> = page.pins.iter().map(|pin| pin.name.as_str()).collect();
    assert_eq!(named.first(), Some(&"H0"));
    let ids: Vec<String> = library.boards(&cx).await.expect("readable").iter().map(|board| board.id.to_string()).collect();
    assert_eq!(ids, ["b153b", "relay"]);
}

#[tokio::test]
async fn the_board_of_the_project_goes_before_that_of_the_app() {
    let bench = Bench::on_files();
    let (library, cx) = (bench.served.library(), Bench::person());
    put(&bench, &cx, "files/boards/b153b.board.toml", &board(1)).await;
    let boards = library.boards(&cx).await.expect("readable").into_inner();
    let origins: Vec<BoardOrigin> = boards.iter().map(|board| board.origin).collect();
    assert_eq!(origins, [BoardOrigin::Project], "listed once");
}

#[tokio::test]
async fn a_long_part_is_read_in_pages() {
    let bench = Bench::on_files();
    let (library, cx) = (bench.served.library(), Bench::person());
    put(&bench, &cx, SNAPSHOT, &board(BOARD_PINS_PAGE_MAX + 2)).await;
    let first = library.board_pins(&cx, text("relay"), text("J1"), None).await.expect("readable");
    assert_eq!(first.pins.len(), BOARD_PINS_PAGE_MAX);
    let next = first.next.expect("two more");
    assert_eq!(next.as_str(), "65");
    let last = library.board_pins(&cx, text("relay"), text("J1"), Some(next)).await.expect("readable");
    assert_eq!((last.pins.len(), last.next), (2, None));
}

#[tokio::test]
async fn a_damaged_board_is_listed_with_the_line() {
    let bench = Bench::on_files();
    let (library, cx) = (bench.served.library(), Bench::person());
    put(&bench, &cx, SNAPSHOT, "format = 1\nboard = 7\n").await;
    let boards = library.boards(&cx).await.expect("the others are listed").into_inner();
    let relay = boards.iter().find(|board| board.id.as_str() == "relay").expect("listed");
    let trouble = relay.trouble.as_ref().expect("why").as_str();
    assert!(trouble.contains('2'), "the line: {trouble}");
    let refused = library.board(&cx, text("relay")).await;
    assert!(matches!(refused, Err(CallError::Api(LibraryError::BadBoard))), "{refused:?}");
}

#[tokio::test]
async fn what_is_not_there_is_refused() {
    let bench = Bench::on_files();
    let (library, cx) = (bench.served.library(), Bench::person());
    for id in ["none", "../b153b", ""] {
        let refused = library.board(&cx, text(id)).await;
        assert!(matches!(refused, Err(CallError::Api(LibraryError::UnknownBoard))), "{id}: {refused:?}");
    }
    for (part, from) in [("J999", None), ("J501", Some(text("Z1")))] {
        let refused = library.board_pins(&cx, text("b153b"), text(part), from).await;
        assert!(matches!(refused, Err(CallError::Api(LibraryError::UnknownPart))), "{part}: {refused:?}");
    }
}
