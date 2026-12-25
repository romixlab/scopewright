//! What the chip of a link shows, kept from one frame to the next (AI-28).
//!
//! Where a target is may have to be read from the project's files, and a chip is painted each frame. So the answer is
//! looked up off the caller's thread and kept with the link, until the project or one it compares changes. One on a run
//! that is still written moves by itself, and one not found may be a file that could not be read: both are looked up
//! again each second.

use super::{Links, Look, Spot, linked, target_of};
use crate::Commands;
use crate::process::Process;
use crate::state::Session;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use sw_api_types::{ProjectId, SessionId, SessionTime, TargetOwned, TimeRange};
use sw_session_host::lock::locked;
use sw_view_api::{LinkId, LinkInfoOwned};
use ww_si::Nanos;

/// How long an answer is shown that may change while no project does.
const FLEETING_MAX: Nanos<i64> = Nanos::new(1_000_000_000);

/// What the chip of a link shows.
#[derive(Debug, Clone, PartialEq)]
pub struct LinkCard {
    /// Its name and target. The target counts as there until the first look says it is gone.
    pub link: LinkInfoOwned,
    /// When the target is in the session's time, and the lanes it is on; `None` for one that is gone, is in no time as a
    /// source, or was not looked up yet.
    pub place: Option<(TimeRange, Vec<String>)>,
    /// It is being looked up: the next frames show more.
    pub is_looking: bool,
}

/// What was found of a link's target.
#[derive(Default)]
pub(super) struct Looked {
    answer: Option<Arc<Answer>>,
    is_looking: bool,
}

/// One look at a target.
struct Answer {
    /// The projects as they were just before.
    stamp: Stamp,
    /// When it was looked at, for one that may change while no project does.
    fleeting: Option<SessionTime>,
    is_gone: bool,
    place: Option<(TimeRange, Vec<String>)>,
}

/// How far a project had changed: one that did not holds the same targets. It costs no read of a file.
#[derive(PartialEq, Eq)]
struct Stamp {
    /// Of the session's own: the count of its stores, and of the entries of this one.
    own: (u64, u64),
    /// Of each project it compares: the entries of its store here, and of the session that has it open.
    compared: Vec<(ProjectId, Option<u64>, Option<u64>)>,
}

impl Stamp {
    /// Of the session of `look` now.
    fn of(look: &Look<'_>) -> Self {
        // the own one first: a project that joins after it changes it
        let own = own(look);
        let projects: Vec<_> = look.captures.store().project().state().references.keys().copied().collect();
        Self { own, compared: compared(look, projects.into_iter()) }
    }

    /// Whether nothing changed in the session of `look` since.
    fn is_current(&self, look: &Look<'_>) -> bool {
        self.own == own(look) && self.compared == compared(look, self.compared.iter().map(|(project, ..)| *project))
    }
}

fn own(look: &Look<'_>) -> (u64, u64) {
    (look.session.stores.load(Ordering::Acquire), look.captures.store().project().version())
}

fn compared(look: &Look<'_>, projects: impl Iterator<Item = ProjectId>) -> Vec<(ProjectId, Option<u64>, Option<u64>)> {
    let open = |session: &Session| session.tapes().captures().store().project().version();
    projects
        .map(|project| {
            let here = look.captures.attached(project).map(|store| store.project().version());
            (project, here, crate::compare::holder(look.process, project).map(|session| open(&session)))
        })
        .collect()
}

/// A look under way. Dropped, it gives its answer to the link and lets the next look start, also when the work was never
/// run.
struct Looking {
    commands: Commands,
    at: (SessionId, LinkId),
    answer: Option<Answer>,
}

impl Drop for Looking {
    fn drop(&mut self) {
        let mut links = locked(&self.commands.process.links);
        if let Some(link) = links.get_mut(self.at.0, self.at.1) {
            link.looked.is_looking = false;
            if let Some(answer) = self.answer.take() {
                link.looked.answer = Some(Arc::new(answer));
            }
        }
    }
}

impl Links {
    /// The link of that number, to change.
    fn get_mut(&mut self, session: SessionId, link: LinkId) -> Option<&mut super::Link> {
        let links = self.made.get_mut(&session)?;
        let at = links.binary_search_by_key(&link, |(number, _)| *number).ok()?;
        links.get_mut(at).map(|(_, link)| link)
    }

    /// The number of the link to `target`.
    fn find(&self, session: SessionId, target: &TargetOwned) -> Option<LinkId> {
        self.made.get(&session)?.iter().find(|(_, link)| link.target == *target).map(|(number, _)| *number)
    }

    /// Marks the link as being looked up; its target, or `None` when it is already.
    fn start(&mut self, (session, link): (SessionId, LinkId)) -> Option<TargetOwned> {
        let link = self.get_mut(session, link)?;
        (!core::mem::replace(&mut link.looked.is_looking, true)).then(|| link.target.clone())
    }
}

impl Look<'_> {
    /// The names of the lanes `spot` is on.
    pub(super) fn labels(&self, spot: &Spot) -> Vec<String> {
        let labels = spot.tracks.iter().filter_map(|track| self.label(*track));
        labels.filter(|label| !label.is_empty()).collect()
    }
}

/// Whether the target of a link has to be looked up in `look`: never yet, or not since something changed.
fn is_due(process: &Process, look: &Look<'_>, (session, link): (SessionId, LinkId)) -> bool {
    let answer = {
        let links = locked(&process.links);
        let Some(link) = links.get(session, link) else { return false };
        if link.looked.is_looking {
            return false;
        }
        // out of the lock while the projects are asked, which have locks of their own
        link.looked.answer.clone()
    };
    let Some(answer) = answer else { return true };
    let is_old = answer.fleeting.is_some_and(|since| {
        let age = look.session.clock.now().raw().saturating_sub(since.raw());
        age >= FLEETING_MAX.get()
    });
    is_old || !answer.stamp.is_current(look)
}

/// What `target` of `session` is now; `None` when the session closed.
fn answer(commands: &Commands, session: SessionId, target: &TargetOwned) -> Option<Answer> {
    let look = Look::of(&commands.process, session)?;
    let stamp = Stamp::of(&look);
    let now = look.session.clock.now();
    let is_gone = look.find(target).is_err();
    let spot = look.spot(target).ok().filter(|_| !is_gone);
    // a file that cannot be read now looks like a target that is gone
    let is_fleeting = spot.as_ref().is_none_or(|spot| {
        let tapes = look.session.tapes();
        let is_written = spot.tracks.iter().any(|track| tapes.run(track.run).is_some_and(|(_, run)| run.end().is_none()));
        // a comment on the whole session is on all of it up to now
        is_written || (matches!(target, TargetOwned::Entry(_)) && spot.range.end >= now)
    });
    let place = spot.map(|spot| (spot.range, look.labels(&spot)));
    Some(Answer { stamp, fleeting: is_fleeting.then_some(now), is_gone, place })
}

impl Commands {
    /// The name of the look at a link's target for its chip, run through [Tasks::blocking](sw_session_host::Tasks::blocking).
    pub const LINK_TASK: &str = "sw-link-look";

    /// The session that gave out `link`; `None` for a number not given, or once that session closed.
    pub fn session_of_link(&self, link: LinkId) -> Option<SessionId> {
        locked(&self.process.links).session_of(link)
    }

    /// What the chip of link `link` of `session` shows, as far as it is known: it never waits for a file, so a window may
    /// ask each frame. `None` for a number not given.
    pub fn link_card(&self, session: SessionId, link: LinkId) -> Option<LinkCard> {
        let target = target_of(&self.process, session, link)?;
        if let TargetOwned::Source(_) | TargetOwned::Area { .. } = target {
            // the devices and the areas are known without a file, and no project tells when one goes
            let place = match target {
                TargetOwned::Area { area, .. } => locked(&self.process.areas).spot(area).map(|(range, _)| (range, Vec::new())),
                _ => None,
            };
            return linked(&self.process, session, link).map(|link| LinkCard { link, place, is_looking: false });
        }
        self.look_at((session, link));
        let links = locked(&self.process.links);
        let known = links.get(session, link)?;
        let answer = known.looked.answer.as_ref();
        let link = LinkInfoOwned {
            name: known.name.clone(),
            target: known.target.clone(),
            is_gone: answer.is_some_and(|answer| answer.is_gone),
            area: None,
        };
        Some(LinkCard {
            link,
            place: answer.and_then(|answer| answer.place.clone()),
            is_looking: known.looked.is_looking,
        })
    }

    /// When the target of a link of `session` is, and the lanes it is on, as [Self::link_card] knows them; `None` while
    /// it is looked up, and for a target of no link.
    pub fn place_known(&self, session: SessionId, target: &TargetOwned) -> Option<(TimeRange, Vec<String>)> {
        let link = locked(&self.process.links).find(session, target)?;
        self.link_card(session, link)?.place
    }

    /// Has the target of a link looked up when what is known of it is old.
    fn look_at(&self, at: (SessionId, LinkId)) {
        let Some(look) = Look::of(&self.process, at.0) else { return };
        if !is_due(&self.process, &look, at) {
            return;
        }
        let Some(target) = locked(&self.process.links).start(at) else {
            return;
        };
        let mut looking = Looking { commands: self.clone(), at, answer: None };
        let work = move || looking.answer = answer(&looking.commands, at.0, &target);
        // no lock is held: a host may run it at once
        if let Err(error) = self.process.tasks.blocking(Self::LINK_TASK, Box::new(work)) {
            let why = error.to_string();
            logweaver_marks::warn!(name: "links.unread", "a link's target is not looked up: {why}", why: str = &why);
        }
    }
}
