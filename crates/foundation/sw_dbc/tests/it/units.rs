//! Units by the names files give them.

use sw_dbc::known_unit;

#[test]
fn units_are_known_by_the_names_files_give_them() {
    let shown = |text: &str| known_unit(text).map(|unit| unit.of(12.5).to_string());
    assert_eq!(shown("mV").as_deref(), Some("12.5 mV"));
    assert_eq!(shown("km/h").as_deref(), Some("12.5 km/h"));
    assert_eq!(shown("%").as_deref(), Some("12.5 %"));
    assert_eq!(shown(" kW ").as_deref(), Some("12.5 kW"));
    assert_eq!(shown("rpm").as_deref(), Some("12.5 rev/min"));
    assert_eq!(shown("degC"), None, "no unit of its own: its zero is another");
    assert_eq!(shown("bananas"), None);
}
