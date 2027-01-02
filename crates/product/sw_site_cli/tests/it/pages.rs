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
            "index.html",
            "robots.txt",
            "sitemap.xml"
        ]
    );
}

#[test]
fn the_first_lines_of_each_page_are_there() {
    let site = site();
    for (path, heading) in [
        ("index.html", "Find out what happened first"),
        ("download/index.html", "Get Scopewright"),
        ("changes/index.html", "What changed"),
        ("404.html", "No such page"),
    ] {
        assert!(text(&site, path).contains(&format!("<h1>{heading}</h1>")), "{path}");
        assert!(!text(&site, path).contains("{{"), "{path}: a value is not written");
    }
}

#[test]
fn search_engines_get_every_page_but_the_missing_one() {
    let site = site();
    let sitemap = text(&site, "sitemap.xml");
    for address in ["/", "/download/", "/changes/"] {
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
    sources.assets.get_mut("site.css").expect("the style").extend_from_slice(b"p { margin: 0; }\n");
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
