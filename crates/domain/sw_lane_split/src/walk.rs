//! The walk of a type that finds its parts.

use crate::number;
use crate::part::{Kind, LeftOut, Part, Why};
use eventfull_view::decode::GraphFields;
use sw_reader::Step;
use ww_self::{ApiBundleOwned, FieldOwned, FieldsOwned, ItemEnumOwned, Length, TypeOwned};

/// Most places of an array that get a lane each.
pub const ARRAY_PLACES_MAX: usize = 8;
/// Deepest nesting looked through, as deep as the timeline looks for its own graphs.
pub const DEPTH_MAX: usize = 6;
/// Most lanes of one track beside the graphs that the timeline draws itself.
pub const PARTS_MAX: usize = 64;
/// Most parts without a lane that are listed.
pub const LEFT_OUT_MAX: usize = 64;
/// Most parts of a type looked at: a type of many wide enums inside each other has more than any view shows.
const VISITS_MAX: usize = 4_096;

/// How a type splits into lanes.
#[derive(Clone, Debug, Default)]
pub struct Split {
    /// The parts with a lane, in the order the type declares them.
    pub parts: Vec<Part>,
    /// The parts without one, the first [LEFT_OUT_MAX] of them.
    pub left_out: Vec<LeftOut>,
}

impl Split {
    /// The parts of `ty`, a type of `bundle`, whose numbers `graphs` the timeline draws itself.
    pub fn of(bundle: &ApiBundleOwned, ty: &TypeOwned, graphs: &GraphFields) -> Self {
        let mut walk = Walk { bundle, graphs, found: Self::default(), own: 0, visits: 0 };
        walk.visit(Place::default(), ty, 0);
        walk.rest_of_graphs();
        walk.found
    }

    /// The part at `path`.
    pub fn part(&self, path: &str) -> Option<&Part> {
        self.parts.iter().find(|part| part.path == path)
    }

    /// The parts whose lanes the timeline does not draw itself.
    pub fn own(&self) -> impl Iterator<Item = &Part> {
        self.parts.iter().filter(|part| !part.kind.is_graph())
    }
}

/// Where a walk of a type is.
#[derive(Clone, Default)]
struct Place {
    path: String,
    about: String,
    steps: Vec<Step>,
    /// Whether some items may not have it, or it is one of several places: the lane of the items does not tell of it.
    apart: bool,
}

impl Place {
    /// One step further, under the same path.
    fn within(&self, step: Step) -> Self {
        let mut place = self.clone();
        place.steps.push(step);
        place
    }

    /// One step further, to the part `name` that `docs` tell of.
    fn part(&self, name: &str, docs: &[String], step: Step) -> Self {
        let mut place = self.within(step);
        if !place.path.is_empty() {
            place.path.push('.');
        }
        place.path.push_str(name);
        docs.join(" ").trim().clone_into(&mut place.about);
        place
    }

    /// The same place, told of by its own lane only.
    fn apart(mut self) -> Self {
        self.apart = true;
        self
    }
}

struct Walk<'a> {
    bundle: &'a ApiBundleOwned,
    graphs: &'a GraphFields,
    found: Split,
    /// The parts found that the timeline does not draw itself.
    own: usize,
    visits: usize,
}

impl Walk<'_> {
    fn add(&mut self, place: Place, ty: &TypeOwned, kind: Kind, unit: String) {
        if !kind.is_graph() {
            if self.own >= PARTS_MAX {
                return self.leave(place.path, Why::TooMany);
            }
            self.own = self.own.saturating_add(1);
        }
        let Place { path, about, steps, .. } = place;
        self.found.parts.push(Part { path, about, kind, unit, steps, ty: ty.clone() });
    }

    fn leave(&mut self, path: String, why: Why) {
        if self.found.left_out.len() < LEFT_OUT_MAX {
            self.found.left_out.push(LeftOut { path, why });
        }
    }

    /// Adds the parts of the value of type `ty` at `place`.
    fn visit(&mut self, place: Place, ty: &TypeOwned, depth: usize) {
        self.visits = self.visits.saturating_add(1);
        if self.visits > VISITS_MAX {
            return self.leave(place.path, Why::TooMany);
        }
        let Ok(ty) = ty.get_in_line(self.bundle) else {
            return self.leave(place.path, Why::NoLane);
        };
        if let Some(unit) = number::unit(ty, self.bundle) {
            return self.number(place, ty, unit);
        }
        match ty {
            TypeOwned::Bool => self.add(place, ty, Kind::State, String::new()),
            TypeOwned::String | TypeOwned::Char => self.text(place, ty),
            _ if depth >= DEPTH_MAX => self.leave(place.path, Why::TooDeep),
            _ => self.inside(place, ty, depth.saturating_add(1)),
        }
    }

    /// Adds the parts of a value that holds others.
    fn inside(&mut self, place: Place, ty: &TypeOwned, depth: usize) {
        match ty {
            TypeOwned::Box(inner) | TypeOwned::MaxLen { ty: inner, .. } => self.visit(place, inner, depth),
            TypeOwned::Option { some_ty } => self.visit(place.apart(), some_ty, depth),
            TypeOwned::Result { ok_ty, err_ty } => {
                let errors = place.part("Err", &[], Step::Err);
                self.visit(place.within(Step::Ok).apart(), ok_ty, depth);
                self.add(errors, err_ty, Kind::Errors, String::new());
            }
            TypeOwned::Struct(item) => self.fields(&place, &item.fields, depth),
            TypeOwned::Tuple(items) => {
                for (at, item) in items.iter().enumerate() {
                    self.visit(place.part(&at.to_string(), &[], Step::At(at)), item, depth);
                }
            }
            TypeOwned::Enum(item) => self.variants(place, (ty, item), depth),
            TypeOwned::Array { len: Length::Fixed(len), ty } => self.places(place, (len.0, ty), depth),
            TypeOwned::Vec(_) | TypeOwned::Array { .. } => self.leave(place.path, Why::Long),
            _ => self.leave(place.path, Why::NoLane),
        }
    }

    /// Adds the parts of each of the `len` places of an array; none of a long one.
    fn places(&mut self, place: Place, (len, ty): (u32, &TypeOwned), depth: usize) {
        match usize::try_from(len) {
            Ok(len) if len <= ARRAY_PLACES_MAX => {
                for at in 0..len {
                    self.visit(place.part(&at.to_string(), &[], Step::At(at)).apart(), ty, depth);
                }
            }
            _ => self.long(place.path),
        }
    }

    /// Leaves out the array at `path`, unless the timeline draws its numbers.
    fn long(&mut self, path: String) {
        let within = |graph: &String| graph.strip_prefix(path.as_str()).is_some_and(|rest| path.is_empty() || rest.starts_with('.'));
        if !self.graphs.paths.iter().any(within) {
            self.leave(path, Why::Long);
        }
    }

    fn number(&mut self, place: Place, ty: &TypeOwned, unit: String) {
        if self.graphs.paths.contains(&place.path) {
            self.add(place, ty, Kind::Graph, unit);
        } else if !self.graphs.counters.contains(&place.path) {
            // a number that counts items has a setting of its own in the menu of its lane
            self.add(place, ty, Kind::Number, unit);
        }
    }

    /// Adds a text that not every item has; one that every item has is told by the lane of the items.
    fn text(&mut self, place: Place, ty: &TypeOwned) {
        if place.apart {
            self.add(place, ty, Kind::Words, String::new());
        }
    }

    /// Adds the parts of a struct's fields, one without a name by its index, as the timeline names its graphs.
    fn fields(&mut self, place: &Place, fields: &FieldsOwned, depth: usize) {
        for (at, field) in valued(fields).enumerate() {
            let place = match &field.ident {
                Some(name) => place.part(name, &field.docs, Step::Named(name.clone())),
                None => place.part(&at.to_string(), &field.docs, Step::At(at)),
            };
            self.visit(place, &field.ty, depth);
        }
    }

    /// Adds the lane of the variant's name, then the parts of what each variant holds.
    fn variants(&mut self, place: Place, (ty, item): (&TypeOwned, &ItemEnumOwned), depth: usize) {
        self.add(place.clone(), ty, Kind::State, String::new());
        for variant in &item.variants {
            let place = place.part(&variant.ident, &variant.docs, Step::Variant(variant.ident.clone())).apart();
            let mut fields = valued(&variant.fields);
            match (fields.next(), fields.next()) {
                // a single field without a name is what the variant holds
                (Some(only), None) if only.ident.is_none() => self.visit(place.within(Step::At(0)), &only.ty, depth),
                _ => self.fields(&place, &variant.fields, depth),
            }
        }
    }

    /// Adds the graphs of the timeline that the walk did not come to: those of an array longer than a lane per place.
    fn rest_of_graphs(&mut self) {
        for path in &self.graphs.paths {
            if self.found.part(path).is_none() {
                self.found.parts.push(Part {
                    path: path.clone(),
                    about: String::new(),
                    kind: Kind::Graph,
                    unit: String::new(),
                    steps: Vec::new(),
                    ty: TypeOwned::Bool,
                });
            }
        }
    }
}

/// The fields that are values: a flag that says whether another one is there is none.
fn valued(fields: &FieldsOwned) -> impl Iterator<Item = &FieldOwned> {
    let fields = match fields {
        FieldsOwned::Named(fields) | FieldsOwned::Unnamed(fields) => fields.as_slice(),
        FieldsOwned::Unit => &[],
    };
    fields.iter().filter(|field| !field.is_flag())
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_own_types_testkit::{api, mode_type, status_type};

    /// The graphs that the timeline draws of the made type: the numbers every item has.
    fn graphs() -> GraphFields {
        let paths = ["limit", "cells.0", "cells.1", "cells.2", "outer.inner.level"];
        GraphFields {
            paths: paths.map(str::to_owned).to_vec(),
            rest: true,
            ..GraphFields::default()
        }
    }

    fn found(split: &Split) -> Vec<(&str, Kind)> {
        split.parts.iter().map(|part| (part.path.as_str(), part.kind)).collect()
    }

    #[test]
    fn a_type_splits_into_a_lane_per_part() {
        let split = Split::of(api(), &status_type(), &graphs());
        assert_eq!(
            found(&split),
            [
                ("on", Kind::State),
                ("mode", Kind::State),
                ("drive", Kind::State),
                ("drive.Speed.rpm", Kind::Number),
                ("drive.Speed.note", Kind::Words),
                ("drive.Hold", Kind::Number),
                ("limit", Kind::Graph),
                ("last", Kind::Number),
                ("last.Err", Kind::Errors),
                ("cells.0", Kind::Graph),
                ("cells.1", Kind::Graph),
                ("cells.2", Kind::Graph),
                ("outer.inner.level", Kind::Graph),
                ("outer.inner.closed", Kind::State),
            ]
        );
        assert_eq!(split.part("on").map(|part| part.about.as_str()), Some("The on"), "told by the type's description");
    }

    #[test]
    fn what_gets_no_lane_is_listed_with_its_reason() {
        let split = Split::of(api(), &status_type(), &graphs());
        let left = |path: &str| LeftOut { path: path.to_owned(), why: Why::Long };
        assert_eq!(split.left_out, [left("map"), left("list")]);
    }

    #[test]
    fn an_enum_alone_is_one_state_without_a_name() {
        let split = Split::of(api(), &mode_type(), &GraphFields::default());
        assert_eq!(found(&split), [("", Kind::State)]);
    }

    #[test]
    fn nesting_past_the_limit_is_left_out() {
        let mut ty = TypeOwned::Bool;
        for _ in 0..=DEPTH_MAX {
            ty = TypeOwned::Tuple(vec![ty]);
        }
        let split = Split::of(api(), &ty, &GraphFields::default());
        assert!(split.parts.is_empty(), "{:?}", found(&split));
        assert_eq!(split.left_out.iter().map(|left| left.why).collect::<Vec<_>>(), [Why::TooDeep]);
    }

    #[test]
    fn lanes_past_the_most_are_left_out() {
        let ty = TypeOwned::Tuple(vec![TypeOwned::Bool; PARTS_MAX + 2]);
        let split = Split::of(api(), &ty, &GraphFields::default());
        assert_eq!(split.parts.len(), PARTS_MAX);
        assert_eq!(split.left_out.iter().map(|left| left.why).collect::<Vec<_>>(), [Why::TooMany; 2]);
    }
}
