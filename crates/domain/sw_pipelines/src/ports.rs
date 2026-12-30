//! Which input of a decoder or an analysis a track goes to.

use eventfull_feed_store::FEED_DIMENSION;
use eventfull_pipeline_api::{InputPortOwned, PipelineInfoOwned};
use ww_tape::TrackDefOwned;

/// The place, among the inputs of `info`, of the one that takes a track of the definition `def` alone.
///
/// # Errors
///
/// Why none does, a sentence for a menu.
pub(crate) fn input_for(info: &PipelineInfoOwned, def: &TrackDefOwned) -> Result<usize, String> {
    if def.dimensions.iter().any(|dimension| dimension.name == FEED_DIMENSION) {
        return Err("this track only numbers the items of another".to_owned());
    }
    let takes = |input: &(usize, &InputPortOwned)| input.1.takes_track(def);
    let mut taking = info.inputs.iter().enumerate().filter(takes);
    let Some((place, _)) = taking.next() else {
        return Err("it takes no track of this kind".to_owned());
    };
    if let Some((_, other)) = taking.next() {
        return Err(format!("this track fits several of its inputs, such as \"{}\"", plain(&other.label)));
    }
    let needs_more = |input: &(usize, &InputPortOwned)| input.1.tracks_min > u16::from(input.0 == place);
    match info.inputs.iter().enumerate().find(needs_more) {
        Some((_, input)) => Err(format!("it needs more tracks than one, at its input \"{}\"", plain(&input.label))),
        None => Ok(place),
    }
}

/// `text` of a program as one line that ends no quotes around it: a character that misleads is a space.
pub(crate) fn plain(text: &str) -> String {
    let shown = text.chars().map(|c| match c {
        '"' => '\'',
        c if eventfull_module_api::misleads(c) || c.is_whitespace() => ' ',
        c => c,
    });
    shown.collect()
}
