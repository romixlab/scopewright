//! What a project sets for one of its tracks, at a path below a folder of `settings`: `settings/orientation/00000000000004d2`.
//!
//! Such a value is no setting of the app: no page lists it beside them, and its lane is where a person changes it.

/// Whether `key`, the path of a setting below `settings/`, belongs to one track: it lies in a folder, as no setting does.
#[must_use]
pub fn is_of_track(key: &str) -> bool {
    key.contains('/')
}

#[cfg(test)]
mod tests {
    use super::is_of_track;

    #[test]
    fn a_setting_of_the_app_is_of_no_track() {
        assert!(is_of_track("orientation/00000000000004d2"));
        assert!(!is_of_track("timeline.fold_lanes"));
    }
}
