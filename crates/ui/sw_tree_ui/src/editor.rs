//! The editor of one value: a check box for a bool, a choice of variants with their fields for an enum, the fields of
//! a struct, a switch for an `Option`, and a text for any other type, red while it is no value of it. Names, texts,
//! units and ranges come from the model.

use crate::label::name;
use egui::{ComboBox, Id, TextEdit, Ui, WidgetType};
use sw_tree::form::{Hint, docs, words};
use sw_tree::{Choice, Field, Group, value};
use ve_theme::icons::ph;
use ve_theme::props::Segmented;
use ve_theme::{ActionButton, Tip, UiExt as _};
use ww_self::{ApiBundleOwned, TypeOwned};

/// Width of a value's text, in points.
const TEXT_WIDTH: f32 = 96.0;
/// Most variants that stand beside each other; more are a list that opens.
const SEGMENTS_MAX: usize = 4;

/// How values are written.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Style {
    /// As Rust, for a device's API: `Some(q!(5 ms))`.
    Rust,
    /// As a person writes a setting: `5 ms`.
    Plain,
}

/// The editor of one [Field].
#[derive(Clone, Copy)]
pub struct ValueEditor<'a> {
    model: &'a ApiBundleOwned,
    id: Id,
    named: &'a str,
    about: &'a str,
    style: Style,
}

impl<'a> ValueEditor<'a> {
    /// An editor of a value of `model`, named `named` for screen readers and tests, its widgets salted with `id`. Values
    /// are written as Rust.
    pub fn new(model: &'a ApiBundleOwned, id: Id, named: &'a str) -> Self {
        Self { model, id, named, about: "", style: Style::Rust }
    }

    /// Writes values as a person writes a setting: `5 ms`, a text without quotes, a unit or a range beside its value.
    pub fn plain(mut self) -> Self {
        self.style = Style::Plain;
        self
    }

    /// What the value is for, on hover.
    pub fn about(mut self, about: &'a str) -> Self {
        self.about = about;
        self
    }

    /// Draws the editor of `field`.
    pub fn show(self, ui: &mut Ui, field: &mut Field) {
        match field {
            Field::Bool(on) => {
                let check = Tip::new(self.named).text(self.told("On when checked")).show(ui.checkbox(on, ""));
                name(&check, WidgetType::Checkbox, self.named);
            }
            Field::Choice(choice) => self.choice(ui, choice),
            Field::Group(group) => self.group(ui, group),
            Field::Maybe { .. } => self.maybe(ui, field),
            Field::Text { .. } => self.text(ui, field),
        }
    }

    /// Draws the editor of `field`, then a button that takes it back to the default of its type.
    pub(crate) fn show_with_reset(self, ui: &mut Ui, field: &mut Field) {
        self.show(ui, field);
        let (off, tip) = match field.initial(self.model) {
            Ok(default) if default == *field => (Some("It is at its default".to_owned()), String::new()),
            Ok(default) => (None, format!("Takes the default: {}", default.brief(self.model))),
            Err(error) => (Some(format!("It has no default: {error}")), String::new()),
        };
        let reset = ActionButton::icon(ph::ARROW_COUNTER_CLOCKWISE, format!("Reset {}", self.named), tip).disabled_because(off);
        if ui.add(reset).clicked()
            && let Err(error) = field.initial(self.model).map(|default| *field = default)
        {
            failed(ui, &error);
        }
    }

    /// What the value is for, then `what`.
    fn told(&self, what: &str) -> String {
        if self.about.is_empty() {
            what.to_owned()
        } else {
            format!("{}\n\n{what}", self.about)
        }
    }

    /// The editor of the value inside this one that `key` tells from the others.
    fn inside<'b>(self, key: usize, named: &'b str, about: &'b str) -> ValueEditor<'b>
    where
        'a: 'b,
    {
        ValueEditor { id: self.id.with(key), named, about, ..self }
    }

    /// An enum: its variant, then the fields of that variant.
    fn choice(self, ui: &mut Ui, choice: &mut Choice) {
        let mut chosen = choice.variant.clone();
        if self.style == Style::Plain && choice.item.variants.len() <= SEGMENTS_MAX {
            let all = Segmented::new(&mut chosen).id_salt(self.id);
            let variants = choice.item.variants.iter();
            variants
                .fold(all, |all, variant| all.item(variant.ident.clone(), variant.ident.as_str(), docs(&variant.docs)))
                .show(ui);
        } else {
            self.list(ui, choice, &mut chosen);
        }
        if chosen != choice.variant
            && let Err(error) = choice.choose(&chosen, self.model)
        {
            failed(ui, &error);
        }
        let about: Vec<String> = choice.field_docs().collect();
        self.fields(ui, &mut choice.fields, &about);
    }

    /// The variants of an enum as a list that opens.
    fn list(self, ui: &mut Ui, choice: &Choice, chosen: &mut String) {
        let shown = ComboBox::from_id_salt(self.id).selected_text(chosen.as_str()).show_ui(ui, |ui| {
            for variant in &choice.item.variants {
                let row = ui.selectable_value(chosen, variant.ident.clone(), variant.ident.as_str());
                Tip::new(variant.ident.as_str()).text(docs(&variant.docs)).show(row);
            }
        });
        let now = choice.item.variants.iter().find(|variant| variant.ident == choice.variant);
        let now = now.map(|variant| docs(&variant.docs)).unwrap_or_default();
        let mut about = self.told(&format!("A variant of {}", choice.item.ident));
        if !now.is_empty() {
            about.push_str(&format!("\n\n{}: {now}", choice.variant));
        }
        let combo = Tip::new(self.named).text(about).show(shown.response);
        name(&combo, WidgetType::ComboBox, self.named);
    }

    /// The fields of a struct or a variant, each with its name before it; `about` says what each is for.
    fn fields(self, ui: &mut Ui, fields: &mut [(String, Field)], about: &[String]) {
        for (at, (ident, inner)) in fields.iter_mut().enumerate() {
            let about = about.get(at).map_or("", String::as_str);
            let words = words(ident);
            Tip::new(words.as_str()).value(ident.as_str()).text(about).show(ui.label(format!("{words}:")));
            let named = format!("{}.{ident}", self.named);
            self.inside(at, &named, about).show(ui, inner);
        }
    }

    /// A struct: its name, then each field's editor in braces.
    fn group(self, ui: &mut Ui, group: &mut Group) {
        let about: Vec<String> = group.defs().map(|(_, about)| about).collect();
        if self.style == Style::Plain {
            self.fields(ui, &mut group.fields, &about);
            return;
        }
        let ident = group.item.ident.split('<').next().unwrap_or_default();
        Tip::new(self.named)
            .text(self.told(&format!("A struct {}: fill in each field", group.item.ident)))
            .show(ui.label(format!("{ident} {{")));
        self.fields(ui, &mut group.fields, &about);
        ui.label("}");
    }

    /// An `Option`: a button that switches it between a value and none, then the value inside.
    fn maybe(self, ui: &mut Ui, maybe: &mut Field) {
        let some = matches!(maybe, Field::Maybe { inner: Some(_), .. });
        let clicked = match self.style {
            Style::Rust => {
                let (text, what) = if some {
                    ("Some", "Click to switch to None")
                } else {
                    ("None", "Click to switch to Some")
                };
                let switch = Tip::new(self.named).value(text).text(self.told(what)).show(ui.button(text));
                name(&switch, WidgetType::Button, &format!("{}: Some or None", self.named));
                switch.clicked()
            }
            Style::Plain => {
                let mut on = some;
                let check = ui.checkbox(&mut on, "Set");
                let check = Tip::new(self.named).text(self.told("Off: it has no value")).show(check);
                name(&check, WidgetType::Checkbox, &format!("Set {}", self.named));
                on != some
            }
        };
        if clicked && let Err(error) = maybe.set_some(!some, self.model) {
            failed(ui, &error);
        }
        if let Field::Maybe { inner: Some(inner), .. } = maybe {
            ValueEditor { id: self.id.with("some"), ..self }.show(ui, inner);
        }
    }

    /// Any other value: its text, red while it is none of its type.
    fn text(self, ui: &mut Ui, field: &mut Field) {
        let why = field.value(self.model).err();
        let Field::Text { ty, text, hint } = &mut *field else { return };
        let (ty, hint) = (ty.clone(), hint.clone());
        let mut written = match self.style {
            Style::Rust => text.clone(),
            Style::Plain => field.plain(self.model).unwrap_or_default(),
        };
        let edit = ui.scope(|ui| {
            if why.is_some() {
                ui.style_mut().visuals.override_text_color = Some(ui.tokens().colors.crit);
            }
            ui.add(TextEdit::singleline(&mut written).id(self.id).desired_width(TEXT_WIDTH))
        });
        name(&edit.inner, WidgetType::TextEdit, self.named);
        let changed = edit.inner.changed();
        Tip::new(self.named).text(self.told(&self.told_of(&ty, &hint, why.as_ref()))).show(edit.inner);
        if changed {
            match (self.style, field) {
                (Style::Rust, Field::Text { text, .. }) => *text = written,
                (_, field) => field.set_plain(&written, self.model),
            }
        }
        if self.style == Style::Plain {
            let beside = if hint.range.is_empty() { hint.unit } else { hint.range };
            if !beside.is_empty() {
                Tip::new("Values")
                    .text("The values it takes, or the unit of a number without one")
                    .show(ui.weak(beside));
            }
        }
    }

    /// What a text of type `ty` holds, or `why` it is no value; its unit and its range.
    fn told_of(&self, ty: &TypeOwned, hint: &Hint, why: Option<&value::ValueError>) -> String {
        let ty = ty.human_name(false, self.model).unwrap_or_default();
        let mut told = match (why, self.style) {
            (Some(error), _) => format!("Not a value of {ty}: {error}"),
            (None, Style::Rust) => {
                format!("A value of {ty}, written as a Rust expression; a quantity as q!(120 Ω) or a number in its unit")
            }
            (None, Style::Plain) if hint.unit.is_empty() => String::new(),
            (None, Style::Plain) => format!("With a unit, or a number in {}", hint.unit),
        };
        for (what, value) in [("Unit", &hint.unit), ("Range", &hint.range)] {
            if !value.is_empty() {
                if !told.is_empty() {
                    told.push('\n');
                }
                told.push_str(&format!("{what}: {value}"));
            }
        }
        told
    }
}

/// Says at the editor why a change was not taken.
fn failed(ui: &mut Ui, error: &sw_tree::FormError) {
    let crit = ui.tokens().colors.crit;
    ui.colored_label(crit, error.to_string());
}
