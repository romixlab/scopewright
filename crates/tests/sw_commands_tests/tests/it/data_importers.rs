//! A file taken in with an importer named by its id: `data.importers` and `data.import` (FILE-26).

use crate::Bench;
use crate::reads::{everything, listed};
use crate::sound::{clip, path as file};
use std::path::Path;
use sw_api::Scopewright as _;
use sw_api::sw_api_types::DataPathOwned;
use sw_api::sw_data_api::{
    Data as _, DataError, ImportAsOwned, ImportFromOwned, ImporterEntryOwned, ImporterError, NewImportOwned, StepRefOwned,
};
use sw_data::import::Importer;
use sw_session_api::{JobId, JobStateOwned};
use wire_weaver::CallContext;
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;

const LOG: &str = "(1797513900.000000) can0 123#112233\n(1797513900.000500) body 18DAF110#021003\n";

pub(crate) fn bench() -> Bench {
    let bench = Bench::on_files();
    bench.commands.use_importer(Importer::in_place());
    bench
}

/// The app's own importers, as any caller lists them.
async fn listed_ones(bench: &Bench) -> Vec<ImporterEntryOwned> {
    let page = bench.served.data().importers(&Bench::agent(), None).await.expect("it lists them");
    assert_eq!((page.next, page.left_out.get(), page.unfit.get()), (None, 0, 0));
    page.importers.into_inner()
}

/// The importer called `name`, as the list names it.
pub(crate) async fn named(bench: &Bench, name: &str) -> StepRefOwned {
    let all = listed_ones(bench).await;
    let found = all.into_iter().find(|entry| entry.says_label.as_str() == name);
    found.unwrap_or_else(|| panic!("no {name}")).importer
}

pub(crate) fn new(from: ImportFromOwned, importer: StepRefOwned, settings: &str) -> NewImportOwned {
    let settings = MaxLen::new(settings.to_owned()).expect("short settings");
    NewImportOwned {
        from,
        becomes: ImportAsOwned::By { importer, settings },
        path: DataPathOwned(MaxLen::new("data/run".to_owned()).expect("a short path")),
        conditions: MaxLen::default(),
        note: MaxLen::default(),
        replace: false,
    }
}

pub(crate) fn disk(at: &Path) -> ImportFromOwned {
    ImportFromOwned::Disk(file(at.to_str().expect("a scratch path is text")))
}

fn text(text: &str) -> ImportFromOwned {
    ImportFromOwned::Text(MaxLen::new(text.to_owned()).expect("a short text"))
}

pub(crate) async fn import(bench: &Bench, cx: &CallContext, new: NewImportOwned) -> Result<JobId, CallError<DataError>> {
    bench.served.data().import(cx, new).await
}

async fn refused(bench: &Bench, new: NewImportOwned) -> ImporterError {
    let error = import(bench, &Bench::person(), new).await.expect_err("refused");
    match error.api() {
        Some(DataError::Importer { why }) => *why,
        other => panic!("the importer refuses: {other:?}, {error}"),
    }
}

#[tokio::test(start_paused = true)]
async fn an_agent_takes_a_table_in_with_an_importer_of_the_list() {
    let bench = bench();
    let importer = named(&bench, "Data file").await;
    let job = import(&bench, &Bench::agent(), new(text("level;gain\n1,5;2\n2,5;3\n"), importer, "")).await;
    assert_eq!(bench.ended(job.expect("begun")).await, JobStateOwned::Done);
    let store = bench.commands.captures().store().clone();
    assert!(store.path_value("data/run").is_some(), "the table lies at its path");
}

#[tokio::test(start_paused = true)]
async fn a_sound_a_capture_a_can_log_and_files_of_values_come_onto_the_timeline() {
    let bench = bench();
    let folder = bench.root.path();
    let (wav, log, capture) = (folder.join("ice.wav"), folder.join("drive.txt"), folder.join("drive.pcapng"));
    clip(&wav);
    std::fs::write(&log, LOG).expect("written");
    std::fs::write(&capture, include_bytes!("../../../../../fuzz/corpus/can_log/export_pcapng")).expect("written");
    let mcap = folder.join("run.mcap");
    std::fs::write(&mcap, include_bytes!("../../../../../fuzz/corpus/mcap/by_hand")).expect("written");
    let vcd = folder.join("adder.vcd");
    std::fs::write(&vcd, include_bytes!("../../../../../fuzz/corpus/vcd/all")).expect("written");
    let (fst, ghw) = (folder.join("adder.fst"), folder.join("adder.ghw"));
    std::fs::write(&fst, include_bytes!("../../../../../fuzz/corpus/fst/all")).expect("written");
    std::fs::write(&ghw, include_bytes!("../../../../../fuzz/corpus/ghw/all")).expect("written");
    let session = folder.join("i2c.sr");
    std::fs::write(&session, include_bytes!("../../../../../fuzz/corpus/captures/session")).expect("written");
    let [digital, analog] = ["digital.csv", "analog_0.bin"].map(|name| folder.join(name));
    std::fs::write(&digital, include_bytes!("../../../../../fuzz/corpus/captures/digital_csv")).expect("written");
    std::fs::write(&analog, include_bytes!("../../../../../fuzz/corpus/captures/analog_1")).expect("written");
    let mut tracks = 0;
    for (name, at) in [
        ("Audio", &wav),
        ("CAN log", &log),
        ("CAN log", &capture),
        ("MCAP", &mcap),
        ("VCD", &vcd),
        ("FST", &fst),
        ("GHW", &ghw),
        ("sigrok", &session),
        ("Saleae Logic 2", &digital),
        ("Saleae Logic 2", &analog),
    ] {
        let importer = named(&bench, name).await;
        let job = import(&bench, &Bench::person(), new(disk(at), importer, "")).await;
        let job = job.unwrap_or_else(|error| panic!("{name}: {error}"));
        assert_eq!(bench.ended(job).await, JobStateOwned::Done, "{name}");
        let now = listed(&bench, everything()).await.len();
        assert!(now > tracks, "{name} adds a track");
        tracks = now;
    }
}

#[tokio::test(start_paused = true)]
async fn the_scopes_of_a_simulation_are_picked_with_the_settings() {
    let bench = bench();
    let vcd = bench.root.path().join("adder.vcd");
    std::fs::write(&vcd, include_bytes!("../../../../../fuzz/corpus/vcd/all")).expect("written");
    let importer = named(&bench, "VCD").await;
    let picked = r#"{"tech.vhrd.scopewright-readers.waves": {"scopes": ["top.cpu"]}}"#;
    let job = import(&bench, &Bench::person(), new(disk(&vcd), importer, picked)).await;
    assert_eq!(bench.ended(job.expect("begun")).await, JobStateOwned::Done);
    let tracks = listed(&bench, everything()).await;
    assert_eq!(tracks.len(), 4, "the clock, the number, the state and the event of the CPU");
    assert!(tracks.iter().all(|track| track.name.as_str().contains("top.cpu.")));
}

#[tokio::test(start_paused = true)]
async fn what_an_importer_does_not_take_is_said() {
    let bench = bench();
    let at = bench.root.path().join("notes.txt");
    std::fs::write(&at, "no sound").expect("written");
    let audio = named(&bench, "Audio").await;
    let table = named(&bench, "Data file").await;
    assert_eq!(refused(&bench, new(disk(&at), audio.clone(), "")).await, ImporterError::Unread);
    assert_eq!(refused(&bench, new(text("a"), audio.clone(), "")).await, ImporterError::NeedsFile);
    assert_eq!(refused(&bench, new(text("a"), table, r#"{"no.group": {}}"#)).await, ImporterError::Settings);
    let gone = StepRefOwned {
        id: MaxLen::new("punched-cards".to_owned()).expect("short"),
        ..audio
    };
    assert_eq!(refused(&bench, new(text("a"), gone, "")).await, ImporterError::NoSuchImporter);
}

#[tokio::test(start_paused = true)]
async fn an_agent_keeps_a_text_with_the_importer_for_texts() {
    let bench = bench();
    let importer = named(&bench, "Text").await;
    let path = DataPathOwned(MaxLen::new("files/notes.txt".to_owned()).expect("a short path"));
    let new = NewImportOwned { path, ..new(text("level 1 to 3"), importer, "") };
    let job = import(&bench, &Bench::agent(), new).await;
    assert_eq!(bench.ended(job.expect("begun")).await, JobStateOwned::Done);
    let store = bench.commands.captures().store().clone();
    assert!(store.path_value("files/notes.txt").is_some(), "the file lies at its path");
}
