//! The export of a table from its tile (FILE-15): its data by `session.exports`, as an agent exports it, and a picture of
//! its plot or of its chart, which says the same of the table as the file does.

use crate::finder::Place;
use crate::open::name_of;
use crate::table::{Still, TableTile};
use egui::{Context, Vec2};
use eventfull_dataset::Condition;
use sw_api::sw_api_types::{DataPlaceOwned, DataRefOwned};
use sw_export_ui::{
    ExportRequest, ExportSource, ExportWindows, FilmView, First, PictureFact, PictureRequest, PictureView, ViewSpans, table_facts,
};
use sw_panels::{Api, Failed, Home};
use ve_basics::calls::im_promise::Promise;

/// Why the data of a table elsewhere is not exported.
const ELSEWHERE: &str = "Only a table of the project goes out as data: put it into the project first";
/// Why a table takes no span.
const NO_SPAN: &str = "The picture is of what the plot shows: zoom the plot to draw another part";
/// What a table has in the place of a span.
const NO_TIME: &str = "A table is exported whole";

/// An export that waits for what the files say of its table.
struct Opening {
    facts: Promise<Vec<PictureFact>, Failed>,
    request: ExportRequest,
    still: Still,
}

/// Transient: the export windows of a tile, and the one about to open.
pub(super) struct Exports {
    api: Api,
    /// The window the tile is in, whose GPU draws the pictures.
    home: Home,
    windows: ExportWindows,
    opening: Option<Opening>,
}

impl Exports {
    pub(super) fn new(api: Api) -> Self {
        Self {
            api,
            home: Home::default(),
            windows: ExportWindows::default(),
            opening: None,
        }
    }

    /// The tile is in the window `home`.
    pub(super) fn sit(&mut self, home: Home) {
        self.home = home;
    }

    /// Opens the window that asks how `table`, which lies `at`, is exported, with `first` chosen. One that is about to open stays
    /// the only one.
    pub(super) fn ask(&mut self, ctx: &Context, (table, first): (&TableTile, First), at: &DataRefOwned) {
        if self.opening.is_some() {
            return;
        }
        let (still, points) = table.still(ctx);
        let request = ExportRequest { first, ..request(at, (&still, points)) };
        if at.place == DataPlaceOwned::Project {
            let facts = table_facts(&self.api, at.path.clone());
            self.opening = Some(Opening { facts, request, still });
        } else {
            let mut facts = vec![fact("Table", &at.path.0), fact("Place", &place_name(at))];
            facts.extend(table.conditions().iter().map(condition));
            self.windows.open(with_facts(request, &facts), Box::new(still));
        }
    }

    /// Shows the window over the tile and follows the jobs of those closed.
    pub(super) fn show(&mut self, ctx: &Context) {
        if let Some(mut opening) = self.opening.take() {
            if opening.facts.is_waiting() {
                ctx.request_repaint();
                self.opening = Some(opening);
            } else {
                let facts = match opening.facts.take() {
                    Some(Ok(facts)) => facts,
                    Some(Err(why)) => vec![fact("What is known of the table", &format!("not read: {why}"))],
                    None => Vec::new(),
                };
                self.windows.open(with_facts(opening.request, &facts), Box::new(opening.still));
            }
        }
        self.windows.show(ctx, (&self.api, &self.home));
    }
}

/// What the tile of the table `at` offers to export, its picture `points` large on screen.
fn request(at: &DataRefOwned, (still, points): (&Still, Vec2)) -> ExportRequest {
    let name = name_of(at);
    let (label, about, title) = if still.is_chart() {
        ("This chart", "The chart as the tile shows it now, without its inputs", format!("{name} chart"))
    } else {
        ("This plot", "The plot as the tile shows it now", format!("{name} plot"))
    };
    let no_time = || Err(NO_TIME.to_owned());
    ExportRequest {
        sources: vec![ExportSource::table(name, at.path.clone())],
        picture: PictureRequest {
            views: vec![PictureView {
                label,
                about,
                title,
                facts: Vec::new(),
                points,
                no_span: Some(NO_SPAN),
                extent: None,
            }],
        },
        first: First::Track,
        spans: ViewSpans {
            selection: no_time(),
            about_selection: NO_TIME,
            visible: no_time(),
        },
        no_data: (at.place != DataPlaceOwned::Project).then(|| ELSEWHERE.to_owned()),
        film: Err(FilmView::ONLY),
    }
}

/// `request`, whose pictures say `facts`.
fn with_facts(mut request: ExportRequest, facts: &[PictureFact]) -> ExportRequest {
    for view in &mut request.picture.views {
        view.facts = facts.to_vec();
    }
    request
}

fn fact(name: &str, value: &str) -> PictureFact {
    PictureFact { name: name.to_owned(), value: value.to_owned() }
}

fn place_name(at: &DataRefOwned) -> String {
    Place::of(&at.place).unwrap_or_default().title()
}

fn condition(condition: &Condition) -> PictureFact {
    fact(&format!("Condition {}", condition.name), &condition.value.to_string())
}
