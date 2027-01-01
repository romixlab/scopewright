//! A window in memory for the worked calls on the layout as text (PLAT-9): it shows what it is given.

use crate::Bench;
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};
use sw_api_types::SessionId;
use wire_weaver::call::BoxFuture;

struct Shell {
    now: Mutex<Value>,
}

/// Lets `bench` show the timeline over the events.
pub(crate) fn arranged(bench: &Bench) {
    let slot = |id: u64, kind: &str| {
        let place = json!({ "viewport": 0, "floating": false, "alone": false });
        json!({ "id": id, "widget": { "type": kind }, "frame": { "placement": place } })
    };
    let desks = json!({ "": { "timeline": {
        "title": "Timeline",
        "widgets": { "slots": [slot(1, "TimelinePanel"), slot(2, "EventTableWidget")], "next_id": 3, "scope": "s" },
        "tree": { "id": 1, "root": 1, "height": null, "width": null, "tiles": { "next_tile_id": 9, "invisible": [], "tiles": {
            "1": { "Container": { "Linear": { "children": [2, 3], "dir": "Vertical", "shares": { "shares": { "2": 3.0 } } } } },
            "2": { "Pane": 1 },
            "3": { "Pane": 2 },
        } } },
    } } });
    let now = json!({ "windows": [], "shell": { "version": [4, 7], "desks": desks } });
    bench.commands.use_arranger(Arc::new(Shell { now: Mutex::new(now) }));
}

impl sw_commands::Arranger for Shell {
    fn arrangement(&self) -> BoxFuture<'static, Option<Value>> {
        let now = self.now.lock().expect("not poisoned").clone();
        Box::pin(async move { Some(now) })
    }

    fn arrange(&self, arrangement: Value) {
        *self.now.lock().expect("not poisoned") = arrangement;
    }

    fn project_arrangement(&self, _id: SessionId) -> BoxFuture<'static, Option<Value>> {
        self.arrangement()
    }

    fn arrange_project(&self, _id: SessionId, _arrangement: Value) {}
}
