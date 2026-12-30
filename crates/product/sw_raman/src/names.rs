//! The step that names the bands of a spectrum.

use crate::input::{Bands, info, optional, places, shifts, text};
use crate::laser::{Laser, LaserSettings};
use crate::lines::{Named, Names as Found};
use crate::words::{note, texts};
use eventfull_step_module::api::{FindingsOwned, OutputOwned, PlanOwned, RequestOwned, RoleNeeded, Rows, StepInfoOwned};
use eventfull_step_module::tables::{NoteLevel, NoteOwned, Role};
use eventfull_step_module::{Desk, Group, Result as StepResult, Step, Work, settings};
use shrink_wrap::prelude::*;

/// The needs of the step, by their places.
const PLACES: u16 = 0;
const HEIGHTS: u16 = 1;

/// Settings of the names.
#[derive_shrink_wrap(owned, derive(Debug, Clone, Copy, PartialEq, Eq, Default))]
pub struct NamesSettings {
    /// The sample is known to hold nanotubes. A band between 83 and 373 1/cm is then an RBM, a radial breathing mode, also where
    /// the table has no G band. Off: only a table with a G band has one.
    pub nanotubes: bool,
}

impl Group for NamesSettings {
    const ID: &'static str = "tech.vhrd.scopewright-raman.names";
    const LABEL: &'static str = "Sample";
    const MODEL: &'static [u8] = ww_api::type_bundle!(crate::names::NamesSettings);
}

/// The step.
pub(crate) struct Names;

impl Step for Names {
    fn info(&self) -> StepInfoOwned {
        info(
            "names",
            "Name the bands",
            "Names the bands of carbon and silicon by their places, each with why and what else it can be. A band it does not know \
             has no name. It misleads for any other material: a band at the place of D is called D there too.",
            &[LaserSettings::ID, NamesSettings::ID],
            vec![places(), optional("Height", RoleNeeded::Measured)],
        )
    }

    fn check(&self, request: &RequestOwned) -> StepResult<PlanOwned> {
        shifts(request)?;
        Laser::of(request)?;
        let _: NamesSettings = settings(&request.settings)?;
        let table = OutputOwned {
            name: "Names".into(),
            rows: Rows::Of { table: 0 },
            columns: vec![
                text("Name", Role::Label),
                text("Why this name", Role::Measured),
                text("What else it can be", Role::Measured),
            ],
            conditions: vec![],
        };
        Ok(PlanOwned { tables: vec![table], notes: vec![] })
    }

    fn run(&self, request: RequestOwned, mut desk: Desk) -> Work<StepResult<FindingsOwned>> {
        Box::pin(async move {
            let laser = Laser::of(&request)?;
            let own: NamesSettings = settings(&request.settings)?;
            let bands = Bands::read(&request, &mut desk).await?;
            let found = Found::of(&bands.of(PLACES), &bands.of(HEIGHTS), laser.wavelength, own.nanotubes);
            let column = |part: fn(&Named) -> Option<String>| texts(&found.bands.iter().map(part).collect::<Vec<_>>());
            let cells = vec![
                column(|band| band.line.map(|line| line.name().to_owned()))?,
                column(|band| band.why.clone())?,
                column(|band| band.also.clone())?,
            ];
            desk.give(0, cells).await;
            Ok(FindingsOwned { notes: notes(laser, &found), ..FindingsOwned::default() })
        })
    }
}

fn notes(laser: Laser, found: &Found) -> Vec<NoteOwned> {
    let Laser { wavelength, mut notes } = laser;
    let named = found.bands.iter().filter(|band| band.line.is_some()).count();
    notes.push(note(
        NoteLevel::Told,
        format!(
            "{named} of {} bands have a name. The names hold for sp2 carbon and silicon only, and go by the place of a band; of several \
             at G the highest is G.",
            found.bands.len()
        ),
    ));
    if wavelength.is_none() {
        notes.push(note(
            NoteLevel::Doubtful,
            "The laser is not known. D and 2D move with it, so they are looked for wherever a laser of 458 to 785 nm can put them.",
        ));
    }
    if !found.unknown.is_empty() {
        let lines = found.unknown.join(", ");
        notes.push(note(
            NoteLevel::Doubtful,
            format!("Not looked for, as their places are not known for this laser: {lines}."),
        ));
    }
    notes
}
