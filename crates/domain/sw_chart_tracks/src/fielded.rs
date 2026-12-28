//! An object of a chart's document, read field by field: each fault names its place.

use crate::SpecError;
use serde_json::{Map, Value};

/// Longest title, path or name in it, in bytes.
const TEXT_MAX: usize = 256;
/// Most names in one list of it.
const NAMES_MAX: usize = 64;

/// An object of the document and where it is.
pub(crate) struct Fielded<'v> {
    object: &'v Map<String, Value>,
    at: String,
}

impl<'v> Fielded<'v> {
    pub(crate) fn of(value: &'v Value, at: &str) -> Result<Self, SpecError> {
        let object = value.as_object().ok_or_else(|| SpecError::new(at, "an object belongs here"))?;
        Ok(Self { object, at: at.to_owned() })
    }

    /// The field `name` with its place in the document.
    pub(crate) fn place(&self, name: &str) -> String {
        if self.at.is_empty() {
            name.to_owned()
        } else {
            format!("{}.{name}", self.at)
        }
    }

    pub(crate) fn wrong(&self, name: &str, why: &str) -> SpecError {
        SpecError::new(self.place(name), why)
    }

    pub(crate) fn missing(&self, name: &str) -> SpecError {
        self.wrong(name, "is missing")
    }

    /// No field but `known`.
    pub(crate) fn only(&self, known: &[&str]) -> Result<(), SpecError> {
        match self.object.keys().find(|name| !known.contains(&name.as_str())) {
            Some(name) => Err(self.wrong(name, &format!("no such field: {}", known.join(", ")))),
            None => Ok(()),
        }
    }

    /// The value of `name`; `None` for one left out or null.
    pub(crate) fn get(&self, name: &str) -> Option<&'v Value> {
        self.object.get(name).filter(|value| !value.is_null())
    }

    pub(crate) fn given(&self, name: &str) -> Result<&'v Value, SpecError> {
        self.get(name).ok_or_else(|| self.missing(name))
    }

    pub(crate) fn text(&self, name: &str) -> Result<Option<String>, SpecError> {
        self.text_upto(name, TEXT_MAX)
    }

    /// A text of at most `length_max` bytes.
    pub(crate) fn text_upto(&self, name: &str, length_max: usize) -> Result<Option<String>, SpecError> {
        let Some(value) = self.get(name) else { return Ok(None) };
        let text = value.as_str().filter(|text| !text.is_empty() && text.len() <= length_max);
        let text = text.ok_or_else(|| self.wrong(name, &format!("a text of at most {length_max} bytes belongs here")))?;
        Ok(Some(text.to_owned()))
    }

    pub(crate) fn flag(&self, name: &str) -> Result<Option<bool>, SpecError> {
        let Some(value) = self.get(name) else { return Ok(None) };
        value.as_bool().map(Some).ok_or_else(|| self.wrong(name, "true or false belongs here"))
    }

    /// A length of time in seconds, above 0.
    pub(crate) fn length(&self, name: &str) -> Result<Option<f64>, SpecError> {
        let Some(value) = self.get(name) else { return Ok(None) };
        let length = value.as_f64().filter(|length| *length > 0.0 && length.is_finite());
        length.map(Some).ok_or_else(|| self.wrong(name, "seconds above 0 belong here"))
    }

    pub(crate) fn list(&self, name: &str) -> Result<Option<&'v [Value]>, SpecError> {
        let Some(value) = self.get(name) else { return Ok(None) };
        value
            .as_array()
            .map(|list| Some(list.as_slice()))
            .ok_or_else(|| self.wrong(name, "a list belongs here"))
    }

    pub(crate) fn names(&self, name: &str) -> Result<Vec<String>, SpecError> {
        let list = self.list(name)?.unwrap_or_default();
        let names = list.iter().map(|value| value.as_str().filter(|text| text.len() <= TEXT_MAX).map(str::to_owned));
        let names: Option<Vec<String>> = names.collect();
        let names = names.filter(|names| names.len() <= NAMES_MAX);
        names.ok_or_else(|| self.wrong(name, &format!("a list of at most {NAMES_MAX} names belongs here")))
    }

    /// A number that `goes`; `what` it is.
    pub(crate) fn number(&self, name: &str, goes: &dyn Fn(f64) -> bool, what: &str) -> Result<Option<f64>, SpecError> {
        let Some(value) = self.get(name) else { return Ok(None) };
        let number = value.as_f64().filter(|number| goes(*number));
        number.map(Some).ok_or_else(|| self.wrong(name, &format!("{what} belongs here")))
    }

    /// Two numbers, the first under the second.
    pub(crate) fn rising_pair(&self, name: &str) -> Result<Option<[f64; 2]>, SpecError> {
        let Some(list) = self.list(name)? else { return Ok(None) };
        let numbers: Option<Vec<f64>> = list.iter().map(Value::as_f64).collect();
        match numbers.as_deref() {
            Some([low, high]) if low < high => Ok(Some([*low, *high])),
            _ => Err(self.wrong(name, "two numbers belong here, the first under the second")),
        }
    }
}

/// The name of `value` in a document, by the table `names`.
pub(crate) fn name_of<T: Copy + PartialEq>(names: &[(T, &'static str, &str)], value: T) -> Option<&'static str> {
    names.iter().find(|(of, ..)| *of == value).map(|(_, name, _)| *name)
}

/// The value of `names` that field `field` names.
pub(crate) fn named<T: Copy>(input: &Fielded<'_>, field: &str, names: &[(T, &str, &str)]) -> Result<Option<T>, SpecError> {
    let Some(name) = input.text(field)? else { return Ok(None) };
    let found = names.iter().find(|(_, known, _)| *known == name).map(|(value, ..)| *value);
    let known = || names.iter().map(|(_, name, _)| *name).collect::<Vec<_>>().join(", ");
    found
        .map(Some)
        .ok_or_else(|| input.wrong(field, &format!("one of these belongs here: {}", known())))
}
