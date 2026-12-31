//! An interface a capture was made on.

use crate::LinkType;
use ww_api::prelude::*;

/// The path of an interface's type in [ITEMS_CRATE](crate::ITEMS_CRATE).
pub const INTERFACE_PATH: &str = "Interface";
/// The label of the interfaces track of a capture.
pub const INTERFACES_LABEL: &str = "Interfaces";
/// Longest name kept of an interface, in bytes. A longer one is cut between two letters.
pub const INTERFACE_NAME_MAX: usize = 64;
/// Longest comment or description kept, in bytes. A longer one is cut between two letters.
pub const COMMENT_MAX: usize = 1_024;

/// An interface packets were captured on: an instant item at the start of a capture's interfaces track.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct Interface<'i> {
    /// Its number, as the file counts them from 0: the one in [Frame::interface](crate::Frame::interface).
    pub number: u32,
    /// What its frames begin with.
    pub link: LinkType,
    /// Its name, such as `eth0`, where the file says it.
    pub name: Option<MaxLen<&'i str, INTERFACE_NAME_MAX>>,
    /// What it is, in the words of the file.
    pub description: Option<MaxLen<&'i str, COMMENT_MAX>>,
    /// What people noted on it; several comments are a line each.
    pub comment: Option<MaxLen<&'i str, COMMENT_MAX>>,
}
