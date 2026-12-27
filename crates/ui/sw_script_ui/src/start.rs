//! A script as a start page (SCR-13): the row that plays it on the stage and makes it the start page of this PC, and the
//! check of what it may not call there, made again as the person types.

use crate::view::ScriptView;
use egui::Ui;
use std::collections::HashSet;
use sw_across::Across;
use sw_api::Caller;
use sw_api_types::SessionId;
use sw_layouts_api::WidgetPlace;
use sw_panels::{Api, Failed};
use sw_script_api::{FindingOwned, SCRIPT_TEXT_MAX, ScriptId, Scripts as _, ScriptsError, Severity, Start as _, StartChoiceOwned};
use ve_basics::calls::im_promise::{Promise, Spec};
use ve_theme::{ActionButton, Tone, UiExt as _};
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;

/// The kind of the tile that plays what was tried last.
pub const STAGE: &str = "start-page";
/// The button that plays the text on the stage.
pub const TRY: &str = "Try";
/// The button that makes the text the start page.
pub const USE: &str = "Use as my start page";

const TRY_HELP: &str =
    "Plays the text shown in the Start page tile, on a session of its own that is never saved. The start page itself stays as it is.";
const USE_HELP: &str =
    "Copies the text shown to this PC: it plays by itself on the start page from now on. The project keeps no tie to the copy.";

/// The scripts a person writes start pages in, by their sessions.
#[derive(Default)]
struct Designed(HashSet<(SessionId, ScriptId)>);

/// Has the tile of `script` show the row of a start page.
pub fn design(ctx: &egui::Context, session: SessionId, script: ScriptId) {
    Across::of(ctx).change(|Designed(all)| all.insert((session, script)));
}

/// Whether [design] named `script` since the last call.
pub(crate) fn take_designed(ctx: &egui::Context, session: SessionId, script: ScriptId) -> bool {
    Across::of(ctx).show(ctx, |Designed(all)| all.remove(&(session, script)))
}

/// Plays `text` on the stage, whose tile opens unless there is one.
///
/// # Errors
///
/// Why it does not play, for the person.
pub async fn try_out(api: &Caller, text: String) -> Result<(), String> {
    let cx = api.cx();
    api.scripts().start().try_out(&cx, bounded(text)?).await.map_err(|error| words(&error))?;
    let open = api.layouts().widgets(&cx).await.map_err(|error| error.to_string())?;
    if open.iter().any(|widget| widget.kind.as_str() == STAGE) {
        return Ok(());
    }
    let kind = MaxLen::new(STAGE.to_owned()).map_err(|too_long| too_long.to_string())?;
    let opened = api.layouts().open_widget(&cx, kind, None, Some(WidgetPlace::Beside), None, None).await;
    opened.map(drop).map_err(|error| format!("The Start page tile did not open: {error}"))
}

/// `text` as the commands take it.
fn bounded(text: String) -> Result<MaxLen<String, SCRIPT_TEXT_MAX>, String> {
    MaxLen::new(text).map_err(|too_long| too_long.to_string())
}

/// `error` in words, with the line it names.
fn words(error: &CallError<ScriptsError>) -> String {
    match error {
        CallError::Api(ScriptsError::Faulty { at: Some(at) }) => {
            format!("a start page may not do what line {} does: its message says why", at.line)
        }
        error => error.to_string(),
    }
}

/// What a click on the row does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Did {
    Tried,
    Used,
}

/// What a check found in a text.
type Checked = Result<Vec<FindingOwned>, String>;

/// The row, and the check behind it.
#[derive(Default)]
pub(crate) struct AsStart {
    /// The text the last check read, and what it found.
    checked: Option<(String, Checked)>,
    /// The check under way, and the text it reads.
    checks: Option<(String, Promise<Checked, Failed>)>,
    does: Option<Promise<Result<Did, String>, Failed>>,
    /// What the last click came to.
    last: Option<Result<String, String>>,
}

impl AsStart {
    /// Draws the row over the text of `view`, and gives `view` what a start page may not do of it. `false` once the person
    /// is done with it.
    pub(crate) fn ui(&mut self, ui: &mut Ui, api: &Api, view: &mut ScriptView) -> bool {
        self.poll();
        self.check(api, view);
        let mut stays = true;
        let why = self.why_not(view.text());
        let busy = self.does.is_some().then_some("the last click is still being done");
        ui.horizontal_wrapped(|ui| {
            ui.muted_label("As a start page");
            let blocked = busy.map(str::to_owned).or_else(|| why.clone());
            if ui.add(ActionButton::new(TRY, TRY_HELP).primary().disabled_because(blocked.as_deref())).clicked() {
                let text = view.text().to_owned();
                self.does(api, "scripts.start.try_out", async move |api| try_out(&api, text).await.map(|()| Did::Tried));
            }
            if ui.add(ActionButton::new(USE, USE_HELP).disabled_because(blocked.as_deref())).clicked() {
                let text = view.text().to_owned();
                self.does(api, "scripts.start.set", async move |api| {
                    let page = StartChoiceOwned::Own(bounded(text)?);
                    let set = api.scripts().start().set(&api.cx(), page).await;
                    set.map(|()| Did::Used).map_err(|error| words(&error))
                });
            }
            let (tone, says) = self.says(view.text());
            ui.badge(
                says,
                tone,
                "What the check found that a start page may not do. A command that is refused is marked at its line.",
            );
            let help = "Shows the script as any other one. Nothing of it changes, and the start page stays.";
            stays = !ui.add(ActionButton::new("Leave it a script", help)).clicked();
        });
        sw_panels::outcome(ui, self.last.as_ref());
        let shown = self.checked.as_ref().filter(|_| stays);
        view.as_start(shown.and_then(|(text, found)| Some((text.as_str(), found.as_deref().ok()?))));
        stays
    }

    fn poll(&mut self) {
        if let Some(found) = self.checks.as_mut().and_then(|(_, check)| check.take()) {
            let text = self.checks.take().map(|(text, _)| text).unwrap_or_default();
            self.checked = Some((text, found.unwrap_or_else(|failed| Err(failed.to_string()))));
        }
        if let Some(did) = self.does.as_mut().and_then(Promise::take) {
            self.does = None;
            self.last = Some(match did {
                Ok(Ok(Did::Tried)) => Ok("It plays in the Start page tile".to_owned()),
                Ok(Ok(Did::Used)) => Ok("It is the start page of this PC now".to_owned()),
                Ok(Err(why)) => Err(why),
                Err(failed) => Err(failed.to_string()),
            });
        }
    }

    /// Checks the text of `view` when it is another one than the last; one check at a time, so typing starts no queue.
    fn check(&mut self, api: &Api, view: &ScriptView) {
        let is_known = self.checked.as_ref().is_some_and(|(text, _)| text == view.text());
        if is_known || self.checks.is_some() {
            return;
        }
        let text = view.text().to_owned();
        let asked = text.clone();
        let check = sw_panels::run(api, Spec::read("scripts.start.check"), move |api| {
            let text = asked.clone();
            sw_panels::answered(async move {
                let found = api.scripts().start().check(&api.cx(), bounded(text)?).await;
                found.map(MaxLen::into_inner).map_err(|error| error.to_string())
            })
        });
        self.checks = Some((text, check));
    }

    fn does<F>(&mut self, api: &Api, name: &'static str, act: impl FnOnce(Caller) -> F + Send + 'static)
    where
        F: Future<Output = Result<Did, String>> + Send + 'static,
    {
        self.last = None;
        self.does = Some(sw_panels::spawn(api, name, move |caller| sw_panels::answered(act(caller))));
    }

    /// Why `text` is no start page; `None` when it may be one.
    fn why_not(&self, text: &str) -> Option<String> {
        match self.checked.as_ref().filter(|(checked, _)| checked == text) {
            None => Some("the text is being checked".to_owned()),
            Some((_, Err(why))) => Some(format!("the text was not checked: {why}")),
            Some((_, Ok(found))) => first_error(found),
        }
    }

    fn says(&self, text: &str) -> (Tone, String) {
        match self.checked.as_ref().filter(|(checked, _)| checked == text) {
            None => (Tone::Neutral, "checks".to_owned()),
            Some((_, Err(_))) => (Tone::Crit, "not checked".to_owned()),
            Some((_, Ok(found))) => match found.iter().filter(|finding| finding.severity == Severity::Error).count() {
                0 => (Tone::Good, "may play by itself".to_owned()),
                1 => (Tone::Crit, "1 thing is refused".to_owned()),
                count => (Tone::Crit, format!("{count} things are refused")),
            },
        }
    }
}

/// The first error of `found`, with its line.
fn first_error(found: &[FindingOwned]) -> Option<String> {
    let error = &found.iter().find(|finding| finding.severity == Severity::Error)?.error;
    Some(
        error
            .at
            .map_or_else(|| error.message.to_string(), |at| format!("line {}: {}", at.line, error.message.as_str())),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_script_is_marked_as_a_start_page_once() {
        let ctx = egui::Context::default();
        let (session, script) = (SessionId(1), ScriptId(4));
        assert!(!take_designed(&ctx, session, script));
        design(&ctx, session, script);
        assert!(!take_designed(&ctx, SessionId(2), script), "another project has another script of this id");
        assert!(take_designed(&ctx, session, script));
        assert!(!take_designed(&ctx, session, script));
    }

    #[test]
    fn a_text_not_checked_yet_is_no_start_page() {
        let mut row = AsStart::default();
        assert_eq!(row.why_not("a").as_deref(), Some("the text is being checked"));
        row.checked = Some(("a".to_owned(), Ok(Vec::new())));
        assert_eq!(row.why_not("a"), None);
        assert!(row.why_not("ab").is_some(), "the check was of another text");
    }
}
