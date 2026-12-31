//! The signals of the bus (CAN-6): the DBC file that names them, chosen from the project or brought into it, its mistakes
//! with their lines, and the signals ticked to have a lane of their own on the timeline.

mod files;
mod list;

use crate::request::{self, Done};
use crate::saved::{Edit, Kept};
use crate::sections::section;
use crate::send::name;
use egui::{Button, ComboBox, Role, Ui};
use files::picker;
use list::{List, faults};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use sw_api::Caller;
use sw_api::sw_api_types::SourceRefOwned;
use sw_api::sw_session_api::{AttachmentId, Can as _, DBC_LANE_NAME_MAX, Session as _, Sources as _};
use sw_can::table::FrameTable;
use sw_panels::{Api, Failed};
use ve_basics::calls::im_promise::Promise;
use ve_theme::{Tip, Tone, props};
use ww_api::prelude::MaxLen;

pub use files::{Brought, Picked, Picker, bring, bring_into, is_dbc, use_picker};
pub(crate) use files::{Naming, naming, wished};

/// Width of the choice of the file, in points.
const FILE_WIDTH: f32 = 260.0;
/// Why a page of the browser brings in none.
const NO_FILES: &str = "The browser gives a page no path of a file. The app on this computer reads one.";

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
    list: List,
    /// The decoder this panel attached.
    attached: Option<AttachmentId>,
}

impl Signals {
    /// The signals are on the timeline, by the decoder `attached`.
    pub(crate) const fn attached(&mut self, attached: AttachmentId) {
        self.attached = Some(attached);
    }

    /// Whether a file is being brought in.
    pub(crate) const fn is_bringing(&self) -> bool {
        self.bringing.is_some()
    }

    /// Brings in `file` of this computer, dropped or picked together with a log; `off` is why the bus's file cannot name it.
    pub(crate) fn bring_in(&mut self, api: &Api, file: PathBuf, off: Option<&str>) {
        self.clash = None;
        self.problem = off.map(|why| format!("{} was not brought in: {why}", called(&file)));
        if off.is_none() {
            let bring = move |api| async move { bring(api, file, false).await.map_err(Failed::new) };
            self.bringing = Some(sw_panels::spawn(api, "can.dbc", bring));
        }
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
    /// nothing can be put on the timeline now; `table` holds the frames that tell which messages occur.
    pub(crate) fn ui(
        &mut self,
        ui: &mut Ui,
        api: &Api,
        (kept, is_open): (&mut Kept, &mut bool),
        (busy, table): (Option<&str>, &FrameTable),
    ) -> Option<Attach> {
        let ticked = format!("{} ticked", kept.seen().lanes.len());
        let about = "A DBC file says which signals the messages of the bus carry. It names the messages in the table below";
        let (now, asked) = section(ui, ("Signals of a DBC file", &ticked, about), *is_open, |ui| {
            self.choice(ui, api, kept);
            self.clash(ui, api);
            if let Some(why) = &self.problem {
                props::notice(ui, Tone::Crit, why.as_str());
            }
            self.chosen(ui, kept, (busy, table))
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
    fn chosen(&mut self, ui: &mut Ui, kept: &mut Kept, (busy, table): (Option<&str>, &FrameTable)) -> Option<Attach> {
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
        self.list.ui(ui, kept, (&database, table));
        let is_empty = database.messages.is_empty().then_some("The file names no message");
        let off = busy.or(is_empty);
        let show = ui.add_enabled(off.is_none(), Button::new("Show on the timeline"));
        let about = "Decodes the recorded frames of this bus: a track of the messages with all their signals, and a lane for each \
                     signal ticked. Do it again after a change of the file or of the ticks";
        let show = Tip::new("Show on the timeline").text(about).off_because(off).show(show);
        show.clicked().then(|| Attach {
            file: chosen.path,
            lanes: self.list.ticked(&kept.seen().lanes),
            last: self.attached,
        })
    }
}

/// The name of `file` for a notice.
fn called(file: &Path) -> String {
    file.file_name()
        .map_or_else(|| file.display().to_string(), |name| name.to_string_lossy().into_owned())
}
