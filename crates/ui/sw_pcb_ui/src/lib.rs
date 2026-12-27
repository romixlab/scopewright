//! A board's picture as a panel draws it (DEV-39): its parts with outline, line work and pins, each pin in the colour of
//! what it carries.
//!
//! [Drawn] holds the [Picture] that `sw_pcb` read and the [Board] made of it, so a panel has the names and the drawing
//! in one place.

use std::fmt::Write as _;
use sw_pcb::{Area, Carries, Kind, Lit, Part, Picture, Pin, Point};
use ve_device::{BandTone, Board, BoardPart, PathError};

/// A board's picture and the drawing of it.
#[derive(Debug, Clone)]
pub struct Drawn {
    picture: Picture,
    board: Board,
}

impl Drawn {
    /// The drawing of `picture`. It takes too long for every frame: make it once.
    ///
    /// # Errors
    ///
    /// The edge of the board, or a shape cut out of it, crosses itself.
    pub fn new(picture: Picture) -> Result<Self, PathError> {
        let mut board = Board::new(&closed(&picture.outline))?.small_parts(picture.small.iter().map(boxed));
        for cutout in &picture.cutouts {
            board = board.cutout(&closed(cutout))?;
        }
        for hole in &picture.holes {
            board = board.hole([hole.at.x, hole.at.y], hole.diameter.0);
        }
        for part in &picture.parts {
            board = board.part(drawn(part)?);
        }
        Ok(Self { picture, board })
    }

    /// What `ve_device::BoardPicture` draws.
    #[must_use]
    pub fn board(&self) -> &Board {
        &self.board
    }

    /// The names of its parts and pins.
    #[must_use]
    pub fn picture(&self) -> &Picture {
        &self.picture
    }

    /// The colour of the pin `number` of `part`, with `state` telling how a property of the device stands.
    pub fn tone(&self, part: &str, number: &str, state: impl Fn(&str) -> Lit) -> BandTone {
        let pin = self.picture.part(part).and_then(|part| part.pin(number));
        pin.map_or(BandTone::Off, |pin| tone(pin, state))
    }
}

/// The colour of `pin`, with `state` telling how a property of the device stands.
pub fn tone(pin: &Pin, state: impl Fn(&str) -> Lit) -> BandTone {
    match (pin.lit(state), pin.carries) {
        (Lit::Off, _) | (_, Carries::Ground | Carries::Nothing) => BandTone::Off,
        (Lit::Fault, _) => BandTone::Trouble,
        (Lit::On, Carries::Power) => BandTone::On,
        (Lit::On, Carries::Data) => BandTone::Kind(ve_device::Kind::Data),
        (Lit::On, Carries::Contract) => BandTone::Kind(ve_device::Kind::Contract),
        (Lit::On, Carries::Sideband) => BandTone::Kind(ve_device::Kind::Sideband),
        (Lit::On, Carries::Signal) => BandTone::Kind(ve_device::Kind::Header),
    }
}

/// `part` as `ve_device` draws it.
fn drawn(part: &Part) -> Result<BoardPart, PathError> {
    let body = boxed(&part.body);
    let drawn = match part.kind {
        Kind::Chip | Kind::Header => BoardPart::chip(&part.reference, body),
        Kind::Plug => BoardPart::plug(&part.reference, body),
    };
    // an outline that crosses itself has no inside to fill, but the part still has its box
    let shaped = if part.outline.is_empty() {
        None
    } else {
        drawn.clone().shape(&closed(&part.outline)).ok()
    };
    let mut path = String::new();
    for line in &part.lines {
        add(&mut path, line);
    }
    let mut drawn = shaped.unwrap_or(drawn).lines(&path)?;
    for pin in &part.pins {
        for pad in &pin.pads {
            drawn = with_pad(drawn, part.kind, &pin.number, pad);
        }
    }
    Ok(drawn)
}

fn with_pad(part: BoardPart, kind: Kind, number: &str, pad: &Area) -> BoardPart {
    let middle = pad.middle();
    let (middle, width) = ([middle.x, middle.y], pad.width().0);
    match (kind, number) {
        (Kind::Header, "1") => part.first_pin(number, middle, width),
        (Kind::Header, _) => part.pin(number, middle, width),
        (Kind::Chip | Kind::Plug, _) => part.contact(number, boxed(pad)),
    }
}

/// A box as `ve_device` takes it: left, top, width, height.
fn boxed(area: &Area) -> [f32; 4] {
    [area.min.x, area.min.y, area.width().0, area.height().0]
}

/// The SVG path of a closed line through `points`.
fn closed(points: &[Point]) -> String {
    let mut path = String::new();
    add(&mut path, points);
    path.push('Z');
    path
}

/// Adds the line through `points` to an SVG path.
fn add(path: &mut String, points: &[Point]) {
    for (step, Point { x, y }) in ["M"].into_iter().chain(std::iter::repeat("L")).zip(points) {
        write!(path, "{step}{x} {y}").expect("a String takes every text");
    }
}
