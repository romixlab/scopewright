//! What a person adds to the plot of a table: curves of other tables, and how each curve is lifted.

use eventfull_dataset::{Columns, Unit};
use eventfull_dataset_view::{Drawn, Side};

/// The most curves of other tables in one plot.
pub const ADDED_MAX: usize = 16;

/// The path of a table without the folder that all of them lie in: `runs/cold` for `data/runs/cold`.
pub fn table_name(path: &str) -> &str {
    path.strip_prefix("data/").unwrap_or(path)
}

/// The unit of the column of numbers `name` among `columns`; none where there is no such column.
pub fn unit_of(columns: &Columns, name: &str) -> Unit {
    let column = columns.find_number(name).and_then(|at| columns.get(at));
    column.map(|column| column.unit.clone()).unwrap_or_default()
}

/// How a curve is drawn away from its values: scaled, then shifted. The values themselves never change.
///
/// ```
/// use eventfull_dataset::Unit;
/// use sw_plot_curves::Lift;
///
/// let lift = Lift::new(0.5, 200.0).expect("a scale above 0");
/// assert_eq!(lift.of(10.0), 205.0);
/// assert_eq!(lift.text(&Unit::from("mV")).as_deref(), Some("x 0.5, + 200 mV"));
/// assert_eq!(Lift::NONE.text(&Unit::none()), None);
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Lift {
    factor: f64,
    shift: f64,
}

impl Default for Lift {
    fn default() -> Self {
        Self::NONE
    }
}

impl Lift {
    /// The curve lies at its values.
    pub const NONE: Self = Self { factor: 1.0, shift: 0.0 };

    /// Values times `factor`, then `shift` added, in the unit of the curve's column. `None` for a factor that is not
    /// above 0, and for a number that is not finite.
    pub fn new(factor: f64, shift: f64) -> Option<Self> {
        (factor.is_finite() && factor > 0.0 && shift.is_finite()).then_some(Self { factor, shift })
    }

    /// What a value is multiplied by.
    pub fn factor(self) -> f64 {
        self.factor
    }

    /// What is added then, in the unit of the column.
    pub fn shift(self) -> f64 {
        self.shift
    }

    /// Where `value` is drawn.
    pub fn of(self, value: f64) -> f64 {
        value.mul_add(self.factor, self.shift)
    }

    /// Whether the curve lies at its values.
    pub fn is_none(self) -> bool {
        self == Self::NONE
    }

    /// The same scale without the shift: that of an error bar.
    #[must_use]
    pub fn scale_alone(self) -> Self {
        Self { shift: 0.0, ..self }
    }

    /// `x 0.5, + 200 mV` for a column in `unit`; `None` for a curve at its values.
    pub fn text(self, unit: &Unit) -> Option<String> {
        let mut parts = Vec::new();
        if self.factor != 1.0 {
            parts.push(format!("x {}", short(self.factor)));
        }
        if self.shift != 0.0 {
            let sign = if self.shift < 0.0 { '-' } else { '+' };
            let space = if unit.is_none() { "" } else { " " };
            parts.push(format!("{sign} {}{space}{unit}", short(self.shift.abs())));
        }
        (!parts.is_empty()).then(|| parts.join(", "))
    }
}

/// `value` in four digits, without zeros at its end.
fn short(value: f64) -> String {
    let rounded = format!("{value:.3e}").parse::<f64>().unwrap_or(value);
    if (1e-4..1e9).contains(&rounded) {
        rounded.to_string()
    } else {
        format!("{rounded:e}")
    }
}

/// A column of another table, drawn in the plot.
#[derive(Debug, Clone, PartialEq)]
pub struct Added {
    /// The path of the table in the project: `data/runs/cold`.
    pub table: String,
    /// The column of numbers that is drawn.
    pub column: String,
    /// The column of that table that lies across; `None` for the one that its unit and its role propose. Where the rows
    /// lie across, it is not looked at.
    pub across: Option<String>,
    /// The axis it stands on.
    pub side: Side,
    /// How its points are drawn.
    pub drawn: Drawn,
    /// Whether it is left out until it is shown again.
    pub is_hidden: bool,
    /// How it is drawn away from its values.
    pub lift: Lift,
}

/// One curve of a plot, for a change of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Which {
    /// That of the column of this name, of the plot's own table.
    Own(String),
    /// The one at this place of [Curves::added].
    Added(usize),
}

/// What a person added to the plot of a table.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Curves {
    added: Vec<Added>,
    /// By column of the own table, only those that are lifted.
    own: Vec<(String, Lift)>,
}

impl Curves {
    /// The curves of other tables, in the order they were added.
    pub fn added(&self) -> &[Added] {
        &self.added
    }

    /// The one at `place`, to change it.
    pub fn added_mut(&mut self, place: usize) -> Option<&mut Added> {
        self.added.get_mut(place)
    }

    /// Whether nothing was added and nothing is lifted.
    pub fn is_empty(&self) -> bool {
        self.added.is_empty() && self.own.is_empty()
    }

    /// Whether the column `column` of the table at `table` is among them.
    pub fn has(&self, table: &str, column: &str) -> bool {
        self.added.iter().any(|added| added.table == table && added.column == column)
    }

    /// Adds `curve`; whether there was room for it. One that is there already is not added twice.
    pub fn add(&mut self, curve: Added) -> bool {
        let is_new = self.added.len() < ADDED_MAX && !self.has(&curve.table, &curve.column);
        if is_new {
            self.added.push(curve);
        }
        is_new
    }

    /// Takes out the one at `place`.
    pub fn remove(&mut self, place: usize) {
        if place < self.added.len() {
            self.added.remove(place);
        }
    }

    /// How the curve `which` is lifted.
    pub fn lift(&self, which: &Which) -> Lift {
        let lift = match which {
            Which::Own(column) => self.own.iter().find(|(name, _)| name == column).map(|(_, lift)| *lift),
            Which::Added(place) => self.added.get(*place).map(|added| added.lift),
        };
        lift.unwrap_or_default()
    }

    /// Lifts the curve `which` so.
    pub fn set_lift(&mut self, which: &Which, lift: Lift) {
        match which {
            Which::Own(column) => {
                self.own.retain(|(name, _)| name != column);
                if !lift.is_none() {
                    self.own.push((column.clone(), lift));
                }
            }
            Which::Added(place) => {
                if let Some(added) = self.added.get_mut(*place) {
                    added.lift = lift;
                }
            }
        }
    }

    /// Whether a curve is lifted.
    pub fn has_lifts(&self) -> bool {
        !self.own.is_empty() || self.added.iter().any(|added| !added.lift.is_none())
    }

    /// Puts every curve back at its values.
    pub fn reset(&mut self) {
        self.own.clear();
        for added in &mut self.added {
            added.lift = Lift::NONE;
        }
    }

    /// Forgets how the columns of the own table are lifted that `is_drawn` does not name.
    pub fn retain_own(&mut self, is_drawn: impl Fn(&str) -> bool) {
        self.own.retain(|(name, _)| is_drawn(name));
    }
}
