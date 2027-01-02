//! What the panels of a device share: the panel itself, its role, its questions and its live feed (PLAT-75).
//!
//! A [DeviceView] draws one model of a device and says what the person asked for. [role_panel!] submits it as a panel of a
//! role's device, which [RoleWidget] carries as a widget. A [DevicePanel] finds the device, keeps the model up to date and
//! sends the requests; a dangerous one asks first at the panel's foot (DEV-34), on the [PanelApi] of the panel. A panel that calls
//! by itself asks through [OwnQuestions] (DEV-27). [LiveFeed] gives what the device sends to the live values of the panel's small lanes. [firmware] tells how far the session's
//! firmware updates are.
//!
//! What every panel shares, one of no device too, is in [sw_panels].

pub mod firmware;

mod card;
mod device;
mod feed;
mod own;
mod question;
mod role;
mod view;

pub use card::DeviceCard;
pub use device::{DevicePanel, held_back, role_colour};
pub use feed::{LiveFeed, PlanPace};
pub use own::OwnQuestions;
pub use question::{About, PanelApi};
pub use role::{Place, RolePanel, RolePanelKind, RoleWidget};
pub use view::{DeviceView, ViewPanel};

/// For [role_panel!].
#[doc(hidden)]
pub use sw_panels::{TraitName, WidgetKind, inventory};
