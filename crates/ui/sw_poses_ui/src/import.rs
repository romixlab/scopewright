//! The window that shows a robot or a mesh of this computer before the project takes it in: what is in it, what is left out, and
//! the unit and the up axis of a mesh whose file does not say them.

use crate::putting;
use egui::{Context, ScrollArea, TextEdit, Ui};
use std::collections::VecDeque;
use std::sync::Arc;
use sw_api::Caller;
use sw_api_types::SessionId;
use sw_commands::Commands;
use sw_imports::{FileBytes as _, From as Picked};
use sw_mesh::{Unit, UpAxis};
use sw_panels::{Api, Failed, notice};
use sw_poses::import::{Holds, IMPORT_BYTES_MAX, ImportError, Look, Said, look};
use sw_robot::{FilePath, MemoryFolder};
use ve_basics::calls::im_promise::{Promise, Spec};
use ve_theme::{ActionButton, Tip, Tone, UiExt as _};
use ww_si::Bytes;

/// Most files that wait for the window.
const WAITING_MAX: usize = 32;
/// How high the list of what is left out is at most, in points.
const LEFT_OUT_HEIGHT: f32 = 120.0;
/// How wide the window is at first, in points.
const WIDTH: f32 = 420.0;
/// Why a robot that names files is not taken in on the web.
const ONLY_THE_FILE: &str = "The robot names files beside it, and a page reads only the file that was picked. The desktop app takes \
                             in the whole folder.";

/// Where an import is.
enum Stage {
    /// The file is read.
    Looking(Promise<Look, Failed>),
    /// The person decides.
    Shown(Arc<Look>),
    /// The files go into the project.
    Taking(Arc<Look>, Promise<Option<Failed>, Failed>),
    /// The file was not read.
    Failed(String),
}

/// One file on its way into the project.
struct Import {
    /// The name of its file, for the title and the notices.
    file: String,
    /// The project it is for: the one in front as it was picked.
    project: SessionId,
    stage: Stage,
    /// The name in the project, as the person types it.
    name: String,
    said: Said,
    /// Why it was not taken in.
    refused: Option<String>,
}

/// What the person did in the window.
enum Went {
    On,
    Closed,
    /// It is in the project; with why its view did not open, if so.
    TakenIn(Option<Failed>),
}

/// The robots and meshes on their way into the projects of a window, one shown at a time.
pub struct ModelImports {
    api: Api,
    commands: Commands,
    waiting: VecDeque<Picked>,
    now: Option<Import>,
}

/// Reads `picked` and what it names. It may wait for the disk.
fn read(picked: &Picked) -> Result<Look, String> {
    match picked {
        #[cfg(not(target_arch = "wasm32"))]
        Picked::Disk(path) => sw_poses::import::look_on_disk(path).map_err(|why| why.to_string()),
        Picked::Held(file) => {
            if file.size() > IMPORT_BYTES_MAX {
                return Err(format!("the file is larger than {IMPORT_BYTES_MAX}"));
            }
            let most = Bytes::new(u32::try_from(IMPORT_BYTES_MAX.get()).unwrap_or(u32::MAX));
            let bytes = file.head(most).map_err(|why| why.to_string())?;
            let path = FilePath::new(file.name()).map_err(|why| ImportError::Name(why).to_string())?;
            let mut folder = MemoryFolder::new(None);
            folder.put(path.clone(), bytes);
            look(&folder, &path).map_err(|why| why.to_string())
        }
    }
}

/// The name of the file `picked`.
fn name_of(picked: &Picked) -> String {
    let name = match picked {
        #[cfg(not(target_arch = "wasm32"))]
        Picked::Disk(path) => path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned(),
        Picked::Held(file) => file.name().to_owned(),
    };
    sw_panels::shown_name(&name)
}

/// Why `look` is not taken in, on the web where `is_page`; `None` where it can be.
fn blocked(look: &Look, is_page: bool) -> Option<&'static str> {
    (is_page && look.missing().next().is_some()).then_some(ONLY_THE_FILE)
}

/// What `call` gave, once; `None` while it runs.
fn ended<T>(call: &mut Promise<T, Failed>) -> Option<Result<T, String>> {
    if call.is_waiting() {
        return None;
    }
    let answer = call.take().map(|answer| answer.map_err(|why| why.to_string()));
    Some(answer.unwrap_or_else(|| Err("it ended without an answer".to_owned())))
}

impl ModelImports {
    /// The imports of a window whose panels call through `api`.
    pub fn new(api: Api, commands: Commands) -> Self {
        Self { api, commands, waiting: VecDeque::new(), now: None }
    }

    /// Shows `picked`, after those that wait already.
    pub fn open(&mut self, ctx: &Context, picked: Picked) {
        if self.waiting.len() >= WAITING_MAX {
            let text = format!("{}: more than {WAITING_MAX} files wait for the import window", name_of(&picked));
            notice::raise(ctx, "A model was not imported", text);
            return;
        }
        self.waiting.push_back(picked);
    }

    /// Draws the window while a file is in it. Call it once per frame.
    pub fn ui(&mut self, ctx: &Context) {
        if self.now.is_none()
            && let Some(picked) = self.waiting.pop_front()
        {
            self.now = Some(self.begin(picked));
        }
        let project = self.commands.focused();
        // it waits for its own project to be in front again: a call goes to the one that is
        let Some(import) = self.now.as_mut().filter(|import| import.project == project) else {
            return;
        };
        match import.window(ctx, (&self.api, &self.commands)) {
            Went::On => {}
            Went::Closed => self.now = None,
            Went::TakenIn(hidden) => {
                let hidden = hidden.map(|why| format!(". Its view did not open: {why}")).unwrap_or_default();
                notice::raise(ctx, "Imported", format!("{} is in the project as {}{hidden}", import.file, import.name));
                self.now = None;
            }
        }
    }

    fn begin(&self, picked: Picked) -> Import {
        let (file, commands) = (name_of(&picked), self.commands.clone());
        let picked = Arc::new(picked);
        let call = move |_: Caller| {
            let (commands, picked) = (commands.clone(), Arc::clone(&picked));
            async move {
                let read = commands.blocking("sw-robot-look", move || read(&picked)).await;
                read.map_err(Failed::from)?.map_err(Failed::new)
            }
        };
        Import {
            file,
            project: self.commands.focused(),
            stage: Stage::Looking(sw_panels::run(&self.api, Spec::read("poses.look"), call)),
            name: String::new(),
            said: Said::default(),
            refused: None,
        }
    }
}

impl Import {
    /// Takes the answer the stage waits for.
    fn follow(&mut self) -> Went {
        match &mut self.stage {
            Stage::Looking(reading) => match ended(reading) {
                Some(Ok(look)) => {
                    self.name.clone_from(&look.name);
                    self.stage = Stage::Shown(Arc::new(look));
                }
                Some(Err(why)) => self.stage = Stage::Failed(why),
                None => {}
            },
            Stage::Taking(look, taking) => {
                let Some(taken) = ended(taking) else { return Went::On };
                let look = Arc::clone(look);
                match taken {
                    Ok(hidden) => return Went::TakenIn(hidden),
                    Err(why) => self.refused = Some(why),
                }
                self.stage = Stage::Shown(look);
            }
            Stage::Shown(_) | Stage::Failed(_) => {}
        }
        Went::On
    }

    fn window(&mut self, ctx: &Context, by: (&Api, &Commands)) -> Went {
        if let Went::TakenIn(hidden) = self.follow() {
            return Went::TakenIn(hidden);
        }
        let mut is_open = true;
        let title = format!("Import {}", self.file);
        let window = egui::Window::new(title).id(egui::Id::unique("robot.import")).open(&mut is_open);
        let window = window.collapsible(false).default_width(WIDTH);
        let went = window.show(ctx, |ui| self.ui(ui, by)).and_then(|shown| shown.inner);
        let is_taking = matches!(self.stage, Stage::Taking(..));
        // what goes into the project already is not left halfway
        if !is_open && !is_taking {
            Went::Closed
        } else {
            went.unwrap_or(Went::On)
        }
    }

    fn ui(&mut self, ui: &mut Ui, by: (&Api, &Commands)) -> Went {
        let look = match &self.stage {
            Stage::Looking(_) => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Reading the file and what it names.");
                });
                return cancel(ui, None);
            }
            Stage::Failed(why) => {
                ve_theme::props::notice(ui, Tone::Crit, format!("It does not read: {why}"));
                return cancel(ui, None);
            }
            Stage::Shown(look) | Stage::Taking(look, _) => Arc::clone(look),
        };
        holds(ui, &look, &mut self.said);
        left_out(ui, &look);
        ui.horizontal(|ui| {
            let label = ui.label("Name");
            let field = ui.add(TextEdit::singleline(&mut self.name).desired_width(220.0)).labelled_by(label.id);
            let about = "The name of the robot in the project: of the folder with its files, files/models/NAME, and of its pose set";
            Tip::new("Name").text(about).show(field);
        });
        ui.muted_label("The files are copied into the project. The folder they come from stays as it is.");
        if let Some(why) = &self.refused {
            ve_theme::props::notice(ui, Tone::Crit, format!("Not imported: {why}"));
        }
        self.buttons(ui, &look, by)
    }

    fn buttons(&mut self, ui: &mut Ui, look: &Arc<Look>, (api, commands): (&Api, &Commands)) -> Went {
        let is_taking = matches!(self.stage, Stage::Taking(..));
        let name = self.name.trim().to_owned();
        let why = if is_taking {
            Some("The files are on their way into the project.".to_owned())
        } else {
            let why = blocked(look, cfg!(target_arch = "wasm32")).map(str::to_owned);
            why.or_else(|| commands.takes_robot(&name).err().map(|why| why.to_string()))
        };
        ui.horizontal(|ui| {
            let about = "Copies the files into the project and opens the robot. An undo takes back each file.";
            if ui.add(ActionButton::new("Import", about).primary().disabled_because(why.clone())).clicked() {
                let said = self.said;
                self.name.clone_from(&name);
                self.refused = None;
                let taken = Arc::clone(look);
                let taking =
                    sw_panels::spawn(
                        api,
                        "poses.import",
                        move |caller| async move { putting::take_in(&caller, &taken, (&name, said)).await },
                    );
                self.stage = Stage::Taking(Arc::clone(look), taking);
            }
            if is_taking {
                ui.spinner();
            }
            let went = cancel(ui, is_taking.then_some("The files are on their way into the project."));
            if let (Some(why), false) = (why, is_taking) {
                ui.muted_label(why);
            }
            went
        })
        .inner
    }
}

fn cancel(ui: &mut Ui, why: Option<&str>) -> Went {
    let button = ActionButton::new("Cancel", "Closes this window and imports nothing").disabled_because(why);
    if ui.add(button).clicked() { Went::Closed } else { Went::On }
}

/// What is in the file, and the choices for a mesh whose file does not make them.
fn holds(ui: &mut Ui, look: &Look, said: &mut Said) {
    let mut line = |name: &str, value: String, about: &str| {
        ui.horizontal(|ui| {
            ui.muted_label(name);
            Tip::new(name).value(value.as_str()).text(about).show(ui.label(&value));
        });
    };
    match look.holds {
        Holds::Robot { parts, joints } => {
            line("Parts", parts.get().to_string(), "The stiff parts of the robot");
            line("Joints", joints.get().to_string(), "The joints that move; each can be bound to a track");
        }
        Holds::Mesh { .. } => line("Holds", "one mesh, no joints".to_owned(), "It is taken in as a robot of one part"),
    }
    line(
        "Triangles",
        look.triangles.get().to_string(),
        "Of its meshes together; boxes and other plain shapes have none",
    );
    line("Size", look.size().to_string(), "The file and all it names, as they are copied");
    match look.holds {
        Holds::Robot { .. } => {
            let about = "A robot file counts in metres and radians with Z up; where it says other units they are taken";
            line("Unit and up axis", "as the robot file says".to_owned(), about);
        }
        Holds::Mesh { unit, up, extent } => {
            choice_of_unit(ui, unit, said);
            choice_of_up(ui, up, said);
            let sides = extent.sides_in(unit.unwrap_or(said.unit)).map(|side| format!("{:.1}", side.get() * 1_000.0));
            let size = format!("{} mm", sides.join(" × "));
            ui.horizontal(|ui| {
                ui.muted_label("Box around it");
                let about = "Along X, Y and Z of the file, in the unit above. Check it: a wrong unit makes it 1000 times too large.";
                Tip::new("Box around it").value(size.as_str()).text(about).show(ui.label(&size));
            });
        }
    }
}

fn choice_of_unit(ui: &mut Ui, unit: Option<Unit>, said: &mut Said) {
    ui.horizontal(|ui| {
        ui.muted_label("Unit");
        if let Some(unit) = unit {
            let name = unit.symbol().map_or_else(|| format!("{} m", unit.length().get()), str::to_owned);
            Tip::new("Unit").value(name.as_str()).text("The file says it").show(ui.label(&name));
            return;
        }
        for unit in Unit::NAMED {
            let name = unit.symbol().unwrap_or_default();
            let button = ui.add(egui::Button::selectable(said.unit == unit, name));
            if Tip::new(name)
                .text("The file does not say its unit: 1 of its numbers is so long")
                .show(button)
                .clicked()
            {
                said.unit = unit;
            }
        }
    });
}

fn choice_of_up(ui: &mut Ui, up: Option<UpAxis>, said: &mut Said) {
    ui.horizontal(|ui| {
        ui.muted_label("Up axis");
        let axes = [(UpAxis::X, "X up"), (UpAxis::Y, "Y up"), (UpAxis::Z, "Z up")];
        if let Some((_, name)) = axes.iter().find(|(axis, _)| Some(*axis) == up) {
            Tip::new("Up axis").value(*name).text("The file says it").show(ui.label(*name));
            return;
        }
        for (axis, name) in axes {
            let button = ui.add(egui::Button::selectable(said.up == axis, name));
            if Tip::new(name).text("The file does not say which of its axes points up").show(button).clicked() {
                said.up = axis;
            }
        }
    });
}

/// What the project does not get of the file.
fn left_out(ui: &mut Ui, look: &Look) {
    if look.left_out.is_empty() {
        ui.muted_label("Nothing is left out.");
        return;
    }
    let header = format!("Left out: {}", look.left_out.len());
    let (head, _) = ve_basics::fold_rest(ui, "robot.left out", header, |ui| {
        let area = ScrollArea::vertical().id_salt("robot.left out").max_height(LEFT_OUT_HEIGHT);
        area.show(ui, |ui| {
            for line in &look.left_out {
                ui.label(sw_panels::shown(line));
            }
        });
    });
    Tip::new("Left out").text("What is not read or not found. A click lists it.").show(head);
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_imports::SourceFile;
    use sw_poses::fixtures::{BRACKET_FILE, SHOWN_ARM_FILE};

    fn held(name: &str, text: &str) -> Look {
        read(&Picked::Held(SourceFile::held(name, text.as_bytes().into()))).expect("it reads")
    }

    #[test]
    fn a_page_takes_a_mesh_and_refuses_a_robot_whose_files_it_cannot_read() {
        let arm = held("arm.urdf", SHOWN_ARM_FILE);
        assert_eq!(blocked(&arm, true), Some(ONLY_THE_FILE));
        assert_eq!(blocked(&arm, false), None, "on a PC the person sees what is left out and decides");
        assert_eq!(blocked(&held("bracket.stl", BRACKET_FILE), true), None);
    }
}
