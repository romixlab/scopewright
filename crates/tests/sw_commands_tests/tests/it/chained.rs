//! A decoder attached to the output of another over the command API (DEC-11): levels to calls to registers, a first decoder
//! that starts anew, a gap in the levels, a project opened again, a first decoder that is detached, and what is refused.

use crate::can_project::{FRAMES, adapter, ended, receive, records};
use crate::data::path;
use crate::data_files::{part, put};
use crate::i2c_lines::{self, Pins};
use crate::project::at;
use crate::record::{TURNS_MAX, of_pw0, record, recorded, sources as refs};
use crate::sources::sources;
use crate::{Bench, WALL_ZERO, decoders};
use std::borrow::Cow;
use std::sync::Arc;
use std::time::Duration;
use sw_api::Scopewright as _;
use sw_api::sw_data_api::{Data as _, NewPartOwned};
use sw_capture::Tick;
use sw_capture::eventfull_store::describe::track_def_id;
use sw_capture_api::Capture as _;
use sw_commands::Limits;
use sw_decode_api::{
    About, BadFile, BadParams, DecodeFile, Decoder, DecoderKind, FileDecoder, Input, ItemType, MakeDecoder, NotAnItem, Output, Params,
    Port, Span, no_params,
};
use sw_decode_i2c_lines::I2cParams;
use sw_fake_logic::{FakeProbe, stream_chunks};
use sw_items::registers::RegisterAccessOwned;
use sw_session_api::{
    Attached, AttachmentId, Can as _, DecoderParamsOwned, JobInfoOwned, JobStateOwned, Jobs as _, Logic as _, Project as _, Session as _,
    SessionError, SourceKind, Sources as _,
};
use wire_weaver::call::CallError;
use ww_api::prelude::{DeserializeShrinkWrapOwned as _, MaxLen};
use ww_logic_analyzer::{Encoding, StreamConfigOwned};
use ww_si::units::Item;
use ww_si::{Count, Hertz, Index, Nanos, Second};

const TEXT: ItemType = ItemType::of(&sw_items::ITEMS, "Text");
const CONSOLE: &str = "console[0].received";
/// The name of the decoder of registers, which its tracks have.
pub(crate) const REGISTERS: &str = "TI BQ76952";
/// The address of its chip on the bus.
const CHIP: u8 = 0x08;
/// The register of the voltage of the first cell.
const CELL_1: u8 = 0x14;
/// What a read of it gives: 3.700 V.
const VOLTAGE: [u8; 2] = [0x74, 0x0e];
/// A file whose decoder writes the word it holds for each frame.
pub(crate) const WORD: &str = "files/can/engine.word";
/// The output of that decoder.
const WORDS: &str = "words";

inventory::submit!(sw_decode::Linked(&sw_decode_bq769x2::DECODER));

/// Gives each item back, and writes `gap` at the last one where items are missing.
struct Follower {
    last: Span,
}

impl Decoder for Follower {
    fn feed(&mut self, input: Input<'_>, out: &mut dyn Output) -> Result<(), NotAnItem> {
        self.last = input.span;
        out.put("copies", input.span, input.item);
        Ok(())
    }

    fn gap(&mut self, _port: &str, _lost: Option<Count<Item, u64>>, out: &mut dyn Output) {
        out.put("copies", self.last, b"gap");
    }

    fn finish(&mut self, _out: &mut dyn Output) {}
}

fn follow(_params: &[u8]) -> Result<Box<dyn Decoder>, BadParams> {
    Ok(Box::new(Follower { last: Span::at(Nanos::new(0)) }))
}

static INPUTS: [Port; 1] = [Port::linked("in", TEXT)];
static OUTPUTS: [Port; 1] = [Port::linked("copies", TEXT)];

static FOLLOWER: DecoderKind = DecoderKind::linked(
    About::linked(("follower", "Follower"), "Gives each text back.", (&INPUTS, &OUTPUTS)),
    no_params,
    follow,
);

inventory::submit!(sw_decode::Linked(&FOLLOWER));

static WORD_FILES: FileDecoder = FileDecoder { extension: "word", make: of_word };

inventory::submit!(sw_decode::LinkedFile(&WORD_FILES));

fn of_word(file: &DecodeFile<'_>) -> Result<DecoderKind, BadFile> {
    let about = About {
        id: Cow::Owned(format!("word:{}", file.name)),
        name: Cow::Borrowed("Word"),
        description: Cow::Borrowed("Writes a word for each frame."),
        inputs: Cow::Owned(vec![Port::linked("frames", ItemType::linked("ww_can_bus", "RxFrame"))]),
        outputs: Cow::Owned(vec![Port::linked(WORDS, TEXT)]),
        lines: &[],
    };
    Ok(DecoderKind::made(about, Arc::new(Word { word: file.bytes.to_vec() })))
}

#[derive(Clone)]
struct Word {
    word: Vec<u8>,
}

impl MakeDecoder for Word {
    fn params(&self) -> Params {
        no_params()
    }

    fn make(&self, _params: &[u8]) -> Result<Box<dyn Decoder>, BadParams> {
        Ok(Box::new(self.clone()))
    }
}

impl Decoder for Word {
    fn feed(&mut self, input: Input<'_>, out: &mut dyn Output) -> Result<(), NotAnItem> {
        out.put(WORDS, input.span, &self.word);
        Ok(())
    }

    fn gap(&mut self, _port: &str, _lost: Option<Count<Item, u64>>, _out: &mut dyn Output) {}

    fn finish(&mut self, _out: &mut dyn Output) {}
}

pub(crate) fn role(id: AttachmentId) -> String {
    format!("decoder-{}", id.0)
}

/// Attaches the decoder `id` to the output `output` of the decoder with the role `of`.
pub(crate) async fn attach_to(bench: &Bench, id: &str, (of, output): (&str, &str)) -> Result<Attached, CallError<SessionError>> {
    let inputs = MaxLen::new(refs(of, &[output]).into_inner()).expect("one input");
    let params = sw_decode::decoder(id).expect("it is linked").params();
    let params = DecoderParamsOwned {
        type_hash: params.hash,
        bytes: MaxLen::new(params.initial).expect("short parameters"),
    };
    let id = MaxLen::new(id.to_owned()).expect("a short id");
    bench.served.session().sources().attach_decoder(&Bench::person(), id, inputs, params).await
}

pub(crate) async fn detach(bench: &Bench, id: AttachmentId) {
    let sources = bench.served.session();
    sources.sources().detach_decoder(&Bench::person(), id).await.expect("it detaches");
}

/// The items on the timeline of the decoders called `label`, run by run.
pub(crate) fn items(bench: &Bench, label: &str) -> Vec<Vec<u8>> {
    let captures = bench.commands.captures();
    let store = captures.store();
    let snapshot = store.snapshot().expect("the store is readable");
    let state = store.project().state();
    let mut all = Vec::new();
    for run in sw_capture::runs_on_timeline(store, &state) {
        // one that is dropped meanwhile has no items any more
        let Ok(described) = store.described(run) else { continue };
        for def in described.tracks.values().filter(|def| def.label == label) {
            let track = track_def_id(def);
            if let Some(live) = snapshot.runs.get(&run).and_then(|run| run.tracks.get(&track)) {
                let read = live.items(None, store.cache()).expect("the track reads").items;
                all.extend(read.into_iter().map(|item| item.payload));
            } else if let Ok(held) = store.read_run(run) {
                let chain = held.chain_of(track);
                let reads = chain.event_reads(track).expect("the track reads");
                let read = reads.iter_items(0..reads.end_ordinal());
                all.extend(read.map(|item| item.expect("the item reads").payload));
            }
        }
    }
    all
}

/// Lets the tasks run for a while: a decoder looks for more every quarter of a second.
pub(crate) async fn turn() {
    tokio::time::advance(Duration::from_millis(50)).await;
    tokio::task::yield_now().await;
}

/// Waits until the items of the decoders called `label` are `wanted`.
pub(crate) async fn until_items(bench: &Bench, label: &str, wanted: &[&[u8]]) {
    for _ in 0..TURNS_MAX {
        if items(bench, label) == wanted {
            return;
        }
        turn().await;
    }
    assert_eq!(items(bench, label), wanted, "of {label}");
}

/// The registers read or written, once there are any: the name, the value and what was wrong with each.
async fn registers(bench: &Bench) -> Vec<(String, String, String)> {
    for _ in 0..TURNS_MAX {
        let found = items(bench, REGISTERS);
        if !found.is_empty() {
            return found.iter().map(|item| told(item)).collect();
        }
        turn().await;
    }
    panic!("no register was decoded: {:?}", jobs(bench).await);
}

fn told(item: &[u8]) -> (String, String, String) {
    let item = RegisterAccessOwned::from_ww_bytes_owned(item).expect("an access");
    let name = item.name.map(|name| name.as_str().to_owned());
    let text = item.text.map(|text| text.as_str().to_owned());
    let problem = item.problem.map(|problem| problem.as_str().to_owned());
    (name.unwrap_or_default(), text.unwrap_or_default(), problem.unwrap_or_default())
}

pub(crate) async fn jobs(bench: &Bench) -> Vec<JobInfoOwned> {
    let session = bench.served.session();
    session.jobs().list(&Bench::person()).await.expect("the jobs are listed").into_inner()
}

/// Waits until no job runs, and there are `count` or more.
async fn until_done(bench: &Bench, count: usize) {
    for _ in 0..TURNS_MAX {
        let jobs = jobs(bench).await;
        if jobs.len() >= count && jobs.iter().all(|job| job.state != JobStateOwned::Running) {
            return;
        }
        turn().await;
    }
    panic!("the decodings go on: {:?}", jobs(bench).await);
}

/// Why the newest failed job of `of` failed, once one did.
pub(crate) async fn until_failed(bench: &Bench, of: AttachmentId) -> String {
    let led = format!("{}:", role(of));
    for _ in 0..TURNS_MAX {
        for job in jobs(bench).await.into_iter().filter(|job| job.phase.as_str().starts_with(&led)) {
            if let JobStateOwned::Failed { error } = job.state {
                return error.as_str().to_owned();
            }
        }
        turn().await;
    }
    panic!("no job of {of:?} failed: {:?}", jobs(bench).await);
}

/// Attaches the decoder of I2C to the lane of the probe, and that of registers to its calls; both, in this order.
pub(crate) async fn attach_registers(bench: &Bench) -> (AttachmentId, AttachmentId) {
    let wires = [("scl", 0), ("sda", 1)];
    let calls = i2c_lines::attach(bench, &wires, I2cParams::default()).await.expect("it attaches");
    let of = role(calls.attachment);
    let registers = attach_to(bench, "bq769x2", (&of, "transactions")).await.expect("it takes the calls");
    (calls.attachment, registers.attachment)
}

/// Writes the address of the register to the chip.
pub(crate) fn point(pins: &mut Pins) {
    pins.start();
    pins.byte(CHIP << 1, true);
    pins.byte(CELL_1, true);
}

/// Reads the voltage from the chip, and stops.
pub(crate) fn read_voltage(pins: &mut Pins) {
    pins.byte(CHIP << 1 | 1, true);
    pins.byte(VOLTAGE[0], true);
    pins.byte(VOLTAGE[1], false);
    pins.stop();
}

#[tokio::test(start_paused = true)]
async fn levels_become_calls_and_calls_the_registers_of_a_chip() {
    let mut pins = Pins::rest();
    point(&mut pins);
    pins.repeated_start();
    read_voltage(&mut pins);
    let bench = i2c_lines::captured(pins.levels).await;
    attach_registers(&bench).await;
    let expected = ("Cell 1 Voltage".to_owned(), "3.700 V".to_owned(), String::new());
    assert_eq!(registers(&bench).await, [expected]);
}

/// The samples in a chunk of the stream.
const CHUNK: usize = 100;

/// A call that names the register and one that reads it, streamed; without the `lost` chunk in the rest between them, when it
/// is to be lost.
async fn streamed(is_lost: bool) -> Bench {
    let mut pins = Pins::rest_at(10);
    point(&mut pins);
    pins.stop();
    // the last chunk that ends in the rest: that is two chunks long
    let lost = pins.levels.len() / CHUNK - 1;
    pins.start();
    read_voltage(&mut pins);

    let (bench, probe) = (Bench::new(), Arc::new(FakeProbe::new()));
    bench.commands.mount("la0", probe.clone()).expect("la0 is a role");
    tokio::time::advance(Duration::from_secs(1)).await;
    probe.set_clock(Some(Second::milli(1_000_u32)));
    let config = StreamConfigOwned {
        channels: MaxLen::new((0..2).map(Index::new).collect()).expect("few channels"),
        rate: Hertz::mega(10_u32),
        encoding: Encoding::Raw,
        flush_interval: None,
        threshold: None,
    };
    let source = refs("la0", &["logic"]).into_inner().remove(0);
    let session = bench.served.session();
    let job = session.logic().stream(&Bench::person(), source, config).await.expect("it opens");
    for (nth, chunk) in stream_chunks(Encoding::Raw, 2, (0, &pins.levels), CHUNK).iter().enumerate() {
        if is_lost && nth == lost {
            probe.streamer().lose(Count::new(1));
        } else {
            probe.streamer().send(chunk, Some(Second::milli(900_u32)));
        }
    }
    turn().await;
    session.jobs().cancel(&Bench::person(), job).await.expect("it is stopped");
    until_done(&bench, 1).await;
    bench
}

#[tokio::test(start_paused = true)]
async fn a_gap_in_the_levels_joins_no_calls() {
    let whole = streamed(false).await;
    attach_registers(&whole).await;
    let joined = ("Cell 1 Voltage".to_owned(), "3.700 V".to_owned(), String::new());
    assert_eq!(registers(&whole).await, [joined], "the read goes on from the register written before");

    let broken = streamed(true).await;
    attach_registers(&broken).await;
    let told = registers(&broken).await;
    let [(name, _, problem)] = told.as_slice() else {
        panic!("one read: {told:?}")
    };
    assert_eq!(name, "", "another register may have been written meanwhile");
    assert!(problem.contains("is not known"), "{problem}");
}

pub(crate) async fn attach_word(bench: &Bench) -> AttachmentId {
    let frames = refs("nb0", &[FRAMES]).into_inner().remove(0);
    let lanes = MaxLen::new(Vec::new()).expect("none");
    let session = bench.served.session();
    session
        .can()
        .attach_dbc(&Bench::person(), frames, path(WORD), lanes)
        .await
        .expect("it attaches")
        .attachment
}

#[tokio::test(start_paused = true)]
async fn the_second_starts_anew_with_the_first() {
    let bench = Bench::on_files();
    let device = adapter(&bench);
    put(&bench, &Bench::person(), WORD, "one").await;
    let first = attach_word(&bench).await;
    attach_to(&bench, "follower", (&role(first), WORDS)).await.expect("it waits for the first");
    records(&bench, FRAMES).await;
    receive(&device);
    until_items(&bench, "Follower", &[b"one"]).await;
    receive(&device);
    until_items(&bench, "Follower", &[b"one", b"one"]).await;

    let other = NewPartOwned { replace: true, ..part(WORD, 0, "two", true) };
    bench
        .served
        .data()
        .put_file(&Bench::person(), other)
        .await
        .expect("it takes the place of the other");
    assert_eq!(attach_word(&bench).await, first, "the same decoder with another content");
    until_items(&bench, "Word", &[b"two", b"two"]).await;
    until_items(&bench, "Follower", &[b"two", b"two"]).await;
    let jobs = jobs(&bench).await;
    assert!(jobs.iter().all(|job| !matches!(job.state, JobStateOwned::Failed { .. })), "{jobs:?}");
}

/// The copier on the console of a recording that ended, with the one item `boot`, and the follower on the copier.
pub(crate) async fn followed(bench: &Bench) -> (AttachmentId, AttachmentId, Vec<u8>) {
    let tape = record(bench, of_pw0(&[CONSOLE])).await.expect("a tape");
    bench.device.consoles()[0].receive("boot");
    recorded(bench, tape, 1).await;
    bench.served.capture().stop(&Bench::person(), None).await.expect("it records");
    let first = decoders::attach(bench, "copier", &[CONSOLE]).await.expect("it attaches").attachment;
    let second = attach_to(bench, "follower", (&role(first), "copies")).await.expect("it attaches").attachment;
    until_done(bench, 2).await;
    let copied = items(bench, "Copier");
    let [item] = copied.as_slice() else {
        panic!("one item: {copied:?}")
    };
    until_items(bench, "Follower", &[item]).await;
    (first, second, item.clone())
}

/// The sources listed with the role of `id`, each with its path and kind.
pub(crate) async fn of_role(bench: &Bench, id: AttachmentId) -> Vec<(String, SourceKind)> {
    let own = sources(bench).await.into_iter().filter(|info| info.source.role.0.as_str() == role(id));
    own.map(|info| (info.source.path.as_str().to_owned(), info.kind)).collect()
}

#[tokio::test(start_paused = true)]
async fn the_second_says_that_its_source_is_gone_and_shows_nothing_of_it() {
    let bench = Bench::new();
    let (first, second, _) = followed(&bench).await;
    detach(&bench, first).await;
    let why = until_failed(&bench, second).await;
    assert!(why.starts_with(&format!("its source {} is gone", role(first))), "{why}");
    until_items(&bench, "Follower", &[]).await;
    assert_eq!(of_role(&bench, first).await, []);
    assert_eq!(of_role(&bench, second).await, [("copies".to_owned(), SourceKind::Decoded)], "it is still attached");
    detach(&bench, second).await;
}

#[tokio::test(start_paused = true)]
async fn a_second_whose_job_was_cancelled_keeps_no_items_of_a_first_that_is_gone() {
    let bench = Bench::new();
    let tape = record(&bench, of_pw0(&[CONSOLE])).await.expect("a tape");
    bench.device.consoles()[0].receive("boot");
    recorded(&bench, tape, 1).await;
    let first = decoders::attach(&bench, "copier", &[CONSOLE]).await.expect("it attaches").attachment;
    let second = attach_to(&bench, "follower", (&role(first), "copies")).await.expect("it attaches").attachment;
    for _ in 0..TURNS_MAX {
        if !items(&bench, "Follower").is_empty() {
            break;
        }
        turn().await;
    }
    let led = format!("{}:", role(second));
    let running = jobs(&bench).await.into_iter().find(|job| job.phase.as_str().starts_with(&led)).expect("it follows");
    let session = bench.served.session();
    session.jobs().cancel(&Bench::person(), running.id).await.expect("it is cancelled");
    turn().await;
    assert_eq!(items(&bench, "Follower").len(), 1, "a cancelled job leaves what it made");
    detach(&bench, first).await;
    until_items(&bench, "Follower", &[]).await;
}

#[tokio::test(start_paused = true)]
async fn an_output_saved_with_the_project_is_a_source_when_it_is_opened_again() {
    let bench = Bench::on_files();
    let (first, second, item) = followed(&bench).await;
    let file = bench.root.path().join("chain.wwt");
    bench
        .served
        .session()
        .project()
        .save_as(&Bench::person(), at(&file))
        .await
        .expect("both decoders are saved");

    let later = Tick(WALL_ZERO.0 + 3_600_000_000_000);
    let again = Bench::on_files_again(ended(bench), [9; 16], later, Limits::default());
    again.served.session().open(&Bench::person(), at(&file)).await.expect("it opens");
    again.agent_to_front().await;
    until_items(&again, "Follower", &[&item]).await;
    assert_eq!(of_role(&again, first).await, [("copies".to_owned(), SourceKind::Decoded)], "it is attached again");
    let new = attach_to(&again, "follower", (&role(first), "copies")).await.expect("it reads the project");
    assert!(new.attachment.0 > second.0, "its number is not that of a saved one: {new:?}");
    until_items(&again, "Follower", &[&item, &item]).await;
}

/// What `refused` says.
fn why(refused: Result<Attached, CallError<SessionError>>) -> String {
    format!("{:?}", refused.expect_err("it is refused"))
}

#[tokio::test(start_paused = true)]
async fn a_cycle_other_items_and_a_chain_without_end_are_refused() {
    let bench = Bench::new();
    let first = decoders::attach(&bench, "copier", &[CONSOLE]).await.expect("it attaches").attachment;
    let own = role(AttachmentId(first.0 + 1));
    let cycle = why(attach_to(&bench, "follower", (&own, "copies")).await);
    assert!(cycle.contains("a decoder cannot read what is made of its own output"), "{cycle}");

    let other = why(attach_to(&bench, "bq769x2", (&role(first), "copies")).await);
    assert!(other.contains("takes other items than this source has"), "{other}");
    let missing = attach_to(&bench, "follower", (&role(first), "none")).await;
    assert!(matches!(missing, Err(CallError::Api(SessionError::Lookup { .. }))), "{missing:?}");

    let mut last = first;
    for _ in 1..8 {
        last = attach_to(&bench, "follower", (&role(last), "copies")).await.expect("the chain is short").attachment;
    }
    let long = why(attach_to(&bench, "follower", (&role(last), "copies")).await);
    assert!(long.contains("at most 8 decoders"), "{long}");
}
