//! An open port: bytes both ways, its settings, and who else may have it.

use crate::bench::{Bench, KEY, Wire, config};
use futures_lite::future::poll_once;
use serial2::{KeepSettings, SerialPort};
use std::process::{Command, Stdio};
use sw_devices::HubPort as _;
use wire_weaver::call::Error;
use ww_api::ww_error::RawCommonErrorOwned;
use ww_si::{Baud, Bytes, Second};
use ww_uart::{DataBits, Mode, Parity, UartConfig};

/// The common error a call was refused with.
fn common<T: core::fmt::Debug>(answer: Result<T, Error>) -> RawCommonErrorOwned {
    let error = answer.expect_err("refused");
    error.common_error().cloned().unwrap_or_else(|| panic!("no common error: {error:?}"))
}

#[tokio::test]
async fn bytes_go_both_ways() {
    let wire = Wire::new();
    let bench = Bench::with(&wire);
    let port = bench.open().await;
    let mut received = port.rx().await.expect("open");
    wire.far.write_all(b"boot\xFF\x00ok").expect("written");
    assert_eq!(received.text(8).await, b"boot\xFF\x00ok", "a byte the system marks arrives once");
    port.send(b"help\r\n").await.expect("sent");
    assert_eq!(wire.sent(6), b"help\r\n", "no byte is changed on its way");
}

#[tokio::test]
async fn a_chunk_carries_the_time_it_was_read() {
    let wire = Wire::new();
    let bench = Bench::with(&wire);
    let port = bench.open().await;
    let mut received = port.rx().await.expect("open");
    let before: Second = port.call(("clock", "now"), &()).await.expect("the clock tells its time");
    wire.far.write_all(b"now").expect("written");
    let (_, chunk) = received.chunk().await.expect("a chunk");
    let after: Second = port.call(("clock", "now"), &()).await.expect("the clock tells its time");
    let end = chunk.end.expect("a chunk tells its end");
    assert!(before <= end && end <= after, "{before} <= {end} <= {after}");
}

#[tokio::test]
async fn any_baud_rate_the_driver_takes_is_set() {
    let wire = Wire::new();
    let bench = Bench::with(&wire);
    let port = bench.open().await;
    for baud in [9_600, 250_000, 123_457] {
        let set = port.configure(&config(baud)).await.expect("the driver takes it");
        assert_eq!(set.baud_rate, Baud::base(baud));
        assert_eq!(rustix::termios::tcgetattr(&wire.near).expect("asked").output_speed(), baud);
    }
}

#[tokio::test]
async fn an_option_the_port_lacks_is_refused_as_unsupported() {
    let wire = Wire::new();
    let bench = Bench::with(&wire);
    let port = bench.open().await;
    port.configure(&config(9_600)).await.expect("set");
    let lacking = [
        UartConfig { data_bits: DataBits::Nine, ..config(9_600) },
        UartConfig { mode: Mode::HighZ, ..config(9_600) },
        UartConfig { mode: Mode::Test, ..config(9_600) },
        UartConfig { prevent_back_feed: true, ..config(9_600) },
        config(49),
        // a pseudo-terminal keeps 8 bits without parity whatever it is asked: its driver says so
        UartConfig {
            data_bits: DataBits::Seven,
            parity: Parity::Even,
            ..config(19_200)
        },
    ];
    for config in lacking {
        assert_eq!(common(port.configure(&config).await), RawCommonErrorOwned::Unsupported, "{config:?}");
    }
    let now = rustix::termios::tcgetattr(&wire.near).expect("asked");
    assert_eq!(now.output_speed(), 9_600, "a refused setting leaves the line as it was");
    // a pseudo-terminal has no control lines
    assert_eq!(common(port.write("dtr", false).await), RawCommonErrorOwned::Unsupported);
    assert!(port.read("dtr").await, "and what was not set is not told as set");
}

#[tokio::test]
async fn a_control_line_set_before_opening_is_kept_for_it() {
    let wire = Wire::new();
    let bench = Bench::with(&wire);
    let port = bench.open().await;
    port.write("rts", false).await.expect("kept");
    assert!(!port.read("rts").await && port.read("dtr").await);
    let flow = UartConfig { mode: Mode::HardwareFlowControl, ..config(9_600) };
    port.configure(&flow).await.expect("a pseudo-terminal keeps the flag");
    let refused = common(port.write("rts", true).await);
    assert!(matches!(refused, RawCommonErrorOwned::WrongState { .. }), "the driver has the line: {refused:?}");
}

#[tokio::test]
async fn a_break_is_sent_and_a_long_one_refused() {
    let wire = Wire::new();
    let bench = Bench::with(&wire);
    let port = bench.open().await;
    port.call::<()>(("uart", "send_break"), &Second::milli(1_u32)).await.expect("sent");
    let long = port.call::<()>(("uart", "send_break"), &Second::base(60_u32)).await;
    assert!(matches!(common(long), RawCommonErrorOwned::Refused { .. }));
}

#[tokio::test]
async fn a_port_is_opened_by_its_first_use_and_claimed_until_it_is_closed() {
    let wire = Wire::new();
    let bench = Bench::with(&wire);
    let port = bench.open().await;
    drop(SerialPort::open(&wire.path, KeepSettings).expect("connecting opens nothing, so another program may"));
    let mut received = port.rx().await.expect("open");
    let error = SerialPort::open(&wire.path, KeepSettings).expect_err("claimed");
    assert_eq!(error.kind(), std::io::ErrorKind::ResourceBusy);
    bench.ports.close(KEY).await.expect("closed");
    assert!(received.chunk().await.is_none(), "the stream ends with the port");
    // answered by the thread that closes the port, after it did
    let again = bench.open().await;
    again.write("dtr", true).await.expect("kept");
    SerialPort::open(&wire.path, KeepSettings).expect("free again");
}

#[tokio::test]
async fn a_port_another_program_has_says_which() {
    let wire = Wire::new();
    let bench = Bench::with(&wire);
    let port = bench.open().await;
    let near = std::fs::File::open(&wire.path).expect("the test may");
    let mut cat = Command::new("cat").stdin(near).stdout(Stdio::null()).spawn().expect("started");
    let refused = common(port.rx().await.map(|_| ()));
    cat.kill().expect("ended");
    cat.wait().expect("ended");
    let RawCommonErrorOwned::InUse { by } = refused else {
        panic!("in use: {refused:?}")
    };
    assert_eq!(by.as_text(), Some("cat"));
    port.rx().await.expect("free once the program ended");
}

#[tokio::test]
async fn a_port_closes_once_nobody_has_its_device() {
    let wire = Wire::new();
    let bench = Bench::with(&wire);
    let port = bench.open().await;
    let mut received = port.rx().await.expect("open");
    drop((bench, port));
    assert!(received.chunk().await.is_none(), "the stream ends, so the port was closed");
}

#[tokio::test]
async fn bytes_of_a_caller_that_left_count_as_unsent_only_until_they_are_written() {
    let wire = Wire::new();
    let bench = Bench::with(&wire);
    let port = bench.open().await;
    let pending = async || port.call::<Bytes<u32>>(("uart", "tx_pending"), &()).await.expect("told").get();
    // more than a pseudo-terminal holds, so the thread keeps the rest until the far end reads
    let long = vec![b'a'; 1 << 20];
    assert!(poll_once(port.send(&long)).await.is_none(), "it waits for the far end");
    assert!(pending().await > 0, "the caller left, and the thread still writes its bytes");
    // more callers than the queue has room for: the last ones leave before the thread has their bytes
    for _ in 0..100 {
        assert!(poll_once(port.send(b"b")).await.is_none(), "it waits behind the long one");
    }
    let far = wire.far;
    let reading = std::thread::spawn(move || {
        let (mut read, mut bytes) = (Vec::new(), [0; 4_096]);
        while read.last() != Some(&b'!') {
            let len = far.read(&mut bytes).expect("the port sent more");
            read.extend_from_slice(&bytes[..len]);
        }
        read
    });
    port.send(b"!").await.expect("sent after all of them");
    assert_eq!(pending().await, 0, "nothing is left to send");
    let read = reading.join().expect("read to the end");
    assert_eq!(read[..long.len()], long, "what was asked of the port is sent, though its caller left");
}
