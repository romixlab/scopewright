//! A decoder attached to a source over the command API: what it makes, where its tracks show, and its end.

use crate::Bench;
use crate::marks::logged;
use crate::reads::{everything, listed, page, query, span};
use crate::record::{TURNS_MAX, of_pw0, record, recorded, sources as refs};
use crate::sources::sources;
use std::time::Duration;
use sw_api::Scopewright as _;
use sw_capture_api::Capture as _;
use sw_decode_api::{About, BadParams, Decoder, DecoderKind, Input, ItemType, NotAnItem, Output, Port, no_params};
use sw_session_api::{
    Attached, AttachmentId, DecoderParamsOwned, JobInfoOwned, JobStateOwned, Jobs as _, Session as _, SessionError, SourceKind,
    Sources as _,
};
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;
use ww_si::Count;
use ww_si::units::Item;

const RECEIVED: ItemType = ItemType::linked("sw_fake_device", "Received");
const TEXT: ItemType = ItemType::of(&sw_items::ITEMS, "Text");
const CONSOLE: &str = "console[0].received";

/// Gives each item back; crashes on one that says `crash`.
struct Copier;

impl Decoder for Copier {
    fn feed(&mut self, input: Input<'_>, out: &mut dyn Output) -> Result<(), NotAnItem> {
        assert!(!input.item.windows(5).any(|part| part == b"crash"), "the test's crash");
        out.put("copies", input.span, input.item);
        Ok(())
    }

    fn gap(&mut self, _port: &str, _lost: Option<Count<Item, u64>>, _out: &mut dyn Output) {}

    fn finish(&mut self, _out: &mut dyn Output) {}
}

fn make(_params: &[u8]) -> Result<Box<dyn Decoder>, BadParams> {
    Ok(Box::new(Copier))
}

static INPUTS: [Port; 1] = [Port::linked("in", RECEIVED)];
static OUTPUTS: [Port; 1] = [Port::linked("copies", TEXT)];

static COPIER: DecoderKind =
    DecoderKind::linked(About::linked(("copier", "Copier"), "Gives each item back.", (&INPUTS, &OUTPUTS)), no_params, make);

inventory::submit!(sw_decode::Linked(&COPIER));

/// Attaches decoder `id` to the streams of `pw0` at `paths`.
pub(crate) async fn attach(bench: &Bench, id: &str, paths: &[&str]) -> Result<Attached, CallError<SessionError>> {
    let inputs = MaxLen::new(refs("pw0", paths).into_inner()).expect("few inputs");
    let params = COPIER.params();
    let params = DecoderParamsOwned {
        type_hash: params.hash,
        bytes: MaxLen::new(params.initial).expect("short parameters"),
    };
    let id = MaxLen::new(id.to_owned()).expect("a short id");
    bench.served.session().sources().attach_decoder(&Bench::person(), id, inputs, params).await
}

async fn detach(bench: &Bench, id: AttachmentId) -> Result<(), CallError<SessionError>> {
    bench.served.session().sources().detach_decoder(&Bench::person(), id).await
}

/// The decoded sources listed, by role and path.
async fn decoded(bench: &Bench) -> Vec<(String, String, bool)> {
    let made = sources(bench).await.into_iter().filter(|info| info.kind == SourceKind::Decoded);
    made.map(|info| (info.source.role.0.as_str().to_owned(), info.source.path.as_str().to_owned(), info.live))
        .collect()
}

/// The newest job, once it is as `wanted` says.
async fn job(bench: &Bench, wanted: impl Fn(&JobInfoOwned) -> bool) -> JobInfoOwned {
    let session = bench.served.session();
    for _ in 0..TURNS_MAX {
        let jobs = session.jobs().list(&Bench::person()).await.expect("the jobs are listed").into_inner();
        if let Some(job) = jobs.into_iter().max_by_key(|job| job.id.0).filter(&wanted) {
            return job;
        }
        // the decoder looks for more every quarter of a second
        tokio::time::advance(Duration::from_millis(100)).await;
        tokio::task::yield_now().await;
    }
    let jobs = session.jobs().list(&Bench::person()).await;
    panic!("no job came to that: {jobs:?}");
}

/// The payloads on the copier's tracks, of every run of the store.
fn copies(bench: &Bench) -> Vec<Vec<u8>> {
    let captures = bench.commands.captures();
    let store = captures.store();
    let snapshot = store.snapshot().expect("the store is readable");
    let of_copier = |run: &sw_capture::RunId| {
        let described = store.described(*run).expect("the run reads");
        described.tracks.values().any(|def| def.label == COPIER.about.name)
    };
    let runs = snapshot.runs.iter().filter(|(run, _)| of_copier(run));
    runs.flat_map(|(_, run)| run.tracks.values())
        .flat_map(|track| track.items(None, store.cache()).expect("the track reads").items)
        .map(|item| item.payload)
        .collect()
}

/// How many items an agent reads on the copier's lane, and whether it is told as still written.
async fn read_on_lane(bench: &Bench) -> (usize, bool) {
    let lanes = listed(bench, everything()).await;
    let lane = lanes.iter().find(|info| info.name.starts_with(&*COPIER.about.name));
    let lane = lane.unwrap_or_else(|| panic!("the copier's lane is listed: {lanes:?}"));
    let page = page(bench, query(lane.track, span(0, 3_600_000))).await;
    (page.items.len(), lane.open)
}

#[tokio::test(start_paused = true)]
async fn an_attached_decoder_follows_a_recording_until_it_ends() {
    let bench = Bench::new();
    let tape = record(&bench, of_pw0(&[CONSOLE])).await.expect("a tape");
    bench.device.consoles()[0].receive("boot");
    let first = recorded(&bench, tape, 1).await.remove(0).remove(0).1;

    let attached = attach(&bench, "copier", &[CONSOLE]).await.expect("it attaches");
    assert!(attached.job.is_some(), "it decodes what is recorded already");
    let role = format!("decoder-{}", attached.attachment.0);
    assert_eq!(decoded(&bench).await, [(role, "copies".to_owned(), false)]);
    job(&bench, |job| job.phase.as_str().ends_with("following live")).await;
    while copies(&bench).is_empty() {
        job(&bench, |job| job.state == JobStateOwned::Running).await;
        tokio::time::advance(Duration::from_millis(100)).await;
        tokio::task::yield_now().await;
    }
    assert_eq!(copies(&bench), [first], "the item is decoded though none follows");
    assert_eq!(read_on_lane(&bench).await, (1, true), "its lane reads while it decodes");
    assert_eq!(crate::defined::undefined(&bench), ["sw_items::Text"], "only the type the test's decoder makes up");

    bench.served.capture().stop(&Bench::person(), None).await.expect("it records");
    job(&bench, |job| job.state == JobStateOwned::Done).await;
    assert_eq!(read_on_lane(&bench).await, (1, false), "and once it is done");
    detach(&bench, attached.attachment).await.expect("it detaches");
}

#[tokio::test(start_paused = true)]
async fn a_detached_decoder_takes_its_tracks_along() {
    let bench = Bench::new();
    let attached = attach(&bench, "copier", &[CONSOLE]).await.expect("a live source needs no recording");
    assert_eq!(attached.job, None, "nothing is recorded yet");
    record(&bench, of_pw0(&[CONSOLE])).await.expect("a tape");
    job(&bench, |job| job.state == JobStateOwned::Running).await;

    detach(&bench, attached.attachment).await.expect("it detaches");
    assert_eq!(decoded(&bench).await, []);
    assert_eq!(copies(&bench), Vec::<Vec<u8>>::new());
    job(&bench, |job| job.state == JobStateOwned::Cancelled).await;
    let again = detach(&bench, attached.attachment).await;
    assert!(matches!(again, Err(CallError::Api(SessionError::UnknownJob))), "{again:?}");
}

#[tokio::test(start_paused = true)]
async fn a_decoder_that_crashes_fails_its_job_and_the_recording_goes_on() {
    let bench = Bench::new();
    let tape = record(&bench, of_pw0(&[CONSOLE])).await.expect("a tape");
    attach(&bench, "copier", &[CONSOLE]).await.expect("it attaches");
    bench.device.consoles()[0].receive("crash");
    let failed = job(&bench, |job| job.state != JobStateOwned::Running).await;
    assert!(format!("{:?}", failed.state).contains("the decoder crashed"), "{:?}", failed.state);
    bench.device.consoles()[0].receive("after");
    recorded(&bench, tape, 2).await;
}

#[tokio::test(start_paused = true)]
async fn what_cannot_be_decoded_is_refused() {
    let bench = Bench::new();
    let unknown = attach(&bench, "morse", &[CONSOLE]).await;
    assert!(matches!(unknown, Err(CallError::Api(SessionError::UnknownDecoder))), "{unknown:?}");
    let missing = attach(&bench, "copier", &["console[9].received"]).await;
    assert!(matches!(missing, Err(CallError::Api(SessionError::Lookup { .. }))), "{missing:?}");
    let two = attach(&bench, "copier", &[CONSOLE, CONSOLE]).await;
    assert!(matches!(two, Err(CallError::Common(_))), "{two:?}");
    assert_eq!(decoded(&bench).await, [], "nothing stays attached");
}

#[tokio::test(start_paused = true)]
async fn a_missing_worker_is_told_once() {
    let bench = Bench::new();
    let told = logged("decoder.in_app", async {
        for _ in 0..2 {
            attach(&bench, "copier", &[CONSOLE]).await.expect("it runs in the app");
        }
    });
    assert_eq!(told.await, 1, "for both decoders");
}
