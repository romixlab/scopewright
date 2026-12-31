//! Frames: every link, joint, model and `<frame>` has one, seen from another by name or by where it stands.

use super::files::Version;
use crate::error::{RobotError, Why};
use crate::place::Place;
use crate::tree::PartIndex;
use crate::xml::El;
use exact_units::units::Item;
use exact_units::{Bytes, Count};
use std::collections::HashMap;
use std::collections::hash_map::Entry;

/// The most frames of a robot, and the most models in it.
const FRAMES_MAX: Count<Item, u32> = Count::new(16_384);
const MODELS_MAX: u32 = 1_024;
/// How deep models may lie in each other. A file that includes itself ends here.
const DEPTH_MAX: u32 = 32;
/// The longest name of anything, with the names of the models it is in.
const NAME_LEN_MAX: Bytes<u64> = Bytes::new(1_024);

/// What separates the names of a model and of what is in it.
pub(super) const INSIDE: &str = "::";
/// The name every model has for its own frame.
const OWN: &str = "__model__";
/// The name of what does not move.
pub(super) const WORLD: &str = "world";

/// Which frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) struct FrameAt(usize);

/// Which model, as the scope of the names in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct ScopeAt(usize);

/// A frame as the file says it.
#[derive(Clone, Copy)]
pub(super) enum To<'a> {
    Frame(FrameAt),
    /// By a name in the scope; `what` is where the file has it.
    Named {
        what: &'static str,
        name: &'a str,
    },
}

/// What a frame moves with.
#[derive(Clone, Copy)]
pub(super) enum Held<'a> {
    World,
    Part(PartIndex),
    To(To<'a>),
    /// The first link of a model, or the one it names.
    Model(ScopeAt),
}

/// What a frame moves with in the end.
#[derive(Clone, Copy)]
pub(super) enum Holder {
    World,
    Part(PartIndex),
    /// It is the frame of a model without a link.
    Nothing,
}

/// One frame.
pub(super) struct Frame<'a> {
    /// The element that says its place.
    pub(super) element: El<'a>,
    pub(super) scope: ScopeAt,
    /// What its place is seen from; `None` is the world.
    pub(super) base: Option<To<'a>>,
    pub(super) place: Place,
    pub(super) held: Held<'a>,
}

/// A model: its frame, and the names in it.
struct Scope<'a> {
    version: Version,
    model: FrameAt,
    depth: u32,
    /// The names of the models it is in, before every name in it.
    prefix: String,
    names: HashMap<&'a str, FrameAt>,
    /// The scope that has its names instead, where the model is merged into that.
    merged_into: Option<ScopeAt>,
    canonical: Option<&'a str>,
    first_link: Option<FrameAt>,
    first_model: Option<FrameAt>,
    /// The frame in it that is put where the model is said to be.
    placement: Option<&'a str>,
}

/// What is known of a model when it begins.
pub(super) struct Opening<'a> {
    pub(super) name: &'a str,
    pub(super) version: Version,
    pub(super) is_merged: bool,
    pub(super) canonical: Option<&'a str>,
    pub(super) placement: Option<&'a str>,
}

/// All frames of a robot.
pub(super) struct Frames<'a> {
    list: Vec<Frame<'a>>,
    scopes: Vec<Scope<'a>>,
    /// The scope that a frame of a model opens.
    inner: HashMap<FrameAt, ScopeAt>,
    /// Where each frame is in the world, once [`Self::settle`] is done.
    places: Vec<Place>,
    /// What each moves with, likewise.
    holders: Vec<Holder>,
}

impl<'a> Frames<'a> {
    /// The frame of a world alone, which is the first, and its scope.
    pub(super) fn new(world: El<'a>, version: Version) -> (Self, ScopeAt) {
        let (frame, scope) = (FrameAt(0), ScopeAt(0));
        let of_world = Frame {
            element: world,
            scope,
            base: None,
            place: Place::default(),
            held: Held::World,
        };
        let world = Scope {
            version,
            model: frame,
            depth: 0,
            prefix: String::new(),
            names: HashMap::from([(WORLD, frame)]),
            merged_into: None,
            canonical: None,
            first_link: None,
            first_model: None,
            placement: None,
        };
        let frames = Self {
            list: vec![of_world],
            scopes: vec![world],
            inner: HashMap::new(),
            places: Vec::new(),
            holders: Vec::new(),
        };
        (frames, scope)
    }

    /// Adds a frame.
    fn push(&mut self, frame: Frame<'a>) -> Result<FrameAt, RobotError> {
        if self.list.len() >= FRAMES_MAX.get() as usize {
            return Err(frame.element.refuse(Why::TooMany { what: "links, joints and frames", most: FRAMES_MAX.get() }));
        }
        self.list.push(frame);
        Ok(FrameAt(self.list.len() - 1))
    }

    /// Adds a frame with a name, and says its name with those of the models it is in.
    pub(super) fn add(&mut self, frame: Frame<'a>, name: &'a str) -> Result<(FrameAt, String), RobotError> {
        let (element, scope, held) = (frame.element, frame.scope, frame.held);
        let whole = format!("{}{name}", self.prefix(element, scope, name)?);
        let at = self.push(frame)?;
        self.name(element, scope, (name, at), matches!(held, Held::Part(_)))?;
        Ok((at, whole))
    }

    /// What stands before the name `name` in this scope. A name that nothing can have is refused.
    fn prefix(&self, element: El<'a>, scope: ScopeAt, name: &str) -> Result<&str, RobotError> {
        let prefix = self.scopes.get(scope.0).map_or("", |scope| scope.prefix.as_str());
        let len = prefix.len().saturating_add(name.len()) as u64;
        if Bytes::new(len) > NAME_LEN_MAX || name.is_empty() || matches!(name, WORLD | OWN) {
            return Err(element.bad("name", name));
        }
        Ok(prefix)
    }

    /// Notes the name of a frame in its scope.
    fn name(&mut self, element: El<'a>, scope: ScopeAt, (name, at): (&'a str, FrameAt), is_link: bool) -> Result<(), RobotError> {
        let names_of = self.names_of(scope);
        // a merged model has a first link of its own, and it may be that of the model around it
        for scope in [scope, names_of] {
            if let Some(scope) = self.scopes.get_mut(scope.0).filter(|_| is_link) {
                scope.first_link.get_or_insert(at);
            }
        }
        let Some(scope) = self.scopes.get_mut(names_of.0) else {
            return Ok(());
        };
        match scope.names.entry(name) {
            Entry::Vacant(there) => {
                there.insert(at);
            }
            Entry::Occupied(_) if scope.version >= Count::new(7) => return Err(element.bad("the name of a second thing", name)),
            // before SDF 1.7 a link and a joint may share a name, and only links are ever named
            Entry::Occupied(mut there) if is_link => {
                there.insert(at);
            }
            Entry::Occupied(_) => {}
        }
        Ok(())
    }

    /// How deep a model in this scope lies; refused where that is too deep, or where there are too many.
    fn depth_in(&self, element: El<'a>, outer: ScopeAt) -> Result<u32, RobotError> {
        let depth = self.scopes.get(outer.0).map_or(0, |outer| outer.depth.saturating_add(1));
        if depth > DEPTH_MAX {
            return Err(element.refuse(Why::TooMany { what: "models in models", most: DEPTH_MAX }));
        }
        if self.scopes.len() > MODELS_MAX as usize {
            return Err(element.refuse(Why::TooMany { what: "models", most: MODELS_MAX }));
        }
        Ok(depth)
    }

    /// Begins a model with this frame. Its scope may use names that come later.
    pub(super) fn open(&mut self, mut frame: Frame<'a>, opening: &Opening<'a>) -> Result<ScopeAt, RobotError> {
        let (element, outer) = (frame.element, frame.scope);
        let scope = ScopeAt(self.scopes.len());
        let depth = self.depth_in(element, outer)?;
        frame.held = Held::Model(scope);
        let before = self.prefix(element, outer, opening.name)?.to_owned();
        let is_merged = opening.is_merged && depth > 1;
        // the outermost model is the robot, and its name stands before nothing
        let prefix = if is_merged || depth <= 1 {
            before
        } else {
            format!("{before}{}{INSIDE}", opening.name)
        };
        let merged_into = is_merged.then(|| self.names_of(outer));
        let model = self.push(frame)?;
        if !is_merged {
            self.name(element, outer, (opening.name, model), false)?;
            let names = self.names_of(outer);
            if let Some(outer) = self.scopes.get_mut(names.0) {
                outer.first_model.get_or_insert(model);
            }
        }
        self.inner.insert(model, scope);
        self.scopes.push(Scope {
            version: opening.version,
            model,
            depth,
            prefix,
            names: HashMap::new(),
            merged_into,
            canonical: opening.canonical,
            first_link: None,
            first_model: None,
            placement: opening.placement,
        });
        Ok(scope)
    }

    /// The scope that has the names of this one.
    fn names_of(&self, scope: ScopeAt) -> ScopeAt {
        self.scopes.get(scope.0).and_then(|scope| scope.merged_into).unwrap_or(scope)
    }

    /// The version of the file a scope is in.
    pub(super) fn version(&self, scope: ScopeAt) -> Version {
        self.scopes.get(scope.0).map(|scope| scope.version).unwrap_or_default()
    }

    /// The frame of the model with this scope.
    pub(super) fn model(&self, scope: ScopeAt) -> FrameAt {
        self.scopes.get(scope.0).map_or(FrameAt(0), |scope| scope.model)
    }

    /// The frame with this name, as the scope sees it: `a::b` is b in the model a.
    fn find(&self, scope: ScopeAt, name: &str) -> Option<FrameAt> {
        // no longer one is ever noted, and many may ask for it
        if Bytes::new(name.len() as u64) > NAME_LEN_MAX {
            return None;
        }
        let (mut scope, mut name) = (scope, name);
        loop {
            if name == OWN {
                return Some(self.model(scope));
            }
            let names = &self.scopes.get(self.names_of(scope).0)?.names;
            // older programs wrote a model with others in it as one, with such names in it
            if let Some(there) = names.get(name) {
                return Some(*there);
            }
            let (first, rest) = name.split_once(INSIDE)?;
            scope = *self.inner.get(names.get(first)?)?;
            name = rest;
        }
    }

    /// The frame that `to` means, said by `element` in this scope.
    pub(super) fn resolve(&self, element: El<'_>, scope: ScopeAt, to: To<'_>) -> Result<FrameAt, RobotError> {
        match to {
            To::Frame(at) => Ok(at),
            To::Named { what, name } => self.find(scope, name).ok_or_else(|| element.bad(what, name)),
        }
    }

    /// Works out where every frame is, and what holds it. All must be there by now.
    pub(super) fn settle(&mut self) -> Result<(), RobotError> {
        let base = |frame: &Frame<'a>| frame.base.map(|to| self.resolve(frame.element, frame.scope, to)).transpose();
        let bases = self.list.iter().map(base).collect::<Result<Vec<_>, _>>()?;
        // the innermost models first: a frame in one may be what places the model around it
        for scope in (0..self.scopes.len()).rev() {
            self.put_by_placement(ScopeAt(scope), &bases)?;
        }
        self.places = self.all_places(&bases)?;
        self.holders = self.all_holders()?;
        Ok(())
    }

    /// Moves a model so that its placement frame, and not its own, is where the file puts it.
    fn put_by_placement(&mut self, scope: ScopeAt, bases: &[Option<FrameAt>]) -> Result<(), RobotError> {
        let Some((model, name)) = self.scopes.get(scope.0).and_then(|scope| Some((scope.model, scope.placement?))) else {
            return Ok(());
        };
        let Some(element) = self.list.get(model.0).map(|frame| frame.element) else {
            return Ok(());
        };
        let mut at = self.resolve(element, scope, To::Named { what: "placement_frame", name })?;
        let mut place = Place::default();
        for _ in 0..self.list.len() {
            if at == model {
                break;
            }
            let (Some(frame), Some(Some(base))) = (self.list.get(at.0), bases.get(at.0)) else {
                break;
            };
            place = frame.place.then(place);
            at = *base;
        }
        // it goes round, or leads out of the model
        if at != model {
            return Err(element.bad("placement_frame", name));
        }
        if let Some(frame) = self.list.get_mut(model.0) {
            frame.place = frame.place.then(place.back());
        }
        Ok(())
    }

    /// The place of every frame in the world.
    fn all_places(&self, bases: &[Option<FrameAt>]) -> Result<Vec<Place>, RobotError> {
        let mut places = vec![Place::default(); self.list.len()];
        for at in self.outwards(bases)? {
            let base = bases.get(at.0).copied().flatten();
            let from = base.and_then(|base| places.get(base.0)).copied().unwrap_or_default();
            if let (Some(frame), Some(place)) = (self.list.get(at.0), places.get_mut(at.0)) {
                *place = from.then(frame.place);
            }
        }
        Ok(places)
    }

    /// What every frame moves with.
    fn all_holders(&self) -> Result<Vec<Holder>, RobotError> {
        let held = self.list.iter().map(|frame| self.held_by(frame)).collect::<Result<Vec<_>, _>>()?;
        let mut holders = vec![Holder::Nothing; self.list.len()];
        for at in self.outwards(&held)? {
            let holder = match self.list.get(at.0).map(|frame| frame.held) {
                Some(Held::World) => Holder::World,
                Some(Held::Part(part)) => Holder::Part(part),
                _ => {
                    let next = held.get(at.0).copied().flatten();
                    next.and_then(|next| holders.get(next.0)).copied().unwrap_or(Holder::Nothing)
                }
            };
            if let Some(there) = holders.get_mut(at.0) {
                *there = holder;
            }
        }
        Ok(holders)
    }

    /// The frame that this one moves with; `None` for a link, for the world and for a model without a link.
    fn held_by(&self, frame: &Frame<'a>) -> Result<Option<FrameAt>, RobotError> {
        match frame.held {
            Held::World | Held::Part(_) => Ok(None),
            Held::To(to) => self.resolve(frame.element, frame.scope, to).map(Some),
            Held::Model(scope) => {
                let Some(there) = self.scopes.get(scope.0) else {
                    return Ok(None);
                };
                let named = there.canonical.map(|name| To::Named { what: "canonical_link", name });
                match named {
                    Some(to) => self.resolve(frame.element, scope, to).map(Some),
                    None => Ok(there.first_link.or(there.first_model)),
                }
            }
        }
    }

    /// All frames, each after the one that `nexts` has for it. Each is met once, however long the ways are.
    fn outwards(&self, nexts: &[Option<FrameAt>]) -> Result<Vec<FrameAt>, RobotError> {
        let mut order = Vec::with_capacity(self.list.len());
        // the start of the way that met it
        let mut met_from: Vec<Option<FrameAt>> = vec![None; self.list.len()];
        for (start, first) in self.list.iter().enumerate() {
            let start = FrameAt(start);
            let known = order.len();
            let mut next = Some(start);
            while let Some(at) = next {
                match met_from.get_mut(at.0) {
                    Some(there @ None) => *there = Some(start),
                    Some(Some(from)) if *from == start => return Err(Self::goes_round(self.list.get(at.0).unwrap_or(first))),
                    _ => break,
                }
                order.push(at);
                next = nexts.get(at.0).copied().flatten();
            }
            if let Some(new) = order.get_mut(known..) {
                new.reverse();
            }
        }
        Ok(order)
    }

    /// The error that a frame is seen from itself, or attached to itself, over any number of others.
    fn goes_round(frame: &Frame<'a>) -> RobotError {
        let name = frame.element.attribute("name").unwrap_or_default();
        frame.element.bad("a frame that leads back to itself", name)
    }

    /// Where the frame is in the world.
    pub(super) fn place(&self, at: FrameAt) -> Place {
        self.places.get(at.0).copied().unwrap_or_default()
    }

    /// What the frame moves with.
    pub(super) fn holder(&self, at: FrameAt) -> Holder {
        self.holders.get(at.0).copied().unwrap_or(Holder::Nothing)
    }
}
