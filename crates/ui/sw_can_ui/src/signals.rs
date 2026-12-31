//! The signals of the bus (CAN-6): the DBC file that names them, chosen from the project or brought into it, its mistakes
//! with their lines, and the signals ticked to have a lane of their own on the timeline.

use crate::request::{self, Done};
use crate::saved::{Edit, Kept};
use crate::sections::section;
use crate::send::name;
use egui::{Button, Checkbox, ComboBox, Context, Id, Role, ScrollArea, TextEdit, TextStyle, Ui, WidgetInfo};
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;
use sw_api::Caller;
use sw_api::sw_api_types::{DataPlaceOwned, SourceRefOwned, WallTime};
use sw_api::sw_data_api::{Data as _, EntryQueryOwned, EntrySort, KindFilter};
use sw_api::sw_session_api::{AttachmentId, Can as _, DBC_LANE_NAME_MAX, Session as _, Sources as _};
use sw_can::bench::LANES_MAX;
use sw_can::id_text;
use sw_dbc::{Database, FILE_MAX, lane_name};
use sw_panels::{Api, Failed};
use ve_basics::calls::im_promise::Promise;
use ve_theme::{Tip, Tone, UiExt as _, props};
use ww_api::prelude::MaxLen;
use ww_can_bus::CanId;
use ww_si::Bytes;

/// The folder of a project that takes a file brought in.
const FOLDER: &str = "files/can";
/// What a DBC file ends in.
const EXTENSION: &str = "dbc";
/// Most entries of the project looked through for DBC files.
// spirit-level: allow(exact-units-plain-number) a bound on the length of a list
const ENTRIES_MAX: usize = 1_000;
/// Mistakes shown before the rest is folded away.
// spirit-level: allow(exact-units-plain-number) the length of a list on the screen
const FAULTS_SHOWN: usize = 3;
/// Height of the list of signals, in points.
const LIST_HEIGHT: f32 = 160.0;
/// Width of the choice of the file, in points.
const FILE_WIDTH: f32 = 260.0;
/// Width of the field that finds a signal, in points.
const FIND_WIDTH: f32 = 160.0;
/// Why a page of the browser brings in none.
const NO_FILES: &str = "The browser gives a page no path of a file. The app on this computer reads one.";

/// The file the person picks; `None` when they closed the dialog without one. An error is why the dialog did not open.
pub type Picked = Pin<Box<dyn Future<Output = Result<Option<PathBuf>, String>> + Send>>;

/// What asks the person for a DBC file.
pub trait Picker: Send + Sync {
    /// Asks for the file.
    fn pick(&self) -> Picked;
}

/// The system's file dialog.
#[cfg(not(target_arch = "wasm32"))]
struct Dialog;

#[cfg(not(target_arch = "wasm32"))]
impl Picker for Dialog {
    fn pick(&self) -> Picked {
        Box::pin(async {
            let dialog = rfd::AsyncFileDialog::new().set_title("Bring in a DBC file");
            let dialog = dialog.add_filter("DBC files", &["dbc", "DBC"]);
            let picked = |_folder| async move { dialog.pick_file().await.map(|picked| picked.path().to_path_buf()) };
            sw_panels::dialog::ask(None, picked).await
        })
    }
}

/// Where a window keeps the picker it was given.
fn key() -> Id {
    Id::unique("sw_can_ui picker")
}

/// From now on `picker` asks for a DBC file in the windows of `ctx`, in place of the system's dialog.
pub fn use_picker(ctx: &Context, picker: Arc<dyn Picker>) {
    ctx.data_mut(|data| data.insert_temp(key(), picker));
}

/// What asks for the file in the windows of `ctx`; `None` on the web, where a page gets no path.
fn picker(ctx: &Context) -> Option<Arc<dyn Picker>> {
    ctx.data(|data| data.get_temp(key())).or_else(system)
}

#[cfg(not(target_arch = "wasm32"))]
fn system() -> Option<Arc<dyn Picker>> {
    Some(Arc::new(Dialog))
}

#[cfg(target_arch = "wasm32")]
fn system() -> Option<Arc<dyn Picker>> {
    None
}

/// The DBC files of the project, and what the one says that names the bus's signals.
#[derive(Clone, Default)]
pub(crate) struct Naming {
    /// Their paths with when each was changed last, or why they were not listed.
    files: Vec<(String, WallTime)>,
    unlisted: Option<String>,
    chosen: Option<Chosen>,
}

/// The file that names the signals, as it was at a time.
#[derive(Clone)]
struct Chosen {
    path: String,
    /// `None` when it does not lie in the project.
    changed: Option<WallTime>,
    says: Result<Arc<Database>, String>,
}

impl Naming {
    /// Whether the signals have the names they have in `other`.
    pub(crate) fn is_same(&self, other: &Self) -> bool {
        let of = |naming: &Self| naming.chosen.as_ref().map(|chosen| (chosen.path.clone(), chosen.changed));
        of(self) == of(other)
    }

    /// The messages of the chosen file.
    pub(crate) fn database(&self) -> Option<&Arc<Database>> {
        self.chosen.as_ref()?.says.as_ref().ok()
    }
}

/// Lists the DBC files of the project and reads the one at the path `dbc`, unless `last` holds it as it still is.
pub(crate) async fn naming(api: &Caller, dbc: Option<String>, last: &Naming) -> Naming {
    let (files, unlisted) = match listed(api).await {
        Ok(files) => (files, None),
        Err(why) => (Vec::new(), Some(why)),
    };
    let Some(path) = dbc else {
        return Naming { files, unlisted, chosen: None };
    };
    let changed = files.iter().find(|(file, _)| *file == path).map(|(_, changed)| *changed);
    let known = last
        .chosen
        .as_ref()
        .filter(|chosen| chosen.path == path && changed.is_some() && chosen.changed == changed && chosen.says.is_ok());
    let chosen = match known {
        Some(known) => known.clone(),
        None => Chosen { says: says(api, &path).await, path, changed },
    };
    Naming { files, unlisted, chosen: Some(chosen) }
}

/// The DBC files of the project by their paths, with when each was changed last.
async fn listed(api: &Caller) -> Result<Vec<(String, WallTime)>, String> {
    let ending = format!(".{EXTENSION}");
    let text = MaxLen::new(ending).map_err(|error| error.to_string())?;
    let (mut found, mut seen, mut after) = (Vec::new(), 0_usize, None);
    loop {
        let query = EntryQueryOwned {
            place: DataPlaceOwned::Project,
            under: None,
            kind: Some(KindFilter::Files),
            text: Some(text.clone()),
            sort: EntrySort::Path,
        };
        let page = api.data().list(&api.cx(), query, after).await.map_err(|error| error.to_string())?;
        let entries = page.entries.into_inner();
        seen += entries.len();
        let files = entries.into_iter().map(|entry| (entry.path.0.into_inner(), entry.changed));
        found.extend(files.filter(|(path, _)| is_dbc(Path::new(path))));
        after = page.next;
        if after.is_none() || seen >= ENTRIES_MAX {
            return Ok(found);
        }
    }
}

fn is_dbc(path: &Path) -> bool {
    path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case(EXTENSION))
}

/// What the DBC file at `path` of the project says.
async fn says(api: &Caller, path: &str) -> Result<Arc<Database>, String> {
    let bytes = request::read_file(api, path, Bytes::new(FILE_MAX as u64)).await?;
    let bytes = bytes.ok_or_else(|| format!("{path} is not in the project any more"))?;
    Ok(Arc::new(sw_dbc::parse(&bytes)))
}

/// What came of bringing in a file.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Brought {
    /// The person closed the dialog.
    Nothing,
    /// It lies at this path of the project.
    At(String),
    /// Another file lies where it would: the file on the disk, and the path in the project.
    Taken(PathBuf, String),
}

/// Copies the DBC file `from` of this computer into the project. Where another file has its name, it does so only to `replace`
/// it.
async fn bring(api: Caller, from: PathBuf, replace: bool) -> Result<Brought, String> {
    let file = from
        .file_name()
        .and_then(|file| file.to_str())
        .ok_or("the name of this file is no text: rename it")?;
    if !is_dbc(&from) {
        return Err(format!("{file} is no DBC file: its name does not end in .{EXTENSION}"));
    }
    let to = format!("{FOLDER}/{file}");
    let bytes = on_disk(&from).map_err(|error| format!("{}: {error}", from.display()))?;
    if bytes.len() > FILE_MAX {
        return Err(format!("{file} is longer than {}", Bytes::new(FILE_MAX as u64)));
    }
    let there = match request::read_file(&api, &to, Bytes::new(FILE_MAX as u64)).await {
        Ok(there) => there,
        // what cannot be read there can be replaced
        Err(_) if replace => None,
        Err(why) => return Err(why),
    };
    match there {
        Some(there) if there == bytes => return Ok(Brought::At(to)),
        Some(_) if !replace => return Ok(Brought::Taken(from, to)),
        _ => {}
    }
    request::put_file(&api, &to, &bytes, replace).await?;
    Ok(Brought::At(to))
}

/// The bytes of the file `from` of this computer, one more than a DBC file has at most.
fn on_disk(from: &Path) -> std::io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    // spirit-level: allow(ui-blocking-call) it runs in a call on the session's runtime, not in a frame
    let file = std::fs::File::open(from)?;
    file.take(FILE_MAX as u64 + 1).read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// What is to go on the timeline.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Attach {
    /// The path of the DBC file.
    file: String,
    lanes: Vec<String>,
    /// The decoder this panel attached before; that of another file goes.
    last: Option<AttachmentId>,
}

/// Puts the signals of `attach` on the timeline, decoded from the source `frames`.
pub(crate) async fn attach(api: Caller, frames: SourceRefOwned, attach: Attach) -> Done {
    Done::Attached(attached(&api, frames, attach).await)
}

async fn attached(api: &Caller, frames: SourceRefOwned, attach: Attach) -> Result<(AttachmentId, String), String> {
    let lanes: Result<Vec<MaxLen<String, DBC_LANE_NAME_MAX>>, _> = attach.lanes.into_iter().map(MaxLen::new).collect();
    let lanes = lanes.map_err(|error| error.to_string())?;
    let lanes = MaxLen::new(lanes).map_err(|error| error.to_string())?;
    let (session, cx) = (api.session(), api.cx());
    let made = session.can().attach_dbc(&cx, frames, request::data_path(&attach.file)?, lanes).await;
    let made = made.map_err(|error| error.to_string())?.attachment;
    let told = "The signals are on the timeline".to_owned();
    // the same file attached again is the same decoder, with other lanes
    let Some(last) = attach.last.filter(|last| *last != made) else {
        return Ok((made, told));
    };
    // the new decoder is there before the last one goes, so a refusal takes nothing away
    Ok(match session.sources().detach_decoder(&cx, last).await {
        Ok(()) => (made, told),
        Err(why) => (made, format!("{told}; those shown before stay: {why}")),
    })
}

/// What the panel keeps between frames of the window for the signals.
#[derive(Default)]
pub(crate) struct Signals {
    bringing: Option<Promise<Brought, Failed>>,
    /// The file that would take the place of another one, and that one's path in the project.
    clash: Option<(PathBuf, String)>,
    /// Why no file was brought in.
    problem: Option<String>,
    /// What the name of a signal holds that is looked for.
    find: String,
    /// The decoder this panel attached.
    attached: Option<AttachmentId>,
}

impl Signals {
    /// The signals are on the timeline, by the decoder `attached`.
    pub(crate) const fn attached(&mut self, attached: AttachmentId) {
        self.attached = Some(attached);
    }

    /// Takes the file that was brought in; it names the signals from then on.
    pub(crate) fn logic(&mut self, kept: &mut Kept) {
        let Some(bringing) = &mut self.bringing else { return };
        if bringing.is_waiting() {
            return;
        }
        let brought = bringing.take();
        self.bringing = None;
        match brought {
            Some(Ok(Brought::At(path))) => kept.edit(Edit::Dbc(path)),
            Some(Ok(Brought::Taken(from, to))) => self.clash = Some((from, to)),
            Some(Ok(Brought::Nothing)) | None => {}
            Some(Err(failure)) => self.problem = Some(format!("No DBC file was brought in: {failure}")),
        }
    }

    /// Draws the choice of the file, its mistakes and its signals under a head with the count of those ticked. `busy` says why
    /// nothing can be put on the timeline now.
    pub(crate) fn ui(&mut self, ui: &mut Ui, api: &Api, (kept, is_open): (&mut Kept, &mut bool), busy: Option<&str>) -> Option<Attach> {
        let ticked = format!("{} ticked", kept.seen().lanes.len());
        let about = "A DBC file says which signals the messages of the bus carry. It names the messages in the table below";
        let (now, asked) = section(ui, ("Signals of a DBC file", &ticked, about), *is_open, |ui| {
            self.choice(ui, api, kept);
            self.clash(ui, api);
            if let Some(why) = &self.problem {
                props::notice(ui, Tone::Crit, why.as_str());
            }
            self.chosen(ui, kept, busy)
        });
        *is_open = now;
        asked.flatten()
    }

    /// Draws the choice between the DBC files of the project, and the way to bring in another.
    fn choice(&mut self, ui: &mut Ui, api: &Api, kept: &mut Kept) {
        let off = kept.off().map(str::to_owned);
        let mut picked = None;
        ui.horizontal_wrapped(|ui| {
            let naming = kept.naming();
            let now = kept.seen().dbc.as_deref();
            let off = off
                .clone()
                .or_else(|| naming.files.is_empty().then(|| "The project has no DBC file: bring one in".to_owned()));
            let list = ui.add_enabled_ui(off.is_none(), |ui| {
                let list = ComboBox::from_id_salt("can.dbc").width(FILE_WIDTH).truncate();
                list.selected_text(now.unwrap_or("No DBC file is chosen")).show_ui(ui, |ui| {
                    for (path, _) in &naming.files {
                        if ui.selectable_label(now == Some(path.as_str()), path.as_str()).clicked() {
                            picked = Some(path.clone());
                        }
                    }
                })
            });
            let list = list.inner.response;
            name(&list, Role::ComboBox, "DBC file");
            Tip::new("DBC file")
                .text("The file of the project that names the messages and signals of this bus")
                .off_because(off)
                .show(list);
            self.bring_button(ui, api);
        });
        if let Some(why) = &kept.naming().unlisted {
            props::notice(ui, Tone::Warn, format!("The DBC files of the project were not listed: {why}"));
        }
        if let Some(path) = picked {
            kept.edit(Edit::Dbc(path));
        }
    }

    fn bring_button(&mut self, ui: &mut Ui, api: &Api) {
        let picker = picker(ui.ctx());
        let off = if picker.is_none() {
            Some(NO_FILES)
        } else {
            self.bringing.is_some().then_some("A file is being brought in")
        };
        let button = ui.add_enabled(off.is_none(), Button::new("Bring in a file\u{2026}"));
        let about = "Copies a DBC file of this computer into the project, under files/can, and names the signals by it";
        let is_clicked = Tip::new("Bring in a file").text(about).off_because(off).show(button).clicked();
        if let Some(picker) = picker.filter(|_| is_clicked) {
            (self.problem, self.clash) = (None, None);
            self.bringing = Some(sw_panels::spawn(api, "can.dbc", move |api| async move {
                match picker.pick().await.map_err(Failed::new)? {
                    Some(from) => bring(api, from, false).await.map_err(Failed::new),
                    None => Ok(Brought::Nothing),
                }
            }));
        }
    }

    /// Asks whether the file brought in takes the place of the one that has its name.
    fn clash(&mut self, ui: &mut Ui, api: &Api) {
        let Some((from, to)) = &self.clash else { return };
        props::notice(ui, Tone::Warn, format!("{to} is in the project already, and says something else."));
        let (mut is_replaced, mut is_left) = (false, false);
        ui.horizontal_wrapped(|ui| {
            let replace = ui.button("Replace it");
            let about = "Puts the file brought in at its place. The project keeps the one there as an older version";
            is_replaced = Tip::new("Replace it").text(about).show(replace).clicked();
            let leave = ui.button("Leave it");
            is_left = Tip::new("Leave it").text("Brings in nothing").show(leave).clicked();
        });
        if is_replaced {
            let from = from.clone();
            let replace = move |api| async move { bring(api, from, true).await.map_err(Failed::new) };
            self.bringing = Some(sw_panels::spawn(api, "can.dbc", replace));
        }
        if is_replaced || is_left {
            self.clash = None;
        }
    }

    /// Draws what the chosen file says, and the way onto the timeline.
    fn chosen(&mut self, ui: &mut Ui, kept: &mut Kept, busy: Option<&str>) -> Option<Attach> {
        let Some(chosen) = kept.naming().chosen.clone() else {
            props::hint(ui, "Choose a DBC file to see the signals of the bus.");
            return None;
        };
        let database = match &chosen.says {
            Ok(database) => Arc::clone(database),
            Err(why) => {
                props::notice(ui, Tone::Crit, format!("The DBC file cannot be read: {why}"));
                return None;
            }
        };
        faults(ui, &database);
        self.list(ui, kept, &database);
        let ticked = &kept.seen().lanes;
        let lanes: Vec<String> = lanes(&database).filter(|(_, lane, _)| ticked.contains(lane)).map(|(_, lane, _)| lane).collect();
        let is_empty = database.messages.is_empty().then_some("The file names no message");
        let off = busy.or(is_empty);
        let show = ui.add_enabled(off.is_none(), Button::new("Show on the timeline"));
        let about = "Decodes the recorded frames of this bus: a track of the messages with all their signals, and a lane for each \
                     signal ticked. Do it again after a change of the file or of the ticks";
        let show = Tip::new("Show on the timeline").text(about).off_because(off).show(show);
        show.clicked().then(|| Attach { file: chosen.path, lanes, last: self.attached })
    }

    /// Draws the signals of `database`, each with its tick.
    fn list(&mut self, ui: &mut Ui, kept: &mut Kept, database: &Database) {
        let off = kept.off().map(str::to_owned);
        let ticked = kept.seen().lanes.clone();
        let mut edit = None;
        ui.horizontal_wrapped(|ui| {
            let find = ui.add(TextEdit::singleline(&mut self.find).hint_text("find a signal").desired_width(FIND_WIDTH));
            name(&find, Role::TextInput, "Find a signal");
            Tip::new("Find a signal").text("Shows the signals whose name holds this").show(find);
            let count = ui.muted_label(format!("{} of at most {} ticked", ticked.len(), LANES_MAX.get()));
            Tip::new("Ticked")
                .text("How many signals get a lane of their own, those of another file too")
                .show(count);
            let why = off.as_deref().or_else(|| ticked.is_empty().then_some("No signal is ticked"));
            let none = ui.add_enabled(why.is_none(), Button::new("Untick all"));
            if Tip::new("Untick all")
                .text("No signal gets a lane of its own")
                .off_because(why)
                .show(none)
                .clicked()
            {
                edit = Some(Edit::NoLanes);
            }
        });
        let find = self.find.trim().to_lowercase();
        let shown: Vec<_> = lanes(database).filter(|(_, lane, _)| lane.to_lowercase().contains(&find)).collect();
        if shown.is_empty() {
            ui.muted_label("The file has no such signal.");
        }
        let height = ui.text_style_height(&TextStyle::Body).max(ui.spacing().interact_size.y);
        let area = ScrollArea::vertical()
            .id_salt("can.signals.list")
            .max_height(LIST_HEIGHT)
            .auto_shrink([false, true]);
        area.show_rows(ui, height, shown.len(), |ui, seen| {
            for signal in shown.get(seen).unwrap_or_default() {
                edit = tick(ui, signal, &ticked, off.as_deref()).or(edit.take());
            }
        });
        if let Some(edit) = edit {
            kept.edit(edit);
        }
    }
}

/// The signals of `database`: the identifier of each one's message, the name of its lane, and its unit.
fn lanes(database: &Database) -> impl Iterator<Item = (CanId, String, &str)> {
    let signals = database
        .messages
        .iter()
        .flat_map(|(id, message)| message.signals.iter().map(move |signal| (*id, message, signal)));
    signals.map(|(id, message, signal)| (id, lane_name(message, signal), signal.unit.as_str()))
}

/// Draws the tick of a signal; the change it asks for.
fn tick(ui: &mut Ui, (id, lane, unit): &(CanId, String, &str), ticked: &[String], off: Option<&str>) -> Option<Edit> {
    let mut is_on = ticked.contains(lane);
    let is_full = !is_on && ticked.len() >= LANES_MAX.get() as usize;
    let why = off.or_else(|| is_full.then_some("As many signals are ticked as get a lane: untick one first"));
    let text = if unit.is_empty() {
        lane.clone()
    } else {
        format!("{lane}  [{unit}]")
    };
    let tick = ui.add_enabled(why.is_none(), Checkbox::new(&mut is_on, text));
    tick.widget_info(|| WidgetInfo::selected(Role::CheckBox, tick.enabled(), is_on, lane));
    let about = format!("A signal of the message {}. A tick gives it a lane of its own on the timeline", id_text(*id));
    let tick = Tip::new(lane.as_str()).text(about).off_because(why).show(tick);
    tick.changed().then(|| Edit::Lane(lane.clone(), is_on))
}

/// Draws the mistakes of the file with their lines, the first few outside the fold.
fn faults(ui: &mut Ui, database: &Database) {
    let (first, rest) = database.problems.split_at(FAULTS_SHOWN.min(database.problems.len()));
    if first.is_empty() {
        return;
    }
    props::notice(ui, Tone::Warn, "The file has mistakes. What they stand in is left out, the rest holds:");
    for problem in first {
        ui.label(problem.to_string());
    }
    let more = u64::from(database.more_problems.get());
    if rest.is_empty() && more == 0 {
        return;
    }
    let header = format!("{} more mistakes", rest.len() as u64 + more);
    let (header, _) = ve_basics::fold_rest(ui, "can.faults", header, |ui| {
        for problem in rest {
            ui.label(problem.to_string());
        }
        if more > 0 {
            ui.muted_label(format!("The file has {more} more, which are not kept: mend these first."));
        }
    });
    Tip::new("More mistakes").text("Shows the mistakes further down in the file").show(header);
}
