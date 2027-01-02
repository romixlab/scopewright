//! `CHANGELOG.md` as a page: the released versions, each with an anchor such as `v0.36.1`.

use crate::Problem;
use crate::html::escape;
use crate::release::day_in_words;
use pulldown_cmark::{Event, Parser, Tag, TagEnd};
use std::fmt::Write as _;
use ve_release::manifest::Version;

/// Where a link to a file of the repository leads, before the version's tag.
const FILES: &str = "https://github.com/romixlab/scopewright/blob";

/// The changelog as the page shows it.
#[derive(Debug, Default)]
pub(crate) struct Changes {
    /// A section per version, newest first.
    pub(crate) sections: String,
    /// A list of links to them.
    pub(crate) index: String,
}

/// The versions in `markdown` up to `release`. What is not released, or came after it, is left out.
///
/// # Errors
///
/// A heading that names no version, and a changelog without `release`.
pub(crate) fn changes(markdown: &str, release: &Version) -> Result<Changes, Problem> {
    let problem = |what: String| Problem::new("CHANGELOG.md", what);
    let mut changes = Changes::default();
    let mut has_release = false;
    for section in markdown.split("\n## [").skip(1) {
        let (heading, text) = section.split_once('\n').unwrap_or((section, ""));
        let (name, day) = heading.split_once(']').ok_or_else(|| problem(format!("the heading {heading} has no ]")))?;
        if name == "Unreleased" {
            continue;
        }
        let version = Version::parse(name).map_err(|error| problem(format!("the heading {name} is no version: {error}")))?;
        if version > *release {
            continue;
        }
        has_release |= version == *release;
        let day = day.trim_start_matches([' ', '-']).trim();
        let (day, words) = (escape(day), escape(&day_in_words(day)));
        writeln!(changes.index, "<li><a href=\"#v{version}\">{version}</a></li>").expect("a string takes every write");
        writeln!(
            changes.sections,
            "<section id=\"v{version}\">\n<h2><a href=\"#v{version}\">{version}</a> <time datetime=\"{day}\">{words}</time></h2>\n{}</section>",
            html_of(text, release)
        )
        .expect("a string takes every write");
    }
    if has_release {
        Ok(changes)
    } else {
        Err(problem(format!("has no section for the release {release}")))
    }
}

/// The Markdown `text` as HTML. HTML in it stays text.
fn html_of(text: &str, release: &Version) -> String {
    let mut html = String::new();
    for event in Parser::new(text) {
        match event {
            Event::Start(tag) => html += &start_of(&tag, release),
            Event::End(end) => html += end_of(end),
            Event::Code(code) => html += &format!("<code>{}</code>", escape(&code)),
            Event::Text(text) | Event::Html(text) | Event::InlineHtml(text) => html += &escape(&text),
            Event::SoftBreak => html.push('\n'),
            Event::HardBreak => html += "<br>",
            Event::Rule => html += "<hr>\n",
            // The parser makes these only with options that are off.
            Event::InlineMath(_) | Event::DisplayMath(_) | Event::FootnoteReference(_) | Event::TaskListMarker(_) => {}
        }
    }
    html
}

/// What opens the element of `tag`; nothing for one that the changelog does not use, whose text stays.
fn start_of(tag: &Tag<'_>, release: &Version) -> String {
    match tag {
        Tag::Paragraph => "<p>",
        Tag::Heading { .. } => "<h3>",
        Tag::CodeBlock(_) => "<pre><code>",
        Tag::List(None) => "<ul>\n",
        Tag::List(Some(_)) => "<ol>\n",
        Tag::Item => "<li>",
        Tag::Emphasis => "<em>",
        Tag::Strong => "<strong>",
        Tag::Link { dest_url, .. } => return format!("<a href=\"{}\">", escape(&address_of(dest_url, release))),
        _ => "",
    }
    .to_owned()
}

/// Where a link of the changelog leads: a file of the repository as it was at the `release`.
fn address_of(link: &str, release: &Version) -> String {
    let is_file = !link.contains("://") && !link.starts_with("mailto:");
    if is_file {
        format!("{FILES}/v{release}/{link}")
    } else {
        link.to_owned()
    }
}

fn end_of(tag: TagEnd) -> &'static str {
    match tag {
        TagEnd::Paragraph => "</p>\n",
        TagEnd::Heading(_) => "</h3>\n",
        TagEnd::CodeBlock => "</code></pre>\n",
        TagEnd::List(false) => "</ul>\n",
        TagEnd::List(true) => "</ol>\n",
        TagEnd::Item => "</li>\n",
        TagEnd::Emphasis => "</em>",
        TagEnd::Strong => "</strong>",
        TagEnd::Link => "</a>",
        _ => "",
    }
}
