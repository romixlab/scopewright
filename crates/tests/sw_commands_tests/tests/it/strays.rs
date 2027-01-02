//! Recordings on no tape (REC-24): a project whose app was killed opens again and offers what it recorded, one command
//! puts it on a tape of its own, and the results that lie on no tape by design are not offered.

use crate::project::at;
use crate::record::{of_pw0, record, recorded};
use crate::session::cycle;
use crate::sound_card::{CARD, card, of_card};
use crate::{Bench, rate};
use eventfull_audio_in::FakeEndpoint;
use std::path::Path;
use std::time::Duration;
use sw_analyses_api::{Analyses as _, ResultLane};
use sw_api::Scopewright as _;
use sw_api_types::{LookupError, RunId};
use sw_capture_api::Capture as _;
use sw_session_api::{JobStateOwned, Project as _, RunKind, Session as _, SessionError, StrayRunOwned, TapeInfoOwned, Tapes as _};
use wire_weaver::call::CallError;

/// How long the sound card records: blocks of the fake come every 10 ms.
const RECORDS_FOR: Duration = Duration::from_millis(200);

/// Saves the bench's project at `file` with a bench run on its tape, before anything records.
pub(crate) async fn saved(bench: &Bench, file: &Path) {
    cycle(bench).await;
    bench.served.session().project().save_as(&Bench::person(), at(file)).await.expect("saved");
}

/// The project at `file` as a kill of the app leaves it now, open in another app: no save stored its tapes since.
pub(crate) async fn killed(file: &Path) -> Bench {
    let left = file.with_file_name("left.wwt");
    std::fs::copy(file, &left).expect("copied");
    // its long streams lie in the folder beside it
    if let Ok(streams) = std::fs::read_dir(file.with_extension("files")) {
        let folder = left.with_extension("files");
        std::fs::create_dir(&folder).expect("a folder");
        for stream in streams.map(|stream| stream.expect("an entry")) {
            std::fs::copy(stream.path(), folder.join(stream.file_name())).expect("copied");
        }
    }
    let again = Bench::on_files();
    again.served.session().open(&Bench::person(), at(&left)).await.expect("opened");
    again
}

pub(crate) async fn strays(bench: &Bench) -> Vec<StrayRunOwned> {
    let session = bench.served.session();
    session.tapes().on_no_tape(&Bench::person()).await.expect("readable").into_inner()
}

async fn tapes(bench: &Bench) -> Vec<TapeInfoOwned> {
    bench.served.session().tapes().list(&Bench::person()).await.expect("readable").into_inner()
}

/// Puts `run` on a tape; what the session refused it for, if it did.
async fn adopt(bench: &Bench, run: RunId) -> Option<SessionError> {
    match bench.served.session().tapes().adopt(&Bench::person(), run).await {
        Ok(_) => None,
        Err(CallError::Api(error)) => Some(error),
        Err(error) => panic!("no answer of the session: {error:?}"),
    }
}

#[tokio::test(start_paused = true)]
async fn a_recording_a_kill_left_is_offered_and_put_on_a_tape_named_after_its_device() {
    let kept = tempfile::tempdir().expect("a folder that outlives the bench");
    let file = kept.path().join("saved.wwt");
    let bench = Bench::on_files();
    saved(&bench, &file).await;
    let tape = record(&bench, of_pw0(&["console[0].received"])).await.expect("recording");
    for (number, said) in ["boot", "ready"].into_iter().enumerate() {
        tokio::time::advance(Duration::from_millis(5)).await;
        bench.device.consoles()[0].receive(said);
        recorded(&bench, tape, number + 1).await;
    }
    bench.served.capture().stop(&Bench::person(), None).await.expect("stops");
    assert_eq!(strays(&bench).await, [], "it is on its tape here");

    let again = killed(&file).await;
    let found = strays(&again).await;
    let [stray] = found.as_slice() else {
        panic!("one recording: {found:?}")
    };
    assert_eq!((stray.run, stray.name.as_str()), (tape.run, "pw0"));
    assert!(stray.length.get() >= 5_000_000, "from the first item to the last: {stray:?}");
    assert!(stray.start.is_some() && stray.began.is_some(), "its time is known: {stray:?}");

    let before = tapes(&again).await.len();
    assert_eq!(adopt(&again, tape.run).await, None);
    assert_eq!(strays(&again).await, [], "the line goes");
    let now = tapes(&again).await;
    assert_eq!(now.len(), before + 1, "a tape of its own: {now:?}");
    let own = now.iter().find(|tape| tape.runs.iter().any(|run| run.run == stray.run)).expect("on a tape");
    assert_eq!((own.name.as_str(), own.runs.len(), own.runs[0].kind), ("pw0", 1, RunKind::Recording));
    assert_eq!(Some(own.runs[0].start), stray.start, "it stands where it was recorded");
    let unknown = Some(SessionError::Lookup { lookup: LookupError::UnknownTape });
    assert_eq!(adopt(&again, tape.run).await, unknown, "it is on a tape already");
    assert_eq!(adopt(&again, RunId { record: [9; 16], nonce: 9 }).await, unknown, "no run of the project");
}

/// What a person leaves is offered at each opening, and what they put on a tape stays there once saved.
#[tokio::test(start_paused = true)]
async fn a_saved_project_keeps_the_tape_of_a_recording_put_on_one() {
    let kept = tempfile::tempdir().expect("a folder that outlives the bench");
    let file = kept.path().join("saved.wwt");
    let bench = Bench::on_files();
    saved(&bench, &file).await;
    let tape = record(&bench, of_pw0(&["console[0].received"])).await.expect("recording");
    bench.device.consoles()[0].receive("boot");
    recorded(&bench, tape, 1).await;
    bench.served.capture().stop(&Bench::person(), None).await.expect("stops");

    let again = killed(&file).await;
    assert_eq!(adopt(&again, tape.run).await, None);
    let (put, cx) = (tapes(&again).await, Bench::person());
    let other = kept.path().join("whole.wwt");
    again.served.session().project().save_as(&cx, at(&other)).await.expect("saved");
    drop(again);

    let last = Bench::on_files();
    last.served.session().open(&cx, at(&other)).await.expect("opened");
    assert_eq!(strays(&last).await, [], "on a tape");
    let names = |tapes: &[TapeInfoOwned]| tapes.iter().map(|tape| tape.name.as_str().to_owned()).collect::<Vec<_>>();
    assert_eq!(names(&tapes(&last).await), names(&put));
}

#[tokio::test]
async fn a_sound_cards_take_a_kill_left_gets_a_tape_named_after_the_card() {
    let kept = tempfile::tempdir().expect("a folder that outlives the bench");
    let file = kept.path().join("saved.wwt");
    let bench = Bench::on_files();
    saved(&bench, &file).await;
    card(&bench, FakeEndpoint::umc202hd()).await;
    record(&bench, of_card()).await.expect("records");
    tokio::time::sleep(RECORDS_FOR).await;
    bench.served.capture().stop(&Bench::person(), None).await.expect("stops");

    let again = killed(&file).await;
    let found = strays(&again).await;
    let [take] = found.as_slice() else { panic!("one take: {found:?}") };
    assert_eq!(take.name.as_str(), CARD);
    assert!(take.length.get() > 0 && take.start.is_some(), "{take:?}");
    assert_eq!(adopt(&again, take.run).await, None);
    let now = tapes(&again).await;
    let own = now.iter().find(|tape| tape.name.as_str() == CARD).expect("a tape of the card");
    assert_eq!((own.runs[0].run, own.runs[0].kind), (take.run, RunKind::File), "a take, which can be moved");
}

/// The bursts and the rate of a clip lie in runs of their own on no tape.
#[tokio::test(start_paused = true)]
async fn the_results_of_analyses_are_no_recordings() {
    let bench = Bench::new();
    let input = rate::bursts(&bench).await;
    let (session, cx) = (bench.served.session(), Bench::person());
    let job = session
        .analyses()
        .start(&cx, input, Some(ResultLane(0)), rate::windows().into())
        .await
        .expect("started");
    assert_eq!(crate::bursts::ended(&bench, job).await, JobStateOwned::Done);
    let off = bench.commands.captures().store().project().state().runs.len();
    let on: usize = tapes(&bench).await.iter().map(|tape| tape.runs.len()).sum();
    assert!(off > on, "results on no tape: {off} runs, {on} on a tape");
    assert_eq!(strays(&bench).await, []);
    let unknown = Some(SessionError::Lookup { lookup: LookupError::UnknownTape });
    assert_eq!(adopt(&bench, input.run).await, unknown, "a result stays on no tape");
}
