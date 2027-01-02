//! `reports` through the gate (PLAT-80): anyone fills a report in, the person alone sends it.

use crate::Bench;
use crate::newcomer::replaces_the_agent;
use crate::session::refused;
use std::sync::Arc;
use sw_api::Scopewright as _;
use sw_api::sw_api_types::AreaId;
use sw_commands::{FakeReportDesk, ReportAsked};
use sw_report_api::{DraftId, DraftOutcome, ReportDraftOwned, ReportError, Reports as _};
use wire_weaver::call::ErrorKind;
use ww_api::prelude::MaxLen;

/// Shows a window, which keeps what it is asked for.
fn shown(bench: &Bench) -> Arc<FakeReportDesk> {
    let window = FakeReportDesk::new();
    bench.commands.use_report_desk(window.clone());
    window
}

/// The title, the writer and the number of areas of each report filled in since the last call.
fn filled(window: &FakeReportDesk) -> Vec<(String, String, usize)> {
    let asked = window.take_asked().into_iter();
    asked
        .map(|asked| match asked {
            ReportAsked::Fill(filled) => (filled.draft.title.to_string(), filled.by, filled.areas.len()),
            other => panic!("a report filled in, not {other:?}"),
        })
        .collect()
}

fn text<const MAX: usize>(text: &str) -> MaxLen<String, MAX> {
    MaxLen::new(text.to_owned()).expect("short")
}

fn draft(title: &str, areas: Vec<AreaId>) -> ReportDraftOwned {
    ReportDraftOwned {
        title: text(title),
        done: text("opened the view"),
        expected: text("a curve"),
        seen: text("an empty view"),
        guess: text("the range is empty"),
        areas: MaxLen::new(areas).expect("few"),
    }
}

#[tokio::test(start_paused = true)]
async fn an_agent_fills_a_report_in_and_hears_one_word_of_it() {
    let bench = Bench::new();
    let window = shown(&bench);
    let reports = bench.served.reports();
    let id = reports.draft(&Bench::agent(), draft("Empty view", vec![])).await.expect("the window is there");
    let again = reports.draft(&Bench::agent(), draft("Empty XY view", vec![])).await.expect("the same one");
    assert_eq!(again, id, "an open draft is changed, no second one opened");
    let filled = filled(&window);
    assert_eq!(filled.len(), 2);
    assert_eq!(filled[1].0, "Empty XY view");
    assert!(!filled[1].1.is_empty(), "the window can say who wrote it");
    assert_eq!(reports.outcome(&Bench::agent(), id).await.expect("its own"), DraftOutcome::Open);
    assert_eq!(
        refused(reports.outcome(&Bench::person(), id).await),
        Some(ReportError::UnknownDraft),
        "its owner's alone"
    );

    bench.commands.report_became(id, DraftOutcome::Saved);
    bench.commands.report_became(id, DraftOutcome::Closed);
    assert_eq!(
        reports.outcome(&Bench::agent(), id).await.expect("its own"),
        DraftOutcome::Saved,
        "closing hides nothing"
    );
    let next = reports.draft(&Bench::agent(), draft("Another", vec![])).await.expect("a new one");
    assert_ne!(next, id);
}

#[tokio::test(start_paused = true)]
async fn an_agent_sends_saves_and_switches_nothing() {
    let bench = Bench::new();
    let window = shown(&bench);
    let reports = bench.served.reports();
    let agent = Bench::agent();
    reports.draft(&agent, draft("Empty view", vec![])).await.expect("a draft is allowed");
    let kinds = [
        reports.send(&agent).await.expect_err("a person sends").kind(),
        reports.issue(&agent).await.expect_err("a person opens an issue").kind(),
        reports.save(&agent, text("/tmp/report.zip")).await.expect_err("a person saves").kind(),
        reports.set(&agent, text("values"), true).await.expect_err("a person switches").kind(),
        reports.open(&agent, text("/tmp/report.zip")).await.expect_err("a person opens").kind(),
    ];
    assert_eq!(kinds, [Some(ErrorKind::Denied); 5]);
    assert_eq!(filled(&window).len(), 1, "none of them reached the window");
    let receipt = reports.send(&Bench::person()).await.expect("the person's own call");
    assert_eq!(receipt.as_str(), FakeReportDesk::RECEIPT);
}

#[tokio::test(start_paused = true)]
async fn a_draft_the_window_does_not_take_is_none() {
    let bench = Bench::new();
    let no_window = bench.served.reports().draft(&Bench::agent(), draft("Empty view", vec![])).await;
    assert_eq!(no_window.expect_err("no window").kind(), Some(ErrorKind::Unavailable));
    let window = shown(&bench);
    let reports = bench.served.reports();
    window.refuse(ReportError::Busy);
    assert_eq!(refused(reports.draft(&Bench::agent(), draft("Empty view", vec![])).await), Some(ReportError::Busy));
    let unknown = reports.outcome(&Bench::agent(), DraftId(1)).await;
    assert_eq!(refused(unknown), Some(ReportError::UnknownDraft));
}

#[tokio::test(start_paused = true)]
async fn an_area_not_given_to_the_agent_is_in_no_report() {
    let bench = Bench::new();
    let window = shown(&bench);
    let held = crate::pictures::kept(&bench, 4);
    let reports = bench.served.reports();
    let refused_draft = reports.draft(&Bench::agent(), draft("Empty view", vec![held.id()])).await;
    assert_eq!(refused(refused_draft), Some(ReportError::UnknownArea));
    assert!(filled(&window).is_empty());
    reports
        .draft(&Bench::person(), draft("Mine", vec![held.id()]))
        .await
        .expect("the person sees every area");
    let filled = filled(&window);
    assert_eq!((filled[0].0.as_str(), filled[0].2), ("Mine", 1));
}

#[tokio::test(start_paused = true)]
async fn a_draft_is_for_nobody_who_gets_the_connection_of_its_writer() {
    let bench = Bench::new();
    let _window = shown(&bench);
    let reports = bench.served.reports();
    let id = reports.draft(&Bench::agent(), draft("Empty view", vec![])).await.expect("the window is there");
    replaces_the_agent(&bench);
    assert_eq!(refused(reports.outcome(&Bench::agent(), id).await), Some(ReportError::UnknownDraft));
    let next = reports.draft(&Bench::agent(), draft("Another", vec![])).await.expect("a new one");
    assert_ne!(next, id, "its own draft");
}
