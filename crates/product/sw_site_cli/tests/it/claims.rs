//! A page says no more of a feature than its file does.

use crate::{problems, site, sources, text, with};

#[test]
fn a_page_that_says_works_of_an_unfinished_feature_fails() {
    let mut sources = sources();
    let file = sources.features.iter_mut().find(|file| file.contains("\nid: PLAT-51\n")).expect("the feature");
    *file = file.replacen("\nstatus: done\n", "\nstatus: wip\n", 1);
    assert_eq!(problems(&sources), ["download.html: says \"Works\" of PLAT-51, whose status is wip and not done"]);
}

#[test]
fn a_page_that_calls_a_finished_feature_young_fails_too() {
    let found = problems(&with("<p data-claim=\"young PLAT-51\">Young</p>"));
    assert_eq!(found, ["download.html: says \"Young\" of PLAT-51, whose status is done and not wip"]);
}

#[test]
fn a_claim_that_no_feature_backs_fails() {
    for (more, wrong) in [
        (
            "<p>The scope works.</p>",
            "\"The scope works.\" stands outside an element with data-claim=\"works ID\", so no feature file backs it",
        ),
        (
            "<p>In testing</p>",
            "\"In testing\" stands outside an element with data-claim=\"testing ID\", so no feature file backs it",
        ),
        ("<p data-claim=\"works\">Works</p>", "data-claim=\"works\" names no feature"),
        ("<p data-claim=\"works NONE-1\">Works</p>", "claims NONE-1, which has no feature file"),
        (
            "<p data-claim=\"great PLAT-51\">Great</p>",
            "data-claim=\"great PLAT-51\" starts with no state of works, testing, young and planned",
        ),
    ] {
        assert_eq!(problems(&with(more)), [format!("download.html: {wrong}")], "{more}");
    }
}

#[test]
fn a_claim_holds_for_all_that_is_inside_its_element() {
    assert_eq!(problems(&with("<div data-claim=\"works PLAT-51 PLAT-43\"><p>It <b>works</b>.</p></div>")), [""; 0]);
}

#[test]
fn a_visitor_gets_no_claims() {
    let site = site();
    let page = text(&site, "download/index.html");
    assert!(page.contains("<span class=\"state good\">Works</span>"), "{page}");
    assert!(!page.contains("data-claim"), "{page}");
}
