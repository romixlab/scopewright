//! The list of inputs, grouped by device: each device folds and stays folded, its settings and states at its end.

use crate::drawn::Drawn;
use crate::model::{Ask, Key, Shown};
use crate::{row, wide};
use egui::{Button, RichText, Ui, WidgetInfo, WidgetType};
use sw_api::sw_session_api::{SourceInfoOwned, SourceKind};
use ve_basics::FoldRest;
use ve_theme::icons::ph;
use ve_theme::{Tip, UiExt as _};

/// The fold that holds a device's settings and states as sources.
const SETTINGS: &str = "Settings and states";

/// Draws every input under the name of its device; what the person asked for. A single input has no heading.
pub(crate) fn list(ui: &mut Ui, drawn: &mut Drawn<'_>) -> Option<Ask> {
    let shown = drawn.shown;
    let has_headings = only_input(shown).is_none();
    let mut ask = None;
    for role in roles(shown) {
        let of_role = shown.sources.iter().filter(|source| source.source.role.0.as_str() == role);
        let (inputs, settings): (Vec<_>, Vec<_>) = of_role.partition(|source| is_input(shown, source));
        let asked = ui
            .push_id(("record.device", role), |ui| {
                if has_headings {
                    heading(ui, drawn, role, inputs.len() + settings.len());
                }
                if has_headings && drawn.view.folded.contains(role) {
                    let all: Vec<_> = inputs.into_iter().chain(settings).collect();
                    let kept = kept(drawn, &all);
                    return rows(ui, drawn, &kept);
                }
                let asked = rows(ui, drawn, &inputs);
                asked.or(self::settings(ui, drawn, &settings))
            })
            .inner;
        ask = ask.or(asked);
    }
    ask
}

/// Whether `source` is an input: it gives samples, values or items. The others are settings and states of a device.
pub(crate) fn is_input(shown: &Shown, source: &SourceInfoOwned) -> bool {
    shown.input(&source.source).is_some() || source.kind != SourceKind::Property
}

/// The input of a session with one alone: it has no tick, no round button and no heading.
pub(crate) fn only_input(shown: &Shown) -> Option<&SourceInfoOwned> {
    let mut inputs = shown.sources.iter().filter(|source| is_input(shown, source));
    let first = inputs.next()?;
    inputs.next().is_none().then_some(first)
}

/// The name of `source` as its row says it: without its device, whose heading stands above it.
pub(crate) fn short_name<'a>(shown: &Shown, source: &'a SourceInfoOwned) -> &'a str {
    let name = source.name.as_str();
    if only_input(shown).is_some() {
        return name;
    }
    without_role(name, source.source.role.0.as_str())
}

/// `name` without the `role` it starts with; whole where it starts with another word or is the role alone.
fn without_role<'a>(name: &'a str, role: &str) -> &'a str {
    let rest = name.strip_prefix(role).and_then(|rest| rest.strip_prefix(' '));
    rest.filter(|rest| !rest.is_empty()).unwrap_or(name)
}

/// The roles that have sources, in the order the session lists them first.
fn roles(shown: &Shown) -> Vec<&str> {
    let mut roles = Vec::new();
    for source in &shown.sources {
        let role = source.source.role.0.as_str();
        if !roles.contains(&role) {
            roles.push(role);
        }
    }
    roles
}

/// The device's name, which folds and unfolds its `count` sources.
// spirit-level: allow(exact-units-plain-number) how many rows a heading stands for, written into its text only
fn heading(ui: &mut Ui, drawn: &mut Drawn<'_>, role: &str, count: usize) {
    let is_folded = drawn.view.folded.contains(role);
    let name = drawn.shown.called(role);
    let caret = if is_folded { ph::CARET_RIGHT } else { ph::CARET_DOWN };
    ui.horizontal(|ui| {
        let text = RichText::new(format!("{caret} {name}")).strong();
        let response = ui.add(Button::new(text).frame(false));
        response.widget_info(|| WidgetInfo::selected(WidgetType::CollapsingHeader, true, !is_folded, name));
        if is_folded {
            let folded = ui.muted_label(format!("{count} folded"));
            Tip::new("Folded").text("How many inputs of the device the fold hides.").show(folded);
        }
        let does = if is_folded {
            "Click to show its inputs."
        } else {
            "Click to fold its inputs. What is ticked or records stays in view."
        };
        if Tip::new(name).text(does).show(response).clicked() {
            if is_folded {
                drawn.view.folded.remove(role);
            } else {
                drawn.view.folded.insert(role.to_owned());
            }
        }
    });
}

/// The fold with the settings and states of a device; those ticked or recording stay in view while it is closed.
fn settings(ui: &mut Ui, drawn: &mut Drawn<'_>, settings: &[&SourceInfoOwned]) -> Option<Ask> {
    if settings.is_empty() {
        return None;
    }
    let mut fold = FoldRest::new(ui, "record.settings");
    let header = fold.header(ui, format!("{SETTINGS} ({})", settings.len()));
    Tip::new(SETTINGS)
        .text("What the device is set to and what it tells of itself. Each can be recorded as a source.")
        .show(header);
    if fold.is_open() {
        rows(ui, drawn, settings)
    } else {
        let kept = kept(drawn, settings);
        rows(ui, drawn, &kept)
    }
}

/// Those of `sources` that a fold leaves in view: what is ticked, and what records.
fn kept<'a>(drawn: &Drawn<'_>, sources: &[&'a SourceInfoOwned]) -> Vec<&'a SourceInfoOwned> {
    let is_kept = |source: &SourceInfoOwned| drawn.shown.records(&source.source) || drawn.view.ticked.contains(&Key::of(&source.source));
    sources.iter().copied().filter(|source| is_kept(source)).collect()
}

/// A row for each of `sources`.
fn rows(ui: &mut Ui, drawn: &mut Drawn<'_>, sources: &[&SourceInfoOwned]) -> Option<Ask> {
    let mut ask = None;
    for &source in sources {
        let asked = wide::selectable(ui, drawn, source, |ui, drawn| row::row(ui, drawn, source));
        ask = ask.or(asked);
    }
    ask
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_leaves_out_the_device_its_heading_names() {
        assert_eq!(without_role("portwright0 plug.current", "portwright0"), "plug.current");
        assert_eq!(
            without_role("portwright01 plug.current", "portwright0"),
            "portwright01 plug.current",
            "another device"
        );
        assert_eq!(without_role("audio0", "audio0"), "audio0");
        assert_eq!(without_role("audio0 ", "audio0"), "audio0 ", "never an empty name");
    }
}
