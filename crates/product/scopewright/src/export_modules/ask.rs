//! The question whether to allow a module program, asked under it on its page: what it does, what it asks for, what this system
//! leaves open to it whatever is answered, and two buttons.

use eventfull_module_api::{PermissionKindOwned, PermissionOwned};
use eventfull_module_host::{Confinement, Grants, ModuleFile, OpenPart, Standing, closes_files, stays_open};
use std::path::PathBuf;
use sw_export_programs::{Place, ProgramRow, Signature, Work, WorkRow};
use sw_os_traffic::OPENER;
use ve_theme::props::Switch;
use ve_theme::{ActionButton, Tip, Tone, UiExt as _};
use ww_si::Bytes;
use ww_si::exact_units::prefix::{FixedScale, Rational};
use ww_si::exact_units::units::Byte;
use ww_si::exact_units::{Fixed, Rounding};

/// A KiB, a MiB and a GiB.
const KIB: Bytes<u64> = Bytes::new(1 << 10);
const MIB: Bytes<u64> = Bytes::new(1 << 20);
const GIB: Bytes<u64> = Bytes::new(1 << 30);
/// A tenth of a KiB.
type TenthKibi = Rational<{ 1 << 9 }, 5>;
/// A tenth of a MiB.
type TenthMebi = Rational<{ 1 << 19 }, 5>;
/// A tenth of a GiB.
type TenthGibi = Rational<{ 1 << 29 }, 5>;

/// The memory the parts left open are worked out with; they are the same for any amount.
const MEMORY: Bytes<u64> = Bytes::new(1 << 30);

/// A question to the person about one program, half answered.
pub(super) struct Asking {
    file: ModuleFile,
    /// The program as it was listed when the person was asked. The answer is about all it does, also what something
    /// stands in the way of.
    row: ProgramRow,
    /// What it asks for: what no allowed version asked for first.
    asks: Vec<Ask>,
    /// The allowed programs whose id this one's looks like.
    like: Vec<String>,
    /// Whether another program of this id was allowed.
    is_changed: bool,
    /// What the person switched on so far.
    grants: Grants,
    /// What this system leaves open to the program with [Self::grants].
    open: Vec<OpenPart>,
    /// Whether this system keeps a program out of the person's files.
    is_closed: bool,
}

/// Something a program asks for.
struct Ask {
    permission: PermissionOwned,
    /// Whether a program of this id was allowed that did not ask for it.
    is_new: bool,
}

/// What the person answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Answer {
    /// To allow what is switched on.
    Allow,
    /// To change nothing.
    Not,
}

impl Asking {
    /// The question about the program of `row`; `None` where its files do not read. Everything is off, but what an allowed
    /// program has already.
    pub(super) fn new(row: &ProgramRow) -> Option<Self> {
        let (file, standing) = row.module.as_ref().ok()?;
        let (new, like): (&[PermissionKindOwned], &[String]) = match standing {
            Standing::Changed { new, overlapping } => (new, overlapping),
            Standing::Overlapping { allowed } => (&[], allowed),
            Standing::New | Standing::Lacking { .. } | Standing::Allowed(_) => (&[], &[]),
        };
        let grants = match standing {
            Standing::Allowed(grants) => grants.clone(),
            _ => Grants::default(),
        };
        let ask = |permission: &PermissionOwned| Ask {
            is_new: new.contains(&permission.kind),
            permission: permission.clone(),
        };
        let mut asks: Vec<Ask> = file.shape.needs.permissions.iter().map(ask).collect();
        asks.sort_by_key(|ask| !ask.is_new);
        let mut asking = Self {
            asks,
            like: like.to_vec(),
            is_changed: matches!(standing, Standing::Changed { .. }),
            grants,
            open: Vec::new(),
            is_closed: closes_files(),
            row: row.clone(),
            file: file.clone(),
        };
        asking.look_what_is_open();
        Some(asking)
    }

    /// Whether it is about the program of `row` as it is listed now: these very files, all they do and how they stand. What the
    /// person took back since must not come back with an answer to the question before.
    pub(super) fn is_about(&self, row: &ProgramRow) -> bool {
        *row == self.row
    }

    /// The program as the person was asked about it, and what they allow it.
    pub(super) fn answered(self) -> (ProgramRow, Grants) {
        (self.row, self.grants)
    }

    fn look_what_is_open(&mut self) {
        self.open = stays_open(&Confinement::of(&self.file, &self.grants, PathBuf::new(), MEMORY));
    }

    /// Why the program can't be allowed as it is answered so far.
    fn lacks(&self) -> Option<&'static str> {
        if !self.grants.missing(&self.file.shape).is_empty() {
            return Some("It can't work without what is marked “Needed”: switch that on first");
        }
        (!self.is_closed && !self.grants.unprotected)
            .then_some("This system can't keep it out of your files: switch on that you accept this first")
    }

    /// Shows the question; the person's answer, once they click one.
    pub(super) fn ui(&mut self, ui: &mut egui::Ui) -> Option<Answer> {
        ui.group(|ui| {
            Tip::new("Id")
                .text("The program's id. Compare it with what the place you got the program from says")
                .show(ui.strong(format!("Allow {}?", self.file.shape.module)));
            self.what(ui);
            self.who(ui);
            if let Some(withdrawn) = &self.row.withdrawn {
                super::withdrawn::asked(ui, withdrawn);
            }
            let before = self.grants.clone();
            self.permissions(ui);
            self.left_open(ui);
            if self.grants != before {
                self.look_what_is_open();
            }
            let lacks = self.lacks();
            ui.horizontal_wrapped(|ui| {
                let not = ui.add(ActionButton::new("Cancel", "Changes nothing")).clicked().then_some(Answer::Not);
                let allow = ActionButton::new("Allow", "Allows these very files what is switched on; other files ask again");
                let allow = ui.add(allow.primary().disabled_because(lacks)).clicked().then_some(Answer::Allow);
                not.or(allow)
            })
            .inner
        })
        .inner
    }

    /// What the program calls itself, where it lies, and what it does.
    fn what(&self, ui: &mut egui::Ui) {
        let shape = &self.file.shape;
        let facts = format!("It calls itself “{}”, version {}, and lies {}.", shape.label, shape.version, lies(&self.row));
        ui.label(facts);
        ui.muted_label("The name, the version and the reasons below are the program's own words. Nobody checked them.");
        ui.section_header("It does", "You allow all of this together");
        for WorkRow { work, is_new, refusal, .. } in &self.row.works {
            ui.horizontal_wrapped(|ui| {
                ui.label(format!("• {}: {}", does(*work), gets(*work)));
                if *is_new {
                    ui.badge("New", Tone::Accent, "You were not asked about this when you allowed a program of this id");
                }
                if let Some(why) = refusal {
                    ui.badge("Not usable now", Tone::Off, "Your answer holds for it too, once Scopewright can use it");
                    ui.muted_label(why);
                }
            });
        }
    }

    /// What is known of who made the program.
    fn who(&self, ui: &mut egui::Ui) {
        ui.label(if matches!(self.row.signature, Signature::Fits(_)) {
            "It is signed by Scopewright: these very files come from who makes Scopewright."
        } else {
            "Scopewright can't tell who made this program. Allow it only when you know where it comes from."
        });
        for allowed in &self.like {
            ui.horizontal_wrapped(|ui| {
                ui.badge("Another program", Tone::Warn, "Its id looks like that of a program you allowed");
                ui.label(format!("You allowed {allowed}. This is another program, whatever its name says."));
            });
        }
        if self.row.is_like_own {
            ui.horizontal_wrapped(|ui| {
                ui.badge("Another program", Tone::Warn, "Its id begins like that of a module of Scopewright");
                ui.label("Its id begins like that of a module of Scopewright. That says nothing of who made it.");
            });
        }
        if self.is_changed {
            ui.label("You allowed a program of this id before, with other files. This may be a new version, or another program that took the id.");
        }
    }

    /// What the program asks for, each with its switch.
    fn permissions(&mut self, ui: &mut egui::Ui) {
        if self.asks.is_empty() {
            ui.label("It asks for nothing beyond what every module program gets.");
            return;
        }
        ui.section_header("It asks for", "Each is off until you switch it on");
        for ask in &self.asks {
            let PermissionOwned { kind, required, reason } = &ask.permission;
            let mut is_on = self.grants.covers(kind);
            ui.horizontal_wrapped(|ui| {
                let never = match kind {
                    PermissionKindOwned::Device(_) => Some("Scopewright gives no device to a module program"),
                    PermissionKindOwned::Opener(opener) if opener != OPENER => Some("This version of Scopewright can't open it"),
                    PermissionKindOwned::Newer(_) => Some("This version of Scopewright does not know it"),
                    _ => None,
                };
                if ui.add(Switch::new(&mut is_on, asked(kind)).tooltip(tip(kind)).disabled_because(never)).changed() {
                    set(&mut self.grants, kind, is_on);
                }
                if *required {
                    ui.badge("Needed", Tone::Neutral, "The program can't work without it");
                }
                if ask.is_new {
                    ui.badge("New", Tone::Accent, "No program of this id that you allowed asked for it");
                }
            });
            ui.muted_label(format!("The program says: “{reason}”"));
        }
    }

    /// What the system leaves open to the program, whatever is switched on, and the word it takes where that is everything.
    fn left_open(&mut self, ui: &mut egui::Ui) {
        if !self.open.is_empty() {
            ui.section_header(
                "This system leaves open to it",
                "What Scopewright can't close on this PC, with what you switched on",
            );
            for part in &self.open {
                ui.label(format!("• {}", left(*part)));
            }
        }
        if !self.is_closed {
            ui.horizontal_wrapped(|ui| {
                ui.badge("Not protected", Tone::Crit, "Nothing on this system keeps the program out of your files");
                ui.label("On this system the program can do whatever you can: read, change and delete your files, and send them away.");
            });
            let accept = Switch::new(&mut self.grants.unprotected, "I accept that this version can do whatever I can");
            ui.add(accept.tooltip("Without it the program is not started; a new version asks again"));
        }
    }
}

/// What a program does by `work`, in a few words.
pub(super) const fn does(work: Work) -> &'static str {
    match work {
        Work::Export => "Writes export formats",
        Work::Read => "Reads files",
        Work::Step => "Works on tables",
        Work::Pipeline => "Decodes and analyses tracks",
        Work::Call => "Does what its own menu entries say",
    }
}

/// What a program is given for `work`.
// spirit-level: allow(near-duplicate-fns) two tables of other words, one phrase per kind of work each
pub(super) const fn gets(work: Work) -> &'static str {
    match work {
        Work::Export => "it gets the data you export with it",
        Work::Read => "it gets what is in a file you open, also to tell whether it knows the file",
        Work::Step => "it gets the tables it is run on",
        Work::Pipeline => "it gets the tracks it is started on, and no other",
        Work::Call => {
            "it gets the kind of what you clicked, the time you selected and the names and units of a table's columns. It is asked \
             about each time before it sends something away or loses something, as far as it says so itself"
        }
    }
}

/// Where the program of `row` lies.
pub(super) fn lies(row: &ProgramRow) -> String {
    match row.place {
        Place::App => "beside Scopewright".to_owned(),
        Place::Person => "in your Scopewright folder".to_owned(),
        Place::Path => match &row.real {
            Some(real) => format!("on PATH, in {}, as a link to {real}", row.folder()),
            None => format!("on PATH, in {}", row.folder()),
        },
    }
}

/// Gives `grants` what `kind` asks for, or takes it away.
fn set(grants: &mut Grants, kind: &PermissionKindOwned, is_on: bool) {
    match kind {
        PermissionKindOwned::Memory(most) => grants.memory = is_on.then_some(*most),
        PermissionKindOwned::TemporaryFiles(most) => grants.temporary_files = is_on.then_some(*most),
        PermissionKindOwned::Gpu => grants.gpu = is_on,
        PermissionKindOwned::Network => grants.network = is_on,
        PermissionKindOwned::Opener(opener) if is_on => {
            grants.openers.insert(opener.clone());
        }
        PermissionKindOwned::Opener(opener) => {
            grants.openers.remove(opener);
        }
        PermissionKindOwned::Device(_) | PermissionKindOwned::Newer(_) => {}
    }
}

/// What `kind` asks for, in a few words.
pub(super) fn asked(kind: &PermissionKindOwned) -> String {
    match kind {
        PermissionKindOwned::Memory(most) => format!("Use up to {} of memory", size(*most)),
        PermissionKindOwned::TemporaryFiles(most) => format!("Write up to {} of temporary files", size(*most)),
        PermissionKindOwned::Gpu => "Compute on the graphics processor".to_owned(),
        PermissionKindOwned::Network => "Use the network".to_owned(),
        PermissionKindOwned::Device(device) => format!("Use a device: {}", device.label),
        PermissionKindOwned::Opener(opener) if opener == OPENER => "Get the live traffic of this PC".to_owned(),
        PermissionKindOwned::Opener(opener) => format!("Have Scopewright open for it: {opener}"),
        PermissionKindOwned::Newer(_) => "Something this version does not know".to_owned(),
    }
}

/// What allowing `kind` means.
pub(super) fn tip(kind: &PermissionKindOwned) -> &'static str {
    match kind {
        PermissionKindOwned::Memory(_) => "More memory than a module program gets by itself",
        PermissionKindOwned::TemporaryFiles(_) => "Files in a folder of its own, removed when it ends. Its exports need no permission",
        PermissionKindOwned::Gpu => "It can slow or stop what is on the screen, and a fault of the driver is a way out of all limits",
        PermissionKindOwned::Network if cfg!(windows) => {
            "It reaches the internet and the devices of your local network, some of which ask for no password. It can send away all \
             it is given: what you export, the files it reads, the tables it works on. A preview already tells it the names of the \
             columns; it learns the title and the origin only when an export starts"
        }
        PermissionKindOwned::Network => {
            "It reaches the internet, the devices of your local network and the programs of this PC, some of which ask for no \
             password. It can send away all it is given: what you export, the files it reads, the tables it works on. A preview \
             already tells it the names of the columns; it learns the title and the origin only when an export starts"
        }
        PermissionKindOwned::Device(_) => "A device of this PC",
        PermissionKindOwned::Opener(opener) if opener == OPENER => {
            "The packets of network cards and USB buses, also what other people and programs send, passwords among it. Scopewright \
             opens what you choose, each time you start a recording, and the program never does so by itself"
        }
        PermissionKindOwned::Opener(_) => {
            "Something the app opens in its place, such as a network card. It gets the bytes and not the source"
        }
        PermissionKindOwned::Newer(_) => "A newer Scopewright may know it",
    }
}

/// What `part` lets a program do.
// spirit-level: allow(function-complexity) one sentence per part, a split would scatter them
fn left(part: OpenPart) -> &'static str {
    match part {
        OpenPart::ReadFiles => "It can read your files.",
        OpenPart::WriteFiles => "It can change and delete your files.",
        OpenPart::FileDetails => "It can see which files you have, their sizes and times, not what is in them.",
        OpenPart::FileModes => "It can change the permissions and times of your files.",
        // Windows lets no confined program reach the programs of its own PC
        OpenPart::Tcp if cfg!(windows) => "It can connect to the internet and the devices of your local network. Some ask for no password.",
        OpenPart::Udp if cfg!(windows) => "It can send and receive single packets (UDP), on the internet and your local network.",
        OpenPart::Tcp => {
            "It can connect to the internet, the devices of your local network and the programs of this PC. Some ask for no \
             password, and some start programs without these limits."
        }
        OpenPart::Udp => "It can send and receive single packets (UDP), on the internet, your local network and this PC.",
        OpenPart::OtherNetwork => "It can use other network protocols, some of which reach the same servers.",
        OpenPart::LocalSockets if cfg!(windows) => {
            "It can reach some services of Windows and of other programs, those that answer every confined program."
        }
        OpenPart::LocalSockets => "It can reach services of your desktop, some of which start programs without these limits.",
        OpenPart::Signals => "It can end your other programs.",
        OpenPart::Scheduling => "It can change how much of the PC's time your other programs get.",
        OpenPart::SharedMemory => "It can reach memory that your other programs share.",
        OpenPart::Keys => "It can reach secrets the system keeps for you, such as those of network drives.",
        OpenPart::Gpu => {
            "It can slow or stop what is on the screen, and learn which graphics processor this PC has. A fault of the driver is a \
             way out of all limits."
        }
        OpenPart::Devices => "It can use devices of this PC.",
        OpenPart::Memory => "It can use memory without a limit; with the graphics processor, the memory it shares with it.",
        OpenPart::Detached => "It can start programs that run on after it.",
        OpenPart::Disk if cfg!(windows) => "It can fill the disk with files of its own, which go when it ends.",
        OpenPart::Disk => "It can fill the disk for a moment: it is ended once it wrote more than you allow.",
        OpenPart::OutlivesApp if cfg!(target_os = "linux") => "It can run on after a crash of Scopewright, until Scopewright starts again.",
        OpenPart::OutlivesApp => "It can run on after a crash of Scopewright.",
        OpenPart::PlainDrives => "It can read and change files on drives without permissions, such as most USB sticks and memory cards.",
        OpenPart::Desktop => "It can use what your programs share, such as the clipboard and what is on the screen.",
        _ => "Something else that this version of Scopewright has no words for.",
    }
}

/// `bytes` for a person, never less than it is.
fn size(bytes: Bytes<u64>) -> String {
    if bytes >= GIB {
        format!("{} GiB", tenths::<TenthGibi>(bytes))
    } else if bytes >= MIB {
        format!("{} MiB", tenths::<TenthMebi>(bytes))
    } else if bytes >= KIB {
        format!("{} KiB", tenths::<TenthKibi>(bytes))
    } else {
        format!("{} bytes", bytes.get())
    }
}

/// `bytes` in ten times the tenths `T`, rounded up; without the tenth where that is none.
fn tenths<T: FixedScale>(bytes: Bytes<u64>) -> String {
    let up: Fixed<Byte, T, u64> = bytes.to_saturating(Rounding::Ceil);
    let tenths = up.get();
    let (whole, tenth) = (tenths / 10, tenths % 10);
    if tenth == 0 {
        whole.to_string()
    } else {
        format!("{whole}.{tenth}")
    }
}

#[cfg(test)]
mod tests {
    use super::{asked, set, size};
    use eventfull_module_api::PermissionKindOwned;
    use eventfull_module_host::Grants;
    use sw_os_traffic::OPENER;
    use ww_si::Bytes;

    #[test]
    fn what_the_app_opens_is_given_and_taken_back_by_its_switch() {
        let (traffic, other) = (PermissionKindOwned::Opener(OPENER.into()), PermissionKindOwned::Opener("org.other".into()));
        let mut grants = Grants::default();
        set(&mut grants, &traffic, true);
        assert!(grants.covers(&traffic), "{grants:?}");
        assert!(!grants.covers(&other), "{grants:?}");
        set(&mut grants, &traffic, false);
        assert_eq!(grants, Grants::default());
    }

    #[test]
    fn a_size_is_never_shown_smaller_than_it_is() {
        for (bytes, text) in [
            (12, "12 bytes"),
            (1024, "1 KiB"),
            (1025, "1.1 KiB"),
            (3 << 29, "1.5 GiB"),
            (4 << 30, "4 GiB"),
        ] {
            assert_eq!(size(Bytes::new(bytes)), text);
        }
        assert!(size(Bytes::new(u64::MAX)).ends_with(" GiB"));
    }

    #[test]
    fn temporary_files_are_asked_for_with_their_size() {
        assert_eq!(
            asked(&PermissionKindOwned::TemporaryFiles(Bytes::new(2 << 30))),
            "Write up to 2 GiB of temporary files"
        );
    }
}
