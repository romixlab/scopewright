//! Which connected device a device entry of a panel stands for.
//!
//! A panel names an API and a role of its own, never a serial number. The device with that role is meant; else the only
//! one with that API; else the person picks.

use sw_panel_files::bind::DeviceEntry;
use sw_tree::device::Connected;

/// The role of the device that `entry` stands for, of those `connected`. `picked` is the role the person chose, `now`
/// the one the panel works with: a panel in use never moves to another device by itself.
///
/// # Errors
///
/// Why there is none, as a sentence.
pub(crate) fn place(entry: &DeviceEntry, connected: &[Connected], picked: Option<&str>, now: Option<&str>) -> Result<String, String> {
    if let Some(picked) = picked {
        let other = connected.iter().find(|device| device.role == picked && device.api != entry.api);
        return match other {
            Some(other) => Err(format!("{picked} has the API {}, the panel needs {}", other.api, entry.api)),
            None => Ok(picked.to_owned()),
        };
    }
    let fits = |role: &str| connected.iter().any(|device| device.role == role && device.api == entry.api);
    if let Some(now) = now.filter(|now| fits(now)) {
        return Ok(now.to_owned());
    }
    if fits(&entry.id) {
        return Ok(entry.id.clone());
    }
    let mut same = offers(entry, connected);
    match (same.next(), same.next(), now) {
        (Some(only), None, _) => Ok(only.to_owned()),
        (Some(_), Some(_), _) => Err(format!("Several devices have the API {}: choose one", entry.api)),
        // it left: its last values stay
        (None, _, Some(now)) => Ok(now.to_owned()),
        (None, _, None) => Err(format!("No device with the API {} is connected", entry.api)),
    }
}

/// The roles that `entry` can stand for.
pub(crate) fn offers<'a>(entry: &'a DeviceEntry, connected: &'a [Connected]) -> impl Iterator<Item = &'a str> {
    connected.iter().filter(|device| device.api == entry.api).map(|device| device.role.as_str())
}

#[cfg(test)]
mod tests {
    use super::place;
    use sw_panel_files::UseIndex;
    use sw_panel_files::bind::DeviceEntry;
    use sw_tree::device::Connected;

    fn psu() -> DeviceEntry {
        DeviceEntry {
            entry: UseIndex::new(0),
            id: "psu".to_owned(),
            api: "bench_supply".to_owned(),
            help: String::new(),
            items: Vec::new().into(),
        }
    }

    fn there(devices: &[(&str, &str)]) -> Vec<Connected> {
        devices
            .iter()
            .map(|(role, api)| Connected { role: (*role).to_owned(), api: (*api).to_owned() })
            .collect()
    }

    #[test]
    fn the_role_of_the_same_name_comes_before_the_only_device() {
        let both = there(&[("left", "bench_supply"), ("psu", "bench_supply")]);
        assert_eq!(place(&psu(), &both, None, None).as_deref(), Ok("psu"));
        let one = there(&[("left", "bench_supply"), ("psu", "bench_load")]);
        assert_eq!(place(&psu(), &one, None, None).as_deref(), Ok("left"));
    }

    #[test]
    fn of_several_the_person_picks() {
        let two = there(&[("left", "bench_supply"), ("right", "bench_supply")]);
        assert!(place(&psu(), &two, None, None).is_err_and(|why| why.contains("choose one")));
        assert_eq!(place(&psu(), &two, Some("right"), None).as_deref(), Ok("right"));
    }

    #[test]
    fn a_panel_in_use_stays_with_its_device() {
        let both = there(&[("left", "bench_supply"), ("psu", "bench_supply")]);
        assert_eq!(place(&psu(), &both, None, Some("left")).as_deref(), Ok("left"));
        assert_eq!(place(&psu(), &[], None, Some("left")).as_deref(), Ok("left"), "its last values stay");
    }

    #[test]
    fn a_device_of_another_api_is_refused() {
        let other = there(&[("psu", "bench_load")]);
        assert!(place(&psu(), &other, None, None).is_err_and(|why| why.contains("bench_supply")));
        assert!(place(&psu(), &other, Some("psu"), None).is_err_and(|why| why.contains("bench_load")));
    }
}
