//! Device commands: list, label, identify, connect; each device's own API is mounted under its role.

#![no_std]

/// The contract's version: raised with every change of its schema snapshot (`schema/v{VERSION}.json`).
pub const VERSION: u32 = 1;
