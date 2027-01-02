//! `site/facts.toml`: what the pages tell of the app, each fact with the features that back it, and the lists of them.

use crate::claims;
use crate::html::escape;
use serde::Deserialize;
use std::collections::BTreeMap;

/// Where a link to a file of the repository leads, before the version's tag.
const FILES: &str = "https://github.com/romixlab/scopewright/blob";

/// Everything in `site/facts.toml`.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Facts {
    #[serde(default)]
    fact: BTreeMap<String, Fact>,
    /// The whole list, in groups, in the order of the page.
    #[serde(default)]
    group: Vec<Group>,
    /// Shorter lists, such as those of a field of work, by name.
    #[serde(default)]
    list: BTreeMap<String, Vec<String>>,
}

/// One thing the app can do.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Fact {
    name: String,
    /// A state that a page may claim.
    state: String,
    /// The features that have to be in that state. The name links to the first.
    features: Vec<String>,
    text: String,
    /// It needs a Portwright or another `WireWeaver` device.
    #[serde(default)]
    needs_device: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Group {
    name: String,
    facts: Vec<String>,
}

/// The facts as the pages show them.
pub(crate) struct Shown<'a> {
    pub(crate) facts: &'a Facts,
    /// The file of each feature, by id.
    pub(crate) files: &'a BTreeMap<String, String>,
}

impl Shown<'_> {
    /// One line: the names of the facts `keys` with their states.
    pub(crate) fn line(&self, keys: &str) -> Result<String, String> {
        let items = keys.split_whitespace().map(|key| {
            let fact = self.fact(key)?;
            Ok(format!(
                "<li class=\"{}\" data-claim=\"{}\"><a href=\"{}\" title=\"{}\">{}</a> <span class=\"st\">{}</span></li>",
                fact.state,
                fact.claim(),
                self.link(fact),
                escape(&fact.text),
                escape(&fact.name),
                claims::label(&fact.state)
            ))
        });
        let items: String = items.collect::<Result<_, String>>()?;
        Ok(format!("<ul class=\"inapp\" aria-label=\"In the app\">{items}</ul>"))
    }

    /// The items of the list `name`.
    pub(crate) fn list(&self, name: &str) -> Result<String, String> {
        let keys = self.facts.list.get(name).ok_or_else(|| format!("facts.toml has no list {name}"))?;
        self.items(keys)
    }

    /// Every group with its heading.
    pub(crate) fn all(&self) -> Result<String, String> {
        let group = |group: &Group| {
            let items = self.items(&group.facts)?;
            Ok(format!(
                "<section class=\"grp\"><h3>{}</h3><ul class=\"fl\">\n{items}</ul></section>\n",
                escape(&group.name)
            ))
        };
        self.facts.group.iter().map(group).collect()
    }

    fn items(&self, keys: &[String]) -> Result<String, String> {
        keys.iter().map(|key| self.fact(key).map(|fact| self.item(fact))).collect()
    }

    fn item(&self, fact: &Fact) -> String {
        let need = if fact.needs_device {
            " <span class=\"need\">Needs a device.</span>"
        } else {
            ""
        };
        format!(
            "<li class=\"f {}\" data-claim=\"{}\"><h3><a href=\"{}\">{}</a></h3><span class=\"st\">{}</span><p>{}{need}</p></li>\n",
            fact.state,
            fact.claim(),
            self.link(fact),
            escape(&fact.name),
            claims::label(&fact.state),
            escape(&fact.text)
        )
    }

    fn fact(&self, key: &str) -> Result<&Fact, String> {
        self.facts.fact.get(key).ok_or_else(|| format!("facts.toml has no fact {key}"))
    }

    /// The page of the first feature; one without a file is told by the check of the claims.
    fn link(&self, fact: &Fact) -> String {
        let file = fact.features.first().and_then(|id| self.files.get(id));
        format!("{FILES}/v{{{{version}}}}/{}", file.map_or("FEATURES.md", String::as_str))
    }
}

impl Fact {
    fn claim(&self) -> String {
        format!("{} {}", self.state, self.features.join(" "))
    }
}
