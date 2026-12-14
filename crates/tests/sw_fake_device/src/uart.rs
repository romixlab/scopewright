//! The fake's UARTs, served as `ww_uart::Uart`: a port that keeps its line settings and what was sent to it.
//!
//! It offers 1200 Bd to 3 MBd, RTS/CTS, high-Z and pin test, IO levels of 1.8 V and 3.3 V, and no XON/XOFF or
//! back-feed detector, so a test sees both what it can set and what it is refused.

use futures_lite::StreamExt;
use std::sync::{Mutex, MutexGuard};
use wire_weaver::CallContext;
use wire_weaver::call::{Error, ErrorKind, ItemSource, ItemStream};
use wire_weaver::shrink_wrap::MaxLen;
use wire_weaver::shrink_wrap::tail_bytes::TailBytesOwned;
use wire_weaver::stream::{Cursor, Positioned};
use ww_api::ww_error::{DetailOwned, RawCommonErrorOwned};
use ww_uart::{
    Baud, Bytes, CapabilitiesOwned, Count, DataBits, IDLE_CHARS_DEFAULT, Mode, Parity, Pin, RxChunkOwned, Second, StopBits, UartConfig,
    UartLocal, Volt,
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
}

impl Default for Port {
    fn default() -> Self {
        Self {
            config: FakeUart::default_config(),
            sent: Vec::new(),
            breaks: Vec::new(),
        }
    }
}

/// One UART of the fake, at 115 200 Bd 8N1 at first.
#[derive(Debug, Default)]
pub struct FakeUart {
    port: Mutex<Port>,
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

    fn held(&self) -> MutexGuard<'_, Port> {
        crate::locked(&self.port)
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

impl UartLocal for &FakeUart {
    // TODO(TL-3): serve received chunks once a request by path opens a counted stream.
    async fn rx(&self, _cx: &CallContext) -> Result<ItemStream<Positioned<RxChunkOwned>>, Error> {
        Err(ErrorKind::Unimplemented.into())
    }

    async fn rx_resume(&self, _cx: &CallContext, _cursor: Cursor) -> Result<ItemStream<Positioned<RxChunkOwned>>, Error> {
        Err(ErrorKind::Unimplemented.into())
    }

    async fn tx(&self, _cx: &CallContext, mut items: ItemSource<TailBytesOwned>) -> Result<(), Error> {
        while let Some(TailBytesOwned(bytes)) = items.next().await {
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
        Ok(())
    }

    async fn tx_pending(&self, _cx: &CallContext) -> Result<Bytes<u32>, Error> {
        Ok(Bytes::new(0))
    }
}
