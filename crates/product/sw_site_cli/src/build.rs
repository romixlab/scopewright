//! Puts the pages together and refuses ones that are not fit to be published.

use crate::assets::Assets;
use crate::bundle::{Bundles, Shared};
use crate::changelog::Changes;
use crate::claims::{self, States};
use crate::facts::{Facts, Shown};
use crate::html::escape;
use crate::links::{Addresses, check_script, tags};
use crate::parts::Parts;
use crate::release::{mismatch, values};
use crate::shots::{Pictures, Places, Shots};
use crate::template::{Front, fill, keep_units, page};
use crate::{Error, ORIGIN, Problem, Sources, Weight, changelog};
use std::collections::{BTreeMap, BTreeSet};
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
    /// The pictures that are not in `files`, as only the pointers of Git LFS were there. Only a preview may lack any.
    pub missing: Vec<String>,
}

/// What the pages are written with.
struct Kit<'a> {
    sources: &'a Sources,
    facts: Facts,
    shots: Shots,
    places: Places,
    /// The file of each feature, by id.
    files: BTreeMap<String, String>,
    states: States,
    is_preview: bool,
}

/// The pages while they are written.
struct Pages<'a> {
    assets: Assets,
    bundles: Bundles<'a>,
    /// What the pages may ask for, but for the addresses in `assets`.
    values: Values,
    html: BTreeMap<String, String>,
    /// Why no page may link to some of them, by their addresses.
    unlisted: BTreeMap<String, String>,
    /// The sections that the pages have.
    sections: BTreeSet<String>,
    problems: Vec<Problem>,
}

/// Makes the pages of `sources` that offer `release`.
///
/// With the manifest of the web build in `web` it is checked that
/// the app is there to open. A preview may offer another version than that of the sources: each page then says that it is
/// one, and asks search engines to leave it out. A preview may also lack pictures.
///
/// # Errors
///
/// [`Error::Problems`] with everything that is wrong with the pages, [`Error::Front`] for a page that does not say what
/// it is, and [`Error::List`] and [`Error::Shots`] for a list that is not understood.
pub fn build(sources: &Sources, release: &Manifest, web: Option<&sw_web_cli::Manifest>, is_preview: bool) -> Result<Site, Error> {
    let kit = Kit::of(sources, is_preview)?;
    let (values, missing) = offered(sources, release, is_preview);
    let mut pages = Pages::with(values, sources)?;
    pages.problems.extend(missing);
    if !is_preview {
        pages.problems.extend(mismatch(&sources.version, release));
        pages.problems.extend(web.and_then(|web| wrong_app(web, release)));
        pages.problems.extend(absent(&pages.assets));
    }
    pages.problems.extend(claims::check("layout.html", &sources.layout, &kit.states));
    for (name, text) in &sources.pages {
        pages.add(&kit, name, text)?;
    }
    let weights = pages.html.iter().map(|(address, html)| Weight::of(address, html, &pages.assets));
    let weights = weights.collect::<Result<Vec<_>, _>>()?;
    let mut problems = std::mem::take(&mut pages.problems);
    problems.extend(pages.unused(sources));
    problems.extend(pages.linked());
    problems.extend(weights.iter().flat_map(Weight::over));
    if problems.is_empty() {
        let missing = pages.assets.missing.values().map(|(name, _)| name.clone()).collect();
        Ok(Site { files: files(pages, is_preview), weights, missing })
    } else {
        Err(Error::Problems(problems))
    }
}

/// What the pages may ask for, but for the addresses of files, and why a part of it is missing.
fn offered(sources: &Sources, release: &Manifest, is_preview: bool) -> (Values, Option<Problem>) {
    let mut values = values(release);
    values.extend(install_command(&sources.readme).map(|line| ("install".to_owned(), escape(line))));
    values.insert("preview".to_owned(), if is_preview { PREVIEW.to_owned() } else { String::new() });
    values.insert("logo".to_owned(), drawing(&sources.logo));
    let changes = changelog::changes(&sources.changelog, &release.version);
    let (changes, problem) = changes.map_or_else(|problem| (Changes::default(), Some(problem)), |changes| (changes, None));
    values.extend([("changes".to_owned(), changes.sections), ("versions".to_owned(), changes.index)]);
    (values, problem)
}

/// The inside of the logo `svg` in the colours of the page around it, which are those of the theme.
fn drawing(svg: &str) -> String {
    let inside = svg
        .split_once('>')
        .and_then(|(_, rest)| rest.rsplit_once("</svg>"))
        .map_or("", |(inside, _)| inside);
    inside.replace("#1a1a1a", "currentColor").replace("#c8141c", "var(--red)")
}

/// Which pictures are only pointers, and how to get them.
fn absent(assets: &Assets) -> Option<Problem> {
    let names: Vec<&str> = assets.missing.values().map(|(name, _)| name.as_str()).collect();
    (!names.is_empty()).then(|| {
        let what = format!("holds only the pointers of Git LFS to {}: `git lfs pull` fetches the files", names.join(", "));
        Problem::new("site/pictures", what)
    })
}

impl<'a> Kit<'a> {
    fn of(sources: &'a Sources, is_preview: bool) -> Result<Self, Error> {
        let features = sources.features.iter();
        let states = features.filter_map(|(path, text)| claims::state_of(text).map(|(id, state)| (path, id, state)));
        let states: Vec<_> = states.collect();
        Ok(Self {
            sources,
            facts: toml::from_str(&sources.facts).map_err(|error| Error::List("site/facts.toml", error))?,
            shots: serde_json::from_str(&sources.shots).map_err(Error::Shots)?,
            places: toml::from_str(&sources.places).map_err(|error| Error::List("site/places.toml", error))?,
            files: states.iter().map(|(path, id, _)| (id.clone(), (*path).clone())).collect(),
            states: states.into_iter().map(|(_, id, state)| (id, state)).collect(),
            is_preview,
        })
    }
}

impl<'a> Pages<'a> {
    /// No page yet, and the files that all of them load.
    fn with(values: Values, sources: &'a Sources) -> Result<Self, Error> {
        let shared = Shared::read(&sources.site)?;
        let (mut assets, mut bundles) = (Assets::of(sources), Bundles::new(sources));
        let style = bundles.styles("site/site.toml", &shared.styles);
        let problems = assets.add_style("site.css", &style);
        assets.add("site.js", bundles.scripts("site/site.toml", &shared.scripts).into_bytes());
        Ok(Self {
            assets,
            bundles,
            values,
            html: BTreeMap::new(),
            unlisted: BTreeMap::new(),
            sections: BTreeSet::new(),
            problems,
        })
    }

    /// Adds the page `text` in the file `name`.
    fn add(&mut self, kit: &Kit<'_>, name: &str, text: &str) -> Result<(), Error> {
        let (front, content) = page(name, text)?;
        let shown = Shown { facts: &kit.facts, files: &kit.files };
        let pictures = Pictures { shots: &kit.shots, places: &kit.places };
        let mut parts = Parts::new(name, &kit.sources.sections, &shown, &pictures);
        let content = parts.write(name, content);
        self.problems.append(&mut parts.problems);
        self.problems.extend(claims::check(name, &content, &kit.states));
        let own = self.own_files(name, &front, &content, parts.rules);
        self.sections.append(&mut parts.used);
        let html = self.around(kit, name, &front, &content, own);
        if front.path != MISSING && !(front.path.starts_with('/') && front.path.ends_with('/')) {
            self.problem(name, format!("its path {} does not start and end with /", front.path));
        }
        if let Some(why) = front.unlisted {
            self.unlisted.insert(front.path.clone(), why);
        }
        if self.html.insert(front.path.clone(), html).is_some() {
            self.problem(name, format!("another page has the address {} too", front.path));
        }
        Ok(())
    }

    fn problem(&mut self, at: &str, what: String) {
        self.problems.push(Problem::new(at, what));
    }

    /// The elements that load the page's own styles and scripts, which are added to the files.
    fn own_files(&mut self, name: &str, front: &Front, content: &str, rules: BTreeSet<String>) -> [(String, String); 2] {
        let stem = name.split(['/', '.']).next().unwrap_or(name);
        let mut style = self.bundles.styles(name, &front.styles);
        style.extend(rules);
        let script = self.bundles.scripts(name, &front.scripts);
        let drawn = tags(content).into_iter().filter_map(|tag| tag.get("data-w"));
        let lacks = drawn.filter(|part| !script.contains(&format!("W.{part} = "))).collect::<BTreeSet<_>>();
        self.problems.extend(
            lacks
                .iter()
                .map(|part| Problem::new(name, format!("none of its scripts draws the live part {part}"))),
        );
        let mut elements = [("styles".to_owned(), String::new()), ("scripts".to_owned(), String::new())];
        if !style.is_empty() {
            self.problems.extend(self.assets.add_style(&format!("{stem}.css"), &style));
            elements[0].1 = format!("<link rel=\"stylesheet\" href=\"{{{{asset:{stem}.css}}}}\">\n");
        }
        if !script.is_empty() {
            self.assets.add(&format!("{stem}.js"), script.into_bytes());
            elements[1].1 = format!("<script src=\"{{{{asset:{stem}.js}}}}\" defer></script>\n");
        }
        elements
    }

    /// The HTML of a page: its `content` in the layout, with every value that the two ask for.
    fn around(&mut self, kit: &Kit<'_>, name: &str, front: &Front, content: &str, own: [(String, String); 2]) -> String {
        let mut values = self.values.clone();
        values.extend(self.assets.addresses.clone());
        let (content, problems) = fill(name, &keep_units(content), &values);
        self.problems.extend(problems);
        let forward = values.get(FORWARD).filter(|_| front.path == "/");
        let forward = forward.map(|address| format!("<script src=\"{address}\"></script>"));
        if front.path == "/" && forward.is_none() {
            self.problem(name, "has no script device.js, which leads a dongle's visitors to the app".to_owned());
        }
        for (element, html) in own {
            let (html, problems) = fill(name, &html, &values);
            self.problems.extend(problems);
            values.insert(element, html);
        }
        values.extend([
            ("title".to_owned(), escape(&front.title)),
            ("description".to_owned(), escape(&front.description)),
            ("address".to_owned(), escape(&format!("{ORIGIN}{}", front.path))),
            ("first".to_owned(), forward.unwrap_or_default()),
            ("head".to_owned(), head(front, kit.is_preview)),
            ("content".to_owned(), content),
        ]);
        let (html, problems) = fill("layout.html", &kit.sources.layout, &values);
        self.problems.extend(problems);
        claims::without_claims(&html)
    }

    /// The files of `sources` that no page has.
    fn unused(&self, sources: &Sources) -> Vec<Problem> {
        let sections = sources.sections.keys().filter(|name| !self.sections.contains(*name));
        let mut problems: Vec<Problem> = sections
            .map(|name| Problem::new(&format!("site/pages/{name}"), "its page does not have it"))
            .collect();
        problems.extend(self.bundles.unused());
        let pictures = sources.pictures.keys().filter(|name| {
            let address = self.assets.addresses.get(&format!("asset:{name}"));
            !address.is_some_and(|address| self.html.values().any(|html| html.contains(address.as_str())))
        });
        problems.extend(pictures.map(|name| Problem::new(&format!("site/pictures/{name}"), "no page shows it")));
        problems
    }

    /// What is wrong with where the pages lead and what they load.
    fn linked(&self) -> Vec<Problem> {
        let addresses = Addresses::of(&self.html, self.assets.all(), &self.unlisted);
        let mut problems: Vec<Problem> = self.html.iter().flat_map(|(at, html)| addresses.check(at, html)).collect();
        problems.extend(self.assets.texts(".css").flat_map(|(at, style)| addresses.check_style(at, &style)));
        problems.extend(self.assets.texts(".js").flat_map(|(at, script)| check_script(at, &script)));
        let needed = ["/", MISSING].into_iter().filter(|at| !self.html.contains_key(*at));
        problems.extend(needed.map(|at| Problem::new(at, "the site has no such page")));
        problems
    }
}

/// What search engines are told of a page.
fn head(front: &Front, is_preview: bool) -> String {
    let mut head = String::new();
    if front.path != MISSING {
        head += &format!("<link rel=\"canonical\" href=\"{ORIGIN}{}\">\n", escape(&front.path));
    }
    if is_preview || front.path == MISSING || front.unlisted.is_some() {
        head += "<meta name=\"robots\" content=\"noindex\">\n";
    }
    head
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

/// The line of the README that installs the app.
fn install_command(readme: &str) -> Option<&str> {
    readme.lines().find(|line| line.starts_with("curl ") && line.ends_with("/install.sh | sh"))
}

/// The start of a sitemap.
const SITEMAP: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<urlset xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\">\n";

/// Every file of the site, by its path in the folder.
fn files(pages: Pages<'_>, is_preview: bool) -> BTreeMap<String, Vec<u8>> {
    let listed = pages.html.keys().filter(|address| *address != MISSING && !pages.unlisted.contains_key(*address));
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
    for (address, html) in pages.html {
        let index = if address.ends_with('/') { "index.html" } else { "" };
        files.insert(format!("{}{index}", address.trim_start_matches('/')), html.into_bytes());
    }
    files.extend(
        pages
            .assets
            .files
            .into_iter()
            .map(|(address, bytes)| (address.trim_start_matches('/').to_owned(), bytes)),
    );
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
