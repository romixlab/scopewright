//! The tables `Param` and `Acq`: how a spectrum was measured.

use exact_units::Count;

use crate::Table;

exact_units::unit! {
    /// A count of exposures added up into one spectrum.
    pub struct Accumulation = "accumulation", base;
}

/// A number of exposures added up into one spectrum.
pub type Accumulations = Count<Accumulation, u32>;

/// The fields of `Acq` whose text is a number, also where the file names no unit for it.
const NUMBERS: [&str; 9] = [
    "Exposition",
    "Accumulation",
    "Hole",
    "Laser",
    "Grating",
    "X",
    "Y",
    "Spec. width",
    "Detector size",
];

/// A number in the unit the file names for it.
#[derive(Debug, Clone, PartialEq)]
pub struct Quantity {
    /// The number, finite.
    pub value: f64,
    /// The symbol of its unit as the file writes it, `sec`; empty where it names none.
    pub unit: String,
}

/// One row of a table that says how the spectrum was measured: `Laser`, `532`, `nm`.
#[derive(Debug, Clone, PartialEq)]
pub struct Field {
    /// The table: `Acq`.
    pub table: String,
    /// Its name as the file writes it: `Exposition`.
    pub name: String,
    /// What it says; empty where nothing was filled in.
    pub text: String,
    /// The symbol of its unit; empty for none.
    pub unit: String,
    /// The number the text is, for a field that has a unit or is known to hold one; None where its text is no finite
    /// number.
    pub number: Option<f64>,
}

/// How a spectrum was measured. What the file lacks, or has another text for than a number, is None.
/// [Spectrum::fields](crate::Spectrum::fields) has these and all others as the file writes them.
///
/// A field that is a text in known files is one here, also where its text looks like a number.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Settings {
    /// What the measurement is about, as its operator wrote it.
    pub description: Option<String>,
    /// The laser power, a free text.
    pub power: Option<String>,
    /// Who measured.
    pub operator: Option<String>,
    /// The spectrometer.
    pub instrument: Option<String>,
    /// The time of one exposure.
    pub exposure: Option<Quantity>,
    /// How many exposures were added up.
    pub accumulations: Option<Accumulations>,
    /// How the spectrograph covered the range: `Multi` for several windows joined.
    pub spectrograph: Option<String>,
    /// The confocal hole.
    pub hole: Option<Quantity>,
    /// The wavelength of the laser.
    pub laser: Option<Quantity>,
    /// The grating. The file names no unit; gratings are named by their lines per millimetre.
    pub grating: Option<Quantity>,
    /// The objective: `x50`.
    pub objective: Option<String>,
    /// The filter in the laser's path, `----` in files without one.
    pub filter: Option<String>,
    /// The place of the stage along X.
    pub stage_x: Option<Quantity>,
    /// The place of the stage along Y.
    pub stage_y: Option<Quantity>,
    /// The spectral width.
    pub spectral_width: Option<Quantity>,
    /// The detector.
    pub detector: Option<String>,
    /// The size of the detector. The file names no unit.
    pub detector_size: Option<Quantity>,
    /// The autofocus: `Off`.
    pub autofocus: Option<String>,
}

/// The rows of every table that has a column `Value`.
pub(crate) fn fields(tables: &[Table]) -> Vec<Field> {
    let mut fields = Vec::new();
    for table in tables {
        let Some(values) = table.texts("Value") else {
            continue;
        };
        let units = table.texts("Unit").unwrap_or_default();
        for (row, name) in table.rows.iter().enumerate() {
            let text = values.get(row).cloned().unwrap_or_default();
            let unit = units.get(row).cloned().unwrap_or_default();
            let numeric = !unit.is_empty() || (table.kind == "Acq" && NUMBERS.contains(&name.as_str()));
            fields.push(Field {
                table: table.kind.clone(),
                name: name.clone(),
                number: if numeric {
                    text.trim().parse().ok().filter(|v: &f64| v.is_finite())
                } else {
                    None
                },
                text,
                unit,
            });
        }
    }
    fields
}

impl Settings {
    pub(crate) fn of(fields: &[Field]) -> Self {
        let find = |table: &str, name: &str| fields.iter().find(|f| f.table == table && f.name == name);
        let text = |table: &str, name: &str| find(table, name).map(|f| f.text.clone()).filter(|t| !t.is_empty());
        let acquired = |name: &str| text("Acq", name);
        let quantity = |name: &str| find("Acq", name).and_then(|f| Some(Quantity { value: f.number?, unit: f.unit.clone() }));
        Self {
            description: text("Param", "Description"),
            power: text("Param", "Power"),
            operator: text("Param", "Operator"),
            instrument: acquired("Instrument"),
            exposure: quantity("Exposition"),
            accumulations: acquired("Accumulation").and_then(|t| t.trim().parse().ok()).map(Accumulations::new),
            spectrograph: acquired("Spectro"),
            hole: quantity("Hole"),
            laser: quantity("Laser"),
            grating: quantity("Grating"),
            objective: acquired("Objective"),
            filter: acquired("Filter"),
            stage_x: quantity("X"),
            stage_y: quantity("Y"),
            spectral_width: quantity("Spec. width"),
            detector: acquired("Detector"),
            detector_size: quantity("Detector size"),
            autofocus: acquired("Autofocus"),
        }
    }
}
