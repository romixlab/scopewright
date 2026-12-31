//! The app without a window, for the tests of the Python package (SCR-3): it listens where a program looks by default, and
//! answers each line of its input with one line of JSON.

use serde_json::{Value, json};
use std::io::{BufRead as _, Write as _};
use sw_app_testkit::{App, Failed, Shown};

fn main() -> Result<(), Failed> {
    let app = App::start(&sw_client::socket_dir()?)?;
    let mut out = std::io::stdout().lock();
    writeln!(out, "ready")?;
    out.flush()?;
    for line in std::io::stdin().lock().lines() {
        let answer = match line?.as_str() {
            "tracks" => Value::Array(app.tracks()?.iter().map(told).collect()),
            "actors" => json!(app.actors()),
            "ask" => {
                app.ask_for_edits()?;
                json!("asked from now on")
            }
            other => return Err(format!("no such question: {other}").into()),
        };
        writeln!(out, "{answer}")?;
        out.flush()?;
    }
    app.close();
    Ok(())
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
