//! The transport as the app's bottom bar draws it.

use super::{Ask, Asked, NO_TIMELINE, Off, State, shared};
use eventfull_timeline::active::TimelineId;
use eventfull_timeline::input::keys_label;
use eventfull_view::{EdgesOf, Speed};
use ve_theme::transport::{JumpKey, KeyText, Playhead, RecordKey, RecordLight, Transport, TransportAsk, TransportState, TransportWords};

/// What the second play button, which plays on to the end of the project, is named.
pub const THROUGH: &str = "Play to the end of the project";
/// What the button that jumps back is named.
pub const BACK: &str = "Back to a recording's start or end";
/// What the button that jumps on is named.
pub const NEXT: &str = "Forward to a recording's start or end";
/// What the stop button is named: the Record panel has a Stop too, which ends a recording.
pub const STOP: &str = "Stop playback";
/// What the record key is named while nothing records: it opens and closes the Record panel.
pub const RECORD: &str = "Record panel";
/// What the record key is named while a session records.
pub const RECORDING: &str = "Record panel: recording";
/// What the speed key is named, before its speed.
const SPEED: &str = "Play speed";

/// The most the transport is high, points: the fold's list gives it more room than the bar.
const HEIGHT_MAX_PX: f32 = 32.0;
/// Below this width of the window the transport takes its narrow form, points: the parts beside it keep their places.
const NARROW_BELOW_PX: f32 = 1200.0;
/// How much of its full width the narrow form gives up at least, points: the length of the session goes to the tooltip.
const NARROW_BY_PX: f32 = 52.0;
/// What the narrow form says with nothing recorded.
const NARROW_EMPTY: &str = "empty";
/// The speeds the menu offers each way up to the top speed, in times real time; the top speed joins them.
const SPEED_STEPS: [u8; 7] = [1, 2, 4, 8, 16, 32, 64];

/// The transport of one of the window's timelines, for the slot of the app's bottom bar.
#[derive(Debug, Clone)]
pub struct TransportBar {
    /// The timeline a click goes to; none while the window has none.
    key: Option<TimelineId>,
    state: TransportState,
    /// The most it is wide in a narrow window; none in a wide one.
    room: Option<f32>,
    width: f32,
}

impl TransportBar {
    /// The bar of the timeline `of`, `record` the app's own key at its start.
    pub(super) fn new(ctx: &egui::Context, of: Option<(TimelineId, State)>, record: RecordKey) -> Self {
        let (key, state) = of.map_or_else(|| (None, State::off(NO_TIMELINE)), |(key, state)| (Some(key), state));
        let state = shown(ctx, &state, record);
        let painter = ctx.layer_painter(egui::LayerId::background());
        let full = widget(&state, None).width(&painter);
        let room = (ctx.content_rect().width() < NARROW_BELOW_PX).then_some(full - NARROW_BY_PX);
        let width = room.map_or(full, |_| widget(&state, room).width(&painter));
        Self { key, state, room, width }
    }

    /// The slot's width, points.
    pub const fn width(&self) -> f32 {
        self.width
    }

    /// Draws the transport into `ui`, the slot, as high as it; whether the record key was pressed. Any other click
    /// goes to the timeline.
    pub fn ui(&self, ui: &mut egui::Ui) -> bool {
        let slot = ui.max_rect();
        let out = widget(&self.state, self.room).height(slot.height().min(HEIGHT_MAX_PX)).show(ui);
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
        TransportAsk::Stop => Some(Ask::Stop),
        TransportAsk::Stretch => Some(Ask::Stretch),
        TransportAsk::Through => Some(Ask::Through),
        TransportAsk::Pause => Some(Ask::Pause),
        TransportAsk::Rewind => Some(Ask::Rewind),
        TransportAsk::Loop => Some(Ask::Loop),
        TransportAsk::Speed(times) => Speed::new(times).map(Ask::Speed),
        other => jump(other),
    }
}

/// The jump a click on the widget asks for; none where it asks for something else.
fn jump(ask: TransportAsk) -> Option<Ask> {
    let (later, of) = match ask {
        TransportAsk::Back => (false, EdgesOf::Together),
        TransportAsk::Next => (true, EdgesOf::Together),
        TransportAsk::BackFine => (false, EdgesOf::AnyLane),
        TransportAsk::NextFine => (true, EdgesOf::AnyLane),
        _ => return None,
    };
    Some(Ask::Jump { later, of })
}

/// The widget showing `state`, in its narrow form where it has a `room`.
fn widget(state: &TransportState, room: Option<f32>) -> Transport<'_> {
    let record = match state.record.as_ref().map(|key| key.light) {
        Some(RecordLight::Recording | RecordLight::Elsewhere) => RECORDING,
        Some(RecordLight::Idle) | None => RECORD,
    };
    let words = TransportWords::default();
    let empty = room.map_or(words.empty, |_| NARROW_EMPTY.to_owned());
    let transport = Transport::new("scopewright-transport", state).room(room.unwrap_or(f32::INFINITY));
    transport.words(TransportWords {
        empty,
        record: record.to_owned(),
        stop: STOP.to_owned(),
        through: THROUGH.to_owned(),
        back: BACK.to_owned(),
        next: NEXT.to_owned(),
        speed: SPEED.to_owned(),
        ..TransportWords::default()
    })
}

/// `state` in the widget's terms, `record` at its start, the keys' tooltips with the keyboard's.
fn shown(ctx: &egui::Context, state: &State, record: RecordKey) -> TransportState {
    let key = |ids: &[&str]| keys_label(ctx, ids).map(|keys| format!(" ({keys})")).unwrap_or_default();
    let off = |why: &Option<String>| why.as_ref().map(|why| format!("Off: {why}"));
    let (play, through) = play_tips(state, key);
    let stop = format!(
        "Stops playback and puts the playhead back where play began; a recording goes on{}",
        key(&["transport.stop"])
    );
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
    let (back, next) = jump_keys(ctx, &state.off);
    TransportState {
        record: Some(record),
        playing: state.playing.is_some(),
        play: KeyText::new(play).off_because(off(&state.off.play)),
        stop: KeyText::new(stop).off_because(off(&state.off.stop)),
        through: state.through,
        through_key: KeyText::new(through).off_because(off(&state.off.through)),
        back,
        next,
        looping: state.looping,
        loop_key: KeyText::new(format!("{looped}{}", key(&["transport.loop"]))).off_because(off(&state.off.looping)),
        speed: state.playing.unwrap_or(Speed::FORWARD).times(),
        speeds: speeds(state.top).map(Speed::times).collect(),
        speed_key: KeyText::new(speed).off_because(off(&state.off.through)),
        playhead: state.place.map(|place| Playhead {
            at_s: place.at.get(),
            length_s: place.length.get(),
            live: state.live,
            loop_range_s: place.looped.map(|(start, end)| (start.get(), end.get())),
        }),
        display_tip: display_tip.to_owned(),
    }
}

/// The jumps back and on in words: what a click does, one with Shift, and on the jump back one with Ctrl.
fn jump_keys(ctx: &egui::Context, off: &Off) -> (JumpKey, JumpKey) {
    let does = |tip: &str, id: &str, why: &Option<String>| {
        let key = keys_label(ctx, &[id]).unwrap_or_default();
        KeyText::new(tip).key(key).off_because(why.clone())
    };
    let on_lane = "to the nearest start or end on any one lane";
    let back = JumpKey::new(
        does("back to where recording starts or ends on all lanes", "transport.previous_edge", &off.back),
        does(on_lane, "transport.previous_lane_edge", &off.back_lane),
    );
    let next = JumpKey::new(
        does("on to where recording starts or ends on all lanes", "transport.next_edge", &off.next),
        does(on_lane, "transport.next_lane_edge", &off.next_lane),
    );
    let rewind = KeyText::new("to the session's start").off_because(off.rewind.clone());
    (back.command(rewind), next)
}

/// What a click on each of the two play buttons does in `state`, with the keys `key` writes for it.
fn play_tips(state: &State, key: impl Fn(&[&str]) -> String) -> (String, String) {
    let pauses = "Pauses playback at the playhead; a recording in progress goes on";
    let play = if state.playing.is_some() {
        format!("{pauses}{}", key(&["transport.play_stretch", "transport.pause"]))
    } else {
        let does = "Plays the recording under the playhead, or the next one, and pauses at the end of the recording. It goes by the lanes selected, else by all shown";
        format!("{does}{}", key(&["transport.play_stretch"]))
    };
    let through = if state.through {
        format!("{pauses}{}", key(&["transport.play_pause", "transport.pause"]))
    } else {
        // the forward key does the same only from a pause
        let forward = state.playing.is_none().then_some("transport.forward");
        let ids: Vec<&str> = ["transport.play_pause"].into_iter().chain(forward).collect();
        format!("Plays on through the gaps to the end of the project{}", key(&ids))
    };
    (play, through)
}

/// The speeds of the menu: forward up to `top` times real time, then backward.
fn speeds(top: u8) -> impl Iterator<Item = Speed> {
    let steps = move || SPEED_STEPS.into_iter().filter(move |&step| step < top).chain([top]);
    let forward = steps().filter_map(|step| Speed::new(i8::try_from(step).ok()?));
    let backward = steps().filter_map(|step| Speed::new(-i8::try_from(step).ok()?));
    forward.chain(backward)
}
