//! The names on a picture as an SVG has them: those that [PictureAboutOwned] tells an agent of the PNG, and no others.

use egui::{Rect, pos2, vec2};
use sw_api::sw_api_types::{PictureAboutOwned, PictureRect};
use sw_export_ui::{Named, NamedKind};

/// The groups of a picture of `tiles` that shows what `about` tells, a pixel of it being `per_pixel` points: each lane in its
/// tile, and each control in its lane, else in its tile.
pub(super) fn named(about: &PictureAboutOwned, per_pixel: f32, tiles: Vec<Named>) -> Vec<Named> {
    let at = |rect: PictureRect| on_page(rect, per_pixel);
    let tracks = about.timelines.iter().flat_map(|timeline| timeline.tracks.iter());
    let mut lanes: Vec<Named> = tracks.map(|track| Named::new(NamedKind::Lane, track.name.as_str(), at(track.rect))).collect();
    let controls = about.widgets.iter().filter_map(|widget| {
        let name = if widget.name.is_empty() { &widget.value } else { &widget.name };
        (!name.is_empty()).then(|| Named::new(NamedKind::Control, name.as_str(), at(widget.rect)))
    });
    let free = Named::sort_into(&mut lanes, controls.collect());
    let mut tiles = tiles;
    let lanes = Named::sort_into(&mut tiles, lanes);
    let free = Named::sort_into(&mut tiles, free);
    tiles.into_iter().chain(lanes).chain(free).collect()
}

/// `rect`, in pixels of a picture, in points of it.
fn on_page(rect: PictureRect, per_pixel: f32) -> Rect {
    let min = pos2(f32::from(rect.x), f32::from(rect.y));
    let size = vec2(f32::from(rect.width), f32::from(rect.height));
    Rect::from_min_size(min, size) * per_pixel
}

#[cfg(test)]
mod tests {
    use super::named;
    use egui::{Rect, pos2, vec2};
    use sw_api::sw_api_types::{PictureAboutOwned, PictureRect, WidgetSeenOwned, cut_list, cut_text};
    use sw_export_ui::{Named, NamedKind};
    use ww_si::Count;

    fn widget(name: &str, value: &str, x: u16) -> WidgetSeenOwned {
        WidgetSeenOwned {
            kind: cut_text("Button"),
            name: cut_text(name),
            value: cut_text(value),
            rect: PictureRect { x, y: 10, width: 20, height: 10 },
            is_enabled: true,
        }
    }

    #[test]
    fn a_control_goes_by_its_name_or_its_value_in_points_within_its_tile() {
        let about = PictureAboutOwned {
            title: cut_text("Window"),
            widgets: cut_list([widget("Play", "on", 10), widget("", "12 V", 40), widget("", "", 70)]),
            widgets_left_out: Count::new(0),
            timelines: cut_list([]),
            blanked: cut_list([]),
        };
        let tile = Named::new(NamedKind::Tile, "Player", Rect::from_min_size(pos2(0.0, 0.0), vec2(20.0, 20.0)));
        let all = named(&about, 0.5, vec![tile]);
        let names = |parts: &[Named]| parts.iter().map(|part| part.name.clone()).collect::<Vec<_>>();
        assert_eq!(names(&all), ["Player", "12 V"], "the one without words is not named");
        assert_eq!(names(&all[0].inside), ["Play"]);
        assert_eq!(all[1].rect, Rect::from_min_size(pos2(20.0, 5.0), vec2(10.0, 5.0)));
    }
}
