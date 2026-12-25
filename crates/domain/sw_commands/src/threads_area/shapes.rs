//! A comment on a shape drawn on the lanes of a timeline (TL-12): each piece is a stretch of its track the comment is
//! on, and its outline an eventfull `Drawing` on that stretch, a child of the comment.

use super::Reply;
use sw_api_types::eventfull_core::{DrawOn, DrawingOwned, ShapeOwned, TypedItemOwned, ValueSpan, type_ref_owned};
use sw_api_types::{ShapePieceOwned, TargetOwned};
use sw_session::Child;
use sw_session_host::calls::invalid;
use wire_weaver::call::Error;
use ww_api::shrink_wrap::SerializeShrinkWrapOwned as _;

/// The path of eventfull's drawing in its crate.
const DRAWING_PATH: &str = "Drawing";
/// Width of a kept outline, in points.
const LINE_WIDTH: u8 = 1;
/// Most points of the outline of one piece: twice what the timeline makes of a line drawn by hand.
pub(super) const PIECE_POINTS_MAX: usize = 2048;

/// The outline of a piece, and which target of the comment it is on.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Outline {
    /// The place of its stretch among the targets.
    target: usize,
    payload: TypedItemOwned,
}

/// `targets` with the pieces of each shape as stretches of their tracks, and the outlines of those.
///
/// # Errors
///
/// For a shape without pieces, and a piece without a length, with an outline of too few or too many points, or between
/// values that are no numbers.
pub(crate) fn outlined(targets: Vec<TargetOwned>) -> Reply<(Vec<TargetOwned>, Vec<Outline>)> {
    let (mut flat, mut outlines) = (Vec::with_capacity(targets.len()), Vec::new());
    for target in targets {
        let TargetOwned::Shape(pieces) = target else {
            flat.push(target);
            continue;
        };
        if pieces.is_empty() {
            return Err(invalid(0, "a shape has at least one piece"));
        }
        for piece in pieces.into_inner() {
            if let Some(why) = trouble(&piece) {
                return Err(invalid(0, why));
            }
            let ShapePieceOwned { track, range, shape, values } = piece;
            outlines.push(Outline { target: flat.len(), payload: drawing(shape, values)? });
            flat.push(TargetOwned::Stretch { track, range });
        }
    }
    Ok((flat, outlines))
}

/// `outlines` as children of the comment on `targets`, which are those [outlined] gave, moved or not.
pub(crate) fn seated(outlines: Vec<Outline>, targets: &[TargetOwned]) -> Vec<Child> {
    let child = |outline: Outline| Child {
        on: targets.get(outline.target).cloned(),
        payload: outline.payload,
        attachments: Vec::new(),
    };
    outlines.into_iter().map(child).collect()
}

/// `shape` as an item of the project.
fn drawing(shape: ShapeOwned, values: Option<ValueSpan>) -> Reply<TypedItemOwned> {
    let drawing = DrawingOwned { on: DrawOn::Row, shape, colour: None, width: LINE_WIDTH, values };
    let value = drawing.to_ww_bytes_owned();
    let value = value.map_err(|error| Error::internal(format!("the outline does not encode: {error:?}")))?;
    Ok(TypedItemOwned { ty: type_ref_owned(DRAWING_PATH), value })
}

/// Why `piece` is refused.
fn trouble(piece: &ShapePieceOwned) -> Option<&'static str> {
    if piece.range.end <= piece.range.start {
        return Some("a piece of a shape ends after it starts");
    }
    if piece.values.is_some_and(|values| !values.top.is_finite() || !values.bottom.is_finite()) {
        return Some("a piece of a shape lies between two numbers");
    }
    let (points, least) = match &piece.shape {
        ShapeOwned::Stroke(points) => (points.len(), 2),
        ShapeOwned::Lasso(points) => (points.len(), 3),
        ShapeOwned::Rect { .. } | ShapeOwned::Ellipse { .. } | ShapeOwned::Arrow { .. } => return None,
        _ => return Some("a kind of shape this version does not know"),
    };
    if points < least {
        return Some("the outline of a shape has too few points");
    }
    (points > PIECE_POINTS_MAX).then_some("the outline of a shape has more than 2048 points")
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_api_types::eventfull_core::Point;
    use sw_api_types::{RunId, SessionTime, TimeRange, TrackId, TrackRef, cut_list};
    use ww_si::Nanos;

    const TRACK: TrackRef = TrackRef { run: RunId { record: [1; 16], nonce: 0 }, track: TrackId(2) };

    fn range(start: i64, end: i64) -> TimeRange {
        let at = |nanos| SessionTime::new(Nanos::new(nanos));
        TimeRange { start: at(start), end: at(end) }
    }

    fn piece(shape: ShapeOwned) -> ShapePieceOwned {
        ShapePieceOwned { track: TRACK, range: range(10, 20), shape, values: None }
    }

    fn lasso(points: usize) -> ShapeOwned {
        ShapeOwned::Lasso(vec![Point { x: 1, y: 2 }; points])
    }

    fn refused(piece: ShapePieceOwned) -> bool {
        outlined(vec![TargetOwned::Shape(cut_list([piece]))]).is_err()
    }

    #[test]
    fn each_piece_becomes_a_stretch_with_its_outline_on_it() {
        let time = TargetOwned::Time(range(5, 6).start);
        let shape = TargetOwned::Shape(cut_list([piece(lasso(3)), ShapePieceOwned { range: range(30, 40), ..piece(lasso(4)) }]));
        let (targets, outlines) = outlined(vec![time.clone(), shape]).expect("a good shape");
        let stretch = |start, end| TargetOwned::Stretch { track: TRACK, range: range(start, end) };
        assert_eq!(targets, [time, stretch(10, 20), stretch(30, 40)]);
        let children = seated(outlines, &targets);
        let on: Vec<_> = children.into_iter().map(|child| child.on).collect();
        assert_eq!(on, [Some(stretch(10, 20)), Some(stretch(30, 40))]);
    }

    #[test]
    fn a_comment_without_a_shape_has_no_outline() {
        let time = vec![TargetOwned::Time(range(5, 6).start)];
        assert_eq!(outlined(time.clone()).expect("nothing to check"), (time, Vec::new()));
    }

    #[test]
    fn a_shape_without_a_piece_is_refused() {
        assert!(outlined(vec![TargetOwned::Shape(cut_list([]))]).is_err());
    }

    #[test]
    fn an_instant_is_no_piece() {
        assert!(refused(ShapePieceOwned { range: range(10, 10), ..piece(lasso(3)) }));
        assert!(refused(ShapePieceOwned { range: range(10, 9), ..piece(lasso(3)) }));
    }

    #[test]
    fn an_outline_has_enough_points_and_not_too_many() {
        assert!(refused(piece(lasso(2))));
        assert!(refused(piece(ShapeOwned::Stroke(vec![Point { x: 1, y: 2 }]))));
        assert!(!refused(piece(lasso(PIECE_POINTS_MAX))));
        assert!(refused(piece(lasso(PIECE_POINTS_MAX + 1))));
    }

    #[test]
    fn a_piece_lies_between_numbers() {
        let values = |top| Some(ValueSpan { top, bottom: 0.0 });
        assert!(!refused(ShapePieceOwned { values: values(3.3), ..piece(lasso(3)) }));
        assert!(refused(ShapePieceOwned { values: values(f64::NAN), ..piece(lasso(3)) }));
        assert!(refused(ShapePieceOwned { values: values(f64::INFINITY), ..piece(lasso(3)) }));
    }
}
