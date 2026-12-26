//! The settings of S-parameters and the Smith chart.

use crate::radio_tools::{LEVEL_STEP, step, told};
use crate::tip;
use crate::tools::DRAG;
use sw_chart_tracks::{ChartKind, Circle, Figure, LISTED_MAX, NetworkEnd, NetworkSettings, NetworkView, Spec, VIEWS};
use ve_theme::Tip;

/// The frequency of a new marker where no chart tells one, in hertz.
const FREQUENCY: f64 = 1e9;
/// Ports a network has at most, where no chart tells how many there are.
const PORTS_MAX: usize = 256;
/// The tooltip of what removes an entry of a list.
const REMOVE: &str = "Takes this one out of the list.";

/// The settings of the chart of a network `wanted`; `figure` is the one shown now.
pub(crate) fn ui(ui: &mut egui::Ui, wanted: &mut Spec, figure: Option<&Figure>) {
    let is_smith = wanted.kind == ChartKind::Smith;
    let settings = &mut wanted.settings.network;
    if is_smith {
        end(ui, settings);
    } else {
        views(ui, &mut settings.views);
    }
    parameters(ui, (settings, is_smith), figure);
    markers(ui, &mut settings.markers, figure);
    if is_smith {
        circles(ui, settings, figure);
    }
}

/// The end of the network a Smith chart is of.
fn end(ui: &mut egui::Ui, settings: &mut NetworkSettings) {
    ui.horizontal(|ui| {
        let _name = ui.label("End");
        let ends = [
            (NetworkEnd::Source, "Source", "Reflections at port 1, and the circles of the sources there."),
            (NetworkEnd::Load, "Load", "Reflections at port 2, and the circles of the loads there."),
        ];
        for (end, name, about) in ends {
            if tip(name, about, ui.add(egui::Button::selectable(settings.end == end, name))).clicked() && settings.end != end {
                settings.end = end;
                // those chosen were of the other end
                settings.parameters.clear();
            }
        }
    });
}

/// The panes of a chart of S-parameters.
fn views(ui: &mut egui::Ui, views: &mut Vec<NetworkView>) {
    ui.horizontal_wrapped(|ui| {
        let _name = ui.label("Panes");
        for (view, _, name) in VIEWS {
            let mut is_shown = views.contains(&view);
            let off = (is_shown && views.len() == 1).then_some("One pane at least is shown.");
            let about = match view {
                NetworkView::Magnitude => "How much passes or comes back, in decibels.",
                NetworkView::Phase => "By how much of a turn it is late, in degrees.",
                NetworkView::Delay => "How long a narrow signal takes: how fast the phase falls with frequency.",
                NetworkView::Smith => "The reflections among the parameters, as impedances.",
            };
            let response = ui.add_enabled(off.is_none(), egui::Checkbox::new(&mut is_shown, name));
            if Tip::new(name).text(about).off_because(off).show(response).changed() {
                // in the order of the list, whatever was switched first
                let shown = |other: &NetworkView| if *other == view { is_shown } else { views.contains(other) };
                let wanted: Vec<NetworkView> = VIEWS.iter().map(|(view, ..)| *view).filter(shown).collect();
                *views = wanted;
            }
        }
    });
}

/// A list with what removes one entry and adds one: `row` draws an entry, `new` makes the one added.
fn list<T>(
    ui: &mut egui::Ui,
    (name, about): (&str, &str),
    entries: &mut Vec<T>,
    mut row: impl FnMut(&mut egui::Ui, &mut T),
    new: impl FnOnce(&[T]) -> T,
) {
    let mut removed = None;
    for (n, entry) in entries.iter_mut().enumerate() {
        ui.push_id((name, n), |ui| {
            ui.horizontal(|ui| {
                row(ui, entry);
                if tip("Remove", REMOVE, ui.button("\u{2212}")).clicked() {
                    removed = Some(n);
                }
            })
        });
    }
    if let Some(n) = removed {
        entries.remove(n);
    }
    let many = format!("The list has {LISTED_MAX} at most.");
    let off = (entries.len() >= LISTED_MAX).then_some(many.as_str());
    let add = ui.add_enabled(off.is_none(), egui::Button::new(format!("+ {name}")));
    let is_clicked = add.clicked();
    let _shown = Tip::new(name).text(about).off_because(off).show(add);
    if is_clicked {
        let made = new(entries.as_slice());
        entries.push(made);
    }
}

/// Which S-parameters are drawn.
fn parameters(ui: &mut egui::Ui, (settings, is_smith): (&mut NetworkSettings, bool), figure: Option<&Figure>) {
    let ports = told(figure, "/ports").map_or(PORTS_MAX, |ports| ports as usize).max(1);
    let about = if is_smith {
        "The reflection of another port. Without one in the list the end's own is drawn."
    } else {
        "One more S-parameter: S21 is what goes to port 2 from port 1. Without one in the list all are drawn, 9 at most."
    };
    let port = |ui: &mut egui::Ui, (name, about): (&str, &str), port: &mut usize| {
        let _name = ui.label(name);
        let _shown = tip(name, about, ui.add(egui::DragValue::new(port).range(1..=ports)));
    };
    let row = |ui: &mut egui::Ui, [to, from]: &mut [usize; 2]| {
        if is_smith {
            port(ui, ("Port", "The port whose reflection is drawn."), to);
            *from = *to;
        } else {
            port(ui, ("To port", "Where the signal comes out."), to);
            port(ui, ("from port", "Where the signal goes in."), from);
        }
    };
    let name = if is_smith { "Reflection" } else { "Parameter" };
    list(ui, (name, about), &mut settings.parameters, row, |own| {
        // the first that is not there yet
        let to = (1..=ports).find(|port| !own.contains(&[*port; 2])).unwrap_or(1);
        [to; 2]
    });
}

/// The frequencies at which every curve is read.
fn markers(ui: &mut egui::Ui, markers: &mut Vec<f64>, figure: Option<&Figure>) {
    let about = "A frequency at which every curve is read, with its values written there.";
    let row = |ui: &mut egui::Ui, at: &mut f64| hertz(ui, ("Marker", about), at);
    list(ui, ("Marker", about), markers, row, |_| middle(figure));
}

/// The middle of the frequencies of the file shown.
fn middle(figure: Option<&Figure>) -> f64 {
    let ends = told(figure, "/from_hz").zip(told(figure, "/to_hz"));
    ends.map_or(FREQUENCY, |(from, to)| from.midpoint(to))
}

fn hertz(ui: &mut egui::Ui, (name, about): (&str, &str), at: &mut f64) {
    let speed = step(*at);
    let _shown = tip(name, about, ui.add(egui::DragValue::new(at).range(0.0..=f64::MAX).speed(speed).suffix(" Hz")));
}

/// The circles, and the frequency they are for.
fn circles(ui: &mut egui::Ui, settings: &mut NetworkSettings, figure: Option<&Figure>) {
    let mut is_stability = settings.circles.contains(&Circle::Stability);
    let about = "The ends with which the network may swing, and the edge of them.";
    if tip("Stability", about, ui.checkbox(&mut is_stability, "Unstable ends")).changed() {
        settings.circles.retain(|circle| *circle != Circle::Stability);
        if is_stability {
            settings.circles.push(Circle::Stability);
        }
    }
    let kinds: [(&str, fn(f64) -> Circle, f64, &str); 4] = [
        (
            "SWR",
            Circle::Swr,
            2.0,
            "All reflections of one standing wave ratio: the voltage along the line varies by it.",
        ),
        (
            "Noise figure",
            Circle::Noise,
            1.0,
            "The sources with which the network adds so much noise, in decibels.",
        ),
        (
            "Gain",
            Circle::Gain,
            10.0,
            "The ends that give this gain in decibels, the other end being matched to them.",
        ),
        (
            "Matching",
            Circle::Matching,
            0.5,
            "The ends whose matching alone adds so many decibels, as if nothing came back through the network.",
        ),
    ];
    for (name, make, usual, about) in kinds {
        let is_own = |circle: &Circle| core::mem::discriminant(circle) == core::mem::discriminant(&make(usual));
        let mut values: Vec<f64> = settings.circles.iter().filter(|circle| is_own(circle)).filter_map(value_of).collect();
        let before = values.clone();
        let (suffix, least) = if name == "SWR" { ("", 1.0) } else { (" dB", f64::MIN) };
        let row = |ui: &mut egui::Ui, value: &mut f64| {
            let _name = ui.label(name);
            let field = egui::DragValue::new(value).range(least..=f64::MAX).speed(LEVEL_STEP).suffix(suffix);
            let _shown = tip(name, about, ui.add(field));
        };
        list(ui, (name, about), &mut values, row, |own| own.last().map_or(usual, |last| last + 1.0));
        if values != before {
            settings.circles.retain(|circle| !is_own(circle));
            settings.circles.extend(values.into_iter().map(make));
            settings.circles.truncate(LISTED_MAX);
        }
    }
    let about = "The frequency at which the network is taken for the circles: the nearest one of the file. Off: the middle one.";
    ui.horizontal(|ui| {
        let usual = told(figure, "/network/at_hz").unwrap_or_else(|| middle(figure));
        let mut is_set = settings.at.is_some();
        if tip("Frequency of the circles", about, ui.checkbox(&mut is_set, "Circles at")).changed() {
            settings.at = is_set.then_some(usual);
        }
        let mut at = settings.at.unwrap_or(usual);
        let off = (!is_set).then_some("Switch it on to set the frequency.");
        let speed = at.abs() * DRAG;
        let field = egui::DragValue::new(&mut at).range(0.0..=f64::MAX).speed(speed).suffix(" Hz");
        let field = ui.add_enabled(is_set, field);
        if Tip::new("Frequency of the circles").text(about).off_because(off).show(field).changed() {
            settings.at = Some(at);
        }
    });
}

/// The value of `circle`; `None` for the edge of stability.
const fn value_of(circle: &Circle) -> Option<f64> {
    match circle {
        Circle::Swr(value) | Circle::Noise(value) | Circle::Gain(value) | Circle::Matching(value) => Some(*value),
        Circle::Stability => None,
    }
}
