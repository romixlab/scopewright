//! The parts that a page asks for, and pages that are folders.

use crate::{made, problems, sources, text, with};
use sw_site_cli::Sources;

/// The repository's sources with a page `/new/` of two files.
fn with_page(page: &str, section: &str) -> Sources {
    let mut sources = sources();
    let front = "+++\ntitle = \"New\"\ndescription = \"A new page.\"\npath = \"/new/\"\n+++\n";
    sources.pages.insert("new/page.html".to_owned(), format!("{front}<h1>New</h1>\n{page}"));
    sources.sections.insert("new/bus.html".to_owned(), section.to_owned());
    sources
}

#[test]
fn a_new_folder_is_a_page_with_the_shared_head_foot_and_style() {
    let site = made(&with_page("{{section bus}}", "{{label The bus | 30 µs}}<p>Two wires.</p>")).expect("a site");
    let page = text(&site, "new/index.html");
    for wanted in [
        "<title>New",
        "<link rel=\"canonical\" href=\"https://scopewright.vhrd.tech/new/\">",
        "<span class=\"no\">01</span>The bus<i>30\u{a0}µs</i>",
        "<p>Two wires.</p>",
        "https://vhrd.tech/privacy/",
        "/assets/site-",
    ] {
        assert!(page.contains(wanted), "{wanted}: {page}");
    }
    assert!(text(&site, "sitemap.xml").contains("/new/</loc>"));
}

#[test]
fn figures_are_numbered_and_a_picture_of_the_app_names_its_version() {
    let site = crate::site();
    for path in ["index.html", "i2c/index.html"] {
        let page = text(&site, path);
        let figures = page.split("<span class=\"no\">Fig. ").skip(1).filter_map(|rest| rest.split('<').next());
        let figures: Vec<&str> = figures.collect();
        let wanted: Vec<String> = (1..=figures.len()).map(|number| number.to_string()).collect();
        assert!(figures.len() > 5 && figures == wanted, "{path}: {figures:?}");
        assert!(page.contains("<span class=\"kind\">The app, 0."), "{path}");
        assert!(!page.contains("style=\""), "{path}: the policy of the server refuses it");
    }
}

#[test]
fn a_part_that_is_asked_for_wrongly_fails() {
    for (more, wrong) in [
        ("{{section more}}", "the part {{section}} needs a page that is a folder"),
        ("{{live class=\"x\"}}", "the part {{live}} needs the attribute part"),
        ("{{live part=\"nothing\"}}", "none of its scripts draws the live part nothing"),
        (
            "{{trace signal=\"bus\" from=\"10\" to=\"101\" net=\"SDA\"}}",
            "the part {{trace}} has a to over 100 percent",
        ),
        ("{{trace way=\"up\"}}", "the part {{trace}} has no attribute way, only signal, from, to, net"),
        ("<p>{{size</p>", "a {{ is not closed"),
        ("{{shot of=\"nothing\" caption=\"x\"}}", "the part {{shot}} places.toml has no place nothing"),
        ("{{facts nothing}}", "the part {{facts}} facts.toml has no fact nothing"),
    ] {
        let found = problems(&with(more));
        assert!(found.iter().any(|line| *line == format!("download.html: {wrong}")), "{more}: {found:?}");
    }
}

#[test]
fn a_section_stands_on_its_page_once() {
    let twice = problems(&with_page("{{section bus}}{{section bus}}", "<p>x</p>"));
    assert_eq!(twice, ["new/page.html: the part {{section}} has new/bus.html a second time"]);
    let wrong = problems(&with_page("{{section bus}}{{section can}}", "<p>x</p>"));
    assert_eq!(wrong, ["new/page.html: the part {{section}} asks for new/can.html, which is not there"]);
}

#[test]
fn what_the_pages_tell_of_a_feature_follows_its_file() {
    let mut sources = sources();
    let file = sources.features.values_mut().find(|file| file.contains("\nid: I2C-1\n")).expect("the feature");
    let status = file.lines().find(|line| line.starts_with("status: ")).expect("its status").to_owned();
    *file = file.replacen(&status, "status: dropped", 1);
    assert!(!problems(&sources).is_empty(), "the pages still tell of it");
}
