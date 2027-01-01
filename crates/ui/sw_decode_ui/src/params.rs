//! The parameters of a decoder as a form made from their type, for any decoder that has some.

use egui::Ui;
use eventfull_module_api::SettingsGroupOwned;
use std::collections::BTreeMap;
use sw_api::sw_library_api::DecoderDetailOwned;
use sw_decode::DecoderKind;
use sw_module_form::{ModuleForm, Refused};

/// The forms, by the ids of their decoders.
pub(crate) type Forms = BTreeMap<String, ParamsForm>;

/// Parameters to attach a decoder with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Given {
    /// The hash of their type, as the decoder told it with the type.
    pub(crate) hash: [u8; 8],
    pub(crate) bytes: Vec<u8>,
}

/// A parameter the decoder refuses.
struct Wrong {
    /// The field; empty when no field alone is to blame.
    field: String,
    why: String,
}

/// What a person set of the parameters of one decoder.
pub(crate) struct ParamsForm {
    /// What the form was made from: the hash, the type and the first values.
    made_from: (Given, Vec<u8>),
    group: SettingsGroupOwned,
    form: ModuleForm,
    /// The parameters as they are now, or why there are none.
    bytes: Result<Vec<u8>, String>,
    wrong: Option<Wrong>,
}

/// Draws the parameters of `decoder` with why the session `refused` them, and gives them. A decoder without any, such as a
/// script, has no form. `changed` is set once the person changed one.
///
/// # Errors
///
/// Why it cannot be attached with what is set.
pub(crate) fn show(
    ui: &mut Ui,
    decoder: &DecoderDetailOwned,
    forms: &mut Forms,
    (refused, changed): (Option<&str>, &mut bool),
) -> Result<Given, String> {
    let first = first_of(decoder);
    if decoder.params_model.is_empty() {
        if let Some(why) = refused {
            ve_theme::props::notice(ui, ve_theme::Tone::Crit, why);
        }
        return Ok(first);
    }
    let id = decoder.info.id.as_str();
    if !forms.get(id).is_some_and(|form| form.is_of(decoder)) {
        // two panels in one window have a form of the same decoder each
        forms.insert(id.to_owned(), ParamsForm::new(decoder, format!("{id}.{:?}", ui.scope_id())));
    }
    let Some(form) = forms.get_mut(id) else { return Ok(first) };
    *changed |= form.ui(ui, id, refused);
    form.given()
}

/// The parameters `decoder` starts with.
fn first_of(decoder: &DecoderDetailOwned) -> Given {
    Given {
        hash: decoder.params_hash,
        bytes: decoder.params_initial.to_vec(),
    }
}

impl ParamsForm {
    fn new(decoder: &DecoderDetailOwned, group: String) -> Self {
        let first = first_of(decoder);
        let model = decoder.params_model.to_vec();
        let group = SettingsGroupOwned {
            id: group,
            label: format!("{} parameters", decoder.info.name.as_str()),
            model: model.clone(),
            initial: first.bytes.clone(),
        };
        Self {
            form: form_of(&group),
            group,
            bytes: Ok(first.bytes.clone()),
            made_from: (first, model),
            wrong: None,
        }
    }

    /// Whether it is still the form of `decoder`: a decoder of the same id may take others in another build.
    fn is_of(&self, decoder: &DecoderDetailOwned) -> bool {
        let (first, model) = &self.made_from;
        first.hash == decoder.params_hash && first.bytes == *decoder.params_initial && *model == *decoder.params_model
    }

    /// Draws the rows. Whether a value changed.
    fn ui(&mut self, ui: &mut Ui, id: &str, refused: Option<&str>) -> bool {
        let wrong = self.wrong.as_ref().map(|wrong| (wrong.field.as_str(), wrong.why.as_str()));
        let shown = wrong.or(refused.map(|why| ("", why)));
        let shown = shown.map(|(field, why)| Refused { group: &self.group.id, field, why });
        if !self.form.ui(ui, shown) {
            return false;
        }
        self.bytes = self.bytes_of(&self.form);
        let kind = sw_decode::decoder(id).filter(|kind| kind.params().hash == self.made_from.0.hash);
        self.wrong = kind.and_then(|kind| self.wrong_of(&kind));
        true
    }

    /// The parameters set, unless they are refused or a field holds no value.
    fn given(&self) -> Result<Given, String> {
        if self.form.is_unread() {
            return Err("A parameter is no value: correct it or reset it".to_owned());
        }
        if let Some(wrong) = &self.wrong {
            return Err(format!("A parameter is refused: {}", wrong.why));
        }
        Ok(Given { hash: self.made_from.0.hash, bytes: self.bytes.clone()? })
    }

    /// The parameters `form` has; where nothing is set, the decoder's own first ones as they came.
    fn bytes_of(&self, form: &ModuleForm) -> Result<Vec<u8>, String> {
        if form.own().is_empty() {
            return Ok(self.made_from.0.bytes.clone());
        }
        let value = form.values()?.into_iter().next();
        value.map(|value| value.value).ok_or_else(|| "The parameters have no value".to_owned())
    }

    /// What `kind` refuses of the parameters set, at the field that is to blame: the one with whose first value it takes
    /// the others.
    fn wrong_of(&self, kind: &DecoderKind) -> Option<Wrong> {
        let why = kind.make(self.bytes.as_ref().ok()?).err()?.0;
        let own = self.form.own();
        let set = own.get(&self.group.id).and_then(|fields| fields.as_object());
        let mut without = form_of(&self.group);
        let mut is_to_blame = |field: &String| {
            without.set_own(own.clone());
            without.set(&self.group.id, field, None);
            self.bytes_of(&without).is_ok_and(|bytes| kind.make(&bytes).is_ok())
        };
        let field = set.and_then(|fields| fields.keys().find(|field| is_to_blame(field)));
        Some(Wrong { field: field.cloned().unwrap_or_default(), why })
    }
}

/// The form of the one group `group`.
fn form_of(group: &SettingsGroupOwned) -> ModuleForm {
    ModuleForm::new(std::slice::from_ref(group), std::slice::from_ref(&group.id))
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_api::sw_library_api::DecoderInfoOwned;
    use ww_api::prelude::MaxLen;

    fn decoder(id: &str, (hash, model, initial): ([u8; 8], &[u8], &[u8])) -> DecoderDetailOwned {
        DecoderDetailOwned {
            info: DecoderInfoOwned {
                id: MaxLen::new(id.to_owned()).expect("short"),
                name: MaxLen::new(id.to_owned()).expect("short"),
                description: MaxLen::new(String::new()).expect("short"),
            },
            inputs: MaxLen::new(Vec::new()).expect("none"),
            outputs: MaxLen::new(Vec::new()).expect("none"),
            params_hash: hash,
            params_model: MaxLen::new(model.to_vec()).expect("short"),
            params_initial: MaxLen::new(initial.to_vec()).expect("short"),
            lines: MaxLen::new(Vec::new()).expect("none"),
        }
    }

    #[test]
    fn a_script_is_attached_without_parameters() {
        let given = first_of(&decoder("script:7", ([3; 8], &[], &[])));
        assert_eq!((given.hash, given.bytes), ([3; 8], Vec::new()));
    }

    #[test]
    fn a_form_is_for_the_type_it_was_made_from() {
        let old = decoder("one", ([1; 8], &[9], &[5]));
        let form = ParamsForm::new(&old, "one".to_owned());
        assert!(form.is_of(&old));
        for other in [([2; 8], [9], [5]), ([1; 8], [8], [5]), ([1; 8], [9], [6])] {
            let (hash, model, initial) = other;
            assert!(!form.is_of(&decoder("one", (hash, &model, &initial))), "{other:?}");
        }
        let given = form.given().expect("a type that does not read keeps no decoder from its first parameters");
        assert_eq!(given, Given { hash: [1; 8], bytes: vec![5] });
    }
}
