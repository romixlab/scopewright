//! The chart tile (TL-375): one tile for every kind of chart of recorded tracks.
//!
//! It says what it reads, over which span and what is missing. The chart is computed on the session's pool for
//! blocking work, goes on as its recording grows, and is linked with the timeline both ways while
//! its Linked switch is on. A chart of a network is read from a Touchstone file and has no such link.

mod file;
mod lanes;
mod link;
mod network_tools;
mod radio_tools;
mod reader;
mod timing_tools;
mod tools;

pub use file::{Picked, Picker, use_picker};

use file::Choice;
use link::Link;
use reader::{Place, Reader};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use sw_api::sw_api_types::WidgetSourceOwned;
use sw_api_types::TrackRef;
use sw_capture::{Captures, TickSpan};
use sw_chart_board::{ChartTile, Shown};
use sw_chart_tracks::{ChartKind, Figure, NetworkSettings, Spec, clocks_of, offers_of};
use sw_commands::Commands;
use sw_panels::{Api, Home, WidgetKind};
use sw_timeline_ui::{Bound, Follow, draws, missing_ui};
use tools::Chosen;
use ve_chart_ui::ChartView;
use ve_theme::{Tip, Tone};
use ve_widget::context::Context;
use ve_widget::ve_frame::Status;
use ve_widget::{FrameSpec, Owner, Widget, WidgetInfo};

/// The kind of the chart tile in a layout.
pub const CHART: &str = sw_chart_tracks::CHART_VIEW;
/// What the tile is called before it shows a chart.
const TITLE: &str = "Chart";
/// What the tile says of itself.
const ABOUT: &str = "A chart of recorded tracks, or of the Touchstone file of a network. A click on a mark \
                     selects its item on the timeline, a span selected there is the span of the chart. \
                     Drag to move, Ctrl and scroll to zoom, a double-click shows it all.";
/// What it says besides of a chart that moves, and of one that does not.
const MOVES: &str = "A 3D mouse moves it while it is the chart or timeline used last.";
const ALWAYS_WHOLE: &str = "This chart is always whole: neither a drag, the wheel nor a 3D mouse moves it.";

inventory::submit!(WidgetKind {
    kind: CHART,
    about: "A chart of a track's items: a message ladder, answer times or the load of a bus, linked to the timeline; or \
            of a network's Touchstone file",
    traits: &[],
    spawn: |source| Box::new(ChartWidget { bound: Bound::of(source), ..ChartWidget::default() }),
});

/// The tile's entry in the open-widget menu: it offers the lanes that have a chart.
const INFO: WidgetInfo = WidgetInfo {
    base_title: TITLE,
    group_path: "session",
    tags: &[
        "chart",
        "ladder",
        "messages",
        "answer",
        "latency",
        "load",
        "bus",
        "analyse",
        "touchstone",
        "smith",
        "s-parameters",
    ],
    spawn_fn: || Box::new(ChartWidget::default()),
};
inventory::submit!(INFO);

/// The chart tile.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ChartWidget {
    /// Settings: the track it was opened on.
    bound: Option<Bound>,
    /// Settings: what it shows, the document of [Spec]; empty before it has one. One this app cannot read is kept as it is.
    chart: String,
    /// Visual: the fine lines between the numbers of the axes turned off.
    no_fine_lines: bool,
    /// Transient: the session, taken from the context in [Widget::init].
    #[serde(skip)]
    commands: Option<Commands>,
    /// Transient: the window it is in.
    #[serde(skip)]
    home: Home,
    /// Transient: the command API, whose runtime waits for the computation.
    #[serde(skip)]
    api: Option<Api>,
    /// Transient: the project it reads, whichever is in front.
    #[serde(skip)]
    follow: Follow,
    /// Transient: what `chart` says, or why it says nothing; `None` before it has one.
    #[serde(skip)]
    spec: Option<Result<Spec, String>>,
    /// Transient: this tile as commands reach it.
    #[serde(skip)]
    tile: Option<Arc<ChartTile>>,
    /// Transient: the choice of a file, while the person makes it.
    #[serde(skip)]
    choice: Choice,
    /// Transient: reads and computes the chart.
    #[serde(skip)]
    reader: Reader,
    /// Transient: its link with the timeline.
    #[serde(skip)]
    link: Link,
    /// Transient: what is zoomed, read and pinned.
    #[serde(skip)]
    view: Option<ChartView>,
}

impl ChartWidget {
    /// A tile that shows `spec`.
    pub fn of(spec: &Spec) -> Self {
        Self {
            bound: spec.from.first().map(|from| Bound::from(from.track)),
            chart: spec.json().to_string(),
            ..Self::default()
        }
    }

    /// What it shows; `None` before it has a chart, or for one this app cannot read.
    pub fn spec(&self) -> Option<&Spec> {
        self.spec.as_ref()?.as_ref().ok()
    }

    /// The chart as computed last.
    pub fn figure(&self) -> Option<&Figure> {
        self.reader.figure()
    }

    /// Whether the chart is being computed.
    pub fn is_computing(&self) -> bool {
        self.reader.is_computing()
    }

    /// Why there is no chart: its description, its project, or what the tracks lack.
    pub fn error(&self) -> Option<String> {
        let unread = self.spec.as_ref().and_then(|spec| spec.as_ref().err().cloned());
        self.follow.error_or(unread.or_else(|| self.reader.problem().map(|problem| problem.text.clone())))
    }

    /// Shows `spec` from now on.
    fn set(&mut self, spec: Spec) {
        self.chart = spec.json().to_string();
        self.bound = spec.from.first().map(|from| Bound::from(from.track));
        self.spec = Some(Ok(spec));
    }

    /// Changes what it shows.
    fn change(&mut self, change: impl FnOnce(&mut Spec)) {
        if let Some(mut spec) = self.spec().cloned() {
            change(&mut spec);
            self.set(spec);
        }
    }

    /// Finds what a new tile shows: its saved description, the one a command left for it, or the first chart its track
    /// has.
    fn begin(&mut self) {
        let Some(commands) = self.commands.clone().filter(|_| self.tile.is_none()) else {
            return;
        };
        let is_new = self.chart.is_empty();
        let track = self.bound.map(Bound::track);
        let board = commands.chart_board();
        let (tile, left) = if is_new && track.is_none() {
            board.open_bare()
        } else {
            board.open(track.filter(|_| is_new))
        };
        self.tile = Some(tile);
        if !is_new {
            self.spec = Some(Spec::read(&self.chart).map_err(|error| error.to_string()));
        } else if let Some(spec) = left {
            self.set(spec);
        } else if let Some(track) = track {
            self.set(plain(&self.follow.captures(&commands), track));
        }
    }

    /// Tells the commands what it shows.
    fn tell(&self) {
        if let Some(tile) = &self.tile {
            tile.show(Shown {
                chart: self.spec().cloned(),
                read: self.figure().map(|figure| figure.read.clone()),
                problem: self.error(),
            });
        }
    }

    /// Shows the network of the file the person picked: the kind of chart stays where it is of one.
    fn take_file(&mut self) {
        let Some(file) = self.choice.poll() else { return };
        let mut spec = Spec::of_file(ChartKind::SParameters, file.as_str());
        if let Some(own) = self.spec().filter(|own| own.kind.is_of_file()) {
            // the parameters and frequencies chosen are those of the other file
            let own = own.clone();
            spec.kind = own.kind;
            let network = own.settings.network;
            spec.settings.network = NetworkSettings {
                file,
                parameters: Vec::new(),
                markers: Vec::new(),
                at: None,
                ..network
            };
        }
        self.view = None;
        self.set(spec);
    }

    /// The chart under its toolbar and the line of what it reads.
    fn body(&mut self, ui: &mut egui::Ui, (commands, captures): (&Commands, &Captures)) {
        self.take_file();
        let spec = match &self.spec {
            None => {
                if let Some(track) = lanes::ui(ui, captures) {
                    self.set(plain(captures, track));
                    return;
                }
                self.choice.offer(ui, self.api.as_ref());
                return;
            }
            Some(Err(why)) => {
                let why = format!("This tile holds a chart that this version of the app cannot read. {why}");
                let source = self.bound.map(|bound| WidgetSourceOwned::Track(bound.track()));
                missing_ui(ui, self, &why, (CHART, source));
                return;
            }
            Some(Ok(spec)) => spec.clone(),
        };
        if let Some(span) = self.link.look(ui.ctx(), captures, &spec) {
            self.change(|spec| spec.span = Some(span));
        }
        let spec = self.spec().cloned().unwrap_or(spec);
        if let Some(api) = &self.api
            && self.reader.follow(ui.ctx(), &Place { api, commands, captures }, &spec)
        {
            self.tell();
        }
        let store = captures.store();
        // none for a chart that is of a file
        let first = spec.from.first().map(|from| from.track);
        let lanes = tools::Lanes {
            offers: &|| first.map(|track| offers_of(store, track)).unwrap_or_default(),
            clocks: &|| {
                let clocks = first.map(|track| clocks_of(store, track)).unwrap_or_default();
                clocks.into_iter().map(|clock| (clock, lanes::name_of(captures, clock.track))).collect()
            },
        };
        let file_off = self.choice.off(ui.ctx());
        let chosen = tools::ui(ui, (&spec, &self.reader, file_off), &lanes);
        self.choose(ui.ctx(), chosen);
        self.choice.problem(ui);
        lanes::heading(ui, captures, (&spec, &self.reader));
        self.problem(ui);
        self.draw(ui, captures, &spec);
    }

    /// Shows `spec` in place of its own chart.
    fn show(&mut self, spec: Spec) {
        if self.spec().is_some_and(|own| own.kind != spec.kind) {
            // what was zoomed and pinned is another chart's
            self.view = None;
        }
        self.set(spec);
    }

    /// Does what was chosen in the toolbar.
    fn choose(&mut self, ctx: &egui::Context, chosen: Option<Chosen>) {
        match chosen {
            Some(Chosen::Show(spec)) => self.show(*spec),
            Some(Chosen::Stop) => self.reader.stop(),
            Some(Chosen::Again) => self.reader.again(),
            Some(Chosen::Anew) => {
                self.reader.anew();
                ctx.request_repaint();
            }
            Some(Chosen::File) => {
                if let Some(api) = &self.api {
                    self.choice.ask(ctx, api);
                }
            }
            None => {}
        }
    }

    /// Why the chart is not there, or not whole.
    fn problem(&self, ui: &mut egui::Ui) {
        if let Some(problem) = self.reader.problem() {
            if problem.is_wait {
                ve_theme::props::hint(ui, problem.text.as_str());
            } else {
                ve_theme::props::notice(ui, Tone::Crit, problem.text.as_str());
            }
        }
    }

    /// The chart itself, with the marks of selected items ringed.
    fn draw(&mut self, ui: &mut egui::Ui, captures: &Captures, spec: &Spec) {
        let Some(figure) = self.reader.shared() else { return };
        let mut chart_view = self.view.take().unwrap_or_else(|| ChartView::new("chart"));
        if self.no_fine_lines && chart_view.view().fine_lines.is_none() {
            let mut view = chart_view.view().clone();
            view.fine_lines = Some(false);
            chart_view.set_view(view);
        }
        let is_on_time = spec.kind.has_time_across();
        chart_view.link_x(self.link.moment(&figure).filter(|_| is_on_time));
        let marked = self.link.marked(&figure);
        let is_linked = spec.linked;
        let response = sw_panels::puck::chart(ui, &mut chart_view, |ui, view| {
            view.show_with(ui, &marked.chart, |hit, card| link::card((&figure, &marked), hit, (card, is_linked)))
        });
        self.no_fine_lines = chart_view.view().fine_lines == Some(false);
        self.view = Some(chart_view);
        self.link.point((&figure, &marked), response.reading.as_ref(), is_on_time);
        if let Some(hit) = &response.clicked {
            self.link.select(captures, (&figure, &marked), hit);
        }
    }
}

/// The first chart `track` has, or a ladder, which then says what is missing.
fn plain(captures: &Captures, track: TrackRef) -> Spec {
    let offers = offers_of(captures.store(), track);
    let first = offers.iter().find(|offer| offer.off.is_none());
    Spec::new(first.map_or(ChartKind::MessageLadder, |offer| offer.kind), track)
}

/// `span` in seconds of session time, "3.00-5.00 s", to about a hundredth of its length.
fn span_words(span: TickSpan) -> String {
    #[expect(clippy::cast_precision_loss, reason = "shown to a hundredth of the span")]
    let seconds = |ticks: i64| ticks as f64 / 1e9;
    let length = span.len().map_or(1.0, |len| seconds(len.0));
    let decimals = (1..9usize).find(|&d| length * 10f64.powf(d as f64) >= 100.0).unwrap_or(9);
    format!("{:.decimals$}\u{2013}{:.decimals$} s", seconds(span.start().0), seconds(span.end().0))
}

#[typetag::serde]
impl Widget for ChartWidget {
    fn init(&mut self, cx: &Context) {
        self.commands = sw_panels::commands(cx);
        self.home = Home::of(cx);
        self.api = sw_panels::api(cx, &self.home);
        self.follow.init(cx, &self.home);
    }

    fn moved(&mut self, ctx: &egui::Context) {
        self.home.moved(ctx);
    }

    fn base_title(&self) -> &'static str {
        TITLE
    }

    fn widget_text(&self) -> egui::WidgetText {
        self.spec().map_or(TITLE, Spec::title).into()
    }

    /// Follows its project and takes what commands want of it before every frame, also in a tab behind.
    fn logic(&mut self, _cx: &Context) {
        let mut moved = Some(());
        self.follow.look(self.commands.as_ref(), self.bound.map(|bound| bound.track().run), &mut moved);
        if moved.is_none() {
            self.reader = Reader::default();
            self.link = Link::default();
        }
        self.begin();
        if let Some(spec) = self.tile.as_ref().and_then(|tile| tile.take()) {
            self.show(spec);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _cx: &Context, _id: egui::Id) {
        sw_panels::tile::tell(ui, self, sw_panels::tile::Is::Panel);
        let Some(commands) = self.commands.clone() else {
            ve_theme::props::notice(ui, Tone::Crit, "No session: the app gave this chart no command API.");
            return;
        };
        let captures = match self.bound {
            Some(_) => self.follow.captures(&commands),
            None => commands.captures(),
        };
        let drawing = draws(ui.ctx(), captures.clock().key());
        let tracks: Vec<TrackRef> = self.spec().map(|spec| spec.from.iter().map(|from| from.track).collect()).unwrap_or_default();
        self.follow.look_for(ui.ctx(), &captures, &tracks);
        if let Some(missing) = self.follow.missing().filter(|_| self.bound.is_some()) {
            let source = self.bound.map(|bound| WidgetSourceOwned::Track(bound.track()));
            missing_ui(ui, self, missing, (CHART, source));
            self.tell();
        } else {
            self.body(ui, (&commands, &captures));
        }
        drawing.end(ui.ctx());
    }

    fn owner(&self) -> Option<Owner> {
        self.follow.owner(self.commands.as_ref()?)
    }

    fn frame_spec(&self) -> FrameSpec {
        let waits = self.reader.problem().is_some_and(|problem| problem.is_wait);
        let is_whole = self.view.as_ref().is_some_and(ChartView::is_always_whole);
        let moves = if is_whole { ALWAYS_WHOLE } else { MOVES };
        FrameSpec {
            led: self.error().filter(|_| !waits).map(|error| (Status::Crit, error)),
            about: format!("{ABOUT} {moves}"),
            ..FrameSpec::default()
        }
    }
}

/// A tooltip of `title` and `text` on `response`.
fn tip(title: &str, text: &str, response: egui::Response) -> egui::Response {
    Tip::new(title).text(text).show(response)
}
