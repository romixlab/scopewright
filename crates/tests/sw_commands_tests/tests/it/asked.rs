//! `capture.questions` and `capture.ask` (AI-36): eventfull's questions over the open project.

use crate::Bench;
use crate::closed::reopened;
use crate::files::sound;
use crate::project::at;
use crate::reads::{everything, listed, of_text, page, query, span};
use crate::record::{of_pw0, record, recorded};
use crate::sound::clip;
use serde_json::{Value, json};
use std::time::Duration;
use sw_api::Scopewright as _;
use sw_api_types::SessionTime;
use sw_capture_api::{AskErrorOwned, Capture as _, JsonTextOwned};
use sw_session_api::{Project as _, Session as _};
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;
use ww_si::{Fixed, Nanos};

fn document(json: &str) -> JsonTextOwned {
    JsonTextOwned { json: MaxLen::new(json.to_owned()).expect("short") }
}

async fn asked(bench: &Bench, question: &str) -> Result<Value, AskErrorOwned> {
    match bench.served.capture().ask(&Bench::agent(), document(question)).await {
        Ok(answer) => Ok(serde_json::from_str(&answer.json).expect("the answer is JSON")),
        Err(CallError::Api(error)) => Err(error),
        Err(error) => panic!("{question}: {error}"),
    }
}

pub(crate) async fn answer(bench: &Bench, question: &Value) -> Value {
    asked(bench, &question.to_string()).await.unwrap_or_else(|error| panic!("{question}: {error}"))
}

/// The project of `bench` with a current of 0, 1, .. mA, one sample a millisecond, still recording.
async fn currents(bench: &Bench, count: usize) {
    let tape = record(bench, of_pw0(&["plug.current"])).await.expect("a tape");
    recorded(bench, tape, 0).await;
    for nth in 0..count {
        tokio::time::advance(Duration::from_millis(1)).await;
        bench.device.plug().measure(Fixed::new(i32::try_from(nth).expect("few")));
        recorded(bench, tape, nth + 1).await;
    }
}

#[tokio::test(start_paused = true)]
async fn the_questions_are_listed_with_their_arguments() {
    let bench = Bench::new();
    let listed = bench.served.capture().questions(&Bench::agent()).await.expect("listed");
    let listed: Value = serde_json::from_str(&listed.json).expect("JSON");
    let questions = listed["questions"].as_array().expect("a list");
    assert_eq!(questions.len(), eventfull_query::questions().len());
    let stats = questions.iter().find(|question| question["name"] == "stats").expect("stats");
    assert_eq!(stats["args"][0]["name"], "track");
    assert_eq!(stats["args"][0]["required"], true);
}

#[tokio::test(start_paused = true)]
async fn a_running_recording_answers_with_what_it_has() {
    let bench = Bench::new();
    currents(&bench, 5).await;
    let stats = answer(&bench, &json!({ "question": "stats", "track": "plug.current" })).await;
    assert_eq!(stats["answer"], "stats");
    assert_eq!(stats["count"], 5, "{stats}");
    let value = stats["fields"]
        .as_array()
        .expect("fields")
        .iter()
        .find(|field| field["name"] == "value")
        .expect("its number");
    assert_eq!((&value["unit"], &value["most"]), (&json!("A"), &json!(0.004)), "4 mA in the unit itself");
    let tracks = answer(&bench, &json!({ "question": "tracks" })).await;
    assert_eq!(tracks["tracks"]["rows"][0]["writing"], true, "{tracks}");
}

/// A saved and an opened project answer as the unsaved one did.
#[tokio::test(start_paused = true)]
async fn the_answers_are_the_same_after_a_save_and_in_the_opened_project() {
    let kept = tempfile::tempdir().expect("a folder that outlives the bench");
    let bench = Bench::on_files();
    currents(&bench, 20).await;
    bench.served.capture().stop(&Bench::person(), None).await.expect("it records");
    let questions = [
        json!({ "question": "stats", "track": "plug.current" }),
        json!({ "question": "buckets", "track": "plug.current", "buckets": 4 }),
        json!({ "question": "histogram", "track": "plug.current", "field": "value", "bins": 4 }),
        json!({ "question": "search", "track": "plug.current", "field": "value", "above": 0.015 }),
        json!({ "question": "items", "track": "plug.current", "limit": 3 }),
    ];
    let mut before = Vec::new();
    for question in &questions {
        before.push(answer(&bench, question).await);
    }
    let (bench, _) = reopened(bench, &kept.path().join("asked.wwt")).await;
    for (question, before) in questions.iter().zip(before) {
        assert_eq!(answer(&bench, question).await, before, "{question}");
    }
}

/// A sound counts samples on a clock of its own; its times are told as the other reads tell them.
#[tokio::test(start_paused = true)]
async fn the_times_of_a_sound_are_on_the_sessions_clock() {
    let bench = Bench::new();
    let file = bench.root.path().join("ice.wav");
    clip(&file);
    let start = SessionTime::new(Nanos::new(5_000_000_000));
    sound(&bench, file.to_str().expect("text"), Some(start)).await;
    let track = listed(&bench, everything()).await.remove(0).track;
    let read = page(&bench, query(track, span(0, 10_000))).await;
    let asked = answer(
        &bench,
        &json!({ "question": "items", "track": format!("{:016x}", track.track.0), "from": "5s", "limit": 3 }),
    )
    .await;
    let rows = asked["items"]["rows"].as_array().expect("rows");
    assert_eq!(rows.len(), 3, "{asked}");
    for (row, item) in rows.iter().zip(read.items.iter()) {
        assert_eq!(row["at"]["start"], item.at.raw(), "{asked}");
    }
    assert_eq!(rows[0]["at"]["start"], start.raw());
}

/// An answer too long for a reply has fewer rows, and its cursor leads through all of them.
#[tokio::test(start_paused = true)]
async fn a_long_list_is_cut_to_the_reply_and_goes_on_at_its_cursor() {
    const COUNT: usize = 1_000;
    let bench = Bench::new();
    currents(&bench, COUNT).await;
    let mut seen = 0;
    let mut pages = 0;
    let mut cursor = Value::Null;
    loop {
        let mut question = json!({ "question": "items", "track": "plug.current", "limit": 1000 });
        if !cursor.is_null() {
            question["cursor"] = cursor;
        }
        let page = answer(&bench, &question).await;
        seen += page["items"]["rows"].as_array().expect("rows").len();
        pages += 1;
        cursor = page["items"]["next"].clone();
        if cursor.is_null() {
            break;
        }
        assert!(pages < COUNT, "the cursor goes on");
    }
    assert_eq!(seen, COUNT);
    assert!(pages > 1, "one reply does not hold them");
}

#[tokio::test(start_paused = true)]
async fn a_refusal_says_why() {
    let bench = Bench::new();
    of_text(&bench).await;
    for wrong in [
        "nothing",
        "[]",
        r#"{"question":"cook"}"#,
        r#"{"question":"stats","track":"a","colour":1}"#,
    ] {
        let refused = asked(&bench, wrong).await.expect_err(wrong);
        assert!(matches!(refused, AskErrorOwned::NotAQuestion { .. }), "{wrong}: {refused:?}");
    }
    let refused = asked(&bench, r#"{"question":"stats","track":"voltage"}"#).await.expect_err("no such track");
    assert!(matches!(refused, AskErrorOwned::NoAnswer { .. }), "{refused:?}");
    assert!(refused.to_string().contains("voltage"), "{refused}");
}

/// `check` reads the project's file, which a session in memory does not have.
#[tokio::test(start_paused = true)]
async fn a_check_needs_a_file() {
    let bench = Bench::new();
    let refused = asked(&bench, r#"{"question":"check"}"#).await.expect_err("no file");
    assert!(refused.to_string().contains("file"), "{refused}");
    let kept = tempfile::tempdir().expect("a folder that outlives the bench");
    let bench = Bench::on_files();
    let saved = bench
        .served
        .session()
        .project()
        .save_as(&Bench::person(), at(&kept.path().join("checked.wwt")))
        .await;
    saved.expect("saved");
    assert_eq!(answer(&bench, &json!({ "question": "check" })).await["answer"], "check");
}
