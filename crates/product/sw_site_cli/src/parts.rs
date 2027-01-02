//! The parts a page asks for with `{{PART KEY="VALUE"}}`: its sections, figures, chapter labels, traces and facts.
//!
//! A part writes no `style` attribute, which the policy of the server refuses. What belongs to one place on one page goes
//! into the style sheet of that page instead.

use crate::Problem;
use crate::facts::Shown;
use crate::html::attributes_of;
use crate::shots::Pictures;
use crate::template::replaced;
use crate::units::{Chapter, Figure, Trace};
use exact_units::{Count, Percent};
use std::collections::{BTreeMap, BTreeSet};

/// The parts of one page.
pub(crate) struct Parts<'a> {
    /// The page's file, or the folder and its file `page.html`.
    page: &'a str,
    sections: &'a BTreeMap<String, String>,
    facts: &'a Shown<'a>,
    pictures: &'a Pictures<'a>,
    figures: Count<Figure, u32>,
    chapters: Count<Chapter, u32>,
    traces: Count<Trace, u32>,
    /// The rules for the page's style sheet.
    pub(crate) rules: BTreeSet<String>,
    /// The sections it has.
    pub(crate) used: BTreeSet<String>,
    pub(crate) problems: Vec<Problem>,
}

/// The attributes of a part.
struct Given<'a>(Vec<(&'a str, &'a str)>);

impl<'a> Given<'a> {
    fn of(text: &'a str, known: &[&str]) -> Result<Self, String> {
        let given = attributes_of(text)?;
        match given.iter().find(|(name, _)| !known.contains(name)) {
            Some((name, _)) => Err(format!("has no attribute {name}, only {}", known.join(", "))),
            None => Ok(Self(given)),
        }
    }

    fn get(&self, name: &str) -> Option<&'a str> {
        self.0.iter().find(|(key, _)| *key == name).map(|(_, value)| *value)
    }

    fn need(&self, name: &str) -> Result<&'a str, String> {
        self.get(name).ok_or_else(|| format!("needs the attribute {name}"))
    }

    /// The attribute `class` behind a space, to stand after other classes.
    fn class(&self) -> String {
        self.get("class").map(|class| format!(" {class}")).unwrap_or_default()
    }
}

impl<'a> Parts<'a> {
    /// The parts of the page in the file `page`, before any is written.
    pub(crate) fn new(page: &'a str, sections: &'a BTreeMap<String, String>, facts: &'a Shown<'a>, pictures: &'a Pictures<'a>) -> Self {
        Self {
            page,
            sections,
            facts,
            pictures,
            figures: Count::new(0),
            chapters: Count::new(0),
            traces: Count::new(0),
            rules: BTreeSet::new(),
            used: BTreeSet::new(),
            problems: Vec::new(),
        }
    }

    /// `text`, which stands in the file `at`, with its parts. The values it asks for stay, for the build to fill in.
    pub(crate) fn write(&mut self, at: &str, text: &str) -> String {
        let (written, is_open) = replaced(text, &mut |inside| {
            let (name, rest) = inside.split_once(char::is_whitespace).unwrap_or((inside, ""));
            match self.part(name, rest.trim()) {
                Some(Ok(html)) => html,
                Some(Err(what)) => {
                    self.problems.push(Problem::new(at, format!("the part {{{{{name}}}}} {what}")));
                    String::new()
                }
                None => format!("{{{{{inside}}}}}"),
            }
        });
        self.problems.extend(is_open.then(|| Problem::new(at, "a {{ is not closed")));
        written
    }

    /// The part `name`; `None` for a value of the build.
    fn part(&mut self, name: &str, rest: &str) -> Option<Result<String, String>> {
        Some(match name {
            "section" => self.section(rest),
            "label" => Ok(self.label(rest)),
            "facts" => self.facts.line(rest),
            "fact-list" => self.facts.list(rest),
            "every-fact" => self.facts.all(),
            _ => return self.figure(name, rest),
        })
    }

    /// The figure, or the part of one, with the name `name`.
    fn figure(&mut self, name: &str, rest: &str) -> Option<Result<String, String>> {
        Some(match name {
            "live" => self.drawn(rest),
            "shot" => self.shot(rest),
            "turn" => self.turn(rest),
            "wipe" => self.wipe(rest),
            "film" => self.film(rest),
            "still" => Given::of(rest, &["part", "alt"]).and_then(|given| still(&given)),
            "trace" => self.trace(rest),
            "taken" => self.taken(rest),
            _ => return None,
        })
    }

    /// The file `name.html` of the page's folder.
    fn section(&mut self, name: &str) -> Result<String, String> {
        let folder = self.page.split_once('/').map(|(folder, _)| folder).ok_or("needs a page that is a folder")?;
        let file = format!("{folder}/{name}.html");
        let sections = self.sections;
        let text = sections.get(&file).ok_or_else(|| format!("asks for {file}, which is not there"))?;
        if !self.used.insert(file.clone()) {
            return Err(format!("has {file} a second time"));
        }
        Ok(self.write(&file, text))
    }

    /// The number and the name of a chapter, and after a `|` how long its moment lasts.
    fn label(&mut self, rest: &str) -> String {
        self.chapters = self.chapters.saturating_add(Count::new(1));
        let (name, lasts) = rest.split_once('|').unwrap_or((rest, ""));
        let lasts = if lasts.is_empty() {
            String::new()
        } else {
            format!("<i>{}</i>", lasts.trim())
        };
        format!("<p class=\"lab\"><span class=\"no\">{:02}</span>{}{lasts}</p>", self.chapters.get(), name.trim())
    }

    /// A figure that a script draws.
    fn drawn(&mut self, rest: &str) -> Result<String, String> {
        let given = Given::of(rest, &["part", "class", "height", "alt", "caption"])?;
        let host = self.host(&given)?;
        let caption = self.caption("Drawn on this page", given.get("caption"));
        Ok(format!("<figure class=\"fg drawn{}\">{host}{caption}</figure>", given.class()))
    }

    /// Where the script draws, and a still of it for a browser without scripts.
    fn host(&mut self, given: &Given<'_>) -> Result<String, String> {
        let part = given.need("part")?;
        if let Some(height) = given.get("height") {
            self.rules.insert(format!(".part[data-w=\"{part}\"] {{\n  --h: {height};\n}}"));
        }
        let still = if given.get("alt").is_some() { still(given)? } else { String::new() };
        Ok(format!("<div class=\"part need-js\" data-w=\"{part}\"></div>{still}"))
    }

    fn caption(&mut self, kind: &str, caption: Option<&str>) -> String {
        self.figures = self.figures.saturating_add(Count::new(1));
        let caption = caption.map(|caption| format!("<span>{caption}</span>")).unwrap_or_default();
        format!(
            "<figcaption><span class=\"no\">Fig. {}</span><span class=\"kind\">{kind}</span>{caption}</figcaption>",
            self.figures.get()
        )
    }

    /// A picture of the app. One without a caption leaves its version to the part `taken`.
    fn shot(&mut self, rest: &str) -> Result<String, String> {
        let given = Given::of(rest, &["of", "class", "caption"])?;
        let of = given.need("of")?;
        let pair = self.pictures.pair(of)?;
        let framed = self.framed(of, self.pictures.limit(of)?, &pair);
        let caption = match given.get("caption") {
            Some(caption) => self.app_caption(of, caption)?,
            None => self.caption("The app", None),
        };
        Ok(format!("<figure class=\"fg app{}\">{framed}{caption}</figure>", given.class()))
    }

    fn app_caption(&mut self, of: &str, caption: &str) -> Result<String, String> {
        let kind = format!("The app, {}", self.pictures.version(of)?);
        Ok(self.caption(&kind, Some(caption)))
    }

    /// `inside` between the corner marks that stand around pictures of the app alone.
    fn framed(&mut self, of: &str, limit: Option<String>, inside: &str) -> String {
        let class = limit.map(|limit| {
            self.rules.insert(format!(".fit-{of} {{\n  {limit};\n}}"));
            format!(" fit-{of}")
        });
        format!("<div class=\"corners{}\">{inside}</div>", class.unwrap_or_default())
    }

    /// A drawn figure and the same in the app, with two buttons to change between them.
    fn turn(&mut self, rest: &str) -> Result<String, String> {
        let given = Given::of(rest, &["part", "of", "class", "height", "alt", "caption", "app"])?;
        let of = given.need("of")?;
        let host = self.host(&given)?;
        let drawn = self.caption("Drawn on this page", given.get("caption"));
        let pair = self.pictures.pair(of)?;
        let framed = self.framed(of, self.pictures.limit(of)?, &pair);
        let app = self.app_caption(of, given.need("app")?)?;
        Ok(format!(
            "<div class=\"turn{}\" data-turn><div class=\"chips need-js\" role=\"group\" aria-label=\"What to show\">\
             <button type=\"button\" class=\"chip\" aria-pressed=\"true\">Drawn on this page</button>\
             <button type=\"button\" class=\"chip\" aria-pressed=\"false\">In the app</button></div>\
             <figure class=\"fg drawn\">{host}{drawn}</figure><figure class=\"fg app\">{framed}{app}</figure></div>",
            given.class()
        ))
    }

    /// The light picture over the dark one, with a line between them to drag.
    fn wipe(&mut self, rest: &str) -> Result<String, String> {
        let given = Given::of(rest, &["of", "class", "caption"])?;
        let of = given.need("of")?;
        let duel = format!(
            "<div class=\"duel\" data-duel>{}<input class=\"need-js\" type=\"range\" min=\"0\" max=\"100\" value=\"50\" \
             aria-label=\"Light to the left of the line, dark to the right\"><span class=\"line need-js\" aria-hidden=\"true\"></span></div>",
            self.pictures.both(of)?
        );
        let framed = self.framed(of, self.pictures.limit(of)?, &duel);
        let caption = self.app_caption(of, given.need("caption")?)?;
        Ok(format!("<figure class=\"fg app{}\">{framed}{caption}</figure>", given.class()))
    }

    fn film(&mut self, rest: &str) -> Result<String, String> {
        let given = Given::of(rest, &["of", "caption"])?;
        let of = given.need("of")?;
        let (html, limit, version) = self.pictures.film(of)?;
        let framed = self.framed(of, limit, &html);
        let caption = self.caption(&format!("Film of the app, {version}"), Some(given.need("caption")?));
        Ok(format!("<figure class=\"fg app film\">{framed}{caption}</figure>"))
    }

    /// A board trace between two chapters, from one place to another in percent of the width.
    fn trace(&mut self, rest: &str) -> Result<String, String> {
        let given = Given::of(rest, &["signal", "from", "to", "net"])?;
        let place = |name: &str| {
            let place = given
                .need(name)?
                .parse::<u32>()
                .map_err(|error| format!("has a {name} that is no number: {error}"))?;
            if place > 100 {
                Err(format!("has a {name} over 100 percent"))
            } else {
                Ok(Percent::<u32>::new(place))
            }
        };
        let (from, to) = (place("from")?, place("to")?);
        self.traces = self.traces.saturating_add(Count::new(1));
        let number = self.traces.get();
        self.rules.insert(format!(
            ".trace-{number} {{\n  --from: {}%;\n  --to: {}%;\n  --lo: {}%;\n  --hi: {}%;\n}}",
            from.get(),
            to.get(),
            from.min(to).get(),
            from.max(to).get()
        ));
        let (way, across) = match from.cmp(&to) {
            std::cmp::Ordering::Less => ("r", ACROSS),
            std::cmp::Ordering::Greater => ("l", ACROSS),
            std::cmp::Ordering::Equal => ("s", ""),
        };
        Ok(format!(
            "<div class=\"trace trace-{way} trace-{number}\" data-signal=\"{}\" aria-hidden=\"true\"><div class=\"trace-wire\">\
             <span class=\"tr tr-a\"></span>{across}<span class=\"tr tr-b\"></span></div><span class=\"via via-top\"></span>\
             <span class=\"via via-bottom\"></span><span class=\"trace-label\">{}</span></div>",
            given.need("signal")?,
            given.need("net")?
        ))
    }

    /// Which versions the pictures without one in their captions were taken from.
    fn taken(&self, rest: &str) -> Result<String, String> {
        let versions: BTreeSet<String> = rest.split_whitespace().map(|of| self.pictures.version(of)).collect::<Result<_, _>>()?;
        let versions: Vec<String> = versions.into_iter().collect();
        Ok(format!(
            "<p class=\"note2\">All pictures above: the app, {}. Click one to see it large.</p>",
            versions.join(" and ")
        ))
    }
}

/// The parts of a trace that changes its place.
const ACROSS: &str = "<span class=\"tr tr-c1\"></span><span class=\"tr tr-run\"></span><span class=\"tr tr-c2\"></span>";

/// A picture of the live part, which only a browser without scripts loads.
fn still(given: &Given<'_>) -> Result<String, String> {
    let (part, alt) = (given.need("part")?, given.need("alt")?);
    Ok(format!(
        "<noscript><img class=\"still\" alt=\"{alt}\" src=\"{{{{asset:still-{part}.webp}}}}\" loading=\"lazy\"></noscript>"
    ))
}
