//! How a marker's kind looks: a word, a shape and a colour, so no kind is told by its colour alone; and which markers
//! too close together share one shape.

use super::Mark;
use egui::epaint::PathShape;
use egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, pos2, vec2};
use eventfull_timeline::theme::Theme;
use sw_api_types::MarkerKind;

/// The side of a shape's square, in points.
pub(super) const GLYPH_PX: f32 = 11.0;

/// What a marker of `kind` is called.
pub(super) fn word(kind: MarkerKind) -> &'static str {
    match kind {
        MarkerKind::Note => "Note",
        MarkerKind::Bookmark => "Bookmark",
        MarkerKind::Issue => "Issue",
        MarkerKind::Flag => "Flag",
        MarkerKind::Unknown(_) => "Marker",
    }
}

/// The colour of `kind`: red, which means trouble, for an issue alone.
pub(super) fn colour(theme: &Theme, kind: MarkerKind) -> Color32 {
    let c = &theme.colors;
    match kind {
        MarkerKind::Bookmark => c.ink,
        MarkerKind::Issue => c.error,
        MarkerKind::Flag => c.warn,
        MarkerKind::Note | MarkerKind::Unknown(_) => c.ink2,
    }
}

/// The kind the shape of several `marks` shows: the one a person looks for first.
pub(super) fn first_kind<'a>(marks: impl Iterator<Item = &'a Mark>) -> MarkerKind {
    let rank = |kind: &MarkerKind| match kind {
        MarkerKind::Issue => 0,
        MarkerKind::Flag => 1,
        MarkerKind::Bookmark => 2,
        MarkerKind::Note => 3,
        MarkerKind::Unknown(_) => 4,
    };
    marks.map(|mark| mark.kind).min_by_key(rank).unwrap_or(MarkerKind::Note)
}

/// The markers of `places`, each an index and how far along it is, in order: one group per shape, at its first one's
/// place, which holds those whose shapes would cover it.
pub(super) fn groups(places: &[(usize, f32)]) -> Vec<(f32, Vec<usize>)> {
    let mut out: Vec<(f32, Vec<usize>)> = Vec::new();
    for &(n, at) in places {
        match out.last_mut() {
            Some((first, group)) if at - *first < GLYPH_PX * 0.75 => group.push(n),
            _ => out.push((at, vec![n])),
        }
    }
    out
}

/// Draws the shape of `kind` in `rect`: a disc for a note, a pennant for a flag, a ribbon for a bookmark, a triangle
/// with an exclamation mark for an issue, a diamond for a kind this version does not know.
pub(super) fn glyph(painter: &Painter, theme: &Theme, rect: Rect, kind: MarkerKind) {
    let fill = colour(theme, kind);
    let ground = theme.colors.surface;
    let outline = Stroke::new(theme.sizes.hairline_px, ground);
    let at = |x: f32, y: f32| rect.lerp_inside(vec2(x, y));
    let shape = |points: Vec<Pos2>| Shape::Path(PathShape { points, closed: true, fill, stroke: outline.into() });
    match kind {
        MarkerKind::Note => {
            painter.circle(rect.center(), rect.width() * 0.4, fill, outline);
        }
        MarkerKind::Flag => {
            painter.add(shape(vec![at(0.2, 0.0), at(1.0, 0.3), at(0.2, 0.6)]));
            painter.line_segment([at(0.2, 0.0), at(0.2, 1.0)], Stroke::new(theme.sizes.emphasis_px, fill));
        }
        MarkerKind::Bookmark => {
            // two halves: the painter fills convex shapes only
            painter.rect_filled(Rect::from_min_max(at(0.18, 0.0), at(0.82, 0.62)), 0.0, fill);
            let half = |x: f32| Shape::convex_polygon(vec![at(x, 0.6), at(0.5, 0.6), at(0.5, 0.68), at(x, 1.0)], fill, Stroke::NONE);
            painter.add(half(0.18));
            painter.add(half(0.82));
        }
        MarkerKind::Issue => {
            painter.add(shape(vec![at(0.5, 0.0), at(1.0, 0.95), at(0.0, 0.95)]));
            let mark = Stroke::new(theme.sizes.emphasis_px, ground);
            painter.line_segment([at(0.5, 0.35), at(0.5, 0.65)], mark);
            painter.line_segment([at(0.5, 0.75), at(0.5, 0.85)], mark);
        }
        MarkerKind::Unknown(_) => {
            painter.add(shape(vec![at(0.5, 0.0), at(1.0, 0.5), at(0.5, 1.0), at(0.0, 0.5)]));
        }
    }
}

/// The part of `rect` right of a shape at its start, `pad` points about it: where that shape goes, and the rest.
pub(super) fn split(rect: Rect, pad: f32) -> (Rect, Rect) {
    let glyph = Rect::from_center_size(pos2(rect.left() + pad + GLYPH_PX / 2.0, rect.center().y), egui::Vec2::splat(GLYPH_PX));
    (glyph, rect.with_min_x(glyph.right() + pad))
}

#[cfg(test)]
mod tests {
    use super::{colour, groups};
    use eventfull_timeline::theme::Theme;
    use sw_api_types::MarkerKind;

    /// Red means trouble: an issue alone is red, of the error or of the accent.
    #[test]
    fn an_issue_alone_is_red() {
        for theme in [egui::Theme::Dark, egui::Theme::Light].map(Theme::for_egui) {
            let red = |kind| [theme.colors.error, theme.colors.accent].contains(&colour(&theme, kind));
            assert!(red(MarkerKind::Issue));
            for kind in [MarkerKind::Note, MarkerKind::Flag, MarkerKind::Bookmark, MarkerKind::Unknown(9)] {
                assert!(!red(kind), "{kind:?}");
            }
        }
    }

    #[test]
    fn markers_whose_shapes_would_cover_each_other_share_one() {
        let shared = groups(&[(0, 10.0), (1, 12.0), (2, 40.0)]);
        assert_eq!(shared, [(10.0, vec![0, 1]), (40.0, vec![2])]);
        assert!(groups(&[]).is_empty());
    }
}
