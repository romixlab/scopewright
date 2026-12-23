//! A UART's received chunks on its `rx` track (UART-2): each a span from its first byte to its last, the end measured
//! by the device or else counted in characters of the line the session set, and then marked estimated.

use crate::Bench;
use crate::record::{of_pw0, record, recorded, sources};
use std::time::Duration;
use sw_api::Scopewright as _;
use sw_api_types::{SessionTime, TapeRun, TimeRange};
use sw_capture::END_ESTIMATED;
use sw_capture_api::{Capture as _, Detail, ItemFilterOwned, ItemQueryOwned, TrackFilterOwned, TrackKind};
use sw_uart::port::{Method, configure_args, port};
use wire_weaver::by_path::ByPath as _;
use ww_si::{Baud, Nanos};
use ww_uart::{Second, UartConfig};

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
