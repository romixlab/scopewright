//! How a source's next recording is laid out on tracks (TL-296), wherever a source is set up: its channels each on or
//! off, on one track or a track each, and whether it goes on the last recording's tracks or new ones.

use egui::Ui;
use sw_api::sw_session_api::{SourceTakesOwned, TAKE_CHANNELS_OFF_MAX, TakeLayoutOwned, TakeOnto, TakeSpread};
use ve_theme::UiExt as _;
use ve_theme::props::{Segmented, ToggleChip};
use ww_api::prelude::MaxLen;
use ww_si::Count;
use ww_si::exact_units::Index;
use ww_si::units::Channel;

/// The segment that puts every channel on one track.
pub const ONE_TRACK: &str = "One track";
/// The segment that gives each channel a track.
pub const TRACK_EACH: &str = "A track each";
/// The segment that goes on the last recording's tracks.
pub const SAME_TRACKS: &str = "Same tracks";
/// The segment that begins new tracks.
pub const NEW_TRACKS: &str = "New tracks";

/// The heading over the rows.
pub const TRACKS: &str = "Tracks";

/// Width of the rows' names, in points: that of the audio input panel's own.
const NAME_WIDTH: f32 = 92.0;

/// Draws how the next recording of a source is laid out, `takes`, under a heading of its own; the layout a click asks
/// for. With `why` nothing changes, and each control says it. Every place a source is set up draws this one.
pub fn take_layout(ui: &mut Ui, takes: &SourceTakesOwned, why: Option<&str>) -> Option<TakeLayoutOwned> {
    let mut layout = takes.layout.clone();
    ui.strong(TRACKS)
        .on_hover_text("Which channels the next recording of this source keeps, and the tracks they go onto");
    row(ui, "Channels", "Which channels of the source are recorded, counted from 1", |ui| {
        channels(ui, takes.channels, &mut layout, why);
    });
    row(ui, "Onto", "Whether the channels recorded share a track or get one each", |ui| {
        spread(ui, takes.channels, &mut layout.spread, why);
    });
    row(ui, "Next take", "Which tracks the next recording of this source goes onto", |ui| {
        onto(ui, &mut layout.onto, why);
    });
    (layout != takes.layout).then_some(layout)
}

/// A row: `name`, muted, in a column of its own, `about` its tooltip, then what `value` draws.
fn row(ui: &mut Ui, name: &str, about: &str, value: impl FnOnce(&mut Ui)) {
    ui.horizontal_top(|ui| {
        let size = egui::vec2(NAME_WIDTH, ui.spacing().interact_size.y);
        let left = egui::Layout::left_to_right(egui::Align::Center);
        ui.allocate_ui_with_layout(size, left, |ui| {
            ui.set_min_width(NAME_WIDTH);
            ui.muted_label(name).on_hover_text(about);
        });
        ui.horizontal_wrapped(value);
    });
}

/// The layout in a few words: `ch 1 2 · one track`.
pub fn take_layout_summary(takes: &SourceTakesOwned) -> String {
    let tracks = match takes.layout.spread {
        TakeSpread::Apart => "a track each",
        TakeSpread::Together | TakeSpread::Unknown(_) => "one track",
    };
    let count = takes.channels.map_or(0, |count| count.get());
    let on: Vec<String> = (0..count)
        .filter(|channel| !is_off(&takes.layout, *channel))
        .map(|channel| number(channel).to_string())
        .collect();
    if on.is_empty() {
        tracks.to_owned()
    } else {
        format!("ch {} · {tracks}", on.join(" "))
    }
}

/// A chip per channel, on while it is recorded.
fn channels(ui: &mut Ui, count: Option<Count<Channel, u16>>, layout: &mut TakeLayoutOwned, why: Option<&str>) {
    let Some(count) = count else {
        ui.muted_label("set a format first")
            .on_hover_text("How many channels the source has comes with its sample format: Devices > the source's page > Format");
        return;
    };
    let on_now = (0..count.get()).filter(|channel| !is_off(layout, *channel)).count();
    for channel in 0..count.get() {
        let mut on = !is_off(layout, channel);
        let number = number(channel);
        let why = why.or(if on && on_now == 1 {
            Some("The only channel on: a recording needs one")
        } else if on && layout.off.len() >= TAKE_CHANNELS_OFF_MAX {
            Some("As many channels are off as a layout holds")
        } else {
            None
        });
        let tooltip = if on {
            format!("Channel {number} is recorded: click to leave it out. The source still sends it")
        } else {
            format!("Channel {number} is left out: click to record it")
        };
        let chip = ToggleChip::new(&mut on, number.to_string()).tooltip(tooltip).disabled_because(why);
        if ui.add(chip).changed() {
            turn(layout, channel, on);
        }
    }
}

/// Whether one track holds every channel or each has its own.
fn spread(ui: &mut Ui, count: Option<Count<Channel, u16>>, spread: &mut TakeSpread, why: Option<&str>) {
    let alone = count.is_some_and(|count| count.get() == 1);
    let why = why.or(alone.then_some("The source has one channel, so it takes one track"));
    Segmented::new(spread)
        .item_if(TakeSpread::Together, ONE_TRACK, "One track holds every channel recorded", why)
        .item_if(TakeSpread::Apart, TRACK_EACH, "Each channel recorded gets a track of its own", why)
        .show(ui);
}

/// Whether the next recording goes on the last one's tracks.
fn onto(ui: &mut Ui, onto: &mut TakeOnto, why: Option<&str>) {
    let same = "The next recording goes on the last one's tracks; the time between shows as not recorded";
    Segmented::new(onto)
        .item_if(TakeOnto::Last, SAME_TRACKS, same, why)
        .item_if(TakeOnto::New, NEW_TRACKS, "Each recording gets tracks of its own, below the last one's", why)
        .show(ui);
}

/// The number a person knows `channel`, counted from 0, by.
fn number(channel: u16) -> u32 {
    u32::from(channel).saturating_add(1)
}

/// Whether `layout` leaves out `channel`, counted from 0.
fn is_off(layout: &TakeLayoutOwned, channel: u16) -> bool {
    layout.off.iter().any(|off| off.get() == channel)
}

/// Turns `channel`, counted from 0, `on` or off in `layout`; one past the most a layout leaves out stays on.
fn turn(layout: &mut TakeLayoutOwned, channel: u16, on: bool) {
    let mut off: Vec<Index<Channel, u16>> = layout.off.iter().copied().filter(|off| off.get() != channel).collect();
    if !on {
        off.push(Index::new(channel));
        off.sort_by_key(|off| off.get());
    }
    if let Ok(off) = MaxLen::new(off) {
        layout.off = off;
    }
}
