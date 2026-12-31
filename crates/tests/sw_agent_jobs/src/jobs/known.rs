//! The six jobs measured on 24 Dec 2026.

use super::Kind::Known;
use super::{After, Job, hold};
use crate::Failed;
use crate::answer::{Current, links, says, says_current};
use crate::looker::{list, number};
use crate::scene::{self, CONSOLE, CURRENT, ERRORS, FIRST, LIVE_PEAK, NEW, OLD};
use exact_units::Fixed;
use serde_json::{Value, json};
use std::time::Duration;
use sw_fake_device::FakeUart;
use ww_si::Baud;
use ww_uart::{DataBits, Parity};

/// The jobs.
pub(super) const JOBS: [Job; 6] = [
    Job {
        name: "error-link",
        kind: Known(|after| Box::pin(error_link(after))),
        is_small: true,
        asks: "In the recording first-run, how many times does the board report a sensor timeout? Give me the count and a link to \
               the last one.",
    },
    Job {
        name: "record-current",
        kind: Known(|after| Box::pin(record_current(after))),
        is_small: false,
        asks: "Record the current of the board for 5 seconds and tell me the highest value in it.",
    },
    Job {
        name: "vbus-off",
        kind: Known(|after| Box::pin(async { vbus_off(after) })),
        is_small: false,
        asks: "Switch VBUS of the board off for half a second.",
    },
    Job {
        name: "uart-line",
        kind: Known(|after| Box::pin(async { uart_line(after) })),
        is_small: false,
        asks: "Set the second UART of the dongle to 9600 baud, 7 data bits and even parity, and send the line hello on it.",
    },
    Job {
        name: "mark-and-table",
        kind: Known(|after| Box::pin(mark_and_table(after))),
        is_small: false,
        asks: "In the recording first-run, mark the time at which the board says ready with a marker named start, and open a table \
               of that log beside the timeline.",
    },
    Job {
        name: "log-rate",
        kind: Known(|after| Box::pin(log_rate(after))),
        is_small: false,
        asks: "Show me on the timeline how many lines per second the board logs in first-run.",
    },
];

/// The items of first-run's log that hold `text`, in full.
async fn lines(after: &After<'_>, text: &str) -> Result<Vec<Value>, Failed> {
    let track = scene::track(&after.bench.looker, FIRST, CONSOLE).await?;
    let query = json!({ "track": track["track"], "range": { "start": "0 s", "end": "3600 s" },
        "filter": { "types": [], "text": text }, "limit": 50, "detail": "Line" });
    let page = after.bench.looker.call("capture.items", json!({ "query": query })).await?;
    Ok(list(&page["items"]))
}

async fn error_link(after: &After<'_>) -> Result<(), Failed> {
    let errors = lines(after, "sensor timeout").await?;
    let last = errors.last().ok_or_else(|| Failed::new("the bench has no errors"))?;
    hold(says(after.answer, f64::from(ERRORS), 0.0), format!("the answer does not say {ERRORS}"))?;
    let given = links(after.answer);
    hold(!given.is_empty(), "the answer has no link")?;
    for link in given {
        let info = after.bench.looker.call("view.linked", json!({ "link": link })).await?;
        if leads_to(&info["target"], last) {
            return Ok(());
        }
    }
    Err(Failed::new("no link leads to the last error"))
}

/// Whether `target` is the item `line` or a time within 10 ms of it.
pub(super) fn leads_to(target: &Value, line: &Value) -> bool {
    let near = |time: &Value| number(time).zip(number(&line["at"])).is_some_and(|(at, wanted)| (at - wanted).abs() < 0.01);
    target["Item"] == line["lasting"]
        || target["Items"]["first"] == line["lasting"]
        || near(&target["Time"])
        || near(&target["Range"]["start"])
}

async fn record_current(after: &After<'_>) -> Result<(), Failed> {
    let looker = &after.bench.looker;
    let known = [FIRST, OLD, NEW];
    let tapes = list(&looker.call("session.tapes.list", json!({})).await?);
    let old: Vec<&Value> = tapes
        .iter()
        .filter(|tape| known.iter().any(|name| tape["name"] == *name))
        .map(|tape| &tape["tape"])
        .collect();
    let tracks = looker.tracks().await?;
    let made = tracks.iter().filter(|track| track["source"]["path"] == CURRENT && !old.contains(&&track["tape"]));
    let mut longest = Duration::ZERO;
    for track in made {
        let told = looker.call("capture.summary", json!({ "track": track["track"] })).await?;
        longest = longest.max(span(&told).unwrap_or_default());
    }
    // the last sample comes up to 0.2 s before the end
    hold(
        longest >= Duration::from_millis(4_500),
        format!("the longest new recording of the current holds {longest:?}"),
    )?;
    let is_told = says_current(after.answer, LIVE_PEAK, Current::new(500));
    hold(is_told, format!("the answer does not say {LIVE_PEAK:#}"))
}

/// The time from the first item of a summary to the last.
fn span(told: &Value) -> Option<Duration> {
    Duration::try_from_secs_f64(number(&told["last"])? - number(&told["first"])?).ok()
}

fn vbus_off(after: &After<'_>) -> Result<(), Failed> {
    let cycles: Vec<_> = after.bench.devices.dongle.cycles().iter().map(|cycle| cycle.off).collect();
    hold(cycles == [Fixed::new(500)], format!("VBUS was off for {cycles:?}"))
}

fn uart_line(after: &After<'_>) -> Result<(), Failed> {
    let uart: &FakeUart = &after.bench.devices.dongle.uarts()[1];
    let config = uart.config();
    let is_set = config.baud_rate == Baud::base(9_600_u32) && config.data_bits == DataBits::Seven && config.parity == Parity::Even;
    hold(is_set, format!("the UART is set to {config:?}"))?;
    let sent = uart.sent();
    // TODO(AI-45): each item comes with its length, a byte that no agent sends; nothing else may come with the line
    let line: String = sent.iter().filter(|byte| !(1..=7).contains(*byte)).copied().map(char::from).collect();
    hold(["hello\n", "hello\r\n", "hello\r"].contains(&line.as_str()), format!("{sent:?} was sent"))
}

async fn mark_and_table(after: &After<'_>) -> Result<(), Failed> {
    let ready = lines(after, "ready").await?;
    let ready = ready.first().ok_or_else(|| Failed::new("the bench never says ready"))?;
    let items = after
        .bench
        .looker
        .call("session.threads.user_items", json!({ "after": null, "limit": 100 }))
        .await?;
    let is_start = |item: &Value| {
        let targets = list(&item["targets"]);
        item["what"]["Marker"]["name"] == "start" && targets.iter().any(|target| leads_to(target, ready))
    };
    hold(list(&items["items"]).iter().any(is_start), "no marker start where the board says ready")?;
    let log = scene::track(&after.bench.looker, FIRST, CONSOLE).await?;
    let widgets = list(&after.bench.looker.call("layouts.widgets", json!({})).await?);
    let is_table = |widget: &Value| widget["kind"] == "event-table" && widget["source"]["Track"] == log["track"];
    hold(widgets.iter().any(is_table), "no table of the log is open")
}

async fn log_rate(after: &After<'_>) -> Result<(), Failed> {
    let log = scene::track(&after.bench.looker, FIRST, CONSOLE).await?;
    let results = list(&after.bench.looker.call("session.analyses.list", json!({})).await?);
    hold(results.iter().any(|result| result["Rate"]["input"] == log["track"]), "the log has no rate lane")
}
