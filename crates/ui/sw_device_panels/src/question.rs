//! The question before a dangerous call of a device's panel (DEV-34). The panel calls on a caller of its own that asks:
//! a call the policy asks the person about waits, and the panel shows the question at its foot. Cancel is the default,
//! under Enter and Escape. The device view asks the same way under its rows (DEV-27), and a panel that calls its device or
//! the hub by itself as [OwnQuestions](crate::OwnQuestions) does.

use crate::firmware::UPDATE;
use egui::style::ScrollAnimation;
use egui::{Frame, Key, RichText, Ui};
use std::collections::BTreeMap;
use sw_api::Caller;
use sw_api::sw_actors_api::ApprovalFilter;
use sw_api::sw_api_types::{AnswerOwned, ApprovalId, ApprovalOwned, Effects};
use sw_commands::Commands;
use sw_panels::{Api, Asking, Failed, Home, LaneHost, LaneLooks, api, commands, refusal_only, whole};
use ve_basics::calls::im_promise::Runtime;
use ve_device::{PanelButton, State};
use ve_theme::{Tone, UiExt as _};
use ww_api::prelude::MaxLen;

/// What a panel does not ask about: its controls say what they set, and can be moved back. A call that also loses
/// data, restarts the device or cannot be undone still asks.
const UNASKED: Effects = Effects::PERSIST;

/// Why a call was not sent: the person said no.
const CANCELLED: &str = "cancelled in the panel";

/// Why a call was not sent: its device went away while the question was open.
const LEFT: &str = "the device left before the answer";

/// What an effect that asks does, for a person who does not know its name.
const MEANINGS: [(Effects, &str); 5] = [
    (Effects::PERMANENT, "This can never be undone."),
    (
        Effects::UNPROTECT,
        "The device protects itself less: an output may stay on with no program in charge.",
    ),
    (Effects::DESTRUCTIVE, "Data on the device is lost."),
    (Effects::RESET, "The device restarts or drops its link."),
    (Effects::PERSIST, "The device keeps it, also without power."),
];

/// The area of the commands that bind, connect and move the devices.
const HUB: &str = "hub.";

/// What a command of the hub asks about: it asks only where another project records the device, or where a rule of the
/// person's own says so.
const TAKES: &str = "Another project may record a device that this takes: its recording loses it.";

/// Which questions a panel draws: those about what it calls.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct About<'a> {
    /// The role of its device; `None` for a panel that lists all of them.
    role: Option<&'a str>,
    /// It calls commands of the hub too.
    hub: bool,
}

impl<'a> About<'a> {
    /// Those about calls of the device of `role`, or an update of its firmware.
    pub(crate) const fn device(role: &'a str) -> Self {
        Self { role: Some(role), hub: false }
    }

    /// Those about calls of the device of `role` and commands of the hub that name that role.
    pub const fn role(role: &'a str) -> Self {
        Self { role: Some(role), hub: true }
    }

    /// Those about commands of the hub, whichever role they name.
    pub const fn hub() -> Self {
        Self { role: None, hub: true }
    }

    /// Whether `question` is one of them.
    fn is(self, question: &ApprovalOwned) -> bool {
        if question.path.as_str().starts_with(HUB) {
            return self.hub && self.role.is_none_or(|role| names_role(&question.args, role));
        }
        self.role.is_some_and(|role| is_about(question, role))
    }
}

/// The command API of a device's panel, on a caller of its own that asks before a dangerous call.
pub struct PanelApi {
    pub(crate) api: Api,
    /// What keeps that caller; why there is none otherwise, and then nothing is asked.
    pub(crate) asking: Result<Asking, String>,
    /// What the panel's small lanes are drawn on (TL-379).
    pub(crate) lanes: LaneHost,
}

impl PanelApi {
    /// The API for a panel in the widgets' context `cx`, its widget in the window `home`. When too many panels ask already, its calls run at once and
    /// the panel says so.
    ///
    /// `None` when `cx` was not made by `sw_panels::context`, or while something writes it.
    pub fn of(cx: &ve_widget::context::Context, home: &Home) -> Option<Self> {
        let session = commands(cx)?;
        let runtime = api(cx, home)?.runtime().clone();
        let made = Self::on(&session, runtime);
        let lanes = LaneHost::new(session, home.clone(), LaneLooks::default());
        Some(Self { lanes, ..made })
    }

    /// This API, the panel's small lanes shown as `looks` keeps them.
    #[must_use]
    pub fn with_looks(self, looks: &LaneLooks) -> Self {
        let lanes = LaneHost::new(self.lanes.commands().clone(), self.lanes.home().clone(), looks.clone());
        Self { lanes, ..self }
    }

    /// As [Self::of], but a call that only makes the device keep something asks too: for a panel whose controls do not say
    /// that they do (DEV-27).
    pub fn asking_all(cx: &ve_widget::context::Context, home: &Home) -> Option<Self> {
        let session = commands(cx)?;
        let runtime = api(cx, home)?.runtime().clone();
        Some(Self::asking_all_on(&session, runtime))
    }

    /// The API for a panel over `commands`, its calls promises on `runtime`: as [Self::asking_all], for one in no widget.
    pub fn asking_all_on(commands: &Commands, runtime: Runtime) -> Self {
        Self::except(commands, runtime, Effects::NONE)
    }

    /// The API for a panel over `commands`, its calls promises on `runtime`: as [Self::of], for one in no widget.
    pub fn on(commands: &Commands, runtime: Runtime) -> Self {
        Self::except(commands, runtime, UNASKED)
    }

    /// The API on a caller that asks, but not about a call of which only `unasked` would ask.
    fn except(commands: &Commands, runtime: Runtime, unasked: Effects) -> Self {
        let lanes = LaneHost::new(commands.clone(), Home::default(), LaneLooks::default());
        match commands.asking_except(unasked) {
            Ok(held) => {
                let asking = Asking::on(held, runtime);
                Self { api: asking.api().clone(), asking: Ok(asking), lanes }
            }
            Err(why) => Self {
                api: commands.caller().promises(runtime),
                asking: Err(why.to_string()),
                lanes,
            },
        }
    }
}

/// The questions that the calls of a panel wait for.
pub(crate) struct Questions {
    asking: Result<Asking, String>,
    open: Vec<ApprovalOwned>,
    /// Those answered here that the last read still had: a read on its way may have them too.
    answered: Vec<ApprovalId>,
    /// The one whose Cancel was given the keyboard.
    focused: Option<ApprovalId>,
    /// Why the questions could not be read, or an answer not given.
    failed: Option<String>,
    /// What a call does besides what its effects say, by its item.
    also: BTreeMap<&'static str, &'static str>,
}

impl Questions {
    /// The questions that calls on the caller `asking` wait for.
    pub(crate) fn new(asking: Result<Asking, String>) -> Self {
        Self {
            asking,
            open: Vec::new(),
            answered: Vec::new(),
            focused: None,
            failed: None,
            also: BTreeMap::new(),
        }
    }

    /// From now on a question about a call of `item` also says `what`, which the effects of the call do not tell.
    pub(crate) fn explain(&mut self, item: &'static str, what: &'static str) {
        self.also.insert(item, what);
    }

    /// Why the panel's calls run without asking; `None` when they ask.
    pub(crate) fn cannot_ask(&self) -> Option<&str> {
        self.asking.as_ref().err().map(String::as_str)
    }

    /// Has the next calls go to the project that the window of `commands` shows now.
    pub(crate) fn follow(&self, commands: &Commands) {
        if let Ok(asking) = &self.asking {
            asking.follow(commands);
        }
    }

    /// Takes the person's open questions, newest first, as [open] read them.
    pub(crate) fn take(&mut self, open: Result<Vec<ApprovalOwned>, Failed>) {
        match open {
            Ok(open) => {
                self.answered.retain(|answered| open.iter().any(|question| question.id == *answered));
                (self.open, self.failed) = (open, None);
            }
            Err(failed) => self.failed = Some(failed.to_string()),
        }
    }

    /// The oldest question `about` what the panel calls not answered here; none for a panel whose calls do not ask.
    pub(crate) fn current(&self, about: About<'_>) -> Option<&ApprovalOwned> {
        self.asking.as_ref().ok()?;
        self.open.iter().rev().find(|question| about.is(question) && !self.answered.contains(&question.id))
    }

    /// An answer to the question `id` is on its way.
    pub(crate) fn answering(&mut self, id: ApprovalId) {
        self.answered.push(id);
    }

    /// The last answer was not given, for `why`: its question shows again if it is still open.
    pub(crate) fn not_answered(&mut self, why: String) {
        self.answered.clear();
        self.failed = Some(why);
    }

    /// No request waits: what went wrong with a question is over.
    pub(crate) fn rest(&mut self) {
        self.failed = None;
    }

    /// Draws the oldest question `about` what the panel calls, if there is one, and gives back the person's answer to it: whether to send.
    pub(crate) fn ui(&mut self, ui: &mut Ui, about: About<'_>) -> Option<(ApprovalId, bool)> {
        if let Some(why) = &self.failed {
            ve_theme::props::notice(ui, Tone::Crit, format!("The question before a request failed: {why}"));
        }
        let question = self.current(about).cloned()?;
        let is_new = self.focused != Some(question.id);
        self.focused = Some(question.id);
        let also = self.also.get(item(&question, about.role.unwrap_or_default())).copied();
        let answer = draw(ui, &question, (about, also), is_new);
        answer.map(|send| (question.id, send))
    }
}

/// Whether `question` is about the device of `role`: a call to it, or an update of its firmware.
fn is_about(question: &ApprovalOwned, role: &str) -> bool {
    if let Some(of) = &question.role {
        return of.0.as_str() == role;
    }
    question.path.as_str() == UPDATE && is_named(&question.args, role)
}

/// Whether the arguments `args` of a call, as JSON, name `role` among their roles.
fn is_named(args: &str, role: &str) -> bool {
    let args = serde_json::from_str::<serde_json::Value>(args).ok();
    let roles = args.as_ref().and_then(|args| args.get("roles")?.as_array());
    roles.is_some_and(|roles| roles.iter().any(|named| named.as_str() == Some(role)))
}

/// Whether the arguments `args` of a command of the hub, as JSON, name `role`; those that cannot be told may.
fn names_role(args: &str, role: &str) -> bool {
    let args = serde_json::from_str::<serde_json::Value>(args).ok();
    let named = args.as_ref().and_then(|args| args.get("role")?.as_str());
    named.is_none_or(|named| named == role)
}

/// The person's open questions, newest first.
pub(crate) async fn open(caller: &Caller) -> Result<Vec<ApprovalOwned>, Failed> {
    let cx = caller.cx();
    let actors = caller.actors();
    let me = actors.me(&cx).await?;
    let filter = ApprovalFilter { actor: Some(me.id), pending: true };
    Ok(actors.approvals(&cx, filter).await?.into_inner())
}

/// Gives `answer` to the question `id`.
pub(crate) async fn give(caller: Caller, id: ApprovalId, answer: AnswerOwned) -> Result<(), Failed> {
    caller.actors().answer(&caller.cx(), id, answer).await?;
    Ok(())
}

/// The person's answer: to send, or not.
pub(crate) fn said(send: bool) -> AnswerOwned {
    if send { AnswerOwned::Once } else { refusal(CANCELLED) }
}

/// The answer to a question whose device went away.
pub(crate) fn left() -> AnswerOwned {
    refusal(LEFT)
}

/// What the panel says of a request that ended with `failed` because its question got a no; `None` for a refusal of the
/// device.
pub(crate) fn not_sent(failed: &Failed) -> Option<String> {
    let why = [CANCELLED, LEFT].into_iter().find(|why| failed.text().contains(*why))?;
    Some(format!("Not sent: {why}."))
}

fn refusal(why: &str) -> AnswerOwned {
    AnswerOwned::Refuse { why: MaxLen::new(why.to_owned()).expect("short") }
}

/// Draws `question`, one `about` what the panel calls: what is sent, what follows and what it `also` does, Cancel and Send
/// it. A new one scrolls into view, once, and takes the keyboard to Cancel. Answers whether to send.
fn draw(ui: &mut Ui, question: &ApprovalOwned, (about, also): (About<'_>, Option<&'static str>), is_new: bool) -> Option<bool> {
    let tokens = ui.tokens();
    let mut answer = None;
    let shown = Frame::group(ui.style()).stroke((1.0, tokens.colors.warn)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        let is_hub = question.path.as_str().starts_with(HUB);
        let (title, role) = match about.role.filter(|_| !is_hub) {
            Some(role) => (format!("Send this to {role}?"), role),
            None => ("Do this?".to_owned(), ""),
        };
        ui.label(RichText::new(title).strong());
        whole(ui, question, &sent(question, role));
        if is_hub {
            ui.label(TAKES);
        }
        for meaning in meanings(question.effects).chain(also) {
            ui.label(meaning);
        }
        ui.horizontal(|ui| {
            let cancel = ui.add(PanelButton::new("Cancel", "Nothing is sent. Enter and Escape do the same."));
            if is_new {
                cancel.request_focus();
            }
            let state = refusal_only(question).map_or(State::Ready, State::NotNow);
            let send = ui.add(PanelButton::new("Send it", "Sends it this once. The next time asks again.").state(state));
            if send.clicked() {
                answer = Some(true);
            } else if cancel.clicked() || ui.input(|input| input.key_pressed(Key::Escape)) {
                answer = Some(false);
            }
        });
    });
    if is_new {
        // a jump: a slow scroll would move the buttons under the pointer
        shown.response.scroll_to_me_animation(None, ScrollAnimation::none());
    }
    answer
}

/// The item `question` is about and what is sent to it: `meter.reset_totals()`.
fn sent(question: &ApprovalOwned, role: &str) -> String {
    let item = item(question, role);
    let args = question.args.as_str();
    let args = args.strip_prefix('{').and_then(|args| args.strip_suffix('}')).unwrap_or(args);
    format!("{item}({args})")
}

/// The item of the device of `role` that `question` is about: `meter.reset_totals`.
fn item<'a>(question: &'a ApprovalOwned, role: &str) -> &'a str {
    let path = question.path.as_str();
    path.strip_prefix(&format!("devices.{role}.")).unwrap_or(path)
}

/// What `effects` do, the worst first.
fn meanings(effects: Effects) -> impl Iterator<Item = &'static str> {
    let known = MEANINGS
        .into_iter()
        .filter(move |(effect, _)| effects.contains(*effect))
        .map(|(_, meaning)| meaning);
    let unknown = !effects.unknown().is_empty();
    known.chain(unknown.then_some("This app does not know all it does: data may be lost."))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_no_is_no_refusal_of_the_device() {
        let said = not_sent(&Failed::new(format!("denied: refused by you: {CANCELLED}")));
        assert_eq!(said.as_deref(), Some("Not sent: cancelled in the panel."));
        assert_eq!(not_sent(&Failed::new("VBUS is not measured yet")), None);
    }

    #[test]
    fn an_update_is_about_each_device_it_names() {
        let args = r#"{"roles":["pw0","pw1"],"version":"0.41.0","anyway":false}"#;
        assert!(is_named(args, "pw0"));
        assert!(is_named(args, "pw1"));
        assert!(!is_named(args, "pw"));
        assert!(!is_named(r#"{"roles":["pw0""#, "pw0"), "cut arguments name nothing");
    }

    #[test]
    fn a_command_of_the_hub_is_about_the_role_it_names() {
        let args = r#"{"role":"pw0","device":"usb:1"}"#;
        assert!(names_role(args, "pw0"));
        assert!(!names_role(args, "pw1"));
        assert!(names_role(r#"{"role":"pw0""#, "pw1"), "cut arguments may name any: it is shown, never lost");
    }

    #[test]
    fn a_weaker_protection_is_said_in_words() {
        let said: Vec<&str> = meanings(Effects::UNPROTECT.union(Effects::PERSIST)).collect();
        assert_eq!(
            said,
            [
                "The device protects itself less: an output may stay on with no program in charge.",
                "The device keeps it, also without power.",
            ]
        );
    }

    #[test]
    fn a_question_says_every_effect_that_asks() {
        let effects = Effects::PERSIST.union(Effects::DESTRUCTIVE).union(Effects::ACTUATE);
        let said: Vec<&str> = meanings(effects).collect();
        assert_eq!(said, ["Data on the device is lost.", "The device keeps it, also without power."]);
    }
}
