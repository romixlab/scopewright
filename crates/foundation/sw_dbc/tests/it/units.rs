//! Units by the names files give them.

use sw_dbc::{Signal, known_unit, parse};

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

#[test]
fn units_written_in_other_ways_are_the_same_units() {
    let alike = [
        ("m/s^2", "2.5 m/s²", &["m/s2", "meters/sec/sec", "Unit_MeterPerSeconSquar"][..]),
        ("m/s", "2.5 m/s", &["meters/sec", "m/sec"]),
        ("m", "2.5 m", &["meter", "meters", "Meters", "Unit_Meter"]),
        ("mph", "2.5 mph", &["MPH"]),
        ("bar", "2.5 bar", &["Bar", "Unit_Bar"]),
        ("kWh", "2.5 kW·h", &["KWh"]),
        ("deg", "2.5 °", &["degrees", "Degrees", "Unit_DegreOfArc"]),
        ("rev", "2.5 rev", &["turn", "turns", "revolutions"]),
        ("rev/s", "2.5 rev/s", &["turn/s", "turns/s"]),
        ("%", "2.5 %", &["percent", "Unit_PerCent"]),
        ("Nm", "2.5 N·m", &["Unit_NewtoMeter"]),
        ("1", "2.5", &["unitless", "Unitless", "Unit_None"]),
    ];
    for (name, shown, others) in alike {
        let unit = known_unit(name).unwrap_or_else(|| panic!("{name} is known"));
        assert_eq!(unit.of(2.5).to_string(), shown, "{name}");
        for other in others {
            assert_eq!(known_unit(other).as_ref(), Some(&unit), "{other}");
        }
    }
}

#[test]
fn what_may_be_two_units_stays_text() {
    for text in ["C", "g", "G", "F", "NM", "M", "counts", "km/h or MPH", "-"] {
        assert_eq!(known_unit(text), None, "{text}");
    }
}

/// The signal `name` in `unit` with `comment`.
fn signal(name: &str, unit: &str, comment: &str) -> Signal {
    let file = format!("BO_ 1 M: 8 X\n SG_ {name} : 0|8@1+ (1,0) [0|0] \"{unit}\" X\nCM_ SG_ 1 {name} \"{comment}\";\n");
    let database = parse(file.as_bytes());
    assert_eq!(database.problems, []);
    database.find(&format!("M.{name}")).expect("the signal").2.clone()
}

#[test]
fn a_c_is_a_temperature_only_where_the_file_says_so() {
    let text = |name: &str, unit: &str, comment: &str| signal(name, unit, comment).unit_text().to_owned();
    for name in ["OilTemp", "BatTempTarget", "TEMP_ENG", "tempLeft"] {
        assert_eq!(text(name, "C", ""), "°C", "{name}");
    }
    assert_eq!(text("Coolant", "C", "Engine coolant temperature"), "°C");
    for name in ["Coolant", "Charge", "AttemptedCharge", "TemporaryCharge"] {
        assert_eq!(text(name, "C", ""), "C", "{name}");
    }
    for unit in ["degC", "deg C", "Unit_DegreCelsi", "°C"] {
        assert_eq!(text("Coolant", unit, ""), "°C", "{unit}");
    }
    assert_eq!(text("Coolant", "V", ""), "V");
}

#[test]
fn the_degrees_of_a_temperature_are_no_angle() {
    assert_eq!(signal("OilTemp", "deg", "").known_unit(), None);
    assert_eq!(signal("OilTemp", "deg", "").unit_text(), "deg", "of which scale the file does not say");
    assert_eq!(signal("SteerAngle", "deg", "").known_unit(), known_unit("deg"));
}
