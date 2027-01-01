//! Panel file commands: what the panels of a project say, show and set (DEV-41).
//!
//! [PanelsApi] is the `panels` area of the command API root (`sw_api`). A panel is the file `files/panels/NAME.kdl` of the
//! project, written with `data.put_file`. An agent checks it here, opens it for the person, reads what its parts show and sets
//! a value or makes a call by a part.
//!
//! A part grants nothing. `set` and `press` write or call the item behind the part as a command of the same caller, so the gate
//! judges that item as it does without a panel. The person's permission for the list of a panel is for the person's own clicks.
#![cfg_attr(not(feature = "std"), no_std)]

mod check;
mod error;
mod list;
mod shown;

pub use check::*;
pub use error::*;
pub use list::*;
pub use shown::*;

use sw_api_types::Role;
#[cfg(feature = "std")]
use sw_api_types::RoleOwned;
use sw_layouts_api::OpenedWidget;
use ww_api::prelude::*;

/// Longest name of a panel, in bytes: its file has the ending `.kdl` and at most 255.
pub const PANEL_NAME_MAX: usize = 251;
/// Longest text of a panel that a call carries, in bytes. A file may be longer.
pub const PANEL_TEXT_MAX: usize = 65_536;
/// Longest id of a part or an entry of a panel, in bytes.
pub const PANEL_ID_MAX: usize = 48;
/// Longest label or title, in bytes.
pub const PANEL_LABEL_MAX: usize = 120;
/// Longest path of names to an item, and longest line on one, in bytes.
pub const PANEL_LINE_MAX: usize = 320;
/// Longest text that says why, in bytes.
pub const PANEL_WHY_MAX: usize = 320;
/// Longest value, in bytes.
pub const PANEL_VALUE_MAX: usize = 512;
/// Most panels one answer lists.
pub const PANELS_LISTED_MAX: usize = 64;
/// Most lines on what one panel uses in a list.
pub const PANEL_USES_LISTED_MAX: usize = 32;
/// Most parts of a panel.
pub const PANEL_PARTS_MAX: usize = 512;
/// Most entries of a panel.
pub const PANEL_ENTRIES_MAX: usize = 255;
/// Most faults one check tells.
pub const PANEL_FAULTS_MAX: usize = 16;
/// Most findings on the parts of one panel.
pub const PANEL_BINDINGS_MAX: usize = 1_024;
/// Most devices a call chooses.
pub const PANEL_ROLES_MAX: usize = 16;

/// Commands that check, open, read and use the panel files of a project.
#[ww_trait(local = "Panels")]
pub trait PanelsApi {
    /// The panels of the project, by name: what each uses and sets, and whether the person allowed it that on this PC.
    #[effect(read)]
    fn list() -> Result<PanelList<'i>, PanelError<'i>>;

    /// Checks a text or a file of the project: the faults with their lines, and what each part finds now on the connected
    /// devices. `devices` chooses a device where several have the API.
    #[effect(read)]
    fn check(
        panel: PanelText<'i>,
        devices: Option<MaxLen<RefVec<'i, PanelRole<'i>>, PANEL_ROLES_MAX>>,
    ) -> Result<PanelCheck<'i>, PanelError<'i>>;

    /// Shows the panel `name` in a tile, as a double click on its file does. `layouts.open_widget` with the kind `panel-file`
    /// takes a place too.
    #[effect(edit)]
    fn open(name: MaxLen<&'i str, PANEL_NAME_MAX>) -> Result<OpenedWidget<'i>, PanelError<'i>>;

    /// What each part of the panel `name` shows now: its value with the unit, or why it is off. It reads the devices once.
    #[effect(read)]
    fn read(
        name: MaxLen<&'i str, PANEL_NAME_MAX>,
        devices: Option<MaxLen<RefVec<'i, PanelRole<'i>>, PANEL_ROLES_MAX>>,
    ) -> Result<PanelShown<'i>, PanelError<'i>>;

    /// Sets the part `part` of the panel `name` to `value`, as a person types it: `3.3`, `3300 mV`, `on`, the label of a
    /// choice. The item behind it is written as a command of its own, which asks the person as a write without a panel does.
    #[effect(edit)]
    fn set(
        name: MaxLen<&'i str, PANEL_NAME_MAX>,
        part: MaxLen<&'i str, PANEL_ID_MAX>,
        value: MaxLen<&'i str, PANEL_VALUE_MAX>,
        devices: Option<MaxLen<RefVec<'i, PanelRole<'i>>, PANEL_ROLES_MAX>>,
    ) -> Result<PanelDone<'i>, PanelError<'i>>;

    /// Presses the button `part` of the panel `name`. The method behind it is called as a command of its own, which asks the
    /// person as a call without a panel does: each time for one that resets or destroys.
    #[effect(edit)]
    fn press(
        name: MaxLen<&'i str, PANEL_NAME_MAX>,
        part: MaxLen<&'i str, PANEL_ID_MAX>,
        devices: Option<MaxLen<RefVec<'i, PanelRole<'i>>, PANEL_ROLES_MAX>>,
    ) -> Result<PanelDone<'i>, PanelError<'i>>;
}

/// Which connected device an entry of a panel stands for. Without one it is the device whose role is the entry's id, else the
/// only one with that API.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct PanelRole<'i> {
    /// The id of the entry in the panel: `psu`.
    pub device: MaxLen<&'i str, PANEL_ID_MAX>,
    /// The role of the connected device: `supply0`.
    pub role: Role<'i>,
}

/// What a part of a panel did.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct PanelDone<'i> {
    /// What it wrote or called: `devices.psu0.output.voltage`, or `settings/timeline.fold_lanes`.
    pub target: MaxLen<&'i str, PANEL_LINE_MAX>,
    /// The value it has then, with its unit, or what the call answered.
    pub said: MaxLen<&'i str, PANEL_VALUE_MAX>,
}

/// `Panels`, the area as an async trait that `sw_panel_commands` implements.
#[cfg(feature = "local")]
mod local {
    wire_weaver::ww_codegen!(crate::PanelsApi, local_trait = "Panels");
}
#[cfg(feature = "local")]
pub use local::{Panels, PanelsDyn};
