//! The decoders a project keeps attached over the command API (DEC-12): back with their settings, inputs and order once it is
//! opened, decoding nothing anew; undone like any edit; and what a project of a stranger, a damaged one and an older one do.

use crate::can_project::{FRAMES, adapter, ended, receive, records};
use crate::chained::{
    REGISTERS, WORD, attach_registers, attach_to, attach_word, detach, followed, items, jobs, of_role, role, turn, until_failed,
    until_items,
};
use crate::data_files::put;
use crate::data_settings::keep_item;
use crate::i2c_lines::{self, Pins};
use crate::project::at;
use crate::record::{TURNS_MAX, of_pw0, record, recorded};
use crate::script_decoders::{self, Tags};
use crate::scripts::{agent, called, person, refusal};
use crate::{Bench, WALL_ZERO, can, decoders};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use sw_api::Scopewright as _;
use sw_api_types::eventfull_core::{DeleteItem, EditItemsOwned, ItemEditOwned};
use sw_capture::{Actor, ActorId, CallOwned, Tick};
use sw_capture_api::Capture as _;
use sw_commands::Limits;
use sw_decode_i2c_lines::I2cParams;
use sw_items::attached_decoder::{
    ATTACHED_DECODER_PATH, AttachedDecoderOwned, KeptDecoderOwned, KeptOutputOwned, KeptSourceOwned, KeptTypeOwned,
};
use sw_script_api::ScriptsError;
use sw_session_api::{AttachmentId, History as _, JobStateOwned, Project as _, Session as _, SourceKind};
use sw_settings::ScriptsSettings;
use ww_api::prelude::{MaxLen, SerializeShrinkWrapOwned as _};
use ww_si::Nanos;

const CONSOLE: &str = "console[0].received";

/// Saves the project in front of `bench` as `file`.
async fn save(bench: &Bench, file: &Path) {
    let session = bench.served.session();
    session.project().save_as(&Bench::person(), at(file)).await.expect("it is saved");
}

/// Opens the project `file` in `bench`; the agent works on it too.
async fn open(bench: &Bench, file: &Path) {
    bench.served.session().open(&Bench::person(), at(file)).await.expect("it opens");
    bench.agent_to_front().await;
}

/// The project of `bench` saved and opened again an hour later, after a new start of the app.
async fn opened_again(bench: Bench) -> Bench {
    let file = bench.root.path().join("kept.wwt");
    save(&bench, &file).await;
    let later = Tick(WALL_ZERO.0 + 3_600_000_000_000);
    let again = Bench::on_files_again(ended(bench), [9; 16], later, Limits::default());
    open(&again, &file).await;
    again
}

/// The console of `pw0` is recorded with the one line `line`.
async fn records_line(bench: &Bench, line: &str) {
    let tape = record(bench, of_pw0(&[CONSOLE])).await.expect("a tape");
    bench.device.consoles()[0].receive(line);
    recorded(bench, tape, 1).await;
    bench.served.capture().stop(&Bench::person(), None).await.expect("it records");
}

/// Waits until the decoders called `label` have `count` items.
async fn until_count(bench: &Bench, label: &str, count: usize) {
    for _ in 0..TURNS_MAX {
        if items(bench, label).len() == count {
            return;
        }
        turn().await;
    }
    assert_eq!(items(bench, label).len(), count, "of {label}: {:?}", jobs(bench).await);
}

/// Waits until `count` decodings came to their end and no job runs.
async fn until_decoded(bench: &Bench, count: usize) {
    for _ in 0..TURNS_MAX {
        let jobs = jobs(bench).await;
        let done = jobs
            .iter()
            .filter(|job| job.phase.as_str().starts_with("decoder-") && job.state == JobStateOwned::Done);
        if done.count() == count && jobs.iter().all(|job| job.state != JobStateOwned::Running) {
            return;
        }
        turn().await;
    }
    panic!("not {count} decodings: {:?}", jobs(bench).await);
}

/// The phases of the jobs of decoders, once these had the time for many looks at the tapes.
async fn decodings(bench: &Bench) -> Vec<String> {
    for _ in 0..40 {
        turn().await;
    }
    let phases = jobs(bench).await.into_iter().map(|job| job.phase.as_str().to_owned());
    phases.filter(|phase| phase.starts_with("decoder-")).collect()
}

async fn undo(bench: &Bench) {
    bench.served.session().history().undo(&Bench::person()).await.expect("undone");
}

async fn redo(bench: &Bench) {
    bench.served.session().history().redo(&Bench::person()).await.expect("done again");
}

fn text<const MAX: usize>(text: &str) -> MaxLen<String, MAX> {
    MaxLen::new(text.to_owned()).expect("short")
}

fn a_text() -> KeptTypeOwned {
    KeptTypeOwned { krate: text("sw_items"), path: text("Text") }
}

/// The attachment `number` of `decoder`, which reads `path` of `role`, as a project may hold it.
fn kept(number: u32, decoder: KeptDecoderOwned, (role, path): (&str, &str)) -> AttachedDecoderOwned {
    let output = KeptOutputOwned { name: text("copies"), item: a_text(), is_held: false };
    AttachedDecoderOwned {
        number,
        decoder,
        name: text("Kept"),
        sources: MaxLen::new(vec![KeptSourceOwned { role: text(role), path: text(path), item: a_text() }]).expect("one"),
        lines: MaxLen::new(Vec::new()).expect("none"),
        outputs: MaxLen::new(vec![output]).expect("one"),
    }
}

/// The decoder with the id `id`, without settings.
fn named(id: &str) -> KeptDecoderOwned {
    KeptDecoderOwned::Named {
        id: text(id),
        params_hash: sw_decode_api::no_params().hash,
        params: MaxLen::new(Vec::new()).expect("none"),
    }
}

/// Puts `kept` in the project in front, past the commands.
fn keep(bench: &Bench, kept: &AttachedDecoderOwned) {
    keep_item(bench, ATTACHED_DECODER_PATH, kept.to_ww_bytes_owned().expect("it encodes"));
}

/// Takes every attachment out of the project in front, past the commands: a version before them left it so.
fn forget_all(bench: &Bench) {
    let captures = bench.commands.captures();
    let state = captures.store().project().state();
    let kept = state.items.iter().filter(|(_, item)| item.payload.ty.path == ATTACHED_DECODER_PATH);
    let edits: Vec<_> = kept.map(|(id, _)| ItemEditOwned::Delete(DeleteItem { id: *id })).collect();
    assert!(!edits.is_empty(), "the project keeps some");
    let somebody = Actor { id: ActorId(9), session: 0 };
    let made = captures
        .store()
        .call_made_as(somebody, |_, _| Ok::<_, &str>(CallOwned::EditItems(EditItemsOwned { edits })));
    assert!(made.is_ok(), "they are deleted");
}

#[tokio::test(start_paused = true)]
async fn a_chain_comes_back_in_order_decodes_nothing_and_takes_a_new_recording() {
    let bench = Bench::on_files();
    let (first, second, item) = followed(&bench).await;
    let again = opened_again(bench).await;
    let copies = [("copies".to_owned(), SourceKind::Decoded)];
    assert_eq!(of_role(&again, first).await, copies, "an agent reads it as before");
    assert_eq!(of_role(&again, second).await, copies);
    assert_eq!(decodings(&again).await, [""; 0], "opening decodes nothing");
    assert_eq!(items(&again, "Copier"), [item.clone()]);
    assert_eq!(items(&again, "Follower"), [item]);
    assert!(again.commands.take_notices().is_empty(), "nothing was left out");

    records_line(&again, "more").await;
    until_count(&again, "Follower", 2).await;
    until_decoded(&again, 2).await;
    assert_eq!(items(&again, "Follower"), items(&again, "Copier"), "the new line went through both");
}

#[tokio::test(start_paused = true)]
async fn a_new_input_goes_through_a_decoder_that_came_back_before_any_recording() {
    let bench = Bench::on_files();
    let copier = decoders::attach(&bench, "copier", &[CONSOLE]).await.expect("it attaches").attachment;
    let again = opened_again(bench).await;
    let why = until_failed(&again, copier).await;
    assert!(why.contains(CONSOLE) && why.contains("it waits for a recording"), "{why}");

    records_line(&again, "boot").await;
    until_count(&again, "Copier", 1).await;
    until_decoded(&again, 1).await;
    let jobs = jobs(&again).await;
    assert!(jobs.iter().all(|job| !matches!(job.state, JobStateOwned::Failed { .. })), "{jobs:?}");
}

#[tokio::test(start_paused = true)]
async fn a_decoder_of_a_file_comes_back_by_the_place_of_the_file_in_the_project() {
    let bench = Bench::on_files();
    let device = adapter(&bench);
    put(&bench, &Bench::person(), WORD, "one").await;
    let word = attach_word(&bench).await;
    records(&bench, FRAMES).await;
    receive(&device);
    until_items(&bench, "Word", &[b"one"]).await;
    bench.served.capture().stop(&Bench::person(), None).await.expect("it records");
    until_decoded(&bench, 1).await;

    let again = opened_again(bench).await;
    assert_eq!(of_role(&again, word).await, [("words".to_owned(), SourceKind::Decoded)]);
    assert_eq!(decodings(&again).await, [""; 0], "opening decodes nothing");
    until_items(&again, "Word", &[b"one"]).await;
    let device = adapter(&again);
    records(&again, FRAMES).await;
    receive(&device);
    until_items(&again, "Word", &[b"one", b"one"]).await;
}

#[tokio::test(start_paused = true)]
async fn an_undo_brings_a_detached_decoder_back_with_its_settings_and_its_lines() {
    let mut pins = Pins::rest();
    pins.start();
    pins.byte(0x50 << 1, true);
    pins.stop();
    let bench = i2c_lines::captured(pins.levels).await;
    // shorter than a sample, which its notes tell
    let params = I2cParams { filter: Nanos::new(5) };
    let id = i2c_lines::attach(&bench, &[("scl", 0), ("sda", 1)], params).await.expect("it attaches").attachment;
    let before = i2c_lines::decoded(&bench, 2).await;
    assert!(before.iter().any(|(_, line)| line.contains("the filter of 5 ns")), "{before:?}");
    let sources = of_role(&bench, id).await;

    detach(&bench, id).await;
    assert_eq!(of_role(&bench, id).await, []);
    undo(&bench).await;
    assert_eq!(of_role(&bench, id).await, sources, "under the same number");
    assert_eq!(i2c_lines::decoded(&bench, 2).await, before, "decoded again with the same settings");
    redo(&bench).await;
    assert_eq!(of_role(&bench, id).await, [], "detached again");
    undo(&bench).await;
    undo(&bench).await;
    assert_eq!(of_role(&bench, id).await, [], "the attachment itself is taken back");
}

#[tokio::test(start_paused = true)]
async fn an_undo_brings_back_both_decoders_of_a_chain() {
    let mut pins = Pins::rest();
    crate::chained::point(&mut pins);
    pins.repeated_start();
    crate::chained::read_voltage(&mut pins);
    let bench = i2c_lines::captured(pins.levels).await;
    let (calls, registers) = attach_registers(&bench).await;
    until_count(&bench, REGISTERS, 1).await;
    let before = items(&bench, REGISTERS);
    detach(&bench, registers).await;
    detach(&bench, calls).await;
    until_count(&bench, REGISTERS, 0).await;
    undo(&bench).await;
    undo(&bench).await;
    until_count(&bench, REGISTERS, 1).await;
    assert_eq!(items(&bench, REGISTERS), before);
}

#[tokio::test(start_paused = true)]
async fn an_undo_takes_back_the_lanes_of_a_dbc_file() {
    let (bench, _device) = can::on_bus();
    put(&bench, &Bench::person(), can::ENGINE, can::DBC).await;
    can::attached(&bench, can::ENGINE, &[]).await;
    let before = can::outputs(&bench).await;
    can::attached(&bench, can::ENGINE, &["Engine.Speed"]).await;
    let with_lane = can::outputs(&bench).await;
    assert_eq!(with_lane.len(), before.len() + 1, "{with_lane:?}");
    undo(&bench).await;
    assert_eq!(can::outputs(&bench).await, before);
    redo(&bench).await;
    assert_eq!(can::outputs(&bench).await, with_lane);
}

#[tokio::test(start_paused = true)]
async fn a_decoder_whose_source_is_gone_stays_listed_with_its_reason() {
    let bench = Bench::on_files();
    let (first, second, _) = followed(&bench).await;
    detach(&bench, first).await;
    until_items(&bench, "Follower", &[]).await;
    let again = opened_again(bench).await;
    let why = until_failed(&again, second).await;
    assert!(why.starts_with(&format!("its source {} is gone", role(first))), "{why}");
    assert_eq!(of_role(&again, second).await, [("copies".to_owned(), SourceKind::Decoded)]);
    detach(&again, second).await;
    assert_eq!(of_role(&again, second).await, []);
}

/// `bench` with the test's language of decoder scripts, which counts what it compiles.
fn with_tags(bench: Bench) -> (Bench, Arc<Tags>) {
    let tags = Arc::new(Tags::default());
    bench.commands.use_scripts(tags.clone(), ScriptsSettings::default());
    (bench, tags)
}

#[tokio::test(start_paused = true)]
async fn a_script_of_another_person_stands_as_off_until_the_person_runs_it() {
    let folder = tempfile::tempdir().expect("a folder that outlives the bench");
    let file = folder.path().join("theirs.wwt");
    let (theirs, _) = with_tags(Bench::on_files_at([9; 16], WALL_ZERO));
    let script = script_decoders::script(&theirs, "Tags", "tag OLD").await;
    let id = script_decoders::attach(&theirs, script).await.expect("their own runs").attachment;
    records_line(&theirs, "boot").await;
    until_decoded(&theirs, 1).await;
    save(&theirs, &file).await;
    drop(theirs);

    let (bench, tags) = with_tags(Bench::on_files());
    open(&bench, &file).await;
    let why = until_failed(&bench, id).await;
    assert!(why.contains("waits for a first Run"), "{why}");
    assert_eq!(of_role(&bench, id).await, [("items".to_owned(), SourceKind::Decoded)], "it is attached");
    assert_eq!(items(&bench, "Tags").len(), 1, "what it made is there");
    records_line(&bench, "more").await;
    decodings(&bench).await;
    let asked = refusal(agent(&bench).run(script, true).await);
    assert_eq!(asked, ScriptsError::NotAProgram, "a decoder is no program");
    decodings(&bench).await;
    assert_eq!(items(&bench, "Tags").len(), 1, "an agent's run allows nothing");
    assert_eq!(tags.compiled.load(Ordering::Acquire), 0, "its text was not touched");

    assert!(called(&person(&bench), "Tags").await.waits);
    assert_eq!(
        refusal(person(&bench).run(script, false).await),
        ScriptsError::NotAProgram,
        "the person's lets it go on"
    );
    until_decoded(&bench, 2).await;
    until_count(&bench, "Tags", 2).await;
    assert!(items(&bench, "Tags").iter().all(|item| item.starts_with(b"OLD")));
}

#[tokio::test(start_paused = true)]
async fn a_known_script_comes_back_and_decodes_nothing_anew() {
    let (bench, _) = with_tags(Bench::on_files());
    let script = script_decoders::script(&bench, "Tags", "tag OLD").await;
    let id = script_decoders::attach(&bench, script).await.expect("it attaches").attachment;
    records_line(&bench, "boot").await;
    until_decoded(&bench, 1).await;
    let file = bench.root.path().join("own.wwt");
    save(&bench, &file).await;
    let later = Tick(WALL_ZERO.0 + 3_600_000_000_000);
    let (again, _) = with_tags(Bench::on_files_again(ended(bench), [9; 16], later, Limits::default()));
    open(&again, &file).await;
    assert_eq!(decodings(&again).await, [""; 0], "opening decodes nothing");
    assert_eq!(items(&again, "Tags").len(), 1);
    records_line(&again, "more").await;
    until_count(&again, "Tags", 2).await;
    assert_eq!(of_role(&again, id).await, [("items".to_owned(), SourceKind::Decoded)]);
}

#[tokio::test(start_paused = true)]
async fn damaged_and_impossible_ones_are_left_out_with_a_word() {
    let bench = Bench::on_files();
    let (first, second, item) = followed(&bench).await;
    keep_item(&bench, ATTACHED_DECODER_PATH, vec![0xff; 9]);
    let outside = KeptDecoderOwned::File {
        file: text("files/../../engine.word"),
        lanes: MaxLen::new(Vec::new()).expect("none"),
    };
    keep(&bench, &kept(20, outside, ("nb0", FRAMES)));
    keep(&bench, &kept(21, named("follower"), ("decoder-22", "copies")));
    keep(&bench, &kept(22, named("follower"), ("decoder-21", "copies")));
    let again = opened_again(bench).await;
    let told: Vec<_> = again.commands.take_notices().into_iter().map(|notice| notice.text).collect();
    let [told] = told.as_slice() else { panic!("one notice: {told:?}") };
    assert!(told.starts_with("Decoders of the project left out, 1 more"), "four are: {told}");
    assert!(told.contains("it cannot be read") && told.contains("its file is not in the project"), "{told}");
    for number in 20..=22 {
        assert_eq!(of_role(&again, AttachmentId(number)).await, [], "decoder-{number}");
    }
    for id in [first, second] {
        assert_eq!(
            of_role(&again, id).await,
            [("copies".to_owned(), SourceKind::Decoded)],
            "the good ones are attached"
        );
    }
    until_items(&again, "Follower", &[&item]).await;
}

#[tokio::test(start_paused = true)]
async fn a_decoder_the_app_lacks_stands_as_off_and_a_new_one_gets_a_number_of_its_own() {
    let bench = Bench::on_files();
    keep(&bench, &kept(5, named("morse"), ("pw0", CONSOLE)));
    let again = opened_again(bench).await;
    let lacking = AttachmentId(5);
    let why = until_failed(&again, lacking).await;
    assert!(why.contains("this app has no decoder morse"), "{why}");
    assert_eq!(
        of_role(&again, lacking).await,
        [("copies".to_owned(), SourceKind::Decoded)],
        "it says what it wrote"
    );
    records_line(&again, "boot").await;
    let new = decoders::attach(&again, "copier", &[CONSOLE]).await.expect("it attaches").attachment;
    assert!(new.0 > 5, "{new:?}");
    until_count(&again, "Copier", 1).await;
    detach(&again, lacking).await;
    assert_eq!(of_role(&again, lacking).await, []);
}

#[tokio::test(start_paused = true)]
async fn a_project_of_an_older_version_opens_as_before() {
    let bench = Bench::on_files();
    let (first, second, item) = followed(&bench).await;
    forget_all(&bench);
    let again = opened_again(bench).await;
    until_items(&again, "Follower", &[&item]).await;
    assert_eq!(of_role(&again, first).await, [("copies".to_owned(), SourceKind::Tape)], "nothing is attached");
    assert!(again.commands.take_notices().is_empty());
    let new = attach_to(&again, "follower", (&role(first), "copies")).await.expect("it reads the project");
    assert!(new.attachment.0 > second.0, "its number is not that of a saved one: {new:?}");
    until_items(&again, "Follower", &[&item, &item]).await;
}
