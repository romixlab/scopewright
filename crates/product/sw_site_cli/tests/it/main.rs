//! The website, made from the repository's own pages and a real release: a page that became untrue fails here.

mod changes;
mod claims;
mod colours;
mod command_line;
mod forward;
mod links;
mod pages;
mod parts;
mod pictures;
mod release;
mod sizes;

use std::path::PathBuf;
use sw_site_cli::{Error, Site, Sources, build, read_release};
use ve_release::manifest::Manifest;

/// The root of the repository.
fn root() -> PathBuf {
    PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../.."))
}

/// The repository's own pages, as of the release that the tests keep: the checks for a real publication hold then.
/// Each picture is a stand-in, so that a clone without the files of Git LFS passes too.
fn sources() -> Sources {
    let sources = Sources::read(&root()).expect("the sources are in the repository");
    let pictures = sources.pictures.keys().map(|name| (name.clone(), format!("the picture {name}").into_bytes()));
    Sources {
        version: release().version.to_string(),
        pictures: pictures.collect(),
        ..sources
    }
}

/// The manifest of Scopewright 0.36.1, as it was published.
fn release() -> Manifest {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/release/stable.json");
    read_release(&root(), path.as_ref()).expect("a signed release")
}

fn made(sources: &Sources) -> Result<Site, Error> {
    build(sources, &release(), None, false)
}

/// The pages of the repository.
fn site() -> Site {
    made(&sources()).unwrap_or_else(|error| panic!("{error}"))
}

/// The file `path` of `site` as text.
fn text<'a>(site: &'a Site, path: &str) -> &'a str {
    let bytes = site.files.get(path).unwrap_or_else(|| panic!("the site has {path}"));
    std::str::from_utf8(bytes).expect("it is a text")
}

/// What is wrong with the pages of `sources`, a line each.
fn problems(sources: &Sources) -> Vec<String> {
    match made(sources) {
        Ok(_) => Vec::new(),
        Err(Error::Problems(problems)) => problems.iter().map(|problem| format!("{}: {}", problem.at, problem.what)).collect(),
        Err(error) => panic!("{error}"),
    }
}

/// The repository's sources with `more` at the end of the download page.
fn with(more: &str) -> Sources {
    let mut sources = sources();
    sources.pages.get_mut("download.html").expect("the page").push_str(more);
    sources
}
