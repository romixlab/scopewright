//! The Robot view (FILE-32): a robot of the project in the pose of the playhead, and its joints with the tracks that move them.
//!
//! It is the widget kind [ROBOT_VIEW], opened on a pose set of the project. Every change goes through the commands of `poses`, so
//! an agent does the same. [ModelImports] is the window that shows a robot or a mesh of this computer before it is taken in.

mod binding;
#[cfg(not(target_arch = "wasm32"))]
mod export;
mod ghosts;
mod guides;
mod import;
mod joints;
mod legend;
mod model;
mod offers;
mod panel;
mod picking;
#[cfg(not(target_arch = "wasm32"))]
mod portrait;
mod putting;
#[cfg(not(target_arch = "wasm32"))]
mod row;
mod rows;
mod scene;
mod setpoint;
mod shown;
mod widget;
mod wizard;
mod words;
mod worst;

pub use import::ModelImports;
#[cfg(not(target_arch = "wasm32"))]
pub use portrait::RobotPortrait;
#[cfg(not(target_arch = "wasm32"))]
pub use row::{PICTURES_MAX, RobotRow, RowViewer, Shot};
pub use sw_poses::ROBOT_VIEW;
pub use sw_poses::import::{ROBOT_ENDINGS, is_model};
pub use widget::{RobotWidget, is_robot};
