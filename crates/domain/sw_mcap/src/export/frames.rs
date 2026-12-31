//! CAN frames with a channel for each bus, and levels with one for each signal.

use super::name::unique;
use super::schema::{self, FieldDef, Holds};
use super::time::LogTimes;
use super::{ChannelDef, File};
use crate::wire::{Value, put};
use eventfull_export_module::api::{CanFramesOwned, Level, LevelsOwned};
use eventfull_export_module::{Result, bad_block};
use std::collections::{BTreeMap, BTreeSet};

/// The fields of `scopewright.CanFrame`, in the order of their numbers.
const FRAME_FIELDS: [(&str, Holds); 9] = [
    ("id", Holds::Uint32),
    ("is_extended", Holds::Bool),
    ("is_remote", Holds::Bool),
    ("is_fd", Holds::Bool),
    ("bit_rate_switch", Holds::Bool),
    ("error_state", Holds::Bool),
    ("is_sent", Holds::Bool),
    ("length", Holds::Uint32),
    ("data", Holds::Bytes),
];
/// The levels of `scopewright.Level`.
const LEVELS: [(&str, i64); 3] = [("LOW", 0), ("HIGH", 1), ("NOT_RECORDED", -1)];

/// Adds a channel for each of `parts`, whose messages are of `schema`, and gives their numbers.
fn channels(parts: &[String], schema: u16, file: &mut File) -> Result<Vec<u16>> {
    let mut taken = BTreeSet::new();
    let topic = file.topic.clone();
    let mut channels = Vec::new();
    for part in parts {
        let name = if part.trim().is_empty() { topic.clone() } else { part.clone() };
        let topic = unique(name, &mut taken);
        channels.push(file.channel(ChannelDef { topic: &topic, schema, metadata: BTreeMap::new() })?);
    }
    Ok(channels)
}

/// The channel of the part at `place`.
fn channel_of(channels: &[u16], place: u16) -> Result<u16> {
    channels
        .get(usize::from(place))
        .copied()
        .ok_or_else(|| bad_block("A row names a part that the track does not have."))
}

/// CAN frames being written.
#[derive(Debug)]
pub(super) struct Frames {
    buses: Vec<String>,
    channels: Vec<u16>,
    pub(super) times: LogTimes,
}

impl Frames {
    pub(super) fn of(buses: &[String], times: LogTimes) -> Self {
        Self { buses: buses.to_vec(), channels: Vec::new(), times }
    }

    pub(super) fn begin(&mut self, file: &mut File) -> Result<()> {
        let fields: Vec<_> = (1..)
            .zip(FRAME_FIELDS)
            .map(|(number, (name, holds))| FieldDef::plain(name, number, holds))
            .collect();
        let schema = file.schema(&schema::own("CanFrame", &fields, None))?;
        self.channels = channels(&self.buses, schema, file)?;
        Ok(())
    }

    pub(super) fn block(&mut self, block: &CanFramesOwned, file: &mut File) -> Result<()> {
        let short = || bad_block("The lists of a block of frames differ in length.");
        let mut from = 0;
        let heads = block.ticks.iter().zip(&block.buses).zip(&block.ids);
        let tails = block.flags.iter().zip(&block.lens).zip(&block.ends);
        for (((tick, bus), id), ((flags, length), end)) in heads.zip(tails) {
            let end = *end as usize;
            let bytes = block.bytes.get(from..end).ok_or_else(short)?;
            from = end;
            let mut data = Vec::new();
            put(&mut data, 1, Value::Varint((*id).into()));
            let kinds = [
                flags.extended,
                flags.remote,
                flags.fd,
                flags.rate_switch,
                flags.error_state,
                flags.sent,
            ];
            for (number, flag) in (2..).zip(kinds) {
                put(&mut data, number, Value::Varint(flag.into()));
            }
            put(&mut data, 8, Value::Varint((*length).into()));
            put(&mut data, 9, Value::Bytes(bytes));
            let at = self.times.at(*tick);
            file.message(channel_of(&self.channels, *bus)?, at, &data)?;
        }
        Ok(())
    }
}

/// Levels being written.
#[derive(Debug)]
pub(super) struct Levels {
    signals: Vec<String>,
    channels: Vec<u16>,
    pub(super) times: LogTimes,
}

impl Levels {
    pub(super) fn of(signals: &[String], times: LogTimes) -> Self {
        Self { signals: signals.to_vec(), channels: Vec::new(), times }
    }

    pub(super) fn begin(&mut self, file: &mut File) -> Result<()> {
        let field = FieldDef {
            name: "level",
            number: 1,
            holds: Holds::Enum,
            type_name: ".scopewright.Level.State",
        };
        let schema = file.schema(&schema::own("Level", &[field], Some(("State", LEVELS.as_slice()))))?;
        self.channels = channels(&self.signals, schema, file)?;
        Ok(())
    }

    pub(super) fn block(&mut self, block: &LevelsOwned, file: &mut File) -> Result<()> {
        for ((tick, signal), level) in block.ticks.iter().zip(&block.signals).zip(&block.levels) {
            let level: i64 = match level {
                Level::Low => 0,
                Level::High => 1,
                Level::NotRecorded | Level::Unknown(_) => -1,
            };
            let mut data = Vec::new();
            put(&mut data, 1, Value::Varint(level as u64));
            let at = self.times.at(*tick);
            file.message(channel_of(&self.channels, *signal)?, at, &data)?;
        }
        Ok(())
    }
}
