//! What a first visit to each page downloads, and how much that may be.

use crate::assets::Assets;
use crate::html::Tag;
use crate::links::tags;
use crate::{Error, Problem};
use std::collections::BTreeSet;
use std::path::PathBuf;
use sw_web_cli::gzip;
use ww_si::Bytes;

/// The front page's HTML, style and scripts at most.
const FRONT_CODE_MAX: Bytes<u64> = Bytes::new(85_000);

/// The front page with its fonts at most; its pictures come later.
const FRONT_MAX: Bytes<u64> = Bytes::new(180_000);

/// The changelog at most: it grows with every release, and one of 2026 added up to 35 kB. When it is reached, older
/// versions move to a page of their own.
const CHANGES_MAX: Bytes<u64> = Bytes::new(160_000);

/// Any other page at most.
const PAGE_MAX: Bytes<u64> = Bytes::new(130_000);

/// What a first visit to a page downloads, each file compressed with gzip where that makes it smaller. A browser that
/// takes brotli downloads less.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Weight {
    /// The page's address.
    pub page: String,
    /// Its HTML, styles and scripts.
    pub code: Bytes<u64>,
    /// All of it, with fonts and the pictures that are seen first.
    pub total: Bytes<u64>,
    /// The pictures that a browser loads only when the visitor scrolls to them, each in its largest width, in one theme.
    pub pictures: Bytes<u64>,
}

impl Weight {
    /// Weighs the page `html` at `page` with every file it names. Of two pictures for light and dark both count.
    ///
    /// # Errors
    ///
    /// [`Error::File`] when a file cannot be compressed.
    pub(crate) fn of(page: &str, html: &str, assets: &Assets) -> Result<Self, Error> {
        let html_size = packed(page, html.as_bytes())?;
        let mut weight = Self {
            page: page.to_owned(),
            code: html_size,
            total: html_size,
            pictures: later(html, assets),
        };
        for address in loaded(html, assets) {
            let Some(bytes) = assets.files.get(&address) else { continue };
            let size = packed(&address, bytes)?;
            weight.total = weight.total.saturating_add(size);
            if address.ends_with(".css") || address.ends_with(".js") {
                weight.code = weight.code.saturating_add(size);
            }
        }
        Ok(weight)
    }

    /// The limits it is over.
    pub(crate) fn over(&self) -> Vec<Problem> {
        let total_max = match self.page.as_str() {
            "/" => FRONT_MAX,
            "/changes/" => CHANGES_MAX,
            _ => PAGE_MAX,
        };
        let code = (self.page == "/").then_some(("its HTML, styles and scripts are", self.code, FRONT_CODE_MAX));
        let all = ("it is", self.total, total_max);
        let over = code.into_iter().chain([all]).filter(|(_, size, max)| size > max);
        over.map(|(what, size, max)| Problem::new(&self.page, format!("{what} {} bytes, over the limit of {}", size.get(), max.get())))
            .collect()
    }
}

/// The largest sizes of the pictures of `html` that are loaded later. A dark picture beside its light one and the
/// stills for a browser without scripts do not count.
fn later(html: &str, assets: &Assets) -> Bytes<u64> {
    let mut sum = Bytes::new(0);
    let mut largest = Bytes::new(0);
    let mut is_counted = true;
    for tag in tags(html) {
        if !matches!(tag.name, "picture" | "source" | "img") {
            is_counted = tag.name != "noscript" && !tag.get("class").is_some_and(|class| class.contains("in-dark"));
        }
        let named = tag.get("srcset").into_iter().flat_map(|value| value.split([' ', ',']));
        let sizes = named.filter_map(|address| assets.size(address));
        largest = sizes.fold(largest, Bytes::max);
        if tag.name == "img" && is_later(&tag) {
            sum = if is_counted { sum.saturating_add(largest) } else { sum };
            largest = Bytes::new(0);
        }
    }
    sum
}

fn is_later(tag: &Tag<'_>) -> bool {
    tag.get("loading") == Some("lazy")
}

/// The addresses of the files that `html` and its styles load at once, each once.
fn loaded(html: &str, assets: &Assets) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    let mut sources = Vec::new();
    for tag in tags(html).iter().filter(|tag| tag.name != "a") {
        // What a source names is loaded with the picture that follows it.
        if tag.name == "source" {
            sources.push(tag.clone());
            continue;
        }
        let before = std::mem::take(&mut sources);
        if is_later(tag) {
            continue;
        }
        for tag in before.iter().chain([tag]) {
            take(tag, assets, &mut found);
        }
    }
    let styles = assets.texts(".css").filter(|(address, _)| found.contains(*address)).map(|(_, style)| style);
    let fonts: Vec<String> = styles.flat_map(|style| in_style(&style)).collect();
    found.extend(fonts);
    found
}

/// Adds the files that `tag` names to `found`.
fn take(tag: &Tag<'_>, assets: &Assets, found: &mut BTreeSet<String>) {
    let named = [tag.get("src"), tag.get("href"), tag.get("srcset")];
    let named = named.into_iter().flatten().flat_map(|value| value.split([' ', ',']));
    found.extend(named.filter(|address| assets.files.contains_key(*address)).map(str::to_owned));
}

/// The addresses in the `url(...)` of `style`.
fn in_style(style: &str) -> Vec<String> {
    let urls = style.split("url(").skip(1).filter_map(|rest| rest.split_once(')'));
    urls.map(|(address, _)| address.trim_matches(['"', '\'']).to_owned()).collect()
}

fn packed(name: &str, bytes: &[u8]) -> Result<Bytes<u64>, Error> {
    let gzip = gzip(bytes).map_err(|error| Error::File(PathBuf::from(name), error))?;
    Ok(Bytes::new(gzip.len().min(bytes.len()) as u64))
}
