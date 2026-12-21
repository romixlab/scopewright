//! The Spectrum view (TL-291): the level of a sound against frequency over the timeline's selection, averaged over the
//! span (`sw_sound::spectrum`, on the spectrogram's FFT). It opens bound to a sound from Analyse ▸ Spectrum or Analyse
//! span ▸ Spectrum, or unbound from the open-widget menu, where it takes the first sound the selection covers. Either
//! way it follows the selection, shared through the view context (module `linked`), until Hold keeps the one shown.
//! The FFT runs on the session's pool for blocking work, never on the UI's thread.

mod plot;

use crate::linked::{self, Bound, Follow};
use serde::{Deserialize, Serialize};
use sw_api_types::TrackRef;
use sw_capture::eventfull_store::Store;
use sw_capture::{Captures, TickSpan};
use sw_commands::Commands;
use sw_jobs::spectrum::SPECTRUM_VIEW;
use sw_panels::{Api, Failed, WidgetKind};
use sw_sound::{Spectrum, SpectrumSettings, WindowKind};
use ve_basics::calls::im_promise::Promise;
use ve_theme::Tone;
use ve_widget::context::Context;
use ve_widget::ve_frame::Status;
use ve_widget::{FrameSpec, Owner, Widget, WidgetInfo};
use sw_api_types::ww_si::Count;
use sw_api_types::ww_si::units::Sample;

/// What the Spectrum view is called.
const TITLE: &str = "Spectrum";
/// The name of its computation on the session's pool.
const TASK: &str = "sw-spectrum";
/// What the view says of itself.
const ABOUT: &str = "The level of a sound against frequency, averaged over the timeline's selection. Drag to pan, \
                     Ctrl and scroll to zoom, a right-drag zooms to a box, a double-click fits it all.";

inventory::submit!(WidgetKind {
    kind: SPECTRUM_VIEW,
    about: "The level of a sound against frequency over the timeline's selection",
    traits: &[],
    spawn: |source| Box::new(SpectrumWidget { bound: Bound::of(source), ..SpectrumWidget::default() }),
});

/// The view's entry in the open-widget menu: unbound, it takes the first sound the selection covers.
const INFO: WidgetInfo = WidgetInfo {
    base_title: TITLE,
    group_path: "session",
    tags: &["spectrum", "fft", "frequency", "sound", "analyse"],
    spawn_fn: || Box::new(SpectrumWidget::default()),
};
inventory::submit!(INFO);

/// The FFT sizes the view offers, in points: finer in frequency as they grow, and the span must hold one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum FftSize {
    P256,
    P1024,
    #[default]
    P4096,
    P16k,
    P65k,
}

impl FftSize {
    /// Every size, in order.
    pub(crate) const ALL: [Self; 5] = [Self::P256, Self::P1024, Self::P4096, Self::P16k, Self::P65k];

    /// The points.
    pub(crate) const fn points(self) -> Count<Sample, u32> {
        Count::new(match self {
            Self::P256 => 256,
            Self::P1024 => 1024,
            Self::P4096 => 4096,
            Self::P16k => 16_384,
            Self::P65k => 65_536,
        })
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
    /// Whether the view keeps the span shown instead of following the selection.
    pub(crate) hold: bool,
}

impl Look {
    /// The settings of its computation.
    fn settings(self) -> SpectrumSettings {
        SpectrumSettings { fft: self.fft.points(), window: self.window.kind() }
    }
}

/// A spectrum asked: of which sound, over which span, with which settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Ask {
    track: TrackRef,
    span: TickSpan,
    settings: SpectrumSettings,
}

/// A spectrum computed, with the name of its sound.
pub(crate) struct Shown {
    pub(crate) spectrum: Spectrum,
    pub(crate) name: String,
}

/// The Spectrum view widget.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SpectrumWidget {
    /// Settings: the sound it is bound to; `None` takes the first the selection covers.
    bound: Option<Bound>,
    /// Visual: how it computes and draws.
    look: Look,
    /// Transient: the session, taken from the context in [Widget::init].
    #[serde(skip)]
    commands: Option<Commands>,
    /// Transient: the command API, whose runtime waits for the computation.
    #[serde(skip)]
    api: Option<Api>,
    /// Transient: the project it reads while bound.
    #[serde(skip)]
    follow: Follow,
    /// Transient: the version of the view context's state it last looked at.
    #[serde(skip)]
    seen: Option<u64>,
    /// Transient: the sound and the span of the selection last looked at: what it computes unless held.
    #[serde(skip)]
    selected: Option<(TrackRef, TickSpan)>,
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
}

impl SpectrumWidget {
    /// A Spectrum view of the sound `track`.
    pub fn on(track: TrackRef) -> Self {
        Self { bound: Some(Bound::from(track)), ..Self::default() }
    }

    /// The spectrum it shows, once computed.
    pub fn spectrum(&self) -> Option<&Spectrum> {
        self.shown.as_ref().map(|shown| &shown.spectrum)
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

    /// Looks at the selection when the view context changed and, unless held, asks for its span's spectrum.
    fn look_at_selection(&mut self, ctx: &egui::Context, captures: &Captures) {
        let context = linked::view_context(ctx, captures.clock().key());
        let version = context.version();
        if self.seen == Some(version) {
            return;
        }
        self.seen = Some(version);
        let (_, shared) = context.get();
        let Some(span) = shared.selection.range().filter(|span| !span.is_instant()) else { return };
        let track = match self.bound {
            Some(bound) => Some(bound.track()),
            None => sw_jobs::spectrum::sound_in(captures.store(), shared.selection.tracks()),
        };
        self.selected = track.map(|track| (track, span));
    }

    /// Starts the computation of what the selection and the look ask, when that differs from what it asked last. Held,
    /// it keeps the span it asked last and computes it again only for a change of the look.
    fn ask(&mut self, captures: &Captures) {
        let held = self.asked.filter(|_| self.look.hold).map(|asked| (asked.track, asked.span));
        let Some((track, span)) = held.or(self.selected) else { return };
        let ask = Ask { track, span, settings: self.look.settings() };
        if self.asked == Some(ask) {
            return;
        }
        let (Some(api), Some(commands)) = (&self.api, &self.commands) else { return };
        self.asked = Some(ask);
        let name = crate::analyse::track_name(commands, captures.store(), track.track);
        self.computing = Some(compute(api, commands.clone(), captures.clone(), (ask, name)));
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

    /// What is shown, said in words: the sound, the span's length, the rate and the frames averaged.
    fn heading(&self) -> Option<String> {
        let shown = self.shown.as_ref()?;
        let spectrum = &shown.spectrum;
        let seconds = spectrum.samples.get() as f64 / f64::from(spectrum.rate.get());
        Some(format!(
            "{} · {:.3} s · {} Hz · {} frames of {} points",
            shown.name,
            seconds,
            spectrum.rate.get(),
            spectrum.frames.get(),
            spectrum.fft.get()
        ))
    }

    fn body(&mut self, ui: &mut egui::Ui) {
        plot::toolbar(ui, &mut self.look, self.computing.is_some());
        if let Some(failed) = &self.failed {
            ve_theme::props::notice(ui, Tone::Crit, format!("The spectrum could not be computed: {failed}"));
        }
        match (&self.shown, self.heading()) {
            (Some(shown), Some(heading)) => {
                ve_theme::props::hint(ui, heading).on_hover_text(
                    "The sound, the length of the span read, its sample rate, and how many frames of the FFT the \
                     level is averaged over, each sharing half its samples with the next.",
                );
                plot::spectrum_plot(ui, &shown.spectrum, self.look);
            }
            _ => {
                let text = match self.bound {
                    Some(_) => "Select a span on the timeline: drag across this sound's lane.",
                    None => "Select a span on the timeline: drag across a sound's lane.",
                };
                ve_theme::props::hint(ui, text);
            }
        }
    }
}

/// Computes the spectrum `ask` names of the sound called `name` in `captures` on the pool for blocking work of
/// `commands`, waited for on `api`'s runtime.
fn compute(api: &Api, commands: Commands, captures: Captures, (ask, name): (Ask, String)) -> Promise<Shown, Failed> {
    sw_panels::spawn(api, TASK, move |_caller| async move {
        let work = move || sw_sound::spectrum(&captures, (ask.track.run, ask.track.track), ask.span, ask.settings);
        let spectrum = commands.blocking(TASK, work).await?;
        let spectrum = spectrum.map_err(|e| Failed::new(e.to_string()))?;
        Ok(Shown { spectrum, name })
    })
}

/// Whether `store` holds what the view is bound to; an unbound view takes any sound.
fn holds(store: &Store, bound: Option<Bound>) -> bool {
    bound.is_none_or(|bound| sw_jobs::spectrogram::sound_of(store, bound.track().track).is_some())
}

#[typetag::serde]
impl Widget for SpectrumWidget {
    fn init(&mut self, cx: &Context) {
        self.commands = sw_panels::commands(cx);
        self.api = sw_panels::api(cx);
        self.follow.init(cx);
        self.logic(cx);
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
            (self.shown, self.asked, self.computing, self.seen) = (None, None, None, None);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _cx: &Context, _id: egui::Id) {
        let Some(commands) = self.commands.clone() else {
            ve_theme::props::notice(ui, Tone::Crit, "No session: the app gave this Spectrum view no command API.");
            return;
        };
        let captures = self.captures(&commands);
        if !holds(captures.store(), self.bound) {
            ve_theme::props::notice(ui, Tone::Crit, "The sound this view is bound to is no longer in the project.");
            return;
        }
        self.look_at_selection(ui.ctx(), &captures);
        self.ask(&captures);
        self.poll();
        if self.computing.is_some() {
            ui.ctx().request_repaint();
        }
        self.body(ui);
    }

    fn owner(&self) -> Option<Owner> {
        self.follow.owner(self.commands.as_ref()?)
    }

    fn frame_spec(&self) -> FrameSpec {
        FrameSpec {
            led: self.failed.as_ref().map(|failed| (Status::Crit, failed.clone())),
            about: ABOUT.to_owned(),
            ..FrameSpec::default()
        }
    }
}
