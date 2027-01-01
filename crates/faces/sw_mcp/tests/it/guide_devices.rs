//! What the worked calls of the guide need besides the dongle: a CAN adapter whose bus carries frames, a logic analyzer
//! whose lines carry a UART, a battery monitor on the I2C bus, and the decoders that the app links in for them.

use crate::Bench;
use crate::guide::SENT_EVERY;
use std::sync::Arc;
use sw_fake_can_bus::FakeCanBus;
use sw_fake_logic::FakeProbe;
use sw_fake_supply::FakeSupply;
use ww_api::prelude::MaxLen;
use ww_can_bus::{CanId, FrameKind, FrameOwned};
use ww_si::Second;

inventory::submit!(sw_decode::LinkedFile(&sw_decode_dbc::DBC));
inventory::submit!(sw_decode::Linked(&sw_decode_uart_lines::DECODER));

/// The address of the battery monitor, which topic `buses` reads by its register map.
const MONITOR: u8 = 0x08;
/// Where its first cell's voltage lies: two bytes, the lower one first, in millivolts.
const CELL_AT: usize = 0x14;
/// The voltage of its first cell, in millivolts.
const CELL: u16 = 3_700;

/// The most frames the bus carries: a fake keeps all that a test feeds it, up to a limit.
const FRAMES_MAX: u32 = 4_000;

/// The text on the line of the analyzer, at 115200 baud.
const ON_THE_LINE: &[u8] = b"ready\n";
/// The samples a second the topic asks for.
const SAMPLE_RATE: usize = 1_000_000;
/// The bits a second of the line.
const BAUD: usize = 115_200;

/// Mounts the devices that `guide` names by their role; the chip is always there.
pub(crate) fn mounted(bench: &Bench, guide: &str) {
    let mut registers = vec![0; CELL_AT];
    registers.extend(CELL.to_le_bytes());
    bench.device.i2cs()[0].add_chip(MONITOR, &registers);
    if guide.contains("\"can0\"") {
        let adapter = Arc::new(FakeCanBus::new());
        bench.commands.mount("can0", adapter.clone()).expect("can0 is a role");
        tokio::spawn(async move { frames(&adapter).await });
    }
    if guide.contains("\"la0\"") {
        let probe = Arc::new(FakeProbe::new());
        probe.analyzer().set_signal(Second::milli(0_u32), signal());
        bench.commands.mount("la0", probe).expect("la0 is a role");
    }
    if guide.contains("sw_fake_device") {
        bench.commands.mount("psu", Arc::new(FakeSupply::new())).expect("psu is a role");
    }
}

/// Has the first bus of `adapter` receive the engine's frame and another one after it, again and again.
async fn frames(adapter: &FakeCanBus) {
    for at in 1..=FRAMES_MAX {
        tokio::time::sleep(SENT_EVERY).await;
        let id = if at % 2 == 0 { 0x100 } else { 0x101 };
        let frame = FrameOwned {
            id: CanId::standard(id).expect("11 bits"),
            kind: FrameKind::Data,
            data: MaxLen::new(vec![0x80, 0x0C]).expect("short"),
        };
        adapter.buses()[0].receive(Second::milli(at.saturating_mul(100)), frame);
    }
}

/// The levels of two channels, a word for each sample: the first toggles, the second is the line, idle before its text.
fn signal() -> Vec<u32> {
    let idle = [true; 10];
    let bits: Vec<bool> = idle.into_iter().chain(ON_THE_LINE.iter().flat_map(|byte| character(*byte))).chain(idle).collect();
    let samples = bits.len() * SAMPLE_RATE / BAUD;
    (0..samples)
        .map(|at| {
            let is_high = bits.get(at * BAUD / SAMPLE_RATE).copied().unwrap_or(true);
            (u32::from(is_high) << 1) | u32::from(at % 2 == 1)
        })
        .collect()
}

/// The bits of a character: the start bit, eight bits with the lowest first, the stop bit.
fn character(byte: u8) -> impl Iterator<Item = bool> {
    let data = (0..8).map(move |place| (byte >> place) & 1 == 1);
    core::iter::once(false).chain(data).chain(core::iter::once(true))
}
