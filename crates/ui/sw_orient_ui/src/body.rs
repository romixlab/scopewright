//! The model with the ground and the world's axes, as the 3D view takes them.

use egui::Color32;
use std::sync::Arc;
use sw_models_ui::Loaded;
use ve_view3d::glam::{Quat, Vec3};
use ve_view3d::{Model, Part, Scene, shapes};

/// How far the ground is below the middle of the model, whose reach is 1.
const GROUND: Vec3 = Vec3::new(0.0, 0.0, -1.0);
/// How far the ground reaches to each side.
const GROUND_REACH: f32 = 1.5;
/// How far the lines of the ground are apart.
const GROUND_STEP: f32 = 0.25;
/// How long the world's axes are, and how thick.
const AXES: (f32, f32) = (0.5, 0.02);

/// What a body is made of: the file, or the built-in one, and the colour of the ground.
#[derive(Clone)]
struct Of {
    own: Option<Arc<Loaded>>,
    ground: Color32,
}

impl Of {
    fn is(&self, other: &Self) -> bool {
        let is_one = match (&self.own, &other.own) {
            (Some(own), Some(other)) => Arc::ptr_eq(own, other),
            (None, None) => true,
            _ => false,
        };
        is_one && self.ground == other.ground
    }
}

/// A model that turns about the middle of its bounds. Whatever its size it reaches 1 to each side, so a camera fits every model.
pub(crate) struct Body {
    of: Of,
    model: Model,
    /// The meshes and the line sets that turn; the ones after them stay.
    turning: (usize, usize),
    /// The middle of the model, in its own measures.
    middle: Vec3,
    scale: f32,
}

impl Body {
    /// The model of the file `own`, or the built-in one, over a ground of the colour `ground`; `known` where that is it.
    pub(crate) fn of(known: Option<Self>, own: Option<&Arc<Loaded>>, ground: Color32) -> (Self, bool) {
        let of = Of { own: own.cloned(), ground };
        match known {
            Some(known) if known.of.is(&of) => (known, false),
            _ => (Self::new(of), true),
        }
    }

    fn new(of: Of) -> Self {
        let mut scene: Scene = of.own.as_ref().map_or_else(shapes::orientation, |own| own.model.scene().clone());
        let bounds = Model::new(scene.clone()).bounds();
        let radius = bounds.radius();
        let scale = if radius.is_finite() && radius > 0.0 { 1.0 / radius } else { 1.0 };
        let middle = if bounds.is_empty() { Vec3::ZERO } else { bounds.center() };
        let turning = (scene.meshes.len(), scene.lines.len());
        scene.meshes.push(shapes::axes(Vec3::splat(AXES.0), AXES.1));
        scene.lines.push(shapes::grid(GROUND_REACH, GROUND_STEP, of.ground));
        Self { model: Model::new(scene), turning, middle, scale, of }
    }

    pub(crate) const fn model(&self) -> &Model {
        &self.model
    }

    /// The parts of the view with the model turned by `turn`, and without the model for none.
    pub(crate) fn parts(&self, turn: Option<Quat>) -> Vec<Part> {
        let (meshes, lines) = self.turning;
        let placed = |part: Part, turn: Quat| {
            let middle = turn * (self.middle * self.scale);
            part.scaled(Vec3::splat(self.scale)).turned(turn).at(-middle)
        };
        let own = turn.into_iter().flat_map(|turn| {
            let all = (0..meshes).map(Part::mesh).chain((0..lines).map(Part::lines));
            all.map(move |part| placed(part, turn))
        });
        let guides = [Part::lines(lines), Part::mesh(meshes)].map(|part| part.at(GROUND).as_guide());
        own.chain(guides).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::f32::consts::FRAC_PI_2;
    use ve_view3d::View3d;

    fn built_in() -> Body {
        Body::of(None, None, Color32::GRAY).0
    }

    #[test]
    fn the_model_turns_about_its_middle_and_keeps_its_size() {
        let body = built_in();
        let bounds = |turn| {
            let mut view = View3d::without_gpu();
            view.set_model(body.model());
            view.parts = Some(body.parts(Some(turn)));
            view.bounds()
        };
        let middle = bounds(Quat::from_rotation_z(FRAC_PI_2)).center();
        assert!(middle.length() < 1e-4, "{middle}");
        assert!((bounds(Quat::IDENTITY).radius() - 1.0).abs() < 1e-3);
    }

    #[test]
    fn without_a_turn_the_ground_and_the_axes_alone_are_left() {
        let parts = built_in().parts(None);
        assert_eq!(parts.len(), 2);
        assert!(parts.iter().all(|part| part.guide));
    }

    #[test]
    fn the_same_body_is_not_built_again() {
        let (_, is_new) = Body::of(Some(built_in()), None, Color32::GRAY);
        assert!(!is_new);
        let (_, is_new) = Body::of(Some(built_in()), None, Color32::WHITE);
        assert!(is_new, "another ground");
    }
}
