//! Where the pages lead and what they load: every address of the site exists, and nothing comes from another server.

use crate::html::{Piece, Tag, pieces};
use crate::{ORIGIN, Problem};
use std::collections::{BTreeMap, BTreeSet};

/// The addresses of this server that the web build brings (PLAT-6).
const APP: [&str; 1] = ["/run/"];

/// Attributes no page has: the server's content security policy refuses them, or they tell another server of a visit.
const REFUSED: [&str; 4] = ["style", "ping", "http-equiv", "srcdoc"];

/// Elements no page has.
const REFUSED_ELEMENTS: [&str; 6] = ["base", "embed", "form", "iframe", "object", "style"];

/// Words of a script that stores something about a visitor, or talks to another server.
const REFUSED_IN_SCRIPTS: [&str; 6] = ["cookie", "sendBeacon", "http://", "https://", "WebSocket", "EventSource"];

/// The site as its links see it.
pub(crate) struct Addresses<'a> {
    /// The ids on each page, by its address.
    pages: BTreeMap<&'a str, BTreeSet<&'a str>>,
    /// The addresses of the files the pages load.
    assets: BTreeSet<&'a str>,
    /// Why no page may link to some of the pages yet, by their addresses.
    unlisted: &'a BTreeMap<String, String>,
}

impl<'a> Addresses<'a> {
    /// The addresses of `pages`, each with its HTML, and of `assets`; those of `unlisted` are for no link.
    pub(crate) fn of(
        pages: &'a BTreeMap<String, String>,
        assets: impl Iterator<Item = &'a str>,
        unlisted: &'a BTreeMap<String, String>,
    ) -> Self {
        let ids = |html: &'a str| {
            let tags = tags(html);
            tags.iter().filter_map(|tag| tag.get("id")).collect()
        };
        Self {
            pages: pages.iter().map(|(address, html)| (address.as_str(), ids(html))).collect(),
            assets: assets.collect(),
            unlisted,
        }
    }

    /// What is wrong with the links and the files of the page `html` at `at`.
    pub(crate) fn check(&self, at: &str, html: &str) -> Vec<Problem> {
        let tags = tags(html);
        let mut problems: Vec<String> = tags.iter().flat_map(|tag| self.of_tag(at, tag)).collect();
        let mut ids = BTreeSet::new();
        let twice = tags.iter().filter_map(|tag| tag.get("id")).filter(|id| !ids.insert(*id));
        problems.extend(twice.map(|id| format!("the id {id} is there twice")));
        problems.into_iter().map(|what| Problem::new(at, what)).collect()
    }

    fn of_tag(&self, at: &str, tag: &Tag<'_>) -> Vec<String> {
        let mut problems = Vec::new();
        if REFUSED_ELEMENTS.contains(&tag.name) {
            problems.push(format!("<{}> has no place on a page of this site", tag.name));
        }
        if tag.name == "script" && tag.get("src").is_none() {
            problems.push("a script stands in the page: the policy of the server allows only files".to_owned());
        }
        for (name, value) in &tag.attributes {
            if REFUSED.contains(name) || name.starts_with("on") {
                problems.push(format!("<{} {name}> has no place on a page of this site", tag.name));
                continue;
            }
            problems.extend(self.of_attribute(at, tag, name, value));
        }
        problems
    }

    /// Why the address in the attribute `name` of `tag` is wrong.
    fn of_attribute(&self, at: &str, tag: &Tag<'_>, name: &str, value: &str) -> Option<String> {
        match (tag.name, name) {
            ("a", "href") => self.visit(at, value),
            ("link", "href") if tag.get("rel") == Some("canonical") => {
                (value != format!("{ORIGIN}{at}")).then(|| format!("its canonical address is {value}"))
            }
            (_, "src" | "href" | "poster" | "data" | "data-film") => self.load(value),
            (_, "srcset") => value.split(',').filter_map(|one| one.split_whitespace().next()).find_map(|one| self.load(one)),
            _ => None,
        }
    }

    /// Why the link `href` on the page at `at` leads nowhere.
    fn visit(&self, at: &str, href: &str) -> Option<String> {
        if is_outside(href) {
            return None;
        }
        if !is_here(href) {
            return Some(format!("the link {href} starts with none of https://, mailto:, / and #"));
        }
        let (address, id) = href.split_once('#').map_or((href, None), |(address, id)| (address, Some(id)));
        let address = if address.is_empty() { at } else { address };
        if APP.contains(&address.split('?').next().unwrap_or_default()) || self.assets.contains(address) {
            return None;
        }
        let Some(ids) = self.pages.get(address) else {
            return Some(format!("the link {href} leads to no page"));
        };
        if let Some(why) = self.unlisted.get(address).filter(|_| address != at) {
            return Some(format!("the link {href} leads to a page that is not listed yet: {why}"));
        }
        let is_lost = id.is_some_and(|id| !ids.contains(id));
        is_lost.then(|| format!("the link {href} leads to no id of that page"))
    }

    /// Why the file at `address` cannot be loaded.
    fn load(&self, address: &str) -> Option<String> {
        if address.starts_with('#') || self.assets.contains(address) {
            return None;
        }
        Some(if is_here(address) {
            format!("{address} is no file of the site")
        } else {
            format!("{address} is a request to another server")
        })
    }

    /// What is wrong with what the style sheet `css`, named `at`, loads.
    pub(crate) fn check_style(&self, at: &str, css: &str) -> Vec<Problem> {
        let loaded = css.split("url(").skip(1).filter_map(|rest| rest.split_once(')'));
        let loaded = loaded.filter_map(|(address, _)| self.load(address.trim().trim_matches(['"', '\''])));
        let imports = css.contains("@import").then(|| "@import loads another style sheet: put all into one".to_owned());
        loaded.chain(imports).map(|what| Problem::new(at, what)).collect()
    }
}

/// Whether `href` leads off the site, which is not looked at.
fn is_outside(href: &str) -> bool {
    href.starts_with("https://") || href.starts_with("mailto:")
}

/// Whether `href` is an address or an id of this site.
fn is_here(href: &str) -> bool {
    href.starts_with('#') || (href.starts_with('/') && !href.starts_with("//"))
}

/// What the script `js`, named `at`, must not do.
pub(crate) fn check_script(at: &str, js: &str) -> Vec<Problem> {
    let found = REFUSED_IN_SCRIPTS.into_iter().filter(|word| js.contains(word));
    found
        .map(|word| Problem::new(at, format!("has \"{word}\": a script here keeps nothing of a visitor and asks no other server")))
        .collect()
}

/// The tags of `html`. A page that does not come apart has none here: the check of the claims reports it.
pub(crate) fn tags(html: &str) -> Vec<Tag<'_>> {
    let pieces = pieces(html).unwrap_or_default().into_iter();
    pieces.filter_map(|piece| if let Piece::Open(tag) = piece { Some(tag) } else { None }).collect()
}
