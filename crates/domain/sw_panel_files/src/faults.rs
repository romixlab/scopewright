//! All that is wrong with the text of a panel, and where each part of it stands.
//!
//! The reader of `ww_panel_kdl` stops at the first fault. Here the node with that fault is taken out of the text and the rest
//! is read again, so one look at a text tells every part that is wrong. A fault of the document, of `uses` or of a group that
//! lost a part ends that: what would follow from it is no fault of its own.

use crate::file::{NO_TEXT, text_of};
use std::collections::BTreeMap;
use ww_kdl::{LineError, Node, Text, TextLimits};
use ww_panel::limits::PROGRAM_DESCRIPTION_MAX;
use ww_panel::{Bytes, PanelOwned};
use ww_panel_kdl::{Origin, read};
use ww_si::units::{Char, Item, Line};
use ww_si::{Count, Index, IndexFrom1};

/// Most faults that one look tells. Each takes a read of the whole text.
pub const FAULTS_MAX: Count<Item, u32> = Count::new(16);

/// The limits of the reader of panels, so that what it reads is read here too.
const TEXT: TextLimits = TextLimits { size: Bytes::new(4 * PROGRAM_DESCRIPTION_MAX.get()), depth: 16 };

/// What KDL puts before a node to take it out.
const OUT: &str = "/-";

/// One thing wrong with a text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fault {
    /// The line, 1 the first.
    pub line: IndexFrom1<Line, u32>,
    /// The character in it, 1 the first.
    pub column: IndexFrom1<Char, u32>,
    /// What is wrong there.
    pub why: String,
}

/// A line and a character in it, both 1 the first.
type Place = (u32, u32);

/// The panel that `bytes` write, or all that is wrong with them, in the order of the text: one fault at least.
///
/// # Errors
///
/// The faults, at most [FAULTS_MAX].
pub fn read_all(bytes: &[u8]) -> Result<PanelOwned, Vec<Fault>> {
    let whole = text_of(bytes).map_err(|line| {
        let line = u32::try_from(line).unwrap_or(u32::MAX);
        vec![Fault {
            line: numbered(line),
            column: numbered(1),
            why: NO_TEXT.to_owned(),
        }]
    })?;
    let mut text = whole.to_owned();
    let mut out: Vec<Place> = Vec::new();
    let mut faults: Vec<Fault> = Vec::new();
    loop {
        let error = match read(&text, Origin::Program) {
            Ok(panel) if faults.is_empty() => return Ok(panel),
            Ok(_) => break,
            Err(error) => error,
        };
        faults.push(fault(&text, &error, &out));
        let is_full = faults.len() >= FAULTS_MAX.get() as usize;
        let Some(place) = node_of(&text, place_of(&text, &error), &out).filter(|_| !is_full) else {
            break;
        };
        text.insert_str(offset(&text, place), OUT);
        out.push(place);
    }
    faults.sort_by_key(|fault| (fault.line.get(), fault.column.get()));
    Err(faults)
}

/// The line of each part of the panel `text`, by its id; empty for a text that does not read.
pub fn lines(text: &str) -> BTreeMap<String, IndexFrom1<Line, u32>> {
    let Ok(read) = Text::parse(text, &TEXT) else {
        return BTreeMap::new();
    };
    let nodes = walked(text, &read).into_iter().filter(|found| !found.is_in_uses);
    nodes.filter_map(|found| Some((id(found.node)?, numbered(found.place.0)))).collect()
}

/// A node of a text on the way through all of them.
struct Found<'t> {
    node: Node<'t>,
    place: Place,
    /// How many nodes it stands in.
    depth: usize,
    /// It is `uses` or stands in it.
    is_in_uses: bool,
}

/// The nodes of `text`, which reads as `read`, each before those in it.
fn walked<'t>(text: &str, read: &'t Text<'_>) -> Vec<Found<'t>> {
    let mut found = Vec::new();
    let mut open: Vec<(Node<'t>, usize, bool)> = read.nodes().map(|node| (node, 0, false)).collect();
    open.reverse();
    while let Some((node, depth, is_in_uses)) = open.pop() {
        let is_in_uses = is_in_uses || (depth == 1 && node.name() == "uses");
        let at = open.len();
        open.extend(node.children().map(|child| (child, depth + 1, is_in_uses)));
        if let Some(children) = open.get_mut(at..) {
            children.reverse();
        }
        found.push(Found { node, place: place_of(text, &node.refuse("")), depth, is_in_uses });
    }
    found
}

/// The first argument of `node`, which is the id of a part.
fn id(node: Node<'_>) -> Option<String> {
    if matches!(node.name(), "off-when" | "option" | "uses" | "panel") {
        return None;
    }
    let id = node.words().ok()?.argument("id")?.text().ok()?.to_owned();
    Some(id)
}

/// Where the node starts that the fault at `place` is of, to take it out; `None` where the fault is not one part's, or may
/// follow from the nodes taken `out` before.
fn node_of(text: &str, place: Place, out: &[Place]) -> Option<Place> {
    let read = Text::parse(text, &TEXT).ok()?;
    let nodes = walked(text, &read);
    let at = nodes.iter().rposition(|found| found.place <= place)?;
    let found = nodes.get(at)?;
    if found.depth == 0 || found.is_in_uses {
        return None;
    }
    let end = nodes.iter().skip(at + 1).find(|next| next.depth <= found.depth).map(|next| next.place);
    let lost_a_part = out.iter().any(|gone| *gone > found.place && end.is_none_or(|end| *gone < end));
    (!lost_a_part).then_some(found.place)
}

/// The byte of `text` at `place`.
fn offset(text: &str, (line, column): Place) -> usize {
    let before = |number: u32| usize::try_from(number.saturating_sub(1)).unwrap_or(usize::MAX);
    let start: usize = text.split_inclusive('\n').take(before(line)).map(str::len).sum();
    let rest = text.get(start..).unwrap_or_default();
    start + rest.chars().take(before(column)).map(char::len_utf8).sum::<usize>()
}

/// Where `error` of `text` is. Of a node behind one taken out in the same line, the parser tells the end of that one: this is
/// the node itself.
fn place_of(text: &str, error: &LineError) -> Place {
    let (line, column) = (error.line.get(), error.column.get());
    let rest = text.get(offset(text, (line, column))..).unwrap_or_default();
    let between = rest.chars().take_while(|char| matches!(char, ';' | ' ' | '\t')).count();
    (line, column.saturating_add(u32::try_from(between).unwrap_or(0)))
}

/// `error` of `text`, in which the nodes at `out` were taken out, at its place in the text as it was written.
fn fault(text: &str, error: &LineError, out: &[Place]) -> Fault {
    let (line, mut column) = place_of(text, error);
    // each place is one of the text with those before it taken out, so they are undone from the last on
    for (gone_line, gone_column) in out.iter().rev() {
        if *gone_line == line && column > *gone_column {
            column = column.saturating_sub(2);
        }
    }
    Fault {
        line: numbered(line),
        column: numbered(column),
        why: error.reason.to_string(),
    }
}

/// The number `number`, 1 the first.
fn numbered<Of>(number: u32) -> IndexFrom1<Of, u32> {
    // the last number has one before it, so the index is never the greatest one
    IndexFrom1::from_index(Index::new(number.saturating_sub(1))).expect("one below the last number")
}

#[cfg(test)]
mod tests {
    use super::{FAULTS_MAX, lines, read_all};

    fn told(text: &str) -> Vec<(u32, String)> {
        let faults = read_all(text.as_bytes()).expect_err("the text has faults");
        faults.into_iter().map(|fault| (fault.line.get(), fault.why)).collect()
    }

    const HEAD: &str = "panel p title=\"P\" words=1 {\n    uses {\n        device psu api=\"bench_supply\"\n    }\n";

    #[test]
    fn every_faulty_part_is_told_with_its_line() {
        let text = format!(
            "{HEAD}    reading v of=\"psu.v\" caption=\"V\"\n    reading good of=\"psu.v\" label=\"V\"\n    section s title=\"S\" {{\n        \
             knob k to=\"psu.v\"\n        field f to=\"load.v\" label=\"F\"\n    }}\n}}\n"
        );
        let faults = told(&text);
        let at: Vec<u32> = faults.iter().map(|(line, _)| *line).collect();
        assert_eq!(at, [5, 8, 9], "{faults:?}");
        assert!(faults[0].1.contains("caption"), "{faults:?}");
        assert!(faults[1].1.contains("knob"), "{faults:?}");
        assert!(faults[2].1.contains("load"), "{faults:?}");
    }

    #[test]
    fn a_fault_of_the_entries_is_told_alone() {
        let text = format!("{}    reading v of=\"psu.v\" label=\"V\"\n}}\n", HEAD.replace("api=", "apy="));
        let faults = told(&text);
        assert_eq!(faults.len(), 1, "{faults:?}");
        assert_eq!(faults[0].0, 3, "{faults:?}");
    }

    #[test]
    fn a_text_that_is_no_document_has_one_fault() {
        let faults = told("panel p title=\"P\" words=1 {\n    text t says=\"open\n}\n");
        assert_eq!(faults.len(), 1, "{faults:?}");
    }

    #[test]
    fn two_faults_in_one_line_keep_their_characters() {
        let text = format!("{HEAD}    knob a; knob b\n}}\n");
        let faults = read_all(text.as_bytes()).expect_err("no part is a knob");
        let at: Vec<_> = faults.iter().map(|fault| (fault.line.get(), fault.column.get())).collect();
        assert_eq!(at, [(5, 5), (5, 13)]);
    }

    #[test]
    fn a_fault_behind_two_in_its_line_keeps_its_character() {
        let text = format!("{HEAD}    knob a; knob b;  knob c\n}}\n");
        let faults = read_all(text.as_bytes()).expect_err("no part is a knob");
        let columns: Vec<_> = faults.iter().map(|fault| fault.column.get()).collect();
        assert_eq!(columns, [5, 13, 22]);
    }

    #[test]
    fn no_more_than_the_most_are_told() {
        let parts = "    knob k\n".repeat(40);
        assert_eq!(told(&format!("{HEAD}{parts}}}\n")).len(), FAULTS_MAX.get() as usize);
    }

    #[test]
    fn each_part_has_its_line() {
        let text = format!(
            "{HEAD}    section s title=\"S\" {{\n        button b does=\"psu.go\" label=\"B\" {{\n            off-when \"psu.on\" is=#true \
             why=\"On\"\n        }}\n    }}\n}}\n"
        );
        read_all(text.as_bytes()).expect("a good panel");
        let lines = lines(&text);
        let known: Vec<_> = lines.iter().map(|(id, line)| (id.as_str(), line.get())).collect();
        assert_eq!(known, [("b", 6), ("s", 5)]);
    }
}
