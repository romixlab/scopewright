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
use sw_sound_testkit::Clip;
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
    assert_eq!(questions.len(), eventfull_query::questions().len() + 1, "with `tones`, the app's own");
    let stats = questions.iter().find(|question| question["name"] == "stats").expect("stats");
    assert_eq!(stats["args"], "track, run?, from?, to?, clock?");
    assert!(listed["args"]["clock"].as_str().is_some_and(|told| !told.is_empty()), "told once: {listed}");
    let stats = answer(&bench, &json!({ "question": "questions", "of": "stats" })).await;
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
    let stretches = asked["items"]["stretches"].as_array().expect("stretches");
    assert_eq!(stretches.len(), 1, "one start and one step: {asked}");
    let (first, step) = (
        stretches[0]["start"].as_i64().expect("a start"),
        stretches[0]["step"].as_str().expect("an exact step"),
    );
    assert_eq!((first, step), (start.raw(), "15625/3"), "192 kHz in nanoseconds");
    assert_eq!(stretches[0]["rows"].as_array().map(Vec::len), Some(3), "{asked}");
    for (nth, item) in (0..3).zip(read.items.iter()) {
        assert!((first + nth * 15_625 / 3 - item.at.raw()).abs() <= 1, "row {nth} is a step on, to a tick: {asked}");
    }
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

/// A second of sound from the session's start on: 440 Hz, then from its middle on 3 kHz twice as loud, at 48 kHz.
async fn two_tones(bench: &Bench) {
    let file = bench.root.path().join("tones.wav");
    let sample = |at: i32| {
        let (hertz, loud) = if at < 24_000 { (440.0, 4_000.0) } else { (3_000.0, 8_000.0) };
        let phase = f64::from(at) / 48_000.0 * hertz * core::f64::consts::TAU;
        (phase.sin() * loud).round() as i64
    };
    let samples: Vec<i64> = (0..48_000).map(sample).collect();
    Clip { rate: 48_000, bytes: 2 }.wav(&file, &samples).expect("the clip written");
    sound(bench, file.to_str().expect("text"), Some(SessionTime::new(Nanos::new(0)))).await;
}

/// Buckets have their start and exact step once, and of the columns those asked for.
#[tokio::test(start_paused = true)]
async fn buckets_come_as_columns_with_one_exact_step() {
    let bench = Bench::new();
    two_tones(&bench).await;
    let ask = json!({ "question": "buckets", "track": "Sound", "buckets": 7, "fields": ["rms", "count"] });
    let buckets = answer(&bench, &ask).await;
    let table = &buckets["buckets"];
    assert_eq!(table["columns"], json!(["rms", "count"]), "{buckets}");
    let stretches = table["stretches"].as_array().expect("stretches");
    assert_eq!((stretches.len(), &stretches[0]["start"]), (1, &json!(0)), "{buckets}");
    let ticks = buckets["range"]["end"].as_i64().expect("an end");
    let step = stretches[0]["step"].as_str().map_or_else(|| stretches[0]["step"].to_string(), str::to_owned);
    let exact = if ticks % 7 == 0 {
        (ticks / 7).to_string()
    } else {
        format!("{ticks}/7")
    };
    assert_eq!(step, exact, "{buckets}");
    let rows = stretches[0]["rows"].as_array().expect("rows");
    assert_eq!(rows.iter().map(|row| row[1].as_u64().expect("a count")).sum::<u64>(), 48_000);
    let rms = rows[0][0].as_f64().expect("a level");
    assert!(rms.to_string().len() > 9, "the API keeps the full precision: {rms}");
    let refused = asked(&bench, &json!({ "question": "buckets", "track": "Sound", "fields": ["loud"] }).to_string()).await;
    assert!(refused.expect_err("no such column").to_string().contains("rms"), "names the columns there are");
}

/// `bytes` limits an answer, and its cursor leads through the rows left out.
#[tokio::test(start_paused = true)]
async fn an_answer_keeps_to_the_bytes_asked_for() {
    const BYTES: usize = 1_200;
    let bench = Bench::new();
    two_tones(&bench).await;
    let (mut seen, mut pages, mut cursor) = (0, 0, Value::Null);
    while pages < 100 {
        let ask =
            json!({ "question": "buckets", "track": "Sound", "from": "0s", "to": "1s", "buckets": 100, "bytes": BYTES, "cursor": cursor });
        let mut page = answer(&bench, &ask).await;
        cursor = page["buckets"]["next"].take();
        sw_questions::rounded(&mut page);
        assert!(page.to_string().len() <= BYTES, "{page}");
        let stretch = &page["buckets"]["stretches"][0];
        assert_eq!(stretch["start"].as_u64(), Some(seen as u64 * 10_000_000), "the page starts at its first row");
        seen += stretch["rows"].as_array().expect("rows").len();
        pages += 1;
        if cursor.is_null() {
            break;
        }
    }
    assert_eq!(seen, 100);
    assert!(pages > 1, "one page does not hold them");
    let samples = json!({ "question": "items", "track": "Sound", "limit": 500, "bytes": BYTES });
    let samples = answer(&bench, &samples).await;
    assert!(!samples["items"]["next"].is_null(), "samples too: {samples}");
    let whole = asked(&bench, &json!({ "question": "summary", "bytes": 500 }).to_string()).await;
    if let Err(refused) = whole {
        assert!(refused.to_string().contains("bytes"), "says how many it needs: {refused}");
    }
}

/// The strongest tone of each step, and where its level lies.
#[tokio::test(start_paused = true)]
async fn tones_follow_a_sound_in_time() {
    let bench = Bench::new();
    two_tones(&bench).await;
    let tones = answer(
        &bench,
        &json!({ "question": "tones", "track": "Sound", "from": "0s", "to": "1s", "steps": 10, "bands": 12 }),
    )
    .await;
    assert_eq!(tones["steps"]["columns"], json!(["tone", "tone_rms", "over_floor", "rms", "bands"]), "{tones}");
    let width = tones["bands"]["width"].as_f64().expect("a width");
    assert!((width - 2_000.0).abs() < 50.0, "12 bands up to 24 kHz: {tones}");
    let stretches = tones["steps"]["stretches"].as_array().expect("stretches");
    assert_eq!((stretches.len(), &stretches[0]["step"]), (1, &json!(100_000_000)), "{tones}");
    let rows = stretches[0]["rows"].as_array().expect("rows");
    assert_eq!(rows.len(), 10);
    for (nth, row) in rows.iter().enumerate() {
        let (hertz, band) = if nth < 5 { (440.0, 0) } else { (3_000.0, 1) };
        let tone = row[0].as_f64().expect("a tone");
        assert!((tone - hertz).abs() < 30.0, "step {nth}: {tone} Hz");
        let bands: Vec<f64> = row[4].as_array().expect("bands").iter().map(|level| level.as_f64().expect("a level")).collect();
        let strongest = (0..bands.len()).max_by(|a, b| bands[*a].total_cmp(&bands[*b]));
        assert_eq!(strongest, Some(band), "step {nth}: {bands:?}");
    }
    let few = json!({ "question": "tones", "track": "Sound", "steps": 3, "fields": ["tone"] });
    assert_eq!(answer(&bench, &few).await["steps"]["columns"], json!(["tone"]));
    let bench = Bench::new();
    currents(&bench, 3).await;
    let refused = asked(&bench, r#"{"question":"tones","track":"plug.current","from":"0s","to":"1s"}"#)
        .await
        .expect_err("no samples");
    assert!(refused.to_string().contains("samples"), "{refused}");
}

/// The bands of a spectrum have their width once, its peaks their names once.
#[tokio::test(start_paused = true)]
async fn a_spectrum_tells_its_bands_as_one_column() {
    let bench = Bench::new();
    two_tones(&bench).await;
    let ask = json!({ "question": "spectrum", "track": "Sound", "to": "0.4s", "peaks": 1, "bands": 8 });
    let spectrum = answer(&bench, &ask).await;
    assert_eq!(spectrum["peaks"]["columns"], json!(["frequency", "rms", "level", "over_floor"]), "{spectrum}");
    let tone = spectrum["peaks"]["rows"][0][0].as_f64().expect("a peak");
    assert!((tone - 440.0).abs() < 5.0, "{spectrum}");
    assert_eq!(
        (&spectrum["bands"]["from"], &spectrum["bands"]["columns"]),
        (&json!(0.0), &json!(["rms"])),
        "{spectrum}"
    );
    assert_eq!(spectrum["bands"]["rows"].as_array().map(Vec::len), Some(8));
}
