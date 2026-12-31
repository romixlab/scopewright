//! The fake's UARTs, served as `ww_uart::Uart`: a port that keeps its line settings and what was sent to it, and
//! receives what a test feeds it.
//!
//! It offers 1200 Bd to 3 MBd, RTS/CTS, high-Z and pin test, IO levels of 1.8 V and 3.3 V, and no XON/XOFF or
//! back-feed detector, so a test sees both what it can set and what it is refused.

use core::future::Future as _;
use core::task::Poll;
use futures_lite::{StreamExt, stream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard};
use sw_fake_streams::{fed, room};
use tokio::sync::watch;
use wire_weaver::CallContext;
use wire_weaver::call::{Error, ErrorKind, ItemSource, ItemStream, item_stream};
use wire_weaver::shrink_wrap::MaxLen;
use wire_weaver::shrink_wrap::tail_bytes::TailBytesOwned;
use wire_weaver::stream::{Cause, Cursor, Positioned, Run, Session};
use ww_api::ww_error::{DetailOwned, RawCommonErrorOwned};
use ww_uart::{
    Baud, Bytes, CapabilitiesOwned, Count, DataBits, IDLE_CHARS_DEFAULT, Mode, MonitorChunkOwned, MonitorConfig, Parity, Pin, RxChunkOwned,
    Second, StopBits, UartConfig, UartLocal, Volt,
};

/// The UARTs a fake has.
pub const UARTS: usize = 2;

/// Most bytes a fake UART keeps of what was sent to it; a send past it is refused as overloaded.
pub const SENT_MAX: usize = 64 * 1024;

/// Most breaks a fake UART keeps; one past it is refused as overloaded.
pub const BREAKS_MAX: usize = 64;

/// What a port holds: its settings and what was sent.
#[derive(Debug)]
struct Port {
    config: UartConfig,
    sent: Vec<u8>,
    breaks: Vec<Second>,
    /// How many bytes were sent before each break.
    breaks_at: Vec<Bytes<u64>>,
}

impl Default for Port {
    fn default() -> Self {
        Self {
            config: FakeUart::default_config(),
            sent: Vec::new(),
            breaks: Vec::new(),
            breaks_at: Vec::new(),
        }
    }
}

/// The session the positions of a fake UART's `rx` are in.
const RX_SESSION: u32 = 1;

/// One UART of the fake, at 115 200 Bd 8N1 at first. Its `rx` sends every chunk it was fed, from the first on,
/// whenever it is opened, then waits for more; it ends once it is opened again, as a device's client ends the earlier
/// one, and once the fake is dropped.
#[derive(Debug, Default)]
pub struct FakeUart {
    port: Mutex<Port>,
    received: watch::Sender<Vec<Positioned<RxChunkOwned>>>,
    /// Whether a send waits before the port takes it.
    tx_held: watch::Sender<bool>,
    /// Whether the next open of `rx` is refused.
    rx_refused: AtomicBool,
    /// How often `rx` was opened or resumed; each open ends the one before.
    rx_opens: watch::Sender<u64>,
}

impl FakeUart {
    /// What every fake UART can do.
    pub fn capabilities() -> CapabilitiesOwned {
        CapabilitiesOwned {
            min_baud_rate: Baud::base(1_200u32),
            max_baud_rate: Baud::mega(3u32),
            io_levels: MaxLen::new(vec![Volt::milli(1_800u16), Volt::milli(3_300u16)]).expect("two levels fit"),
            io_level_min: None,
            io_level_max: None,
            hw_flow_control: true,
            sw_flow_control: false,
            high_z_mode: true,
            test_mode: true,
            back_feed_detector: false,
            rx_buffer: Bytes::new(512),
            tx_buffer: Bytes::new(256),
        }
    }

    /// The settings a fake UART starts with: 115 200 Bd, 8N1, no flow control.
    pub fn default_config() -> UartConfig {
        UartConfig {
            baud_rate: Baud::base(115_200u32),
            data_bits: DataBits::Eight,
            parity: Parity::None,
            stop_bits: StopBits::Stop1,
            mode: Mode::Asynchronous,
            prevent_back_feed: false,
            io_level: None,
            idle_chars: Count::new(IDLE_CHARS_DEFAULT),
        }
    }

    /// Its settings now.
    pub fn config(&self) -> UartConfig {
        self.held().config.clone()
    }

    /// Every byte sent to it, in order.
    pub fn sent(&self) -> Vec<u8> {
        self.held().sent.clone()
    }

    /// The length of every break it sent, in order.
    pub fn breaks(&self) -> Vec<Second> {
        self.held().breaks.clone()
    }

    /// How many bytes were sent to it before each break, in the order of [Self::breaks].
    pub fn breaks_at(&self) -> Vec<Bytes<u64>> {
        self.held().breaks_at.clone()
    }

    /// Holds every send from now on, as a slow line does, until [Self::release_tx]: the port takes none of its bytes
    /// and does not answer it.
    pub fn hold_tx(&self) {
        self.tx_held.send_replace(true);
    }

    /// Takes the sends [Self::hold_tx] held, and those after them at once.
    pub fn release_tx(&self) {
        self.tx_held.send_replace(false);
    }

    /// Refuses the next open of `rx`; the one after it opens.
    pub fn refuse_rx_once(&self) {
        self.rx_refused.store(true, Ordering::Release);
    }

    /// How often `rx` was opened or resumed.
    pub fn rx_opens(&self) -> u64 {
        *self.rx_opens.borrow()
    }

    /// Whether someone has `rx` open.
    pub fn is_rx_open(&self) -> bool {
        self.rx_opens.receiver_count() > 0
    }

    /// Ends `rx` for the one who has it open, as a device does whose port closes.
    pub fn end_rx(&self) {
        self.rx_opens.send_modify(|opens| *opens += 1);
    }

    /// Receives `bytes` as one chunk whose first byte arrived at `at` on the device's clock; positions count bytes
    /// from 0.
    ///
    /// # Panics
    ///
    /// Past [FED_MAX](crate::FED_MAX) chunks, or for more bytes than a chunk holds.
    pub fn receive(&self, at: Second, bytes: &[u8]) {
        self.feed(at, None, bytes);
    }

    /// Receives `bytes` as one chunk whose first byte arrived at `at` and its last at `end`, as a device that measures
    /// both tells.
    ///
    /// # Panics
    ///
    /// Past [FED_MAX](crate::FED_MAX) chunks, or for more bytes than a chunk holds.
    pub fn receive_until(&self, at: Second, end: Second, bytes: &[u8]) {
        self.feed(at, Some(end), bytes);
    }

    fn feed(&self, at: Second, end: Option<Second>, bytes: &[u8]) {
        let bytes = MaxLen::new(bytes.to_vec()).expect("a test feeds at most UART_CHUNK_MAX bytes a chunk");
        self.received.send_modify(|fed| {
            room(fed);
            let pos = fed.iter().map(units).sum();
            let units = u64::try_from(bytes.len()).expect("a chunk's length fits u64");
            let value = RxChunkOwned { end, flags: None, bytes };
            fed.push(Positioned::Item {
                pos,
                units,
                t: Some(at),
                clock_epoch: None,
                run: Run::Live,
                value,
            });
        });
    }

    /// Loses `bytes` bytes before the next chunk, as a device whose buffer overflowed: the stream says the gap.
    ///
    /// # Panics
    ///
    /// Past [FED_MAX](crate::FED_MAX) chunks and gaps.
    pub fn lose(&self, bytes: u64) {
        self.received.send_modify(|fed| {
            room(fed);
            let at = fed.iter().map(units).sum();
            fed.push(Positioned::Gap { run: Run::Live, at, units: bytes, cause: Cause::Device });
        });
    }

    /// The chunks fed, from position `from` on, after the session they are in, until the next open.
    fn rx_from(&self, from: u64) -> ItemStream<Positioned<RxChunkOwned>> {
        let session = Positioned::Session(Session::new(RX_SESSION, from));
        let chunks = fed(&self.received).filter(move |item| item.as_ref().map_or(true, |item| position(item) >= from));
        self.end_rx();
        let mut opens = self.rx_opens.subscribe();
        let mut items = item_stream(stream::once(Ok(session)).chain(chunks));
        let mut ended = Box::pin(async move { drop(opens.changed().await) });
        item_stream(stream::poll_fn(move |cx| match ended.as_mut().poll(cx) {
            Poll::Ready(()) => Poll::Ready(None),
            Poll::Pending => items.as_mut().poll_next(cx),
        }))
    }

    fn held(&self) -> MutexGuard<'_, Port> {
        crate::locked(&self.port)
    }
}

/// The bytes of a fed chunk.
fn units(item: &Positioned<RxChunkOwned>) -> u64 {
    match item {
        Positioned::Item { units, .. } | Positioned::Gap { units, .. } => *units,
        _ => 0,
    }
}

/// The position of a fed chunk's first byte.
fn position(item: &Positioned<RxChunkOwned>) -> u64 {
    match item {
        Positioned::Item { pos, .. } | Positioned::Gap { at: pos, .. } => *pos,
        _ => 0,
    }
}

/// Whether the fake port can run with `config`.
fn supported(config: &UartConfig) -> bool {
    let offer = FakeUart::capabilities();
    let rate = offer.min_baud_rate <= config.baud_rate && config.baud_rate <= offer.max_baud_rate;
    let mode = matches!(config.mode, Mode::Asynchronous | Mode::HardwareFlowControl | Mode::HighZ | Mode::Test);
    let level = config.io_level.is_none_or(|level| offer.io_levels.contains(&level));
    let known = !matches!(config.data_bits, DataBits::Unknown(_)) && !matches!(config.parity, Parity::Unknown(_));
    rate && mode && level && known && !config.prevent_back_feed
}

fn wrong_state(reason: &str) -> Error {
    Error::common(RawCommonErrorOwned::WrongState { reason: DetailOwned::text(reason) })
}

/// The settings in force and the chunks of a watched link.
type Monitoring = (MonitorConfig, ItemStream<Positioned<MonitorChunkOwned>>);

impl UartLocal for &FakeUart {
    async fn rx(&self, _cx: &CallContext) -> Result<ItemStream<Positioned<RxChunkOwned>>, Error> {
        if self.rx_refused.swap(false, Ordering::AcqRel) {
            return Err(wrong_state("the test refuses this open"));
        }
        Ok(self.rx_from(0))
    }

    async fn rx_resume(&self, _cx: &CallContext, cursor: Cursor) -> Result<ItemStream<Positioned<RxChunkOwned>>, Error> {
        match cursor.session {
            RX_SESSION => Ok(self.rx_from(cursor.pos)),
            _ => Ok(self.rx_from(0)),
        }
    }

    async fn tx(&self, _cx: &CallContext, mut items: ItemSource<TailBytesOwned>) -> Result<(), Error> {
        while let Some(TailBytesOwned(bytes)) = items.next().await {
            // an error says the fake is gone, which holds nothing
            drop(self.tx_held.subscribe().wait_for(|held| !*held).await);
            let mut port = self.held();
            if port.sent.len() + bytes.len() > SENT_MAX {
                return Err(ErrorKind::Overloaded.into());
            }
            port.sent.extend(bytes);
        }
        Ok(())
    }

    async fn capabilities(&self, _cx: &CallContext) -> Result<CapabilitiesOwned, Error> {
        Ok(FakeUart::capabilities())
    }

    async fn configure(&self, _cx: &CallContext, config: UartConfig) -> Result<UartConfig, Error> {
        if !supported(&config) {
            return Err(Error::common(RawCommonErrorOwned::Unsupported));
        }
        self.held().config = config.clone();
        Ok(config)
    }

    async fn set_pin_level(&self, _cx: &CallContext, _pin: Pin, _is_high: bool) -> Result<(), Error> {
        match self.held().config.mode {
            Mode::Test => Ok(()),
            _ => Err(wrong_state("pins are set by hand only in pin test mode")),
        }
    }

    async fn send_break(&self, _cx: &CallContext, duration: Second) -> Result<(), Error> {
        let mut port = self.held();
        if matches!(port.config.mode, Mode::HighZ | Mode::Test) {
            return Err(wrong_state("no break in high-Z or pin test mode"));
        }
        if port.breaks.len() >= BREAKS_MAX {
            return Err(ErrorKind::Overloaded.into());
        }
        port.breaks.push(duration);
        let sent = u64::try_from(port.sent.len()).expect("at most SENT_MAX bytes");
        port.breaks_at.push(Bytes::new(sent));
        Ok(())
    }

    async fn tx_pending(&self, _cx: &CallContext) -> Result<Bytes<u32>, Error> {
        Ok(Bytes::new(0))
    }

    /// The fake has no hardware that watches a link between two others.
    async fn monitor(&self, _cx: &CallContext, _config: MonitorConfig) -> Result<Monitoring, Error> {
        Err(Error::common(RawCommonErrorOwned::Unsupported))
    }

    async fn monitor_resume(&self, _cx: &CallContext, _cursor: Cursor) -> Result<ItemStream<Positioned<MonitorChunkOwned>>, Error> {
        Err(Error::common(RawCommonErrorOwned::Unsupported))
    }
}
