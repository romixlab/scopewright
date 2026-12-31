//! Classes: what elements have that do not say it themselves.

use super::Sources;
use crate::error::{RobotError, Why};
use crate::xml::El;
use std::collections::HashMap;

/// How deep classes may lie in each other, and the most elements of one. Every shape and joint goes through all that
/// apply to it, so together they bound the time.
const DEPTH_MAX: u16 = 32;
const ELEMENTS_MAX: u16 = 32;

/// The class of everything that names none.
const MAIN: &str = "main";

/// The classes of a file by name.
#[derive(Default)]
pub(super) struct Classes<'a> {
    list: Vec<Class<'a>>,
    names: HashMap<&'a str, usize>,
}

/// What a class says, and the class it is in.
struct Class<'a> {
    parent: Option<usize>,
    /// How many classes it is in.
    depth: u16,
    elements: Vec<El<'a>>,
}

impl<'a> Classes<'a> {
    pub(super) fn read(tops: impl Iterator<Item = El<'a>>, sources: &Sources<'a>) -> Result<Self, RobotError> {
        let mut classes = Self::default();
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
        self.list.push(Class { parent, depth, elements: Vec::new() });
        self.names.insert(name, index);
        Ok(index)
    }

    /// The element with what its class says; without one of its own it has the class `around`, or the outermost.
    pub(super) fn style(&self, element: El<'a>, around: Option<&'a str>) -> Result<Styled<'a>, RobotError> {
        let named = element.attribute("class").or(around);
        let mut at = match named {
            Some(name) => Some(*self.names.get(name).ok_or_else(|| element.bad("class", name))?),
            // the outermost has any name
            None => (!self.list.is_empty()).then_some(0),
        };
        let mut levels = Vec::new();
        while let Some(class) = at.and_then(|at| self.list.get(at)) {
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
