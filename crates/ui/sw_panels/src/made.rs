//! A panel file that the person just made (DEV-43): its tile opens with the parts unlocked, once.

use sw_across::Across;

/// Most made panels that wait for their tiles.
const WAITING_MAX: usize = 16;

/// A panel made in a window, on its way to the tile that shows it first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MadePanel {
    /// Where its file lies in the project.
    pub path: String,
    /// The id of its device in the panel.
    pub device: String,
    /// The role of the device that it was made at.
    pub role: String,
}

#[derive(Default)]
struct Waiting(Vec<MadePanel>);

/// Has the next tile of `made` open unlocked and with its device. Called before the tile is asked for.
pub fn tell_made(ctx: &egui::Context, made: MadePanel) {
    Across::of(ctx).with(|Waiting(all): &mut Waiting| {
        all.retain(|other| other.path != made.path);
        if all.len() >= WAITING_MAX {
            all.remove(0);
        }
        all.push(made);
    });
}

/// Takes what [tell_made] told of the panel at `path`, once.
pub fn take_made(ctx: &egui::Context, path: &str) -> Option<MadePanel> {
    Across::of(ctx).with(|Waiting(all): &mut Waiting| {
        let at = all.iter().position(|made| made.path == path)?;
        Some(all.remove(at))
    })
}

#[cfg(test)]
mod tests {
    use super::{MadePanel, take_made, tell_made};

    #[test]
    fn a_made_panel_is_taken_once_by_its_own_tile() {
        let ctx = egui::Context::default();
        let made = |path: &str| MadePanel {
            path: path.to_owned(),
            device: "psu".to_owned(),
            role: "psu0".to_owned(),
        };
        tell_made(&ctx, made("files/panels/a.kdl"));
        tell_made(&ctx, made("files/panels/b.kdl"));
        assert_eq!(take_made(&ctx, "files/panels/c.kdl"), None);
        assert_eq!(take_made(&ctx, "files/panels/a.kdl"), Some(made("files/panels/a.kdl")));
        assert_eq!(take_made(&ctx, "files/panels/a.kdl"), None);
    }
}
