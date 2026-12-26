//! The lanes a chart reads: the choice of one for a tile that has none, and the line of what is read.

use crate::reader::Reader;
use crate::{span_words, tip};
use sw_api_types::{TrackId, TrackRef};
use sw_capture::Captures;
use sw_chart_tracks::{Spec, lanes_of};

/// Lanes offered at once; the rest is under a fold.
const OFFERED: usize = 12;

/// Offers the lanes that have a chart; the one chosen.
pub(crate) fn ui(ui: &mut egui::Ui, captures: &Captures) -> Option<TrackRef> {
    let lanes = lanes_of(captures.store());
    if lanes.is_empty() {
        ve_theme::props::hint(
            ui,
            "No lane of this project has a chart yet. Record or open messages: I2C, CAN, USB PD, or a UART's decoded lines.",
        );
        return None;
    }
    ve_theme::props::hint(ui, "Choose the lane to chart. The menu of a lane opens one too: Analyse, Charts.");
    let mut chosen = None;
    let mut offer = |ui: &mut egui::Ui, lanes: &[TrackRef]| {
        for lane in lanes {
            let name = name_of(captures, lane.track);
            if tip(
                &name,
                "Draws the first chart that this lane has; the toolbar then offers the others.",
                ui.button(&name),
            )
            .clicked()
            {
                chosen = Some(*lane);
            }
        }
    };
    let (shown, rest) = lanes.split_at(lanes.len().min(OFFERED));
    offer(ui, shown);
    if !rest.is_empty() {
        ve_basics::fold_rest(ui, "chart-lanes", format!("{} more lanes with a chart", rest.len()), |ui| offer(ui, rest));
    }
    chosen
}

/// The line under the toolbar: the lanes, the span, how much was read, and whether more comes.
pub(crate) fn heading(ui: &mut egui::Ui, captures: &Captures, (spec, reader): (&Spec, &Reader)) {
    let names: Vec<String> = spec.from.iter().map(|from| name_of(captures, from.track.track)).collect();
    let lanes = match names.as_slice() {
        [name] => name.clone(),
        names => format!("{} lanes", names.len()),
    };
    let span = spec.span.map_or_else(|| "all of it".to_owned(), span_words);
    let live = if reader.is_live() { " · recording" } else { "" };
    let read = if reader.figure().is_some() || reader.is_computing() {
        let what = if reader.figure().is_some_and(|figure| figure.is_of_samples) {
            "samples"
        } else {
            "items"
        };
        format!(" · {} {what} read", reader.read())
    } else {
        String::new()
    };
    let text = format!("{lanes} · {span}{read}{live}");
    let about = format!(
        "What the chart reads: {}. Then the span of session time, and the items or samples read so far. A chart reads lanes of one recording, on one \
         clock. While it records, the chart goes on by itself.",
        names.join(", ")
    );
    ui.horizontal(|ui| {
        ui.add_space(ve_theme::Tokens::of_ui(ui).space.s);
        tip("Reads", &about, ve_theme::props::hint(ui, text));
    });
}

/// The name on the head of the lane of `track`, else its number.
pub(crate) fn name_of(captures: &Captures, track: TrackId) -> String {
    captures.lane_name(track).unwrap_or_else(|| format!("track {:#x}", track.0))
}
