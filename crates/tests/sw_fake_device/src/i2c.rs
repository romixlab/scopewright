//! The fake's I2C buses: register chips a test puts on them, served as `ww_i2c::I2c`.
//!
//! A chip is a register file with a pointer, as most sensors and EEPROMs are: a write sets the pointer from its first
//! byte and stores the rest from there, a read returns the registers from the pointer on, past the end `0xFF`. The bus
//! keeps its own time, at 100 kHz: each transfer starts where the last one ended.
//!
//! A bus is on from the start. [FakeI2c::start_off] makes it one like Portwright's: off until it is configured, and
//! then only while it has a level and nothing else holds its pins. [FakeI2c::set_level], [FakeI2c::hold] and
//! [FakeI2c::stick] put it into each state such a bus can be in, and [FakeI2c::steps] tells what was asked of it.

use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard};
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error, ErrorKind, ItemSource, ItemStream};
use wire_weaver::shrink_wrap::MaxLen;
use wire_weaver::shrink_wrap::tail_bytes::TailBytesOwned;
use wire_weaver::stream::{Cursor, Positioned};
use ww_api::ww_error::{CommonErrorOwned, DetailOwned, RawCommonErrorOwned, RawDetailOwned};
use ww_i2c::{
    Byte, Bytes, Count, Cycle, I2cAddress, I2cCapabilitiesOwned, I2cConfig, I2cError, I2cLinesState, I2cLocal, I2cMode, I2cOpOwned,
    I2cReadEnvelopeOwned, I2cReadKindOwned, I2cSlaveCapabilities, I2cSlaveConfig, I2cSlaveEventOwned, I2cTimeRange,
    I2cTransactionResultOwned, I2cTransactionTimeRange, Index, Item, MAX_SCAN, Second, Volt,
};
use ww_si::{Hertz, Micros};

/// The I2C buses a fake has.
pub const I2CS: usize = 2;

/// Most chips on one bus, as many as a scan finds.
pub const CHIPS_MAX: usize = MAX_SCAN;

/// How long one byte takes on the bus, with its acknowledge bit, at 100 kHz.
const BYTE_TIME: Micros<u64> = Micros::new(90);

/// Slowest and fastest clock the bus takes, in hertz, as Portwright's.
const SPEEDS: (u32, u32) = (10_000, 400_000);
/// The stretch timeout it runs with when none was asked for, in milliseconds.
const STRETCH_PRESET: u32 = 25;

/// Most steps a bus remembers; the oldest go.
pub const STEPS_MAX: usize = 256;

/// Something that was asked of a bus, whether it did it or not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum I2cStep {
    /// It was turned on, or its settings changed.
    On,
    /// It was turned off.
    Off,
    /// Its pull-ups were switched.
    Pullups(bool),
    /// It was scanned.
    Scan,
    /// Clock pulses were sent to free it.
    Free,
    /// A transaction to the chip at this address.
    Transfer(I2cAddress),
}

/// The bits of an address, as [Bus] keeps them.
const SEVEN: u8 = 7;
const TEN: u8 = 10;
/// The addresses a scan asks.
const SCANNED: std::ops::RangeInclusive<u16> = 0x08..=0x77;

/// A line of the bus.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum I2cLine {
    /// The clock.
    Scl,
    /// The data.
    Sda,
}

/// A line held low, and whether clock pulses free it.
#[derive(Debug, Clone, Copy)]
struct Stuck {
    line: I2cLine,
    is_freed_by_clock: bool,
}

/// What a bus that starts off is like now.
#[derive(Debug, Default)]
struct Switched {
    /// The settings in force; `None` while it is off.
    config: Option<I2cConfig>,
    /// The signal level in millivolts; 0 while there is none.
    level: u16,
    /// Whether something else has the pins.
    is_held: bool,
}

/// A chip: its registers and where its pointer stands.
#[derive(Debug, Default)]
struct Chip {
    registers: Vec<u8>,
    pointer: usize,
}

/// The bus's chips by the bits of their address and its number, and where its time stands.
#[derive(Debug, Default)]
struct Bus {
    chips: BTreeMap<(u8, u16), Chip>,
    /// Since the bus started.
    now: Micros<u64>,
    /// How a bus stands that has to be turned on; `None` for one that is on from the start.
    switched: Option<Switched>,
    stuck: Option<Stuck>,
    /// Whether its own pull-ups are off; a bus of this kind starts with them.
    is_unpulled: bool,
    steps: Vec<I2cStep>,
}

/// One I2C bus of the fake, empty at first.
#[derive(Debug, Default)]
pub struct FakeI2c {
    bus: Mutex<Bus>,
}

impl FakeI2c {
    /// Puts a chip at the 7-bit address `addr` with `registers`, over one there.
    ///
    /// # Panics
    ///
    /// Past [CHIPS_MAX] chips.
    pub fn add_chip(&self, addr: u8, registers: &[u8]) {
        self.add((SEVEN, addr.into()), registers);
    }

    /// As [Self::add_chip], at the 10-bit address `addr`. A bus with such a chip is one that has 10-bit addresses.
    ///
    /// # Panics
    ///
    /// Past [CHIPS_MAX] chips.
    pub fn add_ten_bit_chip(&self, addr: u16, registers: &[u8]) {
        self.add((TEN, addr), registers);
    }

    fn add(&self, addr: (u8, u16), registers: &[u8]) {
        let mut bus = self.held();
        assert!(
            bus.chips.contains_key(&addr) || bus.chips.len() < CHIPS_MAX,
            "a fake bus holds at most {CHIPS_MAX} chips"
        );
        bus.chips.insert(addr, Chip { registers: registers.to_vec(), pointer: 0 });
    }

    /// The registers of the chip at the 7-bit address `addr`; `None` for no chip there.
    pub fn registers(&self, addr: u8) -> Option<Vec<u8>> {
        self.held().chips.get(&(SEVEN, addr.into())).map(|chip| chip.registers.clone())
    }

    /// The registers of the chip at the 10-bit address `addr`; `None` for no chip there.
    pub fn ten_bit_registers(&self, addr: u16) -> Option<Vec<u8>> {
        self.held().chips.get(&(TEN, addr)).map(|chip| chip.registers.clone())
    }

    /// Makes it a bus that is off until it is configured, has no level yet and its own pull-ups off.
    pub fn start_off(&self) {
        let mut bus = self.held();
        bus.switched = Some(Switched::default());
        bus.is_unpulled = true;
    }

    /// Gives a bus that [starts off](Self::start_off) the signal level `level` in millivolts, or takes it with 0:
    /// a bus that loses its level goes off.
    ///
    /// # Panics
    ///
    /// When the bus is one that is on from the start.
    pub fn set_level(&self, level: u16) {
        let mut bus = self.held();
        let switched = bus.switched.as_mut().expect("a bus that starts off");
        switched.level = level;
        if level == 0 {
            switched.config = None;
        }
    }

    /// Lets something else, such as a UART, take the pins of a bus that [starts off](Self::start_off), or give them
    /// back: a bus that loses its pins goes off.
    ///
    /// # Panics
    ///
    /// When the bus is one that is on from the start.
    pub fn hold(&self, is_held: bool) {
        let mut bus = self.held();
        let switched = bus.switched.as_mut().expect("a bus that starts off");
        switched.is_held = is_held;
        if is_held {
            switched.config = None;
        }
    }

    /// Holds `line` low from now on. Clock pulses free it where `is_freed_by_clock`, as they do a chip stuck in the
    /// middle of a byte; a short stays until [Self::free].
    pub fn stick(&self, line: I2cLine, is_freed_by_clock: bool) {
        self.held().stuck = Some(Stuck { line, is_freed_by_clock });
    }

    /// Lets go of the line [Self::stick] holds.
    pub fn free(&self) {
        self.held().stuck = None;
    }

    /// Whether it can send: a bus that starts off was turned on.
    pub fn is_on(&self) -> bool {
        self.held().switched.as_ref().is_none_or(|switched| switched.config.is_some())
    }

    /// What was asked of it, oldest first, refused or not: at most [STEPS_MAX].
    pub fn steps(&self) -> Vec<I2cStep> {
        self.held().steps.clone()
    }

    fn held(&self) -> MutexGuard<'_, Bus> {
        crate::locked(&self.bus)
    }
}

impl Bus {
    /// Remembers `step`.
    fn asked(&mut self, step: I2cStep) {
        if self.steps.len() == STEPS_MAX {
            self.steps.remove(0);
        }
        self.steps.push(step);
    }

    /// Remembers `step` and refuses it on a bus that cannot send: one that is off, or one with a line held low.
    fn ready(&mut self, step: I2cStep) -> Result<(), CallError<I2cError>> {
        self.asked(step);
        if self.switched.as_ref().is_some_and(|switched| switched.config.is_none()) {
            return Err(is_off());
        }
        let lines = self.lines();
        if lines.is_scl_high && lines.is_sda_high {
            return Ok(());
        }
        Err(CallError::Api(I2cError::BusStuck { scl_low: !lines.is_scl_high, sda_low: !lines.is_sda_high }))
    }

    /// The levels of the lines. Both read low while the bus is off, which says nothing about them.
    fn lines(&self) -> I2cLinesState {
        let is_on = self.switched.as_ref().is_none_or(|switched| switched.config.is_some());
        let is_low = |line| self.stuck.is_some_and(|stuck| stuck.line == line);
        I2cLinesState {
            is_scl_high: is_on && !is_low(I2cLine::Scl),
            is_sda_high: is_on && !is_low(I2cLine::Sda),
            scl: None,
            sda: None,
        }
    }

    /// Turns it on or off as `config` says; the settings then in force.
    fn configure(&mut self, config: I2cConfig) -> Result<I2cConfig, CallError<I2cError>> {
        let I2cMode::Master { speed, monitor, stretch_timeout } = config.mode else {
            self.asked(I2cStep::Off);
            if config.mode != I2cMode::Disabled {
                return Err(common(CommonErrorOwned::Unsupported));
            }
            if let Some(switched) = &mut self.switched {
                switched.config = None;
            }
            return Ok(config);
        };
        self.asked(I2cStep::On);
        if monitor {
            return Err(common(CommonErrorOwned::Unsupported));
        }
        if speed < Hertz::base(SPEEDS.0) || speed > Hertz::base(SPEEDS.1) {
            return Err(common(CommonErrorOwned::InvalidArgument { arg: Index::new(0), reason: named("10 to 400 kHz") }));
        }
        let level = self.switched.as_ref().map(|switched| Volt::milli(switched.level));
        let in_force = I2cConfig {
            mode: I2cMode::Master {
                speed,
                monitor: false,
                stretch_timeout: Some(stretch_timeout.unwrap_or(Second::milli(STRETCH_PRESET))),
            },
            io_level: level,
        };
        if let Some(switched) = &mut self.switched {
            if switched.level == 0 {
                return Err(common(CommonErrorOwned::NoPower { rail: named("VIO") }));
            }
            if switched.is_held {
                return Err(common(CommonErrorOwned::InUse { by: named("uart[0]") }));
            }
            switched.config = Some(in_force);
        }
        Ok(in_force)
    }

    /// Switches its own pull-ups, which need the level.
    fn pull_up(&mut self, is_on: bool) -> Result<(), CallError<I2cError>> {
        self.asked(I2cStep::Pullups(is_on));
        if is_on && self.switched.as_ref().is_some_and(|switched| switched.level == 0) {
            return Err(common(CommonErrorOwned::NoPower { rail: named("VIO") }));
        }
        self.is_unpulled = !is_on;
        Ok(())
    }

    /// The chip at `addr`; an address without one is not acknowledged.
    fn chip(&mut self, addr: I2cAddress, op: u8) -> Result<&mut Chip, I2cError> {
        let nack = I2cError::Nack { op: Index::new(op), at: Some(Index::new(0)) };
        let addr = match addr {
            I2cAddress::Seven(addr) => (SEVEN, addr.value().into()),
            I2cAddress::Ten(addr) => (TEN, addr.value()),
        };
        self.chips.get_mut(&addr).ok_or(nack)
    }

    /// Writes `data` to the chip at `addr`.
    fn write(&mut self, addr: I2cAddress, op: u8, data: &[u8]) -> Result<(), I2cError> {
        let chip = self.chip(addr, op)?;
        let Some((&first, rest)) = data.split_first() else { return Ok(()) };
        chip.pointer = usize::from(first);
        for (offset, byte) in rest.iter().enumerate() {
            if let Some(register) = chip.registers.get_mut(chip.pointer + offset) {
                *register = *byte;
            }
        }
        Ok(())
    }

    /// Reads `len` bytes from the chip at `addr`.
    fn read(&mut self, addr: I2cAddress, op: u8, len: Bytes<u16>) -> Result<Vec<u8>, I2cError> {
        let chip = self.chip(addr, op)?;
        let at = chip.pointer;
        Ok((0..usize::from(len.get()))
            .map(|offset| chip.registers.get(at + offset).copied().unwrap_or(0xFF))
            .collect())
    }

    /// The time a transfer of `bytes` bytes and `addresses` address bytes takes, from where the bus's time stands.
    fn transfer(&mut self, bytes: usize, addresses: usize) -> I2cTransactionTimeRange {
        let start = self.now;
        let sent = u64::try_from(bytes + addresses).expect("a transfer moves at most a few hundred bytes");
        self.now = Micros::new(self.now.get() + BYTE_TIME.get() * sent);
        I2cTransactionTimeRange { start: device_time(start), end: device_time(self.now) }
    }
}

/// `since_start` as the device's time.
fn device_time(since_start: Micros<u64>) -> Second {
    Second::micro(since_start.get())
}

/// The refusal `why`, one that any device may answer.
fn common(why: RawCommonErrorOwned) -> CallError<I2cError> {
    CallError::Common(why.into())
}

/// The word `text` a refusal names its reason by.
fn named(text: &str) -> DetailOwned<RawDetailOwned> {
    DetailOwned::Text(MaxLen::new(text.to_owned()).expect("a short word"))
}

/// The refusal of a call that needs the bus turned on.
fn is_off() -> CallError<I2cError> {
    common(CommonErrorOwned::WrongState { reason: named("the bus is off") })
}

fn unsupported() -> Error {
    ErrorKind::Unimplemented.into()
}

impl I2cLocal for &FakeI2c {
    async fn i2c_capabilities(&self, _cx: &CallContext) -> Result<I2cCapabilitiesOwned, Error> {
        let speeds = vec![Hertz::base(100_000_u32), Hertz::base(400_000_u32)];
        Ok(I2cCapabilitiesOwned {
            driver_name: MaxLen::new("fake".to_owned()).expect("short"),
            master_supported: true,
            monitor_supported: false,
            io_levels: MaxLen::default(),
            io_level_min: None,
            io_level_max: None,
            pullups: true,
            min_freq: Hertz::base(SPEEDS.0),
            max_freq: Hertz::base(SPEEDS.1),
            speeds: MaxLen::new(speeds).expect("two"),
            stretch_timeout: Some(I2cTimeRange { min: Second::milli(1_u32), max: Second::milli(1_000_u32) }),
            max_write_len: Bytes::<u16, _>::bounded(512),
            max_read_len: Bytes::<u16, _>::bounded(512),
            max_write_read_len: Bytes::<u8, _>::bounded(64),
            max_ops: Count::<_, u8, _>::bounded(16),
            ten_bit_addresses: self.held().chips.keys().any(|(bits, _)| *bits == TEN),
            zero_length_write: false,
            bus_recovery: true,
        })
    }

    async fn i2c_configure(&self, _cx: &CallContext, config: I2cConfig) -> Result<I2cConfig, CallError<I2cError>> {
        self.held().configure(config)
    }

    async fn i2c_write(
        &self,
        _cx: &CallContext,
        addr: I2cAddress,
        data: MaxLen<Vec<u8>, 512>,
        _delay_after: Option<Second>,
    ) -> Result<I2cTransactionTimeRange, CallError<I2cError>> {
        let mut bus = self.held();
        bus.ready(I2cStep::Transfer(addr))?;
        bus.write(addr, 0, &data).map_err(CallError::Api)?;
        Ok(bus.transfer(data.len(), 1))
    }

    async fn i2c_read(
        &self,
        _cx: &CallContext,
        addr: I2cAddress,
        kind: I2cReadKindOwned,
        len: Bytes<u16>,
        _delay_after: Option<Second>,
    ) -> Result<I2cReadEnvelopeOwned, CallError<I2cError>> {
        let mut bus = self.held();
        bus.ready(I2cStep::Transfer(addr))?;
        let (op, written, addresses) = match &kind {
            I2cReadKindOwned::Plain => (0, 0, 1),
            I2cReadKindOwned::RepeatedStart { write } => {
                bus.write(addr, 0, write).map_err(CallError::Api)?;
                (1, write.len(), 2)
            }
            I2cReadKindOwned::Unknown(_) => return Err(CallError::Api(I2cError::Bus)),
        };
        let data = bus.read(addr, op, len).map_err(CallError::Api)?;
        let duration = bus.transfer(written + data.len(), addresses);
        let data = MaxLen::new(data).map_err(|_too_long| CallError::Api(I2cError::BufferTooBig))?;
        Ok(I2cReadEnvelopeOwned { duration, data })
    }

    async fn i2c_scan(&self, _cx: &CallContext) -> Result<MaxLen<Vec<I2cAddress>, MAX_SCAN>, CallError<I2cError>> {
        let mut bus = self.held();
        bus.ready(I2cStep::Scan)?;
        // a scan asks the addresses that usual chips have, as the firmware does
        let usual = bus.chips.keys().filter(|(bits, addr)| *bits == SEVEN && SCANNED.contains(addr));
        let found = usual.filter_map(|(_, addr)| I2cAddress::seven(u8::try_from(*addr).ok()?)).collect();
        Ok(MaxLen::new(found).expect("a fake bus holds at most CHIPS_MAX chips"))
    }

    async fn i2c_transaction(
        &self,
        _cx: &CallContext,
        addr: I2cAddress,
        ops: MaxLen<Vec<I2cOpOwned>, 16>,
    ) -> Result<I2cTransactionResultOwned, CallError<I2cError>> {
        let mut bus = self.held();
        bus.ready(I2cStep::Transfer(addr))?;
        let mut read = Vec::new();
        let mut moved = 0;
        for (op, step) in (0u8..).zip(ops.iter()) {
            match step {
                I2cOpOwned::Write(data) => {
                    bus.write(addr, op, data).map_err(CallError::Api)?;
                    moved += data.len();
                }
                I2cOpOwned::Read(len) => {
                    let data = bus.read(addr, op, *len).map_err(CallError::Api)?;
                    moved += data.len();
                    read.extend(data);
                }
                I2cOpOwned::Unknown(_) => return Err(CallError::Api(I2cError::Bus)),
            }
        }
        let duration = bus.transfer(moved, ops.len());
        let read = MaxLen::new(read).map_err(|_too_long| CallError::Api(I2cError::BufferTooBig))?;
        Ok(I2cTransactionResultOwned { duration, read })
    }

    async fn i2c_lines_state(&self, _cx: &CallContext) -> Result<I2cLinesState, Error> {
        Ok(self.held().lines())
    }

    async fn i2c_wiggle_clock(&self, _cx: &CallContext, _count: Count<Cycle, u8>) -> Result<I2cLinesState, CallError<I2cError>> {
        let mut bus = self.held();
        bus.asked(I2cStep::Free);
        if bus.switched.as_ref().is_some_and(|switched| switched.config.is_none()) {
            return Err(is_off());
        }
        bus.stuck = bus.stuck.filter(|stuck| !stuck.is_freed_by_clock);
        Ok(bus.lines())
    }

    async fn i2c_set_pullups(&self, _cx: &CallContext, enabled: bool) -> Result<(), CallError<I2cError>> {
        self.held().pull_up(enabled)
    }

    async fn i2c_pullups(&self, _cx: &CallContext) -> Result<bool, Error> {
        Ok(!self.held().is_unpulled)
    }

    async fn slave_capabilities(&self, _cx: &CallContext) -> Result<I2cSlaveCapabilities, Error> {
        Err(unsupported())
    }

    async fn slave_events(
        &self,
        _cx: &CallContext,
        _config: I2cSlaveConfig,
    ) -> Result<Result<((), ItemStream<Positioned<I2cSlaveEventOwned>>), I2cError>, Error> {
        Err(unsupported())
    }

    async fn slave_events_resume(&self, _cx: &CallContext, _cursor: Cursor) -> Result<ItemStream<Positioned<I2cSlaveEventOwned>>, Error> {
        Err(unsupported())
    }

    async fn slave_map_write(
        &self,
        _cx: &CallContext,
        _offset: Index<Byte, u32>,
        _data: MaxLen<Vec<u8>, 512>,
    ) -> Result<(), CallError<I2cError>> {
        Err(unsupported().into())
    }

    async fn slave_map_read(
        &self,
        _cx: &CallContext,
        _offset: Index<Byte, u32>,
        _len: Bytes<u16>,
    ) -> Result<MaxLen<Vec<u8>, 512>, CallError<I2cError>> {
        Err(unsupported().into())
    }

    async fn slave_answers(&self, _cx: &CallContext, _items: ItemSource<TailBytesOwned>) -> Result<(), Error> {
        Err(unsupported())
    }

    async fn slave_clear_answers(&self, _cx: &CallContext) -> Result<Count<Item, u32>, Error> {
        Err(unsupported())
    }
}
