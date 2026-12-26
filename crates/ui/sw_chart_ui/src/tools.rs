//! The toolbar of a chart tile: the kind of chart, its settings, the link, the span, and the computation.

use crate::reader::Reader;
use crate::{network_tools, radio_tools, timing_tools, tip};
use sw_api_types::TrackRef;
use sw_chart_tracks::{ChartKind, ChartOffer, Spec};
use ve_theme::segments::{self, Segment, Segments};
use ve_theme::{Tip, Tokens};

/// Height of the toolbar's rows, points.
const TOOLBAR_PX: f32 = 24.0;
/// The limit an answer gets when it is switched on, in seconds.
const LIMIT: f64 = 0.01;
/// The window of a load when it is switched on, in seconds.
const WINDOW: f64 = 0.1;
/// What a time in the settings may be, in seconds.
const LENGTHS: core::ops::RangeInclusive<f64> = 1e-10..=3_600.0;
/// How much of itself a time changes by a point of a drag.
pub(crate) const DRAG: f64 = 0.01;
/// Times written in thousandths and in millionths of a second: how many a second has, and what follows the number.
const MILLI: (f64, &str) = (1e3, " ms");
pub(crate) const MICRO: (f64, &str) = (1e6, " \u{b5}s");
/// Parts of such a time that are written at most.
const PARTS: f64 = 1e4;

/// What was chosen in the toolbar.
pub(crate) enum Chosen {
    /// Another chart, or another setting of it.
    Show(Box<Spec>),
    /// The computation stops.
    Stop,
    /// It goes on.
    Again,
    /// The file is read again.
    Anew,
    /// The person picks another file.
    File,
}

/// A segment of the toolbar.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Tool {
    Kind,
    Settings,
    Linked,
    All,
    Stop,
    Compute,
    Anew,
    File,
}

/// What the lanes of the project offer, looked up when a menu is open.
pub(crate) struct Lanes<'l> {
    /// The charts of the first lane.
    pub(crate) offers: &'l dyn Fn() -> Vec<ChartOffer>,
    /// The lanes that can be the clock line of an eye, with their names.
    pub(crate) clocks: &'l dyn Fn() -> Vec<(TrackRef, String)>,
}

/// The toolbar of the chart of `spec`; `file_off` says why no other file can be asked for now. What was chosen.
pub(crate) fn ui(ui: &mut egui::Ui, (spec, reader, file_off): (&Spec, &Reader, Option<&'static str>), lanes: &Lanes<'_>) -> Option<Chosen> {
    let tokens = Tokens::of_ui(ui);
    let foot = egui::Stroke::new(tokens.stroke.thin, tokens.colors.line);
    let mut wanted = spec.clone();
    let mut chosen = None;
    segments::strip(ui, TOOLBAR_PX, (tokens.colors.surface, foot), |ui| {
        let out = tools(spec, reader, file_off).show(ui);
        chosen = out.picked.and_then(|tool| picked(tool, &mut wanted));
        if let Some(button) = out.segment(&Tool::Kind) {
            egui::Popup::menu(button).show(|ui| kinds(ui, &mut wanted, &(lanes.offers)()));
        }
        if let Some(button) = out.segment(&Tool::Settings) {
            let popup = egui::Popup::menu(button).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
            popup.show(|ui| settings(ui, &mut wanted, (reader, lanes)));
        }
        if reader.is_computing() {
            ui.add_space(tokens.space.s);
            let spinner = ui.add(egui::Spinner::new().size(TOOLBAR_PX - tokens.space.s));
            tip(
                "Computing",
                "Reading the lane and computing the chart. The one shown stays until it is there.",
                spinner,
            );
        }
    });
    if wanted == *spec {
        chosen
    } else {
        Some(Chosen::Show(Box::new(wanted)))
    }
}

/// What a click on `tool` chooses, or changes in `wanted`.
fn picked(tool: Tool, wanted: &mut Spec) -> Option<Chosen> {
    match tool {
        Tool::Linked => wanted.linked = !wanted.linked,
        Tool::All => wanted.span = None,
        Tool::Stop => return Some(Chosen::Stop),
        Tool::Compute => return Some(Chosen::Again),
        Tool::Anew => return Some(Chosen::Anew),
        Tool::File => return Some(Chosen::File),
        Tool::Kind | Tool::Settings => {}
    }
    None
}

/// The toolbar's segments as `spec` and `reader` stand.
fn tools(spec: &Spec, reader: &Reader, file_off: Option<&'static str>) -> Segments<Tool> {
    let kind = Segment::text(spec.kind.title(), spec.kind.about());
    let settings = Segment::text("Settings", "The settings of this kind of chart. They are saved with the tile.");
    let linked = Segment::text(
        "Linked",
        "On: a span selected on the timeline is the span of the chart, a click on a mark selects its items there, and the marks of \
         selected items are ringed. Off: the chart stays as it is and changes nothing on the timeline.",
    );
    if spec.kind.is_of_file() {
        let linked = linked.off_because(Some("A chart of a file has no time, so nothing on the timeline belongs to it."));
        let anew = Segment::text("Read again", "Reads the file again, for one that was written since.");
        let anew = anew.off_because(reader.is_computing().then_some("The file is being read."));
        let file = Segment::text("Other file\u{2026}", "Draws this kind of chart of another Touchstone file.").off_because(file_off);
        return Segments::new("chart.tools")
            .menus([(Tool::Kind, kind), (Tool::Settings, settings)])
            .toggles([(Tool::Linked, linked, false)])
            .actions([(Tool::Anew, anew), (Tool::File, file)])
            .in_bar(TOOLBAR_PX);
    }
    let all = Segment::text("Whole recording", "Reads all of the recording again, not only the span selected last.");
    let whole = spec.span.is_none().then_some("The chart reads the whole recording already.");
    let (tool, run) = if reader.is_stopped() && !reader.is_computing() {
        (Tool::Compute, Segment::text("Compute", "Goes on reading where it was stopped."))
    } else {
        let stop = Segment::text("Stop", "Stops the computation. What was read is kept.");
        (Tool::Stop, stop.off_because((!reader.is_computing()).then_some("Nothing is being computed.")))
    };
    Segments::new("chart.tools")
        .menus([(Tool::Kind, kind), (Tool::Settings, settings)])
        .toggles([(Tool::Linked, linked, spec.linked)])
        .actions([(Tool::All, all.off_because(whole)), (tool, run)])
        .in_bar(TOOLBAR_PX)
}

/// Every kind of chart, those the lane or the file lacks off with the reason.
fn kinds(ui: &mut egui::Ui, wanted: &mut Spec, offers: &[ChartOffer]) {
    for kind in ChartKind::ALL {
        let off = if wanted.kind.is_of_file() {
            (!kind.is_of_file())
                .then_some("This chart reads a lane, and this tile a file. Open one from the menu of a lane: Analyse, Charts.")
        } else {
            offers.iter().find(|offer| offer.kind == kind).and_then(|offer| offer.off)
        };
        let is_shown = wanted.kind == kind;
        let option = ui.add_enabled(off.is_none(), egui::Button::selectable(is_shown, kind.title()));
        if option.clicked() {
            wanted.kind = kind;
            wanted.from.truncate(kind.tracks_max());
            if kind == ChartKind::Smith {
                // only reflections go on a Smith chart
                wanted.settings.network.parameters.retain(|[to, from]| to == from);
            }
        }
        let _shown = Tip::new(kind.title()).text(kind.about()).off_because(off).show(option);
    }
}

/// The settings of the kind of `wanted`.
fn settings(ui: &mut egui::Ui, wanted: &mut Spec, (reader, lanes): (&Reader, &Lanes<'_>)) {
    let kind = wanted.kind;
    if kind.is_of_timing() {
        timing_tools::ui(ui, wanted, (reader.figure(), lanes));
        return;
    }
    if kind.is_of_radio() {
        radio_tools::ui(ui, wanted, reader.figure());
        return;
    }
    if kind.is_of_file() {
        network_tools::ui(ui, wanted, reader.figure());
        return;
    }
    let settings = &mut wanted.settings;
    if matches!(kind, ChartKind::MessageLadder | ChartKind::AnswerTimes) {
        let about = "An answer that takes longer than this is marked as late.";
        time(ui, ("Limit of an answer", about), (&mut settings.limit, LIMIT), MILLI);
    }
    if kind == ChartKind::MessageLadder {
        let mut folds = !settings.keep_pauses;
        let about =
            "Silences much longer than usual are drawn short, with their length written there. Off: every silence is drawn to scale.";
        if tip("Fold long silences", about, ui.checkbox(&mut folds, "Fold long silences")).changed() {
            settings.keep_pauses = !folds;
        }
    }
    if kind == ChartKind::BusLoad {
        let about = "Over how long each load is taken. Off: about a hundredth of the time the chart shows.";
        time(ui, ("Window of a load", about), (&mut settings.window, WINDOW), MILLI);
    }
}

/// A time that may be unset, written as so `many` a second; `usual` seconds when it is switched on.
pub(crate) fn time(ui: &mut egui::Ui, (name, about): (&str, &str), (value, usual): (&mut Option<f64>, f64), (many, suffix): (f64, &str)) {
    ui.horizontal(|ui| {
        let mut is_set = value.is_some();
        if tip(name, about, ui.checkbox(&mut is_set, name)).changed() {
            *value = is_set.then_some(usual);
        }
        let mut length = value.unwrap_or(usual);
        let speed = length * DRAG;
        // kept in seconds, whatever it is written in
        let field = egui::DragValue::new(&mut length).range(LENGTHS).suffix(suffix).speed(speed);
        let field = field.custom_formatter(move |length, _digits| format!("{}", (length * many * PARTS).round() / PARTS));
        let field = field.custom_parser(move |text| text.trim().parse::<f64>().ok().map(|typed| typed / many));
        let off = (!is_set).then_some("Switch it on to set the time.");
        if Tip::new(name).text(about).off_because(off).show(ui.add_enabled(is_set, field)).changed() {
            *value = Some(length);
        }
    });
}
