//! The diameter of nanotubes from the place of their RBM, the radial breathing mode.

use crate::input::{Bands, NANOMETRES, SHIFT, error_of, info, optional, places, shifts, text, with_errors};
use crate::lines::{Line, Names};
use crate::sources::{ARAUJO_2008, BACHILO_2002, JORIO_2003, SOUZA_FILHO_2002};
use crate::words::{measures, note, number, texts, with_error};
use eventfull_step_module::api::{FindingsOwned, OutputOwned, PlanOwned, RequestOwned, RoleNeeded, Rows, StepInfoOwned};
use eventfull_step_module::tables::{Measure, NoteLevel, NoteOwned, Role};
use eventfull_step_module::{Desk, Group, Result as StepResult, Step, Work, settings};
use shrink_wrap::prelude::*;

/// The needs of the step, by their places.
const PLACES: u16 = 0;
const PLACE_ERRORS: u16 = 1;
/// The thinnest and the thickest tube that own constants can be for, in nm.
const DIAMETERS: [f64; 2] = [0.3, 10.0];

/// The publication whose relation between RBM and diameter is used.
#[derive_shrink_wrap(borrowed, owned, derive(Debug, Clone, Copy, PartialEq, Eq, Default), ww_repr = unib32)]
pub enum TubeRelation {
    /// Tubes in surroundings: 227/d times the root of 1 + 0.05786 d², 1.2 to 3 nm (Araujo et al. 2008,
    /// doi:10.1103/PhysRevB.77.241403).
    #[default]
    Surrounded,
    /// Tubes that nothing touches: 227/d, 1 to 4 nm (Araujo et al. 2008, doi:10.1103/PhysRevB.77.241403).
    Free,
    /// Single tubes on oxidised silicon: 248/d, 0.9 to 3 nm (Souza Filho et al. 2002, doi:10.1103/PhysRevB.65.085417).
    OnSilicon,
    /// Single tubes in water with a surfactant: 223.5/d + 12.5, 0.62 to 1.31 nm (Bachilo et al. 2002,
    /// doi:10.1126/science.1078727).
    InSurfactant,
    /// Bundles: 234/d + 10, 1.3 to 1.7 nm (Jorio et al. 2003, doi:10.1088/1367-2630/5/1/139).
    Bundles,
    /// The constants set below.
    Own,
}

/// Settings of the tube diameters.
#[derive_shrink_wrap(owned, derive(Debug, Clone, Copy, PartialEq))]
pub struct TubesSettings {
    /// Whose relation is used. Choose the one for tubes in the surroundings of the sample.
    pub relation: TubeRelation,
    /// With own constants: A of the relation A/d + B, in nm/cm, 100 to 400.
    pub own_a: f64,
    /// With own constants: B of the relation A/d + B, in 1/cm, -50 to 50.
    pub own_b: f64,
    /// With own constants: the thinnest tube they hold for, in nm, at least 0.3.
    pub own_from: f64,
    /// With own constants: the thickest tube they hold for, in nm, at most 10.
    pub own_to: f64,
}

impl Default for TubesSettings {
    fn default() -> Self {
        Self {
            relation: TubeRelation::Surrounded,
            own_a: 227.0,
            own_b: 0.0,
            own_from: 1.0,
            own_to: 2.0,
        }
    }
}

impl Group for TubesSettings {
    const ID: &'static str = "tech.vhrd.scopewright-raman.tubes";
    const LABEL: &'static str = "Diameter of tubes";
    const MODEL: &'static [u8] = ww_api::type_bundle!(crate::tubes::TubesSettings);

    fn check(&self) -> Result<(), (&'static str, String)> {
        if matches!(self.relation, TubeRelation::Unknown(_)) {
            return Err(("relation", "This version does not know the choice.".into()));
        }
        if !(100.0..=400.0).contains(&self.own_a) {
            return Err(("own_a", format!("A is {}, it must be 100 to 400 nm/cm.", self.own_a)));
        }
        if !(-50.0..=50.0).contains(&self.own_b) {
            return Err(("own_b", format!("B is {}, it must be -50 to 50 {SHIFT}.", self.own_b)));
        }
        let [least, most] = DIAMETERS;
        if !(least..=most).contains(&self.own_from) {
            return Err(("own_from", format!("The thinnest tube is {} nm, it must be {least} to {most} nm.", self.own_from)));
        }
        if self.own_to > self.own_from && self.own_to <= most {
            return Ok(());
        }
        Err((
            "own_to",
            format!("The thickest tube is {} nm, it must be more than the thinnest and at most {most} nm.", self.own_to),
        ))
    }
}

/// How the place of an RBM follows from the diameter.
#[derive(Debug, Clone, Copy)]
struct Relation {
    /// In nm/cm.
    a: f64,
    /// In 1/cm.
    b: f64,
    /// What the surroundings add, in 1/nm²; with it B is 0.
    c: f64,
    /// The diameters it holds for, in nm.
    range: [f64; 2],
    /// What it was found for.
    tubes: &'static str,
    source: &'static str,
}

const SURROUNDED: Relation = Relation {
    a: 227.0,
    b: 0.0,
    c: 0.05786,
    range: [1.2, 3.0],
    tubes: "tubes in surroundings such as a bundle, a surfactant or a substrate",
    source: ARAUJO_2008,
};
const FREE: Relation = Relation {
    c: 0.0,
    range: [1.0, 4.0],
    tubes: "tubes that nothing touches",
    ..SURROUNDED
};
const ON_SILICON: Relation = Relation {
    a: 248.0,
    b: 0.0,
    c: 0.0,
    range: [0.9, 3.0],
    tubes: "single tubes on oxidised silicon",
    source: SOUZA_FILHO_2002,
};
const IN_SURFACTANT: Relation = Relation {
    a: 223.5,
    b: 12.5,
    c: 0.0,
    range: [0.62, 1.31],
    tubes: "single semiconducting tubes in water with a surfactant",
    source: BACHILO_2002,
};
const BUNDLES: Relation = Relation {
    a: 234.0,
    b: 10.0,
    c: 0.0,
    range: [1.3, 1.7],
    tubes: "bundles of tubes",
    source: JORIO_2003,
};
/// All that were published.
const PUBLISHED: [Relation; 5] = [SURROUNDED, FREE, ON_SILICON, IN_SURFACTANT, BUNDLES];

impl Relation {
    fn of(own: &TubesSettings) -> Self {
        match own.relation {
            TubeRelation::Free => FREE,
            TubeRelation::OnSilicon => ON_SILICON,
            TubeRelation::InSurfactant => IN_SURFACTANT,
            TubeRelation::Bundles => BUNDLES,
            TubeRelation::Own => Self {
                a: own.own_a,
                b: own.own_b,
                c: 0.0,
                range: [own.own_from, own.own_to],
                tubes: "the tubes whose constants were set",
                source: "own constants, without a source",
            },
            // the group refuses one it does not know before this
            TubeRelation::Surrounded | TubeRelation::Unknown(_) => SURROUNDED,
        }
    }

    /// The diameter of a tube whose RBM is at `place`, wherever the relation holds or not. None where no tube is there.
    fn diameter(&self, place: Measure) -> Option<Measure> {
        let from_b = place.value - self.b;
        let squared = from_b * from_b - self.a * self.a * self.c;
        if from_b <= 0.0 || squared <= 0.0 {
            return None;
        }
        let value = self.a / squared.sqrt();
        // the slope of the relation: d³ω/A², which is d²/A where nothing surrounds the tube
        let slope = value * value * value * from_b / (self.a * self.a);
        Some(Measure { value, error: place.error.map(|error| slope * error) })
    }

    /// The same, but only where the relation holds.
    fn holds(&self, place: Measure) -> Option<Measure> {
        self.diameter(place).filter(|tube| (self.range[0]..=self.range[1]).contains(&tube.value))
    }

    /// It in words.
    fn formula(&self) -> String {
        if self.c > 0.0 {
            return format!("{}/d times the root of 1 + {} d²", self.a, self.c);
        }
        match self.b {
            b if b > 0.0 => format!("{}/d + {b}", self.a),
            b if b < 0.0 => format!("{}/d - {}", self.a, -b),
            _ => format!("{}/d", self.a),
        }
    }

    /// The diameter for a cell, and what is said beside it.
    fn told(&self, place: Measure) -> (Option<Measure>, String) {
        let [from, to] = self.range;
        match (self.holds(place), self.diameter(place)) {
            (Some(tube), _) => {
                let text = format!("For {}. The error is that of the place alone.", self.tubes);
                (Some(tube), text)
            }
            (None, Some(tube)) => {
                let side = if tube.value < from { "thinner" } else { "thicker" };
                (None, format!("No diameter: the tube is {side} than the {from} to {to} nm the relation holds for."))
            }
            (None, None) => (None, format!("No diameter: the relation has no tube there, and it holds for {from} to {to} nm.")),
        }
    }
}

/// The step.
pub(crate) struct Tubes;

impl Step for Tubes {
    fn info(&self) -> StepInfoOwned {
        info(
            "tubes",
            "Tube diameters",
            "Gives the diameter of a nanotube for each band from 83 to 373 1/cm, taken as an RBM. It misleads where the sample has no \
             nanotubes: any band there gets a diameter. The surroundings of the tubes matter more than the error.",
            &[TubesSettings::ID],
            vec![places(), optional("Place error", RoleNeeded::ErrorOf)],
        )
    }

    fn check(&self, request: &RequestOwned) -> StepResult<PlanOwned> {
        shifts(request)?;
        error_of(request, PLACE_ERRORS, PLACES)?;
        let _: TubesSettings = settings(&request.settings)?;
        let mut columns: Vec<_> = with_errors("Tube diameter", NANOMETRES, 0).into();
        columns.push(text("About the diameter", Role::Measured));
        let table = OutputOwned {
            name: "Tubes".into(),
            rows: Rows::Of { table: 0 },
            columns,
            conditions: vec![],
        };
        Ok(PlanOwned { tables: vec![table], notes: vec![] })
    }

    fn run(&self, request: RequestOwned, mut desk: Desk) -> Work<StepResult<FindingsOwned>> {
        Box::pin(async move {
            let own: TubesSettings = settings(&request.settings)?;
            let relation = Relation::of(&own);
            let bands = Bands::read(&request, &mut desk).await?;
            // whoever takes this step says that there are tubes
            let names = Names::of(&bands.of(PLACES), &[], None, true);
            let is_breathing = names.bands.iter().map(|band| band.line == Some(Line::Breathing));
            let places = bands.measures(PLACES, PLACE_ERRORS).into_iter().zip(is_breathing);
            let breathing: Vec<Option<Measure>> = places.map(|(place, is_one)| place.filter(|_| is_one)).collect();
            let told = breathing.iter().map(|place| place.map(|place| relation.told(place)));
            let (tubes, about): (Vec<_>, Vec<_>) = told.map(|told| told.map_or((None, None), |(tube, text)| (tube, Some(text)))).unzip();
            let [diameters, errors] = measures(&tubes);
            desk.give(0, vec![diameters, errors, texts(&about)?]).await;
            Ok(FindingsOwned { notes: notes(&relation, &breathing), ..FindingsOwned::default() })
        })
    }
}

fn notes(relation: &Relation, breathing: &[Option<Measure>]) -> Vec<NoteOwned> {
    let Some(first) = breathing.iter().flatten().next() else {
        return vec![note(
            NoteLevel::Doubtful,
            "No band is from 83 to 373 1/cm, where nanotubes breathe, so there is no diameter.",
        )];
    };
    let mut notes = vec![note(
        NoteLevel::Told,
        format!(
            "The place of an RBM is {} for a diameter d in nm, found for {} of {} to {} nm ({}).",
            relation.formula(),
            relation.tubes,
            relation.range[0],
            relation.range[1],
            relation.source
        ),
    )];
    let all: Vec<f64> = PUBLISHED.iter().filter_map(|other| other.holds(*first)).map(|tube| tube.value).collect();
    let least = all.iter().copied().fold(f64::INFINITY, f64::min);
    let most = all.iter().copied().fold(0.0, f64::max);
    if all.len() > 1 {
        let place = with_error(Measure { error: None, ..*first }, SHIFT, 1);
        notes.push(note(
            NoteLevel::Doubtful,
            format!(
                "For the band at {place} the published relations give {} to {} nm, by the surroundings of the tube. This matters more \
                 than the error of a diameter.",
                number(least, 3),
                number(most, 3)
            ),
        ));
    }
    notes
}

#[cfg(test)]
mod tests {
    use super::{BUNDLES, FREE, IN_SURFACTANT, ON_SILICON, PUBLISHED, Relation, SURROUNDED};
    use eventfull_step_module::tables::Measure;

    /// Where a tube of this diameter breathes.
    fn place(relation: &Relation, d: f64) -> f64 {
        relation.a / d * (1.0 + relation.c * d * d).sqrt() + relation.b
    }

    const fn at(value: f64) -> Measure {
        Measure { value, error: Some(1.0) }
    }

    #[test]
    fn a_diameter_comes_back_from_its_place() {
        for relation in &PUBLISHED {
            let d = f64::midpoint(relation.range[0], relation.range[1]);
            let found = relation.holds(at(place(relation, d))).expect("it holds there");
            assert!((found.value - d).abs() < 1e-9, "{relation:?}");
        }
    }

    /// Values worked out by hand: 248/1.55, 227/1.25, 234/1.5 + 10 and 223.5/1 + 12.5.
    #[test]
    fn the_constants_are_those_of_the_publications() {
        let near = |relation: &Relation, place: f64, d: f64| {
            assert!((relation.holds(at(place)).expect("it holds").value - d).abs() < 1e-9, "{relation:?}");
        };
        near(&ON_SILICON, 160.0, 1.55);
        near(&FREE, 181.6, 1.25);
        near(&BUNDLES, 166.0, 1.5);
        near(&IN_SURFACTANT, 236.0, 1.0);
    }

    /// The error is the slope of the relation: a small step in the place moves the diameter as much.
    #[test]
    fn the_error_is_the_slope_of_the_relation() {
        for relation in &PUBLISHED {
            let middle = place(relation, f64::midpoint(relation.range[0], relation.range[1]));
            let d = |place: f64| relation.diameter(at(place)).expect("a tube").value;
            let slope = (d(middle - 1e-3) - d(middle + 1e-3)) / 2e-3;
            let error = relation.diameter(at(middle)).and_then(|tube| tube.error).expect("an error");
            assert!((error - slope).abs() < 1e-6, "{relation:?}: {error} and {slope}");
        }
    }

    #[test]
    fn outside_its_range_a_relation_gives_no_number() {
        let (tube, text) = SURROUNDED.told(at(300.0));
        assert_eq!(tube, None);
        assert!(text.contains("thinner than the 1.2 to 3 nm"), "{text}");
        assert!(BUNDLES.told(at(120.0)).1.contains("thicker"));
        assert_eq!(SURROUNDED.told(at(50.0)).0, None, "the surroundings alone put a tube higher");
        assert!(SURROUNDED.told(at(180.0)).0.is_some());
    }
}
