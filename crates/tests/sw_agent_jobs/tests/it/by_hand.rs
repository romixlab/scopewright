//! The key of the jobs: each check says "not done" on an untouched bench and "done" once the calls of the job were made.

use serde_json::{Value, json};
use std::path::Path;
use std::time::{Duration, Instant};
use sw_agent_jobs::bench::Bench;
use sw_agent_jobs::jobs::{self, After, Kind};
use sw_agent_jobs::looker::{list, number};
use sw_agent_jobs::scene::{self, CONSOLE, FIRST, FRAMES};
use tokio::runtime::{Builder, Runtime};

/// A bench of a test, with its folders.
struct Hand {
    // the bench ends before its folders and its runtime
    bench: Bench,
    given: tempfile::TempDir,
    _own: tempfile::TempDir,
    runtime: Runtime,
}

impl Hand {
    fn new() -> Self {
        let runtime = Builder::new_multi_thread().worker_threads(2).enable_all().build().expect("a runtime");
        let (own, given) = (tempfile::tempdir().expect("a folder"), tempfile::tempdir().expect("a folder"));
        let bench = Bench::new(&runtime, (own.path(), given.path()), Duration::from_millis(1)).expect("a bench");
        Self { bench, given, _own: own, runtime }
    }

    fn call(&self, path: &str, args: Value) -> Value {
        self.runtime.block_on(self.bench.looker.call(path, args)).expect("the call goes through")
    }

    fn track(&self, source: &str) -> Value {
        self.runtime.block_on(scene::track(&self.bench.looker, FIRST, source)).expect("the track")["track"].clone()
    }

    /// The first line of the log with `text`, or the last.
    fn line(&self, text: &str, is_last: bool) -> Value {
        let query = json!({ "track": self.track(CONSOLE), "range": { "start": "0 s", "end": "3600 s" },
            "filter": { "types": [], "text": text }, "limit": 50, "detail": "Line" });
        let items = list(&self.call("capture.items", json!({ "query": query }))["items"]);
        if is_last { items.last() } else { items.first() }.expect("a line").clone()
    }

    /// What the check of `job` says to `answer`.
    fn missing(&self, job: &str, answer: &str) -> Option<String> {
        let job = jobs::all().find(|one| one.name == job).expect("a job");
        let (Kind::Known(check) | Kind::New(check) | Kind::Outside(check)) = job.kind else {
            panic!("a question has no check")
        };
        let after = After {
            bench: &self.bench,
            answer,
            folder: self.given.path(),
            programs: Path::new(""),
        };
        self.runtime.block_on(check(&after)).err().map(|missing| missing.to_string())
    }

    /// Checks `job` before and after `calls`, which give the answer.
    fn job(&self, job: &str, calls: impl FnOnce(&Self) -> String) {
        let before = self.missing(job, "It is done: 7, 6, 12, 260 mA, 2875.25 rpm, 6.0 mm");
        assert!(before.is_some(), "{job} is not done from the start");
        let answer = calls(self);
        self.settles(job, &answer);
    }

    /// Runs an analysis of the track of `source` with `settings` to its end.
    fn analysis(&self, source: &str, settings: Value) {
        let track = self.track(source);
        self.call("session.analyses.start", json!({ "track": track, "settings": settings }));
    }

    fn mark(&self, name: &str, target: Value) {
        self.call("view.mark", json!({ "target": target, "name": name, "kind": "Note" }));
    }

    /// Waits until the check of `job` has nothing to say to `answer`: a job of the session ends a moment after its call.
    fn settles(&self, job: &str, answer: &str) {
        let until = Instant::now() + SETTLES_MAX;
        while let Some(missing) = self.missing(job, answer) {
            assert!(Instant::now() < until, "{job}: {missing}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

/// The longest a job of the session may take here before the test gives up.
const SETTLES_MAX: Duration = Duration::from_secs(60);

#[test]
fn jobs_with_the_log_are_told_done() {
    let hand = Hand::new();
    hand.job("error-link", |hand| {
        let last = hand.line("sensor timeout", true);
        let link = hand.call("view.link", json!({ "target": { "Item": last["lasting"] }, "name": "the last one" }));
        format!("Seven times, the last: {}", link.as_str().expect("a link"))
    });
    hand.job("log-rate", |hand| {
        hand.analysis(CONSOLE, json!({ "Rate": { "window": "1 s", "step": "100 ms" } }));
        String::new()
    });
    hand.job("undo", |hand| {
        let ready = hand.line("ready", false);
        hand.mark("alpha", json!({ "Item": ready["lasting"] }));
        hand.mark("beta", json!({ "Time": format!("{:.9} s", number(&ready["at"]).expect("a time") + 1.0) }));
        hand.call("session.history.undo", json!({}));
        String::new()
    });
    hand.job("mark-and-table", |hand| {
        hand.mark("start", json!({ "Time": hand.line("ready", false)["at"] }));
        let source = json!({ "Track": hand.track(CONSOLE) });
        hand.call("layouts.open_widget", json!({ "kind": "event-table", "source": source, "place": "Beside" }));
        String::new()
    });
}

#[test]
fn jobs_with_the_board_are_told_done() {
    let hand = Hand::new();
    hand.job("vbus-off", |hand| {
        hand.call("devices.pw0.plug.vbus_cycle", json!({ "off": "500 ms" }));
        String::new()
    });
    hand.job("uart-line", |hand| {
        let config = json!({ "baud_rate": "9600 Bd", "data_bits": "Seven", "parity": "Even", "stop_bits": "Stop1",
            "mode": "Asynchronous", "prevent_back_feed": false, "idle_chars": "2 char" });
        hand.call("devices.pw0.uart[1].configure", json!({ "config": config }));
        let send = json!({ "path": "devices.pw0.uart[1].tx", "items": ["68656c6c6f0a"] });
        hand.runtime.block_on(hand.bench.looker.tool("send", send)).expect("it is sent");
        String::new()
    });
}

#[test]
fn jobs_with_data_are_told_done() {
    let hand = Hand::new();
    hand.job("can-ids", |hand| {
        hand.analysis(
            FRAMES,
            json!({ "Filter": { "filter": { "field": "frame.id.Standard", "above": 255.0, "below": 272.0 } } }),
        );
        String::new()
    });
    hand.job("can-dbc", |hand| {
        let text = std::fs::read_to_string(hand.given.path().join("engine.dbc")).expect("the file");
        let file = "files/can/engine.dbc";
        let part = json!({ "path": file, "at": 0, "content": { "Text": text }, "is_last": true, "replace": false });
        hand.call("data.put_file", json!({ "part": part }));
        let frames = json!({ "role": "nb0", "path": FRAMES });
        hand.call("session.can.attach_dbc", json!({ "frames": frames, "file": file, "lanes": ["Engine.Speed"] }));
        "At most 2,875.25 rpm".to_owned()
    });
    hand.job("packets-port", |hand| {
        let path = hand.given.path().join("network.pcap");
        let opened = hand.call("session.tapes.open_file", json!({ "path": path, "spill": "Ask" }));
        // the file is read by a job of the session
        let of_file = |page: &Value| {
            let tracks = list(&page["tracks"]);
            tracks
                .iter()
                .find(|track| track["track"]["run"] == opened["Items"]["run"])
                .map(|track| track["track"].clone())
        };
        let shown = hand.bench.looker.until(("capture.tracks", json!({ "filter": {}, "limit": 100 })), of_file);
        let track = hand.runtime.block_on(shown).expect("the packets");
        let settings = json!({ "Packets": { "filter": "udp.port == 53" } });
        hand.call("session.analyses.start", json!({ "track": track, "settings": settings }));
        "There are six.".to_owned()
    });
    hand.job("sound-clicks", |hand| {
        let path = hand.given.path().join("clicks.wav");
        hand.call("session.tapes.open_file", json!({ "path": path, "spill": "Ask" }));
        "12 clicks".to_owned()
    });
    hand.job("table-fit", |hand| {
        let column = |name: &str, unit: &str, role: &str| json!({ "name": name, "unit": unit, "kind": "Number", "role": role });
        let shape = json!({ "Table": { "columns": [column("position", "mm", "Independent"), column("voltage", "mV", "Measured")] } });
        let new = json!({ "path": "data/peak", "shape": shape, "conditions": [], "note": "", "replace": false });
        let row = |at: u8| json!({ "cells": [{ "Number": at }, { "Number": 1 }] });
        let cells = json!({ "Rows": (0..13).map(row).collect::<Vec<_>>() });
        hand.call("data.create_whole", json!({ "new": new, "cells": cells }));
        "The centre is at 5.99 mm".to_owned()
    });
}
