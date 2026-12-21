//! The Spectrum view (TL-291): the level of a sound against frequency over the timeline's selection or, without one,
//! over its visible window, averaged over the span (`sw_sound::spectrum`, on the spectrogram's FFT). It opens bound to
//! a sound from Analyse ▸ Spectrum or Analyse span ▸ Spectrum, or unbound from the open-widget menu, where it takes the
//! first sound the selection covers, else the first of the project. The view context (module `linked`) shares both the
//! selection and the window; Hold keeps the span shown. A window that moves is computed again once it rests. The FFT
//! runs on the session's pool for blocking work, never on the UI's thread.

mod plot;

use crate::linked::{self, Bound, Follow};
use eventfull_time::ClockKey;
use eventfull_view::Shared;
use serde::{Deserialize, Serialize};
use std::time::Duration;
use sw_api_types::TrackRef;
use sw_api_types::ww_si::units::Sample;
use sw_api_types::ww_si::{Count, Millis};
use sw_capture::eventfull_store::Store;
use sw_capture::{Captures, TickSpan};
use sw_commands::Commands;
use sw_jobs::spectrum::SPECTRUM_VIEW;
use sw_panels::{Api, Failed, WidgetKind};
use sw_sound::{SoundError, Spectrum, SpectrumSettings, WindowKind};
use ve_basics::calls::im_promise::Promise;
use ve_theme::Tone;
use ve_widget::context::Context;
use ve_widget::ve_frame::Status;
use ve_widget::{FrameSpec, Owner, Widget, WidgetInfo};

/// What the Spectrum view is called.
const TITLE: &str = "Spectrum";
/// The name of its computation on the session's pool.
const TASK: &str = "sw-spectrum";
/// What the view says of itself.
const ABOUT: &str = "The level of a sound against frequency, averaged over the timeline's selection or, without \
                     one, over its visible window. Drag to pan, \
                     Ctrl and scroll to zoom, a right-drag zooms to a box, a double-click fits it all.";

inventory::submit!(WidgetKind {
    kind: SPECTRUM_VIEW,
    about: "The level of a sound against frequency over the timeline's selection or visible window",
    traits: &[],
    spawn: |source| Box::new(SpectrumWidget { bound: Bound::of(source), ..SpectrumWidget::default() }),
});

/// How long the visible window rests before its spectrum is computed again.
const SETTLE: Millis<u64> = Millis::new(250);
/// How long a window that never rests, such as one that follows a recording, goes without a new spectrum.
const MOVING_MAX: Millis<u64> = Millis::new(1_000);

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

/// What on the timeline a span came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Source {
    Selection,
    Window,
}

impl Source {
    /// Its name, as a sentence begins with it.
    const fn name(self) -> &'static str {
        match self {
            Self::Selection => "Selection",
            Self::Window => "Visible window",
        }
    }

    /// Its name inside a sentence.
    const fn noun(self) -> &'static str {
        match self {
            Self::Selection => "selection",
            Self::Window => "window",
        }
    }
}

/// What the timeline points the view at: a span of a sound.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Target {
    track: TrackRef,
    span: TickSpan,
    source: Source,
}

/// A spectrum asked: of what, with which settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Ask {
    target: Target,
    settings: SpectrumSettings,
}

/// A computation's answer, with the name of its sound.
struct Shown {
    /// The spectrum; `None` where the span holds too little of the sound for one.
    spectrum: Option<Spectrum>,
    name: String,
    source: Source,
}

/// How the window moved since its last spectrum was asked, in egui's seconds.
#[derive(Clone, Copy, Debug)]
struct Moving {
    /// Where it is.
    at: Target,
    /// When it first moved.
    since: f64,
    /// When it moved last.
    last: f64,
}

/// The Spectrum view widget.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SpectrumWidget {
    /// Settings: the sound it is bound to; `None` takes the first the selection covers, else the project's
    /// first.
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
    /// Transient: the clock and the version of the view context's state it last looked at.
    #[serde(skip)]
    seen: Option<(ClockKey, u64)>,
    /// Transient: what the timeline pointed at then: what it computes unless held.
    #[serde(skip)]
    target: Option<Target>,
    /// Transient: how the window moves, until its spectrum is asked.
    #[serde(skip)]
    moving: Option<Moving>,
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
        self.shown.as_ref()?.spectrum.as_ref()
    }

    /// What the heading says of the spectrum shown: the sound, what of the timeline was read, and how.
    pub fn heading(&self) -> Option<String> {
        let shown = self.shown.as_ref()?;
        Some(heading_of(shown.spectrum.as_ref()?, &shown.name, shown.source))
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

    /// Looks where the timeline points when the view context changed, or while it pointed nowhere: a sound may have
    /// come since. Pointed nowhere and not held, the view shows nothing.
    fn look_at_timeline(&mut self, ctx: &egui::Context, captures: &Captures) {
        let context = linked::view_context(ctx, captures.clock().key());
        let version = Some((captures.clock().key(), context.version()));
        if self.seen == version && self.target.is_some() {
            return;
        }
        self.seen = version;
        self.target = self.pointed(&context.get().1, captures);
        if self.target.is_none() && !self.look.hold {
            self.forget();
        }
    }

    /// What `shared` points at: the selected span of the view's sound, else the visible window of it. A selection that
    /// covers no sound leaves an unbound view on the window.
    fn pointed(&self, shared: &Shared, captures: &Captures) -> Option<Target> {
        let track = |tracks| match self.bound {
            Some(bound) => Some(bound.track()),
            None => sw_jobs::spectrum::sound_in(captures.store(), tracks),
        };
        let selection = &shared.selection;
        if let Some(span) = selection.range().filter(|span| !span.is_instant())
            && let Some(track) = track(selection.tracks())
        {
            return Some(Target { track, span, source: Source::Selection });
        }
        let span = shared.window?.visible(captures.clock()).ok()?;
        Some(Target { track: track(None)?, span, source: Source::Window })
    }

    /// Drops what it shows and computes.
    fn forget(&mut self) {
        (self.shown, self.asked, self.computing) = (None, None, None);
        (self.moving, self.failed) = (None, None);
    }

    /// Starts the computation of what the timeline and the look ask, when that differs from what it asked last. Held,
    /// it keeps the span it asked last and computes it again only for a change of the look.
    fn ask(&mut self, ctx: &egui::Context, captures: &Captures) {
        let held = self.asked.filter(|_| self.look.hold).map(|asked| asked.target);
        let Some(target) = held.or(self.target) else { return };
        let ask = Ask { target, settings: self.look.settings() };
        if self.asked == Some(ask) {
            self.moving = None;
            return;
        }
        if self.waits(ctx, ask) {
            return;
        }
        let (Some(api), Some(commands)) = (&self.api, &self.commands) else {
            return;
        };
        let name = crate::analyse::track_name(commands, captures.store(), target.track.track);
        self.computing = Some(compute(api, commands.clone(), captures.clone(), (ask, name)));
        (self.asked, self.moving) = (Some(ask), None);
    }

    /// Whether `ask` is of a window still on the move from the one asked last: it waits until the window rests for
    /// [SETTLE], or moved for [MOVING_MAX] with no computation running. A selection, a change of the look and a return
    /// to the window wait for nothing.
    fn waits(&mut self, ctx: &egui::Context, ask: Ask) -> bool {
        let moves = self.asked.is_some_and(|asked| {
            asked.settings == ask.settings && asked.target.source == Source::Window && ask.target.source == Source::Window
        });
        if !moves {
            return false;
        }
        let now = ctx.input(|i| i.time);
        let moving = match self.moving {
            Some(moving) if moving.at == ask.target => moving,
            Some(moving) => Moving { at: ask.target, last: now, ..moving },
            None => Moving { at: ask.target, since: now, last: now },
        };
        self.moving = Some(moving);
        let passed = |from: f64, wait: Millis<u64>| now - from >= Duration::from_millis(wait.get()).as_secs_f64();
        if passed(moving.last, SETTLE) || (passed(moving.since, MOVING_MAX) && self.computing.is_none()) {
            return false;
        }
        ctx.request_repaint_after(Duration::from_millis(SETTLE.get()));
        true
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

    fn body(&mut self, ui: &mut egui::Ui) {
        plot::toolbar(ui, &mut self.look, self.computing.is_some());
        if let Some(failed) = &self.failed {
            ve_theme::props::notice(ui, Tone::Crit, format!("The spectrum could not be computed: {failed}"));
        }
        if let (Some(spectrum), Some(heading)) = (self.spectrum(), self.heading()) {
            ve_theme::props::hint(ui, heading).on_hover_text(
                "The sound; what of the timeline was read, in session time, cut to the sound; how much of it when it is \
                 too long to read whole, in pieces spread evenly over it; the sample rate; and how many frames of the \
                 FFT the level is averaged over.",
            );
            plot::spectrum_plot(ui, spectrum, self.look);
        } else if let Some(shown) = &self.shown {
            let text = format!("The {} holds too little of {} for a spectrum.", shown.source.noun(), shown.name);
            ve_theme::props::hint(ui, text);
        } else if self.target.is_none() {
            ve_theme::props::hint(ui, "Nothing to read: open a sound and show it on a timeline, or select a span of it there.");
        }
    }
}

/// `spectrum` of the sound called `name` in words: "Sound, Selection 3.00-5.00 s, 8000 Hz, 6 frames of 4096 points",
/// with the share of `source` read when that is not all.
fn heading_of(spectrum: &Spectrum, name: &str, source: Source) -> String {
    let share = if spectrum.samples < spectrum.held {
        format!(" · {} of the {} read", share_words(spectrum), source.noun())
    } else {
        String::new()
    };
    format!(
        "{name} · {} {}{share} · {} Hz · {} frames of {} points",
        source.name(),
        times_words(spectrum.span),
        spectrum.rate.get(),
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

/// `span` in seconds of session time, "3.00–5.00 s", to about a hundredth of its length.
fn times_words(span: TickSpan) -> String {
    #[expect(clippy::cast_precision_loss, reason = "shown to a hundredth of the span")]
    let seconds = |ticks: i64| ticks as f64 / 1e9;
    let length = span.len().map_or(1.0, |len| seconds(len.0));
    let decimals = (1..9usize).find(|&d| length * 10f64.powf(d as f64) >= 100.0).unwrap_or(9);
    format!("{:.decimals$}–{:.decimals$} s", seconds(span.start().0), seconds(span.end().0))
}

/// Computes the spectrum `ask` names of the sound called `name` in `captures` on the pool for blocking work of
/// `commands`, waited for on `api`'s runtime.
fn compute(api: &Api, commands: Commands, captures: Captures, (ask, name): (Ask, String)) -> Promise<Shown, Failed> {
    let Target { track, span, source } = ask.target;
    sw_panels::spawn(api, TASK, move |_caller| async move {
        let work = move || sw_sound::spectrum(&captures, (track.run, track.track), span, ask.settings);
        let spectrum = match commands.blocking(TASK, work).await? {
            Ok(spectrum) => Some(spectrum),
            Err(SoundError::Short { .. }) => None,
            Err(e) => return Err(Failed::new(e.to_string())),
        };
        Ok(Shown { spectrum, name, source })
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
            self.forget();
            (self.seen, self.target) = (None, None);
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
        self.look_at_timeline(ui.ctx(), &captures);
        self.ask(ui.ctx(), &captures);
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

#[cfg(test)]
mod tests {
    use super::*;
    use sw_capture::Tick;

    #[test]
    fn times_are_told_to_about_a_hundredth_of_the_span() {
        let words = |from: i64, to: i64| times_words(TickSpan::new(Tick(from), Tick(to)).expect("in order"));
        assert_eq!(words(3_000_000_000, 13_000_000_000), "3.0–13.0 s");
        assert_eq!(words(3_000_000_000, 5_000_000_000), "3.00–5.00 s");
        assert_eq!(words(3_000_000_000, 3_001_000_000), "3.00000–3.00100 s");
    }

    #[test]
    fn the_heading_says_how_much_of_the_window_was_read() {
        let mut spectrum = Spectrum {
            rate: core::num::NonZeroU32::new(48_000).expect("not 0"),
            fft: Count::new(4096),
            frames: Count::new(7),
            samples: Count::new(12),
            held: Count::new(100),
            span: TickSpan::new(Tick(0), Tick(10_000_000_000)).expect("in order"),
            channels: Vec::new(),
        };
        let heading = heading_of(&spectrum, "Hall", Source::Window);
        assert_eq!(
            heading,
            "Hall · Visible window 0.0–10.0 s · 12 % of the window read · 48000 Hz · 7 frames of 4096 points"
        );
        spectrum.held = Count::new(12);
        assert!(!heading_of(&spectrum, "Hall", Source::Window).contains('%'), "read whole");
    }
}
