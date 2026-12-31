//! XML element by element, so that a file of any length takes no more memory than its text.

use crate::{Limits, MeshError, Spot};
use exact_units::{Bytes, Index};
use quick_xml::events::{BytesStart, Event};
use quick_xml::{Reader, XmlVersion};
use std::borrow::Cow;

/// Most attributes of an element.
const ATTRIBUTES_MAX: usize = 64;
/// Longest name of an element: a reader compares it at every look.
const NAME_MAX: Bytes<u64> = Bytes::new(256);
/// Levels of elements that every file may have, whatever the depth of the tree in it.
const LEVELS: u32 = 32;

/// What stands next in a file.
pub(crate) enum Next<'x> {
    /// An element begins.
    Start(Element<'x>),
    /// The element that began last and has not ended yet ends.
    End,
}

/// The start of an element, with its attributes.
pub(crate) struct Element<'x> {
    start: BytesStart<'x>,
    spot: Spot,
}

/// Reads a file from its start to its end.
pub(crate) struct Xml<'x> {
    text: &'x str,
    /// Where the last event began.
    before: usize,
    reader: Reader<&'x [u8]>,
    /// Elements that have begun and not ended.
    open: u32,
    open_max: u32,
    /// The last element began and ended at once.
    ends: bool,
}

impl<'x> Xml<'x> {
    pub(crate) fn new(bytes: &'x [u8], limits: &Limits) -> Result<Self, MeshError> {
        let text = std::str::from_utf8(bytes).ok().ok_or(MeshError::expected("text in UTF-8"))?;
        Ok(Self {
            text,
            before: 0,
            reader: Reader::from_str(text),
            open: 0,
            open_max: limits.depth_max.get().saturating_add(LEVELS),
            ends: false,
        })
    }

    /// The whole text.
    pub(crate) const fn source(&self) -> &'x str {
        self.text
    }

    /// The byte where the last start or end of an element began.
    pub(crate) const fn before(&self) -> usize {
        self.before
    }

    /// The byte after it.
    pub(crate) fn after(&self) -> usize {
        self.reader.buffer_position() as usize
    }

    pub(crate) fn spot(&self) -> Spot {
        Spot::Byte(Index::new(self.reader.buffer_position()))
    }

    /// Counts an element that begins, unless it lies too deep or its name is too long.
    fn begin(&mut self, start: &BytesStart<'_>) -> Result<(), MeshError> {
        if self.open >= self.open_max {
            return Err(MeshError::TooMany { what: "elements inside of each other", most: self.open_max });
        }
        if start.name().into_inner().len() as u64 > NAME_MAX.get() {
            return Err(MeshError::TooLong { what: "the name of an element", most: NAME_MAX });
        }
        self.open += 1;
        Ok(())
    }

    /// The next thing that counts; none at the end of the file.
    pub(crate) fn next(&mut self) -> Result<Option<Next<'x>>, MeshError> {
        if std::mem::take(&mut self.ends) {
            self.open -= 1;
            return Ok(Some(Next::End));
        }
        loop {
            let spot = self.spot();
            self.before = self.after();
            let event = self.reader.read_event().map_err(MeshError::Xml)?;
            self.ends = matches!(event, Event::Empty(_));
            match event {
                Event::Start(start) | Event::Empty(start) => {
                    self.begin(&start)?;
                    return Ok(Some(Next::Start(Element { start, spot })));
                }
                Event::End(_) => {
                    self.open = self.open.saturating_sub(1);
                    return Ok(Some(Next::End));
                }
                // a type of document may define words that grow without end
                Event::DocType(_) => return Err(MeshError::Unsupported("a type of document in its XML".to_owned())),
                Event::Eof if self.open > 0 => return Err(MeshError::Cut("an element")),
                Event::Eof => return Ok(None),
                Event::Text(_) | Event::CData(_) | Event::Comment(_) | Event::Decl(_) | Event::PI(_) | Event::GeneralRef(_) => {}
            }
        }
    }
}

impl Element<'_> {
    /// Its name without the short name of its namespace.
    pub(crate) fn name(&self) -> &str {
        self.start.local_name().into_inner()
    }

    /// The bytes of its start: what a search for an attribute reads.
    pub(crate) fn len(&self) -> Bytes<u64> {
        Bytes::new(self.start.len() as u64)
    }

    /// Gives `take` each attribute: its name without the short name of a namespace, and its text.
    pub(crate) fn each(&self, mut take: impl FnMut(&str, &str) -> Result<(), MeshError>) -> Result<(), MeshError> {
        for attribute in self.start.attributes().with_checks(false).take(ATTRIBUTES_MAX) {
            let attribute = attribute.map_err(|why| MeshError::Xml(why.into()))?;
            let text = attribute.normalized_value(XmlVersion::Implicit1_0).map_err(MeshError::Xml)?;
            take(attribute.key.local_name().into_inner(), &text)?;
        }
        Ok(())
    }

    /// Its attribute `name`, without the short name of a namespace.
    pub(crate) fn text(&self, name: &str) -> Result<Option<Cow<'_, str>>, MeshError> {
        // each search ends at a small number, and none compares every attribute with every other
        for attribute in self.start.attributes().with_checks(false).take(ATTRIBUTES_MAX) {
            let attribute = attribute.map_err(|why| MeshError::Xml(why.into()))?;
            if attribute.key.local_name().into_inner() == name {
                return attribute.normalized_value(XmlVersion::Implicit1_0).map(Some).map_err(MeshError::Xml);
            }
        }
        Ok(None)
    }

    /// Its attribute `name` as a whole number, where it has it.
    pub(crate) fn whole(&self, name: &str) -> Result<Option<u32>, MeshError> {
        let whole = |text: Cow<'_, str>| text.trim().parse().ok().ok_or_else(|| self.expected("a whole number"));
        self.text(name)?.map(whole).transpose()
    }

    /// That `what` should stand in this element.
    pub(crate) const fn expected(&self, what: &'static str) -> MeshError {
        MeshError::Expected { spot: self.spot, what }
    }
}
