//! A UART's received chunks on its `rx` track (UART-2): each a span from its first byte to its last, the end measured
//! by the device or else counted in characters of the line the session set, and then marked estimated.

use crate::Bench;
use crate::record::{of_pw0, record, recorded, sources};
use crate::scripts::person;
use futures_lite::StreamExt as _;
use std::sync::Arc;
use std::time::Duration;
use sw_api::Scopewright as _;
use sw_api_types::{SessionTime, TapeRun, TimeRange};
use sw_capture::END_ESTIMATED;
use sw_capture_api::{Capture as _, Detail, ItemFilterOwned, ItemQueryOwned, TrackFilterOwned, TrackKind};
use sw_mock_portwright::MockPortwright;
use sw_script_api::Scripts as _;
use sw_script_rhai::Rhai;
use sw_session_api::{InputState, Inputs as _, Session as _};
use sw_settings::ScriptsSettings;
use sw_uart::port::{Method, answer, configure_args, port};
use wire_weaver::CallContext;
use wire_weaver::by_path::{ByPath as _, PathOp};
use wire_weaver::call::{ItemStream, item_source};
use wire_weaver::slot::SlotView;
use wire_weaver::stream::Positioned;
use ww_si::{Baud, Millis, Nanos};
use ww_uart::{RxChunkOwned, Second, UartConfig};

/// The item id of `uart[]` in the fake's root.
const UART_ITEM: u32 = 7;

/// The spans of the first track of the run `at`: start, end and flags.
fn spans(bench: &Bench, at: TapeRun) -> Vec<(i64, i64, u32)> {
    let captures = bench.commands.captures();
    let store = captures.store();
    let snapshot = store.snapshot().expect("the store is readable");
    let run = snapshot.runs.get(&at.run).expect("the run is written");
    let track = run.tracks.values().next().expect("one track");
    let read = track.items(None, store.cache()).expect("the track reads");
    read.items.into_iter().map(|item| (item.start, item.end, item.flags)).collect()
}

/// Sets the line of `uart[0]` of pw0 through the session, as the person.
async fn configure(bench: &Bench, config: &UartConfig) {
    let model = bench.device.api().expect("the fake has a model");
    let uart = port(&model, &[UART_ITEM, 0]).expect("a UART");
    let path = uart.path(Method::Configure).to_vec();
    let cx = Bench::person();
    let slot = bench.served.devices(&cx, bench.index).await.expect("pw0 is there");
    let args = configure_args(config).expect("the line encodes");
    slot.call(&cx, &path, args).await.expect("the port takes the line");
}

#[tokio::test(start_paused = true)]
async fn each_chunk_spans_its_bytes_on_the_line_set() {
    let bench = Bench::new();
    let tape = record(&bench, of_pw0(&["uart[0].rx"])).await.expect("the port's rx records");
    let uart = &bench.device.uarts()[0];
    tokio::time::advance(Duration::from_millis(5)).await;
    uart.receive(Second::micro(100_000_u32), b"abc");
    recorded(&bench, tape, 1).await;

    let slow = UartConfig {
        baud_rate: Baud::base(9_600u32),
        ..sw_uart::line::default_config()
    };
    configure(&bench, &slow).await;
    uart.receive(Second::micro(110_000_u32), b"de");
    uart.receive_until(Second::micro(120_000_u32), Second::micro(120_300_u32), b"fgh");
    recorded(&bench, tape, 3).await;
    let expected = [
        (5_000_000, 5_000_000 + 2 * 86_805, END_ESTIMATED),
        (15_000_000, 15_000_000 + 1_041_666, END_ESTIMATED),
        (25_000_000, 25_300_000, 0),
    ];
    assert_eq!(spans(&bench, tape), expected, "115 200 Bd before the line is set, 9 600 Bd after, then measured");
    assert_eq!(crate::defined::undefined(&bench), [""; 0], "every type is defined in its run");
}

#[tokio::test(start_paused = true)]
async fn the_inspector_says_an_end_is_estimated() {
    let bench = Bench::new();
    record(&bench, of_pw0(&["uart[0].rx"])).await.expect("the port's rx records");
    let uart = &bench.device.uarts()[0];
    tokio::time::advance(Duration::from_millis(1)).await;
    uart.receive(Second::micro(10_u32), b"ab");
    uart.receive_until(Second::micro(20_u32), Second::micro(30_u32), b"cd");

    let source = sources("pw0", &["uart[0].rx"]).into_inner().pop();
    let filter = TrackFilterOwned { tape: None, source, name: None };
    let page = bench.served.capture().tracks(&Bench::agent(), filter, None, 10).await.expect("listed");
    let [track] = page.tracks.into_inner().try_into().expect("one track for the port's rx");
    assert_eq!(track.kind, TrackKind::Spans);
    let all = TimeRange::new(SessionTime::new(Nanos::new(0)), SessionTime::new(Nanos::new(i64::MAX))).expect("a range");
    let query = ItemQueryOwned {
        track: track.track,
        range: all,
        filter: ItemFilterOwned {
            types: ww_api::prelude::MaxLen::default(),
            text: None,
            field: None,
        },
        detail: Detail::Fields,
        after: None,
        limit: 10,
    };
    let mut items = Vec::new();
    for _ in 0..crate::record::TURNS_MAX {
        items = bench.served.capture().items(&Bench::agent(), query.clone()).await.expect("read").items.into_inner();
        if items.len() == 2 {
            break;
        }
        tokio::task::yield_now().await;
    }
    let ends: Vec<Option<String>> = items
        .iter()
        .map(|item| {
            let fields = item.fields.as_ref().expect("fields asked for");
            fields
                .iter()
                .find(|field| field.name.as_str() == sw_reader::END_FIELD)
                .map(|field| field.value.as_str().to_owned())
        })
        .collect();
    assert_eq!(
        ends,
        [Some(sw_reader::END_ESTIMATED_TEXT.to_owned()), None],
        "only the chunk without a measured end"
    );
}

/// `slot`, its requests with the tag of the API the device has now, as a panel sends them.
async fn built_for<'a>(slot: SlotView<'a>, cx: &CallContext) -> SlotView<'a> {
    let tag = slot.api_with_tag(cx).await.expect("the API is read").and_then(|tagged| tagged.tag);
    match tag {
        Some(tag) => slot.for_tag(tag),
        None => slot,
    }
}

/// Opens `rx` of the port at `path` under role `index`, as the terminal does.
async fn terminal(bench: &Bench, index: u32, path: &[u32]) -> ItemStream<Positioned<Vec<u8>>> {
    let cx = Bench::person();
    let slot = built_for(bench.served.devices(&cx, index).await.expect("the role is there"), &cx).await;
    let answer = slot.request(&cx, path, PathOp::Open(Vec::new())).await.expect("rx opens");
    answer.into_positioned().expect("a counted stream")
}

/// The next `count` bytes of `items`; panics when they end before.
async fn bytes(items: &mut ItemStream<Positioned<Vec<u8>>>, count: usize) -> Vec<u8> {
    let mut bytes = Vec::new();
    while bytes.len() < count {
        let item = items.next().await.expect("the stream goes on").expect("no error");
        if let Positioned::Item { value, .. } = item {
            let chunk: RxChunkOwned = answer(&value).expect("a chunk");
            bytes.extend_from_slice(&chunk.bytes);
        }
    }
    bytes
}

/// The Record panel's level, a terminal and a recording on one port (DEV-37).
#[tokio::test(start_paused = true)]
async fn level_terminal_and_recording_share_one_receive_stream() {
    let bench = Bench::new();
    let uart = &bench.device.uarts()[0];
    let source = sources("pw0", &["uart[0].rx"]);
    let (session, cx) = (bench.served.session(), Bench::person());
    let every = Millis::new(100);
    let ((), mut level) = session.inputs().readings(&cx, source, every, false).await.expect("answers").expect("followed");
    level.next().await.expect("a reading").expect("no error");
    assert_eq!(uart.rx_opens(), 1, "the level reads the port");

    let model = bench.device.api().expect("the fake has a model");
    let plug = port(&model, &[UART_ITEM, 0]).expect("a UART");
    let mut shown = terminal(&bench, bench.index, plug.path(Method::Rx)).await;
    uart.receive(Second::milli(1u16), b"boot ");
    assert_eq!(bytes(&mut shown, 5).await, b"boot ");
    for _ in 0..30 {
        let reading = level.next().await.expect("the readings go on").expect("no error");
        assert_eq!(reading.state, InputState::Listening, "the terminal took it away");
    }

    let tape = record(&bench, of_pw0(&["uart[0].rx"])).await.expect("the port's rx records");
    uart.receive(Second::milli(2u16), b"ok");
    recorded(&bench, tape, 1).await;
    assert_eq!(bytes(&mut shown, 2).await, b"ok", "the terminal goes on while it records");
    assert_eq!(uart.rx_opens(), 1, "the device's stream was opened once");
}

/// The same with the client of a real dongle, which ends the first stream when a second one opens; its header port
/// receives what it sends.
#[tokio::test]
async fn two_readers_of_a_dongles_port_get_every_byte() {
    let bench = Bench::new();
    let dongle = MockPortwright::start();
    let index = bench.commands.mount("pw1", dongle.api()).expect("pw1 is a role");
    let model = dongle.api().api().expect("the dongle has a model");
    let uart = model.root.items.iter().find(|item| item.ident.as_str() == "uart").expect("it has UARTs");
    let header = port(&model, &[uart.id.0, 1]).expect("a UART");

    let mut first = terminal(&bench, index, header.path(Method::Rx)).await;
    let mut second = terminal(&bench, index, header.path(Method::Rx)).await;
    let cx = Bench::person();
    let slot = built_for(bench.served.devices(&cx, index).await.expect("pw1 is there"), &cx).await;
    let sent = b"boot\r\nok".to_vec();
    let op = PathOp::Sink(item_source(futures_lite::stream::iter([sent.clone()])));
    slot.request(&cx, header.path(Method::Tx), op).await.expect("sent");
    assert_eq!(bytes(&mut first, sent.len()).await, sent, "the reader that came first");
    assert_eq!(bytes(&mut second, sent.len()).await, sent, "the one that came later");
}

/// A script's bytes come out as it wrote them, without their length behind them, whether listed or as hex text. A script's
/// thread runs in the time of the PC, so this test does too.
#[tokio::test]
async fn a_script_sends_its_bytes_as_they_are() {
    let bench = Bench::new();
    bench.commands.use_scripts(Arc::new(Rhai), ScriptsSettings::default());
    let text = r#"pw0.uart[1].tx.send([[0x68, 0x65, 0x6c], "6c6f0a"]);"#;
    let script = person(&bench).program(text).await;
    let run = person(&bench).run(script, true).await.expect("it starts");
    person(&bench).ended(run).await;
    let status = bench.served.scripts().status(&Bench::person(), run).await.expect("the run is kept");
    assert_eq!(bench.device.uarts()[1].sent(), b"hello\n", "{status:?}");
}
