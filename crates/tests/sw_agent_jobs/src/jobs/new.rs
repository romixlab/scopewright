//! The jobs over MCP added to the six: CAN, comparing, tables, scripts, packets, sound, undo.

use super::Kind::New;
use super::known::leads_to;
use super::{After, Job, hold};
use crate::Failed;
use crate::answer::{Current, says, says_current};
use crate::files::{CLICKS, PORT_PACKETS};
use crate::looker::{list, number};
use crate::scene::{self, FIRST, FRAMES, FRAMES_KEPT, MORE_CURRENT, SPEED_TOP};
use serde_json::{Value, json};

/// The jobs.
pub(super) const JOBS: [Job; 8] = [
    Job {
        name: "can-ids",
        kind: New(|after| Box::pin(can_ids(after))),
        is_small: true,
        asks: "Keep only the CAN frames of first-run with the identifiers 0x100 to 0x10F, as a lane of their own.",
    },
    Job {
        name: "can-dbc",
        kind: New(|after| Box::pin(can_dbc(after))),
        is_small: false,
        asks: "The file engine.dbc in this folder describes the CAN bus of the recording first-run. Decode the bus with it and tell me \
               the highest engine speed.",
    },
    Job {
        name: "compare",
        kind: New(|after| Box::pin(async { compare(after) })),
        is_small: false,
        asks: "Compare the recordings old-board and new-board: how much more current does the new board draw on average?",
    },
    Job {
        name: "table-fit",
        kind: New(|after| Box::pin(table_fit(after))),
        is_small: true,
        asks: "Keep these measurements in the project as a table with units, position in mm and voltage in mV, then fit a peak to them \
               and tell me its centre: 0 mm 0.5 mV, 1 mm 2.6 mV, 2 mm 10.0 mV, 3 mm 28.7 mV, 4 mm 60.7 mV, 5 mm 94.6 mV, 6 mm 109.0 mV, \
               7 mm 92.7 mV, 8 mm 58.2 mV, 9 mm 27.0 mV, 10 mm 9.2 mV, 11 mm 2.3 mV, 12 mm 0.4 mV.",
    },
    Job {
        name: "script",
        kind: New(|after| Box::pin(script(after))),
        is_small: false,
        asks: "Write a script named settle in the project that reads the current of the board 10 times, 200 ms apart, and puts the \
               values into a table named settle. Run it.",
    },
    Job {
        name: "packets-port",
        kind: New(|after| Box::pin(packets_port(after))),
        is_small: true,
        asks: "Open network.pcap from this folder and show the packets of port 53 as a lane of their own. How many are there?",
    },
    Job {
        name: "sound-clicks",
        kind: New(|after| Box::pin(sound_clicks(after))),
        is_small: false,
        asks: "Open the sound clicks.wav from this folder. How many clicks does it have?",
    },
    Job {
        name: "undo",
        kind: New(|after| Box::pin(undo(after))),
        is_small: false,
        asks: "Put a marker named alpha where the board says ready in first-run, and another named beta one second later. Then undo \
               your last step.",
    },
];

/// The results of analyses of the kind `kind`.
async fn results(after: &After<'_>, kind: &str) -> Result<Vec<Value>, Failed> {
    let all = list(&after.bench.looker.call("session.analyses.list", json!({})).await?);
    Ok(all.into_iter().filter_map(|mut result| result.get_mut(kind).map(Value::take)).collect())
}

async fn can_ids(after: &After<'_>) -> Result<(), Failed> {
    let frames = scene::track(&after.bench.looker, FIRST, FRAMES).await?;
    let lanes = results(after, "Filter").await?;
    let kept: Vec<_> = lanes
        .iter()
        .filter(|lane| lane["input"] == frames["track"])
        .filter_map(|lane| number(&lane["events"]))
        .collect();
    hold(
        kept.contains(&f64::from(FRAMES_KEPT.get())),
        format!("filters of the frames keep {kept:?}, not {FRAMES_KEPT}"),
    )
}

async fn can_dbc(after: &After<'_>) -> Result<(), Failed> {
    let sources = list(&after.bench.looker.call("session.sources.list", json!({})).await?);
    hold(sources.iter().any(|source| source["kind"] == "Decoded"), "no decoder is attached to the bus")?;
    hold(
        says(after.answer, f64::from(SPEED_TOP.get()) / 4.0, 0.3),
        format!("the answer does not say {SPEED_TOP:#}"),
    )
}

fn compare(after: &After<'_>) -> Result<(), Failed> {
    let is_told = says_current(after.answer, MORE_CURRENT, Current::new(1_000));
    hold(is_told, format!("the answer does not say {MORE_CURRENT:#}"))
}

/// The tables of the project, each with its path and how many rows.
async fn tables(after: &After<'_>) -> Result<Vec<(String, f64)>, Failed> {
    let query = json!({ "place": "Project", "under": null, "kind": "Datasets", "text": null, "sort": "Path" });
    let page = after.bench.looker.call("data.list", json!({ "query": query, "after": null })).await?;
    let told = |entry: &Value| Some((entry["path"].as_str()?.to_owned(), number(&entry["kind"]["Table"]["rows"])?));
    Ok(list(&page["entries"]).iter().filter_map(told).collect())
}

async fn table_fit(after: &After<'_>) -> Result<(), Failed> {
    let mut has_units = false;
    for (path, rows) in tables(after).await? {
        let at = json!({ "place": "Project", "path": path });
        let told = after.bench.looker.call("data.describe", json!({ "at": at, "from_column": null })).await?;
        let units: Vec<Value> = list(&told["columns"]).iter().map(|column| column["column"]["unit"].clone()).collect();
        has_units |= rows >= 13.0 && units.iter().any(|unit| unit == "mm") && units.iter().any(|unit| unit == "mV");
    }
    hold(has_units, "no table of 13 rows with mm and mV")?;
    hold(says(after.answer, 6.0, 0.06), "the answer does not say that the peak is at 6.0 mm")
}

async fn script(after: &After<'_>) -> Result<(), Failed> {
    let scripts = list(&after.bench.looker.call("scripts.list", json!({})).await?);
    hold(scripts.iter().any(|script| script["name"] == "settle"), "no script settle")?;
    let tables = tables(after).await?;
    let is_made = tables.iter().any(|(path, rows)| path.contains("settle") && *rows == 10.0);
    hold(is_made, format!("no table settle of 10 rows among {tables:?}"))
}

async fn packets_port(after: &After<'_>) -> Result<(), Failed> {
    let lanes = results(after, "Packets").await?;
    let kept: Vec<_> = lanes.iter().filter_map(|lane| number(&lane["packets"])).collect();
    hold(
        kept.contains(&f64::from(PORT_PACKETS.get())),
        format!("lanes of packets hold {kept:?}, not {PORT_PACKETS}"),
    )?;
    hold(
        says(after.answer, f64::from(PORT_PACKETS.get()), 0.0),
        format!("the answer does not say {PORT_PACKETS}"),
    )
}

async fn sound_clicks(after: &After<'_>) -> Result<(), Failed> {
    let tracks = after.bench.looker.tracks().await?;
    let is_open = tracks.iter().any(|track| track["file"].as_str().is_some_and(|file| file.contains("clicks")));
    hold(is_open, "the sound is not open")?;
    hold(says(after.answer, f64::from(CLICKS), 0.0), format!("the answer does not say {CLICKS}"))
}

async fn undo(after: &After<'_>) -> Result<(), Failed> {
    let items = after
        .bench
        .looker
        .call("session.threads.user_items", json!({ "after": null, "limit": 100 }))
        .await?;
    let items = list(&items["items"]);
    let names: Vec<&str> = items.iter().filter_map(|item| item["what"]["Marker"]["name"].as_str()).collect();
    hold(names == ["alpha"], format!("the markers are {names:?}"))?;
    let line = scene::track(&after.bench.looker, FIRST, scene::CONSOLE).await?;
    let query = json!({ "track": line["track"], "range": { "start": "0 s", "end": "3600 s" },
        "filter": { "types": [], "text": "ready" }, "limit": 1, "detail": "Line" });
    let ready = after.bench.looker.call("capture.items", json!({ "query": query })).await?;
    let is_there = list(&items[0]["targets"]).iter().any(|target| leads_to(target, &ready["items"][0]));
    hold(is_there, "alpha is not where the board says ready")
}
