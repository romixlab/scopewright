//! XML from strangers: parsed with limits, and its numbers checked.

use crate::error::{RobotError, Why};
use crate::file_path::{FilePath, PathError, told};
use crate::folder::Folder;
use crate::units::is_sane;
use exact_units::Bytes;
use roxmltree::{Document, Node, ParsingOptions};

/// The most bytes of a robot file. A humanoid with all its shapes takes 200 kB.
pub(crate) const FILE_LEN_MAX: Bytes<u64> = Bytes::new(16 << 20);
/// The most elements, texts and comments of a file.
const NODES_MAX: u32 = 400_000;
/// The most attributes of one element. The parser compares each with all before it.
const ATTRIBUTES_MAX: u32 = 256;
/// The most namespaces a file declares. The parser copies them for every element that declares one more.
const NAMESPACES_MAX: u32 = 64;

/// The longest name of a namespace that is looked at. All elements of a file may share one.
const NAMESPACE_LEN_MAX: Bytes<u64> = Bytes::new(1_024);

/// The text of the file.
pub(crate) fn text(folder: &dyn Folder, file: &FilePath) -> Result<String, RobotError> {
    text_within(folder, file, FILE_LEN_MAX)
}

/// The text of the file, refused where it is longer than `most`.
pub(crate) fn text_within(folder: &dyn Folder, file: &FilePath, most: Bytes<u64>) -> Result<String, RobotError> {
    let whole = |why| RobotError { file: file.clone(), line: None, why };
    let bytes = folder.read(file, most).map_err(|why| whole(Why::Folder(why)))?;
    String::from_utf8(bytes).map_err(|why| whole(Why::NotText(why.utf8_error())))
}

/// `text` as XML. A document type is refused, so no entity can blow up.
pub(crate) fn parse<'t>(file: &FilePath, text: &'t str) -> Result<Document<'t>, RobotError> {
    let whole = |why| RobotError { file: file.clone(), line: None, why };
    is_crowded(text).map_err(whole)?;
    let options = ParsingOptions { nodes_limit: NODES_MAX, ..ParsingOptions::default() };
    Document::parse_with_options(text, options).map_err(|why| match why {
        roxmltree::Error::NodesLimitReached => whole(Why::TooMany { what: "elements", most: NODES_MAX }),
        _ => RobotError {
            file: file.clone(),
            line: Some(why.pos().row),
            why: Why::Xml(why),
        },
    })
}

/// Refuses a text on which the parser would spend minutes or much memory.
fn is_crowded(text: &str) -> Result<(), Why> {
    if text.matches("xmlns").nth(NAMESPACES_MAX as usize).is_some() {
        return Err(Why::TooMany { what: "namespaces", most: NAMESPACES_MAX });
    }
    let mut attributes = 0_u32;
    let mut last = b' ';
    for byte in text.bytes() {
        match byte {
            b'<' => attributes = 0,
            b'"' | b'\'' if last == b'=' => attributes += 1,
            _ => {}
        }
        if attributes > ATTRIBUTES_MAX {
            return Err(Why::TooMany { what: "attributes in one element", most: ATTRIBUTES_MAX });
        }
        if !byte.is_ascii_whitespace() {
            last = byte;
        }
    }
    Ok(())
}

/// An element, and the file it is in.
#[derive(Clone, Copy)]
pub(crate) struct El<'a> {
    node: Node<'a, 'a>,
    file: &'a FilePath,
}

impl<'a> El<'a> {
    pub(crate) fn root(document: &'a Document<'a>, file: &'a FilePath) -> Self {
        Self { node: document.root_element(), file }
    }

    pub(crate) fn tag(self) -> &'a str {
        self.node.tag_name().name()
    }

    /// Whether xacro would have to run it.
    pub(crate) fn is_xacro(self) -> bool {
        let namespace = self.node.tag_name().namespace().unwrap_or_default();
        Bytes::new(namespace.len() as u64) <= NAMESPACE_LEN_MAX && namespace.contains("xacro")
    }

    /// How long it is in the file, with all in it.
    pub(crate) fn len(self) -> Bytes<u64> {
        Bytes::new(self.node.range().len() as u64)
    }

    /// The outermost element of its file.
    pub(crate) fn outermost(self) -> Self {
        Self { node: self.node.document().root_element(), ..self }
    }

    /// Whether both are the same element of the same file.
    pub(crate) fn is(self, other: Self) -> bool {
        self.node == other.node
    }

    pub(crate) const fn file(self) -> &'a FilePath {
        self.file
    }

    pub(crate) fn line(self) -> u32 {
        self.node.document().text_pos_at(self.node.range().start).row
    }

    /// The elements in it, one level down.
    pub(crate) fn children(self) -> impl Iterator<Item = Self> {
        self.node.children().filter(Node::is_element).map(move |node| Self { node, ..self })
    }

    /// The first element in it with this name.
    pub(crate) fn child(self, tag: &str) -> Option<Self> {
        self.children().find(|child| child.tag() == tag)
    }

    /// The elements in it, at any depth, and itself.
    pub(crate) fn all(self) -> impl Iterator<Item = Self> {
        self.node.descendants().filter(Node::is_element).map(move |node| Self { node, ..self })
    }

    pub(crate) fn attributes(self) -> impl Iterator<Item = &'a str> {
        self.node.attributes().map(|attribute| attribute.value())
    }

    pub(crate) fn attribute(self, name: &str) -> Option<&'a str> {
        self.node.attribute(name)
    }

    /// An attribute that has to be there.
    pub(crate) fn needed(self, name: &'static str) -> Result<&'a str, RobotError> {
        let missing = || self.refuse(Why::Missing { what: name });
        self.attribute(name).filter(|value| !value.is_empty()).ok_or_else(missing)
    }

    /// The `N` numbers of an attribute; `None` where it is not there.
    pub(crate) fn numbers<const N: usize>(self, name: &'static str) -> Result<Option<[f64; N]>, RobotError> {
        let Some(value) = self.attribute(name) else {
            return Ok(None);
        };
        numbers_of(value).map(Some).ok_or_else(|| self.bad(name, value))
    }

    /// The text in it, without the blanks around it; empty where there is none.
    pub(crate) fn text(self) -> Result<&'a str, RobotError> {
        let texts = self.node.children().filter(Node::is_text).filter_map(|node| node.text());
        let mut texts = texts.map(str::trim).filter(|text| !text.is_empty());
        let text = texts.next().unwrap_or_default();
        // a comment or an element in the middle: one half alone would be another value
        match texts.next() {
            Some(_) => Err(self.bad("the first piece of a text", text)),
            None => Ok(text),
        }
    }

    /// The text of the first element in it with this name; `None` where that is not there or empty.
    pub(crate) fn said(self, tag: &str) -> Result<Option<&'a str>, RobotError> {
        let text = self.child(tag).map_or(Ok(""), Self::text)?;
        Ok(Some(text).filter(|text| !text.is_empty()))
    }

    /// The text of an element in it that has to be there.
    pub(crate) fn needs_said(self, tag: &'static str) -> Result<&'a str, RobotError> {
        self.said(tag)?.ok_or_else(|| self.refuse(Why::Missing { what: tag }))
    }

    /// The `N` numbers in the first element in it with this name; `None` where that is not there.
    pub(crate) fn said_numbers<const N: usize>(self, tag: &'static str) -> Result<Option<[f64; N]>, RobotError> {
        let Some(child) = self.child(tag) else {
            return Ok(None);
        };
        let text = child.text()?;
        numbers_of(text).map(Some).ok_or_else(|| child.bad(tag, text))
    }

    /// The one number in the first element in it with this name; `None` where that is not there.
    pub(crate) fn said_number(self, tag: &'static str) -> Result<Option<f64>, RobotError> {
        Ok(self.said_numbers::<1>(tag)?.map(|[number]| number))
    }

    /// The one number of an attribute; `None` where it is not there.
    pub(crate) fn number(self, name: &'static str) -> Result<Option<f64>, RobotError> {
        Ok(self.numbers::<1>(name)?.map(|[number]| number))
    }

    /// The error `why`, about this element.
    pub(crate) fn refuse(self, why: Why) -> RobotError {
        RobotError { file: self.file.clone(), line: Some(self.line()), why }
    }

    /// The error that `what` cannot be `value`.
    pub(crate) fn bad(self, what: &'static str, value: &str) -> RobotError {
        self.refuse(Why::Bad { what, value: told(value) })
    }

    /// Up to `most` numbers of an attribute; none where it is not there.
    pub(crate) fn list(self, name: &'static str, most: usize) -> Result<Vec<f64>, RobotError> {
        let value = self.attribute(name).unwrap_or_default();
        let read = value.split_ascii_whitespace().take(most.saturating_add(1)).map(number).collect::<Option<Vec<_>>>();
        read.filter(|read| read.len() <= most).ok_or_else(|| self.bad(name, value))
    }

    /// The path `text` that this element names, seen from the folder `file` is in.
    pub(crate) fn beside(self, file: &FilePath, text: &str) -> Result<FilePath, RobotError> {
        let path = self.path(text)?;
        match file.as_str().rsplit_once('/') {
            Some((folder, _)) => self.path(&format!("{folder}/{path}")),
            None => Ok(path),
        }
    }

    pub(crate) fn path(self, text: &str) -> Result<FilePath, RobotError> {
        FilePath::new(text).map_err(|why: PathError| self.refuse(Why::Path(why)))
    }
}

/// The `N` numbers of a text; `None` where it has others, or more or less of them.
pub(crate) fn numbers_of<const N: usize>(text: &str) -> Option<[f64; N]> {
    // one more than wanted tells a list that is too long
    let read = text.split_ascii_whitespace().take(N + 1).map(number).collect::<Option<Vec<_>>>()?;
    read.try_into().ok()
}

/// A number that a robot can have.
fn number(text: &str) -> Option<f64> {
    text.parse().ok().filter(|number| is_sane(*number))
}
