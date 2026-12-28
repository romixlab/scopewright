//! A JSON Schema as a line of text, for the short answer of `describe` (AI-40): `{at: "0 s", name?: text}` in place of
//! its schema.

use crate::definitions::{Definitions, referred};
use serde_json::{Map, Value, json};

/// Most characters of the words beside an error's name.
const WORDS_MAX: usize = 72;

/// The types and the errors the commands of one answer name.
#[derive(Default)]
pub(crate) struct Named {
    types: Map<String, Value>,
    errors: Map<String, Value>,
}

impl Named {
    /// `schema` as text; each type it names is told once, in [Self::write].
    pub(crate) fn shape(&mut self, schema: &Value, defs: &Definitions) -> String {
        if let Some(name) = referred(schema) {
            if let (Some(held), false) = (defs.get(name), self.types.contains_key(name)) {
                // Its place is taken before its text is made: a type may name itself.
                self.types.insert(name.to_owned(), Value::Null);
                let told = self.shape(held, defs);
                self.types.insert(name.to_owned(), json!(told));
            }
            return name.to_owned();
        }
        if let Some(value) = schema.get("const") {
            return value.to_string();
        }
        if let Some(names) = schema["enum"].as_array() {
            return joined(names.iter().map(Value::to_string), " | ");
        }
        if let Some(forms) = forms(schema) {
            return self.either(schema, forms, defs);
        }
        self.typed(schema, defs)
    }

    /// A schema that says its `type`.
    fn typed(&mut self, schema: &Value, defs: &Definitions) -> String {
        match schema["type"].as_str() {
            Some("object") => self.object(schema, defs),
            Some("array") => self.list(schema, defs),
            Some("string") => text(schema),
            Some("integer") => integer(schema),
            Some(other) => other.to_owned(),
            None => "any".to_owned(),
        }
    }

    /// One of `forms`; a number or bytes with several ways to write it is one kind.
    fn either(&mut self, schema: &Value, forms: &[Value], defs: &Definitions) -> String {
        if schema.get("x-range").is_some() {
            return "integer".to_owned();
        }
        if forms.first().is_some_and(|form| form["type"] == "number") {
            return "number".to_owned();
        }
        if forms.iter().any(|form| form["items"]["maximum"] == 255 && form["type"] == "array") {
            let count = forms.iter().find_map(|form| form["minItems"].as_u64());
            return count.map_or_else(|| "bytes as hex".to_owned(), |count| format!("{count} bytes as hex"));
        }
        // What only a newer device sends is not what an agent writes.
        let known = forms.iter().filter(|form| !is_newer(form));
        let (null, known): (Vec<_>, Vec<_>) = known.partition(|form| form["type"] == "null");
        let mut told: Vec<String> = known.into_iter().map(|form| self.shape(form, defs)).collect();
        told.extend(null.first().map(|_| "null".to_owned()));
        told.join(" | ")
    }

    /// An object: `{at: "0 s", name?: text}`, a field that may be left out with a `?`.
    fn object(&mut self, schema: &Value, defs: &Definitions) -> String {
        let Some(fields) = schema["properties"].as_object() else {
            return "JSON object".to_owned();
        };
        let needed = schema["required"].as_array();
        let told = fields.iter().map(|(name, field)| {
            let is_needed = needed.is_some_and(|needed| needed.iter().any(|one| one == name));
            let optional = forms(field).and_then(|forms| forms.split_first()).filter(|(first, _)| first["type"] == "null");
            let shape = match optional {
                Some((_, [held])) if !is_needed => self.shape(held, defs),
                _ => self.shape(field, defs),
            };
            format!("{name}{}: {shape}", if is_needed { "" } else { "?" })
        });
        format!("{{{}}}", joined(told, ", "))
    }

    /// A list, `[T]`, with its most entries where it has a limit; a tuple, `[A, B]`.
    fn list(&mut self, schema: &Value, defs: &Definitions) -> String {
        if let Some(items) = schema["prefixItems"].as_array() {
            return format!("[{}]", joined(items.iter().map(|item| self.shape(item, defs)), ", "));
        }
        if schema["maxItems"] == 0 {
            return "[]".to_owned();
        }
        let item = self.shape(&schema["items"], defs);
        let least = schema["minItems"].as_u64();
        match schema["maxItems"].as_u64() {
            Some(most) if least == Some(most) => format!("[{item}] of {most}"),
            Some(most) => format!("[{item}] up to {most}"),
            None => format!("[{item}]"),
        }
    }

    /// The name under which the errors of type `schema` are told: each with a few words.
    pub(crate) fn errors(&mut self, schema: &Value, defs: &Definitions) -> String {
        let Some((name, forms)) = referred(schema).and_then(|name| Some((name, forms(defs.get(name)?)?))) else {
            return self.shape(schema, defs);
        };
        if !self.errors.contains_key(name) {
            let told = forms.iter().filter(|form| !is_newer(form)).map(|form| json!(error(form, defs)));
            self.errors.insert(name.to_owned(), told.collect());
        }
        name.to_owned()
    }

    /// Writes the types into the answer `out`.
    pub(crate) fn write_types(self, out: &mut Map<String, Value>) {
        if !self.types.is_empty() {
            out.insert("types".to_owned(), Value::Object(self.types));
        }
    }

    /// Writes the errors into the answer `out`.
    pub(crate) fn write_errors(self, out: &mut Map<String, Value>) {
        if !self.errors.is_empty() {
            out.insert("error_names".to_owned(), Value::Object(self.errors));
        }
    }
}

/// The forms `schema` lets a value have.
fn forms(schema: &Value) -> Option<&Vec<Value>> {
    schema["oneOf"].as_array().or_else(|| schema["anyOf"].as_array())
}

/// Whether `form` is that of a variant this app does not know.
fn is_newer(form: &Value) -> bool {
    form["pattern"].as_str().is_some_and(|pattern| pattern.starts_with("^<unknown"))
}

/// An error's name and the first words of its docs; of one that only wraps another, the names of those.
fn error(form: &Value, defs: &Definitions) -> String {
    let held = form["properties"].as_object().and_then(|fields| fields.iter().next());
    let name = form["const"].as_str().or(held.map(|(name, _)| name.as_str())).unwrap_or_default();
    let about = form["description"].as_str().unwrap_or_default();
    // Docs such as `{lookup}` stand for the text of the error it holds.
    let words = if about.starts_with('{') {
        held.map(|(_, held)| wrapped(held, defs)).unwrap_or_default()
    } else {
        first_words(about)
    };
    if words.is_empty() {
        name.to_owned()
    } else {
        format!("{name}: {words}")
    }
}

/// The names of the errors that `held`, what an error holds, is one of.
fn wrapped(held: &Value, defs: &Definitions) -> String {
    let fields = held["properties"].as_object().into_iter().flat_map(Map::values);
    let inner = core::iter::once(held).chain(fields).find_map(|field| forms(defs.get(referred(field)?)?));
    let known = inner.into_iter().flatten().filter(|form| !is_newer(form));
    let names = known.filter_map(|form| {
        let held = form["properties"].as_object().and_then(|fields| fields.keys().next());
        form["const"].as_str().or(held.map(String::as_str))
    });
    names.collect::<Vec<_>>().join(", ")
}

/// The first sentence or clause of `text`, cut at a word to [WORDS_MAX] characters.
fn first_words(text: &str) -> String {
    let end = [". ", "; ", ": "].iter().filter_map(|mark| text.find(mark)).min().unwrap_or(text.len());
    let (clause, _) = text.split_at(end);
    let clause = clause.trim_end_matches('.');
    if clause.chars().count() <= WORDS_MAX {
        return clause.to_owned();
    }
    let mut cut = String::new();
    for word in clause.split(' ') {
        if cut.chars().count() + word.chars().count() + 1 > WORDS_MAX {
            break;
        }
        cut.push_str(word);
        cut.push(' ');
    }
    format!("{}…", cut.trim_end())
}

/// A text, or a quantity as an example of how it is written.
fn text(schema: &Value) -> String {
    match (schema["x-unit"].as_str(), schema["maxLength"].as_u64()) {
        (Some("any"), _) => "quantity with its unit".to_owned(),
        (Some(unit), _) => format!("\"1 {unit}\""),
        (None, Some(most)) => format!("text up to {most}"),
        (None, None) => "text".to_owned(),
    }
}

/// An integer, with the range of one that is not a plain width.
fn integer(schema: &Value) -> String {
    let (least, most) = (schema["minimum"].as_i64(), schema["maximum"].as_i64());
    let is_plain = most.is_none_or(|most| (most.unsigned_abs() + 1).is_power_of_two()) && least.is_none_or(|least| least <= 0);
    match (is_plain, least, most) {
        (false, Some(least), Some(most)) => format!("integer {least} to {most}"),
        _ => "integer".to_owned(),
    }
}

fn joined(parts: impl Iterator<Item = String>, by: &str) -> String {
    parts.collect::<Vec<_>>().join(by)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The shape of the whole schema `document` and the types it names.
    fn told(document: Value) -> (String, Map<String, Value>) {
        let mut defs = Definitions::default();
        let schema = defs.take(document);
        let mut named = Named::default();
        (named.shape(&schema, &defs), named.types)
    }

    #[test]
    fn a_field_that_may_be_left_out_has_a_question_mark() {
        let schema = json!({ "type": "object", "required": ["at"], "properties": {
            "at": { "type": "string", "x-unit": "s" },
            "name": { "anyOf": [{ "type": "null" }, { "type": "string", "maxLength": 8 }] }
        } });
        assert_eq!(told(schema).0, "{at: \"1 s\", name?: text up to 8}");
    }

    #[test]
    fn a_type_that_names_itself_is_told_once() {
        let tree = json!({ "type": "array", "items": { "$ref": "#/$defs/Tree" } });
        let (shape, types) = told(json!({ "$ref": "#/$defs/Tree", "$defs": { "Tree": tree } }));
        assert_eq!((shape.as_str(), &types["Tree"]), ("Tree", &json!("[Tree]")));
    }

    #[test]
    fn long_words_are_cut_at_a_word() {
        let cut = first_words(&"word ".repeat(40));
        assert!(cut.ends_with("word…") && cut.chars().count() <= WORDS_MAX, "{cut}");
        assert_eq!(first_words("No such tape. It was removed."), "No such tape");
    }
}
