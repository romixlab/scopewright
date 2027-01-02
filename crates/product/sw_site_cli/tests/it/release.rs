//! What the pages tell of the release comes from its signed manifest.

use crate::{release, root, site, sources, text};
use sw_site_cli::{Error, build, read_release};

#[test]
fn the_download_page_names_each_package_with_its_size_and_checksum() {
    let site = site();
    let page = text(&site, "download/index.html");
    for package in release().targets.values() {
        assert!(page.contains(&format!("href=\"{}\"", package.url)), "{}", package.url);
        assert!(page.contains(&package.sha256.to_string()), "{}", package.url);
    }
    for told in ["Version 0.36.1, released on 25 December 2026.", "72.0 MB", "72.9 MB", "57.9 MB"] {
        assert!(page.contains(told), "{told}: {page}");
    }
}

#[test]
fn the_installer_has_the_name_that_its_build_gives_it() {
    let script = std::fs::read_to_string(root().join("deploy/scopewright.iss")).expect("the installer's script");
    let name = script.lines().find_map(|line| line.strip_prefix("OutputBaseFilename=")).expect("its name");
    let name = format!("{}.exe", name.trim().replace("{#AppVersion}", "0.36.1"));
    let site = site();
    let address = format!("href=\"https://github.com/romixlab/scopewright/releases/download/v0.36.1/{name}\"");
    assert!(text(&site, "download/index.html").contains(&address), "{address}");
}

#[test]
fn the_install_command_is_the_one_of_the_readme() {
    let site = site();
    let command = ">curl -sSfL https://github.com/romixlab/scopewright/releases/latest/download/install.sh | sh</code>";
    for page in ["index.html", "download/index.html"] {
        assert!(text(&site, page).contains(command), "{page}");
    }
    let mut without = sources();
    without.readme = without.readme.replace("install.sh | sh", "install.sh");
    assert!(crate::problems(&without).iter().any(|line| line.contains("asks for {{install}}")));
}

#[test]
fn a_manifest_that_was_changed_is_refused() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let real = root().join("crates/product/sw_site_cli/tests/release");
    let manifest = std::fs::read_to_string(real.join("stable.json")).expect("the manifest");
    let changed = folder.path().join("stable.json");
    std::fs::write(&changed, manifest.replace("72033280", "72033281")).expect("a written manifest");
    std::fs::copy(real.join("stable.json.minisig"), folder.path().join("stable.json.minisig")).expect("a copied signature");
    assert!(matches!(read_release(&root(), &changed), Err(Error::Release(path, _)) if path == changed));
}

#[test]
fn a_release_of_another_version_needs_a_preview_and_each_page_says_so() {
    let other = sw_site_cli::Sources { version: "0.37.0".to_owned(), ..sources() };
    let wrong = crate::problems(&other);
    assert_eq!(
        wrong,
        ["release: the release is 0.36.1 and these sources are 0.37.0: build from the tag of the release"]
    );
    let made = site();
    let preview = build(&other, &release(), None, true).expect("a preview");
    for page in [
        "index.html",
        "download/index.html",
        "changes/index.html",
        "i2c/index.html",
        "zoom/index.html",
        "404.html",
    ] {
        assert!(text(&preview, page).contains("This is a preview of the website."), "{page}");
        assert!(text(&preview, page).contains("content=\"noindex\""), "{page}");
        assert!(!text(&made, page).contains("This is a preview"), "{page}");
    }
    assert!(text(&preview, "robots.txt").contains("Disallow: /\n"));
}

#[test]
fn a_web_build_has_to_be_of_the_release_and_have_the_start_page() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let web = |version: &str| {
        let libraries = std::collections::BTreeMap::new();
        sw_web_cli::write(&folder.path().join(version), version, libraries, b"1", b"\0asm").expect("a web build")
    };
    let (same, other) = (web("0.36.1"), web("0.36.0"));
    assert!(build(&sources(), &release(), Some(&same), false).is_ok());
    let told = |web| match build(&sources(), &release(), Some(web), false) {
        Err(Error::Problems(problems)) => problems.into_iter().map(|problem| problem.what).collect::<Vec<_>>(),
        other => panic!("{other:?}"),
    };
    assert_eq!(told(&other), ["is of version 0.36.0, and the release is 0.36.1"]);
    let mut without = same;
    without.files.retain(|file| file.path != sw_web_cli::START_PAGE);
    assert_eq!(told(&without), ["has no run/index.html, where the pages lead to"]);
}
