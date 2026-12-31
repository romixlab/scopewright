//! The app without a window, for the tests of the Python package (SCR-3): it listens where a program looks by default, and
//! answers each line of its input with one line of JSON.

use serde_json::{Value, json};
use std::io::Write as _;
use sw_app_testkit::{App, Failed, Shown};

fn main() -> Result<(), Failed> {
    let app = App::start(&sw_client::socket_dir()?)?;
    say("ready")?;
    for line in std::io::stdin().lines() {
        say(&answer(&app, &line?)?.to_string())?;
    }
    app.close();
    Ok(())
}

/// Writes `line` at once: whoever asked waits for it.
fn say(line: &str) -> Result<(), Failed> {
    let mut out = std::io::stdout();
    writeln!(out, "{line}")?;
    out.flush()?;
    Ok(())
}

/// What `app` answers to `question`.
fn answer(app: &App, question: &str) -> Result<Value, Failed> {
    match question {
        "tracks" => Ok(app.tracks()?.iter().map(told).collect()),
        "actors" => Ok(json!(app.actors())),
        "ask" => {
            app.ask_for_edits()?;
            Ok(json!("asked from now on"))
        }
        other => Err(format!("no such question: {other}").into()),
    }
}

/// `track` as JSON, its times in nanoseconds of the session.
fn told(track: &Shown) -> Value {
    let items: Vec<Value> = track.items.iter().map(|(at, line)| json!([at.get(), line])).collect();
    let numbers: Vec<Value> = track.numbers.iter().map(|(at, number)| json!([at.get(), number])).collect();
    json!({
        "name": track.name,
        "kind": format!("{:?}", track.kind),
        "unit": track.unit,
        "items": items,
        "numbers": numbers,
    })
}
