//! The settings a person draws in the plot: from the form's values to the plot's [Drawn] and back.

use crate::plot::Drawn;
use eventfull_step_api::{DrawnAs, StepInfoOwned};
use eventfull_table_api::{DrawnBand, DrawnBandsOwned, DrawnPlacesOwned, DrawnRegionsOwned, Region};
use serde_json::{Value, json};
use ww_si::Count;
use ww_si::units::Item;

/// A setting of a step that is drawn.
#[derive(Debug, Clone)]
pub(super) struct Setting {
    /// The id of its group.
    pub(super) group: String,
    /// Its field in the group.
    pub(super) field: String,
    /// What the panel calls it.
    pub(super) title: String,
    pub(super) shape: DrawnAs,
    pub(super) items_max: Count<Item, u16>,
    /// The input and the need whose column it is drawn along.
    pub(super) across: (u16, u16),
}

impl Setting {
    /// Those of the step `info` whose shape this version knows. Another one stays a row of the form.
    pub(super) fn all(info: &StepInfoOwned) -> Vec<Self> {
        let known = info.drawn.iter().filter(|drawn| !matches!(drawn.shape, DrawnAs::Unknown(_)));
        let settings = known.map(|drawn| Self {
            group: drawn.group.clone(),
            field: drawn.field.clone(),
            title: super::words::field_title(&drawn.field),
            shape: drawn.shape,
            items_max: Count::new(drawn.items_max),
            across: (drawn.input, drawn.across),
        });
        settings.collect()
    }

    /// What the form holds for it. Nothing drawn yet is in the unit of the axis, `unit`.
    pub(super) fn read(&self, value: Option<&Value>, unit: &str) -> Drawn {
        let kept = value.map_or(Value::Null, Clone::clone);
        let list = |name: &str| kept.get(name).and_then(Value::as_array).cloned().unwrap_or_default();
        let of = kept.get("unit").and_then(Value::as_str).unwrap_or_default().to_owned();
        let drawn = match self.shape {
            DrawnAs::Regions => Drawn::Regions(DrawnRegionsOwned {
                unit: of,
                regions: list("regions").iter().filter_map(region).collect(),
            }),
            DrawnAs::Bands => Drawn::Bands(DrawnBandsOwned { unit: of, bands: list("bands").iter().filter_map(band).collect() }),
            DrawnAs::Places | DrawnAs::Unknown(_) => Drawn::Places(DrawnPlacesOwned {
                unit: of,
                places: list("places").iter().filter_map(Value::as_f64).collect(),
            }),
        };
        if drawn.is_empty() { self.empty(unit) } else { drawn }
    }

    /// Nothing drawn, on an axis in `unit`.
    pub(super) fn empty(&self, unit: &str) -> Drawn {
        let unit = unit.to_owned();
        match self.shape {
            DrawnAs::Regions => Drawn::Regions(DrawnRegionsOwned { unit, regions: Vec::new() }),
            DrawnAs::Bands => Drawn::Bands(DrawnBandsOwned { unit, bands: Vec::new() }),
            DrawnAs::Places | DrawnAs::Unknown(_) => Drawn::Places(DrawnPlacesOwned { unit, places: Vec::new() }),
        }
    }
}

fn number(value: &Value, name: &str) -> Option<f64> {
    value.get(name)?.as_f64()
}

fn region(value: &Value) -> Option<Region> {
    Some(Region { from: number(value, "from")?, to: number(value, "to")? })
}

fn band(value: &Value) -> Option<DrawnBand> {
    Some(DrawnBand {
        place: number(value, "place")?,
        width: number(value, "width")?,
        height: number(value, "height"),
    })
}

/// `drawn` as the form keeps the field.
pub(super) fn to_value(drawn: &Drawn) -> Value {
    let unit = drawn.unit();
    match drawn {
        Drawn::Places(drawn) => json!({ "unit": unit, "places": drawn.places }),
        Drawn::Regions(drawn) => {
            let regions = drawn.regions.iter().map(|region| json!({ "from": region.from, "to": region.to }));
            json!({ "unit": unit, "regions": regions.collect::<Vec<_>>() })
        }
        Drawn::Bands(drawn) => {
            let bands = drawn.bands.iter();
            let bands = bands.map(|band| json!({ "place": band.place, "width": band.width, "height": band.height }));
            json!({ "unit": unit, "bands": bands.collect::<Vec<_>>() })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setting(shape: DrawnAs) -> Setting {
        Setting {
            group: "g".into(),
            field: "start".into(),
            title: "Start".into(),
            shape,
            items_max: Count::new(4),
            across: (0, 0),
        }
    }

    #[test]
    fn what_is_drawn_comes_back_from_the_form_as_it_was() {
        let band = |height| DrawnBand { place: 1580.0, width: 20.0, height };
        let all = [
            (DrawnAs::Places, Drawn::Places(DrawnPlacesOwned { unit: "1/cm".into(), places: vec![1.0, 2.5] })),
            (
                DrawnAs::Regions,
                Drawn::Regions(DrawnRegionsOwned {
                    unit: "1/cm".into(),
                    regions: vec![Region { from: 1.0, to: 2.0 }],
                }),
            ),
            (
                DrawnAs::Bands,
                Drawn::Bands(DrawnBandsOwned { unit: "1/cm".into(), bands: vec![band(None), band(Some(3.0))] }),
            ),
        ];
        for (shape, drawn) in all {
            assert_eq!(setting(shape).read(Some(&to_value(&drawn)), "nm"), drawn);
        }
    }

    #[test]
    fn nothing_drawn_yet_is_in_the_unit_of_the_axis() {
        let setting = setting(DrawnAs::Regions);
        assert_eq!(setting.read(None, "nm").unit(), "nm");
        assert_eq!(setting.read(Some(&json!({ "unit": "", "regions": [] })), "nm").unit(), "nm");
    }
}
