//! A call that asks first (DEV-27). The view calls on a caller of the person's own that shows the questions: a call
//! the policy asks the person about waits for their answer, given under its row. The question names the item, what it
//! sends and what may be lost; Cancel is its default, under Enter and Escape. A switch in the header says whether
//! reset and persist ask, as the person's rule in the policy.

use crate::effects;
use crate::level::Draw;
use crate::request::Ask;
use crate::state::{Answer, Asked};
use egui::{Button, Frame, Key, RichText, Ui, WidgetType};
use sw_api::sw_api_types::{ActorKind, ActorMatch, Decision, DeviceMatchOwned, Effects, PolicyOwned, RuleOwned};
use sw_tree::Path;
use ve_theme::{Tip, UiExt as _};
use ww_api::prelude::MaxLen;

/// The effects the header's switch adds to or takes from the person's rule that asks.
pub(crate) const SWITCHED: Effects = Effects::RESET.union(Effects::PERSIST);

/// Whether the view's calls may ask, and the policy in force.
#[derive(Debug, Default)]
pub(crate) struct Guard {
    /// Why the view's calls never wait for an answer: it has no caller of its own that asks.
    pub(crate) cannot_ask: Option<String>,
    /// The policy as last read.
    pub(crate) policy: Option<PolicyOwned>,
}

/// Whether the person is asked before every effect of `effects` by a rule of `policy`.
pub(crate) fn asks_person(policy: &PolicyOwned, effects: Effects) -> bool {
    policy.rules.iter().any(|rule| is_persons_ask(rule) && rule.effects.contains(effects))
}

/// `policy` with `effects` added to the person's first rule that asks (`on`), or taken from each such rule. With no
/// such rule, `on` puts one first.
pub(crate) fn switched(policy: &PolicyOwned, effects: Effects, on: bool) -> PolicyOwned {
    let mut rules = policy.rules.clone().into_inner();
    let asking = rules.iter_mut().filter(|rule| is_persons_ask(rule));
    if on {
        let mut asking = asking;
        match asking.next() {
            Some(rule) => rule.effects = rule.effects.union(effects),
            None => rules.insert(
                0,
                RuleOwned {
                    actor: ActorMatch::Kind(ActorKind::Person),
                    device: DeviceMatchOwned::Any,
                    effects,
                    decision: Decision::Ask,
                },
            ),
        }
    } else {
        asking.for_each(|rule| rule.effects = Effects(ww_api::prelude::UNib32(rule.effects.bits() & !effects.bits())));
    }
    // A rule is put first only while none asks the person, so the count stays within the policy's limit but at a
    // policy already full: that one keeps its rules.
    MaxLen::new(rules).map_or_else(|_| policy.clone(), |rules| PolicyOwned { rules })
}

fn is_persons_ask(rule: &RuleOwned) -> bool {
    rule.actor == ActorMatch::Kind(ActorKind::Person) && rule.device == DeviceMatchOwned::Any && rule.decision == Decision::Ask
}

/// The words of the header's switch.
const ASK_FIRST: &str = "Ask before reset and persist";

/// The header's switch: whether reset and persist ask; it changes the person's rule in the policy.
pub(crate) fn switch(draw: &mut Draw<'_>, ui: &mut Ui) {
    if let Some(why) = &draw.guard.cannot_ask {
        let warn = ui.tokens().colors.warn;
        Tip::new("Runs without asking")
            .text(format!("This view's calls run without asking first: {why}"))
            .show(ui.colored_label(warn, "runs without asking"));
        return;
    }
    let Some(policy) = &draw.guard.policy else {
        let unread = ui.add_enabled(false, egui::Checkbox::new(&mut false, ASK_FIRST));
        Tip::new(ASK_FIRST).off_because(Some("Reading the policy")).show(unread);
        return;
    };
    let mut on = asks_person(policy, SWITCHED);
    let about = "Ask before a call that resets the device or saves to its memory; off, they run as soon as clicked. \
                 Destructive and permanent calls, and effects this app does not know, always ask. It is the person's rule in the \
                 policy, also shown on the Agents panel.";
    let ask_first = ui.checkbox(&mut on, ASK_FIRST);
    if Tip::new(ASK_FIRST).text(about).show(ask_first).changed() {
        draw.asks.push(Ask::Policy(switched(policy, SWITCHED, on)));
    }
}

/// The question of the call at `path`, `named`, under its row, when it waits for the person's answer.
pub(crate) fn question(draw: &mut Draw<'_>, ui: &mut Ui, path: &Path, named: &str) {
    let Some(place) = draw.places.get(path) else { return };
    let Some(last) = &place.last else { return };
    let Answer::Asking(asked) = &last.answer else { return };
    let asked = asked.clone();
    let sent = place.sent.clone();
    let tokens = ui.tokens();
    let mut reply = None;
    Frame::group(ui.style()).stroke((1.0, tokens.colors.warn)).show(ui, |ui| {
        ui.label(RichText::new(format!("Run {named}({sent})?")).strong().monospace());
        for name in asked.effects.names() {
            ui.label(effects::meaning(name).0);
        }
        if !asked.effects.unknown().is_empty() {
            ui.label("It declares an effect this app does not know: it may lose anything.");
        }
        if let Some(why) = &asked.cancel_only {
            ui.label(why);
        }
        ui.horizontal(|ui| {
            let cancel = Tip::new("Cancel")
                .key("Esc")
                .text("Do not run it: the call ends refused. Enter does the same while Cancel has the keyboard")
                .show(ui.add(Button::new("Cancel")));
            crate::label::name(&cancel, WidgetType::Button, &format!("Cancel {named}"));
            if !asked.focused {
                cancel.request_focus();
            }
            let button = Button::new(RichText::new("Run").color(tokens.colors.crit));
            let run = ui.add_enabled(asked.cancel_only.is_none(), button);
            let tip = Tip::new("Run").text("Run it once, as it is; the next call asks again");
            let run = tip.off_because(asked.cancel_only.as_deref()).show(run);
            crate::label::name(&run, WidgetType::Button, &format!("Run {named}"));
            let escape = ui.input(|input| input.key_pressed(Key::Escape));
            if run.clicked() {
                reply = Some(true);
            } else if cancel.clicked() || escape {
                reply = Some(false);
            }
        });
    });
    if let Some(Answer::Asking(asked)) = draw.places.entry(path).last.as_mut().map(|last| &mut last.answer) {
        asked.focused = true;
    }
    if let Some(run) = reply {
        draw.asks.push(Ask::Answer { approval: asked.approval, run });
    }
}

/// Puts each of `approvals`, the person's questions still open, at the place of the view's call it is about, and
/// takes away a question answered elsewhere. `named` names a place's path as the gate does.
pub(crate) fn place(
    places: &mut crate::state::Places,
    approvals: &[sw_api::sw_api_types::ApprovalOwned],
    named: impl Fn(&Path) -> Option<String>,
) {
    for (path, place) in places.iter_mut() {
        let Some(last) = place.last.as_mut() else { continue };
        if !matches!(last.answer, Answer::Waiting | Answer::Asking(_)) {
            continue;
        }
        let Some(name) = named(path) else { continue };
        let open = approvals.iter().find(|approval| approval.path.as_str() == name);
        last.answer = match (open, &last.answer) {
            (Some(approval), Answer::Asking(asked)) if asked.approval == approval.id => continue,
            (Some(approval), _) => Answer::Asking(Asked {
                approval: approval.id,
                effects: approval.effects,
                cancel_only: sw_panels::refusal_only(approval),
                focused: false,
            }),
            (None, _) => Answer::Waiting,
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_api::sw_api_types::{ApprovalId, ApprovalOwned, ApprovalStateOwned, KeepsOwned, NotKept, SessionId, SessionTime};

    fn person_asks(effects: Effects) -> PolicyOwned {
        let rule = RuleOwned {
            actor: ActorMatch::Kind(ActorKind::Person),
            device: DeviceMatchOwned::Any,
            effects,
            decision: Decision::Ask,
        };
        PolicyOwned { rules: MaxLen::new(vec![rule]).expect("one") }
    }

    #[test]
    fn the_switch_moves_reset_and_persist_in_and_out_of_the_persons_rule() {
        let all = Effects::DESTRUCTIVE.union(SWITCHED);
        let on = person_asks(all);
        assert!(asks_person(&on, SWITCHED));
        let off = switched(&on, SWITCHED, false);
        assert!(!asks_person(&off, Effects::RESET) && !asks_person(&off, Effects::PERSIST));
        assert!(asks_person(&off, Effects::DESTRUCTIVE), "destructive still asks");
        assert_eq!(switched(&off, SWITCHED, true), on);
    }

    /// A question open for a call with `hidden` bytes of its arguments not shown.
    fn approval(hidden: u32) -> ApprovalOwned {
        ApprovalOwned {
            id: ApprovalId(hidden),
            actor: sw_api::sw_api_types::ActorId(0),
            path: MaxLen::new(String::new()).expect("short"),
            args: MaxLen::new(String::new()).expect("short"),
            args_hidden: ww_si::Bytes::new(hidden),
            effects: Effects::RESET,
            role: None,
            device: None,
            session: Some(SessionId(1)),
            project: MaxLen::new(String::new()).expect("short"),
            asked: SessionTime::new(ww_si::Nanos::new(0)),
            expires: SessionTime::new(ww_si::Nanos::new(0)),
            state: ApprovalStateOwned::Pending,
            grants: Some(Effects::RESET),
            instructions: MaxLen::new(Vec::new()).expect("none"),
            reads: None,
            once: false,
            runs_on: None,
            keeps: KeepsOwned::Not { why: NotKept::NoAgent },
            says: MaxLen::default(),
        }
    }

    #[test]
    fn a_call_that_is_not_shown_whole_can_only_be_cancelled() {
        let mut places = crate::state::Places::default();
        let path = Path::default();
        let (op, answer) = (crate::state::Op::Call, Answer::Waiting);
        places.entry(&path).last = Some(crate::state::Last { op, answer, ticket: 1 });
        for (hidden, cancel_only) in [(0, false), (77, true)] {
            place(&mut places, &[approval(hidden)], |_| Some(String::new()));
            let last = places.get(&path).and_then(|place| place.last.as_ref()).expect("the call");
            let Answer::Asking(asked) = &last.answer else { panic!("it asks") };
            assert_eq!(asked.cancel_only.is_some(), cancel_only);
        }
    }

    #[test]
    fn the_switch_puts_a_rule_first_when_none_asks_the_person() {
        let none = PolicyOwned { rules: MaxLen::new(Vec::new()).expect("empty") };
        let on = switched(&none, SWITCHED, true);
        assert_eq!(on, person_asks(SWITCHED));
    }
}
