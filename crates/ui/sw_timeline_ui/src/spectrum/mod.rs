//! The Spectrum view (TL-291): the level of a series against frequency over the timeline's selection, averaged over the
//! span (`sw_sound::spectrum`, on the spectrogram's FFT). Any series of numbers has one (TL-307): a sound, a channel
//! split off one, an ADC. It shows the first series the selection covers, over every run its lane shows there; opened
//! from a lane's menu, Analyse ▸ Spectrum or Analyse span ▸ Spectrum, that lane goes before the others selected. It
//! follows the selection through the view context (module `linked`); Hold keeps the span shown, and a cleared selection
//! leaves the last one's spectrum, its heading saying so. The FFT runs on the session's pool for blocking work, never
//! on the UI's thread.

mod export;
mod picture;
mod plot;

use crate::kept::{REMOVED, missing_ui};
use crate::linked::{self, Bound, Follow};
use eventfull_time::ClockKey;
use eventfull_view::Shared;
use export::Take;
use serde::{Deserialize, Serialize};
use sw_api::sw_api_types::WidgetSourceOwned;
use sw_api_types::TrackRef;
use sw_api_types::ww_si::Count;
use sw_api_types::ww_si::units::Sample;
use sw_capture::eventfull_store::{Store, StoreError};
use sw_capture::{Captures, TickSpan};
use sw_commands::Commands;
use sw_jobs::spectrogram::FFT_SIZES;
pub use sw_jobs::spectrum::SPECTRUM_VIEW;
use sw_panels::{Api, Failed, Home, WidgetKind};
use sw_sound::{SoundError, Spectrum, SpectrumSettings, WindowKind};
use ve_basics::calls::im_promise::Promise;
use ve_theme::{Tip, Tone};
use ve_widget::context::Context;
use ve_widget::ve_frame::Status;
use ve_widget::{FrameSpec, Owner, Widget, WidgetInfo};

/// What the Spectrum view is called.
const TITLE: &str = "Spectrum";
/// The name of its computation on the session's pool.
const TASK: &str = "sw-spectrum";
/// What the view says of itself.
const ABOUT: &str = "The level of a series against frequency, averaged over the timeline's selection. Drag to pan, \
                     Ctrl and scroll to zoom, a right-drag zooms to a box, a double-click fits it all.";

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

/// The FFT's size, one of [FFT_SIZES]: finer in frequency as it grows, and the span must hold one frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "u32", into = "u32")]
pub(crate) struct FftSize(Count<Sample, u32>);

impl FftSize {
    /// Every size, in order.
    pub(crate) fn all() -> impl Iterator<Item = Self> {
        FFT_SIZES.into_iter().map(Self)
    }

    /// The points.
    pub(crate) const fn points(self) -> Count<Sample, u32> {
        self.0
    }
}

impl Default for FftSize {
    fn default() -> Self {
        Self(SpectrumSettings::default().fft)
    }
}

impl From<u32> for FftSize {
    /// The size of `points`; the default for one not offered, as a changed layout may hold.
    fn from(points: u32) -> Self {
        Self::all().find(|size| size.0.get() == points).unwrap_or_default()
    }
}

impl From<FftSize> for u32 {
    fn from(size: FftSize) -> Self {
        size.0.get()
    }
}

/// The windows the view offers, as a layout saves them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Window {
    #[default]
    Hann,
    BlackmanHarris,
    Rectangular,
}

impl Window {
    /// Every window, in order.
    pub(crate) const ALL: [Self; 3] = [Self::Hann, Self::BlackmanHarris, Self::Rectangular];

    /// The engine's window.
    const fn kind(self) -> WindowKind {
        match self {
            Self::Hann => WindowKind::Hann,
            Self::BlackmanHarris => WindowKind::BlackmanHarris,
            Self::Rectangular => WindowKind::Rectangular,
        }
    }

    /// Its name.
    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::Hann => "Hann",
            Self::BlackmanHarris => "Blackman-Harris",
            Self::Rectangular => "Rectangular",
        }
    }

    /// What it does.
    pub(crate) const fn hover(self) -> &'static str {
        match self {
            Self::Hann => "Sidelobes at -31 dB: a fair trade of peak width against leakage",
            Self::BlackmanHarris => "Sidelobes at -92 dB: weak tones beside strong ones, with wider peaks",
            Self::Rectangular => "No weighing: the narrowest peaks, sidelobes at -13 dB",
        }
    }
}

/// How the view computes and draws: saved with the layout.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Look {
    /// The FFT's size.
    pub(crate) fft: FftSize,
    /// The window of each frame.
    pub(crate) window: Window,
    /// Whether frequency runs on a log axis.
    pub(crate) log_frequency: bool,
    /// Whether the view keeps the span shown instead of following the timeline.
    pub(crate) hold: bool,
}

impl Look {
    /// The settings of its computation.
    fn settings(self) -> SpectrumSettings {
        SpectrumSettings {
            fft: self.fft.points(),
            window: self.window.kind(),
            ..SpectrumSettings::default()
        }
    }
}

/// What a selection points the view at: a span of a series, over every run its lane shows there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Target {
    track: TrackRef,
    span: TickSpan,
}

/// A spectrum asked: of what, with which settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Ask {
    target: Target,
    settings: SpectrumSettings,
}

/// A computation's answer, with the name of its series.
struct Shown {
    /// The spectrum; `None` where the span holds too little of the series for one.
    spectrum: Option<Spectrum>,
    name: String,
    /// Whether the series is a sound, whose two channels are left and right.
    sound: bool,
    /// What it was asked of, and how it was computed.
    ask: Ask,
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
    /// Transient: what it computes or computed last.
    #[serde(skip)]
    asked: Option<Ask>,
    /// Transient: the computation that runs.
    #[serde(skip)]
    computing: Option<Promise<Shown, Failed>>,
    /// Transient: what it shows.
    #[serde(skip)]
    shown: Option<Shown>,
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
        self.shown.as_ref()?.spectrum.as_ref()
    }

    /// What the heading says of the spectrum shown: the series, what of the timeline was read, and how.
    pub fn heading(&self) -> Option<String> {
        let shown = self.shown.as_ref()?;
        Some(heading_of(shown.spectrum.as_ref()?, &shown.name, self.source()))
    }

    /// What the span shown is to the timeline: its selection, or the last one once that is cleared or, held, another.
    fn source(&self) -> &'static str {
        let shown = self.shown.as_ref().map(|shown| shown.ask.target);
        if self.computing.is_some() || self.selected == shown {
            "Selection"
        } else {
            "Last selection"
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
        self.ask(captures);
        let read = self.asked.map(|asked| asked.target.track);
        self.follow.look_for(ctx, captures, read.as_slice());
        if self.follow.missing().is_some() && self.seen.take().is_some() {
            // the selection may cover a series that is still there
            self.look_at_selection(ctx, captures);
            self.ask(captures);
            let read = self.asked.map(|asked| asked.target.track);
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
        let store = captures.store();
        let bound = self.bound.and_then(|bound| sw_jobs::series::series_of(store, bound.track().track));
        let selected = shared.selection.tracks();
        let covered = bound.filter(|bound| selected.is_none_or(|tracks| tracks.contains(&bound.track)));
        let track = covered.or_else(|| sw_jobs::series::series_in(store, selected)).or(bound)?;
        Some(Target { track, span })
    }

    /// Starts the computation of what the selection and the look ask, when that differs from what it asked last. Held
    /// or with the selection cleared, it keeps the span it asked last and computes it again only for a change of the
    /// look.
    fn ask(&mut self, captures: &Captures) {
        let last = self.asked.map(|asked| asked.target);
        let target = if self.look.hold {
            last.or(self.selected)
        } else {
            self.selected.or(last)
        };
        let Some(target) = target else { return };
        let ask = Ask { target, settings: self.look.settings() };
        if self.asked == Some(ask) {
            return;
        }
        let (Some(api), Some(commands)) = (&self.api, &self.commands) else {
            return;
        };
        let name = crate::names::lane_name(captures, target.track.track);
        self.computing = Some(compute(api, commands.clone(), captures.clone(), (ask, name)));
        self.asked = Some(ask);
    }

    /// Takes the computation's answer once it came.
    fn poll(&mut self) {
        let Some(promise) = &mut self.computing else { return };
        if promise.is_waiting() {
            return;
        }
        match promise.take() {
            Some(Ok(shown)) => (self.shown, self.failed) = (Some(shown), None),
            Some(Err(failure)) => self.failed = Some(failure.to_string()),
            None => {}
        }
        self.computing = None;
    }

    fn body(&mut self, ui: &mut egui::Ui, (commands, captures): (&Commands, &Captures)) {
        let shown = &self.shown;
        let other = crate::exporting::other_project(commands, captures);
        let off = |take| export::off(take, shown.as_ref(), other);
        let mut take = plot::toolbar(ui, &mut self.look, (self.computing.is_some(), &off));
        if let Some(failed) = &self.failed {
            ve_theme::props::notice(ui, Tone::Crit, format!("The spectrum could not be computed: {failed}"));
        }
        let sound = self.shown.as_ref().is_some_and(|shown| shown.sound);
        let mut picture = None;
        if let (Some(spectrum), Some(heading)) = (self.spectrum(), self.heading()) {
            let about = "The series; the span read, in session time, cut to the samples it holds, called the last selection once that is \
                 cleared or, on Hold, another; how much of it when it is \
                 too long to read whole, in pieces spread evenly over it; the sample rate; and how many frames of the \
                 FFT the level is averaged over.";
            Tip::new("Spectrum").text(about).show(ve_theme::props::hint(ui, heading.as_str()));
            let (plot, bounds) = plot::spectrum_plot(ui, (spectrum, sound), (self.look, None));
            take = take.or(export::menu(&plot, &off));
            if take == Some(Take::Export) {
                picture = self.picture(commands, (plot.rect.size(), bounds));
            }
        } else if let Some(shown) = &self.shown {
            let text = format!("The selection holds too little of {} for a spectrum.", shown.name);
            ve_theme::props::hint(ui, text);
        } else {
            let text = match self.bound {
                Some(_) => "Select a span on the timeline: drag across this lane.",
                None => "Select a span on the timeline: drag across the lane of a series, such as a sound.",
            };
            ve_theme::props::hint(ui, text);
        }
        if let (Some(shown), Some(api)) = (&self.shown, &self.api) {
            if let Some(picture) = picture {
                let request = export::request(ui.ctx(), (commands, captures), (shown, &picture));
                self.export.open(request, picture);
            }
            if take == Some(Take::Copy) {
                self.export.copy(api, export::what(shown));
            }
            self.export.ui(ui.ctx(), (api, &self.home));
        }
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
        crate::names::times_words(spectrum.span),
        plot::trimmed(spectrum.hertz()),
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

/// Computes the spectrum `ask` names of the series called `name` in `captures` on the pool for blocking work of
/// `commands`, waited for on `api`'s runtime.
fn compute(api: &Api, commands: Commands, captures: Captures, (ask, name): (Ask, String)) -> Promise<Shown, Failed> {
    let Target { track, span } = ask.target;
    sw_panels::spawn(api, TASK, move |_caller| async move {
        let work = move || {
            let parts = sw_jobs::series::shown_over(&captures, track.track, span)?;
            let sound = sw_jobs::spectrogram::sound_of(captures.store(), track.track).is_some();
            Ok((sound, sw_sound::spectrum(&captures, track.track, &parts, ask.settings)))
        };
        let read: Result<_, StoreError> = commands.blocking(TASK, work).await?;
        let (sound, spectrum) = read.map_err(|e| Failed::new(e.to_string()))?;
        let spectrum = match spectrum {
            Ok(spectrum) => Some(spectrum),
            Err(SoundError::Short { .. }) => None,
            Err(e) => return Err(Failed::new(e.to_string())),
        };
        Ok(Shown { spectrum, name, sound, ask })
    })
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
            self.export = export::Export::default();
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _cx: &Context, _id: egui::Id) {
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
        self.body(ui, (&commands, &captures));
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
    use sw_api_types::ww_si::exact_units::Ratio64;
    use sw_capture::Tick;

    #[test]
    fn a_layout_keeps_an_offered_fft_size_and_another_becomes_the_default() {
        assert_eq!(u32::from(FftSize::from(8_388_608)), 8_388_608);
        assert_eq!(FftSize::from(5000), FftSize::default());
        assert!(FftSize::all().any(|size| size == FftSize::default()), "the default is offered");
    }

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
        };
        let heading = heading_of(&spectrum, "Hall", "Selection");
        assert_eq!(heading, "Hall · Selection 0.0–10.0 s · 12 % of it read · 48000 Hz · 7 frames of 4096 points");
        spectrum.held = Count::new(12);
        assert!(!heading_of(&spectrum, "Hall", "Selection").contains('%'), "read whole");
    }
}
