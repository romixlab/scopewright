//! Inputs that do not open for a recording: the others are recorded, and the answer names each one refused.

use crate::Bench;
use crate::record::{of_pw0, recorded, sources};
use crate::session::{name, refused};
use std::sync::Arc;
use sw_api::Scopewright as _;
use sw_capture_api::{
    Capture as _, CaptureState, RecordErrorOwned, RecordOntoOwned, RecordSpecOwned, RecordStartedOwned, RefusalOwned, RefusedSourceOwned,
};
use sw_fake_device::FakePortwright;
use sw_session_api::{RecordBlock, Session as _, Tapes as _};
use wire_weaver::call::{CallError, ErrorKind};

/// The stream of each console that the tests record.
const CONSOLES: [&str; 2] = ["console[0].received", "console[1].received"];

async fn record(bench: &Bench, spec: RecordSpecOwned) -> Result<RecordStartedOwned, CallError<RecordErrorOwned>> {
    bench.served.capture().record(&Bench::person(), spec).await
}

/// The streams of `pw0` at `paths`, each refused as `why`.
fn all_refused(paths: &[&str], why: &RefusalOwned) -> Vec<RefusedSourceOwned> {
    let sources = sources("pw0", paths).into_inner().into_iter();
    sources.map(|source| RefusedSourceOwned { source, why: why.clone() }).collect()
}

/// Why the stream of `pw0` at `path` cannot be recorded, as the session lists it.
async fn blocked(bench: &Bench, path: &str) -> Option<RecordBlock> {
    let listed = crate::sources::sources(bench).await;
    let found = listed.iter().find(|info| info.source.role.0.as_str() == "pw0" && info.source.path.as_str() == path);
    found.expect("the device lists it").blocked
}

async fn state(bench: &Bench) -> CaptureState {
    bench.served.capture().state(&Bench::person()).await.expect("readable")
}

/// A refused input used to end the call with the device's bare error, and nothing was recorded.
#[tokio::test(start_paused = true)]
async fn an_input_the_device_lacks_does_not_stop_the_others() {
    let bench = Bench::new();
    bench.device.consoles()[0].refuse(Some(ErrorKind::Unimplemented));
    let started = record(&bench, of_pw0(&CONSOLES)).await.expect("the other one records");
    assert_eq!(started.refused.as_slice(), all_refused(&CONSOLES[..1], &RefusalOwned::NotOnDevice));
    bench.device.consoles()[1].receive("mirror");
    assert_eq!(recorded(&bench, started.at(), 1).await.len(), 1, "one track, that of the input that opened");
    let recorded = bench.served.capture().recorded(&Bench::person()).await.expect("readable");
    assert_eq!(recorded.into_inner(), sources("pw0", &CONSOLES[1..]).into_inner());

    let again = record(&bench, of_pw0(&CONSOLES)).await.expect("one of them records already");
    assert_eq!((again.at(), again.refused.len()), (started.at(), 1), "it goes on");
}

#[tokio::test(start_paused = true)]
async fn a_start_whose_inputs_are_all_refused_is_an_error_and_claims_nothing() {
    let bench = Bench::new();
    for console in bench.device.consoles().iter().take(2) {
        console.refuse(Some(ErrorKind::Overloaded));
    }
    let error = record(&bench, of_pw0(&CONSOLES)).await.expect_err("nothing opened");
    let told = error.to_string();
    assert!(CONSOLES.iter().all(|path| told.contains(path)), "each is named: {told}");
    assert!(!told.contains("site"), "no words of the wire: {told}");
    let refused_all = all_refused(&CONSOLES, &RefusalOwned::Busy);
    let Some(RecordErrorOwned::NoneOpened { refused: named }) = refused(Err::<(), _>(error)) else {
        panic!("it says that none opened");
    };
    assert_eq!(named.into_inner(), refused_all);
    assert_eq!(state(&bench).await, CaptureState::Idle);
    assert!(
        bench.served.session().tapes().list(&Bench::person()).await.expect("readable").is_empty(),
        "no tape was made"
    );

    for console in bench.device.consoles().iter().take(2) {
        console.refuse(None);
    }
    let session = bench.served.session();
    let other = session.new(&Bench::person(), name("another")).await.expect("room for one more");
    session.attach(&Bench::person(), other).await.expect("it is open");
    record(&bench, of_pw0(&CONSOLES)).await.expect("no claim of the first session is left");
}

/// The claim of an input that did not open is let go, also while the others record.
#[tokio::test(start_paused = true)]
async fn an_input_left_out_is_free_for_another_session() {
    let bench = Bench::new();
    bench.device.consoles()[0].refuse(Some(ErrorKind::Unavailable));
    let started = record(&bench, of_pw0(&CONSOLES)).await.expect("the other one records");
    assert_eq!(started.refused.as_slice(), all_refused(&CONSOLES[..1], &RefusalOwned::NoAnswer));

    bench.device.consoles()[0].refuse(None);
    let session = bench.served.session();
    let other = session.new(&Bench::person(), name("another")).await.expect("room for one more");
    session.attach(&Bench::person(), other).await.expect("it is open");
    let theirs = record(&bench, of_pw0(&CONSOLES[..1])).await.expect("nobody records it");
    assert_ne!(theirs.at(), started.at());
}

#[tokio::test(start_paused = true)]
async fn an_input_the_device_lacks_is_listed_so_until_it_is_connected_again() {
    let bench = Bench::new();
    bench.device.consoles()[0].refuse(Some(ErrorKind::Unimplemented));
    bench.device.consoles()[1].refuse(Some(ErrorKind::Overloaded));
    assert_eq!(blocked(&bench, CONSOLES[0]).await, None, "nobody asked for it yet");
    record(&bench, of_pw0(&CONSOLES)).await.expect_err("neither opens");
    assert_eq!(blocked(&bench, CONSOLES[0]).await, Some(RecordBlock::NotOnDevice));
    assert_eq!(blocked(&bench, CONSOLES[1]).await, None, "a busy one can be asked again");

    bench.commands.unmount("pw0");
    bench.commands.mount("pw0", Arc::new(FakePortwright::new())).expect("pw0 is a role");
    assert_eq!(blocked(&bench, CONSOLES[0]).await, None, "another connection may have it");
    let started = record(&bench, of_pw0(&CONSOLES)).await.expect("both open");
    assert!(started.refused.is_empty(), "{started:?}");
}

/// "Every live source" names what did not open too.
#[tokio::test(start_paused = true)]
async fn a_recording_of_every_source_names_those_left_out() {
    let bench = Bench::new();
    bench.device.consoles()[0].refuse(Some(ErrorKind::Unimplemented));
    let every = RecordSpecOwned { sources: None, onto: RecordOntoOwned::Gathering };
    let started = record(&bench, every).await.expect("the others record");
    let left_out: Vec<_> = started.refused.iter().map(|one| one.source.path.as_str()).collect();
    assert!(left_out.contains(&CONSOLES[0]) && !left_out.contains(&CONSOLES[1]), "{left_out:?}");
}
