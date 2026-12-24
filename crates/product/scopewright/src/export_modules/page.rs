//! The list of export programs, each with how it stands and what it may do.

use super::ask::{Answer, Asking, asked, tip};
use core::time::Duration;
use eventfull_module_api::PermissionKindOwned;
use eventfull_module_host::{Grant, Grants, ModuleFile, PersonsAct, Place, Standing};
use std::sync::{Arc, Mutex, PoisonError};
use sw_commands::{Commands, ExportProgramRow};
use ve_theme::{ActionButton, Tip, Tone, UiExt as _};

/// Time between two looks at whether the programs are read.
const LOOK_EVERY: Duration = Duration::from_millis(100);
/// Why nothing changes while the folders are read.
const LOOKING: &str = "The programs are being read; it takes a moment";

/// What the page keeps between frames. Never saved: a question half answered allows nothing.
struct Kept {
    commands: Commands,
    /// The program the person is asked about.
    asking: Option<Asking>,
}

type Shared = Arc<Mutex<Kept>>;

fn key() -> egui::Id {
    egui::Id::new("scopewright::export_modules")
}

/// Keeps `commands` in `ctx` for the page.
pub(super) fn keep(ctx: &egui::Context, commands: Commands) {
    let shared: Shared = Arc::new(Mutex::new(Kept { commands, asking: None }));
    ctx.data_mut(|data| data.insert_temp(key(), shared));
}

/// What a click on the page asks for.
enum Act {
    Look,
    Ask(Asking),
    TakeBack(String, Grant),
    Forget(String),
}

/// The page's body, with what [keep] left in `ctx`.
pub(super) fn ui(ctx: &egui::Context, ui: &mut egui::Ui) {
    let Some(shared) = ctx.data(|data| data.get_temp::<Shared>(key())) else {
        ui.label("This window has no session, so it lists no programs.");
        return;
    };
    let mut kept = shared.lock().unwrap_or_else(PoisonError::into_inner);
    let kept = &mut *kept;
    let shown = kept.commands.export_programs();
    // A question is about these very files: other ones there now are asked about anew.
    let is_there = |asking: &Asking| shown.programs.iter().any(|row| row.module.as_ref().is_ok_and(|(file, _)| file == asking.file()));
    kept.asking.take_if(|asking| !is_there(asking));
    if shown.is_looking {
        ctx.request_repaint_after(LOOK_EVERY);
    }
    let off = shown.is_looking.then_some(LOOKING);
    let mut act = head(ui, off);
    if let Some(notice) = &shown.notice {
        ui.horizontal_wrapped(|ui| {
            ui.badge("Notice", Tone::Warn, "Something about the export programs needs you");
            ui.label(notice);
        });
    }
    if shown.programs.is_empty() {
        ui.muted_label(if shown.is_looking {
            LOOKING
        } else {
            "No export programs are installed."
        });
    }
    for (at, row) in shown.programs.iter().enumerate() {
        ui.push_id(("export-program", at), |ui| {
            ui.separator();
            act = program(ui, row, off).or(act.take());
            let is_asked = |asking: &&mut Asking| row.module.as_ref().is_ok_and(|(file, _)| file == asking.file());
            let answer = kept.asking.as_mut().filter(is_asked).and_then(|asking| asking.ui(ui, off));
            match answer {
                Some(Answer::Allow) => {
                    if let Some(asking) = kept.asking.take() {
                        allow(&kept.commands, asking);
                    }
                }
                Some(Answer::Not) => kept.asking = None,
                None => {}
            }
        });
    }
    match act {
        Some(Act::Look) => kept.commands.look_for_export_programs(),
        Some(Act::Ask(asking)) => kept.asking = Some(asking),
        Some(Act::TakeBack(module, grant)) => kept.commands.take_back_from_export_program(module, grant),
        Some(Act::Forget(module)) => kept.commands.forget_export_program(module),
        None => return,
    }
    ctx.request_repaint();
}

/// Allows what the person answered with a click on the question's button: the one place that says they did.
fn allow(commands: &Commands, asking: Asking) {
    let (file, grants) = asking.answered();
    commands.allow_export_program(PersonsAct::by_the_person(), file, grants);
}

/// What the page is about, and the button that reads the folders again.
fn head(ui: &mut egui::Ui, off: Option<&str>) -> Option<Act> {
    ui.muted_label(
        "A program lies in a folder of its own in “modules”, beside Scopewright or in your Scopewright folder. None is started \
         before you allow it. Agents and scripts see this list and can't change it.",
    );
    let look = ActionButton::new("Look again", "Reads the folders of export programs again").disabled_because(off);
    ui.add(look).clicked().then_some(Act::Look)
}

/// The program of `row`, and what a click on it asks for.
fn program(ui: &mut egui::Ui, row: &ExportProgramRow, off: Option<&str>) -> Option<Act> {
    let (file, standing) = match &row.module {
        Ok(module) => module,
        Err(why) => {
            ui.horizontal_wrapped(|ui| {
                Tip::new("Program").text(row.path.as_str()).show(ui.label(&row.program));
                ui.badge("Not usable", Tone::Off, "Its files do not read");
            });
            ui.label(why);
            return None;
        }
    };
    let shape = &file.shape;
    let (state, tone, about) = state(standing, row.refusal.is_some());
    ui.horizontal_wrapped(|ui| {
        Tip::new("Name")
            .text("What the program calls itself; anybody can write any name")
            .show(ui.strong(&shape.label));
        Tip::new("Id")
            .text("The program's id. Look at it: names can look alike")
            .show(ui.monospace(&shape.module));
        ui.badge(state, tone, about);
    });
    let place = match row.place {
        Place::App => "beside Scopewright",
        Place::Person => "in your Scopewright folder",
    };
    let facts = format!("Version {}, licence {}, {place}", shape.version, shape.licence);
    Tip::new("Program").text(row.path.as_str()).show(ui.muted_label(facts));
    if let Some(why) = &row.refusal {
        ui.label(why);
    }
    let taken = match standing {
        Standing::Allowed(grants) => allowed(ui, file, grants, off),
        _ => None,
    };
    let button = |ui: &mut egui::Ui| buttons(ui, (file, standing), row.refusal.as_deref().or(off), off);
    ui.horizontal_wrapped(button).inner.or(taken)
}

/// What the badge says of `standing`, or of a program that is not usable.
fn state(standing: &Standing, is_refused: bool) -> (&'static str, Tone, &'static str) {
    if is_refused {
        return ("Not usable", Tone::Off, "Scopewright does not use this program, whatever you allow");
    }
    match standing {
        Standing::New | Standing::Overlapping { .. } => ("New, not started", Tone::Accent, "You have not allowed this program"),
        Standing::Changed { .. } => (
            "Changed, not started",
            Tone::Warn,
            "You allowed a program of this id with other files; these are new",
        ),
        Standing::Lacking { .. } => ("Not started", Tone::Warn, "It can't work without a permission you took back"),
        Standing::Allowed(_) => ("Allowed", Tone::Good, "Its formats are offered at an export"),
    }
}

/// What the program of `file` has of what it asks for, each with a button that takes it back.
fn allowed(ui: &mut egui::Ui, file: &ModuleFile, grants: &Grants, off: Option<&str>) -> Option<Act> {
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

/// The grant that `kind` asks for; `None` for what is never granted.
fn grant(kind: &PermissionKindOwned) -> Option<Grant> {
    match kind {
        PermissionKindOwned::Memory(_) => Some(Grant::Memory),
        PermissionKindOwned::TemporaryFiles(_) => Some(Grant::TemporaryFiles),
        PermissionKindOwned::Gpu => Some(Grant::Gpu),
        PermissionKindOwned::Network => Some(Grant::Network),
        PermissionKindOwned::Device(_) | PermissionKindOwned::Newer(_) => None,
    }
}

/// The buttons under a program: to be asked about it, off for `no_ask`, and to forget it, off for `no_forget`.
fn buttons(ui: &mut egui::Ui, (file, standing): (&ModuleFile, &Standing), no_ask: Option<&str>, no_forget: Option<&str>) -> Option<Act> {
    let ask = match standing {
        Standing::Allowed(_) => ActionButton::new("Change…", "Shows what it asks for, to allow more or less of it"),
        _ => ActionButton::new("Allow…", "Shows what it asks for, before anything is started"),
    };
    let ask = ui
        .add(ask.disabled_because(no_ask))
        .clicked()
        .then(|| Act::Ask(Asking::new(file.clone(), standing)));
    let known = matches!(standing, Standing::Allowed(_) | Standing::Lacking { .. } | Standing::Changed { .. });
    let why = no_forget.or((!known).then_some("You have not allowed it"));
    let forget = ActionButton::new("Forget", "Takes back all you allowed of this id; the program is new again").disabled_because(why);
    ui.add(forget).clicked().then(|| Act::Forget(file.shape.module.clone())).or(ask)
}
