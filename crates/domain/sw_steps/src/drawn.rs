//! What a person drew on the axis across, as a step takes it.

use crate::line::refuse;
use crate::words::sentence;
use eventfull_curve::Region;
use eventfull_step_module::api::{DrawnAs, DrawnOwned};
use eventfull_step_module::tables::{ColumnOwned, DrawnRegionsOwned};
use eventfull_step_module::{Group, Result};

/// A setting of `G` that is drawn on the axis across of the first table, `most` of them.
pub(crate) fn drawn<G: Group>(field: &str, shape: DrawnAs, most: usize) -> DrawnOwned {
    DrawnOwned {
        group: G::ID.into(),
        field: field.into(),
        shape,
        items_max: u16::try_from(most).unwrap_or(u16::MAX),
        input: 0,
        across: 0,
    }
}

/// Refuses what was drawn in `unit` where the axis has another one.
pub(crate) fn same_unit<G: Group>(field: &'static str, unit: &str, across: &ColumnOwned) -> Result<()> {
    if unit == across.unit {
        return Ok(());
    }
    let why = format!("It was drawn on an axis in \"{unit}\", and the axis is in \"{}\". Draw it again.", across.unit);
    Err(refuse::<G>((field, why)))
}

/// The regions drawn for `field`.
pub(crate) fn regions<G: Group>(field: &'static str, drawn: &DrawnRegionsOwned, across: &ColumnOwned) -> Result<Vec<Region>> {
    if drawn.regions.is_empty() {
        return Ok(Vec::new());
    }
    same_unit::<G>(field, &drawn.unit, across)?;
    let region = |drawn: &eventfull_step_module::tables::Region| {
        let region = Region::new(drawn.from, drawn.to);
        region.map_err(|error| refuse::<G>((field, sentence(error))))
    };
    drawn.regions.iter().map(region).collect()
}

/// The one region drawn for `field`; None where none was.
pub(crate) fn region<G: Group>(field: &'static str, drawn: &DrawnRegionsOwned, across: &ColumnOwned) -> Result<Option<Region>> {
    if drawn.regions.len() > 1 {
        return Err(refuse::<G>((field, "The step takes one region.".to_owned())));
    }
    Ok(regions::<G>(field, drawn, across)?.first().copied())
}
