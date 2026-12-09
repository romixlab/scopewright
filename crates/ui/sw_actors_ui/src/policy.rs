//! The policy editor: the rules in order, each matching actors, devices and effects to a decision. Edits stay a
//! draft, with Undo, until Save policy puts them in force.

use crate::model::{Command, Shown};
use crate::{Ask, text};
use egui::{ComboBox, Grid, Response, ScrollArea, TextEdit, Ui, WidgetInfo, WidgetType};
use std::collections::VecDeque;
use sw_api::sw_api_types::{
    ActorInfoOwned, ActorKind, ActorMatch, Decision, DeviceMatchOwned, Effects, POLICY_RULES_MAX, PolicyOwned, ROLE_MAX, RoleOwned,
    RuleOwned, role_is_valid,
};
use ve_basics::Checklist;
use ve_theme::icons::ph;
use ve_theme::{Tone, UiExt as _};
use ww_api::prelude::MaxLen;

/// Draft states Undo goes back through; an older one goes when a new one comes.
const UNDO_MAX: usize = 32;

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

/// The policy editor's state: the policy in force, the draft, and the draft's earlier states.
#[derive(Debug, Default)]
pub(crate) struct Editor {
    in_force: Vec<Row>,
    draft: Vec<Row>,
    undo: VecDeque<Vec<Row>>,
}

/// What a button under the rules asks for.
enum Act {
    Undo,
    Save(PolicyOwned),
}

impl Editor {
    /// Takes the policy in force as read; the draft follows it while it has no edits.
    pub(crate) fn follow(&mut self, policy: &PolicyOwned) {
        let rows = rows(policy);
        if self.draft == self.in_force {
            self.draft.clone_from(&rows);
        }
        self.in_force = rows;
    }

    fn edited(&self) -> bool {
        self.draft != self.in_force
    }

    /// "Policy": the rules, and Add rule, Reset to default, Undo, Save policy.
    pub(crate) fn ui(&mut self, ui: &mut Ui, shown: &Shown, asks: &mut Vec<Ask>) {
        let title = if self.edited() { "Policy (edited, not saved)" } else { "Policy" };
        ui.section_header(title, "What agents and tools may do without asking, rule by rule");
        ve_theme::props::hint(
            ui,
            "The first rule matching a call's actor, device and effect decides that effect; the strictest effect \
             decides the call. A call no rule matches is refused. The Agents panel's own commands never wait.",
        );
        let before = self.draft.clone();
        rules(ui, &mut self.draft, &shown.actors);
        let act = self.buttons(ui);
        match act {
            Some(Act::Undo) => {
                if let Some(earlier) = self.undo.pop_back() {
                    self.draft = earlier;
                }
            }
            Some(Act::Save(policy)) => {
                asks.push(Ask {
                    command: Command::SetPolicy(policy),
                    what: "Save the policy".to_owned(),
                });
            }
            None if self.draft != before => {
                if self.undo.len() >= UNDO_MAX {
                    self.undo.pop_front();
                }
                self.undo.push_back(before);
            }
            None => {}
        }
    }

    fn buttons(&mut self, ui: &mut Ui) -> Option<Act> {
        ui.horizontal_wrapped(|ui| {
            let full = self.draft.len() >= POLICY_RULES_MAX;
            let add = ui
                .add_enabled(!full, egui::Button::new("Add rule"))
                .on_hover_text("Adds a rule at the end: every agent, any device, read, Ask. Edit it in its row")
                .on_disabled_hover_text(format!("A policy holds at most {POLICY_RULES_MAX} rules; remove one first"));
            if add.clicked() {
                self.draft.push(Row {
                    actor: ActorMatch::Kind(ActorKind::Agent),
                    device: Device::Any,
                    effects: Effects::READ,
                    decision: Decision::Ask,
                });
            }
            let default = rows(&sw_actors::default_policy());
            let reset = ui
                .add_enabled(self.draft != default, egui::Button::new("Reset to default"))
                .on_hover_text(
                    "Puts the built-in policy in the draft: agents and tools ask before persist, actuate, \
                                reset, destructive and outbound calls. Undo takes it back",
                )
                .on_disabled_hover_text("The draft is the built-in policy already");
            if reset.clicked() {
                self.draft = default;
            }
            let undo = ui
                .add_enabled(!self.undo.is_empty(), egui::Button::new("Undo"))
                .on_hover_text("Takes back the last change to the draft")
                .on_disabled_hover_text("Nothing to undo: the draft has not changed");
            let save = save(ui, &self.draft, self.edited());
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
    let response = ui
        .add_enabled_ui(why_not.is_none(), |ui| {
            ui.primary_button("Save policy", "Puts the draft in force for every call from now on, and keeps it")
        })
        .inner;
    let response = match why_not {
        Some(why) => response.on_disabled_hover_text(why),
        None => response,
    };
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
                return Err(format!("Rule {} names the device \"{role}\": a role is letters, digits and '-'", at + 1));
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

/// The rules, one row each: who, device, effects, decision, and the buttons that move or remove it.
fn rules(ui: &mut Ui, draft: &mut Vec<Row>, actors: &[ActorInfoOwned]) {
    if draft.is_empty() {
        ve_theme::props::notice(ui, Tone::Warn, "No rules: every call of an agent or tool is refused.");
        return;
    }
    let mut moved = None;
    let last = draft.len() - 1;
    // the rules are wider than a side panel: they scroll sideways, the rest of the panel wraps
    ScrollArea::horizontal().id_salt("sw_actors_ui::policy_rules").show(ui, |ui| {
        Grid::new("sw_actors_ui::policy").num_columns(COLUMNS).striped(true).show(ui, |ui| {
            ui.strong("Who").on_hover_text("The actors the rule matches");
            ui.strong("Device").on_hover_text("The devices the rule matches: any, the app itself, or one role");
            ui.strong("Effects").on_hover_text("The effects of a call the rule decides");
            ui.strong("Decision").on_hover_text("What happens to those effects of a matching call");
            ui.strong("Order").on_hover_text("Move a rule up or down, or remove it");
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
}

fn who(ui: &mut Ui, at: usize, row: &mut Row, actors: &[ActorInfoOwned]) {
    ComboBox::from_id_salt(("who", at))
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
        .response
        .on_hover_text("Anyone, every actor of a kind, or one connected actor");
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
        ComboBox::from_id_salt(("device", at))
            .selected_text(shown)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut row.device, Device::Any, "any device");
                ui.selectable_value(&mut row.device, Device::App, "the app");
                ui.selectable_value(&mut row.device, Device::Role(role), "role");
            })
            .response
            .on_hover_text("Any device, the app's own commands, or the device of one role");
        if let Device::Role(role) = &mut row.device {
            ui.add(TextEdit::singleline(role).hint_text("PW-1").char_limit(ROLE_MAX))
                .on_hover_text("The device's role, as it is mounted: letters, digits and '-'");
            if !role_is_valid(role) {
                ui.badge("not a role", Tone::Crit, "A role is 1 to 32 letters, digits and '-'; Save waits for one");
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
        Checklist::from_button(button)
            .ui(ui, |ui| {
                for (bit, name) in Effects::NAMED {
                    let mut on = row.effects.contains(bit);
                    if ui.check(&mut on, name).on_hover_text(text::effect_help(bit)).changed() {
                        row.effects = toggled(row.effects, bit, on);
                    }
                }
            })
            .response
            .on_hover_text(format!("The effects this rule decides: {full}. Open to tick them"))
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
    ComboBox::from_id_salt(("decision", at))
        .selected_text(text::decision(row.decision).0)
        .show_ui(ui, |ui| {
            for d in [Decision::Allow, Decision::Ask, Decision::Refuse] {
                let (name, help) = text::decision(d);
                ui.selectable_value(&mut row.decision, d, name).on_hover_text(help);
            }
        })
        .response
        .on_hover_text(text::decision(row.decision).1);
}

/// A button showing `glyph`, named `name` for screen readers and tests, saying `help` on hover; disabled while
/// `why_not` gives a reason, which it says instead.
fn icon(ui: &mut Ui, glyph: &str, name: &str, help: &str, why_not: Option<&str>) -> Response {
    let enabled = why_not.is_none();
    let response = ui.add_enabled(enabled, egui::Button::new(glyph)).on_hover_text(help);
    let response = match why_not {
        Some(why) => response.on_disabled_hover_text(why),
        None => response,
    };
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, enabled, name));
    response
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
