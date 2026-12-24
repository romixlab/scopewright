//! A document of a command as the agent sees it (AI-36): an object, never a text with quotes in it.

use crate::Bench;
use serde_json::json;

#[tokio::test(start_paused = true)]
async fn a_question_and_its_answer_are_objects() {
    let bench = Bench::new().await;
    let ask = |question| json!({ "path": "capture.ask", "args": { "question": question } });
    let answer = bench.ok("query", ask(json!({ "question": "tracks" }))).await;
    assert_eq!(answer["Ok"]["answer"], "tracks", "{answer}");
    let listed = bench.ok("query", json!({ "path": "capture.questions" })).await;
    assert!(listed["Ok"]["questions"].is_array(), "{listed}");
    let refused = bench.ok("query", ask(json!({ "question": "weather" }))).await;
    let why = refused["Err"]["NotAQuestion"]["why"].as_str().expect("a reason");
    assert!(why.contains("weather"), "{refused}");
}

#[tokio::test(start_paused = true)]
async fn the_schema_says_that_an_object_is_taken() {
    let bench = Bench::new().await;
    let told = bench.ok("describe", json!({ "path": "capture.ask" })).await;
    assert_eq!(told["types"]["JsonText"], "JSON object", "{told}");
    let told = bench.ok("describe", json!({ "path": "capture.ask", "full": true })).await.to_string();
    assert!(told.contains("A JSON object, written as it is."), "{told}");
}
