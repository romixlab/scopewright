//! The channels of the analyzer: a row for each with its tick and its condition of the trigger.

use crate::draft::{Draft, When};
use crate::fields::{Sheet, note};
use crate::refusal::Field;
use egui::{Grid, Ui};
use ve_theme::props::Checkbox;
use ve_theme::segments::{Segment, Segments};
use ve_theme::{Tip, UiExt as _};
use ww_logic_analyzer::{ChannelInfoOwned, LaCapabilitiesOwned};
use ww_si::Index;
use ww_si::units::Channel;

/// The columns of the rows: the tick, and the condition.
const COLUMNS: usize = 2;

/// Draws the rows, and under them why they cannot be captured as they are.
pub(crate) fn ui(ui: &mut Ui, sheet: &mut Sheet<'_>) {
    let can = sheet.can;
    Grid::new((sheet.link, "channels")).num_columns(COLUMNS).show(ui, |ui| {
        Tip::new("Channels")
            .text("The inputs of the analyzer. The ticked ones are captured, a row of the lane each.")
            .show(ui.muted_label("Channels"));
        let about = "What the capture waits for: all conditions have to hold on the same sample. Without one it starts at once.";
        Tip::new("Trigger").text(about).show(ui.muted_label("Trigger"));
        ui.end_row();
        for (number, info) in (0_u8..).zip(can.channels.iter()) {
            row(ui, sheet, (Index::new(number), info));
            ui.end_row();
        }
    });
    note(ui, sheet, Field::Channels);
    note(ui, sheet, Field::Trigger);
}

/// What a channel is called: by the device, else by its number.
fn name_of(channel: Index<Channel, u8>, info: &ChannelInfoOwned) -> String {
    match info.name.as_str().trim() {
        "" => format!("channel {}", channel.get()),
        name => name.to_owned(),
    }
}

fn row(ui: &mut Ui, sheet: &mut Sheet<'_>, (channel, info): (Index<Channel, u8>, &ChannelInfoOwned)) {
    let name = name_of(channel, info);
    let line = sheet.draft.line(channel);
    let mut is_ticked = line.is_ticked;
    let tick = ui.add(Checkbox::new(&mut is_ticked, name.as_str()).tooltip(about(channel, info)));
    if tick.changed() {
        sheet.draft.tick(channel, is_ticked);
    }
    let segments = When::ALL.map(|when| {
        let off = off(when, is_ticked, sheet.can);
        (
            when,
            Segment::text(label(when), waits(when)).named(format!("{name} {}", named(when))).off_because(off),
        )
    });
    let shown = Segments::new((sheet.link, "trigger", channel.get())).choice(&line.when, segments).show(ui);
    if let Some(when) = shown.picked {
        sheet.draft.wait_for(channel, when);
    }
    // the tick decides whether the condition is used
    let key = (sheet.link, "channel", channel.get());
    ve_basics::hover_link(ui, key, &tick);
    ve_basics::hover_link(ui, key, &shown.response);
}

/// What the tick of a channel says of it.
fn about(channel: Index<Channel, u8>, info: &ChannelInfoOwned) -> String {
    let mut about = format!("Channel {} of the analyzer", channel.get());
    if let Some(pin) = info.gpio_pin {
        about.push_str(&format!(", on pin {}", pin.get()));
    }
    match info.threshold {
        Some(range) => about.push_str(&format!(". Its threshold can be set from {:#} to {:#}.", range.min, range.max)),
        None => about.push_str(". Its threshold cannot be set."),
    }
    about.push_str(" A click captures it or leaves it out.");
    about
}

/// Why `when` cannot be chosen; the choice of no condition always can.
fn off(when: When, is_ticked: bool, can: &LaCapabilitiesOwned) -> Option<&'static str> {
    if when == When::Any {
        return None;
    }
    if can.trigger.max_stages.get() == 0 || can.trigger.max_conditions.get() == 0 {
        return Some("This analyzer has no trigger on the levels of its channels");
    }
    if when.is_edge() && !can.trigger.edges {
        return Some("The trigger of this analyzer sees levels, no edges: choose low or high");
    }
    (!is_ticked).then_some("The trigger sees captured channels alone: tick the channel first")
}

const fn label(when: When) -> &'static str {
    match when {
        When::Any => "Any",
        When::Low => "Low",
        When::High => "High",
        When::Rises => "Rises",
        When::Falls => "Falls",
        When::Edge => "Edge",
    }
}

/// `when` after the name of a channel, for a screen reader and a test: `CS falls`.
const fn named(when: When) -> &'static str {
    match when {
        When::Any => "is not looked at",
        When::Low => "is low",
        When::High => "is high",
        When::Rises => "rises",
        When::Falls => "falls",
        When::Edge => "changes",
    }
}

const fn waits(when: When) -> &'static str {
    match when {
        When::Any => "The trigger does not look at this channel",
        When::Low => "The trigger waits until this channel is low",
        When::High => "The trigger waits until this channel is high",
        When::Rises => "The trigger waits until this channel goes from low to high",
        When::Falls => "The trigger waits until this channel goes from high to low",
        When::Edge => "The trigger waits until this channel changes",
    }
}

/// Why the samples before the trigger cannot be set.
pub(crate) fn no_trigger(draft: &Draft) -> Option<&'static str> {
    (!draft.has_trigger()).then_some("Nothing is waited for: choose a condition of the trigger for a ticked channel first")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::draft::tests::analyzer;

    #[test]
    fn what_a_trigger_lacks_is_off_and_no_condition_never_is() {
        let mut can = analyzer();
        assert!(When::ALL.iter().all(|when| off(*when, true, &can).is_none()));
        assert!(off(When::Low, false, &can).is_some_and(|why| why.contains("tick")));
        can.trigger.edges = false;
        assert!(off(When::Rises, true, &can).is_some());
        assert!(off(When::High, true, &can).is_none());
        can.trigger.max_stages = ww_si::Count::new(0);
        assert!(off(When::High, true, &can).is_some());
        assert!(off(When::Any, false, &can).is_none());
    }

    #[test]
    fn a_channel_without_a_name_is_called_by_its_number() {
        let can = analyzer();
        let mut info = can.channels.iter().next().cloned().expect("a channel");
        assert_eq!(name_of(Index::new(0), &info), "D0");
        info.name = ww_api::prelude::MaxLen::new(" ".to_owned()).expect("a short name");
        assert_eq!(name_of(Index::new(4), &info), "channel 4");
    }
}
