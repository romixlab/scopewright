//! Whether the pixels of a window's pass go into a picture or a film. What is for the person at the window alone, such as the
//! cursors of the people at the other end of a link (SHR-3), is left out of such a pass.

use egui::{Context, Id};

fn key(ctx: &Context) -> Id {
    Id::unique(("sw_panels::pictured", ctx.viewport_id()))
}

/// Tells that a picture or a film is taken of the pass of `ctx` that begins. Who takes it calls this before anything draws,
/// in each pass until it has the pixels.
pub fn tell(ctx: &Context) {
    let (key, pass) = (key(ctx), ctx.cumulative_pass_nr());
    ctx.data_mut(|data| data.insert_temp(key, pass));
}

/// Whether a picture or a film is taken of the pass `ctx` draws.
pub fn is_pictured(ctx: &Context) -> bool {
    let key = key(ctx);
    let told = ctx.data(|data| data.get_temp::<u64>(key));
    told == Some(ctx.cumulative_pass_nr())
}

#[cfg(test)]
mod tests {
    use super::{is_pictured, tell};

    #[test]
    fn it_holds_for_the_pass_it_was_told_of() {
        let ctx = egui::Context::default();
        let mut seen = Vec::new();
        for is_taken in [false, true, false] {
            let output = ctx.run_ui(egui::RawInput::default(), |ui| {
                if is_taken {
                    tell(ui.ctx());
                }
                seen.push(is_pictured(ui.ctx()));
            });
            output.drop_without_applying_deltas();
        }
        // a frame may take more than one pass, each told anew
        seen.dedup();
        assert_eq!(seen, [false, true, false]);
    }
}
