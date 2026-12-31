//! The contracts whose modules Scopewright uses, and what a program says it does for each.

use crate::takes::takes;
use eventfull_call_api::Calls;
use eventfull_module_api::{Contract, ServedOwned, Shape, ShapeOwned};
use eventfull_module_host::GroupModel;
use eventfull_pipeline_api::{PipelineInfoOwned, Pipelines, PipelinesOwned};
use eventfull_reader_api::{ReaderInfoOwned, Readers, ReadersOwned};
use eventfull_step_api::{StepInfoOwned, Steps, StepsOwned};
use shrink_wrap::{DeserializeShrinkWrap as _, DeserializeShrinkWrapOwned, SerializeShrinkWrapOwned as _};

/// What a module does for Scopewright: the contract it serves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Work {
    /// It writes export formats.
    Export,
    /// It reads the files of other programs.
    Read,
    /// It works on tables, step by step.
    Step,
    /// It makes tracks of tracks: a decoder, an analysis.
    Pipeline,
    /// It does what its own menu entries say (DATA-26).
    Call,
}

impl Work {
    /// All of them, as they are listed.
    pub const ALL: [Self; 5] = [Self::Export, Self::Read, Self::Step, Self::Pipeline, Self::Call];

    /// Those that the module of `shape` serves. A contract this version does not know is not among them.
    pub fn of(shape: &ShapeOwned) -> Vec<Self> {
        let serves = |work: &Self| shape.serves.iter().any(|served| served.contract.crate_id == work.contract().id);
        Self::ALL.into_iter().filter(serves).collect()
    }

    /// How a host treats its modules.
    pub(crate) const fn contract(self) -> &'static Contract {
        match self {
            Self::Export => &eventfull_export_host::api::CONTRACT,
            Self::Read => &eventfull_reader_api::CONTRACT,
            Self::Step => &eventfull_step_api::CONTRACT,
            Self::Pipeline => &eventfull_pipeline_api::CONTRACT,
            Self::Call => &eventfull_call_api::CONTRACT,
        }
    }
}

/// What a program offers for one work, read from its shape.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Offers {
    /// Formats: the exports' side reads them.
    Formats,
    Readers(Vec<ReaderInfoOwned>),
    Steps(Vec<StepInfoOwned>),
    Pipelines(Vec<PipelineInfoOwned>),
    /// Calls: its menu entries name them, and the shape has all there is to know of them.
    Calls,
}

impl Offers {
    /// What the module of `shape` offers for `work`, checked as the contract says, or why it can't be used for it.
    pub(crate) fn read(work: Work, shape: &ShapeOwned) -> Result<Self, String> {
        if work == Work::Export {
            return Ok(Self::Formats);
        }
        let contract = work.contract();
        contract.check(shape).map_err(|e| e.to_string())?;
        let is_served = |served: &&ServedOwned| served.contract.crate_id == contract.id;
        let served = shape.serves.iter().find(is_served).ok_or("it does not serve them")?;
        let offers = Self::served(work, shape, served)?;
        for group in &shape.groups {
            GroupModel::read(group).map_err(|e| format!("the settings of {} are not read: {e}", group.id))?;
        }
        Ok(offers)
    }

    /// What each pipeline takes and gives; nothing for other work.
    pub(crate) fn takes(&self) -> Vec<String> {
        match self {
            Self::Pipelines(pipelines) => pipelines.iter().map(takes).collect(),
            Self::Formats | Self::Readers(_) | Self::Steps(_) | Self::Calls => Vec::new(),
        }
    }

    /// What `served`, the part of `shape` about the contract of `work`, lists for it, checked as the contract does.
    fn served(work: Work, shape: &ShapeOwned, served: &ServedOwned) -> Result<Self, String> {
        // read as the contract checks it, then taken whole
        let bytes = shape.to_ww_bytes_owned().map_err(unread)?;
        checked(work, &Shape::from_ww_bytes(&bytes).map_err(unread)?)?;
        Self::listed(work, served)
    }

    /// What `served` lists for `work`, taken whole.
    fn listed(work: Work, served: &ServedOwned) -> Result<Self, String> {
        Ok(match work {
            Work::Export => Self::Formats,
            Work::Read => Self::Readers(said::<ReadersOwned>(served)?.readers),
            Work::Step => Self::Steps(said::<StepsOwned>(served)?.steps),
            Work::Pipeline => Self::Pipelines(said::<PipelinesOwned>(served)?.pipelines),
            Work::Call => Self::Calls,
        })
    }
}

/// Checks what `shape` lists for `work` as its contract does.
fn checked(work: Work, shape: &Shape<'_>) -> Result<(), String> {
    match work {
        Work::Export => Ok(()),
        Work::Read => Readers::of(shape).map(drop).map_err(|e| format!("its readers are not read: {e}")),
        Work::Step => Steps::of(shape).map(drop).map_err(|e| format!("its steps are not read: {e}")),
        Work::Pipeline => Pipelines::of(shape).map(drop).map_err(|e| format!("its pipelines are not read: {e}")),
        Work::Call => Calls::of(shape).map(drop).map_err(|e| format!("its calls are not read: {e}")),
    }
}

/// What `served` says about its contract.
fn said<T: DeserializeShrinkWrapOwned>(served: &ServedOwned) -> Result<T, String> {
    T::from_ww_bytes_owned(&served.about).map_err(unread)
}

/// Why a module's shape is of no use.
fn unread(error: shrink_wrap::Error) -> String {
    format!("what it says about itself is not read: {error:?}")
}
