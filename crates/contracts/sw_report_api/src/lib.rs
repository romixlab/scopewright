//! Report commands: a bug report about the app, filled in for the person and sent by the person alone (PLAT-80).
//!
//! [ReportsApi] is the `reports` area of the command API root (`sw_api`). [ReportsApi::draft] opens the window with a
//! report filled in; the app adds its versions and its last log lines, with the home folder, the user and the host
//! replaced. The window shows every part whole, with a switch for each. What leaves, and which way, is the person's
//! own click: a call of any other actor to switch a part, save, open an issue or send is refused whatever the policy
//! says.
#![cfg_attr(not(feature = "std"), no_std)]

use sw_api_types::AreaId;
use ww_api::prelude::*;

/// Longest title of a report, in bytes.
pub const REPORT_TITLE_MAX: usize = 200;
/// Longest text of one field of a report, in bytes.
pub const REPORT_TEXT_MAX: usize = 4096;
/// Most areas a report shows.
pub const REPORT_AREAS_MAX: usize = 4;
/// Longest name of a part, in bytes.
pub const REPORT_PART_MAX: usize = 64;
/// Longest path of a report's file, in bytes.
pub const REPORT_PATH_MAX: usize = 1024;
/// Longest receipt of a report sent, in bytes.
pub const REPORT_RECEIPT_MAX: usize = 32;

/// Commands on bug reports about the app.
#[ww_trait(local = "Reports")]
pub trait ReportsApi {
    /// Opens the report window with a report filled in, for the person to read, change, send or close. Nothing leaves by
    /// it. While the caller's last draft is open it changes that one instead, but no field the person edited.
    #[effect(edit)]
    fn draft(report: ReportDraft<'i>) -> Result<DraftId, ReportError>;

    /// What became of a draft of the caller: open, saved, sent or closed, and nothing else of what the person did.
    #[effect(read)]
    fn outcome(draft: DraftId) -> Result<DraftOutcome, ReportError>;

    /// Switches a part of the open report on or off, by its name. Persons alone may call it.
    #[effect(edit)]
    fn set(part: MaxLen<&'i str, REPORT_PART_MAX>, on: bool) -> Result<(), ReportError>;

    /// Writes the parts switched on to the new file `path`. Persons alone may call it.
    #[effect(persist)]
    fn save(path: MaxLen<&'i str, REPORT_PATH_MAX>) -> Result<(), ReportError>;

    /// Opens a new public issue in the browser with the title, the text and the versions filled in, nothing else.
    /// Persons alone may call it.
    #[effect(outbound)]
    fn issue() -> Result<(), ReportError>;

    /// Sends the parts switched on to the developers' private inbox; the receipt. Persons alone may call it.
    #[effect(outbound)]
    fn send() -> Result<MaxLen<&'i str, REPORT_RECEIPT_MAX>, ReportError>;

    /// Shows a saved report, read only. Persons alone may call it.
    #[effect(read)]
    fn open(path: MaxLen<&'i str, REPORT_PATH_MAX>) -> Result<(), ReportError>;
}

/// A draft, as the app numbers them from 1.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash))]
pub struct DraftId(pub u32);

/// What an actor fills in. The window marks each field with who wrote it.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct ReportDraft<'i> {
    /// What is wrong, in one line.
    pub title: MaxLen<&'i str, REPORT_TITLE_MAX>,
    /// What was done, step by step.
    pub done: MaxLen<&'i str, REPORT_TEXT_MAX>,
    /// What was expected of the app.
    pub expected: MaxLen<&'i str, REPORT_TEXT_MAX>,
    /// What the app did instead.
    pub seen: MaxLen<&'i str, REPORT_TEXT_MAX>,
    /// A likely cause; the window heads it as a guess. Empty for none.
    pub guess: MaxLen<&'i str, REPORT_TEXT_MAX>,
    /// The areas whose pictures and context it shows, of those given to the caller.
    pub areas: MaxLen<RefVec<'i, AreaId>, REPORT_AREAS_MAX>,
}

/// What became of a draft.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum DraftOutcome {
    /// The person has it before them.
    Open,
    /// The person sent it, as an issue or privately.
    Sent,
    /// The person saved it as a file.
    Saved,
    /// The person closed it.
    Closed,
}

/// Why a report has no receipt. It stays in the window in each case.
#[derive_shrink_wrap(
    borrowed,
    owned(feature = "std"),
    derive(Debug, Clone, Copy, PartialEq, Eq),
    ww_repr = unib32,
    display
)]
pub enum SendError {
    /// No connection to the inbox, so nothing was sent. Send it again later, or save it as a file.
    Offline,
    /// The inbox did not answer in time, or the connection broke. The report may have arrived. Send it again, or save it
    /// as a file.
    #[display(
        "The inbox did not answer in time, or the connection broke. The report may have arrived. Send it again, or save it as a file."
    )]
    Unanswered,
    /// The inbox is busy or not running. The report may have arrived all the same. Send it again later, or save it as
    /// a file.
    #[display("The inbox is busy or not running. The report may have arrived all the same. Send it again later, or save it as a file.")]
    Unavailable,
    /// The inbox takes no more reports now. Send it again later, or save it as a file.
    Full,
    /// The report is too large for the inbox. Switch a part off, or save it as a file.
    TooLarge,
    /// The inbox does not take the report. Save it as a file.
    Refused,
    /// The inbox took the report without a receipt, so nobody knows whether it was kept. Save it as a file.
    NoReceipt,
    /// This PC had no thread to send it with, so nothing was sent. Send it again, or save it as a file.
    NotStarted,
}

/// Why a command on a report failed.
#[derive_shrink_wrap(
    borrowed,
    owned(feature = "std"),
    derive(Debug, Clone, Copy, PartialEq, Eq),
    ww_repr = unib32,
    display
)]
pub enum ReportError {
    /// The caller has no draft of that number.
    UnknownDraft,
    /// Another report is open: the person closes it first.
    Busy,
    /// No area kept has that number, or it was not given to the caller; `areas.list` lists them.
    UnknownArea,
    /// No report is open.
    NoneOpen,
    /// The open report has no part of that name.
    UnknownPart,
    /// The inbox for private reports is not running.
    NoInbox,
    /// The browser did not open.
    NoBrowser,
    /// The file was not written: it is there already, or the disk refused it.
    NotWritten,
    /// The file is no report this version reads.
    NotAReport,
    /// Not yet: a picture is not drawn, the report changed just now or is on its way, or an agent changed its draft less
    /// than 10 s ago.
    #[display(
        "Not yet: a picture is not drawn, the report changed just now or is on its way, or an agent changed its draft less than 10 s ago."
    )]
    NotNow,
    /// {why}
    NotSent {
        /// Why.
        why: SendError,
    },
    /// The open report was sent already. Close it and open a new one to send more.
    SentAlready,
}
ww_api::api_error!(ReportError);

/// `Reports`, the area as an async trait that `sw_commands` implements.
#[cfg(feature = "local")]
mod local {
    wire_weaver::ww_codegen!(crate::ReportsApi, local_trait = "Reports");
}
#[cfg(feature = "local")]
pub use local::{Reports, ReportsDyn};
