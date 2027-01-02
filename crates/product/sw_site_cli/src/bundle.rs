//! The style sheets and scripts of the pages, put together from small files: one of each for the whole site, and one for
//! a page that has more.

use crate::{Error, Problem, Sources};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};

/// `site/site.toml`: what every page loads, in this order.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Shared {
    pub(crate) styles: Vec<String>,
    pub(crate) scripts: Vec<String>,
}

impl Shared {
    /// # Errors
    ///
    /// [`Error::List`] for a text that is no such list.
    pub(crate) fn read(text: &str) -> Result<Self, Error> {
        toml::from_str(text).map_err(|error| Error::List("site/site.toml", error))
    }
}

/// Puts the files together and remembers which it took.
pub(crate) struct Bundles<'a> {
    sources: &'a Sources,
    styles: BTreeSet<&'a str>,
    scripts: BTreeSet<&'a str>,
    pub(crate) problems: Vec<Problem>,
}

impl<'a> Bundles<'a> {
    pub(crate) fn new(sources: &'a Sources) -> Self {
        Self {
            sources,
            styles: BTreeSet::new(),
            scripts: BTreeSet::new(),
            problems: Vec::new(),
        }
    }

    /// The style sheets `names` in one text, for the file `at`.
    pub(crate) fn styles(&mut self, at: &str, names: &[String]) -> String {
        together(at, "styles", names, &self.sources.styles, &mut self.styles, &mut self.problems)
    }

    /// The scripts `names` in one text, for the file `at`.
    pub(crate) fn scripts(&mut self, at: &str, names: &[String]) -> String {
        together(at, "scripts", names, &self.sources.scripts, &mut self.scripts, &mut self.problems)
    }

    /// The files that no page has.
    pub(crate) fn unused(&self) -> Vec<Problem> {
        let left = |folder: &str, all: &BTreeMap<String, String>, used: &BTreeSet<&str>| {
            let left = all.keys().filter(|name| !used.contains(name.as_str()));
            left.map(|name| Problem::new(&format!("site/{folder}/{name}"), "no page has it"))
                .collect::<Vec<_>>()
        };
        let mut problems = left("styles", &self.sources.styles, &self.styles);
        problems.extend(left("scripts", &self.sources.scripts, &self.scripts));
        problems
    }
}

fn together<'a>(
    at: &str,
    folder: &str,
    names: &[String],
    all: &'a BTreeMap<String, String>,
    used: &mut BTreeSet<&'a str>,
    problems: &mut Vec<Problem>,
) -> String {
    let mut text = String::new();
    for name in names {
        let Some((name, part)) = all.get_key_value(name) else {
            problems.push(Problem::new(at, format!("asks for site/{folder}/{name}, which is not there")));
            continue;
        };
        used.insert(name);
        text += &bare(part);
    }
    text
}

/// `text` without the space at the start of its lines, its empty lines, and its lines and blocks that are comments alone.
fn bare(text: &str) -> String {
    let mut is_comment = false;
    let mut kept = String::with_capacity(text.len());
    for line in text.lines().map(str::trim) {
        is_comment |= line.starts_with("/*");
        if !(is_comment || line.is_empty() || line.starts_with("//")) {
            kept += line;
            kept.push('\n');
        }
        is_comment &= !line.ends_with("*/");
    }
    kept
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comments_stay_in_the_sources() {
        let text = "/* The colours,\n   and more. */\n\n:root {\n  --a: 1; /* kept */\n}\n// gone\nf(1); // kept\n";
        assert_eq!(bare(text), ":root {\n--a: 1; /* kept */\n}\nf(1); // kept\n");
    }
}
