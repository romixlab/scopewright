//! The editor of one value: a check box for a bool, a choice of variants with their fields for an enum, the fields of
//! a struct, a switch for an `Option`, and a text for any other type, red while it is no value of it. Names, texts,
//! units and ranges come from the model.

use crate::label::name;
use egui::{ComboBox, Id, Label, TextEdit, TextStyle, TextWrapMode, Ui, WidgetText, WidgetType};
use sw_tree::form::{Hint, docs, label, words};
use sw_tree::{Choice, Field, FormError, Group, value};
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

/// A change of a field that could not be made.
#[derive(Clone)]
struct Refused {
    why: String,
    /// The field then; once it is another one, the message is over.
    at: Field,
}

/// Starts the next line of a row that wraps when a control `width` points wide does not fit: a text field and a list
/// would else pass the view's edge.
fn make_room(ui: &mut Ui, width: f32) {
    if ui.layout().main_wrap() && ui.available_size_before_wrap().x < width {
        ui.end_row();
    }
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
        let made = match field {
            Field::Bool(on) => {
                let check = Tip::new(self.named).text(self.told("On when checked")).show(ui.checkbox(on, ""));
                name(&check, WidgetType::Checkbox, self.named);
                Ok(())
            }
            Field::Choice(choice) => self.choice(ui, choice),
            Field::Group(group) => {
                self.group(ui, group);
                Ok(())
            }
            Field::Maybe { .. } => self.maybe(ui, field),
            Field::Text { .. } => {
                self.text(ui, field);
                Ok(())
            }
        };
        self.refused(ui, field, made);
    }

    /// Says why the last change of `field` was not `made`, until the field changes.
    fn refused(self, ui: &mut Ui, field: &Field, made: Result<(), FormError>) {
        let key = self.id.with("refused");
        if let Err(error) = made {
            let refused = Refused { why: error.to_string(), at: field.clone() };
            ui.data_mut(|data| data.insert_temp(key, refused));
        }
        let Some(refused) = ui.data(|data| data.get_temp::<Refused>(key)) else {
            return;
        };
        if refused.at == *field {
            let crit = ui.tokens().colors.crit;
            ui.colored_label(crit, refused.why);
        } else {
            ui.data_mut(|data| data.remove::<Refused>(key));
        }
    }

    /// Draws the editor of `field`, then a button that takes it back to the default of its type.
    pub(crate) fn show_with_reset(self, ui: &mut Ui, field: &mut Field) {
        self.show(ui, field);
        let default = field.initial(self.model);
        let (off, tip) = match &default {
            Ok(default) if *default == *field => (Some("It is at its default".to_owned()), String::new()),
            Ok(default) => (None, format!("Takes the default: {}", default.brief(self.model))),
            Err(error) => (Some(format!("It has no default: {error}")), String::new()),
        };
        let reset = ActionButton::icon(ph::ARROW_COUNTER_CLOCKWISE, format!("Reset {}", self.named), tip).disabled_because(off);
        if ui.add(reset).clicked()
            && let Ok(default) = default
        {
            *field = default;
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

    /// The variant `ident` as it is written: its name in the code for Rust, else in words.
    fn variant(self, ident: &str) -> String {
        match self.style {
            Style::Rust => ident.to_owned(),
            Style::Plain => label(ident),
        }
    }

    /// An enum: its variant, then the fields of that variant. Why the variant chosen could not be taken.
    fn choice(self, ui: &mut Ui, choice: &mut Choice) -> Result<(), FormError> {
        let mut chosen = choice.variant.clone();
        if self.style == Style::Plain && choice.item.variants.len() <= SEGMENTS_MAX {
            let all = Segmented::new(&mut chosen).id_salt(self.id);
            let variants = choice.item.variants.iter();
            variants
                .fold(all, |all, variant| {
                    all.item(variant.ident.clone(), self.variant(&variant.ident), docs(&variant.docs))
                })
                .show(ui);
        } else {
            self.list(ui, choice, &mut chosen);
        }
        // the variant it has already changes nothing
        let made = choice.choose(&chosen, self.model);
        let about: Vec<String> = choice.field_docs().collect();
        self.fields(ui, &mut choice.fields, &about);
        made
    }

    /// The variants of an enum as a list that opens.
    fn list(self, ui: &mut Ui, choice: &Choice, chosen: &mut String) {
        let written = self.variant(chosen);
        let text = WidgetText::from(written.as_str()).into_galley(ui, Some(TextWrapMode::Extend), f32::INFINITY, TextStyle::Button);
        let spacing = ui.spacing();
        let around = spacing.icon_width + spacing.icon_spacing + 2.0 * spacing.button_padding.x;
        make_room(ui, spacing.combo_width.max(text.size().x + around));
        let shown = ComboBox::from_id_salt(self.id).selected_text(written).show_ui(ui, |ui| {
            for variant in &choice.item.variants {
                let written = self.variant(&variant.ident);
                let row = ui.selectable_value(chosen, variant.ident.clone(), written.as_str());
                Tip::new(written).text(docs(&variant.docs)).show(row);
            }
        });
        let now = choice.item.variants.iter().find(|variant| variant.ident == choice.variant);
        let now = now.map(|variant| docs(&variant.docs)).unwrap_or_default();
        let mut about = self.told(&format!("A variant of {}", choice.item.ident));
        if !now.is_empty() {
            about.push_str(&format!("\n\n{}: {now}", self.variant(&choice.variant)));
        }
        let combo = Tip::new(self.named).text(about).show(shown.response);
        name(&combo, WidgetType::ComboBox, self.named);
    }

    /// The fields of a struct or a variant, each with its name before it, as Rust writes them or in words; `about` says what
    /// each is for.
    fn fields(self, ui: &mut Ui, fields: &mut [(String, Field)], about: &[String]) {
        let count = fields.len();
        for (at, (ident, inner)) in fields.iter_mut().enumerate() {
            let about = about.get(at).map_or("", String::as_str);
            let words = words(ident);
            let written = match self.style {
                Style::Rust => format!("{ident}: "),
                Style::Plain => format!("{words}:"),
            };
            Tip::new(words).value(ident.as_str()).text(about).show(ui.label(written));
            let named = format!("{}.{ident}", self.named);
            self.inside(at, &named, about).show(ui, inner);
            if self.style == Style::Rust && at.saturating_add(1) < count {
                ui.add(Label::new(", ").selectable(false));
            }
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
            .show(ui.label(format!("{ident} {{ ")));
        self.fields(ui, &mut group.fields, &about);
        ui.label(" }");
    }

    /// An `Option`: a button that switches it between a value and none, then the value inside. Why it could not be
    /// switched.
    fn maybe(self, ui: &mut Ui, maybe: &mut Field) -> Result<(), FormError> {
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
        let made = if clicked { maybe.set_some(!some, self.model) } else { Ok(()) };
        if let Field::Maybe { inner: Some(inner), .. } = maybe {
            ValueEditor { id: self.id.with("some"), ..self }.show(ui, inner);
        }
        made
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
        make_room(ui, TEXT_WIDTH);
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
