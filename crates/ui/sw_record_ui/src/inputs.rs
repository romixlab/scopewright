//! Which of a session's sources are inputs, and what a row calls them.

use crate::model::Shown;
use sw_api::sw_api_types::SourceRefOwned;
use sw_api::sw_session_api::{SourceInfoOwned, SourceKind};

/// Whether `source` is an input: it gives samples, values or items. The others are settings and states of a device.
pub(crate) fn is_input(shown: &Shown, source: &SourceInfoOwned) -> bool {
    shown.input(&source.source).is_some() || source.kind != SourceKind::Property
}

/// Whether `source` is a camera (CAM-4): it has no level, so its part draws its row, and the panel never listens to it.
pub(crate) fn is_camera(source: &SourceRefOwned) -> bool {
    sw_api::sw_camera_api::is_camera(source.role.0.as_str(), source.path.as_str())
}

/// The input of a session with one alone: it has no tick, no round button and no heading.
pub(crate) fn only_input(shown: &Shown) -> Option<&SourceInfoOwned> {
    let mut inputs = shown.sources.iter().filter(|source| is_input(shown, source));
    let first = inputs.next()?;
    inputs.next().is_none().then_some(first)
}

/// The name of `source` as its row says it: without its device, whose heading stands above it.
pub(crate) fn short_name<'a>(shown: &Shown, source: &'a SourceInfoOwned) -> &'a str {
    let name = source.name.as_str();
    if only_input(shown).is_some() {
        return name;
    }
    without_role(name, source.source.role.0.as_str())
}

/// `name` without the `role` it starts with; whole where it starts with another word or is the role alone.
fn without_role<'a>(name: &'a str, role: &str) -> &'a str {
    let rest = name.strip_prefix(role).and_then(|rest| rest.strip_prefix(' '));
    rest.filter(|rest| !rest.is_empty()).unwrap_or(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_leaves_out_the_device_its_heading_names() {
        assert_eq!(without_role("portwright0 plug.current", "portwright0"), "plug.current");
        assert_eq!(
            without_role("portwright01 plug.current", "portwright0"),
            "portwright01 plug.current",
            "another device"
        );
        assert_eq!(without_role("audio0", "audio0"), "audio0");
        assert_eq!(without_role("audio0 ", "audio0"), "audio0 ", "never an empty name");
    }
}
