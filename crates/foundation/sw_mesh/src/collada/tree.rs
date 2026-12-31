//! The elements of a COLLADA file as a tree: its parts name each other by `id`, forwards and backwards.

use crate::xml::{Element, Next, Xml};
use crate::{Limits, MeshError};
use exact_units::Bytes;
use std::borrow::Cow;
use std::cell::Cell;
use std::collections::HashMap;
use std::ops::Range;

/// Most elements of a file.
const ELEMENTS_MAX: usize = 1 << 18;
/// Most elements looked at while a file is read: a node may hold another one many times.
const LOOKS_MAX: u32 = 1 << 24;

/// An element of a [`Tree`].
pub(super) type Node = u32;

struct Entry<'x> {
    element: Element<'x>,
    /// The text up to its end, for an element without others inside.
    text: Range<usize>,
    first: Option<Node>,
    next: Option<Node>,
}

pub(super) struct Tree<'x> {
    text: &'x str,
    entries: Vec<Entry<'x>>,
    ids: HashMap<String, Node>,
    looks: Cell<u32>,
    /// How many more bytes of texts and attributes may be read.
    left: Cell<u64>,
    read_max: Bytes<u64>,
}

impl<'x> Tree<'x> {
    pub(super) fn new(bytes: &'x [u8], limits: &Limits) -> Result<Self, MeshError> {
        let mut xml = Xml::new(bytes, limits)?;
        // all of it once, and as much again as a file may be long: a shape may stand in many places
        let read_max = Bytes::new((bytes.len() as u64).saturating_add(limits.file_max.get()));
        let mut tree = Self {
            text: xml.source(),
            entries: Vec::new(),
            ids: HashMap::new(),
            looks: Cell::new(0),
            left: Cell::new(read_max.get()),
            read_max,
        };
        // the elements that are open, each with the last one found inside
        let mut open: Vec<(Node, Option<Node>)> = Vec::new();
        while let Some(next) = xml.next()? {
            match next {
                Next::Start(element) => {
                    let node = tree.add(element, xml.after())?;
                    if let Some((parent, last)) = open.last_mut() {
                        let before = last.replace(node);
                        tree.link(*parent, before, node);
                    }
                    open.push((node, None));
                }
                Next::End => {
                    let ended = open.pop().and_then(|(node, _)| tree.entries.get_mut(node as usize));
                    if let Some(entry) = ended {
                        entry.text.end = xml.before().max(entry.text.start);
                    }
                }
            }
        }
        Ok(tree)
    }

    fn add(&mut self, element: Element<'x>, start: usize) -> Result<Node, MeshError> {
        if self.entries.len() >= ELEMENTS_MAX {
            return Err(MeshError::TooMany { what: "elements", most: ELEMENTS_MAX as u32 });
        }
        let node = self.entries.len() as Node;
        if let Some(id) = element.text("id")? {
            self.ids.entry(id.into_owned()).or_insert(node);
        }
        self.entries.push(Entry { element, text: start..start, first: None, next: None });
        Ok(node)
    }

    fn link(&mut self, parent: Node, before: Option<Node>, node: Node) {
        let place = match before {
            Some(before) => self.entries.get_mut(before as usize).map(|entry| &mut entry.next),
            None => self.entries.get_mut(parent as usize).map(|entry| &mut entry.first),
        };
        if let Some(place) = place {
            *place = Some(node);
        }
    }

    /// The first element; none in a file without one.
    pub(super) fn root(&self) -> Option<Node> {
        (!self.entries.is_empty()).then_some(0)
    }

    pub(super) fn name(&self, node: Node) -> &str {
        self.entries.get(node as usize).map_or("", |entry| entry.element.name())
    }

    /// The elements inside of `node`, in the order of the file.
    pub(super) fn children(&self, node: Node) -> impl Iterator<Item = Node> + '_ {
        let first = self.entries.get(node as usize).and_then(|entry| entry.first);
        std::iter::successors(first, |node| self.entries.get(*node as usize)?.next).inspect(|_| {
            self.looks.set(self.looks.get().saturating_add(1));
        })
    }

    /// The first element of this name inside of `node`.
    pub(super) fn child(&self, node: Node, name: &str) -> Option<Node> {
        self.children(node).find(|child| self.name(*child) == name)
    }

    /// The element down this way.
    pub(super) fn down(&self, node: Node, names: &[&str]) -> Option<Node> {
        names.iter().try_fold(node, |node, name| self.child(node, name))
    }

    pub(super) fn attribute(&self, node: Node, name: &str) -> Result<Option<Cow<'_, str>>, MeshError> {
        self.start(node)?.map_or(Ok(None), |element| element.text(name))
    }

    /// The attribute `name` as a whole number, `without` where it is not there.
    pub(super) fn whole(&self, node: Node, name: &str, without: u32) -> Result<u32, MeshError> {
        let whole = self.start(node)?.map_or(Ok(None), |element| element.whole(name))?;
        Ok(whole.unwrap_or(without))
    }

    /// The start of `node`, to search its attributes. Each search reads its text again, and so counts.
    fn start(&self, node: Node) -> Result<Option<&Element<'x>>, MeshError> {
        let element = self.entries.get(node as usize).map(|entry| &entry.element);
        self.count(element.map_or(Bytes::new(0), Element::len))?;
        Ok(element)
    }

    /// Takes so many bytes off what may still be read.
    fn count(&self, read: Bytes<u64>) -> Result<(), MeshError> {
        let left = self.left.get().checked_sub(read.get());
        self.left
            .set(left.ok_or(MeshError::TooLong { what: "the text that its parts share", most: self.read_max })?);
        Ok(())
    }

    /// The element that the attribute `name` names by `#id`; `what` it should be.
    pub(super) fn named(&self, node: Node, name: &str, what: &'static str) -> Result<Node, MeshError> {
        let address = self.attribute(node, name)?.ok_or_else(|| self.expected(node, "the name of another element"))?;
        let Some(id) = address.trim().strip_prefix('#') else {
            return Err(MeshError::Unsupported("a part from another file".to_owned()));
        };
        self.ids.get(id).copied().ok_or(MeshError::missing(what))
    }

    /// The element that `id` stands for.
    pub(super) fn by_id(&self, id: &str) -> Option<Node> {
        self.ids.get(id.trim().trim_start_matches('#')).copied()
    }

    /// The words inside of `node`. What is read counts, so that no text is read again and again without an end.
    pub(super) fn words(&self, node: Node) -> Result<impl Iterator<Item = &'x str> + use<'x>, MeshError> {
        let range = self.entries.get(node as usize).map_or(0..0, |entry| entry.text.clone());
        self.count(Bytes::new(range.len() as u64))?;
        Ok(self.text.get(range).unwrap_or_default().split_ascii_whitespace())
    }

    /// Whether the search has gone on for too long.
    pub(super) fn check(&self) -> Result<(), MeshError> {
        if self.looks.get() > LOOKS_MAX {
            return Err(MeshError::TooMany { what: "parts that hold each other", most: LOOKS_MAX });
        }
        Ok(())
    }

    /// That `what` should stand in `node`.
    pub(super) fn expected(&self, node: Node, what: &'static str) -> MeshError {
        self.entries
            .get(node as usize)
            .map_or(MeshError::expected(what), |entry| entry.element.expected(what))
    }
}
