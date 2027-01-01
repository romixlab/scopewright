//! What a device offers a panel: its items in their groups, each with the parts that fit it.

use crate::fit::{self, Fit, item};
use crate::word::Word;
use sw_tree::hole_of;
use ww_panel::{KindOwned, PanelOwned, UseIndex, WORDS};
use ww_self::{ApiBundleOwned, ApiItemKindOwned, ApiItemOwned, ApiLevelOwned};
use ww_si::Count;
use ww_si::units::Item;

/// Most items listed of one device.
pub const ITEMS_MAX: Count<Item, u32> = Count::new(1_024);

/// How deep the groups of a device are walked.
const DEPTH_MAX: Count<Item, u32> = Count::new(8);

/// An item of a device, and how a panel can show or set it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offered {
    /// Where it is, as a panel names it: `output.voltage`, `can[1].enabled`.
    pub path: String,
    /// Its name in its group: `voltage`.
    pub name: String,
    /// The array that the last index of `path` picks one of.
    pub array: Option<String>,
    /// What the API says of it.
    pub docs: String,
    /// The parts that fit it, the usual one first; else why none does.
    pub words: Result<Vec<Word>, String>,
}

/// A group of items, as the device groups them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group {
    /// Where it is; empty for the device itself.
    pub path: String,
    /// The array that the last index of `path` picks one of.
    pub array: Option<String>,
    /// What stands in it, without the groups in it.
    pub items: Vec<Offered>,
}

/// The items of a device, and whether some were left out past [ITEMS_MAX] or too deep.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Offers {
    /// The groups with an item, an outer one before those in it.
    pub groups: Vec<Group>,
    /// Some items are not listed.
    pub is_cut: bool,
}

impl Offers {
    /// What the device with the API `model` offers. `index` picks the element of an array, by the path of the array.
    pub fn of(model: &ApiBundleOwned, index: &dyn Fn(&str) -> u32) -> Self {
        let mut walk = Walk {
            model,
            index,
            left: ITEMS_MAX.get() as usize,
            found: Self::default(),
        };
        walk.level(&model.root, (String::new(), None), 0);
        walk.found
    }

    /// The item at `path`.
    pub fn find(&self, path: &str) -> Option<&Offered> {
        self.groups.iter().flat_map(|group| &group.items).find(|item| item.path == path)
    }
}

struct Walk<'a> {
    model: &'a ApiBundleOwned,
    index: &'a dyn Fn(&str) -> u32,
    left: usize,
    found: Offers,
}

impl Walk<'_> {
    fn level(&mut self, level: &ApiLevelOwned, (path, array): (String, Option<String>), depth: usize) {
        if depth >= DEPTH_MAX.get() as usize {
            self.found.is_cut = true;
            return;
        }
        let (inner, own): (Vec<_>, Vec<_>) = level.items.iter().partition(|item| matches!(item.kind, ApiItemKindOwned::Trait { .. }));
        let own = own
            .into_iter()
            .filter(|item| !matches!(item.kind, ApiItemKindOwned::Keys { .. } | ApiItemKindOwned::Mount { .. }));
        let own: Vec<_> = own.collect();
        self.found.is_cut |= own.len() > self.left;
        let items: Vec<_> = own.into_iter().take(self.left).map(|item| self.offered(item, &path)).collect();
        self.left = self.left.saturating_sub(items.len());
        if !items.is_empty() {
            self.found.groups.push(Group { path: path.clone(), array, items });
        }
        for item in inner {
            // a part that this app does not know the definition of offers nothing
            if hole_of(item, self.model).is_none()
                && let Ok(level) = item.get_as_level(self.model)
            {
                self.level(level, self.place(item, &path), depth.saturating_add(1));
            }
        }
    }

    /// The path of `item` in the group at `of`, and the array it is.
    fn place(&self, item: &ApiItemOwned, of: &str) -> (String, Option<String>) {
        let path = if of.is_empty() {
            item.ident.clone()
        } else {
            format!("{of}.{}", item.ident)
        };
        if item.is_array() {
            (format!("{path}[{}]", (self.index)(&path)), Some(path))
        } else {
            (path, None)
        }
    }

    fn offered(&self, item: &ApiItemOwned, of: &str) -> Offered {
        let (path, array) = self.place(item, of);
        Offered {
            words: fitting(&path, self.model),
            name: item.ident.clone(),
            docs: item.docs.iter().map(|line| line.trim()).collect::<Vec<_>>().join(" ").trim().to_owned(),
            path,
            array,
        }
    }
}

/// The parts that fit the item `path` of the API `model`, the usual one first: a button calls, a switch, a choice or a field
/// sets, and a reading shows what can only be read.
///
/// # Errors
///
/// Why none fits, as a sentence.
pub fn fitting(path: &str, model: &ApiBundleOwned) -> Result<Vec<Word>, String> {
    let item = item(path, model)?;
    let none = nothing();
    let of = UseIndex::new(0);
    let judged = |word: Word| {
        let kind = word.kind(of).ok_or_else(|| format!("No item is shown by {}", word.named()))?;
        fit::fit(&none, &kind, path, model).and_then(|fit| worth(word, &kind, fit))
    };
    let words: Vec<_> = Word::OF_ITEMS.into_iter().filter(|word| judged(*word).is_ok()).collect();
    if !words.is_empty() {
        return Ok(words);
    }
    let usual = if matches!(item.kind, ApiItemKindOwned::Method { .. }) {
        Word::Button
    } else {
        Word::Reading
    };
    Err(judged(usual).err().unwrap_or_else(|| format!("No part fits {path}")))
}

/// Refuses a part that could show the item, but not in a way that helps.
fn worth(word: Word, kind: &KindOwned, fit: Fit) -> Result<(), String> {
    let is_number = fit.measure.is_some();
    let helps = match kind {
        KindOwned::Progress { .. } => is_number,
        KindOwned::Status { .. } => !is_number && !fit.is_stream,
        KindOwned::Table { .. } => !is_number && fit.is_stream,
        _ => true,
    };
    helps.then_some(()).ok_or_else(|| format!("It does not help as {}", word.named()))
}

/// A panel without a part, for a judgement that reads no number of it.
fn nothing() -> PanelOwned {
    PanelOwned {
        id: String::new(),
        title: String::new(),
        help: String::new(),
        words: WORDS,
        nodes: Vec::new(),
        uses: Vec::new(),
        units: Vec::new(),
    }
}
