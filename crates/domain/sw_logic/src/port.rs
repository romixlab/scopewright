//! An analyzer and an SPI bus as the items a host calls: their paths in a device's API.

use ww_self::{ApiBundleOwned, ApiItemKindOwned};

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

/// The path of `item` of the analyzer at the item path `at` of a device with the API `model`; `None` when there is no
/// analyzer or the device leaves the item out.
#[must_use]
pub fn item_path(model: &ApiBundleOwned, at: &[u32], item: AnalyzerItem) -> Option<Vec<u32>> {
    let chain = model.item_chain(at)?;
    let (trait_item, _) = chain.last()?;
    let level = trait_item.get_as_level(model).ok()?;
    let is_analyzer = level.trait_name == ANALYZER_TRAIT && model.crate_name(level.crate_idx.0).is_ok_and(|krate| krate == LOGIC_CRATE);
    if !is_analyzer {
        return None;
    }
    let found = level.items.iter().find(|found| found.ident == item.name())?;
    if let ApiItemKindOwned::Trait { omitted: Some(omitted), .. } = &trait_item.kind
        && omitted.contains(&found.id)
    {
        return None;
    }
    Some(at.iter().copied().chain([found.id.0]).collect())
}
