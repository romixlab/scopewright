//! A serial port of this PC served as a device: [SerialPortApi](crate::SerialPortApi) by path.

use crate::fault::PortFault;
use crate::line::{ControlLine, Levels};
use crate::model::{ControlLinesLocal, ServedLocal, ServedLocalByPath, clock_now, model};
use crate::worker::{Port, Set, baud_of};
use futures_lite::StreamExt as _;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::watch;
use wire_weaver::CallContext;
use wire_weaver::by_path::{ByPath, PathAnswer, PathOp, encode, no_item, not_done};
use wire_weaver::call::{BoxFuture, Error, ItemSource, ItemStream, item_stream};
use wire_weaver::shrink_wrap::MaxLen;
use wire_weaver::shrink_wrap::tail_bytes::TailBytesOwned;
use wire_weaver::slot::MountBackend;
use wire_weaver::stream::{Cursor, Positioned};
use ww_api::mount::MountPresenceOwned;
use ww_api::ww_version::{ApiHashOwned, ApiHashPairOwned, FullVersionOwned, VersionOwned};
use ww_self::ApiBundleOwned;
use ww_si::exact_units::Rounding;
use ww_si::{Baud, Bytes, Count, Micros, Overflow, Prefix, Second};
use ww_uart::{
    CapabilitiesOwned, DataBits, IDLE_CHARS_DEFAULT, Mode, MonitorChunkOwned, MonitorConfig, Parity, Pin, RxChunkOwned, StopBits,
    UART_TX_MAX, UartConfig, UartLocal,
};

/// The baud rates asked of a driver: which it takes shows when it is set, and no driver takes one outside.
const BAUD_MIN: u32 = 50;
const BAUD_MAX: u32 = 50_000_000;

/// The longest break: it keeps the port from everything else.
const BREAK_MAX: Micros<u32> = Micros::new(2_000_000);

/// What the system buffers of the bytes received, as every driver has at least.
const SYSTEM_BUFFER: Bytes<u32> = Bytes::new(4_096);

/// A serial port as it is mounted.
pub(crate) struct Served {
    pub(crate) port: Arc<Port>,
    is_there: Arc<watch::Sender<bool>>,
    by_path: ServedLocalByPath<Server>,
}

impl Served {
    /// A port at 115 200 Bd 8N1 with DTR and RTS asserted, as terminals open one; not plugged in yet.
    pub(crate) fn new() -> Self {
        let is_there = Arc::new(watch::Sender::new(false));
        let gone = Arc::clone(&is_there);
        let set = Set {
            config: default_config(),
            levels: Levels { dtr: true, rts: true },
        };
        let port = Arc::new(Port::new(set, move || {
            gone.send_replace(false);
        }));
        let by_path = ServedLocalByPath::new(Server(Arc::clone(&port))).with_api(model());
        Self { port, is_there, by_path }
    }

    /// Tells whether the port is plugged in, when that changed.
    pub(crate) fn is_there(&self, is_there: bool) {
        self.is_there.send_if_modified(|was| core::mem::replace(was, is_there) != is_there);
    }
}

/// The settings a port has at first.
fn default_config() -> UartConfig {
    UartConfig {
        baud_rate: Baud::base(115_200_u32),
        data_bits: DataBits::Eight,
        parity: Parity::None,
        stop_bits: StopBits::Stop1,
        mode: Mode::Asynchronous,
        prevent_back_feed: false,
        io_level: None,
        idle_chars: Count::new(IDLE_CHARS_DEFAULT),
    }
}

impl ByPath for Served {
    fn api(&self) -> Option<Arc<ApiBundleOwned>> {
        Some(model())
    }

    fn request<'a>(&'a self, cx: &'a CallContext, path: &'a [u32], op: PathOp) -> BoxFuture<'a, Result<PathAnswer, Error>> {
        let clock = clock_now();
        if path.first() != clock.first() {
            return self.by_path.request(cx, path, op);
        }
        Box::pin(core::future::ready(match op {
            PathOp::Call(_) if path == clock => encode(&Second::micro(self.port.clock.now().get())).map(PathAnswer::Bytes),
            op if path == clock => Err(not_done(&op, path)),
            _ => Err(no_item(path)),
        }))
    }
}

/// The presence of a port that `is_there` or not. This crate's version stands for its API.
fn presence(is_there: bool) -> MountPresenceOwned {
    if !is_there {
        return MountPresenceOwned::Absent;
    }
    let number = |text: &str| text.parse().unwrap_or(0);
    let version = VersionOwned::new(
        number(env!("CARGO_PKG_VERSION_MAJOR")),
        number(env!("CARGO_PKG_VERSION_MINOR")),
        number(env!("CARGO_PKG_VERSION_PATCH")),
    );
    let unknown = || ApiHashOwned { hash: Vec::new() };
    MountPresenceOwned::Up {
        api: FullVersionOwned::new(env!("CARGO_PKG_NAME").to_owned(), version),
        hash: ApiHashPairOwned { no_docs: unknown(), with_docs: unknown() },
        wire: None,
        load: None,
    }
}

impl MountBackend for Served {
    fn presence(&self) -> MountPresenceOwned {
        presence(*self.is_there.borrow())
    }

    fn presence_changes(&self) -> ItemStream<MountPresenceOwned> {
        let mut changes = self.is_there.subscribe();
        changes.mark_changed();
        item_stream(futures_lite::stream::unfold(changes, |mut changes| async move {
            changes.changed().await.ok()?;
            let is_there = *changes.borrow_and_update();
            Some((Ok(presence(is_there)), changes))
        }))
    }
}

/// The handlers of [ServedApi](crate::model::ServedApi).
struct Server(Arc<Port>);

/// The handlers of the port.
struct Uart<'a>(&'a Arc<Port>);

/// The handlers of its control lines.
struct Lines<'a>(&'a Arc<Port>);

impl ServedLocal for Server {
    type Uart<'a> = Uart<'a>;

    fn uart(&self) -> Uart<'_> {
        Uart(&self.0)
    }

    type Lines<'a> = Lines<'a>;

    fn lines(&self) -> Lines<'_> {
        Lines(&self.0)
    }
}

impl ControlLinesLocal for Lines<'_> {
    async fn read_dtr(&self, _cx: &CallContext) -> Result<bool, Error> {
        Ok(self.0.set().levels.dtr)
    }

    async fn write_dtr(&self, _cx: &CallContext, is_asserted: bool) -> Result<(), Error> {
        Ok(self.0.control(ControlLine::Dtr, is_asserted).await?)
    }

    async fn read_rts(&self, _cx: &CallContext) -> Result<bool, Error> {
        Ok(self.0.set().levels.rts)
    }

    async fn write_rts(&self, _cx: &CallContext, is_asserted: bool) -> Result<(), Error> {
        Ok(self.0.control(ControlLine::Rts, is_asserted).await?)
    }
}

/// What a serial port of a PC offers. Its driver may take less, which shows when it is set.
fn capabilities() -> CapabilitiesOwned {
    CapabilitiesOwned {
        min_baud_rate: Baud::base(BAUD_MIN),
        max_baud_rate: Baud::base(BAUD_MAX),
        io_levels: MaxLen::new(Vec::new()).expect("no level fits any limit"),
        io_level_min: None,
        io_level_max: None,
        hw_flow_control: true,
        sw_flow_control: true,
        high_z_mode: false,
        test_mode: false,
        back_feed_detector: false,
        rx_buffer: SYSTEM_BUFFER,
        tx_buffer: Bytes::new(u32::from(UART_TX_MAX.get())),
    }
}

/// Whether a serial port of a PC can be asked for `config` at all.
fn is_offered(config: &UartConfig) -> bool {
    let is_rate = baud_of(config).is_some_and(|baud| (BAUD_MIN..=BAUD_MAX).contains(&baud));
    let is_mode = matches!(config.mode, Mode::Asynchronous | Mode::HardwareFlowControl | Mode::SoftwareFlowControl);
    is_rate && is_mode && !config.prevent_back_feed && config.io_level.is_none()
}

/// The settings in force and the chunks of a watched link.
type Monitoring = (MonitorConfig, ItemStream<Positioned<MonitorChunkOwned>>);

impl UartLocal for Uart<'_> {
    async fn rx(&self, _cx: &CallContext) -> Result<ItemStream<Positioned<RxChunkOwned>>, Error> {
        self.0.open().await?;
        Ok(self.0.received.read(None))
    }

    async fn rx_resume(&self, _cx: &CallContext, cursor: Cursor) -> Result<ItemStream<Positioned<RxChunkOwned>>, Error> {
        self.0.open().await?;
        Ok(self.0.received.read(Some(cursor)))
    }

    async fn tx(&self, _cx: &CallContext, mut items: ItemSource<TailBytesOwned>) -> Result<(), Error> {
        while let Some(TailBytesOwned(bytes)) = items.next().await {
            self.0.write(bytes).await?;
        }
        Ok(())
    }

    async fn capabilities(&self, _cx: &CallContext) -> Result<CapabilitiesOwned, Error> {
        Ok(capabilities())
    }

    async fn configure(&self, _cx: &CallContext, config: UartConfig) -> Result<UartConfig, Error> {
        if !is_offered(&config) {
            return Err(PortFault::Unsupported.into());
        }
        Ok(self.0.configure(config).await?)
    }

    async fn set_pin_level(&self, _cx: &CallContext, _pin: Pin, _is_high: bool) -> Result<(), Error> {
        Err(PortFault::WrongState("a serial port of a PC has no pin test mode").into())
    }

    async fn send_break(&self, _cx: &CallContext, duration: Second) -> Result<(), Error> {
        let time = duration.to_in::<u32>(Prefix::Micro, Rounding::NearestEven, Overflow::Checked);
        let Some(time) = time.filter(|time| *time <= BREAK_MAX.get()) else {
            return Err(PortFault::Refused("a break lasts at most 2 s".to_owned()).into());
        };
        Ok(self.0.send_break(Duration::from_micros(u64::from(time))).await?)
    }

    async fn tx_pending(&self, _cx: &CallContext) -> Result<Bytes<u32>, Error> {
        Ok(Bytes::new(self.0.unsent()))
    }

    async fn monitor(&self, _cx: &CallContext, _config: MonitorConfig) -> Result<Monitoring, Error> {
        Err(PortFault::Unsupported.into())
    }

    async fn monitor_resume(&self, _cx: &CallContext, _cursor: Cursor) -> Result<ItemStream<Positioned<MonitorChunkOwned>>, Error> {
        Err(PortFault::Unsupported.into())
    }
}
