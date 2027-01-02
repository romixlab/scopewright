//! Where the pages lead, and that they load nothing from another server.

use crate::{problems, sources, with};

#[test]
fn a_link_that_leads_nowhere_fails() {
    for (more, wrong) in [
        ("<a href=\"/nowhere/\">x</a>", "the link /nowhere/ leads to no page"),
        ("<a href=\"/download\">x</a>", "the link /download leads to no page"),
        ("<a href=\"/changes/#v9.9.9\">x</a>", "the link /changes/#v9.9.9 leads to no id of that page"),
        ("<a href=\"#nothing\">x</a>", "the link #nothing leads to no id of that page"),
        (
            "<a href=\"http://example.org/\">x</a>",
            "the link http://example.org/ starts with none of https://, mailto:, / and #",
        ),
        ("<p id=\"linux\">x</p>", "the id linux is there twice"),
    ] {
        assert_eq!(problems(&with(more)), [format!("/download/: {wrong}")], "{more}");
    }
}

#[test]
fn links_to_the_app_to_a_heading_and_to_other_sites_are_right() {
    let more = "<a href=\"/run/?demo=arm\">a</a><a href=\"/#content\">b</a><a href=\"#linux\">c</a><a href=\"https://example.org/\">d</a>";
    assert_eq!(problems(&with(more)), [""; 0]);
}

#[test]
fn what_would_ask_another_server_or_run_in_the_page_fails() {
    for (more, wrong) in [
        (
            "<img src=\"https://example.org/x.png\" alt=\"\">",
            "https://example.org/x.png is a request to another server",
        ),
        ("<img src=\"//example.org/x.png\" alt=\"\">", "//example.org/x.png is a request to another server"),
        ("<img src=\"/assets/none.png\" alt=\"\">", "/assets/none.png is no file of the site"),
        (
            "<script>count()</script>",
            "a script stands in the page: the policy of the server allows only files",
        ),
        ("<p style=\"color: red\">x</p>", "<p style> has no place on a page of this site"),
        ("<p onclick=\"count()\">x</p>", "<p onclick> has no place on a page of this site"),
        ("<a href=\"/\" ping=\"/count\">x</a>", "<a ping> has no place on a page of this site"),
        ("<iframe></iframe>", "<iframe> has no place on a page of this site"),
    ] {
        assert_eq!(problems(&with(more)), [format!("/download/: {wrong}")], "{more}");
    }
}

#[test]
fn a_style_or_script_that_asks_another_server_or_keeps_something_fails() {
    for (kind, more) in [
        ("styles", "p { background: url(https://example.org/x.png); }"),
        ("styles", "@import \"more.css\";"),
        ("scripts", "document.cookie = \"seen=1\";"),
        ("scripts", "navigator.sendBeacon(\"/count\");"),
        ("scripts", "fetch(\"https://example.org/count\");"),
    ] {
        let mut sources = sources();
        let files = if kind == "styles" {
            &mut sources.styles
        } else {
            &mut sources.scripts
        };
        let file = if kind == "styles" { "base.css" } else { "base.js" };
        files.get_mut(file).expect("the file").push_str(more);
        let found = problems(&sources);
        let [line] = &found[..] else { panic!("{more}: {found:?}") };
        assert!(line.starts_with("/assets/site-"), "{more}: {line}");
    }
}

#[test]
fn a_value_that_the_build_does_not_know_fails() {
    assert_eq!(
        problems(&with("<p>{{size}}</p>")),
        ["download.html: asks for {{size}}, which the build does not know"]
    );
}
