//! Pages with `{{NAME}}` where the build writes a value, and `{{PART KEY="VALUE"}}` where it writes a part.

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
    /// Why no page may link here yet, where that is so. The page is made, but the sitemap does not have it, and search
    /// engines are asked to leave it out.
    #[serde(default)]
    pub(crate) unlisted: Option<String>,
    /// Its own styles after those of the site, as files of `site/styles`.
    #[serde(default)]
    pub(crate) styles: Vec<String>,
    /// Its own scripts after those of the site, as files of `site/scripts`.
    #[serde(default)]
    pub(crate) scripts: Vec<String>,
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
    let mut problems = Vec::new();
    let mut value = |name: &str| {
        let value = values.get(name).cloned();
        value.unwrap_or_else(|| {
            problems.push(Problem::new(at, format!("asks for {{{{{name}}}}}, which the build does not know")));
            String::new()
        })
    };
    let (filled, is_open) = replaced(text, &mut value);
    problems.extend(is_open.then(|| Problem::new(at, "a {{ is not closed")));
    (filled, problems)
}

/// `text` with what `with` makes of the inside of each `{{...}}`, and whether one is not closed.
pub(crate) fn replaced(text: &str, with: &mut dyn FnMut(&str) -> String) -> (String, bool) {
    let mut parts = text.split("{{");
    let mut filled = parts.next().unwrap_or_default().to_owned();
    let mut is_open = false;
    for part in parts {
        let Some((inside, rest)) = part.split_once("}}") else {
            is_open = true;
            continue;
        };
        filled += &with(inside);
        filled += rest;
    }
    (filled, is_open)
}

/// The units that stay on one line with their number.
const UNITS: [&str; 18] = [
    "fs", "ps", "ns", "µs", "ms", "s", "min", "h", "Hz", "kHz", "MHz", "ppm", "ppb", "GB", "MB", "kB", "A", "V",
];

/// `html` with a space that does not break between a number and its unit, in its texts alone.
pub(crate) fn keep_units(html: &str) -> String {
    let mut kept = String::with_capacity(html.len());
    for (at, part) in html.split_inclusive(['<', '>']).enumerate() {
        // A page that is right has a tag in each second part.
        kept += &if at % 2 == 0 { keep_in_text(part) } else { part.to_owned() };
    }
    kept
}

fn keep_in_text(text: &str) -> String {
    let mut words = text.split(' ');
    let mut kept = words.next().unwrap_or_default().to_owned();
    for word in words {
        let unit = word.split(|c: char| !c.is_alphabetic()).next().unwrap_or_default();
        let is_kept = kept.ends_with(|c: char| c.is_ascii_digit()) && UNITS.contains(&unit);
        kept.push(if is_kept { '\u{a0}' } else { ' ' });
        kept += word;
    }
    kept
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_keeps_its_unit_in_texts_alone() {
        let html = "<p title=\"8 ns\">In 8 ns, 3 h and 4 members; 2 V</p>";
        assert_eq!(keep_units(html), "<p title=\"8 ns\">In 8\u{a0}ns, 3\u{a0}h and 4 members; 2\u{a0}V</p>");
    }
}
