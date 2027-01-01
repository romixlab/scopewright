//! The one dialog before a call of a module: which module, by its id, what the call does, and the person's yes or no to it.
//!
//! It answers the question of the gate, so a yes serves the call that asked and no other.

use super::CALLING;
use egui::{Context, RichText};
use sw_api::Caller;
use sw_api::sw_actors_api::ApprovalFilter;
use sw_api::sw_api_types::{AnswerOwned, ApprovalId, ApprovalOwned, Effects};
use sw_data_api::StepRefOwned;
use sw_panels::{Api, Failed, notice, refusal_only, whole};
use ve_basics::calls::im_promise::Promise;
use ve_theme::{ActionButton, Dialog, DialogOutcome, Tokens};
use ww_api::prelude::MaxLen;

/// The title of the dialog.
pub const CALL_TITLE: &str = "Call this module?";
/// The button that calls it.
pub const CALL_IT: &str = "Call it";
/// The button that does not.
pub const DONT_CALL: &str = "Don't call";
/// The width of the dialog, in points: the id of a module stands on one line.
const WIDTH: f32 = 520.0;
/// Why a call was not made: the person said no.
const CANCELLED: &str = "cancelled in the question before the call";

/// What an effect does, for a person who does not know its name; the worst first.
const MEANINGS: [(Effects, &str); 2] = [
    (Effects::DESTRUCTIVE, "Something may be lost, and the app cannot bring it back."),
    (Effects::OUTBOUND, "Something may leave this PC."),
];

/// The question of one call.
#[derive(Default)]
pub(super) struct Questions {
    /// The read of the open questions.
    look: Option<Promise<Vec<ApprovalOwned>, Failed>>,
    open: Option<ApprovalOwned>,
    /// The one answered here: a read on its way may still have it.
    answered: Option<ApprovalId>,
    /// The answer on its way.
    giving: Option<Promise<(), Failed>>,
    is_refused: bool,
}

impl Questions {
    /// Whether the person said no.
    pub(super) const fn is_refused(&self) -> bool {
        self.is_refused
    }

    /// Takes the open question about a call of `entry`, read anew when that `is_due`.
    pub(super) fn poll(&mut self, ctx: &Context, (api, entry): (&Api, &StepRefOwned), is_due: bool) {
        if let Some(Err(why)) = taken(&mut self.giving) {
            // the question shows again if it is still open
            (self.answered, self.is_refused) = (None, false);
            notice::raise(ctx, "The answer was not given", why);
        }
        match taken(&mut self.look) {
            Some(Ok(open)) => {
                let is_new = |question: &ApprovalOwned| self.answered.is_none_or(|answered| question.id.0 > answered.0);
                self.open = open.into_iter().rev().find(|question| is_new(question) && is_about(question, entry));
            }
            Some(Err(why)) => notice::raise(ctx, "The question before a call was not read", why),
            None => {}
        }
        if is_due && self.look.is_none() && self.giving.is_none() {
            self.look = Some(sw_panels::spawn(api, "actors.approvals", open));
        }
    }

    /// Draws the question about a call of the entry and the module `names`; whether there is one.
    pub(super) fn ui(&mut self, ctx: &Context, (api, names): (&Api, &(String, String))) -> bool {
        let Some(question) = &self.open else { return false };
        if let Some(is_yes) = dialog(ctx, question, names) {
            let id = question.id;
            let answer = if is_yes { AnswerOwned::Once } else { no() };
            (self.open, self.answered, self.is_refused) = (None, Some(id), !is_yes);
            self.giving = Some(sw_panels::spawn(api, "actors.answer", move |api| give(api, id, answer)));
        }
        true
    }
}

/// The answer of `promise` once it came, with the failure in words.
fn taken<T: Send + 'static>(promise: &mut Option<Promise<T, Failed>>) -> Option<Result<T, String>> {
    let mut here = promise.take()?;
    if here.is_waiting() {
        *promise = Some(here);
        return None;
    }
    here.take().map(|answer| answer.map_err(|failure| failure.to_string()))
}

/// Whether `question` is about a call of `entry`.
fn is_about(question: &ApprovalOwned, entry: &StepRefOwned) -> bool {
    question.path.as_str() == CALLING && is_named(question.args.as_str(), entry)
}

/// Whether the arguments `args` of a call, as JSON, name `entry`.
fn is_named(args: &str, entry: &StepRefOwned) -> bool {
    let args = serde_json::from_str::<serde_json::Value>(args).ok();
    let named = args.as_ref().and_then(|args| args.get("new")?.get("entry"));
    named.is_some_and(|named| {
        let is = |field: &str, id: &str| named.get(field).and_then(serde_json::Value::as_str) == Some(id);
        is("module", entry.module.as_str()) && is("id", entry.id.as_str())
    })
}

/// The person's open questions, newest first.
async fn open(api: Caller) -> Result<Vec<ApprovalOwned>, Failed> {
    let (cx, actors) = (api.cx(), api.actors());
    let me = actors.me(&cx).await?;
    let filter = ApprovalFilter { actor: Some(me.id), pending: true };
    Ok(actors.approvals(&cx, filter).await?.into_inner())
}

/// Gives `answer` to the question `id`.
async fn give(api: Caller, id: ApprovalId, answer: AnswerOwned) -> Result<(), Failed> {
    api.actors().answer(&api.cx(), id, answer).await?;
    Ok(())
}

fn no() -> AnswerOwned {
    AnswerOwned::Refuse { why: MaxLen::new(CANCELLED.to_owned()).expect("a short reason") }
}

/// Draws the dialog about `question`, a call of the entry and the module `names`; the answer once there is one. Enter and Escape
/// call nothing.
fn dialog(ctx: &Context, question: &ApprovalOwned, (entry, module): &(String, String)) -> Option<bool> {
    let outcome = Dialog::new("sw_module_menus_call", CALL_TITLE).width(WIDTH).show(ctx, |ui, answers| {
        let space = Tokens::of_ui(ui).space;
        ui.label(RichText::new(format!("{entry}: {module}")).strong());
        ui.add_space(space.m);
        whole(ui, question, question.args.as_str());
        ui.add_space(space.m);
        for (_, meaning) in MEANINGS.iter().filter(|(effect, _)| question.effects.contains(*effect)) {
            ui.label(*meaning);
        }
        ui.label("The app only knows what the module says of itself. Call it if you trust the module.");
        answers.button(
            ActionButton::new(DONT_CALL, "Nothing is called. Enter and Escape do the same.").takes_enter(),
            false,
        );
        let call = ActionButton::new(CALL_IT, "Calls the module this once. The next time asks again.");
        answers.button(call.danger().disabled_because(refusal_only(question)), true);
    })?;
    Some(matches!(outcome, DialogOutcome::Answer(true)))
}

#[cfg(test)]
mod tests {
    use super::is_named;
    use sw_data_api::StepRefOwned;
    use ww_api::prelude::MaxLen;

    #[test]
    fn a_question_is_about_the_entry_and_the_module_it_names() {
        let short = |text: &str| MaxLen::new(text.to_owned()).expect("short");
        let entry = |module: &str| StepRefOwned { module: short(module), id: short("erase") };
        let args = r#"{"new":{"entry":{"module":"org.example.bench","id":"erase"},"on":"Nothing"}}"#;
        assert!(is_named(args, &entry("org.example.bench")));
        assert!(!is_named(args, &entry("org.example.other")));
        assert!(!is_named(&args[..40], &entry("org.example.bench")), "cut arguments name nothing");
    }
}
