//! The settings of an export: each with its value in force, the layer that gives it, and a way back to the one below.
//! The rows come from the models of the modules. One the format does not use is off, with the reason; one it refuses says
//! why in its row.

#[cfg(test)]
mod tests;

pub(crate) use sw_module_form::GroupForm;

use crate::layers::Below;
use egui::{Id, Sense, Ui};
use eventfull_module_api::{is_own_group, misleads};
use sw_api::sw_session_api::{ExportFormatOwned, ExportPreviewOwned, ExportUnfitOwned};
use sw_module_form::{Drafts, Fields, Groups, Layer, Row, about, edit, get, named, set};
use ve_theme::icons::ph;
use ve_theme::props::{PropertyRow, hint, notice};
use ve_theme::{ActionButton, Tip, Tone, UiExt as _};

/// Most characters shown of a name that a project's file gives.
const NAME_SHOWN_MAX: usize = 128;
/// Widest column of the settings' names, in points. A longer name takes the room it needs.
const NAMES_WIDTH_MAX: f32 = 200.0;
/// Least room for a value beside its name, in points: its editor, its layer and the reset. With less it goes under the name.
const VALUE_WIDTH_MIN: f32 = 280.0;

/// What the rows are drawn from.
#[derive(Clone, Copy)]
pub(crate) struct Given<'a> {
    /// The groups of the modules here.
    pub(crate) groups: &'a [GroupForm],
    /// The layers under those of the export.
    pub(crate) below: &'a Below,
    /// The format chosen.
    pub(crate) format: &'a ExportFormatOwned,
    /// What the format says of the settings.
    pub(crate) told: Option<&'a ExportPreviewOwned>,
}

impl<'a> Given<'a> {
    /// The groups listed: those the format uses, then the shared ones and those of its module. A group of another module
    /// is not listed.
    fn listed(self) -> impl Iterator<Item = &'a GroupForm> {
        let (used, other): (Vec<_>, Vec<_>) = self.groups.iter().partition(|group| uses(self.format, &group.id));
        let module = self.format.id.as_str().split('/').next().unwrap_or_default();
        let other = other.into_iter().filter(move |group| group.shared || is_own_group(module, &group.id));
        used.into_iter().chain(other)
    }
}

/// Whether `format` uses the settings of the group `id`.
fn uses(format: &ExportFormatOwned, id: &str) -> bool {
    format.groups.iter().any(|group| group.as_str() == id)
}

/// Whether `unfit` is told among the settings of an export to `format`.
pub(crate) fn has_row(unfit: &ExportUnfitOwned, groups: &[GroupForm], format: &ExportFormatOwned) -> bool {
    uses(format, unfit.group.as_str()) && groups.iter().any(|group| group.id == unfit.group.as_str())
}

/// Whether `unfit` is about the field at `path`, or something inside it.
fn is_at(unfit: &ExportUnfitOwned, path: &[String]) -> bool {
    let rest = unfit.field.as_str().strip_prefix(path.join(".").as_str());
    rest.is_some_and(|rest| rest.is_empty() || rest.starts_with(['.', '[']))
}

/// `name` of a file from outside as it is shown.
fn shown(name: &str) -> String {
    name.chars().filter(|c| !misleads(*c)).take(NAME_SHOWN_MAX).collect()
}

/// Draws the settings of an export: `own` are those of this export, over the layers `given`; `drafts` keeps what is
/// written between frames. The project's settings when the person changed them here.
pub(crate) fn rows(ui: &mut Ui, (own, drafts): (&mut Groups, &mut Drafts), given: Given<'_>) -> Option<Groups> {
    let project = given.below.project.clone();
    let names = names_width(ui, given);
    let mut form = Form { own, drafts, project, given, names };
    for group in given.listed() {
        form.group(ui, group);
    }
    form.strangers(ui);
    (form.project != given.below.project).then_some(form.project)
}

/// Why the settings of a group `format` does not use are off.
fn not_used(format: &ExportFormatOwned) -> String {
    format!("{} does not use these settings", format.says_label.as_str())
}

/// The width of the widest name of the settings listed, in points.
fn names_width(ui: &mut Ui, given: Given<'_>) -> f32 {
    let (font, color) = (ui.tokens().type_scale.caption.font_id(), ui.tokens().colors.text_muted);
    let rows = given.listed().filter_map(|group| group.fields.as_ref().ok()).flat_map(|fields| &fields.rows);
    let widths = rows.map(|row| ui.painter().layout_no_wrap(row.name.clone(), font.clone(), color).size().x);
    widths.fold(0.0, f32::max).min(NAMES_WIDTH_MAX)
}

/// The rows of the settings.
struct Form<'a> {
    own: &'a mut Groups,
    drafts: &'a mut Drafts,
    /// The project's settings, with what a person put back.
    project: Groups,
    given: Given<'a>,
    /// The width of the column of names, in points.
    names: f32,
}

impl Form<'_> {
    /// Draws the settings of `group`.
    fn group(&mut self, ui: &mut Ui, group: &GroupForm) {
        Tip::new(group.label.as_str())
            .text(format!("The settings {}", group.id))
            .show(ui.strong(group.label.as_str()));
        if !uses(self.given.format, &group.id) {
            hint(ui, not_used(self.given.format));
        }
        match &group.fields {
            Ok(fields) => {
                for row in &fields.rows {
                    self.row(ui, (group, fields), row);
                }
            }
            Err(why) => {
                notice(ui, Tone::Crit, format!("The settings of {} cannot be shown: {why}", group.label));
            }
        }
        self.told_of_group(ui, group);
    }

    /// What is said of `group` and of its fields without a row.
    fn told_of_group(&self, ui: &mut Ui, group: &GroupForm) {
        let paths = group.paths();
        let here = |unfit: &&ExportUnfitOwned| unfit.group.as_str() == group.id && !paths.iter().any(|path| is_at(unfit, path));
        let told = self.given.told.filter(|_| uses(self.given.format, &group.id));
        if let Some(refused) = told.and_then(|told| told.says_refused.as_ref()).filter(here) {
            notice(ui, Tone::Crit, refused.reason.as_str());
        }
        let dropped: Vec<&ExportUnfitOwned> = told.into_iter().flat_map(|told| told.dropped.iter()).filter(here).collect();
        for unfit in &dropped {
            notice(ui, Tone::Warn, format!("{}: {}", unfit.field.as_str(), unfit.reason.as_str()));
        }
        let unknown = group.unknown(&self.project).into_iter().map(|path| path.join("."));
        for name in unknown.filter(|name| !dropped.iter().any(|unfit| unfit.field.as_str() == name)) {
            let kept = "The project sets it, but the module here does not have it. It is kept until these settings change.";
            notice(ui, Tone::Warn, format!("{}: {kept}", shown(&name)));
        }
    }

    /// Draws the setting `row` of `group`: its name and its value on one line where they fit, then what is said of it.
    fn row(&mut self, ui: &mut Ui, (group, fields): (&GroupForm, &Fields), row: &Row) {
        let used = uses(self.given.format, &group.id);
        let module = fields.in_force(&group.id, row, &[(Layer::Module, &self.given.below.module)]);
        let about = about(fields, row, module.as_ref());
        let beside = ui.available_width() >= self.names + VALUE_WIDTH_MIN;
        if !beside {
            named(ui, row, about.as_str());
        }
        let drawn = ui.horizontal_wrapped(|ui| {
            if beside {
                let name = named(ui, row, about.as_str());
                ui.add_space((self.names - name.rect.width()).max(0.0));
            }
            // Why it is off comes before the tooltips of its parts: egui shows one at a time, the first. It lies over the
            // parts, so where it is comes from the frame before.
            let over = ui.scope_id().with(("sw_export_ui.off", &group.id, &row.path));
            if let Some(last) = ui.ctx().read_response(over).filter(|_| !used) {
                Tip::new(row.name.as_str()).off_because(Some(not_used(self.given.format))).show(last);
            }
            // spirit-level: allow(U0005) the tooltip above says why it is off
            let value = ui.add_enabled_ui(used, |ui| self.value(ui, (group, fields), row));
            if !used {
                ui.interact(value.response.rect, over, Sense::hover());
            }
            value.inner
        });
        if let Err(why) = drawn.inner {
            notice(ui, Tone::Crit, why);
        }
        let Some(told) = self.given.told.filter(|_| used) else { return };
        let here = |unfit: &&ExportUnfitOwned| unfit.group.as_str() == group.id && is_at(unfit, &row.path);
        if let Some(refused) = told.says_refused.as_ref().filter(here) {
            notice(ui, Tone::Crit, refused.reason.as_str());
        }
        for dropped in told.dropped.iter().filter(here) {
            notice(ui, Tone::Warn, dropped.reason.as_str());
        }
    }

    /// The editor of `row`, the layer that gives its value, and the way back. Why what is written is not taken.
    fn value(&mut self, ui: &mut Ui, (group, fields): (&GroupForm, &Fields), row: &Row) -> Result<(), String> {
        let below = self.given.below;
        let below = [
            (Layer::Module, &below.module),
            (Layer::Program, &below.program),
            (Layer::Project, &self.project),
        ];
        let id = Id::unique(("sw_export_ui.setting", &group.id, &row.path));
        let edited = edit(ui, id, (group, fields, row), (&mut *self.own, &mut *self.drafts), &below);
        let edited = edited.ok_or("No layer gives a value the module reads")??;
        let said = edited.taken.map_err(|why| {
            let what = "This is no value: the export takes the last one that was";
            if why.is_empty() {
                what.to_owned()
            } else {
                format!("{what}. {why}")
            }
        });
        self.layer(ui, (group, row), (edited.from, said.is_err()));
        said
    }

    /// The layer in force of `row`, and the button that goes back to the one below; `wrong`: what is written is no value.
    fn layer(&mut self, ui: &mut Ui, (group, row): (&GroupForm, &Row), (from, wrong): (Layer, bool)) {
        let place = (group.id.as_str(), row.path.as_slice());
        let (own, project) = (get(self.own, place).is_some(), get(&self.project, place).is_some());
        let (name, tip) = layer_words(from);
        Tip::new(name).text(tip).show(ui.weak(name));
        let back = if wrong {
            "Takes back what is written"
        } else if own {
            "Takes the value of the project, or else the program's"
        } else {
            "Takes the program's value in this project, from now on"
        };
        let off = (!wrong && !own && !project).then_some("Neither this export nor the project sets it");
        let reset = ActionButton::icon(ph::ARROW_COUNTER_CLOCKWISE, format!("Reset {}", row.name), back);
        if !ui.add(reset.disabled_because(off)).clicked() {
            return;
        }
        self.drafts.remove(&(group.id.clone(), row.path.clone()));
        if wrong {
            return;
        }
        if own {
            set(self.own, place, None);
        } else {
            set(&mut self.project, place, None);
            group.drop_unknown(&mut self.project);
        }
    }

    /// The project's settings of modules that are not here, each with a way to drop them.
    fn strangers(&mut self, ui: &mut Ui) {
        let groups = self.given.groups;
        let mut removed = None;
        for id in self.project.keys().filter(|id| !groups.iter().any(|group| group.id == **id)) {
            let name = format!("Settings of {}, not installed", shown(id));
            let about = "The project keeps these settings for the module that knows them; it is not installed here";
            PropertyRow::new(name.as_str()).tooltip(about).inline().show(ui, |ui| {
                let remove = ActionButton::icon(ph::TRASH, format!("Remove {name}"), "Drops these settings from the project");
                if ui.add(remove).clicked() {
                    removed = Some(id.clone());
                }
            });
        }
        if let Some(id) = removed {
            self.project.shift_remove(&id);
        }
    }
}

/// The name of the layer `from`, and what its tooltip says.
const fn layer_words(from: Layer) -> (&'static str, &'static str) {
    match from {
        Layer::Export => ("this export", "Set for this export alone"),
        Layer::Project => ("project", "Set in this project"),
        Layer::Program => ("program", "Set in the program's settings, section exports.groups"),
        Layer::Module => ("module", "Set nowhere: the value the module comes with"),
    }
}

/// The settings of a project once it keeps those of an export: `own` goes over `below`'s field by field. The settings
/// of modules that are not here stay as they are; a field a module no longer has goes when its group changes.
pub(crate) fn kept(own: &Groups, below: &Below, forms: &[GroupForm]) -> Groups {
    let mut project = below.project.clone();
    for form in forms.iter().filter(|form| own.contains_key(&form.id)) {
        for path in form.paths() {
            if let Some(value) = get(own, (&form.id, path)) {
                set(&mut project, (&form.id, path), Some(value.clone()));
            }
        }
        form.drop_unknown(&mut project);
    }
    project
}
