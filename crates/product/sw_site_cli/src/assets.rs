//! The files the pages load, under names with a hash of their content, so a browser may keep them for good.

use crate::pictures::LfsPointer;
use crate::template::fill;
use crate::{Problem, Sources};
use exact_units::Bytes;
use std::collections::BTreeMap;
use sw_web_cli::sha256;

/// The digits of a file's SHA-256 in its name.
const DIGITS: usize = 16;

/// The files the pages load.
#[derive(Debug, Default)]
pub(crate) struct Assets {
    /// The files, by address.
    pub(crate) files: BTreeMap<String, Vec<u8>>,
    /// The files of which only the pointer of Git LFS is here: their names and sizes, by address.
    pub(crate) missing: BTreeMap<String, (String, Bytes<u64>)>,
    /// The address of each, by the name `asset:FILE` that pages and styles ask for it with.
    pub(crate) addresses: BTreeMap<String, String>,
}

impl Assets {
    /// Names the fonts, logos, single scripts and pictures of `sources`.
    pub(crate) fn of(sources: &Sources) -> Self {
        let mut assets = Self::default();
        for (name, bytes) in &sources.assets {
            assets.add(name, bytes.clone());
        }
        for (name, bytes) in &sources.pictures {
            match LfsPointer::of(bytes) {
                Some(pointer) => {
                    let address = assets.name(name, &pointer.sha256);
                    assets.missing.insert(address, (name.clone(), pointer.size));
                }
                None => assets.add(name, bytes.clone()),
            }
        }
        assets
    }

    /// Adds the style sheet `name` with the addresses of the files it asks for; what it asks for that is not there.
    pub(crate) fn add_style(&mut self, name: &str, style: &str) -> Vec<Problem> {
        let (style, problems) = fill(name, style, &self.addresses);
        self.add(name, style.into_bytes());
        problems
    }

    pub(crate) fn add(&mut self, name: &str, bytes: Vec<u8>) {
        let address = self.name(name, &sha256(&bytes));
        self.files.insert(address, bytes);
    }

    /// The address of the file `name`, whose content has the SHA-256 `hash`.
    fn name(&mut self, name: &str, hash: &str) -> String {
        let hash = hash.get(..DIGITS).unwrap_or(hash);
        let (stem, kind) = name.rsplit_once('.').unwrap_or((name, "bin"));
        let address = format!("/assets/{stem}-{hash}.{kind}");
        self.addresses.insert(format!("asset:{name}"), address.clone());
        address
    }

    /// The files of `kind`, such as `.css`, as text, by address.
    pub(crate) fn texts(&self, kind: &str) -> impl Iterator<Item = (&str, String)> {
        let of_kind = self.files.iter().filter(move |(address, _)| address.ends_with(kind));
        of_kind.map(|(address, bytes)| (address.as_str(), String::from_utf8_lossy(bytes).into_owned()))
    }

    /// Every address, also of files that are not here.
    pub(crate) fn all(&self) -> impl Iterator<Item = &str> {
        self.files.keys().chain(self.missing.keys()).map(String::as_str)
    }

    /// The size of a picture at `address`, which no compression makes smaller.
    pub(crate) fn size(&self, address: &str) -> Option<Bytes<u64>> {
        let here = self.files.get(address).map(|bytes| Bytes::new(bytes.len() as u64));
        here.or_else(|| self.missing.get(address).map(|(_, size)| *size))
    }
}
