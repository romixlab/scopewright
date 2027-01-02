//! The files the pages load, under names with a hash of their content, so a browser may keep them for good.

use crate::template::fill;
use crate::{Problem, Sources};
use std::collections::BTreeMap;
use sw_web_cli::sha256;

/// The digits of a file's SHA-256 in its name.
const DIGITS: usize = 16;

/// The files the pages load.
#[derive(Debug, Default)]
pub(crate) struct Assets {
    /// The files, by address.
    pub(crate) files: BTreeMap<String, Vec<u8>>,
    /// The address of each, by the name `asset:FILE` that pages and styles ask for it with.
    pub(crate) addresses: BTreeMap<String, String>,
}

impl Assets {
    /// Names the files of `sources`. The styles come last: they name fonts.
    pub(crate) fn of(sources: &Sources) -> (Self, Vec<Problem>) {
        let mut assets = Self::default();
        let mut problems = Vec::new();
        let (styles, others): (Vec<_>, Vec<_>) = sources.assets.iter().partition(|(name, _)| name.ends_with(".css"));
        for (name, bytes) in others {
            assets.add(name, bytes.clone());
        }
        for (name, bytes) in styles {
            let (style, missing) = fill(name, &String::from_utf8_lossy(bytes), &assets.addresses);
            problems.extend(missing);
            assets.add(name, style.into_bytes());
        }
        (assets, problems)
    }

    fn add(&mut self, name: &str, bytes: Vec<u8>) {
        let hash = sha256(&bytes);
        let hash = hash.get(..DIGITS).unwrap_or(&hash);
        let (stem, kind) = name.rsplit_once('.').unwrap_or((name, "bin"));
        let address = format!("/assets/{stem}-{hash}.{kind}");
        self.addresses.insert(format!("asset:{name}"), address.clone());
        self.files.insert(address, bytes);
    }

    /// The files of `kind`, such as `.css`, as text, by address.
    pub(crate) fn texts(&self, kind: &str) -> impl Iterator<Item = (&str, String)> {
        let of_kind = self.files.iter().filter(move |(address, _)| address.ends_with(kind));
        of_kind.map(|(address, bytes)| (address.as_str(), String::from_utf8_lossy(bytes).into_owned()))
    }
}
