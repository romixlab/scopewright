//! The toolbar of a chart tile: the kind of chart, its settings, the link, the span, and the computation.

use crate::reader::Reader;
use crate::tip;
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
const LENGTHS: core::ops::RangeInclusive<f64> = 1e-6..=3_600.0;
/// How much of itself a time changes by a point of a drag.
const DRAG: f64 = 0.01;

/// What was chosen in the toolbar.
pub(crate) enum Chosen {
    /// Another chart, or another setting of it.
    Show(Box<Spec>),
    /// The computation stops.
    Stop,
    /// It goes on.
    Again,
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
}

/// The toolbar of the chart of `spec`; `offers` are the charts its first lane has. What was chosen.
pub(crate) fn ui(ui: &mut egui::Ui, (spec, reader): (&Spec, &Reader), offers: impl Fn() -> Vec<ChartOffer>) -> Option<Chosen> {
    let tokens = Tokens::of_ui(ui);
    let foot = egui::Stroke::new(tokens.stroke.thin, tokens.colors.line);
    let mut wanted = spec.clone();
    let mut chosen = None;
    segments::strip(ui, TOOLBAR_PX, (tokens.colors.surface, foot), |ui| {
        let out = tools(spec, reader).show(ui);
        match out.picked {
            Some(Tool::Linked) => wanted.linked = !spec.linked,
            Some(Tool::All) => wanted.span = None,
            Some(Tool::Stop) => chosen = Some(Chosen::Stop),
            Some(Tool::Compute) => chosen = Some(Chosen::Again),
            Some(Tool::Kind | Tool::Settings) | None => {}
        }
        if let Some(button) = out.segment(&Tool::Kind) {
            egui::Popup::menu(button).show(|ui| kinds(ui, &mut wanted, &offers()));
        }
        if let Some(button) = out.segment(&Tool::Settings) {
            let popup = egui::Popup::menu(button).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
            popup.show(|ui| settings(ui, &mut wanted));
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

/// The toolbar's segments as `spec` and `reader` stand.
fn tools(spec: &Spec, reader: &Reader) -> Segments<Tool> {
    let kind = Segment::text(spec.kind.title(), spec.kind.about());
    let settings = Segment::text("Settings", "The settings of this kind of chart. They are saved with the tile.");
    let linked = Segment::text(
        "Linked",
        "On: a span selected on the timeline is the span of the chart, a click on a mark selects its items there, and the marks of \
         selected items are ringed. Off: the chart stays as it is and changes nothing on the timeline.",
    );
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

/// Every kind of chart, those the lane lacks off with the reason.
fn kinds(ui: &mut egui::Ui, wanted: &mut Spec, offers: &[ChartOffer]) {
    for kind in ChartKind::ALL {
        let off = offers.iter().find(|offer| offer.kind == kind).and_then(|offer| offer.off);
        let is_shown = wanted.kind == kind;
        let option = ui.add_enabled(off.is_none(), egui::Button::selectable(is_shown, kind.title()));
        if option.clicked() {
            wanted.kind = kind;
        }
        let _shown = Tip::new(kind.title()).text(kind.about()).off_because(off).show(option);
    }
}

/// The settings of the kind of `wanted`.
fn settings(ui: &mut egui::Ui, wanted: &mut Spec) {
    let kind = wanted.kind;
    let settings = &mut wanted.settings;
    if matches!(kind, ChartKind::MessageLadder | ChartKind::AnswerTimes) {
        let about = "An answer that takes longer than this is marked as late.";
        time(ui, ("Limit of an answer", about), (&mut settings.limit, LIMIT));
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
        time(ui, ("Window of a load", about), (&mut settings.window, WINDOW));
    }
}

/// A time that may be unset, in milliseconds; `usual` seconds when it is switched on.
fn time(ui: &mut egui::Ui, (name, about): (&str, &str), (value, usual): (&mut Option<f64>, f64)) {
    ui.horizontal(|ui| {
        let mut is_set = value.is_some();
        if tip(name, about, ui.checkbox(&mut is_set, name)).changed() {
            *value = is_set.then_some(usual);
        }
        let mut length = value.unwrap_or(usual);
        let speed = length * DRAG;
        // written and typed in thousandths, kept in seconds
        let field = egui::DragValue::new(&mut length).range(LENGTHS).suffix(" ms").speed(speed);
        let field = field.custom_formatter(|length, _digits| format!("{}", (length * 1e6).round() / 1e3));
        let field = field.custom_parser(|text| text.trim().parse::<f64>().ok().map(|typed| typed / 1e3));
        let off = (!is_set).then_some("Switch it on to set the time.");
        if Tip::new(name).text(about).off_because(off).show(ui.add_enabled(is_set, field)).changed() {
            *value = Some(length);
        }
    });
}
