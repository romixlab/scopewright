//! The page's list as a panel and as a widget of the app's tiles.

use crate::{empty, list};
use egui::{Id, ScrollArea, Ui};
use serde::{Deserialize, Serialize};
use sw_api::Caller;
use sw_api::sw_api_types::{DataPathOwned, DataPlaceOwned};
use sw_api::sw_data_api::{Data as _, ENTRIES_PAGE_MAX, EntryInfoOwned, EntryPageOwned, EntryQueryOwned, EntrySort};
use sw_api::sw_session_api::ChangeKind;
use sw_panels::{Api, Changes, Failed};
use ve_basics::calls::Feed;
use ve_basics::calls::im_promise::Spec;
use ve_theme::Tone;
use ve_theme::loading::SkeletonRows;
use ve_widget::context::Context;
use ve_widget::{FrameSpec, Widget, WidgetInfo};
use ww_si::units::Entry;
use ww_si::{Count, Millis};

/// The list's title, also its tab's name.
pub const DATA_TITLE: &str = "Data";

/// The menu's entry of the list.
pub const DATA_INFO: WidgetInfo = WidgetInfo {
    base_title: DATA_TITLE,
    group_path: "",
    tags: &["data", "files", "tables", "scripts", "pictures", "notes"],
    spawn_fn: || Box::new(DataWidget::default()),
};
inventory::submit!(DATA_INFO);

/// Placeholder rows while the first read runs.
const READING_ROWS: usize = 3;
/// How long after a read that failed the list reads again.
const RETRY: Millis<u32> = Millis::new(1_000);
/// Most entries the list reads; it says how many more there are.
const LISTED_MAX: usize = 50 * ENTRIES_PAGE_MAX;

/// Whether `widget` is the list of the Data page.
pub fn is_data(widget: &dyn Widget) -> bool {
    widget.base_title() == DATA_INFO.base_title
}

/// The entries of a project, as last read.
struct Shown {
    entries: Vec<EntryInfoOwned>,
    /// How many more there are.
    left_out: Count<Entry, u64>,
}

/// Reads the entries of the project, page after page.
async fn read(api: Caller) -> Result<Shown, Failed> {
    let cx = api.cx();
    let area = api.data();
    let mut shown = Shown { entries: Vec::new(), left_out: Count::new(0) };
    let mut after: Option<DataPathOwned> = None;
    loop {
        let query = EntryQueryOwned {
            place: DataPlaceOwned::Project,
            under: None,
            kind: None,
            text: None,
            sort: EntrySort::Path,
        };
        let EntryPageOwned { entries, left_out, next, .. } = area.list(&cx, query, after).await?;
        shown.entries.extend(entries.into_inner());
        shown.left_out = left_out;
        after = next;
        if after.is_none() || shown.entries.len() >= LISTED_MAX {
            return Ok(shown);
        }
    }
}

/// The list of what a project keeps beside its recordings.
pub struct DataPanel {
    api: Api,
    feed: Feed<Shown, Failed, Changes>,
    shown: Option<Shown>,
    failed: Option<String>,
}

impl DataPanel {
    /// A list over `api`, the command API behind its gate.
    pub fn new(api: Api) -> Self {
        let feed = sw_panels::following(api.clone(), |kind| matches!(kind, ChangeKind::Data | ChangeKind::Scripts));
        Self { api, feed, shown: None, failed: None }
    }

    /// The entries listed, as last read.
    pub fn entries(&self) -> usize {
        self.shown.as_ref().map_or(0, |shown| shown.entries.len())
    }

    /// A frame of the list: reads when something changed, and draws; never blocks.
    pub fn ui(&mut self, ui: &mut Ui) {
        self.poll(ui.ctx());
        if let Some(why) = &self.failed {
            ve_theme::props::notice(ui, Tone::Crit, format!("The data could not be read: {why}"));
        }
        match &self.shown {
            Some(shown) if shown.entries.is_empty() => empty::ui(ui),
            Some(shown) => {
                ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                    list::ui(ui, &shown.entries);
                    if shown.left_out.get() > 0 {
                        // spirit-level: allow(ui-more-count) the list is bounded, and these entries were not read
                        ui.weak(format!("{} more entries are not listed.", shown.left_out.get()));
                    }
                });
            }
            None if self.failed.is_none() => {
                ui.add(SkeletonRows::new(READING_ROWS).waiting_for("The entries of the project"));
            }
            None => {}
        }
    }

    fn poll(&mut self, ctx: &egui::Context) {
        let api = &self.api;
        for done in self.feed.poll(ctx, || sw_panels::run(api, Spec::read("data.list"), read)) {
            if let Ok(shown) = done {
                self.shown = Some(shown);
                self.failed = None;
            }
        }
        if let Some(why) = sw_panels::failed_read(&mut self.feed, ctx, RETRY) {
            // What was listed is no longer known to be true.
            self.failed = Some(why);
            self.shown = None;
        }
    }
}

/// The list in a tile; nothing of it is saved, since it reads the project again at each start.
#[derive(Default, Serialize, Deserialize)]
pub struct DataWidget {
    #[serde(skip)]
    panel: Option<DataPanel>,
    #[serde(skip)]
    home: sw_panels::Home,
}

#[typetag::serde]
impl Widget for DataWidget {
    fn init(&mut self, cx: &Context) {
        self.home = sw_panels::Home::of(cx);
        self.panel = sw_panels::api(cx, &self.home).map(DataPanel::new);
    }

    fn moved(&mut self, ctx: &egui::Context) {
        self.home.moved(ctx);
    }

    fn base_title(&self) -> &'static str {
        DATA_INFO.base_title
    }

    fn ui(&mut self, ui: &mut Ui, _cx: &Context, _id: Id) {
        sw_panels::tile::show(self, ui, |widget| widget.panel.as_mut(), DataPanel::ui);
    }

    fn frame_spec(&self) -> FrameSpec {
        FrameSpec {
            about: "What the project keeps beside its recordings: tables, pictures, files, scripts and settings.".to_owned(),
            stats: self.panel.iter().map(|panel| ("entries".to_owned(), panel.entries().to_string())).collect(),
            ..FrameSpec::default()
        }
    }
}
