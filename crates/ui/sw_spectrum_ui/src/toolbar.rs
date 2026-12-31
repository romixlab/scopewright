//! The toolbar of the Spectrum view: what is computed in its first row, what is drawn in its second; and the menu of the
//! chart.

use super::compute::Lines;
use super::export::{Off, Take};
use super::look::{FftSize, LIMITS_MAX, Limit, Look, OwnUnit, Reference, Window};
use super::readout;
use egui::{Popup, PopupCloseBehavior};
use ve_theme::menu::LinkButton;
use ve_theme::props::{ScalarField, hint};
use ve_theme::segments::{self, Segment, Segments};
use ve_theme::{Tip, Tokens};

/// Height of the toolbar's rows, points.
const TOOLBAR_PX: f32 = 24.0;
/// The width of a number's field in a menu, points.
const FIELD_PX: f32 = 104.0;
/// How far under the top of the axis a new limit starts, in dB.
const LIMIT_UNDER_TOP_DB: f64 = 20.0;

/// What a control asks of the view besides another look.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Act {
    /// A way out of the view.
    Take(Take),
    /// Keeps the trace shown to compare others with.
    Keep,
    /// Lets the kept trace go.
    Drop,
    /// Starts the average and the highest anew.
    Restart,
}

/// What the toolbar shows besides the look.
#[derive(Clone, Copy)]
pub(super) struct Now<'a> {
    /// Whether a change shows once a computation ends.
    pub(super) computing: bool,
    /// Why a way out of the view cannot be taken.
    pub(super) off: Off<'a>,
    /// The name of the kept trace.
    pub(super) kept: Option<&'a str>,
    /// What is drawn.
    pub(super) lines: Option<&'a Lines>,
}

/// A segment of the toolbar.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Tool {
    /// Keeps the span shown.
    Hold,
    /// Shows the newest samples.
    Live,
    /// The FFT's size.
    Fft,
    /// The window of each frame.
    Window,
    /// Frequency on a log axis.
    LogFrequency,
    /// The table on the clipboard.
    Copy,
    /// The window that writes it to a file.
    Export,
    /// What 0 dB is.
    Reference,
    /// The average over what was shown live.
    Average,
    /// The highest of each bin.
    Highest,
    /// Starts both anew.
    Restart,
    /// The tones.
    Peaks,
    /// The limits.
    Limits,
    /// The trace kept to compare with.
    Keep,
}

/// The toolbar, each control with what it does. What was asked besides a change of `look`.
pub(super) fn toolbar(ui: &mut egui::Ui, look: &mut Look, now: Now<'_>) -> Option<Act> {
    let tokens = Tokens::of_ui(ui);
    let foot = egui::Stroke::new(tokens.stroke.thin, tokens.colors.line);
    let look_of_strip = (tokens.colors.surface, foot);
    let first = segments::strip(ui, TOOLBAR_PX, look_of_strip, |ui| {
        let act = computes(ui, look, now.off);
        if now.computing && !look.live {
            ui.add_space(tokens.space.s);
            let spinner = ui.add(egui::Spinner::new().size(TOOLBAR_PX - tokens.space.s));
            Tip::new("Computing").text("Computing the spectrum").show(spinner);
        }
        act
    });
    let second = segments::strip(ui, TOOLBAR_PX, look_of_strip, |ui| draws(ui, look, now));
    first.inner.or(second.inner)
}

/// The first row: what is computed, and the ways out.
fn computes(ui: &mut egui::Ui, look: &mut Look, off: Off<'_>) -> Option<Act> {
    let hold = Segment::text(
        "Hold",
        "Keeps the span shown while you select others on the timeline, and stops Live. Off, the view computes the \
         spectrum of each new selection.",
    );
    let live = Segment::text(
        "Live",
        "Shows the newest samples of the series, two frames of the FFT, as they are recorded. Off, the view shows the \
         timeline's selection.",
    );
    let fft = Segment::text(
        format!("FFT {}", look.fft.points().get()),
        "The FFT's size in points: the frequency resolution is the sample rate over it.",
    );
    let window = Segment::text(look.window.name(), "The window each frame is weighed by before its FFT.");
    let log = Segment::text(
        "Log frequency",
        "Frequency on a log axis, each decade as wide: low tones get room. Off, a linear axis from 0 Hz to half the \
         sample rate; of complex samples, from minus half of it.",
    );
    let out = Segments::new("spectrum.tools")
        .toggles([(Tool::Hold, hold, look.hold), (Tool::Live, live, look.live)])
        .menus([(Tool::Fft, fft), (Tool::Window, window)])
        .toggles([(Tool::LogFrequency, log, look.log_frequency)])
        .actions(
            [(Take::Copy, Tool::Copy), (Take::Export, Tool::Export)]
                .map(|(take, tool)| (tool, Segment::text(take.name(), take.about()).off_because(off(take)))),
        )
        .in_bar(TOOLBAR_PX)
        .show(ui);
    if let Some(button) = out.segment(&Tool::Fft) {
        Popup::menu(button).show(|ui| fft_menu(ui, &mut look.fft));
    }
    if let Some(button) = out.segment(&Tool::Window) {
        Popup::menu(button).show(|ui| {
            for window in Window::ALL {
                let option = ui.selectable_value(&mut look.window, window, window.name());
                Tip::new(window.name()).text(window.hover()).show(option);
            }
        });
    }
    match out.picked {
        Some(Tool::Copy) => return Some(Act::Take(Take::Copy)),
        Some(Tool::Export) => return Some(Act::Take(Take::Export)),
        Some(Tool::Hold) => look.hold = !look.hold,
        Some(Tool::Live) => (look.live, look.hold) = (!look.live, false),
        Some(Tool::LogFrequency) => look.log_frequency = !look.log_frequency,
        _ => {}
    }
    None
}

/// The name of the limits' button: with their count, once there are some.
fn limits_name(look: &Look) -> String {
    match look.limits.len() {
        0 => "Limits".to_owned(),
        count => format!("Limits {count}"),
    }
}

/// The button that keeps the trace shown, or lets go of the one kept.
fn compare(now: Now<'_>) -> Segment {
    let none = now.lines.is_none().then_some("No spectrum is shown yet");
    match now.kept {
        Some(name) => Segment::text("Compare", format!("Compares with {name}, the dashed line. A click lets it go.")),
        None => Segment::text("Compare", "Keeps the trace shown as a dashed line, to compare others with.").off_because(none),
    }
}

/// The second row: what is drawn.
fn draws(ui: &mut egui::Ui, look: &mut Look, now: Now<'_>) -> Option<Act> {
    let not_live = (!look.live).then_some("Of what Live shows: the level of a selection is the average of its frames already");
    let not_held = (!look.live).then_some("Live alone gathers over time");
    let reference = Segment::text(look.reference.name(), "What 0 dB is, and the unit of the level.");
    let average = Segment::text("Average", "Draws the average of every frame shown since Live began.").off_because(not_live);
    let highest = Segment::text(
        "Highest",
        "Draws the highest level each frequency had in one frame: of the selection, or since Live began.",
    );
    let restart = Segment::text("Restart", "Starts the average and the highest anew.").off_because(not_held);
    let peaks = Segment::text(
        "Peaks",
        "Names the tones on the chart and lists them: frequency, level, harmonics, distortion and noise.",
    );
    let limits = Segment::text(
        limits_name(look),
        "Lines the level should stay under; one that is passed says where and by how much.",
    );
    let keep = compare(now);
    let out = Segments::new("spectrum.draws")
        .menus([(Tool::Reference, reference)])
        .toggles([
            (Tool::Average, average, look.average && look.live),
            (Tool::Highest, highest, look.highest),
        ])
        .actions([(Tool::Restart, restart)])
        .toggles([(Tool::Peaks, peaks, !look.no_peaks), (Tool::Keep, keep, now.kept.is_some())])
        .menus([(Tool::Limits, limits)])
        .in_bar(TOOLBAR_PX)
        .show(ui);
    if let Some(button) = out.segment(&Tool::Reference) {
        let menu = Popup::menu(button).close_behavior(PopupCloseBehavior::CloseOnClickOutside);
        menu.show(|ui| reference_menu(ui, &mut look.reference));
    }
    if let Some(button) = out.segment(&Tool::Limits) {
        let menu = Popup::menu(button).close_behavior(PopupCloseBehavior::CloseOnClickOutside);
        menu.show(|ui| limits_menu(ui, look, now.lines));
    }
    match out.picked {
        Some(Tool::Average) => look.average = !look.average,
        Some(Tool::Highest) => look.highest = !look.highest,
        Some(Tool::Peaks) => look.no_peaks = !look.no_peaks,
        Some(Tool::Restart) => return Some(Act::Restart),
        Some(Tool::Keep) => return Some(if now.kept.is_some() { Act::Drop } else { Act::Keep }),
        _ => {}
    }
    None
}

/// The FFT's sizes, `picked` marked.
fn fft_menu(ui: &mut egui::Ui, picked: &mut FftSize) {
    for size in FftSize::all() {
        let points = size.points().get();
        let about = format!(
            "Frames of {points} samples: {} frequency bins, finer in frequency as it grows. A span shorter than a \
             frame takes the largest power of two it holds.",
            points / 2 + 1
        );
        let name = format!("{points} points");
        let option = ui.selectable_value(picked, size, name.as_str());
        Tip::new(name).text(about).show(option);
    }
}

/// What 0 dB can be, `picked` marked, and what a full-scale sine is on a scale of one's own.
fn reference_menu(ui: &mut egui::Ui, picked: &mut Reference) {
    let own = match *picked {
        own @ Reference::Own { .. } => own,
        _ => Reference::Own { unit: OwnUnit::default(), sine: 0.0 },
    };
    for reference in [Reference::FullScale, Reference::Sine, Reference::Carrier, Reference::Density, own] {
        let option = ui.selectable_value(picked, reference, reference.name());
        Tip::new(reference.name()).text(reference.hover()).show(option);
    }
    let Reference::Own { unit, sine } = picked else { return };
    ui.horizontal(|ui| {
        for other in OwnUnit::ALL {
            let option = ui.selectable_value(unit, other, other.symbol());
            Tip::new(other.symbol()).text(other.hover()).show(option);
        }
    });
    let field = ScalarField::new(sine).unit(unit.symbol()).decimals(2).width(FIELD_PX);
    ui.add(field.tooltip("What a sine of full scale is: the level the source reads at its largest"));
    hint(ui, "A sine of full scale");
}

/// The limits: each from where to where and how high, and a button for one more.
fn limits_menu(ui: &mut egui::Ui, look: &mut Look, lines: Option<&Lines>) {
    let unit = look.reference.unit();
    let mut gone = None;
    for (nth, limit) in look.limits.iter_mut().enumerate() {
        ui.horizontal(|ui| {
            let [from, to] = &mut limit.between;
            for (end, about) in [(from, "From this frequency"), (to, "To this frequency")] {
                ui.add(ScalarField::new(end).unit("Hz").decimals(1).speed(10.0).width(FIELD_PX).tooltip(about));
            }
            let level = ScalarField::new(&mut limit.level).unit(unit).decimals(1).width(FIELD_PX);
            ui.add(level.tooltip("The level should stay under this, as the axis counts"));
            if Tip::new("Take this limit away").show(ui.small_button("×")).clicked() {
                gone = Some(nth);
            }
        });
    }
    if let Some(nth) = gone {
        look.limits.remove(nth);
    }
    let off = match lines {
        None => Some("No spectrum is shown yet".to_owned()),
        Some(_) if look.limits.len() >= LIMITS_MAX => Some(format!("A view has {LIMITS_MAX} limits at most")),
        Some(_) => None,
    };
    let add = LinkButton::new("Add a limit")
        .tooltip("One over all frequencies, to change here")
        .disabled_because(off);
    if ui.add(add).clicked()
        && let Some(lines) = lines
    {
        look.limits.push(Limit { between: lines.across, level: lines.up[1] - LIMIT_UNDER_TOP_DB });
    }
}

/// The menu of the `chart`, opened at the frequency and the level `at`. `off` says why a way out cannot be taken.
pub(super) fn menu(chart: &egui::Response, look: &mut Look, (at, now): (Option<[f64; 2]>, Now<'_>)) -> Option<Act> {
    let mut taken = None;
    chart.context_menu(|ui| {
        let mut entry = |ui: &mut egui::Ui, (name, about): (&str, &str), off: Option<&'static str>, act: Act| {
            if ui.add(LinkButton::new(name).tooltip(about).disabled_because(off)).clicked() {
                taken = Some(act);
                ui.close();
            }
        };
        for take in [Take::Export, Take::Copy] {
            entry(ui, (take.name(), take.about()), (now.off)(take), Act::Take(take));
        }
        ui.separator();
        match now.kept {
            Some(_) => entry(ui, ("Stop comparing", "Lets the kept trace go"), None, Act::Drop),
            None => entry(ui, ("Compare with this", "Keeps the trace shown to compare others with"), None, Act::Keep),
        }
        let Some([hertz, level]) = at else { return };
        readout::cursor_entries(ui, look, hertz);
        let clear = LinkButton::new("No cursors").tooltip("Takes both cursors away");
        if ui.add(clear.disabled_because((look.cursors == [None; 2]).then_some("There is none"))).clicked() {
            look.cursors = [None; 2];
            ui.close();
        }
        let full = (look.limits.len() >= LIMITS_MAX).then(|| format!("A view has {LIMITS_MAX} limits at most"));
        let limit = LinkButton::new("Limit at this level").tooltip("A line over all frequencies that the level should stay under");
        if ui.add(limit.disabled_because(full)).clicked()
            && let Some(lines) = now.lines
        {
            look.limits.push(Limit { between: lines.across, level });
            ui.close();
        }
    });
    taken
}
