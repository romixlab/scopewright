//! What an agent pays for the figures of a sound (AI-36): the bytes of the answers to the questions one asked about two
//! recordings, of 9 s and 15 s, which took about 150 kB before their rows were columns and their numbers rounded.

use crate::guide::{SoundFolder, example_bench, read_whole};
use crate::{Bench, text};
use serde_json::{Value, json};
use sw_sound_testkit::Clip;

/// Most bytes of all the answers together.
const ANSWERS_BYTES_MAX: usize = 40_000;

/// Most bytes of 147 buckets of one figure.
const BUCKETS_BYTES_MAX: usize = 3_000;

/// Most bytes of the strongest tone and four levels for each of 20 steps.
const TONES_BYTES_MAX: usize = 3_000;

/// Most characters of a number of six digits: a sign, a point, and an exponent or the noughts before the digits.
const NUMBER_CHARS_MAX: usize = 14;

/// The commands the agent had described at once.
const DESCRIBED: [&str; 5] = [
    "session.tapes.open_file",
    "session.jobs.one",
    "capture.tracks",
    "capture.ask",
    "session.analyses.start",
];

/// Samples a second of the recordings.
const RATE: u32 = 8_000;

/// Writes a recording of `seconds` and opens it: a tone that swells, whose levels have all their digits.
async fn opened(folder: &SoundFolder, seconds: u32) -> Bench {
    let sample = |at: u32| {
        let time = f64::from(at) / f64::from(RATE);
        let loud = 9_000.0 * (0.4 * time).sin().abs() + 700.0;
        (loud * (core::f64::consts::TAU * 740.0 * time).sin()).round() as i64
    };
    let samples: Vec<i64> = (0..seconds * RATE).map(sample).collect();
    let file = folder.0.join("recording.wav");
    Clip { rate: RATE, bytes: 2 }.wav(&file, &samples).expect("the recording written");
    let bench = example_bench(folder).await;
    let open = json!({ "path": "session.tapes.open_file", "args": { "path": file, "spill": "Ask" } });
    let answer = bench.ok("execute", open).await;
    read_whole(&bench, &answer["Ok"]["Sound"]["job"]).await;
    bench
}

/// The text of the answer to `question`.
async fn told(bench: &Bench, question: Value) -> String {
    let answer = text(&bench.call("query", json!({ "path": "capture.ask", "args": { "question": question } })).await);
    assert!(answer.starts_with("{\"Ok\""), "{answer}");
    answer
}

/// The answers about one recording: its level over `buckets` parts, its spectrum, and its tones over time.
async fn figures(bench: &Bench, buckets: usize) -> [String; 3] {
    let levels = json!({ "question": "buckets", "track": "Sound", "buckets": buckets, "fields": ["rms"] });
    [
        told(bench, levels).await,
        told(bench, json!({ "question": "spectrum", "track": "Sound" })).await,
        told(bench, json!({ "question": "tones", "track": "Sound" })).await,
    ]
}

/// The numbers in `value`, as they are written.
fn numbers(value: &Value, found: &mut Vec<String>) {
    match value {
        Value::Number(number) if number.is_f64() => found.push(number.to_string()),
        Value::Array(all) => all.iter().for_each(|value| numbers(value, found)),
        Value::Object(fields) => fields.values().for_each(|value| numbers(value, found)),
        _ => {}
    }
}

#[tokio::test(start_paused = true)]
async fn the_figures_of_two_sounds_cost_few_bytes() {
    let folder = SoundFolder::new("cost-short");
    let short = opened(&folder, 9).await;
    let mut answers = figures(&short, 90).await.to_vec();
    let folder = SoundFolder::new("cost-long");
    let long = opened(&folder, 15).await;
    let [buckets, spectrum, tones] = figures(&long, 147).await;
    assert!(buckets.len() <= BUCKETS_BYTES_MAX, "{} bytes: {buckets}", buckets.len());
    assert!(tones.len() <= TONES_BYTES_MAX, "{} bytes: {tones}", tones.len());
    answers.extend([buckets, spectrum, tones]);
    answers.push(text(&long.call("query", json!({ "path": "capture.questions" })).await));
    answers.push(text(&long.call("describe", json!({ "paths": DESCRIBED })).await));
    let sizes: Vec<usize> = answers.iter().map(String::len).collect();
    let sum: usize = sizes.iter().sum();
    assert!(sum <= ANSWERS_BYTES_MAX, "{sum} bytes, of {sizes:?}");
}

#[tokio::test(start_paused = true)]
async fn the_numbers_of_an_answer_have_six_digits() {
    let folder = SoundFolder::new("cost-digits");
    let bench = opened(&folder, 2).await;
    let levels = told(&bench, json!({ "question": "buckets", "track": "Sound", "buckets": 9 })).await;
    let levels: Value = serde_json::from_str(&levels).expect("JSON");
    let mut found = Vec::new();
    numbers(&levels["Ok"]["buckets"], &mut found);
    assert!(found.len() > 9, "levels: {levels}");
    for number in found {
        let digits = number.split('e').next().unwrap_or_default().trim_start_matches(['-', '0', '.']);
        let digits = digits.bytes().filter(u8::is_ascii_digit).count();
        assert!(digits <= 6 && number.len() <= NUMBER_CHARS_MAX, "{number} has {digits} digits");
    }
    let step = &levels["Ok"]["buckets"]["stretches"][0]["step"];
    assert!(
        step.is_u64() || step.as_str().is_some_and(|step| step.contains('/')),
        "a time stays exact: {levels}"
    );
}
