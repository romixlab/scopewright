//! Pictures of circuit boards, for any device (DEV-39).
//!
//! [read] takes the texts of two files and gives a [Picture]: millimetres, turned as the board lies on the bench, its
//! corner at 0, 0.
//!
//! - `NAME.board.toml` is the snapshot of a `KiCad` board that `vz board pull` writes. Nobody edits it.
//! - `NAME.picture.toml` is written by hand and may be left out. It names what a person wants to see:
//!
//! ```toml
//! format = 1
//! name = "Relay board"
//! about = "Two relays and their driver."
//! side = "front"                # or back; front when left out
//! turn = 270                    # degrees clockwise: 0, 90, 180 or 270; 0 when left out
//! hide = ["TP*"]                # parts that are not drawn; a star at the end stands for any rest
//!
//! [[part]]                      # a part that stands out; the others are pale boxes
//! ref = "J1"
//! name = "Header"
//! about = "To the bench supply."
//! kind = "header"               # chip, plug or header; guessed from its pads when left out
//!
//! [[net]]                       # what every pin on this net is called and carries
//! net = "/Drive/RL1_EXT"
//! name = "R1"
//! about = "One end of the relay contact."
//! carries = "power"             # power, ground, data, contract, sideband, signal or nothing
//! value = "relay.0"             # the property of the device that says whether it is live, or "always"
//!
//! [[pin]]                       # one pin that differs from its net; the same keys
//! part = "J1"
//! number = "3"
//! name = "key"
//! ```
//!
//! A name that the snapshot does not have is refused with its line, so a board that changed under its picture is
//! noticed. Without this file every connector stands out under its reference.
//!
//! Both files count as untrusted: sizes and counts have limits, and an error is a [PcbError] with the file and the line.

mod error;
mod naming;
mod picture;
mod place;
mod snapshot;
mod source;

pub use error::{File, PcbError, Why};
pub use naming::{Carries, Kind, Lit, Live, PARTS_MAX};
pub use picture::{Hole, Part, Picture, Pin};
pub use place::{Area, Mm, Point};
pub use source::{BOARD_BYTES_MAX, PICTURE_BYTES_MAX};

/// The picture of the board in the snapshot `board`, named by the picture file `picture` where there is one.
///
/// # Errors
///
/// A text that is too long or no such file, a limit passed, a number or a shape that no board has, and a name in
/// `picture` that `board` does not have. See [Why].
pub fn read(board: &str, picture: Option<&str>) -> Result<Picture, PcbError> {
    let board = source::Source::new(File::Board, board)?;
    let snapshot = snapshot::read(board)?;
    let Some(picture) = picture else {
        return Ok(picture::draw(&snapshot, None));
    };
    let picture = source::Source::new(File::Picture, picture)?;
    let naming = naming::read(picture, &snapshot)?;
    Ok(picture::draw(&snapshot, Some(&naming)))
}
