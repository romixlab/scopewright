//! Which files the site has, and under which addresses.

use crate::{made, site, sources, text};

#[test]
fn each_address_has_its_page_and_the_apps_addresses_stay_free() {
    let site = site();
    let pages: Vec<&str> = site.files.keys().map(String::as_str).filter(|path| !path.starts_with("assets/")).collect();
    assert_eq!(
        pages,
        [
            "404.html",
            "changes/index.html",
            "download/index.html",
            "i2c/index.html",
            "index.html",
            "robots.txt",
            "sitemap.xml",
            "zoom/index.html"
        ]
    );
}

#[test]
fn the_first_lines_of_each_page_are_there() {
    let site = site();
    for (path, heading) in [
        ("index.html", "What your device did, all on <em>one clock</em>"),
        ("download/index.html", "Get Scopewright"),
        ("changes/index.html", "What changed"),
        ("404.html", "No such page"),
        ("i2c/index.html", "I2C, from two wires to the <em>name of a register</em>"),
        ("zoom/index.html", "From eight hours to one <em>femtosecond</em>"),
    ] {
        assert!(text(&site, path).contains(&format!("<h1>{heading}</h1>")), "{path}");
        assert!(!text(&site, path).contains("{{"), "{path}: a value is not written");
    }
}

#[test]
fn search_engines_get_every_page_but_the_missing_one() {
    let site = site();
    let sitemap = text(&site, "sitemap.xml");
    for address in ["/", "/download/", "/changes/", "/i2c/"] {
        assert!(
            sitemap.contains(&format!("<loc>https://scopewright.vhrd.tech{address}</loc>")),
            "{address}: {sitemap}"
        );
    }
    assert!(!sitemap.contains("404"), "{sitemap}");
    assert!(text(&site, "404.html").contains("content=\"noindex\""));
    assert!(!text(&site, "index.html").contains("noindex"));
}

#[test]
fn a_file_gets_another_name_when_its_content_changes() {
    let style = |site: &sw_site_cli::Site| {
        let name = site.files.keys().find(|path| path.starts_with("assets/site-") && path.ends_with(".css"));
        name.cloned().expect("the style")
    };
    let first = site();
    assert_eq!(first.files, site().files, "the same sources make the same site");
    let mut sources = sources();
    sources.styles.get_mut("base.css").expect("the style").push_str("p { margin: 0; }\n");
    let second = made(&sources).expect("a site");
    assert_ne!(style(&first), style(&second));
    assert!(text(&second, "index.html").contains(&style(&second)), "the pages load the new one");
    // A font's own name has to reach the style that loads it.
    sources.assets.insert("plex-mono-400.woff2".to_owned(), b"another font".to_vec());
    assert_ne!(style(&second), style(&made(&sources).expect("a site")));
}

#[test]
fn hashed_files_have_compressed_ones_beside_them_and_pages_have_none() {
    let out = tempfile::tempdir().expect("a scratch folder");
    let site = site();
    let written = site.write(out.path()).expect("a written site");
    assert_eq!(written.len(), site.files.len());
    for file in written {
        let path = out.path().join(&file.path);
        assert_eq!(std::fs::read(&path).expect("the file"), site.files[&file.path], "{}", file.path);
        let is_packed = out.path().join(format!("{}.br", file.path)).exists();
        assert_eq!(is_packed, file.brotli.is_some(), "{}", file.path);
        assert!(!is_packed || file.path.starts_with("assets/"), "{}", file.path);
        assert!(is_packed || !file.path.ends_with(".css"), "{}", file.path);
    }
}

#[test]
fn an_unlisted_page_is_made_but_no_page_leads_to_it() {
    let site = site();
    assert!(text(&site, "zoom/index.html").contains("content=\"noindex\""));
    assert!(!text(&site, "sitemap.xml").contains("/zoom/"));
    let found = crate::problems(&crate::with("<a href=\"/zoom/\">x</a>"));
    let [line] = &found[..] else { panic!("{found:?}") };
    assert!(line.starts_with("/download/: the link /zoom/ "), "{line}");
}

#[test]
fn a_file_that_no_page_has_fails() {
    let mut sources = sources();
    sources.styles.insert("old.css".to_owned(), "p { margin: 0; }".to_owned());
    sources.scripts.insert("live/old.js".to_owned(), "f();".to_owned());
    sources.sections.insert("i2c/old.html".to_owned(), "<p>x</p>".to_owned());
    sources.pictures.insert("old.avif".to_owned(), b"x".to_vec());
    let found = crate::problems(&sources);
    for wanted in [
        "site/styles/old.css: no page has it",
        "site/scripts/live/old.js: no page has it",
        "site/pages/i2c/old.html: its page does not have it",
        "site/pictures/old.avif: no page shows it",
    ] {
        assert!(found.iter().any(|line| line == wanted), "{wanted}: {found:?}");
    }
    assert_eq!(found.len(), 4, "{found:?}");
}

#[test]
fn two_pages_cannot_have_one_address_and_the_missing_page_has_to_be_there() {
    let mut twice = sources();
    let page = twice.pages["download.html"].clone();
    twice.pages.insert("more.html".to_owned(), page);
    assert!(
        crate::problems(&twice)
            .iter()
            .any(|line| line == "more.html: another page has the address /download/ too")
    );
    let mut without = sources();
    without.pages.remove("404.html");
    assert!(crate::problems(&without).iter().any(|line| line == "/404.html: the site has no such page"));
}
