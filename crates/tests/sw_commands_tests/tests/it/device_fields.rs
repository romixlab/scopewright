//! Analyses of a device's own item types: the recording holds the API of its device, so a filter reads a field of its
//! items while it runs, and after the project is opened again without the device (PLAT-77).

use crate::Bench;
use crate::analyses::analysed;
use crate::bursts::ended;
use crate::project::at;
use crate::record::{of_pw0, record, recorded};
use sw_analyses_api::{Analyses as _, AnalysisSettingsOwned, FieldFilterOwned, FilterSettingsOwned, ResultLane};
use sw_api::Scopewright as _;
use sw_api_types::{TapeRun, TrackRef};
use sw_capture_api::Capture as _;
use sw_session_api::{JobStateOwned, Project as _, Session as _};
use ww_api::prelude::MaxLen;

/// The chunks a console received whose `number` is above 1.
fn from_the_third() -> AnalysisSettingsOwned {
    let filter = FieldFilterOwned {
        field: MaxLen::new("number".to_owned()).expect("short"),
        above: Some(1.5),
        below: None,
    };
    FilterSettingsOwned { filter, label: None }.into()
}

/// The one track of the run `tape`.
fn track(bench: &Bench, tape: TapeRun) -> TrackRef {
    let captures = bench.commands.captures();
    let snapshot = captures.store().snapshot().expect("the store is readable");
    let run = snapshot.runs.get(&tape.run).expect("the run is written");
    let [track] = run.tracks.keys().copied().collect::<Vec<_>>()[..] else {
        panic!("one source gives one track");
    };
    TrackRef { run: tape.run, track }
}

/// How many events each filter of the session passed.
async fn passed(bench: &Bench) -> Vec<u64> {
    let listed = analysed(&bench.served.session(), &Bench::person()).await;
    listed.filters.iter().map(|filter| filter.events.get()).collect()
}

#[tokio::test(start_paused = true)]
async fn a_filter_reads_a_field_of_a_devices_stream_live_and_opened_again() {
    let cx = Bench::person();
    let kept = tempfile::tempdir().expect("a folder that outlives the bench");
    let file = kept.path().join("bench.wwt");
    let bench = Bench::on_files();
    let tape = record(&bench, of_pw0(&["console[0].received"])).await.expect("a tape");
    let console = &bench.device.consoles()[0];
    console.receive("boot");
    recorded(&bench, tape, 1).await;

    let session = bench.served.session();
    let input = track(&bench, tape);
    let job = session.analyses().start(&cx, input, Some(ResultLane(0)), from_the_third()).await;
    let job = job.expect("the recording knows the field");
    for text in ["ready", "hello", "again"] {
        console.receive(text);
    }
    recorded(&bench, tape, 4).await;
    bench.served.capture().stop(&cx, None).await.expect("it records");
    assert_eq!(ended(&bench, job).await, JobStateOwned::Done);
    assert_eq!(passed(&bench).await, [2], "the chunks 2 and 3 pass");
    session.project().save_as(&cx, at(&file)).await.expect("saved");
    drop(bench);

    let bench = Bench::on_files();
    bench.commands.unmount("pw0");
    let session = bench.served.session();
    session.open(&cx, at(&file)).await.expect("opened");
    assert_eq!(passed(&bench).await, [2], "the kept filter");
    let job = session.analyses().start(&cx, input, Some(ResultLane(1)), from_the_third()).await;
    let job = job.expect("the project knows the field without the device");
    assert_eq!(ended(&bench, job).await, JobStateOwned::Done);
    assert_eq!(passed(&bench).await, [2, 2]);
}
