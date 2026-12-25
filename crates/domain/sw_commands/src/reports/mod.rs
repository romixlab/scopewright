//! `reports`: bug reports about the app (PLAT-80), filled in by anyone and sent by the person alone.
//!
//! The app shows the window through the [ReportDesk] it gives [Commands]; without one, as in a headless session, there
//! is no report. The gate refuses every command but `draft` and `outcome` to all actors but a person, whatever the
//! policy says. An agent hears what became of its draft in one word, and nothing of what the person changed.

mod drafts;

pub(crate) use drafts::Drafts;

use crate::areas::AreaHold;
use crate::pictures::PictureArea;
use crate::process::Process;
use crate::{Commands, areas};
use std::sync::Arc;
use sw_report_api::{DraftId, DraftOutcome, REPORT_PART_MAX, REPORT_PATH_MAX, REPORT_RECEIPT_MAX, ReportDraftOwned, ReportError};
use sw_session_host::calls::connection;
use sw_session_host::lock::locked;
use wire_weaver::CallContext;
use wire_weaver::call::{BoxFuture, CallError, Error};
use ww_api::prelude::MaxLen;

/// What a command on a report answers.
type Reply<T> = Result<T, CallError<ReportError>>;

/// Why a session without an app shows no report.
const NO_APP: &str = "this session shows no window";

/// The app that shows the report window.
pub trait ReportDesk: Send + Sync {
    /// Does what is `asked` of the window at its next frame. An error of the app's own is a [ReportError].
    fn ask(&self, asked: ReportAsked) -> BoxFuture<'static, Result<ReportAnswer, ReportError>>;
}

/// What a command asks of the report window.
#[derive(Debug)]
pub enum ReportAsked {
    /// Opens a report filled in, or fills in the one of that number that is open.
    Fill(Box<ReportFilled>),
    /// Switches a part on or off.
    Set {
        /// The part's name.
        part: String,
        /// On or off.
        on: bool,
    },
    /// Writes the report to the new file of that path.
    Save(String),
    /// Opens a public issue in the browser.
    Issue,
    /// Sends the report to the private inbox.
    Send,
    /// Shows the saved report of that path.
    Open(String),
}

/// A report somebody filled in.
#[derive(Debug)]
pub struct ReportFilled {
    /// Its number, by which the app tells what became of it: [Commands::report_became].
    pub id: DraftId,
    /// Who filled it in.
    pub by: String,
    /// What it says.
    pub draft: ReportDraftOwned,
    /// The areas it shows, held as long as the report is open.
    pub areas: Vec<AreaHold>,
}

/// What the report window answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReportAnswer {
    /// It is done.
    Done,
    /// It was sent: the receipt.
    Sent(String),
}

impl Commands {
    /// Lets the `reports` commands show their window through `desk` (PLAT-80).
    pub fn use_report_desk(&self, desk: Arc<dyn ReportDesk>) {
        *locked(&self.process.report_desk) = Some(desk);
    }

    /// Keeps what became of the draft `id`, for the one who filled it in.
    pub fn report_became(&self, id: DraftId, outcome: DraftOutcome) {
        locked(&self.process.drafts).became(id, outcome);
    }
}

/// The `reports` area, as [Commands] serves it.
pub struct ReportsArea<'a> {
    process: &'a Arc<Process>,
}

impl<'a> ReportsArea<'a> {
    pub(crate) fn new(process: &'a Arc<Process>) -> Self {
        Self { process }
    }

    async fn ask(&self, asked: ReportAsked) -> Reply<ReportAnswer> {
        let desk = locked(&self.process.report_desk).clone().ok_or_else(|| Error::unavailable(NO_APP))?;
        desk.ask(asked).await.map_err(CallError::Api)
    }

    /// Holds on the areas of `draft`, each of which the caller may see.
    fn areas(&self, cx: &CallContext, draft: &ReportDraftOwned) -> Reply<Vec<AreaHold>> {
        let pictures = PictureArea::new(self.process);
        let hold = |id| match pictures.about(cx, id)? {
            Some(_) => areas::AreaHold::on(&self.process.areas, id).ok_or(CallError::Api(ReportError::UnknownArea)),
            None => Err(CallError::Api(ReportError::UnknownArea)),
        };
        draft.areas.iter().map(|&id| hold(id)).collect()
    }
}

impl sw_report_api::Reports for ReportsArea<'_> {
    async fn draft(&self, cx: &CallContext, report: ReportDraftOwned) -> Reply<DraftId> {
        let areas = self.areas(cx, &report)?;
        let owner = connection(cx);
        let me = self.process.actors.me(owner).map_err(|e| Error::denied(e.to_string()))?;
        // before the window has it: the person may close it at once
        let (id, is_new) = locked(&self.process.drafts).open(owner);
        let filled = ReportFilled { id, by: me.name.to_string(), draft: report, areas };
        let shown = self.ask(ReportAsked::Fill(Box::new(filled))).await;
        if shown.is_err() && is_new {
            locked(&self.process.drafts).forget(id);
        }
        shown.map(|_| id)
    }

    async fn outcome(&self, cx: &CallContext, draft: DraftId) -> Reply<DraftOutcome> {
        let known = locked(&self.process.drafts).outcome(draft, connection(cx));
        known.ok_or(CallError::Api(ReportError::UnknownDraft))
    }

    async fn set(&self, _cx: &CallContext, part: MaxLen<String, REPORT_PART_MAX>, on: bool) -> Reply<()> {
        self.ask(ReportAsked::Set { part: part.into_inner(), on }).await.map(|_| ())
    }

    async fn save(&self, _cx: &CallContext, path: MaxLen<String, REPORT_PATH_MAX>) -> Reply<()> {
        self.ask(ReportAsked::Save(path.into_inner())).await.map(|_| ())
    }

    async fn issue(&self, _cx: &CallContext) -> Reply<()> {
        self.ask(ReportAsked::Issue).await.map(|_| ())
    }

    async fn send(&self, _cx: &CallContext) -> Reply<MaxLen<String, REPORT_RECEIPT_MAX>> {
        match self.ask(ReportAsked::Send).await? {
            ReportAnswer::Sent(receipt) => {
                Ok(MaxLen::new(receipt).map_err(|_| Error::unavailable("the receipt is longer than one can be"))?)
            }
            ReportAnswer::Done => Err(Error::unavailable("the window gave no receipt").into()),
        }
    }

    async fn open(&self, _cx: &CallContext, path: MaxLen<String, REPORT_PATH_MAX>) -> Reply<()> {
        self.ask(ReportAsked::Open(path.into_inner())).await.map(|_| ())
    }
}
