//! What lies over the shapes of an SVG: the blank places, and a group for each tile, lane and control.
//!
//! A group has the classes `sw-tile`, `sw-lane` and `sw-control`, its name in `data-name` and `aria-label`, a `<title>`, which
//! a browser shows as a tooltip, and a clear rectangle, which a page fills to light it up.

use egui::{Color32, Rect};
use std::fmt::{self, Display, Formatter};
use std::io::Write;

/// What a blank place is filled with: the grey it has in the PNG.
// spirit-level: allow(ui-colour-literal) a blanked spot of a picture is the same grey in every theme, as in `ve_picture`
const BLANK: Color32 = Color32::from_rgb(110, 110, 118);

/// What a group is of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NamedKind {
    /// A tile.
    Tile,
    /// A lane of a timeline.
    Lane,
    /// A control or a text.
    Control,
}

impl NamedKind {
    fn class(self) -> &'static str {
        match self {
            Self::Tile => "sw-tile",
            Self::Lane => "sw-lane",
            Self::Control => "sw-control",
        }
    }

    /// The ARIA role: a control of a picture does nothing, so it is an image of one.
    fn role(self) -> &'static str {
        match self {
            Self::Tile | Self::Lane => "group",
            Self::Control => "img",
        }
    }
}

/// A part of a picture with its accessible name.
#[derive(Clone, Debug, PartialEq)]
pub struct Named {
    /// What it is.
    pub kind: NamedKind,
    /// Its name: outside data, whoever wrote it.
    pub name: String,
    /// Where it is, in points of the picture.
    pub rect: Rect,
    /// What is in it: the lanes and controls of a tile, the controls of a lane.
    pub inside: Vec<Self>,
}

impl Named {
    /// One with nothing in it.
    pub fn new(kind: NamedKind, name: impl Into<String>, rect: Rect) -> Self {
        Self { kind, name: name.into(), rect, inside: Vec::new() }
    }

    /// Puts each of `parts` into the smallest of `homes` that holds its centre, and gives those that are in none.
    pub fn sort_into(homes: &mut [Self], parts: Vec<Self>) -> Vec<Self> {
        let mut homeless = Vec::new();
        for part in parts {
            let holds = |home: &&mut Self| home.rect.contains(part.rect.center());
            match homes.iter_mut().filter(holds).min_by(|a, b| a.rect.area().total_cmp(&b.rect.area())) {
                Some(home) => home.inside.push(part),
                None => homeless.push(part),
            }
        }
        homeless
    }
}

/// Covers the places `blank`.
pub(super) fn write_blank(out: &mut impl Write, blank: &[Rect]) -> std::io::Result<()> {
    let [r, g, b, _] = BLANK.to_array();
    for rect in blank.iter().filter(|rect| rect.is_finite()) {
        writeln!(out, r##"<rect class="sw-blank"{} fill="#{r:02x}{g:02x}{b:02x}"/>"##, At(*rect))?;
    }
    Ok(())
}

/// Writes the groups of `named`, each with those in it. They are three deep at most: a tile, a lane, a control.
pub(super) fn write_named(out: &mut impl Write, named: &[Named]) -> std::io::Result<()> {
    for part in named.iter().filter(|part| part.rect.is_finite()) {
        let (class, role, name) = (part.kind.class(), part.kind.role(), Xml(&part.name));
        writeln!(
            out,
            r#"<g class="{class}" role="{role}" data-name="{name}" aria-label="{name}"><title>{name}</title>"#
        )?;
        writeln!(out, r#"<rect{} fill="none" pointer-events="all"/>"#, At(part.rect))?;
        write_named(out, &part.inside)?;
        writeln!(out, "</g>")?;
    }
    Ok(())
}

/// The place of a rectangle, to a hundredth of a point.
struct At(Rect);

impl Display for At {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        // adding zero turns -0 into 0
        let short = |value: f32| (f64::from(value) * 100.0).round() / 100.0 + 0.0;
        let (width, height) = (self.0.width().max(0.0), self.0.height().max(0.0));
        let [x, y, width, height] = [self.0.min.x, self.0.min.y, width, height].map(short);
        write!(f, r#" x="{x}" y="{y}" width="{width}" height="{height}""#)
    }
}

/// The signs that stand for something else in XML, as they are written. In an attribute a parser turns what breaks a line
/// into a space; a name is one line.
const ESCAPED: [(char, &str); 8] = [
    ('&', "&amp;"),
    ('<', "&lt;"),
    ('>', "&gt;"),
    ('"', "&quot;"),
    ('\'', "&apos;"),
    ('\t', " "),
    ('\n', " "),
    ('\r', " "),
];

/// Whether XML 1.0 has a place for `c` (section 2.2), apart from those of [ESCAPED].
fn is_held(c: char) -> bool {
    c >= ' ' && !matches!(c, '\u{fffe}' | '\u{ffff}')
}

/// Text as XML holds it: its own signs escaped, and U+FFFD for what XML 1.0 has no place for (section 2.2).
struct Xml<'a>(&'a str);

impl Display for Xml<'_> {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        use fmt::Write as _;
        for c in self.0.chars() {
            match ESCAPED.iter().find(|(sign, _)| *sign == c) {
                Some((_, escaped)) => f.write_str(escaped)?,
                None if is_held(c) => f.write_char(c)?,
                None => f.write_char(char::REPLACEMENT_CHARACTER)?,
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{pos2, vec2};

    fn at(x: f32, y: f32, width: f32, height: f32) -> Rect {
        Rect::from_min_size(pos2(x, y), vec2(width, height))
    }

    #[test]
    fn a_name_never_leaves_its_attribute() {
        let name = "a\" onload=\"x\"><script>\u{0}\n'";
        let mut out = Vec::new();
        write_named(&mut out, &[Named::new(NamedKind::Control, name, at(-0.001, 1.234, 3.0, 4.0))]).expect("a Vec takes every write");
        let text = String::from_utf8(out).expect("text");
        assert!(!text.contains("<script") && !text.contains("onload=\"x\""), "{text}");
        assert!(text.contains("x=\"0\" y=\"1.23\" width=\"3\" height=\"4\""), "{text}");
    }

    #[test]
    fn a_control_goes_into_the_smallest_part_that_holds_it() {
        let mut homes = [
            Named::new(NamedKind::Lane, "all", at(0.0, 0.0, 100.0, 100.0)),
            Named::new(NamedKind::Lane, "one", at(0.0, 0.0, 100.0, 20.0)),
        ];
        let control = |name: &str, y: f32| Named::new(NamedKind::Control, name, at(5.0, y, 10.0, 10.0));
        let left = Named::sort_into(&mut homes, vec![control("in one", 5.0), control("in all", 50.0), control("in none", 200.0)]);
        let names = |parts: &[Named]| parts.iter().map(|part| part.name.clone()).collect::<Vec<_>>();
        let [all, one] = &homes;
        assert_eq!(
            (names(&all.inside), names(&one.inside), names(&left)),
            (vec!["in all".to_owned()], vec!["in one".to_owned()], vec!["in none".to_owned()])
        );
    }
}
