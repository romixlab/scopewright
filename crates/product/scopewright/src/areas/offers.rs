//! What can be done with a drawing now, and the picture for the clipboard.

use eframe::egui::ColorImage;
use im_promise::{Promise, Runtime};
use sw_api::sw_api_types::SessionId;
use sw_areas_ui::menu::Offer;
#[cfg(not(target_arch = "wasm32"))]
use sw_commands::PICTURE_TASK;
use sw_commands::{AreaHold, Commands};

/// Why a comment has nowhere to be saved.
const NO_PROJECT: &str = "Open or record a project first: a comment is saved in it";

/// Why there is no second comment.
const IS_WRITING: &str = "Finish the comment you are writing first";

/// What can be done with a drawing in the project `session`: with its picture or the reason there is none, while the
/// person writes a comment or not.
pub(super) fn offer(commands: &Commands, session: SessionId, (has_picture, is_writing): (Result<(), String>, bool)) -> Offer {
    let agents = commands.agents_in(session);
    let agents = if agents.is_empty() {
        can_start().map(|()| agents)
    } else {
        Ok(agents)
    };
    let comment = if is_writing {
        Err(IS_WRITING.to_owned())
    } else {
        can_comment(commands, session)
    };
    Offer {
        agents: has_picture.clone().and(agents),
        comment: has_picture.clone().and(comment),
        report: has_picture.clone(),
        picture: has_picture.and_then(|()| can_copy()),
    }
}

/// Whether the project `session` takes a comment.
fn can_comment(commands: &Commands, session: SessionId) -> Result<(), String> {
    let info = commands.session_info(session).filter(|_| !commands.is_demo(session));
    match info {
        Some(info) if info.read_only => Err("The project is open read-only: another process writes it".to_owned()),
        Some(info) if info.path.is_some() || info.unsaved => Ok(()),
        _ => Err(NO_PROJECT.to_owned()),
    }
}

/// Why no agent can be started in a browser.
#[cfg(target_arch = "wasm32")]
pub(super) const NO_PROGRAMS: &str = "A browser starts no programs. The desktop app does";

/// Whether an agent can be started here.
pub(super) fn can_start() -> Result<(), String> {
    #[cfg(target_arch = "wasm32")]
    return Err(NO_PROGRAMS.to_owned());
    #[cfg(not(target_arch = "wasm32"))]
    Ok(())
}

/// Whether a picture can be copied here.
pub(super) fn can_copy() -> Result<(), String> {
    #[cfg(target_arch = "wasm32")]
    return Err("Only the desktop app copies a picture".to_owned());
    #[cfg(not(target_arch = "wasm32"))]
    Ok(())
}

/// The pixels of the picture of `area`, for the clipboard.
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn copied((commands, calls): (&Commands, &Runtime), area: AreaHold) -> Promise<ColorImage, String> {
    let commands = commands.clone();
    Promise::spawn(calls, "copy picture", async move {
        let unpack = move || pixels(&area.kept().picture.png);
        commands.blocking(PICTURE_TASK, unpack).await.map_err(|why| why.to_string())?
    })
}

/// A browser copies none: its menus say so.
#[cfg(target_arch = "wasm32")]
pub(super) fn copied(_app: (&Commands, &Runtime), _area: AreaHold) -> Promise<ColorImage, String> {
    Promise::error(can_copy().err().unwrap_or_default(), "copy picture")
}

/// The pixels of the file `png`.
#[cfg(not(target_arch = "wasm32"))]
fn pixels(png: &[u8]) -> Result<ColorImage, String> {
    let image = eframe::icon_data::from_png_bytes(png).map_err(|why| why.to_string())?;
    let side = |pixels: u32| usize::try_from(pixels).map_err(|why| why.to_string());
    Ok(ColorImage::from_rgba_unmultiplied([side(image.width)?, side(image.height)?], &image.rgba))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_that_is_no_png_is_refused() {
        assert!(pixels(b"not a picture").is_err());
    }
}
