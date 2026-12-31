//! The lines a decoder is attached to, from their names to the places the host knows them by.

use sw_api_types::SourceRefOwned;
use sw_decode::{About, DecodeError, Wire, WireError, check_wires};
use sw_session_api::LineWireOwned;
use ww_si::Index;

/// `lines` as wires of the decoder `about`, their sources by their places in `inputs`.
///
/// # Errors
///
/// [DecodeError::Wires] when the decoder lacks a line, one is named twice, or one it needs is missing.
pub(crate) fn wires_of(about: &About, (inputs, lines): (&[SourceRefOwned], &[LineWireOwned])) -> Result<Vec<Wire>, DecodeError> {
    let place = |at: usize| Index::new(u8::try_from(at).unwrap_or(u8::MAX));
    let wire = |wire: &LineWireOwned| {
        let line = about.lines.iter().position(|line| line.name == wire.line.as_str());
        Ok(Wire {
            line: line.map(place).ok_or_else(|| WireError::NoSuchLine { name: wire.line.as_str().to_owned() })?,
            // one that is not there is past the end, which the check below tells
            source: place(inputs.iter().position(|input| *input == wire.source).unwrap_or(inputs.len())),
            channel: wire.channel,
        })
    };
    let wires = if about.lines.is_empty() && !lines.is_empty() {
        return Err(WireError::NoLines.into());
    } else {
        lines.iter().map(wire).collect::<Result<Vec<_>, WireError>>()?
    };
    check_wires(about, &wires, inputs.len())?;
    Ok(wires)
}

/// The sources `lines` name, each once and in the order of its first line.
#[must_use]
pub fn sources_named(lines: &[LineWireOwned]) -> Vec<SourceRefOwned> {
    let mut sources: Vec<SourceRefOwned> = Vec::new();
    for wire in lines {
        if !sources.contains(&wire.source) {
            sources.push(wire.source.clone());
        }
    }
    sources
}
