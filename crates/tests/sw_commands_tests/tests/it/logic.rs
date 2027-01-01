//! A logic analyzer over the command API, against the fake probe: its channels captured onto digital lanes (LA-1), and the
//! SPI transfers read off them (SPI-1), and the names of their rows (LA-4).

use crate::Bench;
use crate::reads::{everything, listed, page, query, span};
use crate::record::{TURNS_MAX, sources};
use std::num::NonZeroU16;
use std::sync::Arc;
use std::time::Duration;
use sw_api::Scopewright as _;
use sw_api_types::{LookupError, SourceRefOwned};
use sw_capture::eventfull_store::BankOptions;
use sw_capture::{Tick, TickSpan, Ticks, TrackHints};
use sw_capture_api::TrackKind;
use sw_decode_spi::{SPI_LINES, SpiParams};
use sw_fake_logic::{CHANNELS, FakeProbe, Garble};
use sw_reader::SampleReader;
use sw_session_api::{
    Attached, DecoderParamsOwned, History as _, JobId, JobInfoOwned, JobStateOwned, Jobs as _, LineWireOwned, Logic as _, Session as _,
    SessionError, Sources as _, Spi as _,
};
use sw_track_defs::{BankSignalShape, BankTrack};
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;
use ww_logic_analyzer::{CaptureConfigOwned, ChannelCondition, Condition, TriggerOwned, TriggerStageOwned};
use ww_si::units::Sample;
use ww_si::{Count, Hertz, Index, Second};
use ww_tape::bank::SignalLevels;

inventory::submit!(sw_decode::Linked(&sw_decode_spi::DECODER));

/// The samples of half a period of the clock.
const HALF: usize = 10;
/// The samples before chip select is asserted.
const QUIET: usize = 100;

/// A bench with a probe as `la0`, whose clock tells 1 s, as the session's.
async fn with_probe() -> (Bench, Arc<FakeProbe>) {
    let (bench, probe) = (Bench::new(), Arc::new(FakeProbe::new()));
    bench.commands.mount("la0", probe.clone()).expect("la0 is a role");
    tokio::time::advance(Duration::from_secs(1)).await;
    probe.set_clock(Some(Second::milli(1_000_u32)));
    (bench, probe)
}

fn analyzer() -> SourceRefOwned {
    sources("la0", &["logic"]).into_inner().remove(0)
}

/// The levels of CS, SCK, MOSI and MISO (bit 0 to 3) of one transfer in mode 0, a word for each sample.
pub(crate) fn transfer(out: &[u8], back: &[u8]) -> Vec<u32> {
    let mut all = vec![0b0001; QUIET];
    all.extend([0b0000; HALF]);
    for (out, back) in out.iter().zip(back) {
        for bit in (0..8).rev() {
            let data = u32::from((out >> bit) & 1) << 2 | u32::from((back >> bit) & 1) << 3;
            all.extend([data; HALF]);
            all.extend([data | 0b0010; HALF]);
        }
    }
    all.extend([0b0000; HALF]);
    all.extend([0b0001; QUIET]);
    all
}

/// All of `signal` at 100 MHz from the first four channels.
fn all_of(signal: &[u32]) -> CaptureConfigOwned {
    CaptureConfigOwned {
        channels: MaxLen::new((0..4).map(Index::new).collect()).expect("few channels"),
        rate: Hertz::mega(100_u32),
        samples: samples(signal.len()),
        pre_trigger: Count::new(0),
        threshold: None,
        trigger: TriggerOwned::Now,
        trigger_out: false,
    }
}

fn samples(count: usize) -> Count<Sample, u32> {
    Count::new(u32::try_from(count).expect("a short signal"))
}

/// `config`, once chip select falls, with `before` samples before that.
fn as_cs_falls(config: CaptureConfigOwned, before: u32) -> CaptureConfigOwned {
    let falls = ChannelCondition { channel: Index::new(0), when: Condition::Falling };
    let stage = TriggerStageOwned::Pattern(MaxLen::new(vec![falls]).expect("one condition"));
    CaptureConfigOwned {
        pre_trigger: Count::new(before),
        trigger: TriggerOwned::Stages(MaxLen::new(vec![stage]).expect("one stage")),
        ..config
    }
}

async fn capture(bench: &Bench, config: CaptureConfigOwned) -> Result<JobId, CallError<SessionError>> {
    bench.served.session().logic().capture(&Bench::person(), analyzer(), config).await
}

/// The job `id` once it is as `wanted` says.
async fn job(bench: &Bench, id: JobId, wanted: impl Fn(&JobInfoOwned) -> bool) -> JobInfoOwned {
    let session = bench.served.session();
    for _ in 0..TURNS_MAX {
        let jobs = session.jobs().list(&Bench::person()).await.expect("the jobs are listed").into_inner();
        if let Some(job) = jobs.into_iter().find(|job| job.id == id).filter(&wanted) {
            return job;
        }
        tokio::time::advance(Duration::from_millis(10)).await;
        tokio::task::yield_now().await;
    }
    let jobs = session.jobs().list(&Bench::person()).await;
    panic!("job {id:?} never came to that: {jobs:?}");
}

/// The job `id` once it ended.
async fn ended(bench: &Bench, id: JobId) -> JobStateOwned {
    job(bench, id, |job| job.state != JobStateOwned::Running).await.state
}

/// The items of the lane whose name begins with `name`, as an agent reads them: when each begins, in ns, and its line.
async fn told(bench: &Bench, name: &str) -> Vec<(i64, String)> {
    let lanes = listed(bench, everything()).await;
    let lane = lanes.iter().find(|info| info.name.as_str().starts_with(name));
    let lane = lane.unwrap_or_else(|| panic!("a lane {name}: {lanes:?}"));
    let page = page(bench, query(lane.track, span(0, 3_600_000))).await;
    page.items.iter().map(|item| (item.at.raw(), item.line.as_str().to_owned())).collect()
}

async fn lanes(bench: &Bench) -> Vec<String> {
    listed(bench, everything()).await.into_iter().map(|info| info.name.as_str().to_owned()).collect()
}

/// Attaches the SPI decoder to the channels `wires` of the captured lane, by the names of its lines.
async fn attach_spi(bench: &Bench, wires: &[(&str, u16)]) -> Result<Attached, CallError<SessionError>> {
    let lane = sources("la0", &["logic:0-3"]).into_inner().remove(0);
    let wire = |(line, channel): &(&str, u16)| LineWireOwned {
        line: MaxLen::new((*line).to_owned()).expect("a short name"),
        source: lane.clone(),
        channel: Index::new(*channel),
    };
    let params = DecoderParamsOwned {
        type_hash: sw_decode_spi::DECODER.params().hash,
        bytes: MaxLen::new(SpiParams::default().encode()).expect("short parameters"),
    };
    let wires = MaxLen::new(wires.iter().map(wire).collect()).expect("few lines");
    let id = MaxLen::new("spi".to_owned()).expect("a short id");
    bench.served.session().sources().attach_lines(&Bench::person(), id, wires, params).await
}

#[tokio::test(start_paused = true)]
async fn a_capture_becomes_lanes_and_a_decoder_reads_spi_off_them() {
    let (bench, probe) = with_probe().await;
    let analyzers = bench.served.session().logic().analyzers(&Bench::person()).await.expect("they are listed");
    assert_eq!(analyzers.into_inner(), [analyzer()]);
    let can = bench.served.session().logic().capabilities(&Bench::person(), analyzer()).await.expect("it tells");
    assert_eq!(can.channels.iter().map(|channel| channel.name.as_str()).collect::<Vec<_>>(), CHANNELS);

    let signal = transfer(&[0x9F, 0x00, 0x00], &[0xFF, 0xEF, 0x40]);
    probe.analyzer().set_signal(Second::milli(900_u32), signal.clone());
    let config = as_cs_falls(all_of(&signal), 50);
    let config = CaptureConfigOwned { samples: samples(signal.len() - 50), ..config };
    let taken = capture(&bench, config).await.expect("it is armed");
    assert_eq!(ended(&bench, taken).await, JobStateOwned::Done);

    // the first sample is the 50th of the signal, 10 ns each
    let begins = 900_000_000 + 50 * 10;
    let marks = told(&bench, "Capture").await;
    let expected = [
        (begins, format!("CS, SCK, MOSI, MISO at 100 MHz, {} samples", signal.len() - 50)),
        (begins + 50 * 10, "Triggered here".to_owned()),
    ];
    assert_eq!(marks, expected);

    attach_spi(&bench, &[("cs", 0), ("sck", 1), ("mosi", 2), ("miso", 3)]).await.expect("it attaches");
    for _ in 0..TURNS_MAX {
        if lanes(&bench).await.iter().any(|name| name.starts_with("SPI")) && !told(&bench, "SPI").await.is_empty() {
            break;
        }
        tokio::time::advance(Duration::from_millis(100)).await;
        tokio::task::yield_now().await;
    }
    let selected = begins + 50 * 10;
    assert_eq!(told(&bench, "SPI").await, [(selected, "out 9F 00 00, in FF EF 40".to_owned())]);
}

#[tokio::test(start_paused = true)]
async fn transitions_make_the_lane_raw_words_make() {
    let signal = transfer(&[0x9F, 0xA5], &[0x00, 0x5A]);
    let mut lanes = Vec::new();
    for gives_transitions in [false, true] {
        let (bench, probe) = with_probe().await;
        probe.analyzer().set_transitions(gives_transitions);
        probe.analyzer().set_signal(Second::milli(900_u32), signal.clone());
        let taken = capture(&bench, all_of(&signal)).await.expect("it is armed");
        assert_eq!(ended(&bench, taken).await, JobStateOwned::Done);
        lanes.push(levels(&bench).await);
    }
    let pins = signal.iter().flat_map(|word| (0..4).map(move |pin| (word >> pin) & 1 == 1));
    assert_eq!(lanes[0], pins.collect::<Vec<_>>(), "each sample of each channel is at its place");
    assert!(lanes[0] == lanes[1], "both encodings say the same");
}

/// The levels on the lane of bits, those of each sample together.
async fn levels(bench: &Bench) -> Vec<bool> {
    let lanes = listed(bench, everything()).await;
    let lane = lanes.iter().find(|info| info.kind == TrackKind::Series).expect("a lane of bits").track;
    let captures = bench.commands.captures();
    let reader = SampleReader::open(captures.store(), lane.run, lane.track).expect("it reads");
    let all = TickSpan::new(Tick(i64::MIN), Tick(i64::MAX)).expect("the longest span");
    let (mut levels, mut buffer) = (Vec::new(), Vec::new());
    for piece in reader.pieces(all, Ticks(0)).expect("its pieces") {
        reader
            .visit::<bool>(piece.samples(), &mut buffer, |_, values| levels.extend_from_slice(values))
            .expect("they are bits");
    }
    levels
}

/// The form of a decoder's parameters is made from its model, which has to describe that one type (DEC-10).
#[test]
fn the_model_of_the_parameters_describes_them() {
    let mut described = Vec::new();
    for kind in sw_decode::decoders().iter().filter(|kind| !kind.params().model.is_empty()) {
        let model = ww_self::snapshot::decode(&kind.params().model).expect("a bundle");
        assert!(model.described_type().is_some(), "{} names no one type", kind.about.id);
        described.push(kind.about.id.to_string());
    }
    assert!(described.iter().any(|id| id == "spi"), "{described:?}");
}

#[tokio::test(start_paused = true)]
async fn a_capture_waits_for_its_trigger_and_is_cancelled() {
    let (bench, probe) = with_probe().await;
    let signal = transfer(&[1], &[2]);
    probe.analyzer().set_signal(Second::milli(900_u32), signal.clone());
    probe.analyzer().hold(true);
    let config = as_cs_falls(all_of(&signal), 10);
    let taken = capture(&bench, config.clone()).await.expect("it is armed");
    let waits = job(&bench, taken, |job| job.state == JobStateOwned::Running).await;
    assert_eq!(waits.phase.as_str(), "armed, waiting for the trigger");
    let again = capture(&bench, config).await;
    assert!(matches!(again, Err(CallError::Api(SessionError::AnalyzerBusy))), "{again:?}");

    bench.served.session().jobs().cancel(&Bench::person(), taken).await.expect("it is cancelled");
    assert_eq!(ended(&bench, taken).await, JobStateOwned::Cancelled);
    assert_eq!((probe.analyzer().aborts(), probe.analyzer().is_armed()), (1, false), "the device dropped it");
    assert_eq!(lanes(&bench).await, [""; 0], "nothing is on the timeline");
}

#[tokio::test(start_paused = true)]
async fn what_does_not_fit_the_analyzer_is_refused_before_a_job() {
    let (bench, probe) = with_probe().await;
    let good = all_of(&transfer(&[1], &[2]));
    let too_fast = CaptureConfigOwned { rate: Hertz::mega(200_u32), ..good.clone() };
    let none = CaptureConfigOwned { channels: MaxLen::new(Vec::new()).unwrap(), ..good.clone() };
    let too_deep = CaptureConfigOwned { samples: Count::new(u32::MAX), ..good.clone() };
    for config in [too_fast, none, too_deep] {
        let refused = capture(&bench, config.clone()).await;
        assert!(refused.is_err(), "{config:?} is refused: {refused:?}");
    }
    let clock = sources("la0", &["clock"]).into_inner().remove(0);
    let elsewhere = bench.served.session().logic().capture(&Bench::person(), clock, good).await;
    let unknown = LookupError::UnknownSource;
    assert!(
        matches!(&elsewhere, Err(CallError::Api(SessionError::Lookup { lookup })) if *lookup == unknown),
        "{elsewhere:?}"
    );
    assert!(
        bench.served.session().jobs().list(&Bench::person()).await.expect("listed").is_empty(),
        "no job is left"
    );
    assert!(!probe.analyzer().is_armed());
}

#[tokio::test(start_paused = true)]
async fn an_analyzer_that_garbles_its_samples_fails_the_capture() {
    let signal = transfer(&[1], &[2]);
    let cases = [
        (false, Garble::Empty),
        (false, Garble::Elsewhere),
        (false, Garble::Short),
        (true, Garble::Empty),
    ];
    for (gives_transitions, garble) in cases {
        let (bench, probe) = with_probe().await;
        probe.analyzer().set_transitions(gives_transitions);
        probe.analyzer().set_signal(Second::milli(900_u32), signal.clone());
        probe.analyzer().garble(Some(garble));
        let taken = capture(&bench, all_of(&signal)).await.expect("it is armed");
        let state = ended(&bench, taken).await;
        assert!(matches!(state, JobStateOwned::Failed { .. }), "{garble:?}: {state:?}");
        assert_eq!(lanes(&bench).await, [""; 0], "{garble:?}: what was written is taken back");
    }
}

#[tokio::test(start_paused = true)]
async fn a_capture_is_one_entry_that_an_undo_takes_back() {
    let (bench, probe) = with_probe().await;
    let signal = transfer(&[1], &[2]);
    probe.analyzer().set_signal(Second::milli(900_u32), signal.clone());
    let taken = capture(&bench, all_of(&signal)).await.expect("it is armed");
    assert_eq!(ended(&bench, taken).await, JobStateOwned::Done);
    assert!(!lanes(&bench).await.is_empty());
    bench.served.session().history().undo(&Bench::person()).await.expect("the capture");
    assert_eq!(lanes(&bench).await, [""; 0]);
}

#[tokio::test(start_paused = true)]
async fn lines_that_do_not_fit_the_decoder_or_the_lane_are_refused() {
    let (bench, probe) = with_probe().await;
    let signal = transfer(&[1], &[2]);
    probe.analyzer().set_signal(Second::milli(900_u32), signal.clone());
    let taken = capture(&bench, all_of(&signal)).await.expect("it is armed");
    assert_eq!(ended(&bench, taken).await, JobStateOwned::Done);
    let cases: [(&str, &[(&str, u16)]); 4] = [
        ("an unknown line", &[("sck", 1), ("clk", 0)]),
        ("a line twice", &[("sck", 1), ("sck", 0)]),
        ("no clock", &[("mosi", 2)]),
        ("a channel the lane lacks", &[("sck", 9)]),
    ];
    for (what, wires) in cases {
        let refused = attach_spi(&bench, wires).await;
        assert!(refused.is_err(), "{what} is refused: {refused:?}");
    }
    assert_eq!(SPI_LINES.iter().filter(|line| line.needed).count(), 1, "the clock alone is needed");
}

#[tokio::test(start_paused = true)]
async fn buses_are_listed_and_keep_their_configuration() {
    let (bench, probe) = with_probe().await;
    let session = bench.served.session();
    let buses = session.spi().buses(&Bench::person()).await.expect("they are listed");
    assert_eq!(buses.into_inner(), sources("la0", &["spi[0]", "spi[1]"]).into_inner());
    assert_eq!(probe.buses()[0].changes_asked(), 0, "a bus keeps its configuration");
}

#[tokio::test(start_paused = true)]
async fn a_capture_names_its_rows_and_a_person_renames_one() {
    let (bench, probe) = with_probe().await;
    let signal = transfer(&[0x9F], &[0x00]);
    probe.analyzer().set_signal(Second::milli(900_u32), signal.clone());
    let taken = capture(&bench, all_of(&signal)).await.expect("it is armed");
    assert_eq!(ended(&bench, taken).await, JobStateOwned::Done);
    let listed = listed(&bench, everything()).await;
    let lane = listed.iter().find(|info| info.kind == TrackKind::Series).expect("a lane of bits").track;
    let marks = listed.iter().find(|info| info.name.as_str().starts_with("Capture")).expect("its marks").track;

    let captures = bench.commands.captures();
    let shot = sw_commands::logic_shot(captures.store(), lane.run).expect("it reads").expect("a capture");
    let rows: Vec<_> = shot.rows.iter().map(|row| (row.channel.get(), row.name.as_str())).collect();
    assert_eq!(rows, (0..).zip(CHANNELS).take(4).collect::<Vec<(u8, &str)>>());

    let session = bench.served.session();
    let name = |text: &str| Some(MaxLen::new(text.to_owned()).expect("a short name"));
    let call = async |track, channel, name| session.logic().name_row(&Bench::person(), track, Index::new(channel), name).await;
    call(lane.track, 1, name(" flash clock ")).await.expect("named");
    let named = || sw_commands::row_names(&bench.commands.captures()).into_values().collect::<Vec<_>>();
    assert_eq!(named(), ["flash clock"], "without the blanks around it");
    session.history().undo(&Bench::person()).await.expect("one step");
    assert!(named().is_empty(), "undone");
    call(lane.track, 1, None).await.expect("a row without a name of its own stays so");

    assert!(call(lane.track, 4, name("CS2")).await.is_err(), "the lane has four channels");
    assert!(call(lane.track, 1, name("  ")).await.is_err(), "a blank name");
    assert!(call(marks.track, 0, name("CS")).await.is_err(), "the marks are no levels");
    let unknown = call(sw_api_types::TrackId(1), 0, name("CS")).await;
    let expected = SessionError::Lookup { lookup: LookupError::UnknownTrack };
    assert!(matches!(&unknown, Err(CallError::Api(error)) if *error == expected), "{unknown:?}");
    assert!(named().is_empty(), "nothing refused was kept");
}

#[tokio::test(start_paused = true)]
async fn the_rows_of_a_bank_are_named_as_those_of_a_lane_of_bits() {
    let (bench, _probe) = with_probe().await;
    let captures = bench.commands.captures();
    let mut capture = captures.begin(77).expect("a run");
    let wire = |scope: &'static [&'static str]| BankSignalShape {
        scope,
        name: "cs",
        width: NonZeroU16::MIN,
        levels: SignalLevels::Two,
    };
    let mut lanes = Vec::new();
    for (label, signals) in [("flat", [wire(&[]), wire(&[])]), ("scoped", [wire(&["top"]), wire(&["top"])])] {
        let shape = BankTrack { label, dimensions: &[], signals: &signals, early: Ticks(0) };
        let at = (Tick(0), BankOptions::default());
        let (lane, mut bank) = capture.add_bank(&shape, at, TrackHints::default()).expect("a bank");
        bank.push_word(0, Tick(0), 1).expect("in order");
        bank.advance(Tick(10)).expect("in order");
        lanes.push(lane);
    }
    let run = capture.id();
    capture.close().expect("closed");
    let shown = (captures.clock().key(), TickSpan::new(Tick(0), Tick(10)).expect("in order"));
    captures.show_over(run, &lanes, shown).expect("shown");

    let session = bench.served.session();
    let name = || Some(MaxLen::new("flash clock".to_owned()).expect("a short name"));
    let call = async |track, channel| session.logic().name_row(&Bench::person(), track, Index::new(channel), name()).await;
    call(lanes[0], 1).await.expect("named");
    let named: Vec<_> = sw_commands::row_names(&captures).into_iter().collect();
    assert_eq!(named, [((lanes[0], Index::new(1)), "flash clock".to_owned())]);
    assert!(call(lanes[0], 2).await.is_err(), "the bank has two signals");
    assert!(call(lanes[1], 0).await.is_err(), "a signal in a scope has a lane of its own, and the file's name");
}
