//! The app that shows the report window (PLAT-80): see [crate::reports].

use sw_areas::AreaHold;
use sw_report_api::{DraftId, ReportDraftOwned, ReportError};
use wire_weaver::call::BoxFuture;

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
    /// Its number, by which the app tells what became of it: [Commands::report_became](crate::Commands::report_became).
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
