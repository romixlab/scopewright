//! What the tests of the tiles share: the sweep of `eventfull_dataset` open in a tile, in a window that waits for its
//! reads.

use egui::{Ui, vec2};
use egui_kittest::Harness;
use eventfull_dataset::{MemoryTable, TableSource};
use std::sync::Arc;
use sw_api::sw_api_types::{DataPathOwned, DataPlaceOwned, DataRefOwned};
use sw_commands::SettledTasks;
use sw_data_ui::{OpenTable, Reader};
use ve_basics::calls::im_promise::{Runtime, Settings, Wake};
use ww_api::prelude::MaxLen;

/// The path `path` of the project.
pub(crate) fn at(path: &str) -> DataRefOwned {
    let path = DataPathOwned(MaxLen::new(path.to_owned()).expect("a short path"));
    DataRefOwned { place: DataPlaceOwned::Project, path }
}

/// `source` open as `data/<name>`.
pub(crate) fn table(name: &str, source: impl TableSource + 'static) -> OpenTable {
    OpenTable::new(at(&format!("data/{name}")), Arc::new(source))
}

/// The sweep of 401 rows: `frequency`, `gain`, `phase`, `coherence`, three cells missing.
pub(crate) fn sweep() -> OpenTable {
    table("sweep", MemoryTable::sweep())
}

/// A window of 900 by 600 points that shows with `ui` what `make` makes over a [Reader]. A read that a frame starts has
/// ended by the next frame.
pub(crate) fn shown<S: 'static>(make: impl FnOnce(Reader) -> S, ui: impl FnMut(&mut S, &mut Ui) + 'static) -> Harness<'static, S> {
    let (runtime, manual) = Runtime::manual(Wake::None, Settings::default());
    let tasks = Arc::new(SettledTasks::new());
    let state = make(Reader::new(runtime, tasks.clone()));
    let mut h = sw_ui_testkit::settled_with(vec2(900.0, 600.0), (manual, tasks), ui, state);
    ve_theme::setup(&h.ctx);
    h.run_steps(4);
    h
}

/// A read through [Reading](sw_data_ui::Reading) is shown in the frame after the one that asked for it.
#[test]
fn a_tile_shows_what_it_read() {
    use egui_kittest::kittest::Queryable as _;
    let mut h = shown(
        |reader| (sweep(), sw_data_ui::Reading::new(reader), None::<String>),
        |(table, reading, text), ui| {
            if text.is_none() && !reading.is_reading() {
                let source = Arc::clone(&table.source);
                reading.ask(move || source.facts(source.columns().find("gain").map_err(|e| e.to_string())?).map_err(|e| e.to_string()));
            }
            if let Some(facts) = reading.poll() {
                *text = Some(format!("{} missing", facts.expect("the sweep reads").missing.get()));
            }
            ui.label(text.as_deref().unwrap_or("reading"));
        },
    );
    h.run_steps(2);
    h.get_by_label("1 missing");
}
