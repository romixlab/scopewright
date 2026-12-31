//! The transfers of the bus, newest first, what went out beside what came in.

use crate::lane::{Lane, TRANSFERS_MAX};
use egui::{Align, Label, Layout, RichText, ScrollArea, TextStyle, Ui, vec2};
use sw_api::sw_api_types::SessionTime;
use sw_api::sw_items::spi::{SpiOrigin, SpiOutcomeOwned, SpiPart, SpiTransferOwned};
use sw_panels::clock;
use ve_theme::{Tip, Tone, UiExt as _, props};

/// Width of the time, in points: "-00:00:01.250" fits.
const TIME_WIDTH: f32 = 104.0;
/// Width of where a transfer comes from, in points.
const ORIGIN_WIDTH: f32 = 64.0;
/// Width of how it ended, in points.
const END_WIDTH: f32 = 150.0;
/// The least width of a side, in points.
const SIDE_WIDTH_MIN: f32 = 80.0;

/// The texts of a row, by column.
struct Row {
    time: String,
    origin: &'static str,
    out: String,
    back: String,
    end: String,
}

impl Row {
    fn of(transfer: &SpiTransferOwned) -> Self {
        Self {
            time: clock::text(SessionTime::new(transfer.start)),
            origin: origin(transfer.origin),
            out: transfer.side_text(|word| word.mosi),
            back: transfer.side_text(|word| word.miso),
            end: end(transfer),
        }
    }
}

const fn origin(of: SpiOrigin) -> &'static str {
    match of {
        SpiOrigin::Lines => "decoded",
        SpiOrigin::Monitor => "watched",
        SpiOrigin::Sent => "sent",
        SpiOrigin::Unknown(_) => "unknown",
    }
}

/// What is to be said of a transfer that is not whole or did not end well; empty for one that did.
fn end(transfer: &SpiTransferOwned) -> String {
    let part = match transfer.part {
        SpiPart::Whole => None,
        SpiPart::First => Some("its begin"),
        SpiPart::Middle => Some("goes on"),
        SpiPart::Last => Some("its end"),
        SpiPart::Unknown(_) => Some("a part of it"),
    };
    let outcome = (transfer.outcome != SpiOutcomeOwned::Done).then(|| transfer.outcome.said());
    let said: Vec<String> = part.map(str::to_owned).into_iter().chain(outcome).collect();
    said.join(", ")
}

/// Draws the transfers of `lane` over the room that is left; `trouble` says why the last look at them failed.
pub(crate) fn ui(ui: &mut Ui, lane: Option<&Lane>, trouble: Option<&str>) {
    if let Some(why) = trouble {
        props::notice(ui, Tone::Crit, format!("The transfers cannot be read: {why}"));
    }
    let Some(lane) = lane else {
        if trouble.is_none() {
            ui.muted_label("Reading the transfers\u{2026}");
        }
        return;
    };
    if lane.unread.get() > 0 {
        let text = format!("{} transfers of this bus are of a later version and do not read.", lane.unread.get());
        props::notice(ui, Tone::Warn, text);
    }
    if lane.transfers.is_empty() {
        ui.muted_label("No transfer yet. Send one above, or watch the bus.");
        return;
    }
    if lane.is_cut {
        ui.muted_label(format!("The newest {} transfers; the older ones are on the timeline.", TRANSFERS_MAX.get()));
    }
    head(ui);
    let height = ui.text_style_height(&TextStyle::Monospace);
    let area = ScrollArea::vertical().id_salt("spi.transfers").auto_shrink([false, false]);
    area.show_rows(ui, height, lane.transfers.len(), |ui, range| {
        for transfer in lane.transfers.iter().rev().skip(range.start).take(range.len()) {
            row(ui, height, &Row::of(transfer));
        }
    });
}

fn head(ui: &mut Ui) {
    let height = ui.text_style_height(&TextStyle::Body);
    let side = side_width(ui);
    ui.horizontal(|ui| {
        let columns = [
            (TIME_WIDTH, "Time", "When the transfer began, from the session's start"),
            (ORIGIN_WIDTH, "From", "Sent by this app, or watched: seen by the device's monitor"),
            (side, "Out", "What the controller sent (MOSI), a word at a time in hex"),
            (side, "In", "What the chip sent meanwhile (MISO), a word at a time in hex"),
            (
                END_WIDTH,
                "Ended",
                "How a transfer ended that is cut, failed or in parts; empty for one that is whole",
            ),
        ];
        for (width, title, about) in columns {
            let text = Label::new(RichText::new(title).strong());
            let shown = cell(ui, (width, height), text);
            Tip::new(title).text(about).show(shown);
        }
    });
}

fn row(ui: &mut Ui, height: f32, row: &Row) {
    let side = side_width(ui);
    ui.horizontal(|ui| {
        cell(ui, (TIME_WIDTH, height), Label::new(RichText::new(&row.time).monospace()));
        cell(ui, (ORIGIN_WIDTH, height), Label::new(row.origin));
        for (title, text) in [("Out", &row.out), ("In", &row.back)] {
            let shown = cell(ui, (side, height), Label::new(RichText::new(text).monospace()));
            if !text.is_empty() {
                // a long transfer is cut in its cell
                Tip::new(title).text(RichText::new(text).monospace()).show(shown);
            }
        }
        let ended = cell(ui, (END_WIDTH, height), Label::new(&row.end));
        if !row.end.is_empty() {
            Tip::new("Ended").text(row.end.as_str()).show(ended);
        }
    });
}

/// `label` in a cell of `width` and `height`, cut where it is longer.
fn cell(ui: &mut Ui, (width, height): (f32, f32), label: Label) -> egui::Response {
    let layout = Layout::left_to_right(Align::Center);
    let cell = ui.allocate_ui_with_layout(vec2(width, height), layout, |ui| {
        ui.set_min_width(width);
        ui.add(label.truncate())
    });
    cell.inner
}

/// The width of a side: the two share what the other columns leave.
fn side_width(ui: &Ui) -> f32 {
    let gaps = 4.0 * ui.spacing().item_spacing.x;
    let left = ui.available_width() - TIME_WIDTH - ORIGIN_WIDTH - END_WIDTH - gaps;
    (left / 2.0).max(SIDE_WIDTH_MIN)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_api::sw_items::spi::SpiWord;
    use ww_api::prelude::MaxLen;
    use ww_si::{Count, Nanos};

    fn transfer(origin: SpiOrigin, part: SpiPart, outcome: SpiOutcomeOwned) -> SpiTransferOwned {
        let words = SpiWord::of_bytes(Count::new(8), &[0x9F, 0], &[0xFF, 0xEF]).expect("whole");
        SpiTransferOwned {
            start: Nanos::new(1_250_000_000),
            end: Nanos::new(1_250_010_000),
            word: Count::new(8),
            origin,
            part,
            outcome,
            words: MaxLen::new(words).expect("few"),
        }
    }

    #[test]
    fn a_row_tells_the_sides_apart_and_an_end_that_is_not_well() {
        let row = Row::of(&transfer(SpiOrigin::Sent, SpiPart::Whole, SpiOutcomeOwned::Done));
        assert_eq!((row.time.as_str(), row.origin), ("00:00:01.250", "sent"));
        assert_eq!((row.out.as_str(), row.back.as_str(), row.end.as_str()), ("9F 00", "FF EF", ""));
        let row = Row::of(&transfer(SpiOrigin::Monitor, SpiPart::First, SpiOutcomeOwned::Cut));
        assert_eq!((row.origin, row.end.as_str()), ("watched", "its begin, cut by the device"));
    }
}
