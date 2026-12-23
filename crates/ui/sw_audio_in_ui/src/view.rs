//! What the panel draws, all of it read over the card's API, and the one frame that draws it: the header, then the
//! input, probe, recording settings, recording and notices folds.

use crate::system::Page;
use crate::{header, input, notices, place, probe, recording, settings};
use egui::Ui;
use eventfull_audio_in::{Format, Period, SetupOwned};
use sw_audio_in::meter::Bars;
use sw_audio_in::place::Place;
use sw_audio_in::{Act, Card, Phase, Reach, Readings};
use ve_theme::{Tip, Tone, UiExt as _};

/// Everything the panel shows of the card of one role.
#[derive(Debug, Clone, Default)]
pub struct View {
    /// The role the card is bound to.
    pub role: String,
    /// The card as last read; `None` before the first read, why where it failed.
    pub reached: Option<Result<Reach, String>>,
    /// The card as last seen connected: what a role without its device waits for, its settings kept.
    pub seen: Option<Card>,
    /// The PC's endpoints and the one the role is bound to; `None` before the first read, why where it failed.
    pub place: Option<Result<Place, String>>,
    /// Its levels, counters and clock as last read: live while it records, the last recording's after.
    pub readings: Option<Readings>,
    /// The level bars as they move while it records; `None` draws them at the levels of the readings.
    pub bars: Option<Bars>,
    /// How long a probe asked of it has run, in seconds; `None` while none runs.
    pub probing: Option<f64>,
    /// The request that waits for its answer, by name; `None` while none waits.
    pub waiting: Option<&'static str>,
    /// What the last request came to: done, or why it failed.
    pub last: Option<Result<String, String>>,
}

impl View {
    /// The card when it is connected.
    pub fn card(&self) -> Option<&Card> {
        match &self.reached {
            Some(Ok(Reach::Up(card))) => Some(card),
            _ => None,
        }
    }

    /// Where the card stands now.
    pub fn phase(&self) -> Phase {
        let absent = Reach::Absent;
        let reach = match &self.reached {
            Some(Ok(reach)) => reach,
            _ => &absent,
        };
        Phase::of(reach, self.readings.as_ref(), self.probing.is_some())
    }
}

/// The recording settings as the person edits them: they follow the card until edited, and go back as calls.
#[derive(Debug, Clone, PartialEq)]
pub struct Form {
    /// The format a recording asks for.
    pub format: Option<Format>,
    /// The period it asks for.
    pub period: Period,
    /// The period typed for [`Period::Asked`], in milliseconds.
    pub asked: f64,
    /// How the person set up each input on the hardware.
    pub setup: SetupOwned,
    /// Whether a field is being edited: a read of the card then leaves the form as it is.
    pub editing: bool,
}

impl Default for Form {
    fn default() -> Self {
        Self {
            format: None,
            period: Period::Default,
            asked: 0.0,
            setup: SetupOwned::default(),
            editing: false,
        }
    }
}

impl Form {
    /// The form as the card `card` keeps its settings.
    pub fn of(card: &Card) -> Self {
        let asked = match card.period {
            Period::Asked { period } => period.get() as f64 / 1e6,
            Period::Default | Period::Minimum | Period::Unknown(_) => card.probe.periods.default.get() as f64 / 1e6,
        };
        Self {
            format: card.format,
            period: card.period,
            asked,
            setup: card.setup.clone(),
            editing: false,
        }
    }
}

/// What the person asked for in a frame.
#[derive(Debug, Clone, PartialEq)]
pub enum Asked {
    /// A call to the card.
    Act(Act),
    /// A settings page of the system.
    Open(Page),
}

/// Draws `view` with the settings in `form`; what the person asked for, if anything.
pub fn draw(ui: &mut Ui, view: &View, form: &mut Form) -> Option<Asked> {
    match &view.reached {
        None => {
            ui.muted_label(format!("Reaching {}…", view.role));
            return None;
        }
        Some(Err(why)) => {
            ve_theme::props::notice(ui, Tone::Crit, format!("{} cannot be reached: {why}", view.role));
            return None;
        }
        Some(Ok(_)) => {}
    }
    let mut asked = None;
    let phase = view.phase();
    let shown = view.card().or(view.seen.as_ref());
    let rows = notices::rows(view);
    header::header(ui, view, shown, (phase, &rows), &mut asked);
    ui.separator();
    let width = ui.available_width() - ui.spacing().scroll.allocated_width();
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        ui.set_max_width(width);
        let Some(card) = shown else {
            nobody(ui, view, &mut asked);
            recording::fold(ui, view, phase, &mut asked);
            return;
        };
        let live = phase == Phase::Recording || phase == Phase::Stopped;
        input::fold(ui, view, card, live, &mut asked);
        probe::fold(ui, view, card, phase, &mut asked);
        settings::fold(ui, view, card, form, phase, &mut asked);
        recording::fold(ui, view, phase, &mut asked);
        notices::fold(ui, &rows, phase, &mut asked);
        sw_panels::outcome(ui, view.last.as_ref());
    });
    asked
}

/// What the panel says of a role that never had its device while it showed; where no sound card is listed at all,
/// why.
fn nobody(ui: &mut Ui, view: &View, asked: &mut Option<Asked>) {
    let role = &view.role;
    if let Some(why) = place::unlisted(view) {
        ve_theme::props::notice(ui, Tone::Warn, format!("No sound card is listed: {why}."));
    }
    Tip::new("No sound card")
        .text(format!(
            "No device is connected as {role}: bind one from the Devices tool or here, and the panel shows it once it is there"
        ))
        .show(ui.label("No sound card connected."));
    place::bind(ui, view, asked);
}
