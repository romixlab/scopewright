//! Files of made-up spectra, read and refused.

#![expect(clippy::indexing_slicing, reason = "tests index what they built; a wrong index is a failed test")]

mod corpus;
mod fuzzed;
mod real;
mod refused;
mod writer;

use eventfull_dataset::{ColumnFacts, DatasetError, Role, TableSource};
use sw_import_labspec::{Cells, CodePage, Curve, Parameter, Quantity, Spectrum, read};
use writer::{Column, File, param, table};

fn spectrum(file: &File) -> Spectrum {
    read(&file.bytes(), CodePage::default()).unwrap_or_else(|e| panic!("{e}"))
}

fn quantity(value: f64, unit: &str) -> Option<Quantity> {
    Some(Quantity { value, unit: unit.into() })
}

#[test]
fn a_curve_with_its_axes() {
    let read = spectrum(&File::full());
    assert_eq!(read.name, "demo");
    let x = Curve {
        name: "Spectr".into(),
        unit: "1/cm".into(),
        values: vec![100.0, 125.0, 150.0, 175.0, 200.0],
    };
    let y = Curve {
        name: "Intens".into(),
        unit: "Cnt".into(),
        values: vec![1.0, 2.5, 80.0, 3.0, -0.5],
    };
    assert_eq!((read.x, read.y), (x, y));
}

#[test]
fn an_axis_may_fall() {
    let mut file = File::new(Vec::new());
    file.ends = vec![200.0, 100.0, 0.0, 0.0];
    assert_eq!(spectrum(&file).x.values, [200.0, 175.0, 150.0, 125.0, 100.0]);
}

#[test]
fn the_settings_with_the_units_of_the_file() {
    let settings = spectrum(&File::full()).settings;
    assert_eq!(settings.description.as_deref(), Some("a test at 20 °C"));
    assert_eq!(settings.power.as_deref(), Some("1 mW"));
    assert_eq!(settings.operator, None, "a row without a cell");
    assert_eq!(settings.instrument.as_deref(), Some("Bench"));
    assert_eq!(settings.exposure, quantity(2.5, "sec"));
    assert_eq!(settings.accumulations.map(|n| n.get()), Some(4));
    assert_eq!(settings.spectrograph.as_deref(), Some("Multi"));
    assert_eq!(settings.hole, quantity(100.0, "µm"));
    assert_eq!(settings.laser, quantity(532.0, "nm"));
}

#[test]
fn the_settings_of_the_optics_and_the_stage() {
    let settings = spectrum(&File::full()).settings;
    assert_eq!(settings.grating, quantity(1200.0, ""));
    assert_eq!(settings.objective.as_deref(), Some("x20"));
    assert_eq!(settings.filter.as_deref(), Some("D 1"));
    assert_eq!((settings.stage_x, settings.stage_y), (quantity(-10.5, "µm"), quantity(20.0, "µm")));
    assert_eq!(settings.spectral_width, quantity(5.0, "1/cm"));
    assert_eq!(settings.detector.as_deref(), Some("Camera"));
    assert_eq!(settings.detector_size, quantity(512.0, ""));
    assert_eq!(settings.autofocus.as_deref(), Some("Off"));
}

#[test]
fn every_field_is_kept_also_an_unknown_one() {
    let fields = spectrum(&File::full()).fields();
    assert_eq!(fields.len(), 20);
    let last = fields.last().expect("a field");
    assert_eq!((last.table.as_str(), last.name.as_str()), ("Acq", "Humidity"));
    assert_eq!((last.text.as_str(), last.unit.as_str(), last.number), ("40", "%", Some(40.0)));
    let filter = fields.iter().find(|f| f.name == "Filter").expect("a filter");
    assert_eq!((filter.text.as_str(), filter.unit.as_str()), ("D 1", "OD"));
}

#[test]
fn a_number_that_is_none_stays_a_text() {
    for text in [&b"2,5"[..], b"", b"NaN", b"1e999"] {
        let acq = table(
            b"Acq",
            &[b"Exposition"],
            &[(b"Value", Column::Texts(0, vec![text])), (b"Unit", Column::Texts(0, vec![b"sec"]))],
        );
        let read = spectrum(&File::new(vec![acq]));
        assert_eq!(read.settings.exposure, None);
        let fields = read.fields();
        assert_eq!((fields[0].text.as_bytes(), fields[0].number), (text, None));
    }
}

#[test]
fn a_spectrum_is_a_table_with_conditions() {
    let mut file = File::full();
    file.values[2] = f32::NAN;
    let spectrum = spectrum(&file);
    let table = spectrum.table().expect("a table");
    let columns: Vec<_> = table.columns().iter().map(|c| (c.title(), c.role.clone())).collect();
    assert_eq!(columns, [("Spectr (1/cm)".into(), Role::Independent), ("Intens (Cnt)".into(), Role::Measured)]);
    let intensity = table.columns().find("Intens").expect("a column");
    let mut facts = ColumnFacts::default();
    facts.add(table.cells(intensity).expect("cells"));
    assert_eq!((facts.rows.get(), facts.missing.get(), facts.least, facts.most), (5, 1, Some(-0.5), Some(3.0)));

    let conditions = table.conditions();
    let says = |name: &str| conditions.get(name).map(ToString::to_string);
    assert_eq!(says("Laser").as_deref(), Some("532 nm"));
    assert_eq!(says("Humidity").as_deref(), Some("40 %"));
    assert_eq!(says("Filter").as_deref(), Some("D 1"));
    assert_eq!(says("Accumulation").as_deref(), Some("4"));
    assert_eq!(says("Operator"), None, "nothing was filled in");
}

#[test]
fn a_name_no_column_can_have_is_refused_by_the_table_alone() {
    let mut file = File::new(Vec::new());
    file.axes = vec![b"Intens", b"Intens"];
    assert_eq!(spectrum(&file).table(), Err(DatasetError::Twice("Intens".into())));
}

#[test]
fn the_history_with_times_and_parameters() {
    let history = spectrum(&File::full()).history;
    assert_eq!(history.len(), 2);
    let nanos = |at: usize| history[at].at.map(|t| t.raw());
    assert_eq!((nanos(0), nanos(1)), (Some(1_600_000_000_000_000_000), Some(1_600_000_060_000_000_000)));
    assert_eq!((history[0].operation.as_str(), history[0].parameters.len()), ("Acquired", 0));
    let set = |name: &str, value: &str| Parameter { name: name.into(), value: value.into() };
    assert_eq!(history[1].operation, "Baseline:Auto");
    assert_eq!(history[1].parameters, [set("Type", "Polynom"), set("Degree", "2"), set("", "fast")]);
    assert_eq!(history[1].parameters_text, "Type=Polynom, Degree=2, fast");
}

#[test]
fn what_is_not_known_is_kept() {
    let read = spectrum(&File::full());
    let block = &read.blocks[0];
    assert_eq!(
        (block.class.as_str(), block.kind.as_str(), block.bytes.as_slice()),
        ("Baseline", "", &[4, 0, 0, 0, 9][..])
    );
    let unknown: Vec<_> = read.unknown.iter().map(|u| u.bytes.len()).collect();
    assert_eq!(unknown, [4, 4, 8, 8]);
    assert_eq!(read.unknown[1].bytes, [0xff; 4]);
    let kinds: Vec<_> = read.tables[1].columns.iter().map(|c| c.kind).collect();
    assert_eq!(kinds, [0x4000, 0]);

    let extra = table(b"Extra", &[b"a", b"b"], &[(b"When", Column::Times(vec![60]))]);
    let read = spectrum(&File::new(vec![param(), extra]));
    assert!(matches!(&read.tables[1].columns[0].cells, Cells::Dates(dates) if dates.len() == 1));
}

#[test]
fn a_file_without_tables_is_a_curve() {
    let read = spectrum(&File::new(Vec::new()));
    assert_eq!((read.y.values.len(), read.tables.len(), read.history.len()), (5, 0, 0));
    assert_eq!(read.settings, Default::default());
}

#[test]
fn the_code_page_decides_letters_and_is_counted() {
    let mut file = File::new(Vec::new());
    file.name = b"\xcf\xf0\xee\xe1\xe0 5\xb5";
    let cyrillic = read(&file.bytes(), CodePage::Windows1251).expect("a spectrum");
    assert_eq!((cyrillic.name.as_str(), cyrillic.undecided.get()), ("Проба 5µ", 5));
    assert_eq!(spectrum(&file).name, "Ïðîáà 5µ");
    assert_eq!(spectrum(&File::full()).undecided.get(), 0);
    assert_eq!(cyrillic.letters.page(), Some(CodePage::Windows1251));
    assert_eq!(spectrum(&file).letters, cyrillic.letters, "whichever it was read in");
    assert_eq!(spectrum(&File::full()).letters.page(), None);
}
