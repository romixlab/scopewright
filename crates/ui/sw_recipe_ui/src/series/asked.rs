//! How the summary finds the same band in every table, as a person types it, and what an earlier summary was asked with.

use serde_json::Value;
use sw_api::sw_api_types::DataPathOwned;
use sw_api::sw_data_api::{RECIPE_BANDS_ASKED_MAX, RECIPE_SERIES_GROUP, RecipeBandAskedOwned, RecipeMatchingOwned};
use ww_api::prelude::MaxLen;

/// A band asked for, as typed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Band {
    pub(crate) name: String,
    pub(crate) place: String,
}

/// How bands are matched, as typed; an empty field leaves the choice to the summary.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Matching {
    pub(crate) bands: Vec<Band>,
    pub(crate) tolerance: String,
    pub(crate) ratios_to: String,
}

/// The number typed as `text`, which is `what`.
fn number(text: &str, what: &str) -> Result<f64, String> {
    let number = text.trim().replace(',', ".").parse::<f64>().ok().filter(|number| number.is_finite());
    number.ok_or_else(|| format!("{what} is not a number."))
}

/// [number], or `None` where nothing is typed.
fn number_or_none(text: &str, what: &str) -> Result<Option<f64>, String> {
    if text.trim().is_empty() {
        return Ok(None);
    }
    number(text, what).map(Some)
}

impl Matching {
    /// Why no band can be added.
    pub(crate) fn is_full(&self) -> Option<&'static str> {
        (self.bands.len() >= RECIPE_BANDS_ASKED_MAX).then_some("the summary has as many bands as can be asked for")
    }

    /// It as the command takes it.
    ///
    /// # Errors
    ///
    /// The first field that does not read, in words.
    pub(crate) fn asked(&self) -> Result<RecipeMatchingOwned, String> {
        let band = |(at, band): (usize, &Band)| {
            let at = at + 1;
            let name = band.name.trim();
            if name.is_empty() {
                return Err(format!("band {at} has no name."));
            }
            let name = MaxLen::new(name.to_owned()).map_err(|_too_long| format!("the name of band {at} is too long."))?;
            let place = number(&band.place, &format!("the place of band {at}"))?;
            Ok(RecipeBandAskedOwned { name, place })
        };
        let bands = self.bands.iter().enumerate().map(band).collect::<Result<Vec<_>, String>>()?;
        Ok(RecipeMatchingOwned {
            bands: MaxLen::new(bands).map_err(|_too_many| format!("a summary is asked for {RECIPE_BANDS_ASKED_MAX} bands at most."))?,
            tolerance: number_or_none(&self.tolerance, "the tolerance")?,
            ratios_to: number_or_none(&self.ratios_to, "the place of the band for ratios")?,
        })
    }
}

/// What a summary was asked with.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Again {
    /// The tables; none where there were too many for its record to list.
    pub(crate) tables: Vec<DataPathOwned>,
    /// The folder of the results; `None` where they were not kept.
    pub(crate) results: Option<String>,
    pub(crate) matching: Matching,
}

impl Again {
    /// What the `settings` of the last step of a summary say; `None` for those of any other step.
    pub(crate) fn of(settings: &str) -> Option<Self> {
        let settings: Value = serde_json::from_str(settings).ok()?;
        let asked = settings.get(RECIPE_SERIES_GROUP)?;
        let text = |value: &Value| value.as_str().map(str::to_owned);
        let number = |name: &str| asked.get(name).and_then(Value::as_f64).map(|number| number.to_string()).unwrap_or_default();
        let list = |name: &str| asked.get(name).and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
        let band = |band: &Value| {
            Some(Band {
                name: text(band.get("name")?)?,
                place: band.get("place")?.as_f64()?.to_string(),
            })
        };
        Some(Self {
            tables: list("tables").iter().filter_map(|path| MaxLen::new(text(path)?).ok().map(DataPathOwned)).collect(),
            results: asked.get("results").and_then(text),
            matching: Matching {
                bands: list("bands").iter().filter_map(band).collect(),
                tolerance: number("tolerance"),
                ratios_to: number("ratios_to"),
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(name: &str, place: &str) -> Matching {
        Matching {
            bands: vec![Band { name: name.to_owned(), place: place.to_owned() }],
            ..Matching::default()
        }
    }

    #[test]
    fn what_is_typed_becomes_what_the_command_takes() {
        let asked = Matching { tolerance: " 12,5 ".to_owned(), ..typed("D", "1350") }.asked().expect("it reads");
        assert_eq!((asked.bands[0].name.as_str(), asked.bands[0].place), ("D", 1350.0));
        assert_eq!((asked.tolerance, asked.ratios_to), (Some(12.5), None), "nothing typed is no choice");
    }

    #[test]
    fn a_field_that_does_not_read_is_named() {
        assert_eq!(typed("", "1").asked().expect_err("no name"), "band 1 has no name.");
        assert_eq!(typed("D", "x").asked().expect_err("no number"), "the place of band 1 is not a number.");
        let wide = Matching { tolerance: "wide".to_owned(), ..Matching::default() };
        assert_eq!(wide.asked().expect_err("no number"), "the tolerance is not a number.");
    }

    #[test]
    fn a_summary_is_asked_for_again_as_it_was() {
        let settings = serde_json::json!({ RECIPE_SERIES_GROUP: {
            "tables": ["data/a", "data/b"], "results": null, "bands": [{"name": "D", "place": 1350.5}], "tolerance": 20.0, "ratios_to": null,
        }});
        let again = Again::of(&settings.to_string()).expect("a summary");
        assert_eq!(again.tables.iter().map(|path| path.0.as_str()).collect::<Vec<_>>(), ["data/a", "data/b"]);
        assert_eq!(again.results, None);
        assert_eq!(again.matching, Matching { tolerance: "20".to_owned(), ..typed("D", "1350.5") });
        assert_eq!(Again::of(r#"{"other": {}}"#), None, "the settings of a step");
        assert_eq!(Again::of(""), None);
    }
}
