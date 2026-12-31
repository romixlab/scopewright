//! The thread that takes the calls to a serial port, one after the other: it opens the port at the first call that
//! needs it, and closes it. So no call waits on the system where the UI or a runtime runs, and a port is never opened
//! again before it is closed.

use crate::chunks::Timing;
use crate::fault::PortFault;
use crate::line::{ControlLine, Levels, Line};
use crate::marks;
use crate::queue::Received;
use crate::reader::{PortClock, Reading, read_on};
use std::io;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::thread::JoinHandle;
use std::time::Duration;
use tokio::sync::{mpsc, oneshot};
use ww_si::exact_units::Rounding;
use ww_si::{Baud, Overflow, Prefix};
use ww_uart::{Mode, UartConfig};

/// The most calls that wait for a port; a caller past it waits until there is room.
const CALLS_MAX: usize = 64;

/// What a port is asked.
enum Asked {
    /// To be open.
    Open,
    /// To run its line at these settings.
    Configure(UartConfig),
    /// To set a control line.
    Control(ControlLine, bool),
    /// To send bytes.
    Write(Unsent),
    /// To hold TX low for a time.
    Break(Duration),
}

/// Bytes to send, counted as unsent until the system takes them or they are dropped, wherever that happens: with the
/// caller that waits for room in the queue, in the queue, or with the thread.
struct Unsent {
    bytes: Vec<u8>,
    /// How many of them the system took.
    taken: usize,
    count: Arc<AtomicU32>,
}

impl Unsent {
    fn new(bytes: Vec<u8>, count: &Arc<AtomicU32>) -> Self {
        count.fetch_add(counted(bytes.len()), Ordering::Relaxed);
        Self { bytes, taken: 0, count: Arc::clone(count) }
    }

    /// The bytes the system has not taken.
    fn left(&self) -> &[u8] {
        &self.bytes[self.taken..]
    }

    /// The system took `len` more.
    fn take(&mut self, len: usize) {
        let before = counted(self.left().len());
        self.taken += len;
        self.count.fetch_sub(before - counted(self.left().len()), Ordering::Relaxed);
    }
}

impl Drop for Unsent {
    fn drop(&mut self) {
        self.count.fetch_sub(counted(self.left().len()), Ordering::Relaxed);
    }
}

/// `len` bytes as the count of the unsent ones holds them.
fn counted(len: usize) -> u32 {
    u32::try_from(len).unwrap_or(u32::MAX)
}

/// A call, or word that the port is to close or was unplugged.
enum Order {
    Call {
        asked: Asked,
        /// Which use of the device it belongs to: one from before a close is not done.
        turn: u64,
        done: oneshot::Sender<Result<(), PortFault>>,
    },
    Look,
}

/// How a port is set: what it opens with, and runs at while open.
#[derive(Debug, Clone)]
pub(crate) struct Set {
    pub(crate) config: UartConfig,
    pub(crate) levels: Levels,
}

/// A serial port as its server, its threads and the list share it.
pub(crate) struct Port {
    /// The system's name and path; `None` while it is not plugged in.
    place: Mutex<Option<(String, PathBuf)>>,
    set: Mutex<Set>,
    pub(crate) received: Arc<Received>,
    pub(crate) clock: PortClock,
    /// Bytes taken for sending that the system has not taken yet.
    unsent: Arc<AtomicU32>,
    /// Counts the closes.
    turn: AtomicU64,
    /// The reading thread ended because the port is gone.
    is_lost: AtomicBool,
    /// Called once the port is found gone, before the list says so.
    lost: Box<dyn Fn() + Send + Sync>,
    calls: Mutex<Option<mpsc::Sender<Order>>>,
}

impl Port {
    /// A port set to `set`, not plugged in yet; `lost` hears when it goes away while open.
    pub(crate) fn new(set: Set, lost: impl Fn() + Send + Sync + 'static) -> Self {
        Self {
            place: Mutex::default(),
            set: Mutex::new(set),
            received: Arc::default(),
            clock: PortClock::start(),
            unsent: Arc::default(),
            turn: AtomicU64::new(0),
            is_lost: AtomicBool::new(false),
            lost: Box::new(lost),
            calls: Mutex::default(),
        }
    }

    /// The port is at `place` now.
    pub(crate) fn is_at(&self, place: Option<(String, PathBuf)>) {
        *held(&self.place) = place;
    }

    pub(crate) fn set(&self) -> Set {
        held(&self.set).clone()
    }

    pub(crate) fn unsent(&self) -> u32 {
        self.unsent.load(Ordering::Relaxed)
    }

    /// Opens the port unless it is open.
    pub(crate) async fn open(self: &Arc<Self>) -> Result<(), PortFault> {
        self.call(Asked::Open).await
    }

    /// Runs the line at `config`; what it runs at.
    pub(crate) async fn configure(self: &Arc<Self>, config: UartConfig) -> Result<UartConfig, PortFault> {
        self.call(Asked::Configure(config)).await?;
        Ok(self.set().config)
    }

    /// Sets a control line, now or as the port opens.
    pub(crate) async fn control(self: &Arc<Self>, line: ControlLine, is_asserted: bool) -> Result<(), PortFault> {
        self.call(Asked::Control(line, is_asserted)).await
    }

    pub(crate) async fn write(self: &Arc<Self>, bytes: Vec<u8>) -> Result<(), PortFault> {
        self.call(Asked::Write(Unsent::new(bytes, &self.unsent))).await
    }

    pub(crate) async fn send_break(self: &Arc<Self>, time: Duration) -> Result<(), PortFault> {
        self.call(Asked::Break(time)).await
    }

    /// Closes the port, soon: a call that waits is not done.
    pub(crate) fn close(&self) {
        self.turn.fetch_add(1, Ordering::AcqRel);
        self.look();
    }

    /// Has the thread look at what changed.
    fn look(&self) {
        if let Some(calls) = &*held(&self.calls) {
            // no room means calls wait, and the thread looks before each
            calls.try_send(Order::Look).ok();
        }
    }

    async fn call(self: &Arc<Self>, asked: Asked) -> Result<(), PortFault> {
        let (done, answer) = oneshot::channel();
        let turn = self.turn.load(Ordering::Acquire);
        let calls = self.calls()?;
        if calls.send(Order::Call { asked, turn, done }).await.is_err() {
            return Err(PortFault::Closed);
        }
        answer.await.unwrap_or(Err(PortFault::Closed))
    }

    /// The way to the thread, started at the first call. It ends with the port.
    fn calls(self: &Arc<Self>) -> io::Result<mpsc::Sender<Order>> {
        let (calls, orders) = self.queue();
        if let Some(orders) = orders {
            let port = Arc::downgrade(self);
            let started = std::thread::Builder::new()
                .name("serial-calls".to_owned())
                .spawn(move || Worker { port, open: None }.run(orders));
            if let Err(error) = started {
                // its calls end as closed, and the next one starts a thread again
                *held(&self.calls) = None;
                return Err(error);
            }
        }
        Ok(calls)
    }

    /// The queue to the thread; with its other end for the caller that made it, who starts the thread.
    fn queue(&self) -> (mpsc::Sender<Order>, Option<mpsc::Receiver<Order>>) {
        let mut held = held(&self.calls);
        if let Some(calls) = &*held {
            return (calls.clone(), None);
        }
        let (calls, orders) = mpsc::channel(CALLS_MAX);
        *held = Some(calls.clone());
        (calls, Some(orders))
    }
}

fn held<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().expect("a panic while a serial port's state was held poisoned it")
}

/// The baud rate of `config` as the systems take it: a whole number above 0.
pub(crate) fn baud_of(config: &UartConfig) -> Option<u32> {
    let whole = config.baud_rate.to_in::<u32>(Prefix::Unit, Rounding::NearestEven, Overflow::Checked);
    whole.filter(|baud| *baud > 0)
}

/// An open port with the thread that reads it.
struct Open {
    name: String,
    line: Line,
    reading: Arc<Reading>,
    reader: JoinHandle<()>,
    turn: u64,
}

/// The thread's own state.
struct Worker {
    port: Weak<Port>,
    open: Option<Open>,
}

impl Worker {
    fn run(mut self, mut orders: mpsc::Receiver<Order>) {
        while let Some(order) = orders.blocking_recv() {
            let Some(port) = self.port.upgrade() else { break };
            self.look(&port);
            let Order::Call { asked, turn, done } = order else { continue };
            let is_current = turn == port.turn.load(Ordering::Acquire);
            let result = if is_current {
                self.do_call(&port, asked, turn)
            } else {
                // its bytes are not unsent any more once the caller hears
                drop(asked);
                Err(PortFault::Closed)
            };
            // a caller that left does not hear it
            done.send(result).ok();
        }
        self.close();
    }

    /// Closes the port when it is to close, or is gone.
    fn look(&mut self, port: &Port) {
        let is_lost = port.is_lost.swap(false, Ordering::AcqRel);
        let turn = port.turn.load(Ordering::Acquire);
        if is_lost || self.open.as_ref().is_some_and(|open| open.turn != turn) {
            self.close();
        }
    }

    fn close(&mut self) {
        let Some(open) = self.open.take() else { return };
        open.reading.stop.store(true, Ordering::Release);
        // a panic of the reader is logged by its own thread
        open.reader.join().ok();
        drop(open.line);
        marks::closed(&open.name);
    }

    fn do_call(&mut self, port: &Arc<Port>, asked: Asked, turn: u64) -> Result<(), PortFault> {
        match asked {
            Asked::Open => self.opened(port, turn).map(|_| ()),
            Asked::Configure(config) => self.configure(port, config, turn),
            Asked::Control(line, is_asserted) => self.control(port, line, is_asserted),
            Asked::Write(bytes) => {
                let line = &self.opened(port, turn)?.line;
                write_all(line, bytes, || port.turn.load(Ordering::Acquire) == turn)
            }
            Asked::Break(time) => {
                let mode = port.set().config.mode;
                Ok(self.opened(port, turn)?.line.send_break(time, mode)?)
            }
        }
    }

    /// The open port, opened now if it is not.
    fn opened(&mut self, port: &Arc<Port>, turn: u64) -> Result<&mut Open, PortFault> {
        if self.open.is_none() {
            let set = port.set();
            self.open_with(port, set, turn)?;
        }
        self.open.as_mut().ok_or(PortFault::Closed)
    }

    /// Opens the port as `set` says, and keeps that.
    fn open_with(&mut self, port: &Arc<Port>, mut set: Set, turn: u64) -> Result<(), PortFault> {
        let (name, path) = held(&port.place).clone().ok_or(PortFault::Unplugged)?;
        let (line, baud) = Line::open(&path, &set.config, set.levels)?;
        set.config.baud_rate = Baud::base(baud);
        let reading = Arc::new(Reading {
            stop: AtomicBool::new(false),
            timing: Mutex::new(Timing::of(&set.config, baud)),
        });
        let handle = line.reader()?;
        port.is_lost.store(false, Ordering::Release);
        port.received.begin();
        let reader = {
            let (name, received, clock) = (name.clone(), Arc::clone(&port.received), port.clock);
            let reading = Arc::clone(&reading);
            // not the port itself: it closes once its server is gone
            let port = Arc::downgrade(port);
            std::thread::Builder::new().name("serial-read".to_owned()).spawn(move || {
                let lost = || {
                    let Some(port) = port.upgrade() else { return };
                    port.is_lost.store(true, Ordering::Release);
                    (port.lost)();
                    port.look();
                };
                read_on((&name, handle), &reading, (&received, clock), lost);
            })
        };
        let reader = reader.inspect_err(|_| port.received.end())?;
        *held(&port.set) = set;
        marks::opened(&name);
        self.open = Some(Open { name, line, reading, reader, turn });
        Ok(())
    }

    fn configure(&mut self, port: &Arc<Port>, mut config: UartConfig, turn: u64) -> Result<(), PortFault> {
        let levels = port.set().levels;
        let Some(open) = &self.open else {
            return self.open_with(port, Set { config, levels }, turn);
        };
        let baud = open.line.set(&config, levels)?;
        config.baud_rate = Baud::base(baud);
        *held(&open.reading.timing) = Timing::of(&config, baud);
        // flow control had the line until now
        if held(&port.set).config.mode == Mode::HardwareFlowControl && config.mode != Mode::HardwareFlowControl {
            open.line.set_if_there(ControlLine::Rts, levels.rts)?;
        }
        held(&port.set).config = config;
        Ok(())
    }

    fn control(&self, port: &Port, line: ControlLine, is_asserted: bool) -> Result<(), PortFault> {
        let is_driven = line == ControlLine::Rts && port.set().config.mode == Mode::HardwareFlowControl;
        if is_driven {
            return Err(PortFault::WrongState("RTS/CTS flow control drives RTS"));
        }
        if let Some(open) = &self.open {
            open.line.set_control(line, is_asserted)?;
        }
        let levels = &mut held(&port.set).levels;
        match line {
            ControlLine::Dtr => levels.dtr = is_asserted,
            ControlLine::Rts => levels.rts = is_asserted,
        }
        Ok(())
    }
}

/// Writes all of `bytes`, however long flow control holds them, while the port `is_wanted`.
fn write_all(line: &Line, mut bytes: Unsent, is_wanted: impl Fn() -> bool) -> Result<(), PortFault> {
    while !bytes.left().is_empty() {
        if !is_wanted() {
            return Err(PortFault::Closed);
        }
        let written = line.write(bytes.left())?;
        bytes.take(written);
    }
    Ok(())
}
