//! A PC whose serial ports are pseudo-terminals: the test holds the far end of each.

use futures_lite::StreamExt as _;
use rustix::termios::ttyname;
use serial2::SerialPort;
use std::io;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use sw_devices::{Found, HubPort, NoDevices};
use sw_serial::{PcPort, PortSystem, SerialPorts, UsbPort};
use wire_weaver::CallContext;
use wire_weaver::by_path::{PathAnswer, PathOp, decode_args, encode};
use wire_weaver::call::{Error, ItemStream};
use wire_weaver::shrink_wrap::{DeserializeShrinkWrapOwned, SerializeShrinkWrapOwned};
use wire_weaver::slot::MountBackend;
use wire_weaver::stream::Positioned;
use ww_si::{Baud, Count};
use ww_uart::{DataBits, Mode, Parity, RxChunkOwned, StopBits, UartConfig};

/// The key of the port of [adapter].
pub const KEY: &str = "serial:0403:6001:A1B2";

/// The ports the bench's PC tells, which a test changes; `None` when it tells none and refuses.
#[derive(Clone, Default)]
pub struct Plugged(Arc<Mutex<Option<Vec<PcPort>>>>);

impl Plugged {
    pub fn set(&self, ports: Option<Vec<PcPort>>) {
        *self.0.lock().expect("no test thread panicked") = ports;
    }
}

impl PortSystem for Plugged {
    fn ports(&mut self) -> io::Result<Vec<PcPort>> {
        let ports = self.0.lock().expect("no test thread panicked").clone();
        ports.ok_or_else(|| io::Error::other("no ports today"))
    }
}

/// The serial ports of the bench.
pub struct Bench {
    pub ports: SerialPorts<Plugged>,
    pub plugged: Plugged,
}

/// Both ends of a pseudo-terminal: the far one, and the port's own, by path.
pub struct Wire {
    pub far: SerialPort,
    /// Held so that the far end does not see the port hang up when the app closes it.
    pub near: SerialPort,
    pub path: PathBuf,
}

impl Wire {
    pub fn new() -> Self {
        let (mut far, near) = SerialPort::pair().expect("the system has pseudo-terminals");
        far.set_read_timeout(Duration::from_secs(20)).expect("set");
        let name = ttyname(&near, Vec::new()).expect("a pseudo-terminal has a name");
        let path = PathBuf::from(name.into_string().expect("a plain name"));
        Self { far, near, path }
    }

    /// Reads `len` bytes the port sent.
    pub fn sent(&self, len: usize) -> Vec<u8> {
        let mut bytes = vec![0; len];
        self.far.read_exact(&mut bytes).expect("the port sent as many");
        bytes
    }
}

/// A USB adapter whose port the system calls `name` and has at `path`.
pub fn adapter(name: &str, path: PathBuf) -> PcPort {
    PcPort {
        name: name.to_owned(),
        path,
        usb: Some(UsbPort {
            vid: 0x0403,
            pid: 0x6001,
            maker: Some("FTDI".to_owned()),
            product: Some("TTL232R".to_owned()),
            serial: Some("A1B2".to_owned()),
            place: "3-1.2".to_owned(),
            interface: Some(0),
        }),
        driver: Some("ftdi_sio".to_owned()),
    }
}

impl Bench {
    /// A bench whose PC has `ports`, beside the devices of `inner`.
    pub fn beside(inner: Arc<dyn HubPort>, ports: Vec<PcPort>) -> Self {
        let plugged = Plugged::default();
        plugged.set(Some(ports));
        let bench = Self { ports: SerialPorts::new(inner, plugged.clone()), plugged };
        bench.ports.relist();
        bench
    }

    /// A bench with the adapter at `wire`.
    pub fn with(wire: &Wire) -> Self {
        Self::beside(Arc::new(NoDevices), vec![adapter("ttyUSB0", wire.path.clone())])
    }

    pub async fn found(&self) -> Vec<Found> {
        self.ports.devices().await.expect("listed").found
    }

    pub async fn open(&self) -> Device {
        Device(self.ports.open(KEY).await.expect("the port is listed"))
    }
}

/// A mounted port, called by the names of its items.
pub struct Device(pub Arc<dyn MountBackend>);

impl Device {
    async fn ask(&self, (level, item): (&str, &str), op: PathOp) -> Result<PathAnswer, Error> {
        let api = self.0.api().expect("a port knows its API");
        let level = api.root.items.iter().find(|found| found.ident == level).expect("a level of the API");
        let items = &level.get_as_level(&api).expect("a level").items;
        let item = items.iter().find(|found| found.ident == item).expect("an item of the level");
        self.0.request(&CallContext::local(), &[level.id.0, item.id.0], op).await
    }

    async fn bytes<T: DeserializeShrinkWrapOwned>(&self, item: (&str, &str), op: PathOp) -> Result<T, Error> {
        match self.ask(item, op).await? {
            PathAnswer::Bytes(bytes) => decode_args(&bytes),
            other => panic!("no bytes: {other:?}"),
        }
    }

    pub async fn call<T: DeserializeShrinkWrapOwned>(&self, item: (&str, &str), args: &impl SerializeShrinkWrapOwned) -> Result<T, Error> {
        self.bytes(item, PathOp::Call(encode(args)?)).await
    }

    pub async fn configure(&self, config: &UartConfig) -> Result<UartConfig, Error> {
        let args = sw_uart::port::configure_args(config).expect("the line encodes");
        self.bytes(("uart", "configure"), PathOp::Call(args)).await
    }

    pub async fn read(&self, line: &str) -> bool {
        self.bytes(("lines", line), PathOp::Read).await.expect("read")
    }

    pub async fn write(&self, line: &str, is_asserted: bool) -> Result<(), Error> {
        self.ask(("lines", line), PathOp::Write(encode(&is_asserted)?)).await.map(|_| ())
    }

    pub async fn send(&self, text: &[u8]) -> Result<(), Error> {
        let items = Box::pin(futures_lite::stream::once(text.to_vec()));
        self.ask(("uart", "tx"), PathOp::Sink(items)).await.map(|_| ())
    }

    pub async fn rx(&self) -> Result<Received, Error> {
        match self.ask(("uart", "rx"), PathOp::Open(Vec::new())).await? {
            PathAnswer::Positioned { items, .. } => Ok(Received(items)),
            other => panic!("no counted stream: {other:?}"),
        }
    }
}

/// The stream of what a port receives.
pub struct Received(ItemStream<Positioned<Vec<u8>>>);

impl Received {
    /// The next chunk and its position; `None` once the stream ended.
    pub async fn chunk(&mut self) -> Option<(u64, RxChunkOwned)> {
        loop {
            match self.0.next().await?.expect("no error in the stream") {
                Positioned::Item { pos, value, .. } => return Some((pos, decode_args(&value).expect("a chunk"))),
                Positioned::Gap { .. } => panic!("nothing is lost here"),
                _ => {}
            }
        }
    }

    /// The bytes of the next chunks, `len` of them.
    pub async fn text(&mut self, len: usize) -> Vec<u8> {
        let mut bytes = Vec::new();
        while bytes.len() < len {
            bytes.extend_from_slice(&self.chunk().await.expect("the port is open").1.bytes);
        }
        bytes
    }
}

/// 8N1 without flow control at `baud`.
pub fn config(baud: u32) -> UartConfig {
    UartConfig {
        baud_rate: Baud::base(baud),
        data_bits: DataBits::Eight,
        parity: Parity::None,
        stop_bits: StopBits::Stop1,
        mode: Mode::Asynchronous,
        prevent_back_feed: false,
        io_level: None,
        idle_chars: Count::new(2),
    }
}
