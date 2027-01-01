//! The characters of a UART read off a captured line over the command API, against the fake probe (DEC-9).

use crate::Bench;
use crate::reads::{everything, listed, page, query, span};
use crate::record::{TURNS_MAX, sources};
use std::sync::Arc;
use std::time::Duration;
use sw_api::Scopewright as _;
use sw_decode_uart_lines::{DECODER, UartParams};
use sw_fake_logic::FakeProbe;
use sw_session_api::{
    Attached, DecoderParamsOwned, JobId, JobStateOwned, Jobs as _, LineWireOwned, Logic as _, Session as _, SessionError, Sources as _,
};
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;
use ww_logic_analyzer::{CaptureConfigOwned, ChannelCondition, Condition, TriggerOwned, TriggerStageOwned};
use ww_si::{Count, Fixed, Hertz, Index, Second};

inventory::submit!(sw_decode::Linked(&DECODER));

/// The channel the line is on; the one before it toggles all the time.
const RX: u8 = 1;
/// The samples of a bit: 1 µs at 100 MHz.
const BIT: usize = 100;
/// The samples before the first start bit.
const QUIET: usize = 300;
/// The samples kept before the trigger.
const BEFORE: u32 = 50;

/// The levels of both channels while `bytes` are sent, a word for each sample.
pub(crate) fn sent(bytes: &[u8]) -> Vec<u32> {
    let mut line = vec![1_u32; QUIET];
    for byte in bytes {
        line.extend([0; BIT]);
        for place in 0..8 {
            line.extend([u32::from((byte >> place) & 1); BIT]);
        }
        line.extend([1; BIT]);
    }
    line.extend([1; QUIET]);
    let both = line.iter().zip([0_u32, 1].into_iter().cycle());
    both.map(|(rx, other)| rx << RX | other).collect()
}

/// A bench whose probe captured `signal` as the lane `logic:0-1` from [BEFORE] samples before the first start bit on.
async fn captured(signal: Vec<u32>) -> Bench {
    let bench = Bench::new();
    capture(&bench, signal).await;
    bench
}

/// As [captured], on `bench`.
pub(crate) async fn capture(bench: &Bench, signal: Vec<u32>) {
    let probe = Arc::new(FakeProbe::new());
    bench.commands.mount("la0", probe.clone()).expect("la0 is a role");
    tokio::time::advance(Duration::from_secs(1)).await;
    probe.set_clock(Some(Second::milli(1_000_u32)));
    let falls = ChannelCondition { channel: Index::new(RX), when: Condition::Falling };
    let stage = TriggerStageOwned::Pattern(MaxLen::new(vec![falls]).expect("one condition"));
    let samples = u32::try_from(signal.len() - QUIET).expect("a short signal") + BEFORE;
    let config = CaptureConfigOwned {
        channels: MaxLen::new(vec![Index::new(0), Index::new(RX)]).expect("few channels"),
        rate: Hertz::mega(100_u32),
        samples: Count::new(samples),
        pre_trigger: Count::new(BEFORE),
        threshold: None,
        trigger: TriggerOwned::Stages(MaxLen::new(vec![stage]).expect("one stage")),
        trigger_out: false,
    };
    probe.analyzer().set_signal(Second::milli(900_u32), signal);
    let analyzer = sources("la0", &["logic"]).into_inner().remove(0);
    let taken = bench.served.session().logic().capture(&Bench::person(), analyzer, config).await;
    assert_eq!(ended(bench, taken.expect("it is armed")).await, JobStateOwned::Done);
}

/// The state of the job `id` once it ended.
async fn ended(bench: &Bench, id: JobId) -> JobStateOwned {
    for _ in 0..TURNS_MAX {
        let jobs = bench
            .served
            .session()
            .jobs()
            .list(&Bench::person())
            .await
            .expect("the jobs are listed")
            .into_inner();
        if let Some(job) = jobs.into_iter().find(|job| job.id == id && job.state != JobStateOwned::Running) {
            return job.state;
        }
        tokio::time::advance(Duration::from_millis(10)).await;
        tokio::task::yield_now().await;
    }
    panic!("job {id:?} never ended");
}

/// Attaches the decoder with `params` to the line.
pub(crate) async fn attach(bench: &Bench, params: UartParams) -> Result<Attached, CallError<SessionError>> {
    let wire = LineWireOwned {
        line: MaxLen::new("rx".to_owned()).expect("a short name"),
        source: sources("la0", &["logic:0-1"]).into_inner().remove(0),
        channel: Index::new(u16::from(RX)),
    };
    let params = DecoderParamsOwned {
        type_hash: DECODER.params().hash,
        bytes: MaxLen::new(params.encode()).expect("short parameters"),
    };
    let wires = MaxLen::new(vec![wire]).expect("one line");
    let id = MaxLen::new("uart".to_owned()).expect("a short id");
    bench.served.session().sources().attach_lines(&Bench::person(), id, wires, params).await
}

/// The characters, once `count` of them are on their lane: when each starts, in ns, and its line as an agent reads it.
pub(crate) async fn characters(bench: &Bench, count: usize) -> Vec<(i64, String)> {
    let mut told = Vec::new();
    for _ in 0..TURNS_MAX {
        let lanes = listed(bench, everything()).await;
        if let Some(lane) = lanes.iter().find(|info| info.name.as_str().starts_with("UART")) {
            let page = page(bench, query(lane.track, span(0, 3_600_000))).await;
            told = page.items.iter().map(|item| (item.at.raw(), item.line.as_str().to_owned())).collect();
        }
        if told.len() >= count {
            break;
        }
        tokio::time::advance(Duration::from_millis(100)).await;
        tokio::task::yield_now().await;
    }
    told
}

#[tokio::test(start_paused = true)]
async fn a_captured_line_reads_as_the_bytes_of_a_uart() {
    let bench = captured(sent(b"ok\n")).await;
    let params = UartParams { baud: Fixed::new(1_000_000), ..UartParams::default() };
    attach(&bench, params).await.expect("it attaches");
    // each sample lasts 10 ns, each character 10 bits
    let start = |nth: i64| 900_000_000 + QUIET as i64 * 10 + nth * 10_000;
    let expected = [(start(0), "o".to_owned()), (start(1), "k".to_owned()), (start(2), "\\n".to_owned())];
    assert_eq!(characters(&bench, 3).await, expected);
}

#[tokio::test(start_paused = true)]
async fn characters_of_nine_bits_are_refused_before_anything_is_attached() {
    let bench = captured(sent(b"ok")).await;
    let wide = UartParams { bits: Count::new(9), ..UartParams::default() };
    let refused = attach(&bench, wide).await;
    assert!(refused.is_err(), "{refused:?}");
    let lanes = listed(&bench, everything()).await;
    assert!(lanes.iter().all(|info| !info.name.as_str().starts_with("UART")), "{lanes:?}");
}
