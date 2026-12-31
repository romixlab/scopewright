//! The Spectrum view (TL-291): the level of a series against frequency over the timeline's selection, averaged over the
//! span (`sw_sound::spectrum`, on the spectrogram's FFT). Any series of numbers has one (TL-307): a sound, a channel
//! split off one, an ADC. It shows the first series the selection covers, over every run its lane shows there; opened
//! from a lane's menu, Analyse ▸ Spectrum or Analyse span ▸ Spectrum, that lane goes before the others selected. It
//! follows the selection through the view context (`sw_linked_ui`); Hold keeps the span shown, and a cleared selection
//! leaves the last one's spectrum, its heading saying so. Live shows the newest samples of the series instead. The FFT,
//! the tones and the lines are made on the session's pool for blocking work (module `compute`), never on the UI's
//! thread; the chart core draws them (`ve_chart_ui`). The frequency under the pointer is shared with the spectrogram
//! lanes (`sw_linked_ui::frequency`).
//!
//! The web build has none of it: no spectrum is computed there.
#![cfg(not(target_arch = "wasm32"))]

mod chart;
mod compute;
mod export;
mod look;
mod picture;
mod plot;
mod readout;
mod toolbar;

use chart::Drawn;
use compute::{Ask, Drawing, Job, Kept, Of, Shown};
use eventfull_time::ClockKey;
use eventfull_view::Shared;
use export::Take;
use look::Look;
use plot::Plot;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use sw_api::sw_api_types::WidgetSourceOwned;
use sw_api_types::TrackRef;
use sw_capture::eventfull_store::Store;
use sw_capture::{Captures, TickSpan};
use sw_commands::Commands;
pub use sw_jobs::spectrum::SPECTRUM_VIEW;
use sw_linked_ui::linked::{self, Bound, Follow};
use sw_linked_ui::live::Growth;
use sw_linked_ui::{REMOVED, missing_ui};
use sw_panels::{Api, Failed, Home, WidgetKind};
use sw_sound::Spectrum;
use toolbar::{Act, Now};
use ve_basics::calls::im_promise::Promise;
use ve_chart_ui::ChartView;
use ve_theme::{Tip, Tone};
use ve_widget::context::Context;
use ve_widget::ve_frame::Status;
use ve_widget::{FrameSpec, Owner, Widget, WidgetInfo};

/// What the Spectrum view is called.
const TITLE: &str = "Spectrum";
/// The name of its computation on the session's pool.
const TASK: &str = "sw-spectrum";
/// What the view says of itself.
const ABOUT: &str = "The level of a series against frequency, averaged over the timeline's selection, or Live of the newest \
                     samples. Click for cursor A, Shift and click for B. Drag a box to zoom, drag with the right or the \
                     middle button to pan, turn the wheel with the timeline's keys or over an axis; a double-click fits \
                     it all. A 3D mouse moves it while it is the chart or timeline used last. With the keyboard: arrows walk along the line, N goes to the next peak, Enter sets the \
                     cursor, P pins the card, + and - zoom, Home fits it all.";

inventory::submit!(WidgetKind {
    kind: SPECTRUM_VIEW,
    about: "The level of a series against frequency over the timeline's selection",
    traits: &[],
    spawn: |source| Box::new(SpectrumWidget { bound: Bound::of(source), ..SpectrumWidget::default() }),
});

/// The view's entry in the open-widget menu: unbound, it takes the first series the selection covers.
const INFO: WidgetInfo = WidgetInfo {
    base_title: TITLE,
    group_path: "session",
    tags: &["spectrum", "fft", "frequency", "series", "sound", "analyse"],
    spawn_fn: || Box::new(SpectrumWidget::default()),
};
inventory::submit!(INFO);

/// What a selection points the view at: a span of a series, over every run its lane shows there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Target {
    track: TrackRef,
    span: TickSpan,
}

/// The Spectrum view widget.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SpectrumWidget {
    /// Settings: the series it was opened on, which goes before the others the selection covers; `None` for none.
    bound: Option<Bound>,
    /// Visual: how it computes and draws.
    look: Look,
    /// Transient: the session, taken from the context in [Widget::init].
    #[serde(skip)]
    commands: Option<Commands>,
    /// Transient: the window it is in.
    #[serde(skip)]
    home: Home,
    /// Transient: the command API, whose runtime waits for the computation.
    #[serde(skip)]
    api: Option<Api>,
    /// Transient: the project it reads while bound.
    #[serde(skip)]
    follow: Follow,
    /// Transient: the clock and the version of the view context's state it last looked at.
    #[serde(skip)]
    seen: Option<(ClockKey, u64)>,
    /// Transient: what is selected now; `None` once the selection is cleared.
    #[serde(skip)]
    selected: Option<Target>,
    /// Transient: what it computes or computed last, and how it draws it.
    #[serde(skip)]
    asked: Option<(Ask, Drawing)>,
    /// Transient: the computation that runs.
    #[serde(skip)]
    computing: Option<Promise<Shown, Failed>>,
    /// Transient: what it shows, and its number: it counts up with each.
    #[serde(skip)]
    shown: Option<Shown>,
    #[serde(skip)]
    number: u64,
    /// Transient: wakes the window as the series shown live grows, and whether it grew since it was read.
    #[serde(skip)]
    growth: Growth,
    #[serde(skip)]
    grew: bool,
    /// Transient: whether the average and the highest start anew.
    #[serde(skip)]
    restart: bool,
    /// Transient: the trace compared with.
    #[serde(skip)]
    kept: Option<Arc<Kept>>,
    /// Transient: the chart, and what it was made of.
    #[serde(skip)]
    drawn: Option<((u64, Look), Drawn)>,
    /// Transient: the part of the chart shown and its painter.
    #[serde(skip)]
    view: Option<ChartView>,
    /// Transient: the frequency of the tone under the pointer in the list, and the one read on the chart.
    #[serde(skip)]
    pointed: [Option<f64>; 2],
    /// Transient: the frequency and the level the menu was opened at.
    #[serde(skip)]
    menu_at: Option<[f64; 2]>,
    /// Transient: why the last computation failed, until one goes through.
    #[serde(skip)]
    failed: Option<String>,
    /// Transient: the export of what it shows.
    #[serde(skip)]
    export: export::Export,
}

impl SpectrumWidget {
    /// A Spectrum view opened on the series `track`.
    pub fn on(track: TrackRef) -> Self {
        Self { bound: Some(Bound::from(track)), ..Self::default() }
    }

    /// The spectrum it shows, once computed.
    pub fn spectrum(&self) -> Option<&Spectrum> {
        self.shown.as_ref()?.read.as_ref().map(|read| &read.spectrum)
    }

    /// What the heading says of the spectrum shown: the series, what of the timeline was read, and how.
    pub fn heading(&self) -> Option<String> {
        let shown = self.shown.as_ref()?;
        let words = heading_of(self.spectrum()?, &shown.name, self.source());
        Some(format!("{words}, {}", self.look.window.name()))
    }

    /// What it lists and reads in words, a line each: the tones, how clean the fundamental is, the cursors. Empty
    /// before anything is shown.
    pub fn readings(&self) -> Vec<String> {
        let lines = self.shown.as_ref().and_then(|shown| shown.lines.as_ref());
        self.spectrum().zip(lines).map_or_else(Vec::new, |of| readout::notes(of, &self.look))
    }

    /// What the span shown is to the timeline: its selection, or the last one once that is cleared or, held, another.
    fn source(&self) -> &'static str {
        let shown = self.shown.as_ref().map(|shown| shown.ask.of);
        match shown {
            Some(Of::Newest(_)) if self.look.hold || !self.look.live => "Held",
            Some(Of::Newest(_)) => "Newest",
            _ if self.computing.is_some() || self.selected.map(Of::Span) == shown => "Selection",
            _ => "Last selection",
        }
    }

    /// Why the last computation failed, if it did.
    pub fn error(&self) -> Option<&str> {
        self.failed.as_deref()
    }

    /// Whether a computation runs.
    pub fn computing(&self) -> bool {
        self.computing.is_some()
    }

    /// The store it reads: its project's while bound, else the front session's.
    fn captures(&self, commands: &Commands) -> Captures {
        match self.bound {
            Some(_) => self.follow.captures(commands),
            None => commands.captures(),
        }
    }

    /// Takes the selection and asks for its spectrum. Why there is none to show: the series read, or the one the view was
    /// opened on, left the project. The spectrum shown is kept for its return.
    fn missing(&mut self, ctx: &egui::Context, captures: &Captures) -> Option<&'static str> {
        self.look_at_selection(ctx, captures);
        self.look_for_growth(ctx, captures);
        self.ask(ctx, captures);
        let read = self.asked.as_ref().map(|(ask, _)| ask.of.track());
        self.follow.look_for(ctx, captures, read.as_slice());
        if self.follow.missing().is_some() && self.seen.take().is_some() {
            // the selection may cover a series that is still there
            self.look_at_selection(ctx, captures);
            self.ask(ctx, captures);
            let read = self.asked.as_ref().map(|(ask, _)| ask.of.track());
            self.follow.look_for(ctx, captures, read.as_slice());
            if self.follow.missing().is_some() {
                self.seen = None;
            }
        }
        let is_held = holds(captures.store(), self.bound);
        self.follow.missing().or_else(|| (!is_held).then_some(REMOVED))
    }

    /// Looks at the selection when the view context changed.
    fn look_at_selection(&mut self, ctx: &egui::Context, captures: &Captures) {
        let context = linked::view_context(ctx, captures.clock().key());
        let version = Some((captures.clock().key(), context.version()));
        if self.seen == version {
            return;
        }
        self.seen = version;
        self.selected = self.target(&context.get().1, captures);
    }

    /// The span `shared` selects of the series it covers: the one the view was opened on when it is among them, or
    /// when the selection covers no other; else the first. `None` without a span, or a series.
    fn target(&self, shared: &Shared, captures: &Captures) -> Option<Target> {
        let span = shared.selection.range().filter(|span| !span.is_instant())?;
        Some(Target { track: self.covered(shared, captures)?, span })
    }

    /// The series `shared` selects, as [Self::target] takes it.
    fn covered(&self, shared: &Shared, captures: &Captures) -> Option<TrackRef> {
        let store = captures.store();
        let bound = self.bound.and_then(|bound| sw_jobs::series::series_of(store, bound.track().track));
        let selected = shared.selection.tracks();
        let covered = bound.filter(|bound| selected.is_none_or(|tracks| tracks.contains(&bound.track)));
        // a selection on a spectrogram means the series it was computed from
        let input = || selected?.iter().find_map(|track| sw_jobs::spectrogram::input_on(store, *track));
        covered.or_else(|| sw_jobs::series::series_in(store, selected)).or_else(input).or(bound)
    }

    /// Notes whether the series shown live grew, and wakes the window as it does.
    fn look_for_growth(&mut self, ctx: &egui::Context, captures: &Captures) {
        let live = self.asked.as_ref().map(|(ask, _)| ask.of).filter(|_| self.look.live && !self.look.hold);
        let Some(Of::Newest(track)) = live else {
            self.growth = Growth::default();
            return;
        };
        let runs = sw_jobs::series::runs_of(captures.store(), track.track);
        self.growth.follow(ctx, captures, &runs);
        self.grew |= self.growth.grew();
    }

    /// What the view is asked to show: held, what it showed last; live, the newest samples; else the selection, or the last
    /// one once that is cleared.
    fn wanted(&self, ctx: &egui::Context, captures: &Captures) -> Option<Of> {
        let last = self.asked.as_ref().map(|(ask, _)| ask.of);
        if self.look.hold && last.is_some() {
            return last;
        }
        if self.look.live {
            let shared = linked::view_context(ctx, captures.clock().key()).get().1;
            return self.covered(&shared, captures).map(Of::Newest);
        }
        self.selected.map(Of::Span).or(last.filter(|last| matches!(last, Of::Span(_))))
    }

    /// How it draws, as the look says.
    fn drawing(&self) -> Drawing {
        Drawing {
            reference: self.look.reference,
            channel: self.look.channel,
            fundamental: self.look.chosen_fundamental(),
            limits: self.look.limits.clone(),
            kept: self.kept.clone(),
            average: self.look.average && self.look.live,
            highest: self.look.highest,
        }
    }

    /// Starts the computation of what is wanted, when that or how it is drawn differs from what was asked last, or the
    /// series shown live grew. One that runs is let go for another spectrum; the same one drawn otherwise, or more of a
    /// series, waits for it.
    fn ask(&mut self, ctx: &egui::Context, captures: &Captures) {
        let Some(of) = self.wanted(ctx, captures) else { return };
        let ask = Ask { of, settings: self.look.settings() };
        let drawing = self.drawing();
        let is_same = self.asked.as_ref().is_some_and(|(asked, _)| *asked == ask);
        let is_drawn = self.asked.as_ref().is_some_and(|(_, asked)| *asked == drawing);
        if is_same && ((is_drawn && !self.grew && !self.restart) || self.computing.is_some()) {
            return;
        }
        let (Some(api), Some(commands)) = (&self.api, &self.commands) else {
            return;
        };
        let shown = self.shown.as_ref().filter(|shown| shown.ask == ask);
        let before = |shown: &Shown| Some((Arc::clone(shown.read.as_ref()?), shown.held.clone()));
        let job = Job {
            ask,
            drawing: drawing.clone(),
            name: sw_linked_ui::names::lane_name(captures, of.track().track),
            before: shown.filter(|_| !self.restart).and_then(before),
            up: shown
                .and_then(|shown| shown.lines.as_ref())
                .filter(|lines| lines.reference == drawing.reference)
                .map(|lines| lines.up),
        };
        self.computing = Some(compute::compute(api, commands.clone(), captures.clone(), job));
        self.asked = Some((ask, drawing));
        (self.grew, self.restart) = (false, false);
    }

    /// Takes the computation's answer once it came.
    fn poll(&mut self) {
        let Some(promise) = &mut self.computing else { return };
        if promise.is_waiting() {
            return;
        }
        match promise.take() {
            Some(Ok(shown)) => {
                (self.shown, self.failed) = (Some(shown), None);
                self.number += 1;
            }
            Some(Err(failure)) => self.failed = Some(failure.to_string()),
            None => {}
        }
        self.computing = None;
    }

    fn body(&mut self, ui: &mut egui::Ui, (commands, captures): (&Commands, &Captures), id: egui::Id) {
        let other = sw_linked_ui::exporting::other_project(commands, captures);
        let shown = self.shown.as_ref();
        let off = |take| export::off(take, shown, other);
        let kept = self.kept.clone();
        let now = Now {
            computing: self.computing.is_some(),
            off: &off,
            kept: kept.as_ref().map(|kept| kept.name.as_str()),
            lines: shown.and_then(|shown| shown.lines.as_ref()),
        };
        let log = self.look.log_frequency;
        let mut act = toolbar::toolbar(ui, &mut self.look, now);
        if log != self.look.log_frequency
            && let Some(view) = &mut self.view
        {
            // the part shown of one scale is none of the other
            let mut whole = view.view().clone();
            whole.show_whole();
            view.set_view(whole);
        }
        if let Some(failed) = &self.failed {
            ve_theme::props::notice(ui, Tone::Crit, format!("The spectrum could not be computed: {failed}"));
        }
        let mut points = egui::Vec2::ZERO;
        match (self.heading(), shown) {
            (Some(heading), Some(shown)) => {
                let about = "The series; the span read, in session time, cut to the samples it holds, called the last selection once that is \
                     cleared or, on Hold, another, and the newest while Live; how much of it when it is \
                     too long to read whole, in pieces spread evenly over it; the sample rate; how many frames of the \
                     FFT the level is averaged over; and the window that weighs each.";
                Tip::new("Spectrum").text(about).show(ve_theme::props::hint(ui, heading.as_str()));
                let mut plot = Plot {
                    shown,
                    number: self.number,
                    look: &mut self.look,
                    drawn: &mut self.drawn,
                    view: self.view.get_or_insert_with(|| ChartView::new((id, "spectrum.chart"))),
                    pointed: &mut self.pointed,
                    menu_at: &mut self.menu_at,
                };
                let (size, asked) = plot.ui(ui, now, id);
                (points, act) = (size, act.or(asked));
            }
            (None, Some(shown)) => {
                let what = if self.look.live {
                    "There are too few samples"
                } else {
                    "The selection holds too little"
                };
                ve_theme::props::hint(ui, format!("{what} of {} for a spectrum.", shown.name));
            }
            _ => {
                ve_theme::props::hint(ui, self.nothing_yet());
            }
        }
        if let Some(act) = act {
            self.act(ui.ctx(), (commands, captures), (act, points));
        }
        if let Some(api) = &self.api {
            self.export.ui(ui.ctx(), (api, &self.home));
        }
    }

    /// What the view says before it shows anything.
    fn nothing_yet(&self) -> &'static str {
        match (self.look.live, self.bound) {
            (true, _) => "Live shows the newest samples of a series: the project holds none yet.",
            (false, Some(_)) => "Select a span on the timeline: drag across this lane.",
            (false, None) => "Select a span on the timeline: drag across the lane of a series, such as a sound.",
        }
    }

    /// Does what a control asked; `points` is how large the chart is.
    fn act(&mut self, ctx: &egui::Context, (commands, captures): (&Commands, &Captures), (act, points): (Act, egui::Vec2)) {
        let read = self.shown.as_ref().and_then(|shown| shown.read.clone());
        let (Some(read), Some(api)) = (read, &self.api) else { return };
        match act {
            Act::Take(Take::Copy) => self.export.copy(api, export::what(&read)),
            Act::Take(Take::Export) => {
                if let Some(picture) = self.picture(commands, points) {
                    let request = export::request(ctx, (commands, captures), (&read, &picture));
                    self.export.open(request, picture);
                }
            }
            Act::Keep => {
                let name = self.shown.as_ref().map_or("", |shown| shown.name.as_str());
                let name = format!("{name} {}", sw_linked_ui::names::times_words(read.spectrum.span));
                self.kept = Some(Arc::new(Kept { name, read }));
            }
            Act::Drop => self.kept = None,
            Act::Restart => self.restart = true,
        }
        ctx.request_repaint();
    }
}

/// `spectrum` of the series called `name` in words: "Sound, Selection 3.00-5.00 s, 8000 Hz, 6 frames of 4096 points",
/// `source` naming the span, with the share of it read when that is not all.
fn heading_of(spectrum: &Spectrum, name: &str, source: &str) -> String {
    let share = if spectrum.samples < spectrum.held {
        format!(" · {} of it read", share_words(spectrum))
    } else {
        String::new()
    };
    format!(
        "{name} · {} {}{share} · {} Hz · {} frames of {} points",
        source,
        sw_linked_ui::names::times_words(spectrum.span),
        readout::trimmed(spectrum.hertz()),
        spectrum.frames.get(),
        spectrum.fft.get()
    )
}

/// The share of its span `spectrum` read: "12 %", with a decimal below 10 %.
fn share_words(spectrum: &Spectrum) -> String {
    let tenths = u128::from(spectrum.samples.get()) * 1_000 / u128::from(spectrum.held.get().max(1));
    if tenths < 100 {
        format!("{}.{} %", tenths / 10, tenths % 10)
    } else {
        format!("{} %", tenths / 10)
    }
}

/// Whether `store` holds the series the view was opened on; an unbound view takes any.
fn holds(store: &Store, bound: Option<Bound>) -> bool {
    bound.is_none_or(|bound| sw_jobs::series::series_of(store, bound.track().track).is_some())
}

#[typetag::serde]
impl Widget for SpectrumWidget {
    fn init(&mut self, cx: &Context) {
        self.commands = sw_panels::commands(cx);
        self.home = Home::of(cx);
        self.api = sw_panels::api(cx, &self.home);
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
        match &self.shown {
            Some(shown) => format!("Spectrum: {}", shown.name).into(),
            None => TITLE.into(),
        }
    }

    /// Follows its project before every frame, also in a tab behind; what it showed goes when the project changes.
    fn logic(&mut self, _cx: &Context) {
        let mut moved = Some(());
        self.follow.look(self.commands.as_ref(), self.bound.map(|bound| bound.track().run), &mut moved);
        if moved.is_none() {
            (self.shown, self.asked, self.computing) = (None, None, None);
            (self.seen, self.selected, self.failed) = (None, None, None);
            (self.kept, self.drawn, self.grew) = (None, None, false);
            self.export = export::Export::default();
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _cx: &Context, id: egui::Id) {
        sw_panels::tile::tell(ui, self, sw_panels::tile::Is::Panel);
        let Some(commands) = self.commands.clone() else {
            ve_theme::props::notice(ui, Tone::Crit, "No session: the app gave this Spectrum view no command API.");
            return;
        };
        let captures = self.captures(&commands);
        let drawing = linked::draws(ui.ctx(), captures.clock().key());
        if let Some(missing) = self.missing(ui.ctx(), &captures) {
            let source = self.bound.map(|bound| WidgetSourceOwned::Track(bound.track()));
            missing_ui(ui, self, missing, (SPECTRUM_VIEW, source));
            drawing.end(ui.ctx());
            return;
        }
        self.poll();
        if self.computing.is_some() {
            ui.ctx().request_repaint();
        }
        self.body(ui, (&commands, &captures), id);
        drawing.end(ui.ctx());
    }

    fn owner(&self) -> Option<Owner> {
        self.follow.owner(self.commands.as_ref()?)
    }

    fn frame_spec(&self) -> FrameSpec {
        FrameSpec {
            led: self.follow.error_or(self.failed.clone()).map(|error| (Status::Crit, error)),
            about: ABOUT.to_owned(),
            ..FrameSpec::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_api_types::ww_si::Count;
    use sw_api_types::ww_si::exact_units::Ratio64;
    use sw_capture::Tick;

    #[test]
    fn the_heading_says_how_much_of_the_span_was_read() {
        let mut spectrum = Spectrum {
            rate: Ratio64::int(48_000).expect("a rate"),
            complex: false,
            fft: Count::new(4096),
            frames: Count::new(7),
            samples: Count::new(12),
            held: Count::new(100),
            span: TickSpan::new(Tick(0), Tick(10_000_000_000)).expect("in order"),
            channels: Vec::new(),
            highest: Vec::new(),
        };
        let heading = heading_of(&spectrum, "Hall", "Selection");
        assert_eq!(heading, "Hall · Selection 0.0–10.0 s · 12 % of it read · 48000 Hz · 7 frames of 4096 points");
        spectrum.held = Count::new(12);
        assert!(!heading_of(&spectrum, "Hall", "Selection").contains('%'), "read whole");
    }

    /// A tile as Scopewright 0.36.1 saved it: a layout finds the view by this name, in whichever crate it is.
    #[test]
    fn a_tile_that_a_release_saved_opens_as_it_was() {
        let saved = serde_json::json!({
            "type": "SpectrumWidget",
            "bound": { "record": [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16], "nonce": 77, "track": 3 },
            "look": { "fft": 4096, "window": "BlackmanHarris", "log_frequency": true, "hold": true },
        });
        let widget: Box<dyn Widget> = serde_json::from_value(saved.clone()).expect("the saved tile opens");
        let again = serde_json::to_value(&widget).expect("it is saved");
        assert_eq!((&again["type"], &again["bound"]), (&saved["type"], &saved["bound"]));
        for (name, value) in saved["look"].as_object().expect("its look") {
            assert_eq!(&again["look"][name], value, "{name}");
        }
    }
}
