//! The firmware file in the Log panel: which is open and where it was found, how to get one, and what was not looked
//! at (LOG-1).

use crate::pick::{self, Picker};
use crate::shelf::{Job, Looked, Shelf};
use crate::sources::Sources;
use egui::Ui;
use std::sync::Arc;
use sw_across::Across;
use sw_device_panels::DevicePanel;
use sw_log::build_id::BuildId;
use sw_log::firmware::{FirmwareError, Fit};
use sw_log::log::{INFO, Log};
use sw_log::opened::{Opened, Origin};
use sw_log::released::{Progress, Released};
use sw_tree::live::Link;
use ve_device::{PanelButton, Section, State, sign};
use ve_theme::props::notice;
use ve_theme::{Tone, UiExt as _};
use ww_si::units::Item;
use ww_si::{Bytes, Count, Millis};

/// The request that opens a firmware file.
pub(crate) const OPEN: &str = "device.log.open-firmware";
/// The request that looks for it.
pub(crate) const FIND: &str = "device.log.find-firmware";
/// The request that fetches it from the vendor's release.
pub(crate) const GET: &str = "device.log.get-firmware";
/// Most places not looked at that stand open; the others are under a fold.
const PROBLEMS_OPEN: Count<Item, u32> = Count::new(3);
/// How often a fetch is drawn.
const FETCH_TICK: Millis<u32> = Millis::new(100);

/// What the panel asks for.
pub(crate) enum Ask {
    /// The person picks a file with this.
    Open(Arc<dyn Picker>, Job),
    /// The file is looked for.
    Find(Job),
    /// This released file is fetched.
    Get(Arc<dyn Released>, Arc<Progress>, Job),
}

/// The open file and whether it is the device's.
pub(crate) struct File {
    pub(crate) opened: Arc<Opened>,
    pub(crate) fit: Result<Fit, FirmwareError>,
}

impl File {
    /// The file on `shelf`, held against what `log` says of its firmware.
    fn of(shelf: &Shelf, log: &Log) -> Option<Self> {
        let opened = shelf.file()?;
        let fit = opened.firmware.fits(log.defmt.as_ref()?);
        Some(Self { opened, fit })
    }

    /// Whether it is proven to be the device's.
    fn is_proven(&self) -> bool {
        matches!(self.fit, Ok(Fit::Same))
    }
}

/// The files of the panel, and what it asked for by itself.
#[derive(Default)]
pub(crate) struct Files {
    shelf: Shelf,
    /// The build that was looked for since the device came.
    looked_for: Option<BuildId>,
    /// The build whose released file was fetched without a click: once, also when that failed.
    fetched: Option<BuildId>,
    /// How far the last fetch is.
    progress: Arc<Progress>,
}

impl Files {
    /// The open file.
    pub(crate) fn file(&self, log: &Log) -> Option<File> {
        File::of(&self.shelf, log)
    }

    /// The section of the file; gives back what the person and the panel itself ask for.
    pub(crate) fn show(&mut self, ui: &mut Ui, device: &DevicePanel<Log>, file: Option<&File>) -> Vec<Ask> {
        let sources = Across::of(ui.ctx()).show(ui.ctx(), |sources: &mut Sources| sources.clone());
        let build = device.model().defmt.as_ref().and_then(|info| BuildId::of(info.build_id.as_slice()));
        let looked = self.shelf.looked().filter(|looked| Some(&looked.build) == build.as_ref());
        let picker = pick::picker(ui.ctx());
        let about = "Opens the ELF file the firmware was built as. The texts of the lines are in it.";
        let open = PanelButton::new("Open file", about).state(open_state(device, picker.is_some()));
        let (open, get) = Section::new(sign::CHIP, "Firmware file").show_with(
            ui,
            |ui| ui.add(open),
            |ui| {
                about_file(ui, file);
                if !file.is_some_and(File::is_proven) {
                    about_search(ui, device, looked.as_ref());
                }
                self.get_button(ui, device, build.is_some(), file, looked.as_ref())
            },
        );
        let Some(info) = device.model().defmt.clone() else {
            return Vec::new();
        };
        let job = Job { shelf: self.shelf.clone(), sources, info };
        let mut asks = Vec::new();
        if let Some(picker) = picker.filter(|_| open.clicked()) {
            asks.push(Ask::Open(picker, job.clone()));
        }
        let offer = looked.and_then(|looked| looked.offer.ok());
        if let Some(released) = offer.filter(|_| get || self.fetches_now(&job, build.as_ref(), file)) {
            self.progress = Arc::default();
            self.fetched.clone_from(&build);
            asks.push(Ask::Get(released, Arc::clone(&self.progress), job.clone()));
        }
        if self.looks_now(device, &job, build.as_ref(), file) {
            self.looked_for = build;
            asks.push(Ask::Find(job));
        }
        asks
    }

    /// Whether the file of `build` is to be looked for: once for a device that came, unless it is open.
    fn looks_now(&mut self, device: &DevicePanel<Log>, job: &Job, build: Option<&BuildId>, file: Option<&File>) -> bool {
        if *device.link() != Link::Live {
            self.looked_for = None;
            return false;
        }
        let is_open = file.is_some_and(File::is_proven);
        let is_new = build.is_some() && self.looked_for.as_ref() != build;
        is_new && !is_open && job.sources.has_any() && !device.is_waiting(FIND)
    }

    /// Whether the released file of `build` is fetched without a click: as the person set it, once.
    fn fetches_now(&self, job: &Job, build: Option<&BuildId>, file: Option<&File>) -> bool {
        job.sources.fetches_by_itself && !file.is_some_and(File::is_proven) && self.fetched.as_ref() != build
    }

    /// The button that fetches the released file; whether it was clicked.
    fn get_button(&self, ui: &mut Ui, device: &DevicePanel<Log>, has_build: bool, file: Option<&File>, looked: Option<&Looked>) -> bool {
        let offer = offer(device, has_build, file, looked);
        let about = match &offer {
            Ok(released) => format!(
                "Fetches {}, checks the vendor's signature and the build, and keeps the file for the next time.",
                from(&**released)
            ),
            Err(_) => "Fetches the file the vendor released for the firmware that runs.".to_owned(),
        };
        let state = match &offer {
            _ if device.is_waiting(GET) => {
                ui.ctx().request_repaint_after(FETCH_TICK.into());
                fetching(&self.progress)
            }
            Ok(released) => {
                ui.muted_label(format!("The vendor released it: {}.", from(&**released)));
                device.state_of(GET)
            }
            Err(why) => State::not_now(why.clone()),
        };
        ui.add(PanelButton::new("Get it from the release", &about).state(state)).clicked()
    }
}

/// The released file that can be fetched now, or why none can.
fn offer(device: &DevicePanel<Log>, has_build: bool, file: Option<&File>, looked: Option<&Looked>) -> Result<Arc<dyn Released>, String> {
    if cfg!(target_arch = "wasm32") {
        return Err("A web page fetches no firmware files. Use the app, or open the file.".to_owned());
    }
    if let Some(why) = device.missing(INFO) {
        return Err(why.to_owned());
    }
    if file.is_some_and(File::is_proven) {
        return Err("The device's firmware file is open already.".to_owned());
    }
    if *device.link() == Link::Live && device.model().defmt.is_some() && !has_build {
        return Err("The device does not say which build it runs, so no released file can be matched.".to_owned());
    }
    match looked {
        Some(looked) => looked.offer.clone(),
        None if device.is_waiting(FIND) => Err("This PC is searched first.".to_owned()),
        None => Err("No released file is known for this device yet.".to_owned()),
    }
}

/// What a fetch of `released` brings: the file, from where, and how large it is at most.
fn from(released: &dyn Released) -> String {
    format!("{} from {}, at most {}", released.name(), released.site(), mebibytes(released.size_max()))
}

/// How far the fetch is.
fn fetching(progress: &Progress) -> State {
    match progress.now() {
        (done, None) if done.get() == 0 => State::busy("asked"),
        (done, None) => State::busy(mebibytes(done)),
        (done, Some(total)) => {
            let share = done.get() as f64 / total.get() as f64;
            State::busy(format!("{} of {}", mebibytes(done), mebibytes(total))).at(share as f32)
        }
    }
}

/// `size` in whole MiB, and at least one: `12 MiB`.
fn mebibytes(size: Bytes<u64>) -> String {
    format!("{} MiB", size.get().div_ceil(1 << 20).max(1))
}

/// Which file is open, where it was found and whether it is the device's.
fn about_file(ui: &mut Ui, file: Option<&File>) {
    let Some(File { opened, fit }) = file else {
        ui.muted_label("Not open. A line is shown as its bytes until it is.");
        return;
    };
    ui.label(opened.firmware.name());
    origin(ui, opened);
    match fit {
        Ok(Fit::Same) => {
            ui.muted_label("The same build as the device runs.");
        }
        Ok(Fit::Unproven) => {
            let text = "Nothing says which build the device runs. The lines are right only if this is its file.";
            notice(ui, Tone::Warn, text);
        }
        Err(error) => {
            notice(ui, Tone::Warn, format!("{error} The lines are bytes until its file is open."));
        }
    }
}

/// Where the file was found.
fn origin(ui: &mut Ui, opened: &Opened) {
    let Opened { origin, path, .. } = opened;
    match (origin, path) {
        // the person knows the folder they picked it in
        (Origin::Picked, Some(path)) => ui.muted_label(format!("{origin}.")).on_hover_text(path.display().to_string()),
        (Origin::Release(_), Some(path)) => ui.muted_label(format!("{origin}. Kept as {}", path.display())),
        (_, Some(path)) => ui.muted_label(format!("{origin}: {}", path.display())),
        (_, None) => ui.muted_label(format!("{origin}.")),
    };
}

/// What the search of this PC came to while no file of the device's build is open.
fn about_search(ui: &mut Ui, device: &DevicePanel<Log>, looked: Option<&Looked>) {
    let Some(Looked { build, problems, .. }) = looked else {
        if device.is_waiting(FIND) {
            ui.muted_label("The firmware file is looked for on this PC.");
        }
        return;
    };
    ui.muted_label(format!("None of build {build} was found on this PC."));
    let (open, folded) = problems.split_at(problems.len().min(PROBLEMS_OPEN.get() as usize));
    for problem in open {
        notice(ui, Tone::Warn, problem);
    }
    if !folded.is_empty() {
        let header = format!("{} more places were not searched", folded.len());
        ve_basics::fold_rest(ui, "sw_log_ui-problems", header, |ui| {
            for problem in folded {
                notice(ui, Tone::Warn, problem);
            }
        });
    }
}

/// Whether a file can be opened now; `has_picker`: something can ask for it.
fn open_state(device: &DevicePanel<Log>, has_picker: bool) -> State {
    if !has_picker {
        State::not_now("A web page cannot open the file. Use the app.")
    } else if let Some(why) = device.missing(INFO) {
        State::not_now(why)
    } else {
        device.state_of(OPEN)
    }
}

#[cfg(test)]
mod tests {
    use super::{Bytes, Progress, State, fetching, mebibytes};

    #[test]
    fn a_size_is_told_in_whole_mebibytes() {
        let told = [1, 1 << 20, (1 << 20) + 1, 64 << 20].map(|size| mebibytes(Bytes::new(size)));
        assert_eq!(told, ["1 MiB", "1 MiB", "2 MiB", "64 MiB"]);
    }

    #[test]
    fn a_fetch_says_how_far_it_is() {
        let progress = Progress::default();
        assert_eq!(fetching(&progress), State::busy("asked"));
        progress.tell(Bytes::new(15 << 20), Bytes::new(30 << 20));
        assert_eq!(fetching(&progress), State::busy("15 MiB of 30 MiB").at(0.5));
    }
}
