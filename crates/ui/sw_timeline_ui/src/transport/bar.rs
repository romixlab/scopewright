//! The transport as the app's bottom bar draws it.

use super::{Ask, Asked, NO_TIMELINE, State, shared};
use eventfull_timeline::active::TimelineId;
use eventfull_timeline::input::keys_label;
use eventfull_view::Speed;
use ve_theme::transport::{KeyText, Playhead, RecordKey, RecordLight, Transport, TransportAsk, TransportState, TransportWords};

/// What the rewind button is named.
pub const REWIND: &str = "Rewind";
/// What the stop button is named: Sources has a Stop too, which ends a recording.
pub const STOP: &str = "Stop playback";
/// What the record key is named while nothing records: it opens and closes the Sources tool.
pub const RECORD: &str = "Record: Sources";
/// What the record key is named while a session records.
pub const RECORDING: &str = "Recording: Sources";
/// What the speed key is named, before its speed.
const SPEED: &str = "Play speed";

/// The most the transport is high, points: the fold's list gives it more room than the bar.
const HEIGHT_MAX_PX: f32 = 32.0;
/// The speeds the menu offers each way up to the top speed, in times real time; the top speed joins them.
const SPEED_STEPS: [u8; 7] = [1, 2, 4, 8, 16, 32, 64];

/// The transport of one of the window's timelines, for the slot of the app's bottom bar.
#[derive(Debug, Clone)]
pub struct TransportBar {
    /// The timeline a click goes to; none while the window has none.
    key: Option<TimelineId>,
    state: TransportState,
    width: f32,
}

impl TransportBar {
    /// The bar of the timeline `of`, `record` the app's own key at its start.
    pub(super) fn new(ctx: &egui::Context, of: Option<(TimelineId, State)>, record: RecordKey) -> Self {
        let (key, state) = of.map_or_else(|| (None, State::off(NO_TIMELINE)), |(key, state)| (Some(key), state));
        let state = shown(ctx, &state, record);
        let width = widget(&state).width(&ctx.layer_painter(egui::LayerId::background()));
        Self { key, state, width }
    }

    /// The slot's width, points.
    pub const fn width(&self) -> f32 {
        self.width
    }

    /// Draws the transport into `ui`, the slot, as high as it; whether the record key was pressed. Any other click
    /// goes to the timeline.
    pub fn ui(&self, ui: &mut egui::Ui) -> bool {
        let slot = ui.max_rect();
        let out = widget(&self.state).height(slot.height().min(HEIGHT_MAX_PX)).show(ui);
        let frame = ui.ctx().cumulative_frame_nr();
        let asked = self.key.zip(out.ask.and_then(ask)).map(|(of, ask)| Asked { of, ask, frame });
        shared(ui.ctx(), |s| {
            s.slot = Some(slot);
            s.ask = asked.or(s.ask);
        });
        if asked.is_some() {
            ui.ctx().request_repaint();
        }
        out.ask == Some(TransportAsk::Record)
    }
}

/// What a click on the widget asks of the timeline; none for the record key, which is the app's.
fn ask(ask: TransportAsk) -> Option<Ask> {
    match ask {
        TransportAsk::Record => None,
        TransportAsk::PlayPause => Some(Ask::PlayPause),
        TransportAsk::Stop => Some(Ask::Stop),
        TransportAsk::Rewind => Some(Ask::Rewind),
        TransportAsk::Loop => Some(Ask::Loop),
        TransportAsk::Speed(times) => Speed::new(times).map(Ask::Speed),
    }
}

/// The widget showing `state`.
fn widget(state: &TransportState) -> Transport<'_> {
    let record = match state.record.as_ref().map(|key| key.light) {
        Some(RecordLight::Recording | RecordLight::Elsewhere) => RECORDING,
        Some(RecordLight::Idle) | None => RECORD,
    };
    Transport::new("scopewright-transport", state).words(TransportWords {
        record: record.to_owned(),
        stop: STOP.to_owned(),
        rewind: REWIND.to_owned(),
        speed: SPEED.to_owned(),
        ..TransportWords::default()
    })
}

/// `state` in the widget's terms, `record` at its start, the keys' tooltips with the keyboard's.
fn shown(ctx: &egui::Context, state: &State, record: RecordKey) -> TransportState {
    let key = |ids: &[&str]| keys_label(ctx, ids).map(|keys| format!(" ({keys})")).unwrap_or_default();
    let off = |why: &Option<String>| why.as_ref().map(|why| format!("Off: {why}"));
    let play = if state.playing.is_some() {
        let keys = key(&["transport.play_pause", "transport.pause"]);
        format!("Pauses playback at the playhead; a recording goes on{keys}")
    } else {
        let keys = key(&["transport.play_pause", "transport.forward"]);
        format!("Plays from the playhead at real time; a recording goes on{keys}")
    };
    let stop = format!(
        "Stops playback and puts the playhead back where play began; a recording goes on{}",
        key(&["transport.stop"])
    );
    let rewind = "Puts the playhead at the start of the track that plays, else of the session; play goes on from there";
    let looped = if state.looping {
        "Stops the loop and pauses"
    } else {
        "Plays the selected time range again and again"
    };
    let speed = "The play speed in times real time, minus backward: pick one to play at it";
    let display_tip = match (&state.place, state.live) {
        (Some(_), true) => "The recording's length: the timeline follows it",
        (Some(_), false) => "The playhead's time from the start, and the length of the session",
        (None, _) => "No playhead yet: click the timeline or press Play to put it",
    };
    TransportState {
        record: Some(record),
        playing: state.playing.is_some(),
        play: KeyText::new(play).off_because(off(&state.off.play)),
        stop: KeyText::new(stop).off_because(off(&state.off.stop)),
        rewind: KeyText::new(rewind).off_because(off(&state.off.rewind)),
        looping: state.looping,
        loop_key: KeyText::new(format!("{looped}{}", key(&["transport.loop"]))).off_because(off(&state.off.looping)),
        speed: state.playing.unwrap_or(Speed::FORWARD).times(),
        speeds: speeds(state.top).map(Speed::times).collect(),
        speed_key: KeyText::new(speed).off_because(off(&state.off.play)),
        playhead: state.place.map(|place| Playhead {
            at_s: place.at.get(),
            length_s: place.length.get(),
            live: state.live,
            loop_range_s: place.looped.map(|(start, end)| (start.get(), end.get())),
        }),
        display_tip: display_tip.to_owned(),
    }
}

/// The speeds of the menu: forward up to `top` times real time, then backward.
fn speeds(top: u8) -> impl Iterator<Item = Speed> {
    let steps = move || SPEED_STEPS.into_iter().filter(move |&step| step < top).chain([top]);
    let forward = steps().filter_map(|step| Speed::new(i8::try_from(step).ok()?));
    let backward = steps().filter_map(|step| Speed::new(-i8::try_from(step).ok()?));
    forward.chain(backward)
}
