//! The model against the fake Portwright's API: its UARTs are known by their trait, and the terminal's calls set the
//! line, send what was typed and send a break, and its received chunks come with their positions.

use futures_lite::{StreamExt as _, stream};
use sw_fake_device::{FakePortwright, FakeUart};
use sw_uart::port::{self, Method, Port};
use sw_uart::send::{Encoding, LineEnding, encode, items};
use wire_weaver::CallContext;
use wire_weaver::by_path::{ByPath, PathAnswer, PathOp};
use wire_weaver::call::{Error, ErrorKind, item_source};
use wire_weaver::stream::{Cursor, Positioned};
use ww_uart::{Bytes, CapabilitiesOwned, Mode, Parity, RxChunkOwned, Second, UartConfig};

/// The item id of `uart[]` in the fake's root.
const UART_ITEM: u32 = 7;

fn port_of(fake: &FakePortwright, uart: u32) -> Port {
    let model = fake.api().expect("the fake has a model");
    port::port(&model, &[UART_ITEM, uart]).expect("a UART")
}

async fn call(fake: &FakePortwright, port: &Port, method: Method, args: Vec<u8>) -> Result<Vec<u8>, Error> {
    fake.request(&CallContext::local(), port.path(method), PathOp::Call(args)).await?.into_bytes()
}

#[tokio::test]
async fn the_line_settings_are_set_and_what_the_port_lacks_is_refused() {
    let fake = FakePortwright::new();
    let port = port_of(&fake, 1);
    let offered = port::answer::<CapabilitiesOwned>(&call(&fake, &port, Method::Capabilities, Vec::new()).await.expect("answered"));
    assert_eq!(format!("{:?}", offered.expect("capabilities")), format!("{:?}", FakeUart::capabilities()));

    let even = UartConfig { parity: Parity::Even, ..sw_uart::line::default_config() };
    let set = call(&fake, &port, Method::Configure, port::configure_args(&even).expect("args")).await;
    assert_eq!(port::answer::<UartConfig>(&set.expect("answered")).expect("a config"), even);
    assert_eq!(fake.uarts()[1].config(), even);
    assert_eq!(fake.uarts()[0].config(), FakeUart::default_config(), "the other port keeps its settings");

    let flow = UartConfig { mode: Mode::SoftwareFlowControl, ..even.clone() };
    let refused = call(&fake, &port, Method::Configure, port::configure_args(&flow).expect("args")).await;
    assert_eq!(refused.map_err(|e| e.kind()).err(), Some(ErrorKind::Unimplemented), "no XON/XOFF");
    assert_eq!(fake.uarts()[1].config(), even, "a refused setting changes nothing");
}

#[tokio::test]
async fn typed_text_reaches_the_port_in_items_and_a_break_follows() {
    let fake = FakePortwright::new();
    let port = port_of(&fake, 0);
    let text = "AT".repeat(200);
    let bytes = encode(&text, Encoding::Text, LineEnding::CrLf).expect("short enough");
    let sent: Vec<Vec<u8>> = items(&bytes).map(<[u8]>::to_vec).collect();
    assert_eq!(sent.len(), 2, "402 bytes are two items of the sink");
    let op = PathOp::Sink(item_source(stream::iter(sent)));
    let answer = fake.request(&CallContext::local(), port.path(Method::Tx), op).await.expect("sent");
    assert!(matches!(answer, PathAnswer::Bytes(ref closed) if closed.is_empty()), "{answer:?}");
    assert_eq!(fake.uarts()[0].sent(), bytes);

    let pending = call(&fake, &port, Method::TxPending, Vec::new()).await.expect("answered");
    assert_eq!(port::answer::<Bytes<u32>>(&pending).expect("a count").get(), 0);
    let long = Second::milli(250u16);
    call(&fake, &port, Method::SendBreak, port::break_args(long).expect("args")).await.expect("sent");
    assert_eq!(fake.uarts()[0].breaks(), [long]);
}

/// The chunks of `answer` up to the `count`th item, each as its position and its bytes.
async fn chunks(answer: PathAnswer, count: usize) -> Vec<(u64, Vec<u8>)> {
    let items = answer.into_positioned().expect("a counted stream").take(count).collect::<Vec<_>>().await;
    let chunk = |item: Result<Positioned<Vec<u8>>, Error>| match item.expect("an item").try_map(|v| port::answer::<RxChunkOwned>(&v)) {
        Ok(Positioned::Item { pos, value, .. }) => Some((pos, value.bytes.to_vec())),
        Ok(_) => None,
        Err(e) => panic!("no chunk: {e}"),
    };
    items.into_iter().filter_map(chunk).collect()
}

#[tokio::test]
async fn received_chunks_open_by_path_with_their_positions_and_resume() {
    let fake = FakePortwright::new();
    let port = port_of(&fake, 0);
    fake.uarts()[0].receive(Second::milli(5u16), b"boot\r\n");
    fake.uarts()[0].receive(Second::milli(9u16), b"ok");
    let cx = CallContext::local();
    let opened = fake.request(&cx, port.path(Method::Rx), PathOp::Open(Vec::new())).await.expect("opened");
    let expected = [(0, b"boot\r\n".to_vec()), (6, b"ok".to_vec())];
    assert_eq!(chunks(opened, 3).await, expected, "a session, then each chunk at its first byte");

    let cursor = Cursor { session: 1, pos: 6 };
    let resumed = fake.request(&cx, port.path(Method::Rx), PathOp::Resume(cursor)).await.expect("resumed");
    assert_eq!(chunks(resumed, 2).await, expected[1..], "from the cursor on");
}

#[test]
fn only_a_uart_is_a_port() {
    let model = FakePortwright::new().api().expect("the fake has a model");
    assert_eq!(port::port(&model, &[0]), None, "the plug is no UART");
    assert_eq!(port::port(&model, &[5, 0]), None, "an I2C bus is no UART");
}
