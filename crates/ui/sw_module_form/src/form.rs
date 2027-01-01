//! The groups of one step or one reader, over the module's own values alone.

use crate::edit::{Drafts, about, edit, is_own, named};
use crate::fields::{Groups, get, set, text};
use crate::group::{Fields, GroupForm, Layer, Row};
use crate::slider::slide;
use egui::{Id, Ui};
use eventfull_module_api::{GroupValueOwned, SettingsGroupOwned};
use eventfull_module_host::{GroupModel, LayerText, Source};
use serde_json::Value;
use ve_theme::icons::ph;
use ve_theme::props::notice;
use ve_theme::{ActionButton, Tone};
use ww_json::Codec;

/// A setting the module refused, and why.
#[derive(Clone, Copy, Debug)]
pub struct Refused<'a> {
    /// The id of its group.
    pub group: &'a str,
    /// Its field, with those of the structs around it: `limits.over`.
    pub field: &'a str,
    /// Why, as the module says it: text from outside.
    pub why: &'a str,
}

/// A group of the form.
struct Shown {
    form: GroupForm,
    /// `None` where its model does not read: the form says why.
    model: Option<GroupModel>,
}

/// The settings groups a step or a reader uses, as a person sets them.
pub struct ModuleForm {
    groups: Vec<Shown>,
    /// The module's own values.
    module: Groups,
    /// What the person set.
    own: Groups,
    drafts: Drafts,
    /// A field holds what is no value: what it had before stays in force.
    is_unread: bool,
    /// The fields that are drawn in a plot and have no row, each with its group.
    drawn: Vec<(String, String)>,
}

impl ModuleForm {
    /// The groups `ids` out of those of a module, in that order.
    pub fn new(groups: &[SettingsGroupOwned], ids: &[String]) -> Self {
        let mut module = Groups::new();
        let used = ids.iter().filter_map(|id| groups.iter().find(|group| group.id == *id));
        let groups = used.map(|group| {
            let read = GroupModel::read(group).map_err(|error| error.to_string());
            let own = read.as_ref().map_err(Clone::clone).and_then(|model| {
                let json = Codec::new(model.bundle()).to_json(model.defaults(), model.ty());
                json.map_err(|error| error.to_string())
            });
            let given = own.map(|json| {
                module.insert(group.id.clone(), json);
                group.model.as_slice()
            });
            let form = GroupForm::new((group.id.clone(), group.label.clone()), false, given);
            Shown { form, model: read.ok() }
        });
        let groups = groups.collect();
        Self {
            groups,
            module,
            own: Groups::new(),
            drafts: Drafts::new(),
            is_unread: false,
            drawn: Vec::new(),
        }
    }

    /// Leaves out the row of `field` of `group`: a person draws it in the plot, and [Self::set] takes it.
    #[must_use]
    pub fn drawn(mut self, group: &str, field: &str) -> Self {
        self.drawn.push((group.to_owned(), field.to_owned()));
        self
    }

    /// Whether there is nothing to set.
    pub fn is_empty(&self) -> bool {
        self.groups.is_empty()
    }

    /// Whether a field held what is no value when it was last drawn, so that [Self::values] are not all that the person sees.
    pub const fn is_unread(&self) -> bool {
        self.is_unread
    }

    /// What the person set, by group: only the fields that are not the module's own.
    pub const fn own(&self) -> &Groups {
        &self.own
    }

    /// What the person set as the commands take it, a JSON object by group and field; empty where nothing was set.
    pub fn text(&self) -> String {
        text(&self.own)
    }

    /// Puts what was set before in the place of what is there.
    pub fn set_own(&mut self, own: Groups) {
        self.own = own;
        self.drafts.clear();
    }

    /// The value in force of `field` of `group`: what the person set, else the module's own.
    pub fn value(&self, group: &str, field: &str) -> Option<&Value> {
        let path: Vec<String> = field.split('.').map(str::to_owned).collect();
        [&self.own, &self.module].into_iter().find_map(|groups| get(groups, (group, &path)))
    }

    /// Sets `field` of `group`; `None` goes back to the module's own value.
    pub fn set(&mut self, group: &str, field: &str, value: Option<Value>) {
        let path: Vec<String> = field.split('.').map(str::to_owned).collect();
        set(&mut self.own, (group, &path), value);
        self.drafts.remove(&(group.to_owned(), path));
    }

    /// The rows of all groups; `refused` stands at its row. Whether a value changed.
    pub fn ui(&mut self, ui: &mut Ui, refused: Option<Refused<'_>>) -> bool {
        let Self { groups, module, own, drafts, is_unread, drawn } = self;
        *is_unread = false;
        let before = own.clone();
        let mut set = Set { module, own, drafts };
        for Shown { form: group, .. } in groups {
            ui.strong(group.label.as_str());
            let here = refused.filter(|refused| refused.group == group.id);
            let fields = match &group.fields {
                Ok(fields) => fields,
                Err(why) => {
                    notice(ui, Tone::Crit, format!("The settings of {} cannot be shown: {why}", group.label));
                    continue;
                }
            };
            let has_row = |row: &&Row| !drawn.iter().any(|(id, field)| *id == group.id && row.path.first() == Some(field));
            let mut is_told = false;
            for row in fields.rows.iter().filter(has_row) {
                if let Err(why) = set.row(ui, (group, fields, row)) {
                    *is_unread = true;
                    notice(ui, Tone::Crit, why.trim_end());
                }
                if let Some(refused) = here.filter(|refused| is_at(refused.field, &row.path.join("."))) {
                    is_told = true;
                    notice(ui, Tone::Crit, refused.why);
                }
            }
            if let Some(refused) = here.filter(|_| !is_told) {
                notice(ui, Tone::Crit, refused.why);
            }
        }
        *own != before
    }

    /// The value of each group as the module takes it.
    ///
    /// # Errors
    ///
    /// Why a group has none: its model does not read, or what is set is too long.
    pub fn values(&self) -> Result<Vec<GroupValueOwned>, String> {
        let values = self.groups.iter().map(|Shown { form, model }| {
            let model = model.as_ref().ok_or_else(|| format!("The settings of {} do not read", form.label))?;
            let text = self.own.get(&form.id).map(Value::to_string);
            let layer = text
                .as_deref()
                .map(|text| eventfull_module_host::Layer { source: Source::Use, text: LayerText::Json(text) });
            let merged = model.merge(layer.as_slice()).map_err(|error| error.to_string())?;
            Ok(GroupValueOwned { group: form.id.clone(), value: merged.bytes })
        });
        values.collect()
    }
}

/// What a row reads and writes.
struct Set<'a> {
    module: &'a Groups,
    own: &'a mut Groups,
    drafts: &'a mut Drafts,
}

impl Set<'_> {
    /// Draws `row` with its editor and its reset. Why what is written is not taken.
    fn row(&mut self, ui: &mut Ui, (group, fields, row): (&GroupForm, &Fields, &Row)) -> Result<(), String> {
        let below = [(Layer::Module, self.module)];
        let tip = about(fields, row, fields.in_force(&group.id, row, &below).as_ref());
        let id = Id::unique(("sw_module_form.setting", &group.id, &row.path));
        let said = ui.horizontal_wrapped(|ui| {
            named(ui, row, tip.as_str());
            let edited = edit(ui, id, (group, fields, row), (&mut *self.own, &mut *self.drafts), &below);
            let edited = edited.ok_or("The module gives no value for it")??;
            let slid = slide(ui, (group, fields, row), (&mut *self.own, &mut *self.drafts), self.module);
            let off = (edited.taken.is_ok() && !is_own(self.own, group, row)).then_some("It has the module's own value");
            let back = ActionButton::icon(ph::ARROW_COUNTER_CLOCKWISE, format!("Reset {}", row.name), "Takes the module's own value");
            if ui.add(back.disabled_because(off)).clicked() {
                set(self.own, (&group.id, &row.path), None);
                self.drafts.remove(&(group.id.clone(), row.path.clone()));
                return Ok(());
            }
            edited
                .taken
                .and(slid)
                .map_err(|why| format!("This is no value, the last one that was stays. {why}"))
        });
        said.inner
    }
}

/// Whether `field` is `row` or something inside it.
fn is_at(field: &str, row: &str) -> bool {
    field.strip_prefix(row).is_some_and(|rest| rest.is_empty() || rest.starts_with(['.', '[']))
}
