//! The limits on what a visit downloads.

use crate::{problems, site, sources, with};
use std::fmt::Write as _;
use sw_web_cli::sha256;

/// A text that hardly gets smaller than 32 bytes for each of its `lines`.
fn noise(lines: u32) -> String {
    (0..lines).fold(String::new(), |mut text, line| {
        writeln!(text, "{}", sha256(&line.to_le_bytes())).expect("a string takes every write");
        text
    })
}

#[test]
fn every_page_is_weighed_with_its_fonts() {
    let site = site();
    let pages: Vec<&str> = site.weights.iter().map(|weight| weight.page.as_str()).collect();
    assert_eq!(pages, ["/", "/404.html", "/changes/", "/download/", "/i2c/", "/zoom/"]);
    let fonts: usize = site.files.iter().filter(|(path, _)| path.ends_with(".woff2")).map(|(_, bytes)| bytes.len()).sum();
    for weight in &site.weights {
        assert!(weight.total.get() > weight.code.get() + fonts as u64, "{weight:?}");
    }
}

#[test]
fn a_page_over_its_limit_fails() {
    let found = problems(&with(&format!("<p>{}</p>", noise(3_000))));
    let [line] = &found[..] else { panic!("{found:?}") };
    assert!(
        line.starts_with("/download/: it is ") && line.ends_with(" bytes, over the limit of 130000"),
        "{line}"
    );
}

#[test]
fn the_front_page_has_a_limit_for_its_code_alone() {
    let mut sources = sources();
    sources
        .pages
        .get_mut("front/page.html")
        .expect("the page")
        .push_str(&format!("<p>{}</p>", noise(250)));
    let found = problems(&sources);
    let [line] = &found[..] else { panic!("{found:?}") };
    assert!(
        line.starts_with("/: its HTML, styles and scripts are ") && line.ends_with(" bytes, over the limit of 85000"),
        "{line}"
    );
}
