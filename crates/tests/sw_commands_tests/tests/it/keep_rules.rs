//! The keep rules over the command API (REC-27), against the fake Portwright: what a rule says, what it refuses, and a recording whose
//! old data goes once a decoder read it, but for what lies around an error it found.

use crate::Bench;
use crate::decoders::attach;
use crate::record::{of_pw0, record, recorded};
use crate::session::refused;
use std::time::Duration;
use sw_api::Scopewright as _;
use sw_api_types::{EntryRef, LookupError, SessionTime, TapeRun, TimeRange, TrackId};
use sw_capture::eventfull_store::{KeepHole, KeepHoleWhy};
use sw_capture_api::Capture as _;
use sw_decode_api::{About, BadParams, Decoder, DecoderKind, Input, ItemType, NotAnItem, Output, Port, no_params};
use sw_decode_uart_lines::CHARACTERS;
use sw_fake_device::ReceivedOwned;
use sw_session_api::{
    History as _, KEEP_KEPT_DEFAULT, KEEP_MARGIN_MAX, KEEP_WAIT_DEFAULT, KeepAroundOwned, KeepDisk, KeepFull, KeepHeldOwned, KeepHung,
    KeepItemsOwned, KeepRuleInfoOwned, KeepRuleOwned, KeepRules as _, KeepWorks, KeptByHand, KeptByOwned, KeptStretchInfoOwned,
    Project as _, Session as _, SessionError, Sources as _,
};
use wire_weaver::call::CallError;
use ww_api::prelude::{DeserializeShrinkWrapOwned as _, MaxLen, SerializeShrinkWrapOwned as _};
use ww_si::units::Item;
use ww_si::{Count, Nanos};
use ww_uart::{RxChunkOwned, RxFlags};

pub(crate) const CONSOLE: &str = "console[0].received";
/// What a chunk starts with that the decoder finds wrong.
const WRONG: &str = "wrong";
/// Bytes of a chunk of text; one comes each [STEP].
const CHUNK: usize = 32 << 10;
pub(crate) const STEP: Duration = Duration::from_millis(12);
/// Looks at what is kept before a test gives up.
const LOOKS_MAX: usize = 100;
/// The chunks of a recording that lets go of data: 50 MiB over 19 s.
const CHUNKS: u64 = 1_600;
/// The one of them that is wrong, 6 s in.
const WRONG_ONE: u64 = 500;
/// How much the rule keeps before and after an error.
const MARGIN: Nanos<i64> = Nanos::new(100_000_000);

/// Tells each chunk that starts with [WRONG] as a character with a framing error.
struct Finder;

impl Decoder for Finder {
    fn feed(&mut self, input: Input<'_>, out: &mut dyn Output) -> Result<(), NotAnItem> {
        let Ok(chunk) = ReceivedOwned::from_ww_bytes_owned(input.item) else {
            return Ok(());
        };
        if chunk.text.starts_with(WRONG) {
            let flags = RxFlags {
                parity_error: false,
                framing_error: true,
                overrun: false,
                break_detected: false,
            };
            let bytes = MaxLen::new(b"?".to_vec()).expect("one byte");
            let found = RxChunkOwned { end: None, flags: Some(flags), bytes };
            out.put(&CHARACTERS.name, input.span, &found.to_ww_bytes_owned().expect("it encodes"));
        }
        Ok(())
    }

    fn gap(&mut self, _port: &str, _lost: Option<Count<Item, u64>>, _out: &mut dyn Output) {}

    fn finish(&mut self, _out: &mut dyn Output) {}
}

fn make(_params: &[u8]) -> Result<Box<dyn Decoder>, BadParams> {
    Ok(Box::new(Finder))
}

static INPUTS: [Port; 1] = [Port::linked("in", ItemType::linked("sw_fake_device", "Received"))];
static OUTPUTS: [Port; 1] = [CHARACTERS];

static FINDER: DecoderKind =
    DecoderKind::linked(About::linked(("finder", "Finder"), "Finds the wrong chunks.", (&INPUTS, &OUTPUTS)), no_params, make);

inventory::submit!(sw_decode::Linked(&FINDER));

/// A rule that holds the newest 4 MiB, and [MARGIN] around each error.
pub(crate) fn rule() -> KeepRuleOwned {
    let errors = KeepAroundOwned {
        items: KeepItemsOwned::Errors,
        on: None,
        before: MARGIN,
        after: MARGIN,
    };
    KeepRuleOwned {
        age: None,
        bytes: Some(Count::new(4 << 20)),
        wait_max: KEEP_WAIT_DEFAULT,
        kept_max: KEEP_KEPT_DEFAULT,
        around: MaxLen::new(vec![errors]).expect("one"),
        hung: KeepHung::DropAndTell,
        full: KeepFull::KeepFirst,
        overview: true,
        disk: KeepDisk::KeptWhileRecording,
    }
}

pub(crate) async fn listed(bench: &Bench) -> Vec<KeepRuleInfoOwned> {
    bench.served.session().keep_rules().list(&Bench::person()).await.expect("listed").into_inner()
}

pub(crate) async fn set(bench: &Bench, track: TrackId, rule: KeepRuleOwned) -> Result<(), CallError<SessionError>> {
    bench.served.session().keep_rules().set(&Bench::person(), track, rule).await
}

async fn keep(bench: &Bench, track: TrackId, (from, to): (i64, i64)) -> Result<KeptByHand, CallError<SessionError>> {
    let at = |time: i64| SessionTime::new(Nanos::new(time));
    let range = TimeRange::new(at(from), at(to)).expect("a range");
    let why = MaxLen::new("it looked odd".to_owned()).expect("short");
    bench.served.session().keep_rules().keep(&Bench::person(), track, range, Some(why)).await
}

/// The one track of the run `tape`.
fn track_of(bench: &Bench, tape: TapeRun) -> TrackId {
    let snapshot = bench.commands.captures().store().snapshot().expect("the store is readable");
    *snapshot.runs[&tape.run].tracks.keys().next().expect("one track")
}

/// The track of the console, recorded once for a moment: a rule needs a track to be of.
pub(crate) async fn known_track(bench: &Bench) -> TrackId {
    let tape = record(bench, of_pw0(&[CONSOLE])).await.expect("it records");
    bench.device.consoles()[0].receive("hello");
    recorded(bench, tape, 1).await;
    bench.served.capture().stop(&Bench::person(), None).await.expect("it records");
    track_of(bench, tape)
}

/// The text of the chunk `n`, which does not pack well.
pub(crate) fn text(n: u64) -> String {
    let mut state = n.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
    let letters = core::iter::repeat_with(|| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        // '0' to 'o'
        char::from(b'0' + (state.to_le_bytes()[0] & 0x3f))
    });
    let start = if n == WRONG_ONE { WRONG } else { "" };
    start.chars().chain(letters).take(CHUNK).collect()
}

/// Has the device send [CHUNKS], and answers when the wrong one came. Time goes on only once all that came is recorded and read: the
/// paused clock moves when every task waits.
async fn send_all(bench: &Bench) -> i64 {
    let mut wrong_at = 0;
    for n in 0..CHUNKS {
        if n == WRONG_ONE {
            wrong_at = bench.commands.now().raw();
        }
        bench.device.consoles()[0].receive(&text(n));
        tokio::time::sleep(STEP).await;
    }
    wrong_at
}

/// What the one rule holds, which is at work.
async fn held(bench: &Bench) -> KeepHeldOwned {
    let [info] = listed(bench).await.try_into().expect("one rule");
    assert_eq!(info.works, KeepWorks::Now, "{info:?}");
    info.held.expect("it records")
}

/// What the clock of the run `tape` is behind session time.
fn shift(bench: &Bench, tape: TapeRun) -> i64 {
    let place = bench.commands.captures().place_of(tape.run).expect("the store is readable");
    place.expect("a recording has a place").at.zero().0
}

/// The holes that the rule left in `track` of `tape`, on the clock of its run.
fn holes(bench: &Bench, (tape, track): (TapeRun, TrackId)) -> Vec<KeepHole> {
    bench.commands.captures().store().dropped_by_rules(tape.run, track)
}

#[tokio::test(start_paused = true)]
async fn the_old_data_goes_but_for_what_lies_around_an_error() {
    let bench = Bench::new();
    let track = known_track(&bench).await;
    set(&bench, track, rule()).await.expect("set");
    attach(&bench, "finder", &[CONSOLE]).await.expect("it attaches");
    let tape = record(&bench, of_pw0(&[CONSOLE])).await.expect("it records");
    assert_eq!(track_of(&bench, tape), track, "the same track in each recording");
    let held_by = bench.commands.captures().store().keep_rule((tape.run, track)).expect("at work");
    assert_eq!(held_by.around.len(), 1, "the store knows of the errors too, for the decoders of programs");
    assert_eq!(bench.commands.keep_readers(track), ["decoder-1 Finder"], "whose errors count");
    let wrong_at = send_all(&bench).await;

    let gone = holes(&bench, (tape, track));
    assert!(
        gone.iter().all(|hole| matches!(hole.why, KeepHoleWhy::PastWindow(_))),
        "nothing went unread: {gone:?}"
    );
    let shift = shift(&bench, tape);
    let (from, to) = (wrong_at - shift - MARGIN.get(), wrong_at - shift + MARGIN.get());
    assert!(gone.iter().any(|hole| hole.span.end().0 <= from), "what was before it went: {gone:?}");
    assert!(gone.iter().any(|hole| hole.span.start().0 > to), "and what came after: {gone:?}");
    let is_near = |hole: &KeepHole| hole.span.start().0 <= to && hole.span.end().0 > from;
    assert!(!gone.iter().any(is_near), "all around the error is there: {gone:?}");

    let held = held(&bench).await;
    assert_eq!(
        (held.run, held.stretches.get(), held.unread.get(), held.not_kept.get()),
        (tape.run, 1, 0, 0),
        "{held:?}"
    );
    assert!(held.dropped.get() > 20 << 20 && held.kept.get() > 0, "{held:?}");
    let readers: Vec<&str> = held.readers.iter().map(|reader| reader.name.as_str()).collect();
    assert_eq!(readers, ["decoder-1 Finder"]);

    // by hand: the last second is there still, the first one is not
    let now = bench.commands.now().raw();
    let kept = keep(&bench, track, (now - 1_000_000_000, now)).await.expect("at work");
    assert!(kept.is_kept && kept.gone.get() == 0, "{kept:?}");
    let early = gone.first().expect("some went").span;
    let kept = keep(&bench, track, (early.start().0 + shift, early.end().0 + shift)).await.expect("at work");
    assert!(kept.gone.get() > 0, "it says that it is gone: {kept:?}");
}

#[tokio::test(start_paused = true)]
async fn a_rule_set_while_it_records_begins_with_the_next_recording() {
    let bench = Bench::new();
    let tape = record(&bench, of_pw0(&[CONSOLE])).await.expect("it records");
    bench.device.consoles()[0].receive("hello");
    recorded(&bench, tape, 1).await;
    let track = track_of(&bench, tape);
    let by_hand = keep(&bench, track, (0, 1)).await.expect_err("no rule, so nothing goes that could be kept");
    assert!(by_hand.to_string().contains("no keep rule"), "{by_hand}");
    set(&bench, track, rule()).await.expect("set");
    let works = |infos: Vec<KeepRuleInfoOwned>| infos.into_iter().map(|info| info.works).collect::<Vec<_>>();
    assert_eq!(works(listed(&bench).await), [KeepWorks::AfterThisRecording]);
    bench.served.capture().stop(&Bench::person(), None).await.expect("it records");
    assert_eq!(works(listed(&bench).await), [KeepWorks::NextRecording]);
    record(&bench, of_pw0(&[CONSOLE])).await.expect("it records");
    // what the console said before comes again at each opening
    tokio::time::sleep(STEP).await;
    assert_eq!(works(listed(&bench).await), [KeepWorks::Now]);
    assert_eq!(holes(&bench, (tape, track)), [], "the recording before stays whole");
}

#[tokio::test(start_paused = true)]
async fn a_rule_is_told_as_it_was_set_and_undone_as_any_edit() {
    let bench = Bench::new();
    let track = known_track(&bench).await;
    assert!(listed(&bench).await.is_empty(), "off until a person sets one");
    let other = KeepRuleOwned {
        age: Some(Nanos::new(60_000_000_000)),
        hung: KeepHung::StopRecording,
        full: KeepFull::KeepNewest,
        overview: false,
        disk: KeepDisk::Nothing,
        ..rule()
    };
    set(&bench, track, rule()).await.expect("set");
    set(&bench, track, other.clone()).await.expect("changed");
    let rules = |infos: Vec<KeepRuleInfoOwned>| infos.into_iter().map(|info| (info.track, info.rule)).collect::<Vec<_>>();
    assert_eq!(rules(listed(&bench).await), [(track, other)]);
    let (cx, session) = (Bench::person(), bench.served.session());
    session.history().undo(&cx).await.expect("the change");
    assert_eq!(rules(listed(&bench).await), [(track, rule())]);
    session.keep_rules().clear(&cx, track).await.expect("cleared");
    assert!(listed(&bench).await.is_empty());
    session.history().undo(&cx).await.expect("the clearing");
    assert_eq!(rules(listed(&bench).await), [(track, rule())], "an undo brings the rule back");
}

#[tokio::test(start_paused = true)]
async fn what_is_no_rule_is_refused() {
    let bench = Bench::new();
    let track = known_track(&bench).await;
    let lookup = LookupError::UnknownTrack;
    assert_eq!(refused(set(&bench, TrackId(1), rule()).await), Some(SessionError::Lookup { lookup }));
    let around = |around: KeepAroundOwned| KeepRuleOwned { around: MaxLen::new(vec![around]).expect("one"), ..rule() };
    let errors = |on, before| KeepAroundOwned { items: KeepItemsOwned::Errors, on, before, after: MARGIN };
    let markers = KeepAroundOwned { items: KeepItemsOwned::Markers, ..errors(Some(track), MARGIN) };
    for (wrong, why) in [
        (KeepRuleOwned { bytes: None, ..rule() }, "a time or a size"),
        (KeepRuleOwned { bytes: Some(Count::new(0)), ..rule() }, "more than 0"),
        (KeepRuleOwned { wait_max: Count::new(0), ..rule() }, "wait_max"),
        (around(errors(None, Nanos::new(-1))), "at least 0"),
        (around(errors(None, Nanos::new(KEEP_MARGIN_MAX.get() + 1))), "at most an hour"),
        (around(errors(Some(track), MARGIN)), "the track of a decoder"),
        (around(markers), "on no track"),
    ] {
        let error = set(&bench, track, wrong).await.expect_err(why);
        assert!(error.to_string().contains(why), "{error}");
    }
    assert!(listed(&bench).await.is_empty());
}

/// Only what was recorded takes a rule: what a decoder made stays whole.
#[tokio::test(start_paused = true)]
async fn the_track_of_a_decoder_takes_no_rule() {
    let bench = Bench::new();
    let raw = known_track(&bench).await;
    let attached = attach(&bench, "finder", &[CONSOLE]).await.expect("it attaches");
    record(&bench, of_pw0(&[CONSOLE])).await.expect("it records");
    bench.device.consoles()[0].receive(WRONG);
    tokio::time::sleep(Duration::from_secs(1)).await;
    let lanes = crate::reads::listed(&bench, crate::reads::everything()).await;
    let made = lanes
        .iter()
        .map(|lane| lane.track.track)
        .find(|track| *track != raw)
        .expect("the lane of the decoder");
    let error = set(&bench, made, rule()).await.expect_err("it is computed");
    assert!(error.to_string().contains("stays whole"), "{error}");
    bench
        .served
        .session()
        .sources()
        .detach_decoder(&Bench::person(), attached.attachment)
        .await
        .expect("it detaches");
}

/// The stretches kept of `track` that start at `from` or later.
async fn kept(bench: &Bench, track: TrackId, from: Option<SessionTime>) -> Vec<KeptStretchInfoOwned> {
    bench
        .served
        .session()
        .keep_rules()
        .kept(&Bench::person(), track, from)
        .await
        .expect("listed")
        .into_inner()
}

async fn keep_recent(bench: &Bench) -> Result<Vec<EntryRef>, CallError<SessionError>> {
    let made = bench.served.session().keep_rules().keep_recent(&Bench::person()).await?;
    Ok(made.into_inner())
}

#[tokio::test(start_paused = true)]
async fn what_just_happened_is_kept_listed_let_go_and_held_again() {
    let bench = Bench::new();
    let track = known_track(&bench).await;
    let error = keep_recent(&bench).await.expect_err("no rule");
    assert!(error.to_string().contains("under a keep rule"), "{error}");
    set(&bench, track, rule()).await.expect("set");
    let error = keep_recent(&bench).await.expect_err("the rule waits for a recording");
    assert!(error.to_string().contains("under a keep rule"), "{error}");

    let tape = record(&bench, of_pw0(&[CONSOLE])).await.expect("it records");
    bench.device.consoles()[0].receive("it broke");
    recorded(&bench, tape, 1).await;
    let made = keep_recent(&bench).await.expect("at work");
    let [stretch] = kept(&bench, track, None).await.try_into().expect("one stretch");
    assert_eq!((made.as_slice(), &stretch.by), ([stretch.entry].as_slice(), &KeptByOwned::Hand), "{stretch:?}");
    assert!(stretch.range.start < stretch.range.end, "{stretch:?}");

    let (cx, session) = (Bench::person(), bench.served.session());
    session.history().undo(&cx).await.expect("the keeping");
    assert!(kept(&bench, track, None).await.is_empty(), "an undo takes it back");
    session.history().redo(&cx).await.expect("once more");
    assert_eq!(kept(&bench, track, None).await.len(), 1);

    session.keep_rules().let_go(&cx, stretch.entry).await.expect("held");
    assert!(kept(&bench, track, None).await.is_empty());
    let lookup = LookupError::UnknownEntry;
    let again = session.keep_rules().let_go(&cx, stretch.entry).await;
    assert_eq!(refused(again), Some(SessionError::Lookup { lookup }), "it went already");
    session.history().undo(&cx).await.expect("the letting go");
    assert_eq!(kept(&bench, track, None).await, [stretch], "held again, whole");
}

#[tokio::test(start_paused = true)]
async fn the_stretch_of_a_decoder_names_it_and_a_later_start_lists_less() {
    let bench = Bench::new();
    let track = known_track(&bench).await;
    set(&bench, track, rule()).await.expect("set");
    attach(&bench, "finder", &[CONSOLE]).await.expect("it attaches");
    record(&bench, of_pw0(&[CONSOLE])).await.expect("it records");
    for _ in 0..2 {
        bench.device.consoles()[0].receive(WRONG);
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    // an item without one after it is read once a late one would have come
    for _ in 0..LOOKS_MAX {
        if kept(&bench, track, None).await.len() == 2 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let all = kept(&bench, track, None).await;
    let [first, second] = all.as_slice() else {
        panic!("one for each error: {all:?}")
    };
    assert!(matches!(&first.by, KeptByOwned::Decoder(name) if name.as_str() == "decoder-1 Finder"), "{first:?}");
    assert!(first.range.start < second.range.start, "the oldest first");
    assert_eq!(kept(&bench, track, Some(second.range.start)).await, std::slice::from_ref(second));
}

/// In a project file a rule is at work and says that the newest part lies in RAM alone, unless it asks for everything on the disk;
/// one that wants nothing there is refused.
#[tokio::test(start_paused = true)]
async fn a_rule_works_in_a_project_file_unless_it_wants_nothing_there() {
    let kept = tempfile::tempdir().expect("a folder that outlives the bench");
    let bench = Bench::on_files();
    let track = known_track(&bench).await;
    let nothing = KeepRuleOwned { disk: KeepDisk::Nothing, ..rule() };
    set(&bench, track, nothing.clone()).await.expect("the project lies in memory");
    let file = crate::project::at(&kept.path().join("long.wwt"));
    bench.served.session().project().save_as(&Bench::person(), file).await.expect("saved");
    let [info] = listed(&bench).await.try_into().expect("one rule");
    assert_eq!(info.works, KeepWorks::OnDisk, "the rule cannot work in a file: {info:?}");

    set(&bench, track, rule()).await.expect("set");
    let error = set(&bench, track, nothing).await.expect_err("the project lies in a file");
    assert!(error.to_string().contains("lies in a file"), "{error}");
    let tape = record(&bench, of_pw0(&[CONSOLE])).await.expect("it records");
    bench.device.consoles()[0].receive("hello");
    recorded(&bench, tape, 1).await;
    let held = held(&bench).await;
    assert!(!held.writes_window, "the newest part is in RAM only: {held:?}");
    bench.served.capture().stop(&Bench::person(), None).await.expect("it records");

    set(&bench, track, KeepRuleOwned { disk: KeepDisk::Everything, ..rule() }).await.expect("set");
    let tape = record(&bench, of_pw0(&[CONSOLE])).await.expect("it records");
    bench.device.consoles()[0].receive("hello");
    recorded(&bench, tape, 1).await;
    let held = self::held(&bench).await;
    assert!(held.writes_window, "the newest part is written along: {held:?}");
}

/// A save while it records moves the project to its file, where the rule waits for a save that finds nothing recorded.
#[tokio::test(start_paused = true)]
async fn a_rule_of_a_project_saved_while_it_records_works_after_the_next_save() {
    let kept = tempfile::tempdir().expect("a folder that outlives the bench");
    let bench = Bench::on_files();
    let track = known_track(&bench).await;
    set(&bench, track, rule()).await.expect("set");
    attach(&bench, "finder", &[CONSOLE]).await.expect("it attaches");
    record(&bench, of_pw0(&[CONSOLE])).await.expect("it records");
    let session = bench.served.session();
    let file = crate::project::at(&kept.path().join("moved.wwt"));
    session.project().save_as(&Bench::person(), file).await.expect("saved");
    let works = |infos: Vec<KeepRuleInfoOwned>| infos.into_iter().map(|info| info.works).collect::<Vec<_>>();
    assert_eq!(works(listed(&bench).await), [KeepWorks::OnDisk], "the recording went on as its store moved");

    bench.served.capture().stop(&Bench::person(), None).await.expect("it records");
    // the decoder comes to the end of the recording
    tokio::time::sleep(Duration::from_secs(1)).await;
    session.project().save(&Bench::person()).await.expect("saved again");
    assert_eq!(works(listed(&bench).await), [KeepWorks::NextRecording]);
    let tape = record(&bench, of_pw0(&[CONSOLE])).await.expect("it records");
    bench.device.consoles()[0].receive("hello");
    recorded(&bench, tape, 1).await;
    let held = held(&bench).await;
    let readers: Vec<&str> = held.readers.iter().map(|reader| reader.name.as_str()).collect();
    assert_eq!(readers, ["decoder-1 Finder"], "it waits for the decoder in the file too: {held:?}");
}

/// What the widget of the timeline lets go by itself is the person's own change: their undo holds the stretch again.
#[tokio::test(start_paused = true)]
async fn what_the_timeline_lets_go_is_undone_by_the_person() {
    use sw_session_api::History as _;
    let bench = Bench::new();
    let track = known_track(&bench).await;
    set(&bench, track, rule()).await.expect("set");
    let tape = record(&bench, of_pw0(&[CONSOLE])).await.expect("it records");
    bench.device.consoles()[0].receive("hello");
    recorded(&bench, tape, 1).await;
    let [entry] = keep_recent(&bench).await.expect("kept").try_into().expect("one track");

    let EntryRef::Fact(stretch) = entry else {
        panic!("a stretch is a fact of its run: {entry:?}")
    };
    let person = bench.commands.timeline_actor().expect("the person is known");
    let made = bench.commands.captures().store().hold_kept(Some(person), stretch, false).expect("let go");
    bench.commands.made_on_timeline(made);
    assert!(kept(&bench, track, None).await.is_empty(), "let go");
    bench.served.session().history().undo(&Bench::person()).await.expect("undone");
    assert_eq!(kept(&bench, track, None).await.len(), 1, "held again");
}
