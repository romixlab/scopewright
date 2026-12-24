//! The policy editor: the rules in order, each matching actors, devices and effects to a decision. Edits stay a
//! draft, with Undo, until Save policy puts them in force.

use crate::model::{Command, Shown};
use crate::{Ask, text};
use egui::{ComboBox, Grid, Response, ScrollArea, TextEdit, Ui};
use sw_api::sw_api_types::{
    ActorInfoOwned, ActorKind, ActorMatch, Decision, DeviceMatchOwned, Effects, POLICY_RULES_MAX, PolicyOwned, ROLE_MAX, RoleOwned,
    RuleOwned, role_is_valid,
};
use ve_basics::{Checklist, Draft};
use ve_theme::icons::ph;
use ve_theme::{ActionButton, Tip, Tone, UiExt as _};
use ww_api::prelude::MaxLen;

/// The columns of the rules: who, device, effects, decision, order.
const COLUMNS: usize = 5;

/// The widest the effects of a rule show; the full list is in the tooltip.
const EFFECTS_WIDTH_POINTS: f32 = 220.0;

/// The devices a rule matches, as the editor holds them.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Device {
    Any,
    App,
    /// A role, as typed: checked on save.
    Role(String),
    /// A match this build does not know, kept as it came.
    Kept(DeviceMatchOwned),
}

/// One rule, as the editor holds it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Row {
    actor: ActorMatch,
    device: Device,
    effects: Effects,
    decision: Decision,
}

/// The policy editor's state: the rules in force, the draft, and the draft's earlier states.
#[derive(Debug, Default)]
pub(crate) struct Editor {
    rules: Draft<Vec<Row>>,
    /// The width the rules take unscrolled, points, as last drawn; `None` while no rule was drawn.
    pub(crate) rules_width: Option<f32>,
}

/// What a button under the rules asks for.
enum Act {
    Undo,
    Save(PolicyOwned),
}

impl Editor {
    /// Takes the policy in force as read; the draft follows it while it has no edits.
    pub(crate) fn follow(&mut self, policy: &PolicyOwned) {
        self.rules.follow(rows(policy));
    }

    /// "Policy": the rules, and Add rule, Reset to default, Undo, Save policy.
    pub(crate) fn ui(&mut self, ui: &mut Ui, shown: &Shown, asks: &mut Vec<Ask>) {
        let title = if self.rules.edited() {
            "Policy (edited, not saved)"
        } else {
            "Policy"
        };
        ui.section_header(title, "What agents and tools may do without asking, rule by rule");
        ve_theme::props::hint(
            ui,
            "The first rule matching a call's actor, device and effect decides that effect; the strictest effect \
             decides the call. A call no rule matches is refused. The Agents panel's own commands never wait.",
        );
        let mut width = None;
        self.rules.edit(|draft| width = rules(ui, draft, &shown.actors));
        self.rules_width = width;
        match self.buttons(ui) {
            Some(Act::Undo) => {
                self.rules.undo();
            }
            Some(Act::Save(policy)) => {
                asks.push(Ask {
                    command: Command::SetPolicy(policy),
                    what: "Save the policy".to_owned(),
                });
            }
            None => {}
        }
    }

    fn buttons(&mut self, ui: &mut Ui) -> Option<Act> {
        ui.horizontal_wrapped(|ui| {
            let full = self.rules.draft().len() >= POLICY_RULES_MAX;
            let help = "Adds a rule at the end: every agent, any device, read, Ask. Edit it in its row";
            let why_not = full.then(|| format!("A policy holds at most {POLICY_RULES_MAX} rules; remove one first"));
            let add = ui.add(ActionButton::new("Add rule", help).disabled_because(why_not));
            if add.clicked() {
                self.rules.edit(|draft| {
                    draft.push(Row {
                        actor: ActorMatch::Kind(ActorKind::Agent),
                        device: Device::Any,
                        effects: Effects::READ,
                        decision: Decision::Ask,
                    });
                });
            }
            let default = rows(&sw_actors::default_policy());
            let help = "Puts the built-in policy in the draft: agents and tools ask before persist, actuate, reset, \
                        destructive and outbound calls. Undo takes it back";
            let why_not = (*self.rules.draft() == default).then_some("The draft is the built-in policy already");
            let reset = ui.add(ActionButton::new("Reset to default", help).disabled_because(why_not));
            if reset.clicked() {
                self.rules.edit(|draft| *draft = default);
            }
            let why_not = (!self.rules.can_undo()).then_some("Nothing to undo: the draft has not changed");
            let undo = ui.add(ActionButton::new("Undo", "Takes back the last change to the draft").disabled_because(why_not));
            let save = save(ui, self.rules.draft(), self.rules.edited());
            if undo.clicked() { Some(Act::Undo) } else { save.map(Act::Save) }
        })
        .inner
    }
}

/// Save policy, disabled with the reason while the draft has no edits or a rule is not valid.
fn save(ui: &mut Ui, draft: &[Row], edited: bool) -> Option<PolicyOwned> {
    let policy = policy(draft);
    let why_not = match (&policy, edited) {
        (Err(why), _) => Some(why.clone()),
        (Ok(_), false) => Some("The draft is the policy in force; change a rule first".to_owned()),
        (Ok(_), true) => None,
    };
    let help = "Puts the draft in force for every call from now on, and keeps it";
    let response = ui.add(ActionButton::new("Save policy", help).disabled_because(why_not));
    if response.clicked() { policy.ok() } else { None }
}

fn rows(policy: &PolicyOwned) -> Vec<Row> {
    policy
        .rules
        .iter()
        .map(|rule| Row {
            actor: rule.actor,
            device: match &rule.device {
                DeviceMatchOwned::Any => Device::Any,
                DeviceMatchOwned::App => Device::App,
                DeviceMatchOwned::Role(role) => Device::Role(role.0.as_str().to_owned()),
                kept @ DeviceMatchOwned::Unknown(_) => Device::Kept(kept.clone()),
            },
            effects: rule.effects,
            decision: rule.decision,
        })
        .collect()
}

/// The draft as a policy, or why it is not one.
fn policy(draft: &[Row]) -> Result<PolicyOwned, String> {
    let mut rules = Vec::with_capacity(draft.len());
    for (at, row) in draft.iter().enumerate() {
        let device = match &row.device {
            Device::Any => DeviceMatchOwned::Any,
            Device::App => DeviceMatchOwned::App,
            Device::Role(role) if role_is_valid(role) => {
                DeviceMatchOwned::Role(RoleOwned(MaxLen::new(role.clone()).map_err(|e| e.to_string())?))
            }
            Device::Role(role) => {
                return Err(format!("Rule {} names the device \"{role}\": a role is letters, digits, '-' and '_'", at + 1));
            }
            Device::Kept(kept) => kept.clone(),
        };
        rules.push(RuleOwned {
            actor: row.actor,
            device,
            effects: row.effects,
            decision: row.decision,
        });
    }
    let rules = MaxLen::new(rules).map_err(|_| format!("A policy holds at most {POLICY_RULES_MAX} rules"))?;
    Ok(PolicyOwned { rules })
}

/// The rules, one row each: who, device, effects, decision, and the buttons that move or remove it. Gives the width
/// they take unscrolled, points.
fn rules(ui: &mut Ui, draft: &mut Vec<Row>, actors: &[ActorInfoOwned]) -> Option<f32> {
    if draft.is_empty() {
        ve_theme::props::notice(ui, Tone::Warn, "No rules: every call of an agent or tool is refused.");
        return None;
    }
    let mut moved = None;
    let last = draft.len() - 1;
    // the rules are wider than a side panel: they scroll sideways, the rest of the panel wraps
    let drawn = ScrollArea::horizontal().id_salt("sw_actors_ui::policy_rules").show(ui, |ui| {
        Grid::new("sw_actors_ui::policy").num_columns(COLUMNS).striped(true).show(ui, |ui| {
            for (name, about) in HEADS {
                Tip::new(name).text(about).show(ui.strong(name));
            }
            ui.end_row();
            for (at, row) in draft.iter_mut().enumerate() {
                who(ui, at, row, actors);
                device(ui, at, row);
                effects(ui, row);
                decision(ui, at, row);
                if let Some(m) = order(ui, at, last) {
                    moved = Some(m);
                }
                ui.end_row();
            }
        });
    });
    match moved {
        Some(Move::Up(at)) => draft.swap(at - 1, at),
        Some(Move::Down(at)) => draft.swap(at, at + 1),
        Some(Move::Remove(at)) => {
            draft.remove(at);
        }
        None => {}
    }
    Some(drawn.content_size.x)
}

/// The names over the rules' columns and what each holds.
const HEADS: [(&str, &str); COLUMNS] = [
    ("Who", "The actors the rule matches"),
    ("Device", "The devices the rule matches: any, the app itself, or one role"),
    ("Effects", "The effects of a call the rule decides"),
    ("Decision", "What happens to those effects of a matching call"),
    ("Order", "Move a rule up or down, or remove it"),
];

fn who(ui: &mut Ui, at: usize, row: &mut Row, actors: &[ActorInfoOwned]) {
    let who = ComboBox::from_id_salt(("who", at))
        .selected_text(text::actor_match(actors, row.actor))
        .show_ui(ui, |ui| {
            ui.selectable_value(&mut row.actor, ActorMatch::Any, "anyone");
            for kind in [ActorKind::Person, ActorKind::Agent, ActorKind::Tool] {
                ui.selectable_value(&mut row.actor, ActorMatch::Kind(kind), format!("every {}", text::kind(kind)));
            }
            for actor in actors {
                ui.selectable_value(&mut row.actor, ActorMatch::One(actor.id), actor.name.as_str());
            }
        })
        .response;
    Tip::new("Who").text("Anyone, every actor of a kind, or one connected actor").show(who);
}

fn device(ui: &mut Ui, at: usize, row: &mut Row) {
    ui.horizontal(|ui| {
        let shown = match &row.device {
            Device::Any => "any device".to_owned(),
            Device::App => "the app".to_owned(),
            Device::Role(_) => "role".to_owned(),
            Device::Kept(kept) => text::device(kept),
        };
        let role = match &row.device {
            Device::Role(role) => role.clone(),
            _ => String::new(),
        };
        let device = ComboBox::from_id_salt(("device", at))
            .selected_text(shown)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut row.device, Device::Any, "any device");
                ui.selectable_value(&mut row.device, Device::App, "the app");
                ui.selectable_value(&mut row.device, Device::Role(role), "role");
            })
            .response;
        Tip::new("Device")
            .text("Any device, the app's own commands, or the device of one role")
            .show(device);
        if let Device::Role(role) = &mut row.device {
            let field = ui.add(TextEdit::singleline(role).hint_text("pw0").char_limit(ROLE_MAX));
            Tip::new("Role")
                .text("The device's role, as it is mounted: letters, digits, '-' and '_'")
                .show(field);
            if !role_is_valid(role) {
                ui.badge("not a role", Tone::Crit, "A role is 1 to 32 letters, digits, '-' and '_'; Save waits for one");
            }
        }
    });
}

fn effects(ui: &mut Ui, row: &mut Row) {
    let named = Effects::NAMED.iter().fold(Effects::NONE, |acc, (bit, _)| acc.union(*bit));
    let said = if row.effects.is_empty() {
        "none".to_owned()
    } else if row.effects == named {
        "every effect".to_owned()
    } else {
        row.effects.to_string()
    };
    let full = row.effects.to_string();
    let button = egui::Button::new(said).truncate();
    ui.scope(|ui| {
        ui.set_max_width(EFFECTS_WIDTH_POINTS);
        let effects = Checklist::from_button(button)
            .ui(ui, |ui| {
                for (bit, name) in Effects::NAMED {
                    let mut on = row.effects.contains(bit);
                    let tick = ui.check(&mut on, name);
                    if Tip::new(name).text(text::effect_help(bit)).show(tick).changed() {
                        row.effects = toggled(row.effects, bit, on);
                    }
                }
            })
            .response;
        Tip::new("Effects")
            .text(format!("The effects this rule decides: {full}. Open to tick them"))
            .show(effects)
    });
}

/// `set` with `bit` in or out; the bits this build does not know stay.
fn toggled(set: Effects, bit: Effects, on: bool) -> Effects {
    Effects::NAMED
        .iter()
        .filter(|(b, _)| if *b == bit { on } else { set.contains(*b) })
        .fold(set.unknown(), |acc, (b, _)| acc.union(*b))
}

fn decision(ui: &mut Ui, at: usize, row: &mut Row) {
    let decision = ComboBox::from_id_salt(("decision", at))
        .selected_text(text::decision(row.decision).0)
        .show_ui(ui, |ui| {
            for d in [Decision::Allow, Decision::Ask, Decision::Refuse] {
                let (name, help) = text::decision(d);
                let option = ui.selectable_value(&mut row.decision, d, name);
                Tip::new(name).text(help).show(option);
            }
        })
        .response;
    let (name, help) = text::decision(row.decision);
    Tip::new("Decision").value(name).text(help).show(decision);
}

/// A button showing `glyph`, named `name` for screen readers and tests, saying `help` on hover; disabled while
/// `why_not` gives a reason, which it says instead.
fn icon(ui: &mut Ui, glyph: &str, name: &str, help: &str, why_not: Option<&str>) -> Response {
    ui.add(ActionButton::icon(glyph, name, help).disabled_because(why_not))
}

/// A rule moved or removed in the draft.
enum Move {
    Up(usize),
    Down(usize),
    Remove(usize),
}

fn order(ui: &mut Ui, at: usize, last: usize) -> Option<Move> {
    ui.horizontal(|ui| {
        let first = (at == 0).then_some("The first rule cannot move up");
        let up = icon(ui, ph::ARROW_UP, "Move rule up", "Moves the rule up: an earlier rule decides first", first);
        let help = "Moves the rule down: a later rule decides only what the earlier ones leave";
        let down = icon(ui, ph::ARROW_DOWN, "Move rule down", help, (at == last).then_some("The last rule cannot move down"));
        let help = "Removes the rule from the draft; Undo puts it back";
        let remove = icon(ui, ph::X, "Remove rule", help, None);
        if up.clicked() {
            Some(Move::Up(at))
        } else if down.clicked() {
            Some(Move::Down(at))
        } else {
            remove.clicked().then_some(Move::Remove(at))
        }
    })
    .inner
}
