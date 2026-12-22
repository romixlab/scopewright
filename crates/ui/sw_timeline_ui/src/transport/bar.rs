//! The transport as the app's bottom bar draws it.

use super::{Ask, Asked, NO_TIMELINE, State, shared};
use eventfull_timeline::active::TimelineId;
use eventfull_timeline::input::keys_label;
use eventfull_view::Speed;
use ve_theme::icons::ph;
use ve_theme::{ActionButton, Tone};

/// What the rewind button is named.
pub const REWIND: &str = "Rewind";
/// What the stop button is named: Sources has a Stop too, which ends a recording.
pub const STOP: &str = "Stop playback";

/// The slot's width before its content was first measured, points.
const FIRST_WIDTH_PX: f32 = 340.0;
/// Room between two controls, points.
const GAP_PX: f32 = 3.0;
/// Room inside a button beside and above its text, points.
const PAD_PX: egui::Vec2 = egui::vec2(5.0, 0.0);
/// The room the bar keeps above and below a button, points.
const EDGE_PX: f32 = 3.0;
/// The speeds the menu offers each way up to the top speed, in times real time; the top speed joins them.
const SPEED_STEPS: [u8; 7] = [1, 2, 4, 8, 16, 32, 64];

/// The transport of one of the window's timelines, for the slot of the app's bottom bar.
#[derive(Debug, Clone)]
pub struct TransportBar {
    /// The timeline a click goes to; none while the window has none.
    key: Option<TimelineId>,
    state: State,
    width: f32,
}

impl TransportBar {
    /// The bar of the timeline `of`, its content `width` points wide when last drawn.
    pub(super) fn new(of: Option<(TimelineId, State)>, width: Option<f32>) -> Self {
        let (key, state) = of.map_or_else(|| (None, State::off(NO_TIMELINE)), |(key, state)| (Some(key), state));
        Self { key, state, width: width.unwrap_or(FIRST_WIDTH_PX) }
    }

    /// The slot's width, points.
    pub const fn width(&self) -> f32 {
        self.width
    }

    /// Draws `first`, the app's own control, then the transport into `ui`, the slot; a click goes to the timeline.
    pub fn ui(&self, ui: &mut egui::Ui, first: impl FnOnce(&mut egui::Ui)) {
        let slot = ui.max_rect();
        let spacing = ui.spacing_mut();
        spacing.item_spacing.x = GAP_PX;
        spacing.button_padding = PAD_PX;
        spacing.interact_size.y = (slot.height() - 2.0 * EDGE_PX).max(0.0);
        first(ui);
        let ask = self.buttons(ui);
        let ask = self.speed(ui).or(ask);
        self.position(ui);
        let width = ui.min_rect().width().ceil();
        let frame = ui.ctx().cumulative_frame_nr();
        let ask = self.key.zip(ask).map(|(of, ask)| Asked { of, ask, frame });
        shared(ui.ctx(), |s| {
            s.slot = Some(slot);
            s.width = Some(width);
            s.ask = ask.or(s.ask);
        });
        // Exact: both are whole points.
        if ask.is_some() || (width - self.width).abs() >= 1.0 {
            ui.ctx().request_repaint();
        }
    }

    /// Play or pause, stop, rewind and loop; what a click asks.
    fn buttons(&self, ui: &mut egui::Ui) -> Option<Ask> {
        let off = &self.state.off;
        let key = |ids: &[&str]| keys_label(ui.ctx(), ids).map(|keys| format!(" ({keys})")).unwrap_or_default();
        let (glyph, name, hover) = if self.state.playing.is_some() {
            let keys = key(&["transport.play_pause", "transport.pause"]);
            (ph::PAUSE, "Pause", format!("Pauses playback at the playhead; a recording goes on{keys}"))
        } else {
            let keys = key(&["transport.play_pause", "transport.forward"]);
            (ph::PLAY, "Play", format!("Plays from the playhead at real time; a recording goes on{keys}"))
        };
        let stop = format!(
            "Stops playback and puts the playhead back where play began; a recording goes on{}",
            key(&["transport.stop"])
        );
        let rewind = "Puts the playhead at the start of the track that plays, else of the session; play goes on from there";
        let (looped, tone) = if self.state.looping {
            ("Stops the loop and pauses", Tone::Accent)
        } else {
            ("Plays the selected time range again and again", Tone::Neutral)
        };
        let looped = format!("{looped}{}", key(&["transport.loop"]));
        let controls = [
            (ActionButton::icon(glyph, name, hover), &off.play, Ask::PlayPause),
            (ActionButton::icon(ph::STOP, STOP, stop), &off.stop, Ask::Stop),
            (ActionButton::icon(ph::SKIP_BACK, REWIND, rewind), &off.rewind, Ask::Rewind),
            (ActionButton::icon(ph::REPEAT, "Loop the selection", looped).tone(tone), &off.looping, Ask::Loop),
        ];
        let mut asked = None;
        for (button, why, ask) in controls {
            let why = why.as_ref().map(|why| format!("Off: {why}"));
            if ui.add(button.disabled_because(why)).clicked() {
                asked = Some(ask);
            }
        }
        asked
    }

    /// The play speed and its menu; the speed picked.
    fn speed(&self, ui: &mut egui::Ui) -> Option<Ask> {
        let now = speed_text(self.state.playing.unwrap_or(Speed::FORWARD));
        let why = self.state.off.play.as_ref().map(|why| format!("Off: {why}"));
        let off = why.is_some();
        let hover = "The play speed in times real time, minus backward: pick one to play at it";
        let button = ui.add(ActionButton::icon(now.clone(), format!("Play speed {now}"), hover).disabled_because(why));
        if off {
            return None;
        }
        let shown = egui::Popup::menu(&button).align(egui::RectAlign::TOP_START).show(|ui| {
            let mut picked = None;
            for speed in speeds(self.state.top) {
                let current = self.state.playing == Some(speed);
                let entry = ui.selectable_label(current, speed_text(speed));
                if entry.on_hover_text("Plays at this speed from the playhead").clicked() {
                    picked = Some(Ask::Speed(speed));
                }
            }
            picked
        });
        shown.and_then(|menu| menu.inner)
    }

    /// The playhead's place in the run and the run's length, at one width while it plays.
    fn position(&self, ui: &mut egui::Ui) {
        let (text, hover) = match &self.state.position {
            Some((at, len)) => (
                format!("{at:>width$} / {len}", width = len.len()),
                "The playhead's time from the start, and the length of the session",
            ),
            None => ("\u{2013}".to_owned(), "No playhead yet: click the timeline or press Play to put it"),
        };
        ui.monospace(text).on_hover_text(hover);
    }
}

/// The speeds of the menu: forward up to `top` times real time, then backward.
fn speeds(top: u8) -> impl Iterator<Item = Speed> {
    let steps = move || SPEED_STEPS.into_iter().filter(move |&step| step < top).chain([top]);
    let forward = steps().filter_map(|step| Speed::new(i8::try_from(step).ok()?));
    let backward = steps().filter_map(|step| Speed::new(-i8::try_from(step).ok()?));
    forward.chain(backward)
}

/// `speed` as the bar writes it: "2×", "−1×".
fn speed_text(speed: Speed) -> String {
    let sign = if speed.is_reverse() { "\u{2212}" } else { "" };
    format!("{sign}{}\u{d7}", speed.magnitude())
}
