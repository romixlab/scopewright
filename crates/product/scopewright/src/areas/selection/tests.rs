//! What becomes of a drawing, without a window: no tile is shown, so the widgets tell nothing.

use super::*;
use eframe::egui::{ViewportId, pos2};
use im_promise::{Manual, Settings, Wake};
use std::sync::Arc;
use sw_across::{Across, Joined};
use sw_api::sw_api_types::{PictureAboutOwned, SessionTime, TargetOwned, TimeRange, cut_list, cut_text};
use sw_api::sw_picture_api::{PictureOwned, PictureSize};
use sw_commands::{AreaPictures, HandOver};
use ve_picture::Tool;
use ww_si::{Bytes, Count, Nanos, Percent};

use crate::context::Under;
use crate::session::Session;

/// The app without its windows.
struct Bench {
    ctx: Context,
    session: Session,
    pictures: Pictures,
    calls: Runtime,
    /// Runs no call before the test says so.
    _manual: Manual,
    _joined: Joined,
}

impl Bench {
    fn new() -> Self {
        let ctx = Context::default();
        let joined = Across::default().join(&ctx);
        let (pictures, _) = Pictures::new(&ctx);
        let (calls, manual) = Runtime::manual(Wake::None, Settings::default());
        Self {
            session: Session::new("roman", [1; 16]),
            pictures,
            calls,
            _manual: manual,
            _joined: joined,
            ctx,
        }
    }

    fn around(&self) -> Around<'_> {
        Around {
            ctx: &self.ctx,
            commands: self.session.commands(),
            pictures: &self.pictures,
            calls: &self.calls,
        }
    }

    /// The person draws in the window.
    fn draw(&self) {
        let (window, outline) = (WindowId::of(&self.ctx), outline());
        let ask = asks::want_told(&self.ctx, window, outline.clone());
        let drawn = Fresh { window, outline, is_first: true, ask };
        board::with_board(&self.ctx, |board| board.draw(drawn));
    }

    /// A drawing whose picture is on its way.
    fn drawn(&self, areas: &mut Areas) -> Selection {
        let ask = asks::want_told(&self.ctx, WindowId::of(&self.ctx), outline());
        areas.selected(&self.around(), &[], (WindowId::of(&self.ctx), outline(), ask))
    }

    /// How many notices the person gets.
    fn notes(&self) -> usize {
        board::with_board(&self.ctx, |board| board.notes_told())
    }
}

fn outline() -> Outline {
    Outline::new(ViewportId::ROOT, Tool::Rectangle, &[pos2(10.0, 10.0), pos2(90.0, 60.0)]).expect("a drag")
}

/// The picture of a drawing, as it comes.
fn taken() -> Photo {
    let about = PictureAboutOwned {
        title: cut_text("Devices"),
        widgets: cut_list([]),
        widgets_left_out: Count::new(0),
        timelines: cut_list([]),
        blanked: cut_list([]),
    };
    let size = PictureSize {
        width: 2,
        height: 1,
        scale: Percent::new(100),
        length: Bytes::new(3),
    };
    let shown = Arc::new(PictureOwned { size, about, png: cut_list([1, 2, 3]) });
    Photo::Taken(AreaPictures { shown, for_report: None })
}

/// The selection of a timeline.
fn span() -> What {
    let at = |nanos| SessionTime::new(Nanos::new(nanos));
    let target = TargetOwned::Range(TimeRange { start: at(0), end: at(1) });
    What::Selection(
        SessionId(1),
        HandOver {
            target,
            name: String::new(),
            what: String::new(),
        },
    )
}

/// Has as many wait as may.
fn fill_waits(areas: &mut Areas, window: WindowId) {
    for tile in 0..WAITS_MAX {
        let tile = TileId(u64::try_from(tile).expect("small"));
        areas.wait(window, (tile, span(), None)).expect("there is room");
    }
}

#[test]
fn a_new_drawing_does_not_end_what_was_chosen_for_the_one_before() {
    let (bench, mut areas) = (Bench::new(), Areas::default());
    let first = bench.drawn(&mut areas);
    areas.act_on(&bench.ctx, first, Choice::StartAgent);
    bench.draw();
    assert!(areas.follow(&bench.around()).is_empty(), "its picture is on its way");
    assert_eq!(areas.acting.len(), 1);

    areas.acting[0].photo = taken();
    let acts = areas.follow(&bench.around());
    assert!(matches!(acts[..], [Act::OpenAgent(session, _)] if session == bench.session.commands().focused()));
    assert!(areas.acting.is_empty());
    assert_eq!((areas.waits.len(), bench.notes()), (1, 0));
}

#[test]
fn the_selection_comes_back_when_there_is_no_room_to_wait() {
    let (bench, mut areas) = (Bench::new(), Areas::default());
    fill_waits(&mut areas, WindowId::of(&bench.ctx));
    let drawing = Selection { photo: taken(), ..bench.drawn(&mut areas) };
    areas.act_on(&bench.ctx, drawing, Choice::StartAgent);
    areas.follow_photo(&bench.around(), &[]);
    assert!(areas.follow_chosen(&bench.around()).is_empty());
    let back = areas.selection.as_ref().expect("the person may choose something else");
    assert!(back.has_menu && back.chosen.is_none() && matches!(back.photo, Photo::Kept(_)));
    assert_eq!(bench.notes(), 1, "and is told why");
}

#[test]
fn the_selection_comes_back_when_its_agent_has_ended() {
    let (bench, mut areas) = (Bench::new(), Areas::default());
    let drawing = Selection { photo: taken(), ..bench.drawn(&mut areas) };
    areas.act_on(&bench.ctx, drawing, Choice::Give(TileId(9)));
    areas.follow_photo(&bench.around(), &[]);
    assert!(areas.follow_chosen(&bench.around()).is_empty());
    assert!(areas.selection.is_some_and(|back| back.has_menu));
    assert_eq!(bench.notes(), 1);
}

#[test]
fn a_refused_drawing_does_not_take_the_place_of_a_newer_one() {
    let (bench, mut areas) = (Bench::new(), Areas::default());
    let first = bench.drawn(&mut areas);
    areas.act_on(&bench.ctx, first, Choice::Give(TileId(9)));
    bench.draw();
    areas.take_up(&bench.around(), &[]);
    let newer = areas.selection.as_ref().expect("just drawn").id;
    areas.acting[0].photo = taken();
    areas.acting[0].keep(bench.session.commands(), Under::default());
    assert!(areas.follow_chosen(&bench.around()).is_empty());
    assert_eq!(areas.selection.map(|selection| selection.id), Some(newer));
    assert_eq!(bench.notes(), 1, "the person is told all the same");
}

#[test]
fn only_so_many_are_on_their_way_at_once() {
    let (bench, mut areas) = (Bench::new(), Areas::default());
    for _ in 0..=ACTING_MAX {
        let drawing = bench.drawn(&mut areas);
        areas.act_on(&bench.ctx, drawing, Choice::Report);
    }
    assert_eq!(areas.acting.len(), ACTING_MAX);
    assert!(areas.selection.is_some_and(|back| back.has_menu), "the one past them stays the selection");
    assert_eq!(bench.notes(), 1);
}

#[test]
fn only_so_many_wait_at_once() {
    let mut areas = Areas::default();
    let ctx = Context::default();
    let _joined = Across::default().join(&ctx);
    let window = WindowId::of(&ctx);
    fill_waits(&mut areas, window);
    assert!(areas.wait(window, (TileId(99), span(), None)).is_err(), "the caller tells the person");
    assert_eq!(areas.waits.len(), WAITS_MAX);
}

/// What the person chose for the selection `number` of a timeline.
fn wanted(ctx: &Context, number: u64, choice: Choice) -> AreaWanted {
    AreaWanted {
        session: SessionId(1),
        window: WindowId::of(ctx),
        outline: outline(),
        number,
        choice,
    }
}

/// A timeline tells of the selection `number` at its release.
fn made(ctx: &Context, number: u64) -> AreaMade {
    AreaMade {
        session: SessionId(1),
        window: WindowId::of(ctx),
        outline: outline(),
        number,
    }
}

#[test]
fn a_timelines_selection_gives_the_picture_of_its_release_each_time() {
    let (bench, mut areas) = (Bench::new(), Areas::default());
    areas.follow_made(&bench.around(), &[], (Some(made(&bench.ctx, 1)), None));
    let drawing = areas.made.all_mut().next().expect("its picture is on its way");
    drawing.photo = taken();
    for _ in 0..2 {
        areas.follow_made(&bench.around(), &[], (None, Some(wanted(&bench.ctx, 1, Choice::CopyPicture))));
        assert!(areas.acting.is_empty(), "no other picture is taken");
        areas.follow_photo(&bench.around(), &[]);
        assert!(areas.follow_chosen(&bench.around()).is_empty());
        assert!(areas.copying.take().is_some(), "it goes to the clipboard");
    }
    assert_eq!(bench.notes(), 0);
}

#[test]
fn a_selection_no_release_made_gets_its_picture_when_it_is_wanted() {
    let (bench, mut areas) = (Bench::new(), Areas::default());
    let told = (Some(made(&bench.ctx, 1)), Some(wanted(&bench.ctx, 0, Choice::Report)));
    areas.follow_made(&bench.around(), &[], told);
    assert_eq!((areas.acting.len(), areas.made.wanted()), (1, 0));
}

#[test]
fn a_newer_selection_of_a_timeline_leaves_what_was_wanted_of_the_one_before() {
    let (bench, mut areas) = (Bench::new(), Areas::default());
    areas.follow_made(&bench.around(), &[], (Some(made(&bench.ctx, 1)), None));
    let told = (Some(made(&bench.ctx, 2)), Some(wanted(&bench.ctx, 1, Choice::CopyPicture)));
    areas.follow_made(&bench.around(), &[], told);
    assert_eq!((areas.acting.len(), areas.made.wanted()), (0, 1));
    areas.follow_made(&bench.around(), &[], (Some(made(&bench.ctx, 3)), None));
    assert!(areas.made.has(1) && areas.made.has(3), "the first is still wanted");
    assert!(!areas.made.has(2), "nothing was wanted of the second");
}

#[test]
fn a_timelines_selection_nothing_is_wanted_of_is_not_kept() {
    let (bench, mut areas) = (Bench::new(), Areas::default());
    areas.follow_made(&bench.around(), &[], (Some(made(&bench.ctx, 1)), None));
    areas.made.all_mut().for_each(|drawing| drawing.photo = taken());
    let here = [WindowId::of(&bench.ctx)];
    areas.made.keep_windows(&here);
    assert_eq!(areas.made.wanted_mut().count(), 0, "no area is made of it");
    assert!(areas.made.has(1));
    areas.made.keep_windows(&[]);
    assert!(!areas.made.has(1), "it goes with its window");
}
