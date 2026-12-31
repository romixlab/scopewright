//! I2C read off the lanes of a logic analyzer over the command API, against the fake probe (DEC-9).

use crate::Bench;
use crate::reads::{everything, listed, page, query, span};
use crate::record::{TURNS_MAX, sources};
use std::sync::Arc;
use std::time::Duration;
use sw_api::Scopewright as _;
use sw_api_types::SourceRefOwned;
use sw_decode_i2c_lines::{DECODER, I2cParams};
use sw_fake_logic::FakeProbe;
use sw_session_api::{
    Attached, DecoderParamsOwned, JobId, JobStateOwned, Jobs as _, LineWireOwned, Logic as _, Session as _, SessionError, Sources as _,
};
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;
use ww_logic_analyzer::{CaptureConfigOwned, TriggerOwned};
use ww_si::{Count, Hertz, Index, Nanos, Second};

inventory::submit!(sw_decode::Linked(&DECODER));

/// The samples of half a period of the clock: 400 kHz at 10 ns a sample.
const HALF: usize = 125;
/// The samples before the start.
pub(crate) const QUIET: usize = 200;
/// The clock, on channel 0.
const SCL: u32 = 0b01;
/// The data, on channel 1.
const SDA: u32 = 0b10;

/// The levels of the pins of a bus, a word for each sample.
pub(crate) struct Pins {
    pub(crate) levels: Vec<u32>,
    /// The samples of half a period of the clock.
    half: usize,
}

impl Pins {
    pub(crate) fn rest() -> Self {
        Self::rest_at(HALF)
    }

    /// [Self::rest] of a bus whose clock has `half` samples in half a period.
    pub(crate) fn rest_at(half: usize) -> Self {
        Self { levels: vec![SCL | SDA; QUIET], half }
    }

    fn hold(&mut self, levels: u32) {
        self.levels.extend(core::iter::repeat_n(levels, self.half));
    }

    /// The clock low and high with `data` on the other line.
    fn bit(&mut self, data: u32) {
        self.hold(data);
        self.hold(data | SCL);
    }

    pub(crate) fn start(&mut self) {
        self.hold(SCL);
    }

    pub(crate) fn repeated_start(&mut self) {
        self.bit(SDA);
        self.start();
    }

    pub(crate) fn stop(&mut self) {
        self.bit(0);
        self.levels.extend([SCL | SDA; QUIET]);
    }

    pub(crate) fn byte(&mut self, byte: u8, is_acknowledged: bool) {
        for bit in (0..8).rev() {
            self.bit(if (byte >> bit) & 1 == 1 { SDA } else { 0 });
        }
        self.bit(if is_acknowledged { 0 } else { SDA });
    }
}

/// A bench whose probe has captured `signal`, its first sample at 900 ms, onto the lane `logic:0-1`.
pub(crate) async fn captured(signal: Vec<u32>) -> Bench {
    let (bench, probe) = (Bench::new(), Arc::new(FakeProbe::new()));
    bench.commands.mount("la0", probe.clone()).expect("la0 is a role");
    tokio::time::advance(Duration::from_secs(1)).await;
    probe.set_clock(Some(Second::milli(1_000_u32)));
    let samples = Count::new(u32::try_from(signal.len()).expect("a short signal"));
    probe.analyzer().set_signal(Second::milli(900_u32), signal);
    let config = CaptureConfigOwned {
        channels: MaxLen::new((0..2).map(Index::new).collect()).expect("few channels"),
        rate: Hertz::mega(100_u32),
        samples,
        pre_trigger: Count::new(0),
        threshold: None,
        trigger: TriggerOwned::Now,
        trigger_out: false,
    };
    let analyzer = source("logic");
    let taken = bench
        .served
        .session()
        .logic()
        .capture(&Bench::person(), analyzer, config)
        .await
        .expect("it is armed");
    assert_eq!(ended(&bench, taken).await, JobStateOwned::Done);
    bench
}

fn source(path: &str) -> SourceRefOwned {
    sources("la0", &[path]).into_inner().remove(0)
}

/// How the job `id` ended.
async fn ended(bench: &Bench, id: JobId) -> JobStateOwned {
    for _ in 0..TURNS_MAX {
        let jobs = bench.served.session().jobs().list(&Bench::person()).await.expect("they are listed").into_inner();
        let ended = jobs.into_iter().find(|job| job.id == id && job.state != JobStateOwned::Running);
        if let Some(job) = ended {
            return job.state;
        }
        tokio::time::advance(Duration::from_millis(10)).await;
        tokio::task::yield_now().await;
    }
    panic!("job {id:?} never ended");
}

/// Attaches the decoder to the channels `wires` of the lane, by the names of its lines.
pub(crate) async fn attach(bench: &Bench, wires: &[(&str, u16)], params: I2cParams) -> Result<Attached, CallError<SessionError>> {
    let wire = |(line, channel): &(&str, u16)| LineWireOwned {
        line: MaxLen::new((*line).to_owned()).expect("a short name"),
        source: source("logic:0-1"),
        channel: Index::new(*channel),
    };
    let wires = MaxLen::new(wires.iter().map(wire).collect()).expect("two lines");
    let params = DecoderParamsOwned {
        type_hash: DECODER.params().hash,
        bytes: MaxLen::new(params.encode()).expect("short parameters"),
    };
    let id = MaxLen::new("i2c".to_owned()).expect("a short id");
    bench.served.session().sources().attach_lines(&Bench::person(), id, wires, params).await
}

/// The items of the decoder's lanes once there are `count` of them, in the order of the lanes: when each begins, in ns, and
/// its line.
pub(crate) async fn decoded(bench: &Bench, count: usize) -> Vec<(i64, String)> {
    let mut items = Vec::new();
    for _ in 0..TURNS_MAX {
        items.clear();
        for lane in listed(bench, everything()).await.iter().filter(|info| info.name.as_str().starts_with("I2C")) {
            let page = page(bench, query(lane.track, span(0, 3_600_000))).await;
            items.extend(page.items.iter().map(|item| (item.at.raw(), item.line.as_str().to_owned())));
        }
        if items.len() >= count {
            break;
        }
        tokio::time::advance(Duration::from_millis(100)).await;
        tokio::task::yield_now().await;
    }
    items
}

#[tokio::test(start_paused = true)]
async fn a_decoder_reads_i2c_calls_off_a_captured_lane() {
    let mut pins = Pins::rest();
    pins.start();
    pins.byte(0x68 << 1, true);
    pins.byte(0x75, true);
    pins.repeated_start();
    pins.byte(0x68 << 1 | 1, true);
    pins.byte(0x71, false);
    pins.stop();
    let second = pins.levels.len();
    pins.start();
    pins.byte(0x50 << 1, false);
    pins.stop();
    let bench = captured(pins.levels).await;
    attach(&bench, &[("scl", 0), ("sda", 1)], I2cParams::default()).await.expect("it attaches");
    let at = |sample: usize| 900_000_000 + i64::try_from(sample).expect("a short signal") * 10;
    let expected = [
        (at(QUIET), "0x68 W 75 R 71".to_owned()),
        (at(second), "0x50 W : NACK on the address".to_owned()),
    ];
    assert_eq!(decoded(&bench, 2).await, expected);
}

#[tokio::test(start_paused = true)]
async fn a_filter_shorter_than_a_sample_is_told_on_the_notes() {
    let mut pins = Pins::rest();
    pins.start();
    pins.byte(0x50 << 1, true);
    pins.stop();
    let bench = captured(pins.levels).await;
    let params = I2cParams { filter: Nanos::new(5) };
    attach(&bench, &[("scl", 0), ("sda", 1)], params).await.expect("it attaches");
    let told: Vec<String> = decoded(&bench, 2).await.into_iter().map(|(_, line)| line).collect();
    assert!(told.iter().any(|line| line.trim_end() == "0x50 W"), "{told:?}");
    let note = "sampled every 10 ns, so the filter of 5 ns takes nothing out".to_owned();
    assert!(told.contains(&note), "{told:?}");
}

#[tokio::test(start_paused = true)]
async fn both_lines_are_needed() {
    let bench = captured(Pins::rest().levels).await;
    let refused = attach(&bench, &[("scl", 0)], I2cParams::default()).await;
    assert!(refused.is_err(), "{refused:?}");
}
