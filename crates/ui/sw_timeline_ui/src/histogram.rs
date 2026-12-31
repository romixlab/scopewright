//! The histogram of a track's events (TL-19): the distribution of a number its events carry, of their durations or of
//! the gaps between them, on linear or log-log axes, linked to the timeline through the view context they share. A drag
//! across the bins highlights their events on the timeline; the toolbar fits a power law over a selection. The mean, the
//! spread and percentiles stand over the bars, and the values against time beside them on the same axis (TL-19).
//!
//! The values are read a share of events per frame, and the histogram follows a track that grows.

mod chart;
mod toolbar;
mod trace;
mod view;

use self::trace::Trace;
use self::view::{Marks, View};
use eventfull_view::histogram::{Quantity, Scale, Settings, TrackValues};
use eventfull_view::table::TableError;
use serde::{Deserialize, Serialize};
use sw_api::sw_api_types::WidgetSourceOwned;
use sw_api_types::TrackRef;
use sw_api_types::ww_si::Count;
use sw_api_types::ww_si::units::Item;
use sw_capture::Captures;
use sw_capture::eventfull_store::StoreError;
use sw_commands::Commands;
use sw_linked_ui::linked::{self, Bound, Follow, Reading};
use sw_linked_ui::live::{self, Growth};
use sw_linked_ui::missing_ui;
use sw_panels::{Home, WidgetKind};
use ve_theme::{Tip, Tone};
use ve_widget::context::Context;
use ve_widget::ve_frame::Status;
use ve_widget::{FrameSpec, Owner, Widget};

pub use sw_jobs::views::EVENT_HISTOGRAM;

/// What the histogram is called before it reads its track.
const TITLE: &str = "Histogram";
/// The most events read in one frame.
const READ_PER_FRAME_MAX: Count<Item, u64> = Count::new(50_000);

inventory::submit!(WidgetKind {
    kind: EVENT_HISTOGRAM,
    about: "The distribution of a number, the duration or the gap of a track's events, linked to the timeline",
    traits: &[],
    spawn: |source| Box::new(HistogramWidget { bound: Bound::of(source), ..HistogramWidget::default() }),
});

/// The histogram widget: a quantity of the events of the track it is bound to.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct HistogramWidget {
    /// Settings: the track, as the layout saves it.
    bound: Option<Bound>,
    /// Visual: the name of the quantity counted; empty for the first the track offers.
    quantity: String,
    /// Visual: log bins and log heights.
    log_log: bool,
    /// Visual: the fine lines between the numbers of the axes turned off.
    no_fine_lines: bool,
    /// Visual: what stands over the bars and beside them.
    marks: Marks,
    /// Transient: the session, taken from the context in [Widget::init].
    #[serde(skip)]
    commands: Option<Commands>,
    /// Transient: the window it is in.
    #[serde(skip)]
    home: Home,
    /// Transient: the histogram, or why it could not be opened; opened again when its project's store changes.
    #[serde(skip)]
    shown: Option<Result<Shown, TableError>>,
    /// Transient: the project it reads, whichever is in front.
    #[serde(skip)]
    follow: Follow,
}

/// A histogram on its track.
struct Shown {
    reading: Reading,
    /// Wakes the window as the track grows.
    growth: Growth,
    view: View,
    /// What it can count: the numbers the track's first event lists, then durations and gaps.
    choices: Vec<Quantity>,
    values: TrackValues,
    /// The values against time, read while they are shown.
    trace: Trace,
    /// Whether every event the track held at the last read was read.
    whole: bool,
    /// Why the last read failed, until one goes through.
    failed: Option<StoreError>,
}

impl HistogramWidget {
    /// A histogram of the events of `track`.
    pub fn on(track: TrackRef) -> Self {
        Self { bound: Some(Bound::from(track)), ..Self::default() }
    }

    /// What it can count, by name, once it is open.
    pub fn choices(&self) -> Vec<String> {
        self.open()
            .map(|shown| shown.choices.iter().map(|q| q.name().to_owned()).collect())
            .unwrap_or_default()
    }

    /// The name of what it counts, once it is open.
    pub fn counted(&self) -> Option<&str> {
        self.open().map(|shown| shown.values.quantity().name())
    }

    /// How many values it counts.
    pub fn values(&self) -> usize {
        self.open().map_or(0, |shown| shown.values.distribution().len())
    }

    /// Whether it read every event its track held at the last look.
    pub fn whole(&self) -> bool {
        self.open().is_some_and(|shown| shown.whole)
    }

    /// Where the bars were drawn in the last frame.
    pub fn plot_rect(&self) -> Option<egui::Rect> {
        self.open()?.view.plot_rect()
    }

    /// The line over the bars: what is counted or fitted, the mean, the spread and the selection.
    pub fn head(&self) -> Option<String> {
        self.open().map(|shown| shown.view.head(&shown.values))
    }

    /// Shows the values against time beside the bars, or no longer.
    pub fn with_trace(mut self, trace: bool) -> Self {
        self.marks.trace = trace;
        self
    }

    /// Whether it shows every bin, not a part of them zoomed to.
    pub fn shows_every_bin(&self) -> bool {
        self.open().is_none_or(|shown| shown.view.is_whole())
    }

    /// Whether its axes are log-log.
    pub fn is_log_log(&self) -> bool {
        self.log_log
    }

    /// Why the histogram could not be read, if it could not.
    pub fn error(&self) -> Option<String> {
        self.follow.error_or(linked::error_of(self.shown.as_ref(), |shown| shown.failed.as_ref()))
    }

    fn open(&self) -> Option<&Shown> {
        self.shown.as_ref()?.as_ref().ok()
    }
}

/// The settings of a histogram as its widget keeps them: on log-log axes or on linear ones, with fine lines or without.
fn settings(kept: &Kept<'_>) -> Settings {
    let settings = if kept.log_log { Settings::log_log() } else { Settings::default() };
    Settings { fine_lines: !kept.no_fine_lines, ..settings }
}

/// What a histogram opens with, as its widget keeps it.
struct Kept<'a> {
    /// The name of the quantity it counts.
    quantity: &'a str,
    log_log: bool,
    no_fine_lines: bool,
    marks: Marks,
}

impl Shown {
    /// The histogram of `track` in the store of `captures`, its items told by `commands`, linked to the views of
    /// `ctx`, counting the quantity `kept` names where the track offers it; nothing read yet.
    fn open(
        (commands, captures): (&Commands, &Captures),
        ctx: &egui::Context,
        track: TrackRef,
        kept: &Kept<'_>,
    ) -> Result<Self, TableError> {
        let reading = Reading::open(commands, captures, track)?;
        let choices = choices_of(&reading)?;
        let quantity = choices.iter().find(|q| q.name() == kept.quantity).or_else(|| choices.first()).cloned();
        let quantity = quantity.unwrap_or(Quantity::Duration);
        let values = TrackValues::new((track.run, track.track), quantity, reading.decoder.clone(), &reading.clock);
        let view = View::new(&reading.context(ctx), ("histogram", track.run, track.track), (settings(kept), kept.marks));
        Ok(Self {
            reading,
            growth: Growth::default(),
            view,
            choices,
            values,
            trace: Trace::default(),
            whole: false,
            failed: None,
        })
    }

    /// Counts `quantity` from the first event on.
    fn count(&mut self, quantity: Quantity) {
        let track = self.reading.track;
        self.values = TrackValues::new((track.run, track.track), quantity, self.reading.decoder.clone(), &self.reading.clock);
        self.trace = Trace::default();
        self.whole = false;
        self.view.restart(&self.values);
    }

    /// The line over the bars: what it counts, and the axes.
    fn controls(&mut self, ui: &mut egui::Ui, log_log: &mut bool) {
        let mut chosen = self.values.quantity().clone();
        ui.horizontal(|ui| {
            let counted = egui::ComboBox::from_label("of the events")
                .selected_text(chosen.name().to_owned())
                .show_ui(ui, |ui| {
                    for quantity in &self.choices {
                        let hover = match quantity {
                            Quantity::Field(_) => "A number each event carries, as its decoder reads it",
                            Quantity::Duration => "Each event's end minus its start, in seconds",
                            Quantity::Gap => "The seconds from one event's start to the next one's",
                        };
                        let option = ui.selectable_value(&mut chosen, quantity.clone(), quantity.name());
                        Tip::new(quantity.name()).text(hover).show(option);
                    }
                })
                .response;
            Tip::new("Counted")
                .text("What the histogram counts: a number of the events, their durations or the gaps between them")
                .show(counted);
            let mut wanted = *log_log;
            Tip::new("Log-log")
                .text("Log bins and log heights, as size distributions of crackling noise are shown; the toolbar sets each axis")
                .show(ui.checkbox(&mut wanted, "Log-log"));
            if wanted != *log_log {
                *log_log = wanted;
                let scale = if wanted { Scale::Log } else { Scale::Linear };
                let now = &mut self.view.settings;
                now.value_scale = scale;
                now.height_scale = scale;
            }
            Tip::new("Values")
                .text("The events counted; an event without the number, or the first event's gap, is left out")
                .show(ui.label(format!("{} values", self.values.distribution().len())));
        });
        if chosen != *self.values.quantity() {
            self.count(chosen);
        }
        if let Some(failed) = &self.failed {
            ve_theme::props::notice(ui, Tone::Crit, format!("The track could not be read: {failed}"));
        }
    }

    /// Reads a share of the events, their track in the store of `captures`, and shows the histogram.
    fn ui(&mut self, ui: &mut egui::Ui, captures: &Captures, log_log: &mut bool) {
        let drawing = linked::draws(ui.ctx(), self.reading.clock.key());
        self.growth.follow(ui.ctx(), captures, &[self.reading.track.run]);
        // A track opened empty lists its numbers once its first event came.
        if !self.choices.iter().any(|q| matches!(q, Quantity::Field(_)))
            && self.values.read_to() > 0
            && let Ok(choices) = choices_of(&self.reading)
        {
            self.choices = choices;
        }
        self.controls(ui, log_log);
        match self.read_and_show(ui) {
            Ok(whole) => {
                self.failed = None;
                self.whole = whole;
                if !whole {
                    ui.ctx().request_repaint();
                }
            }
            Err(error) => {
                self.failed = Some(error);
                live::retry(ui.ctx());
            }
        }
        drawing.end(ui.ctx());
    }
}

impl Shown {
    /// Reads a share of the events it has not read and draws the bars, also where the read failed; true once it read
    /// every event there is.
    fn read_and_show(&mut self, ui: &mut egui::Ui) -> Result<bool, StoreError> {
        let held = self.reading.held()?;
        let reads = self.reading.reads(&held)?;
        let counted = self.values.catch_up(&reads, READ_PER_FRAME_MAX.get());
        let traced = if self.view.marks().trace {
            self.trace.catch_up(&self.reading, self.values.quantity(), &reads, READ_PER_FRAME_MAX.get())
        } else {
            Ok(true)
        };
        self.view.show(ui, (&self.reading, &reads), (&self.values, &self.trace))?;
        Ok(counted? && traced?)
    }
}

/// What a histogram of `reading` can count: the numbers its first event lists, then durations and gaps.
fn choices_of(reading: &Reading) -> Result<Vec<Quantity>, StoreError> {
    let held = reading.held()?;
    let reads = reading.reads(&held)?;
    let start = reads.first_ordinal().unwrap_or(0);
    let first = reads.iter_items(start..start.saturating_add(1)).next().transpose()?;
    let numbers = first.map(|item| reading.decoder.numbers(&item.payload, item.flags)).unwrap_or_default();
    Ok(numbers.into_iter().map(Quantity::Field).chain([Quantity::Duration, Quantity::Gap]).collect())
}

#[typetag::serde]
impl Widget for HistogramWidget {
    fn init(&mut self, cx: &Context) {
        self.commands = sw_panels::commands(cx);
        self.home = Home::of(cx);
        self.follow.init(cx, &self.home);
        self.logic(cx);
    }

    fn moved(&mut self, ctx: &egui::Context) {
        self.home.moved(ctx);
    }

    fn base_title(&self) -> &'static str {
        TITLE
    }

    fn widget_text(&self) -> egui::WidgetText {
        match self.open() {
            Some(shown) => format!("Histogram of {}", shown.reading.label).into(),
            None => TITLE.into(),
        }
    }

    /// Follows its project from the start and before every frame, also in a tab behind: its tile has its owner undrawn.
    fn logic(&mut self, _cx: &Context) {
        self.follow.look(self.commands.as_ref(), self.bound.map(|bound| bound.track().run), &mut self.shown);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _cx: &Context, _id: egui::Id) {
        sw_panels::tile::tell(ui, self, sw_panels::tile::Is::Panel);
        let Some(bound) = self.bound else {
            ve_theme::props::notice(
                ui,
                Tone::Crit,
                "This histogram names no track: open it from an events lane's menu, Analyse › Histogram.",
            );
            return;
        };
        let Some(commands) = &self.commands else {
            ve_theme::props::notice(ui, Tone::Crit, "No session: the app gave this histogram no command API.");
            return;
        };
        let kept = Kept {
            quantity: &self.quantity,
            log_log: self.log_log,
            no_fine_lines: self.no_fine_lines,
            marks: self.marks,
        };
        let captures = self.follow.captures(commands);
        self.follow.look_for(ui.ctx(), &captures, &[bound.track()]);
        if let Some(missing) = self.follow.missing() {
            self.shown = None;
            missing_ui(ui, self, missing, (EVENT_HISTOGRAM, Some(WidgetSourceOwned::Track(bound.track()))));
            return;
        }
        let shown = self.shown.get_or_insert_with(|| Shown::open((commands, &captures), ui.ctx(), bound.track(), &kept));
        match shown {
            Ok(shown) => {
                shown.ui(ui, &captures, &mut self.log_log);
                self.no_fine_lines = !shown.view.settings.fine_lines;
                self.marks = shown.view.marks();
                shown.values.quantity().name().clone_into(&mut self.quantity);
            }
            Err(error) => {
                ve_theme::props::notice(ui, Tone::Crit, format!("The histogram could not be read: {error}"));
            }
        }
    }

    fn owner(&self) -> Option<Owner> {
        self.follow.owner(self.commands.as_ref()?)
    }

    fn frame_spec(&self) -> FrameSpec {
        FrameSpec {
            led: self.error().map(|error| (Status::Crit, error)),
            about: "The distribution of a quantity of one track's events: a number they carry, their durations or the gaps between them. A drag across the bars highlights their events on the timeline.".to_owned(),
            ..FrameSpec::default()
        }
    }
}
