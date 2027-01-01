//! What the changes of a panel's text share: the text read twice, as the panel and as its words, and the bytes that
//! change.

use core::fmt;
use core::ops::Range;
use kdl::{KdlDocument, KdlEntry, KdlError, KdlNode};
use ww_panel::PanelOwned;
use ww_panel_kdl::{LineError, Origin, WriteError, read, write};

/// The nodes in a panel that are no parts of it: the first word of one may be the id of a part.
const NO_PARTS: [&str; 3] = ["uses", "off-when", "option"];

/// Why a text was not changed. It stays as it was.
#[derive(Debug)]
pub enum EditError {
    /// The text is no panel, or would be none with the change.
    Panel(LineError),
    /// The text has an error that the panel's reader did not find.
    Text(KdlError),
    /// The panel has no part with this id.
    NoPart(String),
    /// The container with this id is full.
    NoRoom(String),
    /// The panel has a word that this version cannot write.
    Newer(WriteError),
    /// The change would reach more than it is for.
    Form,
}

impl fmt::Display for EditError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Panel(why) => why.fmt(f),
            Self::Text(why) => why.fmt(f),
            Self::NoPart(id) => write!(f, "the panel has no part {id}"),
            Self::NoRoom(id) => write!(f, "{id} has no free place for the part"),
            Self::Newer(why) => why.fmt(f),
            Self::Form => f.write_str("the text has a form in which this cannot be changed alone"),
        }
    }
}

impl std::error::Error for EditError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Panel(why) => Some(why),
            Self::Text(why) => Some(why),
            Self::Newer(why) => Some(why),
            Self::NoPart(_) | Self::NoRoom(_) | Self::Form => None,
        }
    }
}

/// Bytes of the text, and what stands there instead.
pub(crate) struct Edit {
    pub(crate) at: Range<usize>,
    pub(crate) text: String,
}

/// The panel that `text` writes, and its words with their places.
///
/// # Errors
///
/// [EditError] when the text is no panel.
pub(crate) fn panel_of(text: &str) -> Result<(PanelOwned, KdlDocument), EditError> {
    let panel = read(text, Origin::Program).map_err(EditError::Panel)?;
    let document = KdlDocument::parse_v2(text).map_err(EditError::Text)?;
    Ok((panel, document))
}

/// `text` with `edits`, which do not overlap. Of two at the same place the later one stands first.
pub(crate) fn applied(text: &str, mut edits: Vec<Edit>) -> String {
    // from the end, so that the bytes before an edit keep their numbers
    edits.sort_by_key(|edit| core::cmp::Reverse(edit.at.start));
    let mut written = text.to_owned();
    for edit in edits {
        written.replace_range(edit.at, &edit.text);
    }
    written
}

/// The node that writes the part `id`.
pub(crate) fn part<'a>(document: &'a KdlDocument, id: &str) -> Option<&'a KdlNode> {
    let panel = document.nodes().iter().find(|node| node.name().value() == "panel")?;
    part_in(panel, id)
}

/// The same below `node`. It nests no deeper than the reader of the panel allowed.
fn part_in<'a>(node: &'a KdlNode, id: &str) -> Option<&'a KdlNode> {
    let mut parts = node.iter_children().filter(|child| !NO_PARTS.contains(&child.name().value()));
    parts.find_map(|child| {
        let first = child.entries().iter().find(|entry| entry.name().is_none());
        if first.and_then(|entry| entry.value().as_string()) == Some(id) {
            Some(child)
        } else {
            part_in(child, id)
        }
    })
}

/// The name of a property; `None` for an argument.
pub(crate) fn name_of(entry: &KdlEntry) -> Option<&str> {
    entry.name().map(|name| name.value())
}

/// The first byte after `entry`.
pub(crate) fn end_of(entry: &KdlEntry) -> usize {
    entry.span().offset().saturating_add(entry.span().len())
}
/// Whether two panels say the same: their texts, as a program writes them, are equal.
pub(crate) fn is_same(one: &PanelOwned, other: &PanelOwned) -> Result<bool, EditError> {
    Ok(write(one).map_err(EditError::Newer)? == write(other).map_err(EditError::Newer)?)
}
