//! Pages with `{{NAME}}` where the build writes a value.

use crate::{Error, Problem};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::Path;

/// What a page says of itself between `+++` lines at its top, in TOML.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Front {
    pub(crate) title: String,
    /// One or two sentences, for a search engine and the preview of a link.
    pub(crate) description: String,
    /// Its address on the site: one that ends with `/`, or `/404.html`.
    pub(crate) path: String,
}

/// The front matter and the content of the page `text` in the file `name`.
///
/// # Errors
///
/// [`Error::Front`] for a page without its front matter, or with another.
pub(crate) fn page<'a>(name: &str, text: &'a str) -> Result<(Front, &'a str), Error> {
    let parts = text.strip_prefix("+++\n").and_then(|text| text.split_once("\n+++\n"));
    let (front, content) = parts.unwrap_or(("", text));
    let front = toml::from_str(front).map_err(|error| Error::Front(Path::new("site/pages").join(name), error))?;
    Ok((front, content))
}

/// `text`, named `at`, with each `{{NAME}}` replaced by its value, and what it asks for that is not there. A value is
/// written as it is.
pub(crate) fn fill(at: &str, text: &str, values: &BTreeMap<String, String>) -> (String, Vec<Problem>) {
    let mut parts = text.split("{{");
    let mut filled = parts.next().unwrap_or_default().to_owned();
    let mut problems = Vec::new();
    for part in parts {
        let Some((name, rest)) = part.split_once("}}") else {
            problems.push(Problem::new(at, "a {{ is not closed"));
            continue;
        };
        match values.get(name) {
            Some(value) => filled += value,
            None => problems.push(Problem::new(at, format!("asks for {{{{{name}}}}}, which the build does not know"))),
        }
        filled += rest;
    }
    (filled, problems)
}
