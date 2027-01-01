//! A new part written into the text of a panel, with the line in `uses` that it needs.
//!
//! The part comes last in its container. Comments, order, spaces and every other word stay. What comes out is read again:
//! without the new part it has to be the panel from before.

use crate::edit::{Edit, EditError, applied, end_of, is_same, panel_of, part};
use crate::name::{free_id, labelled};
use crate::place::words_of;
use crate::remove::less;
use crate::room::room;
use crate::word::{AREA, COLUMNS, Word};
use kdl::{KdlDocument, KdlNode};
use ww_kdl::{Shown, Writer};
use ww_panel::{NodeIndex, PanelOwned, Position, UseKindOwned, UseOwned};
use ww_panel_kdl::{Origin, read};

/// What one level of a text is indented by where nothing in it shows that.
const INDENT: &str = "    ";

/// The item of a device that a new part shows or sets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    /// The id of the device in the panel. One that the panel does not have is declared.
    pub device: String,
    /// The crate of its API.
    pub api: String,
    /// Where the item is in it: `output.voltage`.
    pub path: String,
}

/// A part to add.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Addition {
    /// What it is.
    pub word: Word,
    /// What it shows or sets; `None` for a part of [Word::PLAIN].
    pub item: Option<Item>,
    /// The title of a container, or the label of a part. Empty for the usual one.
    pub label: String,
    /// The id of the container it goes into; `None` for the panel itself.
    pub into: Option<String>,
    /// Where it was dropped: of this place its start counts alone. `None` for the next free place.
    pub near: Option<Position>,
}

/// A text with a part more.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Added {
    /// The text.
    pub text: String,
    /// The id of the new part.
    pub id: String,
}

/// The text of the panel `text` with the part `new` in it.
///
/// ```
/// use sw_panel_files::add::{Addition, Item, with_part};
/// use sw_panel_files::word::Word;
///
/// let text = "panel p title=\"P\" words=1 {\n    grid g columns=4 {\n    }\n}\n";
/// let item = Item { device: "psu".into(), api: "bench_supply".into(), path: "output.voltage".into() };
/// let new = Addition { word: Word::Reading, item: Some(item), label: String::new(), into: Some("g".into()), near: None };
/// let added = with_part(text, &new)?;
/// assert_eq!(added.id, "voltage");
/// assert!(added.text.contains("device psu api=\"bench_supply\""));
/// assert!(added.text.contains("reading voltage of=\"psu.output.voltage\" label=\"Voltage\" column=1 row=1 column-span=2"));
/// # Ok::<(), sw_panel_files::edit::EditError>(())
/// ```
///
/// # Errors
///
/// [EditError] when the text is no panel, has no such container or no room in it, or would be no panel with the part.
pub fn with_part(text: &str, new: &Addition) -> Result<Added, EditError> {
    let (panel, document) = panel_of(text)?;
    let root = root_of(&document)?;
    if root.children().is_some() {
        return with_braces(text, new, (panel, &document));
    }
    // a panel of a single line gets its braces first
    let at = root.entries().last().map(end_of).ok_or(EditError::Form)?;
    let text = applied(text, vec![Edit { at: at..at, text: format!(" {{{}}}", newline(text)) }]);
    let (panel, document) = panel_of(&text)?;
    with_braces(&text, new, (panel, &document))
}

fn root_of(document: &KdlDocument) -> Result<&KdlNode, EditError> {
    document.nodes().iter().find(|node| node.name().value() == "panel").ok_or(EditError::Form)
}

/// [with_part] in a `panel` that has its braces.
fn with_braces(text: &str, new: &Addition, (mut panel, document): (PanelOwned, &KdlDocument)) -> Result<Added, EditError> {
    let root = root_of(document)?;
    let (at, container) = container_of(new, (&panel, document), root)?;
    let place = room(&panel, at, new.word, new.near)?;
    let device = new.item.as_ref().map(|item| device_of(&panel, item));
    let of = new.item.as_ref().zip(device.as_ref()).map(|(item, (id, _))| format!("{id}.{}", item.path));
    let from = new.item.as_ref().map_or(new.word.text(), |item| &item.path);
    let id = free_id(from, |id| index_of(&panel, id).is_some());
    let mut edits = vec![child(text, container, &line(new, (&id, of.as_deref()), place)?)?];
    if let (Some(item), Some((id, true))) = (&new.item, device) {
        edits.push(declared(text, root, &id, &item.api)?);
        let kind = UseKindOwned::Device { api: item.api.clone() };
        panel.uses.push(UseOwned { id, help: String::new(), kind });
    }
    let text = applied(text, edits);
    let written = read(&text, Origin::Program).map_err(EditError::Panel)?;
    let rest = less(&written, &id).ok_or(EditError::Form)?;
    is_same(&rest, &panel)?.then_some(Added { text, id }).ok_or(EditError::Form)
}

/// The container of `new`: its node in the panel, and in the text.
fn container_of<'d>(
    new: &Addition,
    (panel, document): (&PanelOwned, &'d KdlDocument),
    root: &'d KdlNode,
) -> Result<(Option<NodeIndex>, &'d KdlNode), EditError> {
    let Some(id) = &new.into else {
        return Ok((None, root));
    };
    let found = index_of(panel, id).zip(part(document, id));
    found.map(|(at, node)| (Some(at), node)).ok_or_else(|| EditError::NoPart(id.clone()))
}

fn index_of(panel: &PanelOwned, id: &str) -> Option<NodeIndex> {
    (0..=u16::MAX)
        .map(NodeIndex::new)
        .zip(&panel.nodes)
        .find(|(_, node)| node.id == id)
        .map(|(at, _)| at)
}

/// The id of the device of `item` in `panel`, and whether it has to be declared.
fn device_of(panel: &PanelOwned, item: &Item) -> (String, bool) {
    let same = |entry: &&UseOwned| matches!(&entry.kind, UseKindOwned::Device { api } if *api == item.api);
    if panel.uses.iter().filter(same).any(|entry| entry.id == item.device) {
        return (item.device.clone(), false);
    }
    (free_id(&item.device, |id| panel.uses.iter().any(|entry| entry.id == id)), true)
}

/// The line of the part `new` with the id `id`, without its indentation and its end. `of` is the item with its device.
fn line(new: &Addition, (id, of): (&str, Option<&str>), place: Option<Position>) -> Result<String, EditError> {
    let mut out = Writer::new();
    out.node(new.word.text()).argument(Shown::Word(id));
    if let Some(of) = of {
        out.property(binding_word(new.word), Shown::Text(of));
    }
    sides(&mut out, new.word);
    named(&mut out, new);
    if let Some(place) = place {
        for (word, number) in words_of(place).ok_or(EditError::Form)? {
            // a part of one cell needs no word for it
            if !(word.ends_with("-span") && number == 1) {
                out.property(word, Shown::Whole(number));
            }
        }
    }
    Ok(out.finish())
}

/// The size that a board of the kind `word` says of itself.
fn sides(out: &mut Writer, word: Word) {
    if word == Word::Grid {
        out.property("columns", Shown::Whole(COLUMNS.get().into()));
    }
    if word == Word::Free {
        let [width, height] = AREA;
        out.property("area-width", Shown::Whole(width.get().into()));
        out.property("area-height", Shown::Whole(height.get().into()));
    }
}

/// The title, the label or the words of `new`.
fn named(out: &mut Writer, new: &Addition) {
    let usual = match (&new.item, new.word) {
        (Some(item), _) => labelled(&item.path),
        (None, Word::Section) => "Section".to_owned(),
        (None, Word::Text) => "Text".to_owned(),
        (None, _) => String::new(),
    };
    let label = if new.label.is_empty() { &usual } else { &new.label };
    if new.word == Word::Text {
        out.property("says", Shown::Text(label));
    } else {
        out.text(if new.word.is_container() { "title" } else { "label" }, label);
    }
}

/// The property that names what a part is bound to.
const fn binding_word(word: Word) -> &'static str {
    match word {
        Word::Button => "does",
        Word::Field | Word::Slider | Word::Switch | Word::Choice => "to",
        _ => "of",
    }
}

/// `line` as the last child of `node`.
fn child(text: &str, node: &KdlNode, line: &str) -> Result<Edit, EditError> {
    let outer = indent_at(text, node.span().offset());
    let end = newline(text);
    let Some(children) = node.children() else {
        let last = node.entries().last().map_or_else(|| node.name().span().offset() + node.name().span().len(), end_of);
        let text = format!(" {{{end}{outer}{INDENT}{line}{end}{outer}}}");
        return Ok(Edit { at: last..last, text });
    };
    let close = close_of(text, node).ok_or(EditError::Form)?;
    let before = text.get(..close).ok_or(EditError::Form)?;
    let start = before.rfind('\n').map_or(0, |at| at + 1);
    let is_alone = before.get(start..).is_some_and(|rest| rest.trim().is_empty());
    let inner = match children.nodes().last().filter(|_| is_alone) {
        Some(last) => indent_at(text, last.span().offset()),
        None => format!("{outer}{INDENT}"),
    };
    Ok(if is_alone {
        Edit { at: start..start, text: format!("{inner}{line}{end}") }
    } else {
        Edit {
            at: close..close,
            text: format!("{end}{inner}{line}{end}{outer}"),
        }
    })
}

/// The line that declares the device `id` with the API `api`, in the `uses` of the panel `root`, which comes first where
/// there is none.
fn declared(text: &str, root: &KdlNode, id: &str, api: &str) -> Result<Edit, EditError> {
    let mut out = Writer::new();
    out.node("device").argument(Shown::Word(id)).property("api", Shown::Text(api));
    let line = out.finish();
    if let Some(uses) = root.iter_children().find(|node| node.name().value() == "uses") {
        return child(text, uses, &line);
    }
    let after = root.entries().last().map(end_of).ok_or(EditError::Form)?;
    let open = text.get(after..).and_then(|rest| rest.find('{'));
    let (outer, end) = (indent_at(text, root.span().offset()), newline(text));
    let uses = format!("{end}{outer}{INDENT}uses {{{end}{outer}{INDENT}{INDENT}{line}{end}{outer}{INDENT}}}");
    let at = after + open.ok_or(EditError::Form)? + 1;
    Ok(Edit { at: at..at, text: uses })
}

/// Where the brace stands that closes `node`.
pub(crate) fn close_of(text: &str, node: &KdlNode) -> Option<usize> {
    let span = node.span();
    let start = span.offset();
    let written = text.get(start..start.checked_add(span.len())?)?;
    Some(start + written.rfind('}')?)
}

/// The spaces before what stands at the byte `at`, when nothing else does.
fn indent_at(text: &str, at: usize) -> String {
    let before = text.get(..at).unwrap_or_default();
    let line = before.rsplit('\n').next().unwrap_or_default();
    line.chars().take_while(|c| matches!(c, ' ' | '\t')).collect()
}

fn newline(text: &str) -> &'static str {
    if text.contains("\r\n") { "\r\n" } else { "\n" }
}

#[cfg(test)]
mod tests {
    use super::{Added, Addition, Item, with_part};
    use crate::edit::EditError;
    use crate::word::Word;
    use ww_panel::{Count, Index, Position};

    const PANEL: &str = r#"// bench 3
panel supply title="Bench" words=1 {
    uses {
        device psu api="bench_supply" // on the shelf
    }
    grid g columns=12 {
        reading voltage of="psu.output.voltage" label="Voltage" column=1 row=1 column-span=6 // at the clamps
        // the end
    }
}
"#;

    fn item(device: &str, api: &str, path: &str) -> Option<Item> {
        Some(Item {
            device: device.to_owned(),
            api: api.to_owned(),
            path: path.to_owned(),
        })
    }

    fn new(word: Word, item: Option<Item>, into: Option<&str>) -> Addition {
        Addition {
            word,
            item,
            label: String::new(),
            into: into.map(str::to_owned),
            near: None,
        }
    }

    #[test]
    fn a_part_comes_last_at_the_first_free_place() {
        let switch = new(Word::Switch, item("psu", "bench_supply", "output.enabled"), Some("g"));
        let Added { text, id } = with_part(PANEL, &switch).expect("there is room");
        let line = "        switch enabled to=\"psu.output.enabled\" label=\"Enabled\" column=7 row=1 column-span=4\n";
        assert_eq!(text, PANEL.replace("// the end\n", &format!("// the end\n{line}")));
        assert_eq!(id, "enabled");
        let Added { text, id } = with_part(&text, &switch).expect("there is room below");
        assert_eq!(id, "enabled-2");
        assert!(
            text.contains("enabled-2 to=\"psu.output.enabled\" label=\"Enabled\" column=1 row=2 column-span=4"),
            "{text}"
        );
    }

    #[test]
    fn a_device_that_the_panel_lacks_is_declared() {
        let load = new(Word::Reading, item("load", "bench_load", "current"), Some("g"));
        let text = with_part(PANEL, &load).expect("there is room").text;
        assert!(text.contains("// on the shelf\n        device load api=\"bench_load\"\n    }"), "{text}");
        assert!(text.contains("reading current of=\"load.current\""), "{text}");
        let taken = new(Word::Reading, item("psu", "bench_load", "current"), None);
        let text = with_part(PANEL, &taken).expect("the id gets a number").text;
        assert!(text.contains("device psu-2 api=\"bench_load\"") && text.contains("of=\"psu-2.current\""), "{text}");
    }

    #[test]
    fn a_panel_of_one_line_takes_parts_too() {
        let field = new(Word::Field, item("psu", "bench_supply", "output.voltage"), None);
        for empty in [
            "panel p title=\"P\" words=1\n",
            "panel p title=\"P\" words=1 {}\n",
            "panel p title=\"P\" words=1 { }",
        ] {
            let text = with_part(empty, &field).unwrap_or_else(|why| panic!("{empty}: {why}")).text;
            let (uses, part) = (text.find("uses {"), text.find("field voltage"));
            assert!(uses.is_some() && uses < part, "{text}");
        }
        let text = with_part("panel p title=\"P\" words=1", &field).expect("it is a panel").text;
        let expected = "panel p title=\"P\" words=1 {\n    uses {\n        device psu api=\"bench_supply\"\n    }\n    \
             field voltage to=\"psu.output.voltage\" label=\"Voltage\"\n}";
        assert_eq!(text, expected);
    }

    #[test]
    fn every_plain_word_is_written_and_takes_a_part() {
        let mut text = PANEL.to_owned();
        for word in Word::PLAIN {
            with_part(PANEL, &new(word, None, None)).unwrap_or_else(|why| panic!("{word:?} at the end: {why}"));
            let added = with_part(&text, &new(word, None, Some("g"))).unwrap_or_else(|why| panic!("{word:?}: {why}"));
            text = added.text;
            if word.is_container() {
                text = with_part(&text, &new(Word::Text, None, Some(&added.id)))
                    .unwrap_or_else(|why| panic!("{word:?}: {why}"))
                    .text;
            }
        }
        assert!(text.contains("// at the clamps") && text.contains("// the end"), "{text}");
    }

    #[test]
    fn a_dropped_part_stands_where_it_was_dropped_or_under_what_is_there() {
        let at = |column, row| Position::Cell {
            column: Index::new(column),
            row: Index::new(row),
            columns: Count::new(1),
            rows: Count::new(1),
        };
        let dropped = |near| Addition { near: Some(near), ..new(Word::Text, None, Some("g")) };
        let text = with_part(PANEL, &dropped(at(8, 5))).expect("free").text;
        assert!(text.contains("says=\"Text\" column=9 row=1 column-span=4"), "it rises: {text}");
        let text = with_part(PANEL, &dropped(at(0, 0))).expect("free").text;
        assert!(text.contains("says=\"Text\" column=1 row=2 column-span=4"), "{text}");
    }

    #[test]
    fn a_full_area_and_an_unknown_container_are_refused() {
        let text = "panel p title=\"P\" words=1 {\n    free f area-width=200 area-height=48 {\n    }\n}\n";
        let plain = new(Word::Text, None, Some("f"));
        let full = with_part(text, &plain).expect("one fits").text;
        assert!(full.contains("x=0 y=0 width=200 height=48"), "{full}");
        assert!(matches!(with_part(&full, &plain), Err(EditError::NoRoom(_))));
        assert!(matches!(with_part(text, &new(Word::Text, None, Some("g"))), Err(EditError::NoPart(_))));
    }
}
