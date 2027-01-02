//! Puts the pages together and refuses ones that are not fit to be published.

use crate::assets::Assets;
use crate::changelog::Changes;
use crate::claims::{self, States};
use crate::html::escape;
use crate::links::{Addresses, check_script};
use crate::release::{mismatch, values};
use crate::template::{fill, page};
use crate::{Error, ORIGIN, Problem, Sources, Weight, changelog};
use std::collections::BTreeMap;
use std::path::Path;
use sw_web_cli::{FileEntry, START_PAGE, write_entry};
use ve_release::manifest::Manifest;

/// The address of the missing page.
const MISSING: &str = "/404.html";

/// The script that leads a dongle's visitors on from the front page.
const FORWARD: &str = "asset:device.js";

/// What the pages may ask for, by name.
type Values = BTreeMap<String, String>;

/// The website, ready to be written.
#[derive(Debug, Clone)]
pub struct Site {
    /// The files, by their path in the folder.
    pub files: BTreeMap<String, Vec<u8>>,
    /// What a first visit to each page downloads.
    pub weights: Vec<Weight>,
}

/// Makes the pages of `sources` that offer `release`. With the manifest of the web build in `web` it is checked that
/// the app is there to open. A preview may offer another version than that of the sources: each page then says that it is
/// one, and asks search engines to leave it out.
///
/// # Errors
///
/// [`Error::Problems`] with everything that is wrong with the pages, and [`Error::Front`] for a page that does not say
/// what it is.
pub fn build(sources: &Sources, release: &Manifest, web: Option<&sw_web_cli::Manifest>, is_preview: bool) -> Result<Site, Error> {
    let (assets, mut problems) = Assets::of(sources);
    if !is_preview {
        problems.extend(mismatch(&sources.version, release));
        problems.extend(web.and_then(|web| wrong_app(web, release)));
    }
    problems.extend(claimed(sources));
    let (values, missing) = offered(sources, release, &assets, is_preview);
    problems.extend(missing);
    let (pages, wrong) = composed(sources, &values, is_preview)?;
    problems.extend(wrong);
    problems.extend(linked(&pages, &assets));
    let weights = pages
        .iter()
        .map(|(address, html)| Weight::of(address, html, &assets))
        .collect::<Result<Vec<_>, _>>()?;
    problems.extend(weights.iter().flat_map(Weight::over));
    if problems.is_empty() {
        Ok(Site { files: files(pages, assets, is_preview), weights })
    } else {
        Err(Error::Problems(problems))
    }
}

/// What the pages may ask for, and why a part of it is missing.
fn offered(sources: &Sources, release: &Manifest, assets: &Assets, is_preview: bool) -> (Values, Option<Problem>) {
    let mut values = values(release);
    values.extend(assets.addresses.clone());
    values.extend(install_command(&sources.readme).map(|line| ("install".to_owned(), escape(line))));
    values.insert("preview".to_owned(), if is_preview { PREVIEW.to_owned() } else { String::new() });
    let changes = changelog::changes(&sources.changelog, &release.version);
    let (changes, problem) = changes.map_or_else(|problem| (Changes::default(), Some(problem)), |changes| (changes, None));
    values.extend([("changes".to_owned(), changes.sections), ("versions".to_owned(), changes.index)]);
    (values, problem)
}

/// Every page's HTML by its address, and what is wrong with their own texts.
fn composed(sources: &Sources, values: &Values, is_preview: bool) -> Result<(BTreeMap<String, String>, Vec<Problem>), Error> {
    let mut pages = BTreeMap::new();
    let mut problems = Vec::new();
    for (name, text) in &sources.pages {
        let (address, html, missing) = compose(sources, name, text, values, is_preview)?;
        problems.extend(missing);
        if address != MISSING && !(address.starts_with('/') && address.ends_with('/')) {
            problems.push(Problem::new(name, format!("its path {address} does not start and end with /")));
        }
        if pages.insert(address.clone(), html).is_some() {
            problems.push(Problem::new(name, format!("another page has the address {address} too")));
        }
    }
    Ok((pages, problems))
}

/// What each page of a preview says at its top.
const PREVIEW: &str =
    "<p class=\"preview\">This is a preview of the website. Its texts may be about a newer version than its downloads.</p>";

/// Why the app of the web build `web` is not the one that the pages lead to.
fn wrong_app(web: &sw_web_cli::Manifest, release: &Manifest) -> Option<Problem> {
    let has_start = web.files.iter().any(|file| file.path == START_PAGE);
    let what = if !has_start {
        format!("has no {START_PAGE}, where the pages lead to")
    } else if web.version != release.version.to_string() {
        format!("is of version {}, and the release is {}", web.version, release.version)
    } else {
        return None;
    };
    Some(Problem::new("the web build", what))
}

/// What the layout and the pages say of features that is not so.
fn claimed(sources: &Sources) -> Vec<Problem> {
    let states: States = sources.features.iter().filter_map(|file| claims::state_of(file)).collect();
    let pages = sources
        .pages
        .iter()
        .map(|(name, text)| (name.as_str(), page(name, text).map_or(text.as_str(), |(_, content)| content)));
    let all = pages.chain([("layout.html", sources.layout.as_str())]);
    all.flat_map(|(name, html)| claims::check(name, html, &states)).collect()
}

/// The line of the README that installs the app.
fn install_command(readme: &str) -> Option<&str> {
    readme.lines().find(|line| line.starts_with("curl ") && line.ends_with("/install.sh | sh"))
}

/// The address and the HTML of the page `text` in the file `name`, and what it asks for that is not there.
fn compose(sources: &Sources, name: &str, text: &str, values: &Values, is_preview: bool) -> Result<(String, String, Vec<Problem>), Error> {
    let (front, content) = page(name, text)?;
    let (content, mut problems) = fill(name, content, values);
    let mut values = values.clone();
    let forward = values
        .get(FORWARD)
        .filter(|_| front.path == "/")
        .map(|address| format!("<script src=\"{address}\"></script>"));
    let mut head = String::new();
    if front.path != MISSING {
        head += &format!("<link rel=\"canonical\" href=\"{ORIGIN}{}\">\n", escape(&front.path));
    }
    if is_preview || front.path == MISSING {
        head += "<meta name=\"robots\" content=\"noindex\">\n";
    }
    if front.path == "/" && forward.is_none() {
        problems.push(Problem::new(name, "has no script device.js, which leads a dongle's visitors to the app"));
    }
    values.extend([
        ("title".to_owned(), escape(&front.title)),
        ("description".to_owned(), escape(&front.description)),
        ("address".to_owned(), escape(&format!("{ORIGIN}{}", front.path))),
        ("first".to_owned(), forward.unwrap_or_default()),
        ("head".to_owned(), head),
        ("content".to_owned(), content),
    ]);
    let (html, missing) = fill("layout.html", &sources.layout, &values);
    problems.extend(missing);
    Ok((front.path, claims::without_claims(&html), problems))
}

/// What is wrong with where the pages lead and what they load.
fn linked(pages: &BTreeMap<String, String>, assets: &Assets) -> Vec<Problem> {
    let addresses = Addresses::of(pages, assets.files.keys().map(String::as_str));
    let mut problems: Vec<Problem> = pages.iter().flat_map(|(at, html)| addresses.check(at, html)).collect();
    problems.extend(assets.texts(".css").flat_map(|(at, style)| addresses.check_style(at, &style)));
    problems.extend(assets.texts(".js").flat_map(|(at, script)| check_script(at, &script)));
    problems.extend(
        ["/", MISSING]
            .iter()
            .filter(|at| !pages.contains_key(**at))
            .map(|at| Problem::new(at, "the site has no such page")),
    );
    problems
}

/// The start of a sitemap.
const SITEMAP: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<urlset xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\">\n";

/// Every file of the site, by its path in the folder.
fn files(pages: BTreeMap<String, String>, assets: Assets, is_preview: bool) -> BTreeMap<String, Vec<u8>> {
    let listed = pages.keys().filter(|address| *address != MISSING);
    let listed: String = listed.map(|address| format!("<url><loc>{ORIGIN}{address}</loc></url>\n")).collect();
    let sitemap = format!("{SITEMAP}{listed}</urlset>\n");
    let robots = if is_preview {
        "User-agent: *\nDisallow: /\n".to_owned()
    } else {
        format!("User-agent: *\nDisallow:\n\nSitemap: {ORIGIN}/sitemap.xml\n")
    };
    let mut files = BTreeMap::from([
        ("sitemap.xml".to_owned(), sitemap.into_bytes()),
        ("robots.txt".to_owned(), robots.into_bytes()),
    ]);
    for (address, html) in pages {
        let index = if address.ends_with('/') { "index.html" } else { "" };
        files.insert(format!("{}{index}", address.trim_start_matches('/')), html.into_bytes());
    }
    files.extend(assets.files.into_iter().map(|(address, bytes)| (address.trim_start_matches('/').to_owned(), bytes)));
    files
}

impl Site {
    /// Writes the site to the folder `out`, which must be empty or new; its files in order, with their hashes. Those
    /// under `assets/` get compressed files beside them, as those of the app do. The pages get none: they change in
    /// place, and a page must never stand beside the compressed file of an earlier one.
    ///
    /// # Errors
    ///
    /// [`Error::Served`] for a file that cannot be written.
    pub fn write(&self, out: &Path) -> Result<Vec<FileEntry>, Error> {
        let write = |(path, bytes): (&String, &Vec<u8>)| write_entry(out, path.clone(), bytes, path.starts_with("assets/"));
        Ok(self.files.iter().map(write).collect::<Result<Vec<_>, _>>()?)
    }
}
