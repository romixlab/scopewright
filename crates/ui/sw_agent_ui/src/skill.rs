//! The skill for coding agents (AI-47): what an install would write and where, the button that does it, and the removal.
//!
//! The folders it writes into steer the person's other agents. So what will be written stands above the button, and the
//! click on it is the one place in the window that makes a [PersonsHand]. No command of the app reaches it.

use egui::Ui;
use sw_across::Across;
use sw_agent_skill::{Look, PersonsHand, Skill, SkillError, Spot, State, Step};
use sw_commands::Commands;
use sw_panels::{Api, Failed};
use ve_basics::calls::im_promise::Promise;
use ve_theme::{ActionButton, ConfirmButton, Tip, Tone, UiExt as _, props};

/// Why the buttons are off while the folders are read or written.
const WORKING: &str = "The folders are being read; it takes a moment";

/// The panel, once for all windows of the app.
#[derive(Default)]
enum Held {
    /// The app gave none.
    #[default]
    None,
    /// A window draws it right now.
    Out,
    Here(Box<SkillPanel>),
}

/// What the work off the UI's thread found, and what it did before.
struct Worked {
    /// A line for each place that was to change.
    did: Vec<String>,
    /// Something failed.
    is_failed: bool,
    look: Result<Look, String>,
}

/// What a click asks for.
enum Act {
    Look,
    /// To install what this look showed.
    Install(PersonsHand, Look),
    /// To take away what this look showed.
    Remove(PersonsHand, Look),
}

/// The skill, how it stands in the folders of the agents, and its buttons.
pub struct SkillPanel {
    /// The skill, or why there is none to install.
    skill: Result<Skill, String>,
    commands: Commands,
    api: Api,
    /// How the places stood at the last look; `None` before it.
    look: Option<Result<Look, String>>,
    /// What the last click did.
    did: Vec<String>,
    is_failed: bool,
    job: Option<Promise<Worked, Failed>>,
}

impl SkillPanel {
    /// The windows of the app of `ctx` offer `skill`, or say why there is none. The work runs on the pool of `commands`.
    pub fn keep(ctx: &egui::Context, skill: Result<Skill, String>, (commands, api): (Commands, Api)) {
        let panel = Self {
            skill,
            commands,
            api,
            look: None,
            did: Vec::new(),
            is_failed: false,
            job: None,
        };
        Across::of(ctx).with(|held: &mut Held| *held = Held::Here(Box::new(panel)));
    }

    /// Draws it; `false` where the app was given none.
    pub fn show(ctx: &egui::Context, ui: &mut Ui) -> bool {
        // taken out while it draws: what it calls may ask for what the windows share
        let across = Across::of(ctx);
        let take = |held: &mut Held| {
            let left = if matches!(held, Held::None) { Held::None } else { Held::Out };
            core::mem::replace(held, left)
        };
        let mut panel = match across.show(ctx, take) {
            Held::None => return false,
            Held::Out => {
                ctx.request_repaint();
                return true;
            }
            Held::Here(panel) => panel,
        };
        let has_acted = panel.ui(ui);
        across.with(|held: &mut Held| *held = Held::Here(panel));
        if has_acted {
            across.wake_all();
        }
        true
    }

    /// Draws it below the programs of an agent tile's start page, where the app has it.
    pub(crate) fn on_start_page(ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        Self::show(&ctx, ui);
    }

    /// Draws the skill; whether something changed that other windows show too.
    fn ui(&mut self, ui: &mut Ui) -> bool {
        let has_news = self.poll();
        ui.section_header("Skill for coding agents", "What Scopewright tells the agents of this PC about itself");
        ui.muted_label(
            "A short text that tells a coding agent when Scopewright helps and how to ask it. Your agents read it in their own folders. \
             Installed, it stays at the release you use. Nothing is written before you click, and nothing that Scopewright did not make is changed.",
        );
        if let Err(why) = &self.skill {
            let install = ActionButton::new("Install the skill", "Puts the skill into the folders your agents read");
            ui.add(install.disabled_because(Some(why.as_str())));
            ui.muted_label(why.as_str());
            return has_news;
        }
        if self.look.is_none() && self.job.is_none() {
            self.start(Act::Look);
        }
        let act = match &self.look {
            None => {
                ui.muted_label(WORKING);
                None
            }
            Some(Err(why)) => {
                props::notice(ui, Tone::Warn, why.as_str());
                None
            }
            Some(Ok(look)) => {
                places(ui, look);
                buttons(ui, look, self.job.is_some())
            }
        };
        let again = ActionButton::new("Look at the folders again", "Reads how the places stand now, such as after you moved a folder away");
        let has_again = ui.add(again.disabled_because(self.job.is_some().then_some(WORKING))).clicked();
        for line in &self.did {
            props::notice(ui, if self.is_failed { Tone::Warn } else { Tone::Neutral }, line.as_str());
        }
        let Some(act) = act.or(has_again.then_some(Act::Look)) else {
            return has_news;
        };
        self.start(act);
        true
    }

    /// Does `act` off the UI's thread, then looks at the places.
    fn start(&mut self, act: Act) {
        let Ok(skill) = self.skill.clone() else { return };
        self.did.clear();
        let commands = self.commands.clone();
        self.job = Some(sw_panels::spawn(&self.api, "agents.skill", move |_caller| async move {
            Ok(commands.blocking("sw-agent-skill", move || work(&skill, act)).await?)
        }));
    }

    /// Takes in what the work found; whether it did.
    fn poll(&mut self) -> bool {
        let Some(worked) = self.job.as_mut().and_then(Promise::take) else {
            return false;
        };
        self.job = None;
        match worked {
            Ok(Worked { did, is_failed, look }) => (self.did, self.is_failed, self.look) = (did, is_failed, Some(look)),
            Err(why) => self.look = Some(Err(format!("The folders of your agents were not read: {why}"))),
        }
        true
    }
}

/// Does `act`, then looks at the places.
fn work(skill: &Skill, act: Act) -> Worked {
    let done = match act {
        Act::Look => Ok(Vec::new()),
        Act::Install(hand, look) => skill.install(&hand, &look),
        Act::Remove(hand, look) => skill.remove(&hand, &look),
    };
    let (did, is_failed) = told(&done);
    Worked {
        did,
        is_failed,
        look: skill.look().map_err(|error| error.to_string()),
    }
}

/// A line for each of the steps `done`, and whether something failed.
fn told(done: &Result<Vec<Step>, SkillError>) -> (Vec<String>, bool) {
    match done {
        Ok(steps) => (steps.iter().map(Step::told).collect(), steps.iter().any(|step| step.done.is_err())),
        Err(error) => (vec![error.to_string()], true),
    }
}

/// Each place with its path, how it stands and what an install does there.
fn places(ui: &mut Ui, look: &Look) {
    match &look.offer {
        Ok(offer) => {
            ui.horizontal_wrapped(|ui| {
                ui.muted_label(format!("The skill of release {}:", offer.release));
                path(ui, &offer.folder.display().to_string(), "the skill in the release", "Copy the skill's path");
            });
        }
        Err(why) => {
            props::notice(ui, Tone::Neutral, why.as_str());
        }
    }
    for spot in &look.spots {
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            Tip::new("Agents").text("Who reads the skill in this folder").show(ui.strong(spot.reader.name()));
            let (state, tone, about) = badge(spot);
            ui.badge(state, tone, about);
        });
        ui.horizontal_wrapped(|ui| {
            let copy = format!("Copy the path for {}", spot.reader.name());
            path(ui, &spot.path.display().to_string(), "where these agents look for the skill", &copy);
        });
        ui.label(look.told(spot));
    }
}

/// The path `text`, which is `what`, with a button named `copy` that copies it.
fn path(ui: &mut Ui, text: &str, what: &str, copy: &str) {
    Tip::new("Path").text(format!("This is {what}")).show(ui.monospace(text));
    if ui
        .add(ActionButton::new(copy, "Puts this path on the clipboard, to look there or to link it yourself"))
        .clicked()
    {
        ui.ctx().copy_text(text.to_owned());
    }
}

/// The state of `spot` in a word, its colour, and what the word says.
fn badge(spot: &Spot) -> (&'static str, Tone, &'static str) {
    match &spot.state {
        State::Free { .. } => ("Not installed", Tone::Off, "Nothing is there"),
        State::Made { is_current: true, .. } => ("Installed", Tone::Good, "Scopewright made it, and it is of this release"),
        State::Made { is_current: false, .. } => ("Another release", Tone::Warn, "Scopewright made it, of another release than this one"),
        State::Foreign(_) => ("Not Scopewright's", Tone::Warn, "Somebody else put something there; Scopewright leaves it alone"),
        State::NotSetUp(_) => ("Not set up", Tone::Off, "This agent has no folder on this PC"),
        State::Closed(_) => ("Closed", Tone::Warn, "Scopewright cannot or will not write there"),
    }
}

/// The buttons that write; what a click on one asks for. They do what `look` says above them, or nothing.
fn buttons(ui: &mut Ui, look: &Look, is_working: bool) -> Option<Act> {
    let working = is_working.then(|| WORKING.to_owned());
    ui.separator();
    ui.horizontal_wrapped(|ui| {
        let install = ActionButton::new("Install the skill", "Writes what is said above at each place, and nothing else");
        let no_install = working.clone().or_else(|| look.no_install());
        let is_install = ui.add(install.primary().disabled_because(no_install)).clicked();
        let no_remove = working.or_else(|| look.no_remove().map(str::to_owned));
        let remove = ConfirmButton::new("remove-agent-skill", "Remove the skill…", "Takes away what Scopewright put there; it asks first")
            .question("Take the skill away from your agents?")
            .confirm("Confirm remove", "Takes away what Scopewright made, and nothing else")
            .disabled_because(no_remove)
            .show(ui);
        // the one place in the window that says the person did it
        let act: fn(PersonsHand, Look) -> Act = if is_install {
            Act::Install
        } else if remove.confirmed {
            Act::Remove
        } else {
            return None;
        };
        Some(act(PersonsHand::at_the_window(), look.clone()))
    })
    .inner
}
