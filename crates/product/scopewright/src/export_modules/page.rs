//! The list of module programs, each with what it does, how it stands and what it may do.

use super::ask::{Answer, Asking, asked, does, gets, lies, tip};
use super::signed::{self, BY_SIGNATURE};
use super::withdrawn;
use core::time::Duration;
use eventfull_module_api::PermissionKindOwned;
use eventfull_module_host::{Grant, Grants, ModuleFile, PersonsAct, Standing};
use std::sync::{Arc, Mutex, PoisonError};
use sw_across::Across;
use sw_commands::Commands;
use sw_export_programs::{OnPath, Place, ProgramList, ProgramRow, Work};
use ve_basics::fold_rest;
use ve_theme::{ActionButton, Tip, Tone, UiExt as _};

/// Time between two looks at whether the programs are read.
const LOOK_EVERY: Duration = Duration::from_millis(100);
/// Why nothing changes while the folders are read.
const LOOKING: &str = "The programs are being read; it takes a moment";

/// The program the person is asked about, in the window they are asked in. Never saved: a question half answered allows
/// nothing.
type Asked = Arc<Mutex<Option<Asking>>>;

/// What a click on the page asks for.
enum Act {
    Look,
    Ask(Asking),
    TakeBack(String, Grant),
    Forget(String),
    ForgetOthers(Box<ModuleFile>),
    TurnOff(String),
    TurnOn(String),
}

/// The page's body, in any window of the app.
pub(super) fn ui(ctx: &egui::Context, ui: &mut egui::Ui) {
    let Some(commands) = crate::areas::commands(ctx) else {
        ui.label("This window has no session, so it lists no programs.");
        return;
    };
    let asked = ctx.data_mut(|data| data.get_temp_mut_or_default::<Asked>(egui::Id::unique("scopewright::export_modules")).clone());
    let mut asking_now = asked.lock().unwrap_or_else(PoisonError::into_inner);
    let shown = commands.module_programs().programs();
    // A question is about these very files: other ones there now are asked about anew.
    let is_there = |asking: &Asking| shown.programs.iter().any(|row| asking.is_about(row));
    asking_now.take_if(|asking| !is_there(asking));
    if shown.is_looking {
        ctx.request_repaint_after(LOOK_EVERY);
    }
    let off = shown.is_looking.then_some(LOOKING);
    let mut act = head(ui, off);
    told(ui, &shown);
    for (at, row) in shown.programs.iter().enumerate() {
        ui.push_id(("module-program", at), |ui| {
            ui.separator();
            act = program(ui, row).or(act.take());
            let answer = asking_now.as_mut().filter(|asking| asking.is_about(row)).and_then(|asking| asking.ui(ui));
            if let Some(answer) = answer {
                answered(ctx, &commands, (answer, asking_now.take()));
            }
        });
    }
    on_path(ui, &shown.on_path);
    if let Some(act) = act {
        clicked(&commands, act, &mut asking_now);
        Across::of(ctx).wake_all();
    }
}

/// Does what a click asked for. A question goes to `asking_now`, and nothing is allowed before its answer.
fn clicked(commands: &Commands, act: Act, asking_now: &mut Option<Asking>) {
    commands.module_programs().acted();
    match act {
        Act::Look => commands.module_programs().look_again(),
        Act::Ask(asking) => *asking_now = Some(asking),
        Act::TakeBack(module, grant) => commands.module_programs().take_back(module, grant),
        Act::Forget(module) => commands.module_programs().forget(module),
        Act::ForgetOthers(file) => commands.module_programs().forget_others(*file),
        Act::TurnOff(module) => commands.module_programs().turn_off(module),
        Act::TurnOn(module) => turn_on(commands, module),
    }
}

/// What there is to say of `shown` above the list: its notice, and why the list is empty.
fn told(ui: &mut egui::Ui, shown: &ProgramList) {
    if let Some(notice) = &shown.notice {
        ui.horizontal_wrapped(|ui| {
            ui.badge("Notice", Tone::Warn, "Something about the module programs needs you");
            ui.label(notice);
        });
    }
    withdrawn::list(ui, &shown.withdrawn);
    if shown.programs.is_empty() {
        ui.muted_label(if shown.is_looking {
            LOOKING
        } else {
            "No module programs are installed."
        });
    }
}

/// What of the folders of PATH is not in the list, each with the reason, under a fold.
fn on_path(ui: &mut egui::Ui, found: &OnPath) {
    let OnPath { hidden, skipped } = found;
    if !hidden.is_empty() {
        ui.separator();
        let header = format!("Hidden programs on PATH: {}", hidden.len());
        let (header, _) = fold_rest(ui, "export_programs.hidden", header, |ui| {
            for program in hidden {
                ui.label(format!("{} is hidden by {}", program.path, program.by));
            }
        });
        Tip::new("Hidden programs")
            .text("Another program of the same name or id goes before each. The modules folders go before PATH. A click shows them")
            .show(header);
    }
    if !skipped.is_empty() {
        ui.separator();
        let header = format!("Folders of PATH that do not count: {}", skipped.len());
        let (header, _) = fold_rest(ui, "export_programs.skipped", header, |ui| {
            for folder in skipped {
                let name = if folder.folder.is_empty() { "(empty)" } else { &folder.folder };
                ui.label(format!("{name}: {}", folder.why));
            }
        });
        Tip::new("Folders that do not count")
            .text("No program in them is listed as a module, or not all. A click shows the folders and why")
            .show(header);
    }
}

/// Does what the person answered to the question `asked`, which is over with that.
fn answered(ctx: &egui::Context, commands: &Commands, (answer, asked): (Answer, Option<Asking>)) {
    match (answer, asked) {
        (Answer::Allow, Some(asking)) => {
            allow(commands, asking);
            Across::of(ctx).wake_all();
        }
        (Answer::Allow, None) => {}
        (Answer::Not, _) => commands.module_programs().acted(),
    }
}

/// Allows what the person answered with a click on the question's button: the one place that says they did.
fn allow(commands: &Commands, asking: Asking) {
    let (row, grants) = asking.answered();
    commands.module_programs().allow(PersonsAct::by_the_person(), row, grants);
}

/// Lets the signatures of `module` allow it again, by a click on “Turn on”: the one place that says the person did.
fn turn_on(commands: &Commands, module: String) {
    commands.module_programs().turn_on(PersonsAct::by_the_person(), module);
}

/// A line for each program that came into use by its signature or was withdrawn, once each, for the app to tell.
pub(super) fn take_news(commands: &Commands) -> Vec<String> {
    commands.module_programs().take_news()
}

/// What the page is about, and the button that reads the folders again.
fn head(ui: &mut egui::Ui, off: Option<&str>) -> Option<Act> {
    ui.muted_label(
        "A program lies in a folder of its own in “modules”, beside Scopewright or in your Scopewright folder, or it is named \
         scopewright-NAME and lies in a folder of PATH that only you can write to. None is started \
         before you allow it, except those signed by Scopewright, which are allowed until you turn them off. No command of Scopewright \
         changes this list, so no agent and no script can through Scopewright. A program that runs as you, such as an agent with \
         a terminal, can change the files of it.",
    );
    let look = ActionButton::new("Look again", "Reads the folders of module programs, and those of PATH, again").disabled_because(off);
    ui.add(look).clicked().then_some(Act::Look)
}

/// The program of `row`, and what a click on it asks for.
fn program(ui: &mut egui::Ui, row: &ProgramRow) -> Option<Act> {
    let (file, standing) = match &row.module {
        Ok(module) => module,
        Err(why) => {
            ui.horizontal_wrapped(|ui| {
                Tip::new("Program").text(row.path.as_str()).show(ui.label(&row.program));
                ui.badge("Not usable", Tone::Off, "Its files do not read");
            });
            if row.place == Place::Path {
                ui.muted_label(format!("It lies {}", lies(row)));
            }
            ui.label(why);
            let ask = ActionButton::new("Allow…", "Shows what it asks for, before anything is started");
            ui.add(ask.disabled_because(Some("Its files do not say what it does and asks for, so there is nothing to allow")));
            return None;
        }
    };
    let shape = &file.shape;
    let (state, tone, about) = state(row, standing);
    ui.horizontal_wrapped(|ui| {
        Tip::new("Name")
            .text("What the program calls itself; anybody can write any name")
            .show(ui.strong(&shape.label));
        Tip::new("Id")
            .text("The program's id. Look at it: names can look alike")
            .show(ui.monospace(&shape.module));
        ui.badge(state, tone, about);
    });
    let facts = format!("Version {}, licence {}, {}", shape.version, shape.licence, lies(row));
    Tip::new("Program").text(row.path.as_str()).show(ui.muted_label(facts));
    if let Some(why) = &row.refusal {
        ui.label(why);
    }
    withdrawn::said(ui, row);
    signed::said(ui, &row.signature);
    if row.is_listed_for_exports() {
        ui.label("The list still allows its exports, so another version of Scopewright may use them. “Forget” takes that back.");
    }
    let is_allowed = matches!(standing, Standing::Allowed(_) | Standing::Lacking { .. });
    for work in &row.works {
        let why = work.refusal.as_deref().filter(|_| row.refusal.is_none());
        what(ui, work.work, why, is_allowed && row.not_asked().contains(&work.work));
        for takes in &work.takes {
            ui.muted_label(takes);
        }
    }
    let taken = match standing {
        Standing::Allowed(grants) => allowed(ui, (file, grants), row.is_by_signature().then_some(BY_SIGNATURE)),
        _ => None,
    };
    let taken = others(ui, row, file).or(taken);
    let button = |ui: &mut egui::Ui| buttons(ui, row, (file, standing));
    ui.horizontal_wrapped(button).inner.or(taken)
}

/// One thing a program does, and whether it is used for it: not where it can't be, for `why`, nor where the person was not
/// asked about it.
fn what(ui: &mut egui::Ui, work: Work, why: Option<&str>, is_new: bool) {
    ui.horizontal_wrapped(|ui| {
        Tip::new("What it does").text(gets(work)).show(ui.label(does(work)));
        if let Some(why) = why {
            ui.badge(
                "Not usable for this",
                Tone::Off,
                "Scopewright does not use the program for this, whatever you allow",
            );
            ui.muted_label(why);
        } else if is_new {
            ui.badge("New, not used", Tone::Accent, "You were not asked about this when you allowed the program");
        }
    });
}

/// What the badge says of the program of `row`, which stands as `standing` says.
fn state(row: &ProgramRow, standing: &Standing) -> (&'static str, Tone, &'static str) {
    if row.refusal.is_some() {
        return ("Not usable", Tone::Off, "Scopewright does not use this program, whatever you allow");
    }
    if row.is_barred() {
        return (
            "Not started",
            Tone::Warn,
            "Scopewright withdrew it. It starts only if you allow it by hand from now on",
        );
    }
    match standing {
        Standing::New | Standing::Overlapping { .. } => ("New, not started", Tone::Accent, "You have not allowed what it does here"),
        Standing::Changed { .. } => (
            "Changed, not started",
            Tone::Warn,
            "You allowed a program of this id with other files; these are new",
        ),
        Standing::Lacking { .. } => ("Not started", Tone::Warn, "It can't work without a permission you took back"),
        Standing::Allowed(_) => ("Allowed", Tone::Good, "It is started when what it does is needed"),
    }
}

/// What the program of `file` has of what it asks for, each with a button that takes it back, off for the reason `off`.
fn allowed(ui: &mut egui::Ui, (file, grants): (&ModuleFile, &Grants), off: Option<&str>) -> Option<Act> {
    let asked_for = file.shape.needs.permissions.iter().filter(|permission| grants.covers(&permission.kind));
    let given = asked_for.filter_map(|permission| Some((asked(&permission.kind), tip(&permission.kind), grant(&permission.kind)?)));
    let everything = grants.unprotected.then(|| {
        (
            "Reach everything you can".to_owned(),
            "This system can't keep it out of your files",
            Grant::Unprotected,
        )
    });
    let mut taken = None;
    for (at, (what, about, grant)) in given.chain(everything).enumerate() {
        ui.push_id(("grant", at), |ui| {
            ui.horizontal_wrapped(|ui| {
                Tip::new("Allowed").text(about).show(ui.label(&what));
                let button = ActionButton::new("Take back", format!("{what}: not from the program's next start on")).disabled_because(off);
                if ui.add(button).clicked() {
                    taken = Some(Act::TakeBack(file.shape.module.clone(), grant));
                }
            });
        });
    }
    taken
}

/// How many other versions of the program of `file` may run too, with a button that takes them back; nothing where none may.
fn others(ui: &mut egui::Ui, row: &ProgramRow, file: &ModuleFile) -> Option<Act> {
    let others = row.others.get();
    if others == 0 {
        return None;
    }
    let what = if others == 1 {
        "1 other version is allowed too".to_owned()
    } else {
        format!("{others} other versions are allowed too")
    };
    let row = ui.horizontal_wrapped(|ui| {
        Tip::new("Other versions")
            .text("Versions with other files that you allowed, such as older ones. If their files come back, they start without a question")
            .show(ui.label(what));
        let button = ActionButton::new("Forget the others", "Other versions ask again; what this one may stays");
        ui.add(button).clicked()
    });
    row.inner.then(|| Act::ForgetOthers(Box::new(file.clone())))
}

/// The grant that `kind` asks for; `None` for what is never granted.
fn grant(kind: &PermissionKindOwned) -> Option<Grant> {
    match kind {
        PermissionKindOwned::Memory(_) => Some(Grant::Memory),
        PermissionKindOwned::TemporaryFiles(_) => Some(Grant::TemporaryFiles),
        PermissionKindOwned::Gpu => Some(Grant::Gpu),
        PermissionKindOwned::Network => Some(Grant::Network),
        PermissionKindOwned::Opener(opener) => Some(Grant::Opener(opener.clone())),
        PermissionKindOwned::Device(_) | PermissionKindOwned::Newer(_) => None,
    }
}

/// The buttons under the program of `row`: to be asked about it, off where it can't be used, to forget it, and to turn a signed
/// one off or on. What a signature allows is turned off first: then the person answers as for any other program.
fn buttons(ui: &mut egui::Ui, row: &ProgramRow, (file, standing): (&ModuleFile, &Standing)) -> Option<Act> {
    let by_signature = row.is_by_signature().then_some(BY_SIGNATURE);
    let ask = match standing {
        Standing::Allowed(_) if !row.not_asked().is_empty() => {
            ActionButton::new("Allow…", "Shows what it does that you were not asked about, and what it asks for")
        }
        Standing::Allowed(_) => ActionButton::new("Change…", "Shows what it asks for, to allow more or less of it"),
        _ => ActionButton::new("Allow…", "Shows what it asks for, before anything is started"),
    };
    let ask = ui
        .add(ask.disabled_because(row.refusal.as_deref().or(by_signature)))
        .clicked()
        .then(|| Asking::new(row).map(Act::Ask))
        .flatten();
    let why = by_signature.or((!row.is_known()).then_some("You have not allowed it"));
    let forget = ActionButton::new("Forget", "Takes back all you allowed of this id; the program is new again").disabled_because(why);
    let forget = ui.add(forget).clicked().then(|| Act::Forget(file.shape.module.clone()));
    let turned = signed::switch(ui, &row.signature).map(|turned| match turned {
        signed::Turned::Off => Act::TurnOff(file.shape.module.clone()),
        signed::Turned::On => Act::TurnOn(file.shape.module.clone()),
    });
    turned.or(forget).or(ask)
}
