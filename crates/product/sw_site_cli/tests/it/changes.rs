//! The changelog as a page.

use crate::{made, problems, site, sources, text};

const CHANGELOG: &str = "# Changelog

## [Unreleased]

### Added

- Not out yet.

## [0.37.0-beta.1] - 2026-12-25

- Newer than the release.

## [0.36.1] - 2026-12-25

### Fixed

- `a < b` is **right** in <b>every</b> [feature](features/tl/TL-1.md) (TL-1).

## [0.36.0] - 2026-12-24

- The older one.
";

#[test]
fn the_page_has_a_section_with_an_anchor_for_each_released_version() {
    let sources = sw_site_cli::Sources { changelog: CHANGELOG.to_owned(), ..sources() };
    let site = made(&sources).expect("a site");
    let page = text(&site, "changes/index.html");
    let section = "<section id=\"v0.36.1\">\n<h2><a href=\"#v0.36.1\">0.36.1</a> <time datetime=\"2026-12-25\">25 December 2026</time></h2>\n\
        <h3>Fixed</h3>\n<ul>\n<li><code>a &lt; b</code> is <strong>right</strong> in &lt;b&gt;every&lt;/b&gt; \
        <a href=\"https://github.com/romixlab/scopewright/blob/v0.36.1/features/tl/TL-1.md\">feature</a> (TL-1).</li>\n</ul>\n</section>\n";
    assert!(page.contains(section), "{page}");
    assert!(page.contains("<li><a href=\"#v0.36.0\">0.36.0</a></li>"), "{page}");
    assert!(page.contains("<section id=\"v0.36.0\">"), "{page}");
    for left_out in ["Not out yet", "Newer than the release"] {
        assert!(!page.contains(left_out), "{left_out}");
    }
}

#[test]
fn every_version_of_the_changelog_up_to_the_release_is_on_the_page() {
    let (sources, site) = (sources(), site());
    let page = text(&site, "changes/index.html");
    let released = sources.changelog.split("\n## [0.36.1]").nth(1).expect("the release is in the changelog");
    let versions = released.lines().filter_map(|line| line.strip_prefix("## [")?.split(']').next());
    for version in versions.chain(["0.36.1"]) {
        assert!(page.contains(&format!("<section id=\"v{version}\">")), "{version}");
    }
}

#[test]
fn a_changelog_without_the_release_fails() {
    let changelog = CHANGELOG.replace("[0.36.1]", "[0.35.9]");
    let sources = sw_site_cli::Sources { changelog, ..sources() };
    assert!(problems(&sources).contains(&"CHANGELOG.md: has no section for the release 0.36.1".to_owned()));
}
