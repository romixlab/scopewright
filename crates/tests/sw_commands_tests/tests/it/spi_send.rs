//! Transfers sent on an SPI bus of a device (SPI-3): each stands on the bus's SPI track with what came back or the error, and
//! nothing but a transfer does.

use crate::Bench;
use crate::project::at;
use crate::reads::{everything, listed, page, query, span};
use crate::record::{TURNS_MAX, sources};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;
use sw_actors_api::Actors as _;
use sw_api::Scopewright as _;
use sw_api_types::{AnswerOwned, SourceRefOwned};
use sw_capture_api::{TrackFilterOwned, TrackKind};
use sw_decode_api::{About, BadParams, Decoder, DecoderKind, Input, ItemType, NotAnItem, Output, Port, no_params};
use sw_fake_logic::FakeProbe;
use sw_session_api::{DecoderParamsOwned, Session as _, Sources as _};
use wire_weaver::CallContext;
use wire_weaver::by_path::{ByPath, PathAnswer, PathOp, encode};
use wire_weaver::call::{BoxFuture, Error, ItemStream};
use wire_weaver::slot::MountBackend;
use wire_weaver::ww_api::mount::MountPresenceOwned;
use ww_api::prelude::MaxLen;
use ww_self::ApiBundleOwned;
use ww_si::Count;
use ww_si::units::Item;
use ww_spi::{BitOrder, Bytes, CsMode, Fixed, Hertz, MAX_OPS, SPI_MAX, Second, SpiConfig, SpiError, SpiMode, SpiOpOwned, SpiRole};

/// The bytes of one call.
type Data = MaxLen<Vec<u8>, { SPI_MAX.get() as usize }>;

/// A bench with the probe `device` as `la0`.
struct Probed<D> {
    bench: Bench,
    device: Arc<D>,
    index: u32,
}

impl<D: MountBackend + 'static> Probed<D> {
    fn on(bench: Bench, device: D) -> Self {
        let device = Arc::new(device);
        let index = bench.commands.mount("la0", device.clone()).expect("la0 is a role");
        Self { bench, device, index }
    }

    /// Calls `method` of `spi[bus]` with the argument bytes `args`, as the caller of `cx`.
    async fn call(&self, cx: &CallContext, (bus, method): (u32, &str), args: Vec<u8>) -> Result<Vec<u8>, Error> {
        let path = path(&*self.device, bus, method);
        self.bench.served.devices(cx, self.index).await?.call(cx, &path, args).await
    }

    /// The person's call of `method` of `spi[0]`, which the device answers.
    async fn send(&self, method: &str, args: Vec<u8>) {
        self.call(&Bench::person(), (0, method), args).await.expect("the device answers");
    }

    /// The transfers on the track of the bus at `path`, a line each; none without a track.
    async fn lines(&self, path: &str) -> Vec<String> {
        lines(&self.bench, path).await
    }
}

impl Probed<FakeProbe> {
    fn new() -> Self {
        Self::on(Bench::new(), FakeProbe::new())
    }
}

/// The item path of `method` of `spi[bus]` of `device`.
fn path(device: &dyn MountBackend, bus: u32, method: &str) -> Vec<u32> {
    let api = device.api().expect("the fake has a model");
    let spi = api.root.items.iter().find(|item| item.ident == "spi").expect("its buses");
    let Ok(level) = spi.get_as_level(&api) else {
        panic!("the buses serve a trait")
    };
    let method = level.items.iter().find(|item| item.ident == method).expect("a method of the bus");
    vec![spi.id.0, bus, method.id.0]
}

fn bytes(data: &[u8]) -> Data {
    MaxLen::new(data.to_vec()).expect("short")
}

/// The arguments of a `transfer` or a `write` of `data`.
fn data(data: &[u8]) -> Vec<u8> {
    encode(&bytes(data)).expect("the arguments serialize")
}

/// The arguments of a `transaction` of `ops`.
fn ops(ops: Vec<SpiOpOwned>) -> Vec<u8> {
    encode(&MaxLen::<_, MAX_OPS>::new(ops).expect("few operations")).expect("the arguments serialize")
}

fn bus(path: &str) -> SourceRefOwned {
    sources("la0", &[path]).into_inner().remove(0)
}

async fn lines(bench: &Bench, path: &str) -> Vec<String> {
    let filter = TrackFilterOwned { source: Some(bus(path)), ..everything() };
    let mut lines = Vec::new();
    for track in listed(bench, filter).await {
        // beside the track of another bus, the name tells which bus it is
        let is_named = ["SPI".to_owned(), format!("SPI (bus={path})")].contains(&track.name.to_string());
        assert!(is_named && track.kind == TrackKind::Spans, "{track:?}");
        let page = page(bench, query(track.track, span(0, 3_600_000))).await;
        lines.extend(page.items.iter().map(|item| item.line.to_string()));
    }
    lines
}

#[tokio::test(start_paused = true)]
async fn a_transfer_stands_on_its_bus_with_what_came_back() {
    let probed = Probed::new();
    probed.device.buses()[0].answer(&[0xFF, 0xEF]);
    probed.send("transfer", data(&[0x9F, 0])).await;
    probed.send("write", data(&[6])).await;
    probed.call(&Bench::person(), (1, "transfer"), data(&[0xAA])).await.expect("the device answers");

    assert_eq!(probed.device.buses()[0].sent(), [vec![0x9F, 0], vec![6]]);
    assert_eq!(probed.lines("spi[0]").await, ["out 9F 00, in FF EF", "out 06"]);
    assert_eq!(probed.lines("spi[1]").await, ["out AA, in FF"], "each bus has its own track");
    let paths: Vec<String> = probed.bench.acts().await.iter().map(|act| act.path.to_string()).collect();
    let sent = [
        "devices.la0.spi[0].transfer",
        "devices.la0.spi[0].write",
        "devices.la0.spi[1].transfer",
    ];
    assert_eq!(paths, sent, "each is an act of the person");
    assert_eq!(probed.device.buses()[0].changes_asked(), 0, "a send configures nothing");
    assert_eq!(crate::defined::undefined(&probed.bench), [""; 0], "every type is defined in its run");
}

#[tokio::test(start_paused = true)]
async fn a_transaction_is_one_transfer_of_its_operations() {
    let probed = Probed::new();
    probed.device.buses()[0].answer(&[0, 0xA, 0xB]);
    let operations = vec![
        SpiOpOwned::Write(bytes(&[3])),
        SpiOpOwned::Delay(Second::micro(5_u8)),
        SpiOpOwned::Read(Bytes::new(2)),
    ];
    probed.send("transaction", ops(operations)).await;
    assert_eq!(probed.lines("spi[0]").await, ["out 03, in 0A 0B"]);
}

#[tokio::test(start_paused = true)]
async fn a_transfer_the_bus_refuses_keeps_its_error() {
    let probed = Probed::new();
    // together one byte more than an answer holds
    let operations = vec![SpiOpOwned::Read(SPI_MAX), SpiOpOwned::Transfer(bytes(&[1]))];
    probed.send("transaction", ops(operations)).await;
    assert_eq!(probed.lines("spi[0]").await, [format!("out 01: failed: {}", SpiError::BufferTooBig)]);
}

/// The agent's `transfer` of one byte on `spi[0]`, running on its own task.
fn agent_sends(probed: &Probed<FakeProbe>) -> tokio::task::JoinHandle<Result<Vec<u8>, Error>> {
    let (served, index) = (Arc::clone(&probed.bench.served), probed.index);
    let at = path(&*probed.device, 0, "transfer");
    tokio::spawn(async move {
        let cx = Bench::agent();
        served.devices(&cx, index).await?.call(&cx, &at, data(&[7])).await
    })
}

#[tokio::test(start_paused = true)]
async fn an_agents_transfer_waits_for_the_person() {
    let probed = Probed::new();
    let call = agent_sends(&probed);
    let approval = probed.bench.pending().await.remove(0);
    assert_eq!(approval.path.as_str(), "devices.la0.spi[0].transfer");
    assert!(probed.device.buses()[0].sent().is_empty(), "nothing goes out before the answer");
    probed.bench.approve_next().await;
    call.await.expect("the task ends").expect("the person said yes");
    assert_eq!(probed.device.buses()[0].sent(), [[7]]);
    assert_eq!(probed.lines("spi[0]").await, ["out 07, in FF"]);
    let acts = probed.bench.acts().await;
    let [act] = acts.as_slice() else { panic!("one act: {acts:?}") };
    assert_eq!((act.actor, act.approver), (Bench::agent_id(), Some(Bench::person_id())));
}

#[tokio::test(start_paused = true)]
async fn a_transfer_the_person_refuses_never_goes_out() {
    let probed = Probed::new();
    let call = agent_sends(&probed);
    let approval = probed.bench.pending().await.remove(0);
    let no = AnswerOwned::Refuse { why: MaxLen::default() };
    let actors = probed.bench.served.actors();
    actors.answer(&Bench::person(), approval.id, no).await.expect("the person answers");
    call.await.expect("the task ends").expect_err("the person said no");
    // the same question is not put again for a time: the call is refused without one
    agent_sends(&probed).await.expect("the task ends").expect_err("the refusal holds");
    assert!(probed.device.buses()[0].sent().is_empty(), "nothing went out");
    assert!(probed.lines("spi[0]").await.is_empty(), "a refused call made no transfer");
}

/// The settings of a bus with words of `word` bits.
fn config(word: u8) -> SpiConfig {
    SpiConfig {
        role: SpiRole::Master,
        freq: Hertz::mega(1_u32),
        mode: SpiMode::Mode0,
        bit_order: BitOrder::MsbFirst,
        word: Fixed::new(word),
        cs: CsMode::Auto,
        io_level: None,
    }
}

/// A probe whose buses take each configuration as it is asked for.
struct Configurable(FakeProbe);

impl ByPath for Configurable {
    fn api(&self) -> Option<Arc<ApiBundleOwned>> {
        self.0.api()
    }

    fn request<'a>(&'a self, cx: &'a CallContext, at: &'a [u32], op: PathOp) -> BoxFuture<'a, Result<PathAnswer, Error>> {
        if at == path(&self.0, 0, "configure") {
            // the settings are the only argument, and the answer when they are taken
            let set = encode(&Ok::<_, SpiError>(config(16)));
            return Box::pin(core::future::ready(set.map(PathAnswer::Bytes)));
        }
        self.0.request(cx, at, op)
    }
}

impl MountBackend for Configurable {
    fn presence(&self) -> MountPresenceOwned {
        self.0.presence()
    }

    fn presence_changes(&self) -> ItemStream<MountPresenceOwned> {
        self.0.presence_changes()
    }
}

#[tokio::test(start_paused = true)]
async fn a_configuration_makes_no_transfer_and_tells_the_size_of_a_word() {
    let probed = Probed::on(Bench::new(), Configurable(FakeProbe::new()));
    probed.device.0.buses()[0].answer(&[0x78, 0x56]);
    probed.send("transfer", data(&[0x34, 0x12])).await;
    probed.send("configure", encode(&config(16)).expect("the settings serialize")).await;
    probed.send("transfer", data(&[0x34, 0x12])).await;
    let told = ["out 34 12, in 78 56", "out 1234, in 5678"];
    assert_eq!(probed.lines("spi[0]").await, told, "bytes until the size of a word is known");
}

#[tokio::test(start_paused = true)]
async fn chip_select_and_a_refused_configuration_make_no_transfer() {
    let probed = Probed::new();
    let person = Bench::person();
    for (method, args) in [("set_cs", encode(&true)), ("configure", encode(&config(16)))] {
        let refused = probed.call(&person, (0, method), args.expect("the arguments serialize")).await;
        assert!(refused.is_err(), "the fake takes neither");
    }
    assert_eq!(probed.device.buses()[0].changes_asked(), 2);
    assert!(probed.lines("spi[0]").await.is_empty());
    probed.send("transfer", data(&[1, 2])).await;
    assert_eq!(probed.lines("spi[0]").await, ["out 01 02, in FF FF"], "the words stay bytes");
}

const TRANSFER: ItemType = ItemType::of(&sw_items::ITEMS, "SpiTransfer");

/// Gives each transfer back.
struct Repeater;

impl Decoder for Repeater {
    fn feed(&mut self, input: Input<'_>, out: &mut dyn Output) -> Result<(), NotAnItem> {
        out.put("again", input.span, input.item);
        Ok(())
    }

    fn gap(&mut self, _port: &str, _lost: Option<Count<Item, u64>>, _out: &mut dyn Output) {}

    fn finish(&mut self, _out: &mut dyn Output) {}
}

fn repeater(_params: &[u8]) -> Result<Box<dyn Decoder>, BadParams> {
    Ok(Box::new(Repeater))
}

static INPUTS: [Port; 1] = [Port::linked("transfers", TRANSFER)];
static OUTPUTS: [Port; 1] = [Port::linked("again", TRANSFER)];

static REPEATER: DecoderKind = DecoderKind::linked(
    About::linked(("repeater", "Repeater"), "Gives each transfer back.", (&INPUTS, &OUTPUTS)),
    no_params,
    repeater,
);

inventory::submit!(sw_decode::Linked(&REPEATER));

/// The items on the repeater's lane, a line each, once it has some.
async fn repeated(bench: &Bench) -> Vec<String> {
    for _ in 0..TURNS_MAX {
        let lanes = listed(bench, everything()).await;
        if let Some(lane) = lanes.iter().find(|info| info.name.starts_with(&*REPEATER.about.name)) {
            let page = page(bench, query(lane.track, span(0, 3_600_000))).await;
            if !page.items.is_empty() {
                return page.items.iter().map(|item| item.line.to_string()).collect();
            }
        }
        tokio::time::advance(Duration::from_millis(100)).await;
        tokio::task::yield_now().await;
    }
    panic!("the decoder made nothing");
}

#[tokio::test(start_paused = true)]
async fn the_track_of_a_bus_is_the_source_of_a_decoder() {
    let probed = Probed::new();
    probed.send("transfer", data(&[0x9F])).await;
    let params = REPEATER.params();
    let params = DecoderParamsOwned {
        type_hash: params.hash,
        bytes: MaxLen::new(params.initial).expect("short parameters"),
    };
    let inputs = MaxLen::new(vec![bus("spi[0]")]).expect("one input");
    let id = MaxLen::new("repeater".to_owned()).expect("a short id");
    let of = probed.bench.served.session();
    of.sources().attach_decoder(&Bench::person(), id, inputs, params).await.expect("it attaches");
    assert_eq!(repeated(&probed.bench).await, ["out 9F, in FF"]);
}

#[tokio::test(start_paused = true)]
async fn a_bus_reads_as_before_the_save() {
    let kept = tempfile::tempdir().expect("a folder that outlives the bench");
    let probed = Probed::on(Bench::on_files(), FakeProbe::new());
    probed.send("transfer", data(&[0x9F])).await;
    let (bench, _) = crate::closed::reopened(probed.bench, &kept.path().join("bus.wwt")).await;
    let filter = TrackFilterOwned { source: Some(bus("spi[0]")), ..everything() };
    let tracks = listed(&bench, filter).await;
    assert_eq!(tracks.iter().map(|track| track.name.as_str()).collect::<Vec<_>>(), ["SPI"]);
}

/// A project of before there were SPI tracks opens, and takes one.
#[tokio::test(start_paused = true)]
async fn an_older_project_takes_the_track_of_a_bus() {
    let kept = tempfile::tempdir().expect("a folder that outlives the bench");
    let file = kept.path().join("0.37.wwt");
    std::fs::copy(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/project-0.37.wwt"), &file).expect("copied");
    let probed = Probed::on(Bench::on_files(), FakeProbe::new());
    probed.bench.served.session().open(&Bench::person(), at(&file)).await.expect("opened");
    probed.bench.agent_to_front().await;
    let before = listed(&probed.bench, everything()).await.len();
    assert!(before > 0, "it holds the streams recorded then");
    probed.send("transfer", data(&[0x9F])).await;
    assert_eq!(probed.lines("spi[0]").await, ["out 9F, in FF"]);
    assert!(listed(&probed.bench, everything()).await.len() > before, "what was recorded stays");
}
