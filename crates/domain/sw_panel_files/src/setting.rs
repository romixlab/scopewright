//! The settings in use by their keys, as a field of a panel shows them.

use sw_settings::Settings;

/// `settings` as a tree by the parts of their keys, for [text_at].
pub fn by_key(settings: &Settings) -> serde_json::Value {
    serde_json::to_value(settings).unwrap_or_default()
}

/// The value at the dotted `key` of `all`, as a field shows it; `None` where none is set.
pub fn text_at(all: &serde_json::Value, key: &str) -> Option<String> {
    let at = key.split('.').try_fold(all, |level, name| level.get(name))?;
    match at {
        serde_json::Value::Null => None,
        serde_json::Value::String(text) => Some(text.clone()),
        other => Some(other.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::text_at;
    use serde_json::json;

    #[test]
    fn a_setting_is_found_by_its_key() {
        let all = json!({"timeline": {"fold_lanes": true, "name": "one", "none": null}});
        assert_eq!(text_at(&all, "timeline.fold_lanes").as_deref(), Some("true"));
        assert_eq!(text_at(&all, "timeline.name").as_deref(), Some("one"));
        for missing in ["timeline.none", "timeline.other", "other.name"] {
            assert_eq!(text_at(&all, missing), None, "{missing}");
        }
    }
}
