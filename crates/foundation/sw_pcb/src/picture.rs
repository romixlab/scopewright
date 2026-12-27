//! The picture of a board, ready to be drawn.

use crate::naming::{Carries, Kind, Lit, Live, Naming, PARTS_MAX};
use crate::place::{Area, Mm, Point, Turn, View};
use crate::snapshot::{Footprint, Side, Snapshot};
use std::collections::{BTreeSet, HashMap};

/// How far a mounting hole's part may be from its hole.
const SAME: Mm = Mm(0.01);

/// A board as it is drawn: in millimetres, its corner at 0, 0.
#[derive(Debug, Clone, PartialEq)]
pub struct Picture {
    /// What the board is called.
    pub name: String,
    /// What it is; may be empty.
    pub about: String,
    /// The corners of its edge.
    pub outline: Vec<Point>,
    /// The corners of each shape that is cut out of it.
    pub cutouts: Vec<Vec<Point>>,
    /// Its drilled holes.
    pub holes: Vec<Hole>,
    /// The parts that do not stand out, each a box.
    pub small: Vec<Area>,
    /// The parts that stand out, at most [PARTS_MAX].
    pub parts: Vec<Part>,
}

/// A drilled hole.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hole {
    /// Its middle.
    pub at: Point,
    /// How wide it is.
    pub diameter: Mm,
}

/// A part that stands out.
#[derive(Debug, Clone, PartialEq)]
pub struct Part {
    /// Its reference on the board: `J501`.
    pub reference: String,
    /// What it is called.
    pub name: String,
    /// What it is for; may be empty.
    pub about: String,
    /// How it is drawn.
    pub kind: Kind,
    /// The box around it.
    pub body: Area,
    /// The corners of its real outline; empty where it is its box.
    pub outline: Vec<Point>,
    /// Its line work.
    pub lines: Vec<Vec<Point>>,
    /// Its pins, in the order of the board's file.
    pub pins: Vec<Pin>,
}

/// A pin of a part.
#[derive(Debug, Clone, PartialEq)]
pub struct Pin {
    /// Its number on the part: `A5`.
    pub number: String,
    /// What it is called.
    pub name: String,
    /// What it is for; may be empty.
    pub about: String,
    /// Its net on the board; `None` where the snapshot names none.
    pub net: Option<String>,
    /// What it carries.
    pub carries: Carries,
    /// When it is live; `None` where nothing tells it.
    pub live: Option<Live>,
    /// Where its pads are.
    pub pads: Vec<Area>,
}

impl Picture {
    /// The part `reference`.
    #[must_use]
    pub fn part(&self, reference: &str) -> Option<&Part> {
        self.parts.iter().find(|part| part.reference == reference)
    }
}

impl Pin {
    /// How it stands, with `state` telling how the property of a path does.
    #[must_use]
    pub fn lit(&self, state: impl Fn(&str) -> Lit) -> Lit {
        match &self.live {
            Some(Live::Always) => Lit::On,
            Some(Live::With(property)) => state(property),
            None => Lit::Off,
        }
    }
}

impl Part {
    /// The pin `number`.
    #[must_use]
    pub fn pin(&self, number: &str) -> Option<&Pin> {
        self.pins.iter().find(|pin| pin.number == number)
    }
}

/// The picture of the board `snapshot` with the names of `naming`.
pub(crate) fn draw(snapshot: &Snapshot, naming: Option<&Naming>) -> Picture {
    let side = naming.map_or(Side::default(), |naming| naming.side);
    let turn = naming.map_or(Turn::default(), |naming| naming.turn);
    let outline = snapshot.outline();
    let view = View::new(&outline, side == Side::Back, turn);
    let seen = |points: Vec<Point>| -> Vec<Point> { points.into_iter().map(|p| view.of(p)).collect() };
    let shown = || snapshot.footprints.iter().filter(|part| part.side == side);
    let parts: Vec<Part> = match naming {
        Some(naming) => {
            let there: HashMap<&str, &Footprint> = shown().map(|part| (part.reference.get_ref().as_str(), part)).collect();
            let named = naming.parts.iter();
            let drawn = named.filter_map(|named| part(there.get(named.reference.get_ref().as_str())?, Some(naming), view));
            drawn.collect()
        }
        None => shown()
            .filter(|part| part.connector)
            .take(PARTS_MAX)
            .filter_map(|connector| part(connector, None, view))
            .collect(),
    };
    let standing: BTreeSet<&str> = parts.iter().map(|part| part.reference.as_str()).collect();
    let is_small = |part: &&Footprint| {
        let reference = part.reference.get_ref().as_str();
        part.is_body() && !standing.contains(reference) && !naming.is_some_and(|naming| naming.hides(reference)) && !is_hole(part, snapshot)
    };
    let small = shown().filter(is_small).filter_map(|part| boxed(part, view)).collect();
    Picture {
        name: naming.map_or_else(|| file_stem(&snapshot.board).to_owned(), |naming| naming.name.clone()),
        about: naming.map(|naming| naming.about.clone()).unwrap_or_default(),
        cutouts: snapshot.cutouts().map(seen).collect(),
        holes: snapshot.holes().map(|hole| Hole { at: view.of(hole.at), diameter: hole.diameter }).collect(),
        outline: seen(outline),
        small,
        parts,
    }
}

/// Whether `part` only stands for a mounting hole, which is drawn as a hole.
fn is_hole(part: &Footprint, snapshot: &Snapshot) -> bool {
    part.pads.iter().all(|pad| pad.number.is_none()) && snapshot.holes().any(|hole| hole.at.distance(part.at()) < SAME)
}

/// The box around `part` in the picture.
fn boxed(part: &Footprint, view: View) -> Option<Area> {
    Area::around(part.corners()?.map(|p| view.of(p)))
}

/// The part `footprint` that stands out; `None` for one that nothing is drawn of.
fn part(footprint: &Footprint, naming: Option<&Naming>, view: View) -> Option<Part> {
    let reference = footprint.reference.get_ref();
    let named = naming.and_then(|naming| naming.parts.iter().find(|part| part.reference.get_ref() == reference));
    let guess = match (footprint.connector, footprint.is_header()) {
        (true, true) => Kind::Header,
        (true, false) => Kind::Plug,
        (false, _) => Kind::Chip,
    };
    let outline = footprint.outline().into_iter().map(|p| view.of(p));
    let lines = footprint.lines().map(|line| line.into_iter().map(|p| view.of(p)).collect());
    Some(Part {
        reference: reference.clone(),
        name: named.map_or(reference, |named| &named.name).clone(),
        about: named.map_or(&footprint.value, |named| &named.about).clone(),
        kind: named.and_then(|named| named.kind).unwrap_or(guess),
        body: boxed(footprint, view)?,
        outline: outline.collect(),
        lines: lines.collect(),
        pins: pins(footprint, naming, view),
    })
}

/// The pins of `footprint`: pads of one number are one pin, and one without a number is none.
fn pins(footprint: &Footprint, naming: Option<&Naming>, view: View) -> Vec<Pin> {
    let mut pins: Vec<Pin> = Vec::new();
    let mut places: HashMap<&str, usize> = HashMap::new();
    for pad in &footprint.pads {
        let Some(number) = pad.number.as_deref().filter(|number| !number.is_empty()) else {
            continue;
        };
        let Some(area) = Area::around(footprint.pad_corners(pad).map(|p| view.of(p))) else {
            continue;
        };
        if let Some(pin) = places.get(number).and_then(|at| pins.get_mut(*at)) {
            pin.pads.push(area);
            continue;
        }
        places.insert(number, pins.len());
        let net = pad.net.as_deref();
        let said = naming.map(|naming| naming.pin(footprint.reference.get_ref(), number, net)).unwrap_or_default();
        pins.push(Pin {
            number: number.to_owned(),
            name: said.name.unwrap_or_else(|| net.map_or(number, last_name).to_owned()),
            about: said.about.unwrap_or_default(),
            net: net.map(str::to_owned),
            carries: said.carries.unwrap_or_default(),
            live: said.value,
            pads: vec![area],
        });
    }
    pins
}

/// The last part of a net's name: `RL1_EXT` of `/Drive/RL1_EXT`.
fn last_name(net: &str) -> &str {
    net.rsplit('/').find(|part| !part.is_empty()).unwrap_or(net)
}

/// The name of a file without its folders and its ending.
fn file_stem(path: &str) -> &str {
    let file = path.rsplit(['/', '\\']).next().unwrap_or(path);
    file.rsplit_once('.').map_or(file, |(stem, _)| stem)
}
