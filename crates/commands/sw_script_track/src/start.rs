//! `scripts.start`: the script this PC plays on the start page without a click (SCR-13).
//!
//! It is a setting of the PC, kept by the app behind [StartKeeper]: no project has a part in it, so nothing that came with
//! a project file runs by itself.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use sw_api_types::SessionId;
use sw_script::check;
use sw_script::{Checked, Language, Table, unasked};
use sw_script_api::{FINDINGS_MAX, FindingOwned, SCRIPT_TEXT_MAX, ScriptUse, ScriptsError, StartChoiceOwned, StartPageOwned};
use sw_scripts::{NO_LANGUAGE, ScriptHost, checked_text};
use sw_session_host::calls::{connection, invalid};
use sw_session_host::host::blocking;
use sw_session_host::lock::locked;
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::MaxLen;

/// The name of the work that reads and writes the setting.
const KEEP_TASK: &str = "sw-start-page-kept";

/// Keeps which start page this PC plays, and the person's own text. The app gives one ([StartDesk::use_keeper]).
pub trait StartKeeper: Send + Sync {
    /// What is kept.
    ///
    /// # Errors
    ///
    /// The text cannot be read.
    fn page(&self) -> Result<StartPageOwned, Error>;

    /// Plays `page` from now on. The person's own text stays kept while another page plays.
    ///
    /// # Errors
    ///
    /// The text or the setting cannot be written: what was kept stays.
    fn keep(&self, page: StartChoiceOwned) -> Result<(), Error>;
}

/// A text to play on the stage of the start page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tried {
    /// Which try it is: each has a number of its own.
    pub number: u32,
    /// The text.
    pub text: String,
}

/// Between the commands and the window that shows the start page.
#[derive(Default)]
pub struct StartDesk {
    keeper: Mutex<Option<Arc<dyn StartKeeper>>>,
    tried: Mutex<Option<Tried>>,
    /// How many stages opened.
    stages: AtomicU32,
}

impl StartDesk {
    /// Keeps the start page in `keeper` from now on.
    pub fn use_keeper(&self, keeper: Arc<dyn StartKeeper>) {
        *locked(&self.keeper) = Some(keeper);
    }

    /// The text tried last; the window plays it once, by its number. `None` before the first.
    #[must_use]
    pub fn tried(&self) -> Option<Tried> {
        locked(&self.tried).clone()
    }

    /// The number of the session of another stage: counted down from the last one, so that it is none of the person's.
    pub fn next_stage(&self) -> SessionId {
        SessionId(u32::MAX - self.stages.fetch_add(1, Ordering::Relaxed))
    }

    fn try_out(&self, text: String) {
        let mut tried = locked(&self.tried);
        let number = tried.as_ref().map_or(1, |last| last.number.wrapping_add(1));
        *tried = Some(Tried { number, text });
    }

    fn keeper(&self) -> Result<Arc<dyn StartKeeper>, Error> {
        let keeper = locked(&self.keeper).clone();
        keeper.ok_or_else(|| Error::unavailable("this app has no settings of its own: it keeps no start page"))
    }
}

/// What the start page needs of the app that serves it.
pub trait StartHost: ScriptHost {
    /// Its desk.
    fn start_desk(&self) -> &StartDesk;
}

/// What stands against `text` as a start page, with the commands of `table`: what the check of any script finds, and each
/// command a start page may not call.
///
/// This helps the author, and keeps a page from being started in vain. What holds is [unasked::check], at each call.
///
/// # Errors
///
/// The check cannot run.
pub async fn checked_page<H: ScriptHost>(
    host: &H,
    language: &Arc<dyn Language>,
    text: String,
    table: Table,
) -> Result<(Table, Checked), Error> {
    let (table, mut checked) = checked_text(host, language, (text, ScriptUse::Program), table).await?;
    let refused = unasked::findings(&checked, &table);
    checked.findings.extend(refused);
    Ok((table, checked))
}

/// The `scripts.start` commands, as the app `H` serves them.
pub struct StartArea<'a, H> {
    host: &'a Arc<H>,
}

impl<'a, H: StartHost> StartArea<'a, H> {
    /// The area of `host`.
    pub fn new(host: &'a Arc<H>) -> Self {
        Self { host }
    }

    async fn checked(&self, cx: &CallContext, text: String) -> Result<Checked, Error> {
        let language = self.host.scripting().language().ok_or_else(|| Error::unavailable(NO_LANGUAGE))?;
        let table = self.host.api(connection(cx)).table().await?;
        checked_page(&**self.host, &language, text, table).await.map(|(_, checked)| checked)
    }

    /// Refuses `text` when an error stands against it.
    async fn passes(&self, cx: &CallContext, text: &str) -> Result<(), CallError<ScriptsError>> {
        let checked = self.checked(cx, text.to_owned()).await?;
        match check::first_error(&checked) {
            Some(error) => Err(CallError::Api(ScriptsError::Faulty { at: error.at })),
            None => Ok(()),
        }
    }
}

impl<H: StartHost> sw_script_api::Start for StartArea<'_, H> {
    async fn get(&self, _cx: &CallContext) -> Result<StartPageOwned, CallError<ScriptsError>> {
        let keeper = self.host.start_desk().keeper()?;
        Ok(blocking(&**self.host.tasks(), KEEP_TASK, move || keeper.page()).await??)
    }

    async fn check(
        &self,
        cx: &CallContext,
        text: MaxLen<String, SCRIPT_TEXT_MAX>,
    ) -> Result<MaxLen<Vec<FindingOwned>, FINDINGS_MAX>, CallError<ScriptsError>> {
        Ok(check::told(&self.checked(cx, text.to_string()).await?))
    }

    async fn try_out(&self, cx: &CallContext, text: MaxLen<String, SCRIPT_TEXT_MAX>) -> Result<(), CallError<ScriptsError>> {
        self.passes(cx, text.as_str()).await?;
        self.host.start_desk().try_out(text.to_string());
        Ok(())
    }

    async fn set(&self, cx: &CallContext, page: StartChoiceOwned) -> Result<(), CallError<ScriptsError>> {
        let keeper = self.host.start_desk().keeper()?;
        match &page {
            StartChoiceOwned::Own(text) => self.passes(cx, text.as_str()).await?,
            StartChoiceOwned::Shipped | StartChoiceOwned::Plain => {}
            StartChoiceOwned::Unknown(_) => return Err(invalid(0, "this version does not know this start page")),
        }
        Ok(blocking(&**self.host.tasks(), KEEP_TASK, move || keeper.keep(page)).await??)
    }
}
