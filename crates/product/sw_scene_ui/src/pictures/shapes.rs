//! The shapes of the newest pass of a window, kept while a picture of it is asked for as an SVG: the picture tells the widgets
//! of that same pass.

use super::ASKS_MAX;
use egui::epaint::ClippedShape;
use egui::{Context, FullOutput, Id, LayerId, Ui, ViewportId};

/// What an SVG waits for.
struct Asked {
    look: Id,
    window: ViewportId,
    /// The layer of a tile: what floats over it is not of it. `None` for the whole window.
    layer: Option<LayerId>,
    shapes: Vec<ClippedShape>,
}

/// Keeps the shapes that are asked for, and looks at nothing else.
#[derive(Default)]
struct Keeper(Vec<Asked>);

/// Has the shapes of `layer` of the window `window`, all of them without one, kept for the picture of `look` until [taken].
pub(super) fn keep(ctx: &Context, look: Id, (window, layer): (ViewportId, Option<LayerId>)) {
    if ctx.with_plugin(|_: &mut Keeper| ()).is_none() {
        ctx.add_plugin(Keeper::default());
    }
    ctx.with_plugin(|Keeper(asked)| {
        // as many as pictures are on their way; one past them gets no shapes, and says so
        if asked.len() < ASKS_MAX {
            asked.push(Asked { look, window, layer, shapes: Vec::new() });
        }
    });
}

/// The shapes kept for the picture of `look`, which are kept no longer; `None` where none were.
pub(super) fn taken(ctx: &Context, look: Id) -> Option<Vec<ClippedShape>> {
    let kept = ctx.with_plugin(|Keeper(asked)| {
        let at = asked.iter().position(|asked| asked.look == look)?;
        Some(asked.swap_remove(at).shapes)
    });
    kept.flatten().filter(|shapes| !shapes.is_empty())
}

impl egui::Plugin for Keeper {
    fn debug_name(&self) -> &'static str {
        "sw_scene_ui::pictures::Keeper"
    }

    fn on_end_pass(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx();
        for asked in self.0.iter_mut().filter(|asked| asked.window == ctx.viewport_id()) {
            let Some(layer) = asked.layer else { continue };
            asked.shapes = ctx.graphics(|layers| layers.get(layer).map(|list| list.all_entries().cloned().collect()).unwrap_or_default());
            // a layer can be moved and scaled as a whole
            if let Some(to_global) = ctx.layer_transform_to_global(layer) {
                asked.shapes.iter_mut().for_each(|shape| shape.transform(to_global));
            }
        }
    }

    fn output_hook(&mut self, ctx: &Context, output: &mut FullOutput) {
        let window = ctx.viewport_id();
        for asked in self.0.iter_mut().filter(|asked| asked.window == window && asked.layer.is_none()) {
            asked.shapes.clone_from(&output.shapes);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{keep, taken};
    use egui::{Area, Context, Id, LayerId, Order, RawInput, ViewportId};

    /// A pass of `ctx` with a text on its ground and one that floats.
    fn pass(ctx: &Context) {
        let output = ctx.run_ui(RawInput::default(), |ui| {
            ui.label("ground");
            Area::new(Id::unique("float")).fixed_pos([50.0, 50.0]).show(ui.ctx(), |ui| ui.label("float"));
        });
        output.drop_without_applying_deltas();
    }

    /// The texts of the shapes kept for `look`.
    fn texts(ctx: &Context, look: Id) -> Option<Vec<String>> {
        let text = |shape: egui::epaint::ClippedShape| match shape.shape {
            egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
            _ => None,
        };
        taken(ctx, look).map(|shapes| shapes.into_iter().filter_map(text).collect())
    }

    #[test]
    fn a_tile_gets_the_shapes_of_its_layer_and_the_window_all_once() {
        let ctx = Context::default();
        pass(&ctx);
        let (tile, window) = (Id::unique("tile"), Id::unique("window"));
        let float = LayerId::new(Order::Middle, Id::unique("float"));
        keep(&ctx, tile, (ViewportId::ROOT, Some(float)));
        keep(&ctx, window, (ViewportId::ROOT, None));
        pass(&ctx);
        pass(&ctx);
        assert_eq!(texts(&ctx, tile), Some(vec!["float".to_owned()]), "of the newest pass alone");
        assert_eq!(texts(&ctx, window), Some(vec!["ground".to_owned(), "float".to_owned()]));
        assert_eq!(texts(&ctx, window), None, "they are kept no longer");
    }
}
