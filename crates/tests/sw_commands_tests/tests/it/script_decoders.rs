//! A script attached as a decoder over the command API (DEC-6), in a language of the test's own: a text is `tag WORD`,
//! which gives each item back behind that word, `fill N`, which gives N items of 64 KiB for each, `loop`, which never
//! ends its first item, `late`, which never ends its `finish`, or `dies`, whose process is gone; any other does not
//! compile.

use crate::bursts::shows;
use crate::memory::{MIB, limits};
use crate::record::{TURNS_MAX, gaps, of_pw0, record, recorded, sources as refs};
use crate::sources::sources;
use crate::{Bench, TokioTasks};
use std::borrow::Cow;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use sw_api::Scopewright as _;
use sw_capture::eventfull_store::describe;
use sw_capture_api::Capture as _;
use sw_commands::Limits as Bounds;
use sw_decode_api::{About, BadParams, Decoder, DecoderKind, Input, ItemType, MakeDecoder, NotAnItem, Output, Params, Port, no_params};
use sw_library_api::{Library as _, LibraryError};
use sw_script::{Checked, Fault, FaultKind, Go, Host, Language, Limits, MadeTrack, Samples, Table, Value};
use sw_script_api::{NewScriptOwned, ScriptId, ScriptRevision, ScriptUse, Scripts as _, TextChangeOwned, TextPlace};
use sw_session_api::{
    Attached, AttachmentId, DecoderParamsOwned, JobInfoOwned, JobStateOwned, Jobs as _, Session as _, SessionError, SourceKind,
    Sources as _,
};
use sw_session_host::Tasks;
use sw_settings::MemoryFull;
use tokio::sync::Notify;
use wire_weaver::call::{BoxFuture, CallError};
use ww_api::prelude::MaxLen;
use ww_si::Count;
use ww_si::units::Item;

const CONSOLE: &str = "console[0].received";
const RECEIVED: ItemType = ItemType::linked("sw_fake_device", "Received");
/// The bytes of an item of a `fill`: the most one has.
const FILL_BYTES: usize = 65_536;
/// What each of them begins with.
const FULL: &str = "FULL";
const TEXT: ItemType = ItemType::of(&sw_items::ITEMS, "Text");

type GoOn = Arc<dyn Fn() -> Go + Send + Sync>;

/// The test's language of decoders.
#[derive(Default)]
pub(crate) struct Tags {
    /// Told when a `loop` got its first item, or a `late` is in its `finish`.
    loops: Arc<Notify>,
    /// Told when a `loop` or a `late` ended.
    ends: Arc<Notify>,
    /// How many texts it compiled.
    pub(crate) compiled: AtomicUsize,
}

/// What a text says.
#[derive(Clone)]
enum Says {
    Tag(String),
    Fill(usize),
    Loop,
    Late,
}

/// Makes the decoders of a text.
struct Maker {
    says: Says,
    go: GoOn,
    loops: Arc<Notify>,
    ends: Arc<Notify>,
}

/// A decoder at work.
struct Tagger {
    says: Says,
    go: GoOn,
    loops: Arc<Notify>,
    ends: Arc<Notify>,
    why: Option<String>,
}

impl Tagger {
    /// Loops until the host says to end.
    fn hang(&mut self) {
        self.loops.notify_one();
        while (self.go)() == Go::On {
            std::thread::yield_now();
        }
        self.why = Some("stopped".to_owned());
        self.ends.notify_one();
    }
}

impl MakeDecoder for Maker {
    fn params(&self) -> Params {
        no_params()
    }

    fn make(&self, _params: &[u8]) -> Result<Box<dyn Decoder>, BadParams> {
        Ok(Box::new(Tagger {
            says: self.says.clone(),
            go: Arc::clone(&self.go),
            loops: Arc::clone(&self.loops),
            ends: Arc::clone(&self.ends),
            why: None,
        }))
    }
}

impl Decoder for Tagger {
    fn feed(&mut self, input: Input<'_>, out: &mut dyn Output) -> Result<(), NotAnItem> {
        match &self.says {
            Says::Tag(word) => out.put("items", input.span, &[word.as_bytes(), input.item].concat()),
            Says::Fill(count) => {
                let mut item = FULL.as_bytes().to_vec();
                item.resize(FILL_BYTES, 0);
                for _ in 0..*count {
                    out.put("items", input.span, &item);
                }
            }
            Says::Loop => self.hang(),
            Says::Late => {}
        }
        Ok(())
    }

    fn gap(&mut self, _port: &str, _lost: Option<Count<Item, u64>>, _out: &mut dyn Output) {}

    fn finish(&mut self, _out: &mut dyn Output) {
        if matches!(self.says, Says::Late) {
            self.hang();
        }
    }

    fn stopped(&mut self) -> Option<String> {
        self.why.take()
    }
}

impl Language for Tags {
    fn check(&self, _text: &str, _used_as: ScriptUse, _table: &Table) -> Checked {
        Checked::default()
    }

    fn run(&self, _text: &str, _host: &Arc<dyn Host>, _limits: &Limits) -> Result<(), Fault> {
        Ok(())
    }

    fn analyse(
        &self,
        _text: &str,
        _input: &Arc<dyn Samples>,
        _settings: &Value,
        _limits: &Limits,
        _go: GoOn,
    ) -> Result<Vec<MadeTrack>, Fault> {
        Ok(Vec::new())
    }

    fn decoder(&self, name: &str, text: &str, _limits: &Limits, go: GoOn) -> Result<DecoderKind, Fault> {
        self.compiled.fetch_add(1, Ordering::AcqRel);
        if text == "dies" {
            return Err(Fault {
                kind: FaultKind::Died,
                at: None,
                message: "its process is gone".to_owned(),
            });
        }
        let says = match text.split_once(' ') {
            Some(("tag", word)) => Says::Tag(word.to_owned()),
            Some(("fill", count)) => Says::Fill(count.parse().expect("a count")),
            _ if text == "loop" => Says::Loop,
            _ if text == "late" => Says::Late,
            _ => {
                let at = Some(TextPlace { line: 3, column: 1 });
                return Err(Fault {
                    kind: FaultKind::Script,
                    at,
                    message: "not a word it knows".to_owned(),
                });
            }
        };
        let port = |name: &'static str, item: ItemType| Cow::Owned(vec![Port::linked(name, item)]);
        let about = About {
            id: Cow::Borrowed("tags"),
            name: Cow::Owned(name.to_owned()),
            description: Cow::Borrowed("A text of the test."),
            inputs: port("in", RECEIVED),
            outputs: port("items", TEXT),
            lines: &[],
        };
        let (loops, ends) = (Arc::clone(&self.loops), Arc::clone(&self.ends));
        Ok(DecoderKind::made(about, Arc::new(Maker { says, go, loops, ends })))
    }
}

/// [TokioTasks], but for the decoders' work, which gets threads of its own.
struct DecodersApart;

impl Tasks for DecodersApart {
    fn spawn(&self, name: &str, work: BoxFuture<'static, ()>) -> std::io::Result<()> {
        TokioTasks.spawn(name, work)
    }

    fn blocking(&self, name: &str, work: Box<dyn FnOnce() + Send>) -> std::io::Result<()> {
        if name == "sw-decoder" {
            std::thread::Builder::new().name(name.to_owned()).spawn(work).map(|_detached| ())
        } else {
            TokioTasks.blocking(name, work)
        }
    }
}

/// A bench whose scripts are texts of [Tags].
fn speaking() -> Bench {
    let bench = Bench::new();
    bench.commands.use_scripts(Arc::new(Tags::default()), sw_settings::ScriptsSettings::default());
    bench
}

/// Adds the decoder script `name` with `text`.
pub(crate) async fn script(bench: &Bench, name: &str, text: &str) -> ScriptId {
    let new = NewScriptOwned {
        name: MaxLen::new(name.to_owned()).expect("a short name"),
        used_as: ScriptUse::Decoder,
        text: MaxLen::new(text.to_owned()).expect("a short text"),
    };
    bench.served.scripts().create(&Bench::person(), new).await.expect("it is added")
}

/// Gives `script` the text `text` in place of the one at `base`.
async fn rewrite(bench: &Bench, script: ScriptId, base: ScriptRevision, text: &str) -> ScriptRevision {
    let change = TextChangeOwned::Whole(MaxLen::new(text.to_owned()).expect("a short text"));
    bench.served.scripts().edit(&Bench::person(), script, base, change).await.expect("it is changed")
}

/// The revision `script` has.
async fn revision(bench: &Bench, script: ScriptId) -> ScriptRevision {
    bench.served.scripts().get(&Bench::person(), script).await.expect("it is there").info.revision
}

/// Attaches `script` to the console of `pw0`.
pub(crate) async fn attach(bench: &Bench, script: ScriptId) -> Result<Attached, CallError<SessionError>> {
    let id = MaxLen::new(format!("script:{}", script.0)).expect("a short id");
    let inputs = MaxLen::new(refs("pw0", &[CONSOLE]).into_inner()).expect("one input");
    let params = DecoderParamsOwned {
        type_hash: no_params().hash,
        bytes: MaxLen::new(Vec::new()).expect("none"),
    };
    bench.served.session().sources().attach_decoder(&Bench::person(), id, inputs, params).await
}

async fn detach(bench: &Bench, id: AttachmentId) {
    bench.served.session().sources().detach_decoder(&Bench::person(), id).await.expect("it detaches");
}

/// The first word of each item that decoders called `name` made, in every run: those still written, and those that closed
/// and are shown.
fn tags(bench: &Bench, name: &str) -> Vec<String> {
    let captures = bench.commands.captures();
    let store = captures.store();
    let snapshot = store.snapshot().expect("the store is readable");
    let closed = snapshot.closed.iter().filter(|run| shows(store, **run));
    let mut items = Vec::new();
    for run in closed.chain(snapshot.runs.keys()) {
        let described = store.described(*run).expect("the run reads");
        for def in described.tracks.values().filter(|def| def.label == name) {
            let track = describe::track_def_id(def);
            let read = if let Some(live) = snapshot.runs.get(run) {
                live.tracks.get(&track).map(|track| track.items(None, store.cache()).expect("the track reads"))
            } else {
                let held = store.read_run(*run).expect("the run reads");
                Some(held.chain_of(track).items(track, None).expect("the track reads"))
            };
            items.extend(read.into_iter().flat_map(|read| read.items));
        }
    }
    let word = |payload: &[u8]| payload.iter().take_while(|byte| byte.is_ascii_uppercase()).map(|byte| char::from(*byte)).collect();
    items.iter().map(|item| word(&item.payload)).collect()
}

/// Lets the session go on until `is_so`.
async fn until(bench: &Bench, what: &str, is_so: impl Fn(&Bench) -> bool) {
    for _ in 0..TURNS_MAX {
        if is_so(bench) {
            return;
        }
        // the decoder looks for more every quarter of a second
        tokio::time::advance(Duration::from_millis(100)).await;
        tokio::task::yield_now().await;
    }
    panic!("it never came to {what}");
}

async fn jobs(bench: &Bench) -> Vec<JobInfoOwned> {
    let listed = bench.served.session().jobs().list(&Bench::person()).await;
    listed.expect("the jobs are listed").into_inner()
}

/// The first job that is as `wanted` says, once there is one.
async fn job(bench: &Bench, wanted: impl Fn(&JobInfoOwned) -> bool) -> JobInfoOwned {
    for _ in 0..TURNS_MAX {
        if let Some(job) = jobs(bench).await.into_iter().find(&wanted) {
            return job;
        }
        tokio::time::advance(Duration::from_millis(100)).await;
        tokio::task::yield_now().await;
    }
    panic!("no job came to that");
}

/// The error of `job`, when it failed.
fn error(job: &JobInfoOwned) -> &str {
    match &job.state {
        JobStateOwned::Failed { error } => error.as_str(),
        _ => "",
    }
}

async fn has_decoded_source(bench: &Bench) -> bool {
    sources(bench).await.iter().any(|info| info.kind == SourceKind::Decoded)
}

#[tokio::test(start_paused = true)]
async fn the_library_lists_the_scripts_beside_the_linked_decoders() {
    let bench = speaking();
    let script = script(&bench, "Sentences", "tag A").await;
    let library = bench.served.library();
    let listed = library.decoders(&Bench::person()).await.expect("they are listed").into_inner();
    let id = format!("script:{}", script.0);
    let info = listed.iter().find(|info| info.id.as_str() == id).expect("the script is listed");
    assert_eq!(info.name.as_str(), "Sentences");
    assert!(listed.iter().any(|info| info.id.as_str() == "copier"), "the linked ones stay: {listed:?}");

    let detail = library.decoder(&Bench::person(), info.id.clone()).await.expect("it compiles");
    assert_eq!((detail.info.id.as_str(), detail.inputs.len(), detail.outputs.len()), (id.as_str(), 1, 1));
    let unknown = MaxLen::new("script:999".to_owned()).expect("short");
    let unknown = library.decoder(&Bench::person(), unknown).await;
    assert!(matches!(unknown, Err(CallError::Api(LibraryError::UnknownDecoder))), "{unknown:?}");
}

#[tokio::test(start_paused = true)]
async fn a_script_that_does_not_compile_is_not_attached_and_says_its_line() {
    let bench = speaking();
    let script = script(&bench, "Wrong", "nonsense").await;
    let refused = attach(&bench, script).await.expect_err("it has an error");
    assert!(format!("{refused:?}").contains("line 3"), "{refused:?}");
    let gone = attach(&bench, ScriptId(999)).await;
    assert!(matches!(gone, Err(CallError::Api(SessionError::UnknownDecoder))), "{gone:?}");
}

#[tokio::test(start_paused = true)]
async fn a_new_text_decodes_again_from_the_start() {
    let bench = speaking();
    let tape = record(&bench, of_pw0(&[CONSOLE])).await.expect("a tape");
    bench.device.consoles()[0].receive("boot");
    recorded(&bench, tape, 1).await;
    let script = script(&bench, "Tags", "tag OLD").await;
    attach(&bench, script).await.expect("it attaches");
    until(&bench, "an item of the first text", |bench| tags(bench, "Tags") == ["OLD"]).await;

    rewrite(&bench, script, revision(&bench, script).await, "tag NEW").await;
    until(&bench, "the item of the new text alone", |bench| tags(bench, "Tags") == ["NEW"]).await;
}

#[tokio::test(start_paused = true)]
async fn a_text_that_no_longer_compiles_leaves_the_old_items() {
    let bench = speaking();
    let tape = record(&bench, of_pw0(&[CONSOLE])).await.expect("a tape");
    bench.device.consoles()[0].receive("boot");
    recorded(&bench, tape, 1).await;
    let script = script(&bench, "Tags", "tag OLD").await;
    attach(&bench, script).await.expect("it attaches");
    until(&bench, "an item of the first text", |bench| tags(bench, "Tags") == ["OLD"]).await;

    let broken = rewrite(&bench, script, revision(&bench, script).await, "nonsense").await;
    let failed = job(&bench, |job| error(job).contains("line 3")).await;
    assert!(error(&failed).contains("of the text before"), "{failed:?}");
    assert_eq!(tags(&bench, "Tags"), ["OLD"], "what it made stays");

    rewrite(&bench, script, broken, "tag NEW").await;
    until(&bench, "the item of the text put right", |bench| tags(bench, "Tags") == ["NEW"]).await;
    let jobs = jobs(&bench).await;
    let is_well = |job: &JobInfoOwned| matches!(job.state, JobStateOwned::Running | JobStateOwned::Done);
    assert!(jobs.iter().all(is_well), "the error of the text before is gone: {jobs:?}");
}

/// A bench in 8 MiB of RAM that drops its oldest data, so scripts add 2 MiB at most, with a recording of one item.
async fn small_and_recording() -> (Bench, sw_api_types::TapeRun) {
    let bench = Bench::in_memory_within(Bounds { memory_full: MemoryFull::DropOldest, ..limits(8 * MIB) });
    bench.commands.use_scripts(Arc::new(Tags::default()), sw_settings::ScriptsSettings::default());
    let tape = record(&bench, of_pw0(&[CONSOLE])).await.expect("a tape");
    bench.device.consoles()[0].receive("boot");
    recorded(&bench, tape, 1).await;
    (bench, tape)
}

#[tokio::test(start_paused = true)]
async fn a_decoder_that_makes_more_than_scripts_may_add_ends_and_the_recording_goes_on() {
    let (bench, tape) = small_and_recording().await;
    let script = script(&bench, "Fills", "fill 40").await;
    attach(&bench, script).await.expect("it attaches");
    job(&bench, |job| error(job).contains("may add")).await;
    assert!(tags(&bench, "Fills").is_empty(), "2.5 MiB are not written");

    bench.device.consoles()[0].receive("more");
    recorded(&bench, tape, 2).await;
}

#[tokio::test(start_paused = true)]
async fn what_a_new_text_replaces_still_counts_in_what_scripts_may_add() {
    let (bench, _) = small_and_recording().await;
    let script = script(&bench, "Fills", "fill 20").await;
    attach(&bench, script).await.expect("it attaches");
    until(&bench, "1.25 MiB of the first text", |bench| tags(bench, "Fills") == [FULL; 20]).await;

    rewrite(&bench, script, revision(&bench, script).await, "fill 21").await;
    // the store keeps the bytes of a run it hides
    job(&bench, |job| error(job).contains("may add")).await;
}

#[tokio::test(start_paused = true)]
async fn a_script_removed_is_detached() {
    let bench = speaking();
    let tape = record(&bench, of_pw0(&[CONSOLE])).await.expect("a tape");
    bench.device.consoles()[0].receive("boot");
    recorded(&bench, tape, 1).await;
    let script = script(&bench, "Tags", "tag OLD").await;
    attach(&bench, script).await.expect("it attaches");
    until(&bench, "an item", |bench| !tags(bench, "Tags").is_empty()).await;

    bench.served.scripts().remove(&Bench::person(), script).await.expect("it is removed");
    until(&bench, "no item of it", |bench| tags(bench, "Tags").is_empty()).await;
    assert!(!has_decoded_source(&bench).await, "its output is no source any more");
}

#[tokio::test(start_paused = true)]
async fn a_decoder_that_never_ends_costs_the_recording_nothing() {
    let bench = Bench::on_files_on(Arc::new(DecodersApart));
    let language = Tags::default();
    let loops = Arc::clone(&language.loops);
    bench.commands.use_scripts(Arc::new(language), sw_settings::ScriptsSettings::default());
    let tape = record(&bench, of_pw0(&[CONSOLE])).await.expect("a tape");
    let script = script(&bench, "Endless", "loop").await;
    let attached = attach(&bench, script).await.expect("it attaches");
    bench.device.consoles()[0].receive("first");
    loops.notified().await;

    for index in 0..20 {
        bench.device.consoles()[0].receive(&format!("line {index}"));
    }
    let tracks = recorded(&bench, tape, 21).await;
    assert_eq!(tracks.iter().map(Vec::len).sum::<usize>(), 21, "each line is on the tape");
    assert!(gaps(&bench, tape).iter().all(Vec::is_empty), "nothing was lost while the decoder ran");

    // the decoder is in its first item still: this ends it there
    detach(&bench, attached.attachment).await;
    assert!(!has_decoded_source(&bench).await, "it is gone");
}

/// A bench with a `late` decoder in its `finish`: its attachment, its job, and what is told once it ended.
async fn finishing() -> (Bench, AttachmentId, JobInfoOwned, Arc<Notify>) {
    let bench = Bench::on_files_on(Arc::new(DecodersApart));
    let language = Tags::default();
    let (loops, ends) = (Arc::clone(&language.loops), Arc::clone(&language.ends));
    bench.commands.use_scripts(Arc::new(language), sw_settings::ScriptsSettings::default());
    let tape = record(&bench, of_pw0(&[CONSOLE])).await.expect("a tape");
    bench.device.consoles()[0].receive("boot");
    recorded(&bench, tape, 1).await;
    let script = script(&bench, "Late", "late").await;
    let attached = attach(&bench, script).await.expect("it attaches");
    bench.served.capture().stop(&Bench::person(), None).await.expect("it records");
    loops.notified().await;
    let job = job(&bench, |job| job.path.as_str() == "session.sources.attach_decoder").await;
    (bench, attached.attachment, job, ends)
}

/// How the job `of` ended.
async fn ended(bench: &Bench, of: &JobInfoOwned) -> JobStateOwned {
    jobs(bench).await.into_iter().find(|job| job.id == of.id).expect("it is listed").state
}

#[tokio::test(start_paused = true)]
async fn a_decoder_detached_in_its_finish_is_no_failure() {
    let (bench, attachment, job, _) = finishing().await;
    detach(&bench, attachment).await;
    let state = ended(&bench, &job).await;
    assert!(matches!(state, JobStateOwned::Cancelled), "{state:?}");
}

#[tokio::test(start_paused = true)]
async fn a_job_cancelled_ends_a_finish_that_never_ends() {
    let (bench, attachment, job, ends) = finishing().await;
    bench.served.session().jobs().cancel(&Bench::person(), job.id).await.expect("it runs");
    ends.notified().await;
    // its job has ended once this is answered
    detach(&bench, attachment).await;
    let state = ended(&bench, &job).await;
    assert!(matches!(state, JobStateOwned::Cancelled), "{state:?}");
}

#[tokio::test(start_paused = true)]
async fn the_rate_tells_what_was_decoded_in_the_last_second() {
    let bench = speaking();
    let tape = record(&bench, of_pw0(&[CONSOLE])).await.expect("a tape");
    let script = script(&bench, "Tags", "tag A").await;
    let attached = attach(&bench, script).await.expect("it attaches");
    bench.device.consoles()[0].receive("boot");
    recorded(&bench, tape, 1).await;
    until(&bench, "an item", |bench| !tags(bench, "Tags").is_empty()).await;
    // the tenth of a second under way is not told yet
    tokio::time::advance(Duration::from_millis(100)).await;

    let session = bench.served.session();
    let sources = session.sources();
    let rate = sources.decoder_rate(&Bench::person(), attached.attachment).await.expect("it is attached");
    assert!(rate.decoded.get() > 0, "{rate:?}");
    assert!(rate.behind.get() < 2_000_000_000, "it keeps up: {rate:?}");

    bench.device.consoles()[0].receive("more");
    recorded(&bench, tape, 2).await;
    let rate = sources.decoder_rate(&Bench::person(), attached.attachment).await.expect("it is attached");
    assert!(rate.arrived.get() > 0, "an item came just now: {rate:?}");

    let unknown = sources.decoder_rate(&Bench::person(), AttachmentId(999)).await;
    assert!(matches!(unknown, Err(CallError::Api(SessionError::UnknownJob))), "{unknown:?}");
}

#[tokio::test(start_paused = true)]
async fn a_line_after_a_long_silence_is_not_behind() {
    let bench = speaking();
    let tape = record(&bench, of_pw0(&[CONSOLE])).await.expect("a tape");
    let script = script(&bench, "Tags", "tag A").await;
    let attached = attach(&bench, script).await.expect("it attaches");
    bench.device.consoles()[0].receive("boot");
    recorded(&bench, tape, 1).await;
    until(&bench, "an item", |bench| !tags(bench, "Tags").is_empty()).await;

    tokio::time::advance(Duration::from_secs(30)).await;
    bench.device.consoles()[0].receive("more");
    recorded(&bench, tape, 2).await;
    let session = bench.served.session();
    let rate = session.sources().decoder_rate(&Bench::person(), attached.attachment).await.expect("it is attached");
    assert!(rate.behind.get() < 2_000_000_000, "the line came just now: {rate:?}");
}

#[tokio::test(start_paused = true)]
async fn a_decoder_script_is_compiled_for_its_ports_once_a_text() {
    let bench = Bench::new();
    let tags = Arc::new(Tags::default());
    bench.commands.use_scripts(tags.clone(), sw_settings::ScriptsSettings::default());
    let of = script(&bench, "Tags", "tag A").await;
    let id = format!("script:{}", of.0);
    let ask = async || {
        let id = MaxLen::new(id.clone()).expect("a short id");
        bench.served.library().decoder(&Bench::person(), id).await
    };
    let compiled = || tags.compiled.load(Ordering::Acquire);
    let first = ask().await.expect("it compiles");
    for _ in 0..3 {
        assert_eq!(ask().await.expect("it compiles"), first, "the same again");
    }
    assert_eq!(compiled(), 1, "four asked for one text");

    let base = revision(&bench, of).await;
    let base = rewrite(&bench, of, base, "no such text").await;
    for _ in 0..3 {
        let said = format!("{:?}", ask().await.expect_err("it does not compile"));
        assert!(said.contains("line 3: not a word it knows"), "each is told: {said}");
    }
    assert_eq!(compiled(), 2, "one that does not compile neither, before it changes");

    rewrite(&bench, of, base, "dies").await;
    for _ in 0..3 {
        ask().await.expect_err("nothing ran it");
    }
    assert_eq!(compiled(), 5, "a process that died says nothing of the text");
}
