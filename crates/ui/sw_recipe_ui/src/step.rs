//! One step of the recipe as the panel shows it: the handle that moves it, its switch, its notes and its settings.

use crate::draft::Step;
use crate::found;
use crate::words::said;
use egui::{Frame, Id, Label, Response, Sense, Stroke, Ui, WidgetInfo, WidgetType};
use sw_api::sw_items::recipe::{RecipeInputOwned, RecipeTableOwned};
use sw_modules::StepModule;
use ve_theme::icons::ph;
use ve_theme::props::notice;
use ve_theme::{ActionButton, Tip, Tokens, Tone, UiExt as _};

/// A step being dragged by its handle: egui's drag payload.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct DraggedStep {
    /// The panel it is of: another recipe does not take it.
    panel: Id,
    key: u64,
}

/// What a person does with a step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Did {
    /// Puts the step `key` before the one at `to`.
    PutBefore { key: u64, to: usize },
    /// Takes the step at this place out.
    Remove(usize),
    /// Changed its switch, its settings or its columns.
    Changed,
}

/// Where a step stands, and what is known beside it.
pub(crate) struct At<'a> {
    pub(crate) panel: Id,
    /// Its place, 0 the first, among `count` steps.
    pub(crate) at: usize,
    pub(crate) count: usize,
    pub(crate) modules: &'a [StepModule],
    /// Why the last try or run ended at it.
    pub(crate) fault: Option<&'a str>,
}

/// Draws `step`; what a person did with it.
pub(crate) fn ui(ui: &mut Ui, step: &mut Step, at: &At<'_>) -> Option<Did> {
    let name = format!("{}. {}", at.at + 1, sw_panels::shown_name(&step.offered.label));
    let mut did = None;
    let frame = Frame::group(ui.style());
    let row = frame.show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        did = head(ui, step, at, &name);
        if let Some(why) = at.fault {
            notice(ui, Tone::Crit, sw_panels::shown(why));
        }
        lack(ui, step, at.modules);
        if let Some(found) = &step.found {
            found::notes(ui, found);
        }
        let is_changed = inputs(ui, step, &name) | settings(ui, step, &name);
        did = did.or(is_changed.then_some(Did::Changed));
        if let Some(found) = &step.found {
            found::findings(ui, found);
        }
    });
    did.or(dropped(ui, &row.response, at))
}

/// The handle, the switch, the module and the buttons.
fn head(ui: &mut Ui, step: &mut Step, at: &At<'_>, name: &str) -> Option<Did> {
    let mut did = None;
    ui.horizontal_wrapped(|ui| {
        handle(ui, step.key, at.panel, name);
        let switch = ui.check(&mut step.kept.is_on, name);
        if switch.changed() {
            did = Some(Did::Changed);
        }
        let about = said(&step.offered.about);
        let help = "On, it runs. Off, it is passed over and keeps its settings.";
        Tip::new(name)
            .text(if about.is_empty() {
                help.to_owned()
            } else {
                format!("{about} {help}")
            })
            .show(switch);
        module(ui, step);
        let up = (at.at == 0).then_some("it is the first");
        let up_button = ActionButton::icon(ph::ARROW_UP, format!("Move {name} up"), "Runs it before the step above it.");
        if ui.add(up_button.disabled_because(up)).clicked() {
            did = Some(Did::PutBefore { key: step.key, to: at.at.saturating_sub(1) });
        }
        let down = (at.at + 1 >= at.count).then_some("it is the last");
        let down_button = ActionButton::icon(ph::ARROW_DOWN, format!("Move {name} down"), "Runs it after the step below it.");
        if ui.add(down_button.disabled_because(down)).clicked() {
            did = Some(Did::PutBefore { key: step.key, to: at.at + 2 });
        }
        let remove = ActionButton::icon(ph::TRASH, format!("Remove {name}"), "Takes it out of the recipe, with its settings.");
        if ui.add(remove).clicked() {
            did = Some(Did::Remove(at.at));
        }
    });
    did
}

/// What a step is dragged by.
fn handle(ui: &mut Ui, key: u64, panel: Id, name: &str) {
    let handle = ui.add(Label::new(ph::DOTS_SIX_VERTICAL).selectable(false).sense(Sense::drag()));
    let title = format!("Drag {name}");
    handle.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, title.as_str()));
    handle.dnd_set_drag_payload(DraggedStep { panel, key });
    Tip::new(title.as_str())
        .text("Drag it onto another step to run it before or after that one.")
        .show(handle);
}

/// The module of `step`, and where its columns go.
fn module(ui: &mut Ui, step: &Step) {
    let offered = &step.offered;
    let name = ui.muted_label(sw_panels::shown_name(&offered.module));
    let version = if offered.version.is_empty() {
        "It is not in use".to_owned()
    } else {
        format!("Version {}", sw_panels::shown_name(&offered.version))
    };
    Tip::new("The module").text(version).show(name);
    if offered.has_network {
        let told = ui.strong("has the network");
        Tip::new("The network")
            .text("A program you allowed to open connections. It gets the columns that go into its step and may send them on")
            .show(told);
    } else if offered.is_program {
        ui.muted_label("a program");
    }
}

/// What `step` lacks to run as it did. A new version of the app is only told: its steps are always of that version.
fn lack(ui: &mut Ui, step: &Step, modules: &[StepModule]) {
    use sw_recipes::Lack;
    let Some(lack) = step.lack(modules) else { return };
    let text = sw_panels::shown(&lack.to_string());
    if lack.is_gone() {
        let then = if step.found.is_some() {
            "The result stays, and it cannot be made again"
        } else {
            "It keeps its settings and cannot run"
        };
        notice(ui, Tone::Warn, format!("{then}: {text}."));
    } else if matches!(lack, Lack::Version { is_own: true, .. }) {
        ui.muted_label(format!("It may come out different: {text}."));
    } else {
        notice(ui, Tone::Warn, format!("It cannot be made again as it was: {text}."));
    }
}

/// Which columns of which tables go in, where the recipe names them. Whether that changed.
fn inputs(ui: &mut Ui, step: &mut Step, name: &str) -> bool {
    if step.kept.inputs.is_empty() {
        return false;
    }
    let mut is_changed = false;
    ui.horizontal_wrapped(|ui| {
        let text = step.kept.inputs.iter().map(input_text).collect::<Vec<_>>().join("; ");
        let line = ui.label(format!("Takes {text}"));
        Tip::new("The columns").text("What goes into the step, by name.").show(line);
        let free = ActionButton::new(
            format!("Let {name} choose"),
            "Forgets the names: the table on hand goes in, with the columns that suit best by role and kind.",
        );
        if ui.add(free).clicked() {
            step.kept.inputs = Default::default();
            is_changed = true;
        }
    });
    is_changed
}

fn input_text(input: &RecipeInputOwned) -> String {
    let columns: Vec<String> = input.columns.iter().map(|column| sw_panels::shown_name(&column.name)).collect();
    let columns = if columns.is_empty() {
        "the columns that suit".to_owned()
    } else {
        columns.join(", ")
    };
    match &input.table {
        RecipeTableOwned::OnHand => columns,
        RecipeTableOwned::At(path) => format!("{columns} of {}", sw_panels::shown(path)),
        RecipeTableOwned::Unknown(_) => format!("{columns} of a table that a newer version of the app knows"),
    }
}

/// The settings of `step` under a fold; as they are kept where no module says what they mean. Whether one changed.
fn settings(ui: &mut Ui, step: &mut Step, name: &str) -> bool {
    if let Some(why) = &step.unset {
        notice(ui, Tone::Crit, sw_panels::shown(why));
    }
    let title = format!("Settings of {name}");
    let mut is_changed = false;
    let (header, _) = ve_basics::fold_rest(ui, "recipe-settings", title.as_str(), |ui| match &mut step.form {
        Some(form) if form.is_empty() => drop(ui.muted_label("The step has no settings.")),
        Some(form) => is_changed = form.ui(ui, None),
        None if step.kept.settings.is_empty() => drop(ui.muted_label("The module's own values.")),
        None => drop(ui.add(Label::new(sw_panels::shown(&step.kept.settings)).wrap())),
    });
    Tip::new(title).text("Opens or closes them.").show(header);
    if is_changed {
        step.take_settings();
    }
    is_changed
}

/// The line where a step dragged over `row` would go, and where it was let go.
fn dropped(ui: &Ui, row: &Response, at: &At<'_>) -> Option<Did> {
    let is_ours = |dragged: &DraggedStep| dragged.panel == at.panel;
    let pointer = ui.input(|input| input.pointer.interact_pos())?;
    let is_below = pointer.y > row.rect.center().y;
    let to = if is_below { at.at + 1 } else { at.at };
    if row.dnd_hover_payload::<DraggedStep>().is_some_and(|dragged| is_ours(&dragged)) {
        let tokens = Tokens::of_ui(ui);
        let edge = if is_below { row.rect.bottom() } else { row.rect.top() };
        ui.painter()
            .hline(row.rect.x_range(), edge, Stroke::new(tokens.stroke.thin * 2.0, tokens.colors.accent));
    }
    let dragged = row.dnd_release_payload::<DraggedStep>().filter(|dragged| is_ours(dragged))?;
    Some(Did::PutBefore { key: dragged.key, to })
}
