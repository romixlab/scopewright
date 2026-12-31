//! An analyzer and an SPI bus as the items a host calls: their paths in a device's API.

use ww_self::{ApiBundleOwned, ApiItemKindOwned, ApiItemOwned};

/// The crate of the traits an analyzer serves.
pub const LOGIC_CRATE: &str = "ww_logic_analyzer";
/// The trait of an analyzer that captures into its memory.
pub const ANALYZER_TRAIT: &str = "LogicAnalyzer";
/// The trait of an analyzer that streams.
pub const STREAM_TRAIT: &str = "LogicStream";

/// An item of `ww_logic_analyzer::LogicAnalyzer` the app calls.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AnalyzerItem {
    /// `capabilities`: its channels, rates, memory and triggers.
    Capabilities,
    /// `capture`: arms it.
    Capture,
    /// `status`: how far the capture is.
    Status,
    /// `read_raw`: samples as raw words.
    ReadRaw,
    /// `read_transitions`: the edges of a channel.
    ReadTransitions,
    /// `abort`: stops the capture and drops its data.
    Abort,
}

impl AnalyzerItem {
    /// Its name in the trait.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Capabilities => "capabilities",
            Self::Capture => "capture",
            Self::Status => "status",
            Self::ReadRaw => "read_raw",
            Self::ReadTransitions => "read_transitions",
            Self::Abort => "abort",
        }
    }
}

/// An item of `ww_logic_analyzer::LogicStream` the app calls.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StreamItem {
    /// `data`: the chunks, once it is opened.
    Data,
    /// `stream_capabilities`: its rates and encodings.
    Capabilities,
}

impl StreamItem {
    /// Its name in the trait.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Data => "data",
            Self::Capabilities => "stream_capabilities",
        }
    }
}

/// The path of `item` of the analyzer at the item path `at` of a device with the API `model`; `None` when there is no
/// analyzer or the device leaves the item out.
#[must_use]
pub fn item_path(model: &ApiBundleOwned, at: &[u32], item: AnalyzerItem) -> Option<Vec<u32>> {
    path_in(model, at, ANALYZER_TRAIT, item.name())
}

/// The path of `item` of the stream at the item path `at` of a device with the API `model`; `None` when there is no
/// stream or the device leaves the item out.
#[must_use]
pub fn stream_item_path(model: &ApiBundleOwned, at: &[u32], item: StreamItem) -> Option<Vec<u32>> {
    path_in(model, at, STREAM_TRAIT, item.name())
}

/// The path of the item `named` of the trait `wanted` at `at`.
fn path_in(model: &ApiBundleOwned, at: &[u32], wanted: &str, named: &str) -> Option<Vec<u32>> {
    let chain = model.item_chain(at)?;
    let (trait_item, _) = chain.last()?;
    if !serves(model, trait_item, wanted) {
        return None;
    }
    let found = trait_item.get_as_level(model).ok()?.items.iter().find(|found| found.ident == named)?;
    if let ApiItemKindOwned::Trait { omitted: Some(omitted), .. } = &trait_item.kind
        && omitted.contains(&found.id)
    {
        return None;
    }
    Some(at.iter().copied().chain([found.id.0]).collect())
}

/// Whether `item` serves the trait `wanted` of [LOGIC_CRATE].
fn serves(model: &ApiBundleOwned, item: &ApiItemOwned, wanted: &str) -> bool {
    let level = item.get_as_level(model);
    level.is_ok_and(|level| level.trait_name == wanted && model.crate_name(level.crate_idx.0).is_ok_and(|krate| krate == LOGIC_CRATE))
}

/// The item path of the trait `wanted`, [ANALYZER_TRAIT] or [STREAM_TRAIT], of the analyzer whose either trait lies at
/// `at`. A device serves the two beside each other; `None` when there is none, or several that it may be.
#[must_use]
pub fn beside(model: &ApiBundleOwned, at: &[u32], wanted: &str) -> Option<Vec<u32>> {
    let chain = model.item_chain(at)?;
    let ((own, index), above) = chain.split_last()?;
    if serves(model, own, wanted) {
        return Some(at.to_vec());
    }
    if ![ANALYZER_TRAIT, STREAM_TRAIT].iter().any(|either| serves(model, own, either)) {
        return None;
    }
    let level = match above.last() {
        Some((parent, _)) => parent.get_as_level(model).ok()?,
        None => &model.root,
    };
    let mut others = level
        .items
        .iter()
        .filter(|other| other.is_array() == own.is_array() && serves(model, other, wanted));
    let found = others.next().filter(|_| others.next().is_none())?;
    let parent = at.len().checked_sub(1 + usize::from(index.is_some()))?;
    Some(at.iter().copied().take(parent).chain([found.id.0]).chain(*index).collect())
}
