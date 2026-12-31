//! Copy link (PLAT-86): a link to the selection or to a lane on the clipboard, which opens the place in a later session
//! too. The lane's entries are here, the selection's in [crate::selected].

#[cfg(not(target_arch = "wasm32"))]
use eventfull_timeline::widget::{LaneAction, LaneActionChosen, LaneActions};
use eventfull_view::Selection;
use sw_api_types::TargetOwned;
#[cfg(not(target_arch = "wasm32"))]
use sw_areas_ui::menu::COPY_LINK;
use sw_areas_ui::menu::Choice;
use sw_commands::{Commands, LinkFor};

/// What the notice of a copied link is headed.
const COPIED: &str = "Link copied";
/// Why a selection has no link.
const NO_PLACE: &str = "Select an item or a range of time, or draw a shape: a link leads to a place";

/// Puts the link to `target` for `whom` on the clipboard and says what it is good for.
pub(crate) fn copy(ctx: &egui::Context, commands: &Commands, (target, whom): (&TargetOwned, LinkFor)) -> Result<(), String> {
    ctx.copy_text(commands.lasting_link(target, whom)?);
    let about = match whom {
        LinkFor::Anyone => "It opens this place where the project is open, was opened before or is found on the disk",
        LinkFor::ThisPc => "It opens this place on this PC, and names the project's file here",
    };
    sw_panels::notice::raise(ctx, COPIED, about);
    Ok(())
}

/// What a link to `selection` leads to: the one item picked, else `span`, the time selected on its lanes, else the first
/// item.
pub(crate) fn linked_to(selection: &Selection, span: Option<TargetOwned>) -> Result<TargetOwned, String> {
    let first = selection.items().first().copied().map(TargetOwned::Item);
    let is_one = selection.items().len() == 1;
    let target = if is_one { first.or(span) } else { span.or(first) };
    target.ok_or_else(|| NO_PLACE.to_owned())
}

/// Whether a link can lead to `selection`.
pub(crate) fn can_lead_to(selection: &Selection) -> Result<(), String> {
    if selection.is_empty() { Err(NO_PLACE.to_owned()) } else { Ok(()) }
}

/// Whom the link of `choice` is for; none for another choice.
pub(crate) fn link_for(choice: Choice) -> Option<LinkFor> {
    match choice {
        Choice::CopyLink => Some(LinkFor::Anyone),
        Choice::CopyLinkHere => Some(LinkFor::ThisPc),
        _ => None,
    }
}

/// The entries of `rest` in a lane's menu, and after them those that copy a link to the lane.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn offered_on_lane(commands: Commands, rest: LaneActions) -> LaneActions {
    Box::new(move |lane| {
        let mut entries = rest(lane);
        let compared = lane
            .project
            .map(|_| "The lane is of a compared project: open that one to copy a link into it".to_owned());
        let of_lane = |choice: Choice, label: &str, about: &str, whom| LaneAction {
            id: choice.id(),
            label: label.to_owned(),
            hover: about.to_owned(),
            off: compared.clone().or_else(|| commands.may_link(whom).err()),
            menu: vec![COPY_LINK.0.to_owned()],
            ..LaneAction::default()
        };
        let [(choice, label, about), (here, label_here, about_here)] = COPY_LINK.1;
        entries.push(of_lane(choice, label, about, LinkFor::Anyone));
        entries.push(of_lane(here, label_here, about_here, LinkFor::ThisPc));
        entries
    })
}

/// Copies the link of the entry `chosen` in a lane's menu, or tells why not; false for another entry.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn chosen_on_lane(ctx: &egui::Context, commands: &Commands, chosen: &LaneActionChosen) -> bool {
    let Some(whom) = Choice::of_id(&chosen.id).and_then(link_for) else {
        return false;
    };
    let lane = crate::ask::handed(commands, (&[chosen.track.track], None));
    if let Err(why) = lane.and_then(|lane| copy(ctx, commands, (&lane.target, whom))) {
        sw_panels::notice::raise(ctx, "Link not copied", why);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::{NO_PLACE, can_lead_to, linked_to};
    use eventfull_view::Selection;
    use sw_api_types::{ItemRef, RunId, SessionTime, TargetOwned, TrackId};
    use ww_si::Nanos;

    fn item(ordinal: u64) -> ItemRef {
        ItemRef {
            run: RunId { record: [1; 16], nonce: 1 },
            track: TrackId(2),
            ordinal,
        }
    }

    #[test]
    fn a_link_leads_to_the_one_item_else_to_the_time_else_to_the_first() {
        let span = TargetOwned::Time(SessionTime::new(Nanos::new(5)));
        let (one, two) = (Selection::item(item(3)), Selection::new([item(3), item(4)], None));
        assert_eq!(linked_to(&one, Some(span.clone())), Ok(TargetOwned::Item(item(3))));
        assert_eq!(linked_to(&two, Some(span.clone())), Ok(span));
        assert_eq!(linked_to(&two, None), Ok(TargetOwned::Item(item(3))));
        assert_eq!(linked_to(&Selection::default(), None), Err(NO_PLACE.to_owned()));
    }

    #[test]
    fn a_selection_of_nothing_says_what_to_select() {
        assert_eq!(can_lead_to(&Selection::default()), Err(NO_PLACE.to_owned()));
        assert_eq!(can_lead_to(&Selection::item(item(3))), Ok(()));
    }
}
