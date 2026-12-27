//! A register read on a timer: when each read is due, which came late and are skipped, and what a read's answer is as a
//! value of the lane (I2C-6). `sw_recording`'s `registers.rs` drives it and gives it the time; nothing here waits, reads
//! a clock or reaches a bus.
//!
//! A value on the lane is a whole number of millionths of its [LaneUnit], as the channels of a converter are recorded. A
//! [TimedRegister] keeps the form its register had when the timer started, so a map that changes meanwhile changes no
//! lane.

use crate::call::Reply;
use crate::control::{BusAnswer, BusRequest};
use sw_items::i2c::{I2cCallOwned, I2cOutcomeOwned, I2cPartOwned};
use sw_library_api::{I2cTransactionKindOwned, I2cTransactionOwned};
use sw_regmap::{ChipMap, ChipRegister, ChipScale, ChipValue};
use ww_api::prelude::*;
use ww_i2c::I2cAddress;
use ww_si::units::Item;
use ww_si::{Bytes, Count, Millis, Nanos};

/// The time between two tries on a bus that is off: a try leaves an item on the bus's lane each time.
pub const OFF_AGAIN: Millis<u32> = Millis::new(1_000);

/// Millionths of a unit in one of it.
const MILLIONTHS: i128 = 1_000_000;

/// 0 °C in millionths of a kelvin.
const ICE_POINT: i128 = 273_150_000;

/// The bit that tells the number of a register's lane from that of a converter's channel, which has a byte.
const REGISTER_LANE: u32 = 1 << 31;

/// Milliseconds in an hour.
const HOUR: Millis<u64> = Millis::new(3_600_000);

/// When the reads of a timer are due: on a grid from its first read, which is due at once.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Schedule {
    every: Millis<u32>,
    /// When the next read is due; `None` before the first.
    due: Option<Nanos<i64>>,
}

impl Schedule {
    /// A read every `every`, the first at once.
    pub const fn new(every: Millis<u32>) -> Self {
        Self { every, due: None }
    }

    /// The time between two reads.
    pub const fn every(&self) -> Millis<u32> {
        self.every
    }

    /// When the next read is due; `None` for one that is due at once.
    pub const fn due(&self) -> Option<Nanos<i64>> {
        self.due
    }

    /// Reads every `every` from `now` on: a shorter time does not wait for the end of a longer one. The first read stays
    /// due at once.
    pub fn change(&mut self, every: Millis<u32>, now: Nanos<i64>) {
        if self.every != every {
            *self = Self { every, due: self.due.map(|_| after(now, every)) };
        }
    }

    /// Takes the read that is due, at `now`; how many reads after it are over already and skipped, so a slow bus gets no
    /// burst to catch up.
    pub fn take(&mut self, now: Nanos<i64>) -> Count<Item, u64> {
        let due = self.due.unwrap_or(now);
        let late = now.get().saturating_sub(due.get()).max(0);
        let period = nanos(self.every).get();
        let skipped = late.checked_div(period).unwrap_or(0);
        let next = period.saturating_mul(skipped.saturating_add(1));
        self.due = Some(Nanos::new(due.get().saturating_add(next)));
        Count::new(skipped.unsigned_abs())
    }

    /// Puts the next read off, as the bus was off at `now`: at least [OFF_AGAIN] from then.
    pub fn put_off(&mut self, now: Nanos<i64>) {
        let again = after(now, OFF_AGAIN);
        self.due = Some(self.due.map_or(again, |due| Nanos::new(due.get().max(again.get()))));
    }
}

fn nanos(every: Millis<u32>) -> Nanos<i64> {
    every.convert().expect("u32 milliseconds fit in i64 nanoseconds")
}

fn after(now: Nanos<i64>, every: Millis<u32>) -> Nanos<i64> {
    Nanos::new(now.get().saturating_add(nanos(every).get()))
}

/// What a lane counts in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LaneUnit {
    /// Volts.
    Volt,
    /// Amperes.
    Ampere,
    /// Kelvins.
    Kelvin,
    /// A number without a unit: its lane names the register's own unit.
    Plain,
}

/// How the unit of a map stands on a lane.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct OnLane {
    unit: LaneUnit,
    /// Millionths of [Self::unit] in one of the map's unit.
    one: i128,
    /// Millionths of [Self::unit] at 0 of the map's unit.
    zero: i128,
}

impl OnLane {
    /// How `unit`, as a map writes it, stands on a lane.
    fn of(unit: &str) -> Self {
        let (unit, one, zero) = match unit {
            "V" => (LaneUnit::Volt, MILLIONTHS, 0),
            "mV" => (LaneUnit::Volt, 1_000, 0),
            "µV" | "uV" => (LaneUnit::Volt, 1, 0),
            "A" => (LaneUnit::Ampere, MILLIONTHS, 0),
            "mA" => (LaneUnit::Ampere, 1_000, 0),
            "µA" | "uA" => (LaneUnit::Ampere, 1, 0),
            "K" => (LaneUnit::Kelvin, MILLIONTHS, 0),
            "°C" => (LaneUnit::Kelvin, MILLIONTHS, ICE_POINT),
            _ => (LaneUnit::Plain, MILLIONTHS, 0),
        };
        Self { unit, one, zero }
    }
}

/// The unit the map gives `register`; empty for one without, and for bits.
pub fn unit_of(register: &ChipRegister) -> &str {
    match &register.value {
        ChipValue::Number(scale) => &scale.unit,
        ChipValue::Bits(_) => "",
    }
}

/// `value` of the lane of `register`, in the lane's own unit, as a number in the unit the map gives the register: a
/// lane in kelvins is a register in degrees Celsius.
pub fn in_unit_of(register: &ChipRegister, value: f64) -> f64 {
    let on_lane = OnLane::of(unit_of(register));
    // both are far below 2^53, where every whole number is exact
    (value * MILLIONTHS as f64 - on_lane.zero as f64) / on_lane.one as f64
}

/// The path of the source that the timer of `register` of the chip at `address` on `bus` records:
/// "i2c\[0\].0x08.Cell 1 Voltage". A unit that no lane counts in stands behind the name.
pub fn source_path(bus: &str, address: u8, register: &ChipRegister) -> String {
    let unit = unit_of(register);
    let told = if OnLane::of(unit).unit == LaneUnit::Plain && !unit.is_empty() {
        format!(" ({unit})")
    } else {
        String::new()
    };
    format!("{bus}.0x{:02X}.{}{told}", address, register.name)
}

/// The number of the lane of the register at `register` of the chip at the 7-bit `address` on `bus`, the same each time the timer
/// starts. A converter's channels have the numbers below 256, so none is a register's.
pub fn lane_number(bus: &str, address: u8, register: u16) -> u32 {
    // each step is one to one in the low byte, so buses that differ in one digit of their path never share it
    let bus = bus.bytes().fold(0_u8, |hash, byte| (hash ^ byte).wrapping_mul(0x93));
    REGISTER_LANE | (u32::from(bus) << 23) | (u32::from(address & 0x7f) << 16) | u32::from(register)
}

/// What a read gave the lane.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reading {
    /// A value, in millionths of the lane's unit.
    Value(i64),
    /// No value: the chip did not acknowledge, the bus failed, or what came is no value of the register.
    Gap,
}

/// A register in the form it had when its timer started.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimedRegister {
    /// The 7-bit address of its chip, as a number and as the bus takes it.
    address: u8,
    chip: I2cAddress,
    register: ChipRegister,
    /// The bytes that name it on the bus.
    pointer: Vec<u8>,
}

impl TimedRegister {
    /// `register` of `map`, in the chip at `address`; `None` for an address of more than 7 bits.
    pub fn new(map: &ChipMap, register: &ChipRegister, address: u8) -> Option<Self> {
        let chip = I2cAddress::seven(address)?;
        Some(Self {
            address,
            chip,
            register: register.clone(),
            pointer: map.pointer(register),
        })
    }

    /// The register as it was then.
    pub const fn register(&self) -> &ChipRegister {
        &self.register
    }

    /// What its lane counts in.
    pub fn unit(&self) -> LaneUnit {
        OnLane::of(unit_of(&self.register)).unit
    }

    /// [source_path] on `bus`.
    pub fn source_path(&self, bus: &str) -> String {
        source_path(bus, self.address, &self.register)
    }

    /// [lane_number] on `bus`.
    pub fn lane_number(&self, bus: &str) -> u32 {
        lane_number(bus, self.address, self.register.address)
    }

    /// The transaction that reads it.
    ///
    /// # Panics
    ///
    /// Never: a register is named by two bytes at most.
    pub fn request(&self) -> BusRequest {
        BusRequest::Send(I2cTransactionOwned {
            name: MaxLen::default(),
            addr: self.chip,
            kind: I2cTransactionKindOwned::WriteRead {
                write: MaxLen::new(self.pointer.clone()).expect("two bytes at most"),
                len: Bytes::new(self.register.width.bits() / 8),
            },
        })
    }

    /// What `answer` to [Self::request] gives the lane.
    pub fn reading(&self, answer: &BusAnswer) -> Reading {
        let BusAnswer::Reply(Reply::Done(data)) = answer else {
            return Reading::Gap;
        };
        self.register
            .from_bus(data)
            .and_then(|raw| self.millionths(raw))
            .map_or(Reading::Gap, Reading::Value)
    }

    /// `raw` in millionths of the lane's unit; `None` past the range of the lane.
    fn millionths(&self, raw: u32) -> Option<i64> {
        let ChipValue::Number(scale) = &self.register.value else {
            return i64::try_from(i128::from(raw) * MILLIONTHS).ok();
        };
        let ChipScale { signed, decimals, unit, .. } = scale;
        let on_lane = OnLane::of(unit);
        let scaled = i128::from(scale.scaled(self.register.number(raw, *signed)));
        let parts = 10_i128.checked_pow(u32::from(*decimals))?;
        let value = scaled.checked_mul(on_lane.one)?.checked_div(parts)?.checked_add(on_lane.zero)?;
        i64::try_from(value).ok()
    }

    /// About how many bytes an hour of reads takes in the project, one every `every`: each leaves its transaction on the
    /// bus's lane and its value with its time on a lane of its own.
    pub fn size_per_hour(&self, every: Millis<u32>) -> Bytes<u64> {
        let reads = HOUR.get() / u64::from(every.get().max(1));
        Bytes::new(reads.saturating_mul(self.size_of_read()))
    }

    /// The bytes one read leaves.
    fn size_of_read(&self) -> u64 {
        let zero = Nanos::new(0);
        let read = I2cPartOwned::Read {
            len: Bytes::new(self.register.width.bits() / 8),
            data: MaxLen::new(vec![0; self.register.width.bytes()]).unwrap_or_default(),
        };
        let written = I2cPartOwned::Write { data: MaxLen::new(self.pointer.clone()).unwrap_or_default() };
        let call = I2cCallOwned {
            start: zero,
            end: zero,
            addr: self.chip,
            parts: MaxLen::new(vec![written, read]).unwrap_or_default(),
            outcome: I2cOutcomeOwned::Done,
        };
        // a call of two short parts always serializes; one that did not would leave no item either
        let transaction = call.to_ww_bytes_owned().map_or(0, |bytes| bytes.len() as u64);
        let value_and_time = (size_of::<i64>() + size_of::<i64>()) as u64;
        transaction + value_and_time
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_regmap::{Access, ByteOrder, MAPS, RegisterWidth};

    const MILLI: i64 = 1_000_000;

    fn at(millis: i64) -> Nanos<i64> {
        Nanos::new(millis * MILLI)
    }

    const CHIP: u8 = 0x08;

    fn number(unit: &'static str, decimals: u8, signed: bool) -> ChipRegister {
        ChipRegister {
            name: "Value".into(),
            address: 0x14,
            width: RegisterWidth::Two,
            order: ByteOrder::HighFirst,
            access: Access::Read,
            description: "".into(),
            value: ChipValue::Number(ChipScale {
                signed,
                times: 1,
                divide: 1,
                plus: 0,
                decimals,
                unit: unit.into(),
            }),
        }
    }

    fn timed(register: &ChipRegister) -> TimedRegister {
        TimedRegister::new(&ChipMap::from(MAPS[0]), register, CHIP).expect("7-bit")
    }

    fn read(register: &ChipRegister, data: &[u8]) -> Reading {
        timed(register).reading(&BusAnswer::Reply(Reply::Done(data.to_vec())))
    }

    #[test]
    fn a_late_read_skips_the_ones_it_missed_and_counts_them() {
        let mut schedule = Schedule::new(Millis::new(100));
        assert_eq!(schedule.due(), None, "the first at once");
        assert_eq!(schedule.take(at(1_000)), Count::new(0));
        assert_eq!(schedule.due(), Some(at(1_100)));
        assert_eq!(schedule.take(at(1_140)), Count::new(0), "a little late");
        assert_eq!(schedule.due(), Some(at(1_200)), "the grid stays");
        assert_eq!(schedule.take(at(1_550)), Count::new(3), "1300, 1400 and 1500 are over");
        assert_eq!(schedule.due(), Some(at(1_600)), "no burst to catch up");
    }

    #[test]
    fn another_time_holds_from_now_on() {
        let mut schedule = Schedule::new(Millis::new(3_600_000));
        schedule.take(at(0));
        schedule.change(Millis::new(100), at(5_000));
        assert_eq!(schedule.due(), Some(at(5_100)), "not after the hour");
        schedule.change(Millis::new(100), at(5_050));
        assert_eq!(schedule.due(), Some(at(5_100)), "the same time changes nothing");
        let mut new = Schedule::new(Millis::new(100));
        new.change(Millis::new(200), at(0));
        assert_eq!(new.due(), None, "another time does not put the first read off");
    }

    #[test]
    fn a_bus_that_is_off_is_tried_once_a_second() {
        let mut fast = Schedule::new(Millis::new(10));
        fast.take(at(0));
        fast.put_off(at(1));
        assert_eq!(fast.due(), Some(at(1_001)));
        let mut slow = Schedule::new(Millis::new(10_000));
        slow.take(at(0));
        slow.put_off(at(1));
        assert_eq!(slow.due(), Some(at(10_000)), "never sooner than its own time");
    }

    #[test]
    fn a_value_is_in_millionths_of_the_unit_of_its_lane() {
        assert_eq!(read(&number("V", 3, false), &[0x0e, 0x74]), Reading::Value(3_700_000));
        assert_eq!(read(&number("mV", 0, true), &[0xff, 0xff]), Reading::Value(-1_000));
        assert_eq!(read(&number("mA", 1, false), &[0, 15]), Reading::Value(1_500));
        assert_eq!(read(&number("°C", 1, false), &[0, 250]), Reading::Value(298_150_000), "a lane counts in kelvins");
        assert_eq!(read(&number("W", 0, false), &[0, 2]), Reading::Value(2_000_000));
    }

    #[test]
    fn a_value_of_the_lane_reads_back_in_the_unit_of_the_register() {
        let back = |unit, value| in_unit_of(&number(unit, 0, false), value);
        assert!((back("°C", 298.15) - 25.0).abs() < 1e-6);
        assert!((back("mV", 3.7) - 3_700.0).abs() < 1e-6);
        assert!((back("W", 2.0) - 2.0).abs() < 1e-6);
    }

    #[test]
    fn a_nack_a_failure_and_a_short_answer_are_gaps() {
        let register = number("V", 3, false);
        let gap = |reply| timed(&register).reading(&BusAnswer::Reply(reply));
        assert_eq!(gap(Reply::Nack { part: 0, byte: Some(0) }), Reading::Gap);
        assert_eq!(gap(Reply::Failed("the bus is stuck".to_owned())), Reading::Gap);
        assert_eq!(gap(Reply::Done(vec![0x0e])), Reading::Gap);
        assert_eq!(timed(&register).reading(&BusAnswer::Switched), Reading::Gap, "no answer of a read");
    }

    #[test]
    fn a_read_names_the_register_then_reads_as_many_bytes_as_it_has() {
        let map = ChipMap::from(MAPS[0]);
        let cell = map.named("Cell 1 Voltage").expect("a register of the map");
        let BusRequest::Send(sent) = TimedRegister::new(&map, cell, CHIP).expect("7-bit").request() else {
            panic!("a transaction")
        };
        assert_eq!(Some(sent.addr), I2cAddress::seven(CHIP));
        let I2cTransactionKindOwned::WriteRead { write, len } = sent.kind else {
            panic!("a write-read")
        };
        assert_eq!((write.as_slice(), len), (&[0x14][..], Bytes::new(2)));
    }

    #[test]
    fn a_source_is_named_by_its_bus_chip_and_register() {
        let path = |unit| source_path("i2c[0]", CHIP, &number(unit, 0, false));
        assert_eq!(path("V"), "i2c[0].0x08.Value");
        assert_eq!(path("W"), "i2c[0].0x08.Value (W)", "no lane counts in watts");
    }

    #[test]
    fn each_register_has_a_lane_of_its_own() {
        let numbers = [
            lane_number("i2c[0]", CHIP, 0x14),
            lane_number("i2c[1]", CHIP, 0x14),
            lane_number("i2c[0]", 0x09, 0x14),
            lane_number("i2c[0]", CHIP, 0x16),
        ];
        for (nth, number) in numbers.iter().enumerate() {
            assert!(*number > u32::from(u8::MAX), "no channel of a converter");
            assert!(!numbers[..nth].contains(number), "{number:#x} twice");
        }
    }

    #[test]
    fn a_shorter_time_takes_more_room() {
        let timed = timed(&number("V", 3, false));
        let [fast, slow] = [100, 1_000].map(|every| timed.size_per_hour(Millis::new(every)).get());
        assert_eq!(fast, slow * 10);
        assert!(slow >= 3_600 * 16, "each read leaves a value and its time at least");
    }
}
