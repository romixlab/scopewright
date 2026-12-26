//! Charts of a network from its Touchstone file: S-parameters over frequency, and the Smith chart with its circles.
//!
//! These read no track, so they have no time and lead to no item. The file is read each time the chart is made.

mod error;
mod settings;
mod smith;
mod sweep;
mod through;

use crate::figure::Figure;
use crate::files::read_bytes;
use crate::protocol::noted;
use crate::{ChartKind, NoChart, Spec};
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use std::path::Path;
use ve_chart::{Chart, Unit};
use ve_chart_kinds::radio::GammaReading;
use ve_chart_kinds::radio::network::Network;
use ve_chart_kinds::radio::touchstone;

pub use error::NetworkProblem;
pub use settings::{Circle, LISTED_MAX, NetworkEnd, NetworkSettings, NetworkView, PATH_BYTES_MAX, VIEWS};
pub use sweep::Sweep;

/// A network and the name of its file.
struct Opened {
    name: String,
    network: Network,
}

/// The chart of the file that `spec` names, for a kind that [ChartKind::is_of_file].
///
/// It reads the file, so it belongs off the UI's thread.
///
/// # Errors
///
/// [NoChart] for a file that does not read or has not what the chart needs, and for a kind that reads tracks.
pub fn chart_of_file(spec: &Spec) -> Result<Figure, NoChart> {
    let settings = &spec.settings.network;
    match spec.kind {
        ChartKind::Smith => smith::draw(&open(&settings.file)?, settings),
        ChartKind::SParameters => sweep::draw(&open(&settings.file)?, settings),
        _ => Err(NoChart::NoTrack),
    }
}

/// Reads the network of the file at `path`.
fn open(path: &str) -> Result<Opened, NetworkProblem> {
    let path = Path::new(path);
    let bytes = read_bytes(path, touchstone::FILE_BYTES_MAX)?;
    let file = touchstone::read(&bytes, ports_said(path))?;
    let name = path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned();
    Ok(Opened { name, network: Network::from_file(&file)? })
}

/// How many ports the name of the file says it has: 2 for `amplifier.s2p`.
fn ports_said(path: &Path) -> Option<usize> {
    let end = path.extension()?.to_str()?.to_ascii_lowercase();
    end.strip_prefix('s')?.strip_suffix('p')?.parse().ok()
}

impl Opened {
    /// The first frequency and the last.
    fn range(&self) -> [f64; 2] {
        let frequency = self.network.frequency();
        [frequency.first().copied().unwrap_or(0.0), frequency.last().copied().unwrap_or(0.0)]
    }

    /// The figure of `chart`, whose `curves` lie over the frequencies of the file; `read` of it beside what the file is.
    fn figure(&self, chart: Chart, (curves, read): (&[String], Value), mut notes: Vec<String>) -> Figure {
        let [from, to] = self.range();
        let count = self.network.frequency().len();
        let mut told = Map::from_iter([
            ("file".to_owned(), self.name.as_str().into()),
            ("ports".to_owned(), self.network.ports().into()),
            ("frequencies".to_owned(), count.into()),
            ("from_hz".to_owned(), from.into()),
            ("to_hz".to_owned(), to.into()),
        ]);
        if let Value::Object(read) = read {
            told.extend(read);
        }
        notes.push(format!(
            "{}: {count} frequencies from {} to {}, as the file was when the chart was made.",
            self.name,
            hertz(from),
            hertz(to)
        ));
        let chart = noted(chart, notes);
        Figure {
            sweep: Some(Sweep::new(&chart, self.network.frequency().to_vec(), curves)),
            chart,
            run: None,
            origin: None,
            read: told.into(),
            leads: HashMap::new(),
            moments: HashMap::new(),
            rows: None,
            is_of_samples: false,
        }
    }

    /// What to say of `markers`: that they are read between the frequencies of the file, and which lie outside.
    fn marker_notes(&self, markers: &[f64]) -> Vec<String> {
        let [from, to] = self.range();
        let outside: Vec<String> = markers.iter().filter(|at| !(from..=to).contains(*at)).map(|at| hertz(*at)).collect();
        let between = "A marker between two frequencies of the file is read on a straight line from one to the other.";
        let mut notes = Vec::new();
        if markers.len() > outside.len() {
            notes.push(between.to_owned());
        }
        if !outside.is_empty() {
            notes.push(format!("Outside of the file, so not read: {}.", outside.join(", ")));
        }
        notes
    }
}

/// What a reflection means, as JSON.
fn reflection(of: &GammaReading) -> Value {
    json!({
        "reflection": [of.gamma.re, of.gamma.im],
        "impedance_ohm": of.impedance.map(|z| [z.re, z.im]),
        "swr": of.swr,
        "return_loss_db": of.return_loss,
    })
}

fn hertz(frequency: f64) -> String {
    Unit::new("Hz").text(frequency)
}
