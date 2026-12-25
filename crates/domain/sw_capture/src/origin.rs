//! Which device a stream was recorded from, as it was when the recording began (TL-274).

use eventfull_core::{TRACK_ORIGIN_NAME_MAX, TRACK_ORIGIN_VALUE_MAX};

/// Which device a stream came from at the start of its recording: kept beside its track on the run, not part of the
/// track's identity, so the same stream recorded from another board stays on the same track.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DeviceOrigin {
    /// The product, its board: "portwright".
    pub product: String,
    /// The serial number.
    pub serial: String,
    /// The name the bench gave it, if any.
    pub label: Option<String>,
    /// The firmware it ran, "portwright 0.5.0 (a1b2c3d)", where it told.
    pub firmware: Option<String>,
    /// Where it was plugged in: "usb 3-1.2".
    pub location: Option<String>,
    /// How it was reached: "direct" or "hub".
    pub route: Option<String>,
}

impl DeviceOrigin {
    /// Its rows of name and value, in the order a track's info shows them; those it does not know are left out, a
    /// value cut to fit the store's limit at a character's edge.
    pub(crate) fn rows(&self) -> Vec<(String, String)> {
        let Self { product, serial, label, firmware, location, route } = self;
        let rows = [
            ("product", Some(product)),
            ("serial", Some(serial)),
            ("label", label.as_ref()),
            ("firmware", firmware.as_ref()),
            ("location", location.as_ref()),
            ("route", route.as_ref()),
        ];
        rows.into_iter()
            .filter_map(|(name, value)| value.filter(|v| !v.is_empty()).map(|v| (name, v)))
            .map(|(name, value)| (clip(name, TRACK_ORIGIN_NAME_MAX), clip(value, TRACK_ORIGIN_VALUE_MAX)))
            .collect()
    }
}

/// `text` cut to at most `max` bytes at a character's edge.
fn clip(text: &str, max: usize) -> String {
    text[..text.floor_char_boundary(max)].to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_leave_out_what_is_not_known() {
        let origin = DeviceOrigin {
            product: "portwright".into(),
            serial: "0042".into(),
            firmware: Some("portwright 0.5.0".into()),
            label: Some(String::new()),
            ..DeviceOrigin::default()
        };
        let names: Vec<String> = origin.rows().into_iter().map(|(name, _)| name).collect();
        assert_eq!(names, ["product", "serial", "firmware"]);
    }

    #[test]
    fn a_long_value_is_cut_at_a_characters_edge() {
        let origin = DeviceOrigin {
            product: "é".repeat(TRACK_ORIGIN_VALUE_MAX),
            ..DeviceOrigin::default()
        };
        let rows = origin.rows();
        let product = &rows.first().expect("the product").1;
        assert!(product.len() <= TRACK_ORIGIN_VALUE_MAX && product.len() + 2 > TRACK_ORIGIN_VALUE_MAX);
    }
}
