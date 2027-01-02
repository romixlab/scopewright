//! What a first visit to each page downloads, and how much that may be.

use crate::assets::Assets;
use crate::links::tags;
use crate::{Error, Problem};
use std::collections::BTreeSet;
use std::path::PathBuf;
use sw_web_cli::gzip;
use ww_si::Bytes;

/// The front page's HTML, style and scripts at most.
const FRONT_CODE_MAX: Bytes<u64> = Bytes::new(30_000);

/// The front page with its fonts and pictures at most.
const FRONT_MAX: Bytes<u64> = Bytes::new(130_000);

/// The changelog at most: it grows with every release, and one of 2026 added up to 35 kB. When it is reached, older
/// versions move to a page of their own.
const CHANGES_MAX: Bytes<u64> = Bytes::new(160_000);

/// Any other page at most.
const PAGE_MAX: Bytes<u64> = Bytes::new(80_000);

/// What a first visit to a page downloads, each file compressed with gzip where that makes it smaller. A browser that
/// takes brotli downloads less.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Weight {
    /// The page's address.
    pub page: String,
    /// Its HTML, styles and scripts.
    pub code: Bytes<u64>,
    /// All of it, with fonts and pictures.
    pub total: Bytes<u64>,
}

impl Weight {
    /// Weighs the page `html` at `page` with every file it names. Of two pictures for light and dark both count.
    ///
    /// # Errors
    ///
    /// [`Error::File`] when a file cannot be compressed.
    pub(crate) fn of(page: &str, html: &str, assets: &Assets) -> Result<Self, Error> {
        let html_size = packed(page, html.as_bytes())?;
        let mut weight = Self { page: page.to_owned(), code: html_size, total: html_size };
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

/// The addresses of the files that `html` and its styles load, each once.
fn loaded(html: &str, assets: &Assets) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    for tag in tags(html).iter().filter(|tag| tag.name != "a") {
        let named = [tag.get("src"), tag.get("href"), tag.get("srcset")];
        let named = named.into_iter().flatten().flat_map(|value| value.split([' ', ',']));
        found.extend(named.filter(|address| assets.files.contains_key(*address)).map(str::to_owned));
    }
    let styles = assets.texts(".css").filter(|(address, _)| found.contains(*address)).map(|(_, style)| style);
    let fonts: Vec<String> = styles.flat_map(|style| in_style(&style)).collect();
    found.extend(fonts);
    found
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
