//! The fake's I2C buses: register chips a test puts on them, served as `ww_i2c::I2c`.
//!
//! A chip is a register file with a pointer, as most sensors and EEPROMs are: a write sets the pointer from its first
//! byte and stores the rest from there, a read returns the registers from the pointer on, past the end `0xFF`. The bus
//! keeps its own time, at 100 kHz: each transfer starts where the last one ended.

use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error, ErrorKind, ItemSource, ItemStream};
use wire_weaver::shrink_wrap::MaxLen;
use wire_weaver::shrink_wrap::tail_bytes::TailBytesOwned;
use wire_weaver::stream::{Cursor, Positioned};
use ww_i2c::{
    Byte, Bytes, Count, Cycle, I2cAddress, I2cCapabilitiesOwned, I2cConfig, I2cError, I2cLinesState, I2cLocal, I2cOpOwned,
    I2cReadEnvelopeOwned, I2cReadKindOwned, I2cSlaveCapabilities, I2cSlaveConfig, I2cSlaveEventOwned,
    I2cTransactionResultOwned, I2cTransactionTimeRange, Index, Item, MAX_SCAN, Second,
};

/// The I2C buses a fake has.
pub const I2CS: usize = 2;

/// Most chips on one bus, as many as a scan finds.
pub const CHIPS_MAX: usize = MAX_SCAN;

/// How long one byte takes on the bus, with its acknowledge bit, at 100 kHz.
const BYTE_TIME: Duration = Duration::from_micros(90);

/// A chip: its registers and where its pointer stands.
#[derive(Debug, Default)]
struct Chip {
    registers: Vec<u8>,
    pointer: usize,
}

/// The bus's chips by 7-bit address, and where its time stands.
#[derive(Debug, Default)]
struct Bus {
    chips: BTreeMap<u8, Chip>,
    /// Since the bus started.
    now: Duration,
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
        let mut bus = self.held();
        assert!(bus.chips.contains_key(&addr) || bus.chips.len() < CHIPS_MAX, "a fake bus holds at most {CHIPS_MAX} chips");
        bus.chips.insert(addr, Chip { registers: registers.to_vec(), pointer: 0 });
    }

    /// The registers of the chip at `addr`; `None` for no chip there.
    pub fn registers(&self, addr: u8) -> Option<Vec<u8>> {
        self.held().chips.get(&addr).map(|chip| chip.registers.clone())
    }

    /// The bus; a panic while another holder had it poisoned it, and this one panics too.
    fn held(&self) -> MutexGuard<'_, Bus> {
        self.bus.lock().expect("a panic while the bus was held poisoned it")
    }
}

impl Bus {
    /// The chip at `addr`; a 10-bit address or an empty one is not acknowledged.
    fn chip(&mut self, addr: I2cAddress, op: u8) -> Result<&mut Chip, I2cError> {
        let nack = I2cError::Nack { op: Index::new(op), at: Some(Index::new(0)) };
        let I2cAddress::Seven(addr) = addr else { return Err(nack) };
        self.chips.get_mut(&addr.value()).ok_or(nack)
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
        Ok((0..usize::from(len.get())).map(|offset| chip.registers.get(at + offset).copied().unwrap_or(0xFF)).collect())
    }

    /// The time a transfer of `bytes` bytes and `addresses` address bytes takes, from where the bus's time stands.
    fn transfer(&mut self, bytes: usize, addresses: usize) -> I2cTransactionTimeRange {
        let start = self.now;
        let sent = u32::try_from(bytes + addresses).expect("a transfer moves at most a few hundred bytes");
        self.now += BYTE_TIME * sent;
        I2cTransactionTimeRange { start: device_time(start), end: device_time(self.now) }
    }
}

/// `since_start` as the device's time.
fn device_time(since_start: Duration) -> Second {
    Second::micro(u64::try_from(since_start.as_micros()).expect("a fake bus runs far less than 500,000 years"))
}

fn unsupported() -> Error {
    ErrorKind::Unimplemented.into()
}

impl I2cLocal for &FakeI2c {
    async fn i2c_capabilities(&self, _cx: &CallContext) -> Result<I2cCapabilitiesOwned, Error> {
        Err(unsupported())
    }

    async fn i2c_configure(&self, _cx: &CallContext, _config: I2cConfig) -> Result<I2cConfig, CallError<I2cError>> {
        Err(unsupported().into())
    }

    async fn i2c_write(
        &self,
        _cx: &CallContext,
        addr: I2cAddress,
        data: MaxLen<Vec<u8>, 512>,
        _delay_after: Option<Second>,
    ) -> Result<I2cTransactionTimeRange, CallError<I2cError>> {
        let mut bus = self.held();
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
        let bus = self.held();
        let found = bus.chips.keys().filter_map(|&addr| I2cAddress::seven(addr)).collect();
        Ok(MaxLen::new(found).expect("a fake bus holds at most CHIPS_MAX chips"))
    }

    async fn i2c_transaction(
        &self,
        _cx: &CallContext,
        addr: I2cAddress,
        ops: MaxLen<Vec<I2cOpOwned>, 16>,
    ) -> Result<I2cTransactionResultOwned, CallError<I2cError>> {
        let mut bus = self.held();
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
        Ok(I2cLinesState { is_scl_high: true, is_sda_high: true, scl: None, sda: None })
    }

    async fn i2c_wiggle_clock(&self, _cx: &CallContext, _count: Count<Cycle, u8>) -> Result<I2cLinesState, CallError<I2cError>> {
        Err(unsupported().into())
    }

    async fn i2c_set_pullups(&self, _cx: &CallContext, _enabled: bool) -> Result<(), CallError<I2cError>> {
        Err(unsupported().into())
    }

    async fn i2c_pullups(&self, _cx: &CallContext) -> Result<bool, Error> {
        Ok(true)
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

    async fn slave_events_resume(
        &self,
        _cx: &CallContext,
        _cursor: Cursor,
    ) -> Result<ItemStream<Positioned<I2cSlaveEventOwned>>, Error> {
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
