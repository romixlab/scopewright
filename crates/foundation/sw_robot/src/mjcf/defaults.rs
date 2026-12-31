//! Classes: what elements have that do not say it themselves.

use super::Sources;
use crate::error::{RobotError, Why};
use crate::xml::El;
use exact_units::Bytes;
use std::cell::Cell;
use std::collections::HashMap;

/// How deep classes may lie in each other, and the most elements of one.
const DEPTH_MAX: u16 = 32;
const ELEMENTS_MAX: u16 = 32;

/// How much of the classes may be read for all shapes and joints together. Each goes through all that applies to it, and
/// one long text in a class would be read again for every one of them.
const READ_MAX: Bytes<u64> = Bytes::new(64 << 20);

/// The class of everything that names none.
const MAIN: &str = "main";

/// The classes of a file by name.
pub(super) struct Classes<'a> {
    list: Vec<Class<'a>>,
    /// How much of them may still be read.
    left: Cell<Bytes<u64>>,
    names: HashMap<&'a str, usize>,
}

/// What a class says, and the class it is in.
struct Class<'a> {
    parent: Option<usize>,
    /// How many classes it is in.
    depth: u16,
    elements: Vec<El<'a>>,
    /// How long its elements and its name are together.
    len: Bytes<u64>,
}

impl<'a> Classes<'a> {
    pub(super) fn read(tops: impl Iterator<Item = El<'a>>, sources: &Sources<'a>) -> Result<Self, RobotError> {
        let mut classes = Self {
            list: Vec::new(),
            left: Cell::new(READ_MAX),
            names: HashMap::new(),
        };
        let mut left: Vec<(El<'a>, Option<usize>)> = tops.map(|top| (top, None)).collect();
        left.reverse();
        while let Some((element, parent)) = left.pop() {
            let index = classes.class(element, parent)?;
            for child in sources.children(element) {
                if child.tag() == "default" {
                    left.push((child, Some(index)));
                } else if let Some(class) = classes.list.get_mut(index) {
                    if class.elements.len() >= usize::from(ELEMENTS_MAX) {
                        return Err(child.refuse(Why::TooMany { what: "elements in a class", most: ELEMENTS_MAX.into() }));
                    }
                    class.elements.push(child);
                    class.len += child.len();
                }
            }
        }
        Ok(classes)
    }

    /// The class of the element `<default>`. The outermost may be there several times and is one.
    fn class(&mut self, element: El<'a>, parent: Option<usize>) -> Result<usize, RobotError> {
        let name = match (element.attribute("class"), parent) {
            (Some(name), _) => name,
            (None, None) => MAIN,
            (None, Some(_)) => return Err(element.refuse(Why::Missing { what: "class" })),
        };
        if let Some(there) = self.names.get(name) {
            let is_top = parent.is_none() && self.list.get(*there).is_some_and(|class| class.parent.is_none());
            return if is_top {
                Ok(*there)
            } else {
                Err(element.bad("the name of a second class", name))
            };
        }
        let depth = parent.and_then(|parent| self.list.get(parent)).map_or(0, |parent| parent.depth.saturating_add(1));
        if depth > DEPTH_MAX {
            return Err(element.refuse(Why::TooMany { what: "classes in classes", most: DEPTH_MAX.into() }));
        }
        let index = self.list.len();
        let len = Bytes::new(name.len() as u64);
        self.list.push(Class { parent, depth, elements: Vec::new(), len });
        self.names.insert(name, index);
        Ok(index)
    }

    /// Takes what is read for `element` off what may still be read.
    fn count(&self, element: El<'a>, read: Bytes<u64>) -> Result<(), RobotError> {
        let left = self.left.get().get().checked_sub(read.get());
        let most = u32::try_from(READ_MAX.get()).unwrap_or(u32::MAX);
        let left = left.ok_or_else(|| element.refuse(Why::TooMany { what: "bytes in the classes of its elements", most }))?;
        self.left.set(Bytes::new(left));
        Ok(())
    }

    /// The element with what its class says; without one of its own it has the class `around`, or the outermost.
    pub(super) fn style(&self, element: El<'a>, around: Option<&'a str>) -> Result<Styled<'a>, RobotError> {
        // the name of the class around it is looked up again for each element in there
        self.count(element, Bytes::new(around.unwrap_or_default().len() as u64))?;
        let named = element.attribute("class").or(around);
        let mut at = match named {
            Some(name) => Some(*self.names.get(name).ok_or_else(|| element.bad("class", name))?),
            // the outermost has any name
            None => (!self.list.is_empty()).then_some(0),
        };
        let mut levels = Vec::new();
        while let Some(class) = at.and_then(|at| self.list.get(at)) {
            self.count(element, class.len)?;
            levels.extend(class.elements.iter().rev().filter(|other| other.tag() == element.tag()));
            at = class.parent;
        }
        Ok(Styled { element, levels })
    }
}

/// An element and, after it, what its classes say of such elements, the nearest first.
pub(super) struct Styled<'a> {
    pub(super) element: El<'a>,
    levels: Vec<El<'a>>,
}

impl<'a> Styled<'a> {
    /// An element that no class says anything of.
    pub(super) const fn plain(element: El<'a>) -> Self {
        Self { element, levels: Vec::new() }
    }

    /// The element and its classes, the nearest first.
    pub(super) fn levels(&self) -> impl Iterator<Item = El<'a>> {
        std::iter::once(self.element).chain(self.levels.iter().copied())
    }

    pub(super) fn attribute(&self, name: &str) -> Option<&'a str> {
        self.levels().find_map(|level| level.attribute(name))
    }

    /// The nearest element that has the attribute.
    fn with(&self, name: &str) -> Option<El<'a>> {
        self.levels().find(|level| level.attribute(name).is_some())
    }

    pub(super) fn numbers<const N: usize>(&self, name: &'static str) -> Result<Option<[f64; N]>, RobotError> {
        self.with(name).map_or(Ok(None), |level| level.numbers(name))
    }

    pub(super) fn number(&self, name: &'static str) -> Result<Option<f64>, RobotError> {
        self.with(name).map_or(Ok(None), |level| level.number(name))
    }

    /// Up to `N` numbers, 0 where none is said: a shorter list leaves the rest to the classes.
    pub(super) fn some_numbers<const N: usize>(&self, name: &'static str) -> Result<[f64; N], RobotError> {
        let mut numbers = [0.0; N];
        let mut said = 0;
        for level in self.levels() {
            let list = level.list(name, N)?;
            for (number, new) in numbers.iter_mut().zip(&list).skip(said) {
                *number = *new;
            }
            said = said.max(list.len());
        }
        Ok(numbers)
    }

    /// The error that the attribute cannot be what it is.
    pub(super) fn bad(&self, name: &'static str) -> RobotError {
        let level = self.with(name).unwrap_or(self.element);
        level.bad(name, level.attribute(name).unwrap_or_default())
    }
}
