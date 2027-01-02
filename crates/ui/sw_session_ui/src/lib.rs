//! The session's tabs, its size, saving and recovery, and the dialogs that open files.
//!
//! [`Keeper`] keeps the session (PLAT-8): its size and place on the bottom bar, Save, Save as and the close ask.
//!
//! [`Files`] opens a file (FILE-3): File, Open and a drop on the window.
//!
//! [`ProjectTabs`] draws a tab per open session at the top of the window (PLAT-8); the panels follow the focused one.
//!
//! [`Recoverer`] offers back the spilled untitled projects left in the untitled folder by an earlier quit or crash
//! (PLAT-20): a bar item lists them, each with Open and Discard.
//!
//! [`LastRun`] tells how the last run ended until the person read it, and offers to open what was open (PLAT-85).

mod keep;
mod notice;
mod open;
mod projects;
mod recover;
mod saves;
mod tabs;

// The edges of the crate map; each `as _` goes once code names the crate.
use sw_session as _;

pub use keep::{
    ASK_CANCEL, ASK_CHANGED, ASK_DISCARD, ASK_ELSEWHERE, ASK_FULL_TITLE, ASK_SAVE, ASK_TITLE, ASK_TRY_AGAIN, CLOSE, Keeper, MEMORY,
    QuitAnswer, RunningScripts, SAVE, SAVE_AS, SPILLED, STORAGE, actions, ask_lose, ask_lose_for_good,
};
pub use notice::Notice;
#[cfg(not(target_arch = "wasm32"))]
pub use open::Dialog;
pub use open::{
    ANCHOR_FIELD, ANCHOR_THEM, Ask, DONT_IMPORT, DONT_OPEN, Dialogs, DropAt, EACH_FILE, Files, Filter, Folders, IMPORT, IMPORT_ANY,
    IMPORT_AUDIO, IMPORT_DATA, IMPORT_MODEL, IMPORT_PCAP, IMPORTERS_GROUP, KEEP, KEEP_APART, KEEP_IN_RAM, LEAVE_FAR, MENU_MODULES_MAX,
    MOVE_NEAR, NEW_TRACK, NO_DIALOG, ONTO, OPEN, PLACED, PickKind, PickedData, PickedDbc, Picker, Place, ReaderChoices, SPILL_FIRST, START,
    TIME_FIELD, UNDATED, actions as open_actions,
};
pub use projects::{DOWNLOAD, NAME_CANCEL, NAME_FIELD, NAME_TITLE, OPEN_FOLDER, Projects, RECENT, actions as project_actions};
pub use recover::{LAST_RUN, LastRun, Recoverer, UNTITLED};
pub use saves::{NoDialog, Saves};
pub use sw_panels::Api;
pub use tabs::{BACK, KEEPS_ONE, NEW_PROJECT, OWN_WINDOW, ProjectTabs, RESET_DEMO, colour_of};
