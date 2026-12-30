//! A table of the project through `session.exports`: offered, shown before, given as text and written, for a person and
//! for an agent under the same question (DATA-4, FILE-15).

use crate::Bench;
use crate::data_tables::fill;
use crate::exports::{agent_exports, id, settings, start};
use sw_api::Scopewright as _;
use sw_api::sw_api_types::DataPathOwned;
use sw_exports_api::{ExportKind, ExportRefused, ExportWhatOwned, Exports as _, TableExportOwned};
use sw_session_api::{JobStateOwned, Session as _, SessionError};
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;
use ww_si::Count;

fn path(text: &str) -> DataPathOwned {
    DataPathOwned(MaxLen::new(text.to_owned()).expect("short"))
}

/// The table that [fill] makes.
fn gain() -> ExportWhatOwned {
    ExportWhatOwned::Table(TableExportOwned { path: path("data/bench/gain") })
}

#[tokio::test(start_paused = true)]
async fn a_table_is_offered_shown_and_written() {
    let bench = Bench::on_files();
    let person = Bench::person();
    fill(&bench, &person, false, &[1.5, f64::NAN]).await.expect("whole");
    let session = bench.served.session();
    let offers = session.exports().table_offers(&person, path("data/bench/gain")).await.expect("the offers");
    let off = |kind: ExportKind| {
        let offer = offers.iter().find(|offer| offer.kind == kind && offer.format == id("csv"));
        offer.expect("listed").off.as_ref().map(|why| why.as_str().to_owned())
    };
    assert_eq!(off(ExportKind::Table), None);
    assert!(off(ExportKind::Findings).is_some_and(|why| why.contains("recipe")));

    let shown = session.exports().preview(&person, gain(), id("csv"), settings("")).await.expect("a preview");
    assert_eq!((shown.columns_total.get(), shown.rows_total.map(Count::get)), (1, Some(2)));
    let text = session.exports().text(&person, gain(), settings("")).await.expect("a text");
    assert!(text.contains("1.5"), "{}", text.as_str());

    let job = start(&bench, &person, &gain(), ("gain.csv", &[])).await.expect("started");
    assert_eq!(bench.ended(job).await, JobStateOwned::Done);
    let csv = std::fs::read_to_string(bench.root.path().join("projects").join("gain.csv")).expect("the file");
    assert!(csv.ends_with("1.5\nn/a\n") || csv.ends_with("1.5\r\nn/a\r\n"), "{csv}");
}

#[tokio::test(start_paused = true)]
async fn an_agent_writes_a_table_once_the_person_agrees() {
    let bench = Bench::on_files();
    fill(&bench, &Bench::agent(), false, &[2.0]).await.expect("whole");
    let outside = bench.root.path().join("outside.csv");
    let refused = agent_exports(&bench, &gain(), outside.to_str().expect("text")).await;
    assert!(matches!(refused, Err(CallError::Api(SessionError::PathRefused))), "{refused:?}");
    let job = agent_exports(&bench, &gain(), "gain").await.expect("in the projects folder");
    assert_eq!(bench.ended(job).await, JobStateOwned::Done);
    assert!(bench.root.path().join("projects").join("gain.csv").is_file());
}

#[tokio::test(start_paused = true)]
async fn a_path_without_a_table_is_refused_with_the_reason() {
    let bench = Bench::on_files();
    let person = Bench::person();
    let none = path("data/bench/none");
    let refused = bench.served.session().exports().table_offers(&person, none.clone()).await;
    let why = |error| match error {
        CallError::Api(SessionError::Export { why }) => why,
        other => panic!("a reason: {other:?}"),
    };
    assert_eq!(why(refused.expect_err("nothing there")), ExportRefused::NoTable);
    let what = ExportWhatOwned::Table(TableExportOwned { path: none });
    let refused = start(&bench, &person, &what, ("none.csv", &[])).await;
    assert_eq!(why(refused.expect_err("nothing there")), ExportRefused::NoTable);

    fill(&bench, &person, false, &[1.0]).await.expect("whole");
    let what = ExportWhatOwned::Findings(TableExportOwned { path: path("data/bench/gain") });
    let refused = bench.served.session().exports().text(&person, what, settings("")).await;
    assert_eq!(why(refused.expect_err("no recipe")), ExportRefused::NoFindings);
}
