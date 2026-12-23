//! The links of each session (AI-28): `sw:12` in an agent's answer leads to a target of the project.
//!
//! A link lives as long as its session is open: an agent that goes on in a later run makes new ones.

use crate::Commands;
use crate::calls::invalid;
use crate::lock::locked;
use crate::process::Process;
use std::collections::HashMap;
use sw_api_types::{LimitError, LookupError, SessionId, TargetOwned};
use sw_session::Mover;
use sw_view_api::{LINK_PREFIX, LINK_TEXT_MAX, LINKS_MAX, LinkId, LinkInfoOwned, MARKER_NAME_MAX, ViewError};
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::MaxLen;

/// No link has the number.
pub(crate) const UNKNOWN: ViewError = ViewError::Lookup { lookup: LookupError::UnknownEntry };

/// One link.
struct Link {
    name: MaxLen<String, MARKER_NAME_MAX>,
    target: TargetOwned,
}

/// The links given out, by session: link N is the N-th, at most [LINKS_MAX] each.
#[derive(Default)]
pub(crate) struct Links {
    made: HashMap<SessionId, Vec<Link>>,
}

impl Links {
    /// Forgets the links of `session`, which closed.
    pub(crate) fn forget(&mut self, session: SessionId) {
        self.made.remove(&session);
    }

    /// The number of the link to `target`, made when there is none; `None` past [LINKS_MAX].
    fn number(&mut self, session: SessionId, link: Link) -> Option<LinkId> {
        let links = self.made.entry(session).or_default();
        let at = if let Some((at, known)) = links.iter_mut().enumerate().find(|(_, known)| known.target == link.target) {
            *known = link;
            at
        } else {
            links.push(link);
            links.len() - 1
        };
        let number = u32::try_from(at + 1).ok().filter(|number| *number <= LINKS_MAX);
        if number.is_none() {
            links.pop();
        }
        number.map(LinkId)
    }

    /// The link of that number.
    fn get(&self, session: SessionId, link: LinkId) -> Option<&Link> {
        let at = usize::try_from(link.0.checked_sub(1)?).ok()?;
        self.made.get(&session)?.get(at)
    }
}

/// Makes a link of the caller's session to `target`; its text.
pub(crate) fn link(
    process: &Process,
    cx: &CallContext,
    target: TargetOwned,
    name: MaxLen<String, MARKER_NAME_MAX>,
) -> Result<MaxLen<String, LINK_TEXT_MAX>, CallError<ViewError>> {
    if name.trim().is_empty() {
        return Err(invalid(1, "a link's name is not blank"));
    }
    made(process, process.session(cx).id, (target, name)).map_err(CallError::Api)
}

/// Makes a link of `session` to the target with its name; its text.
pub(crate) fn made(
    process: &Process,
    session: SessionId,
    (target, name): (TargetOwned, MaxLen<String, MARKER_NAME_MAX>),
) -> Result<MaxLen<String, LINK_TEXT_MAX>, ViewError> {
    // TODO(AI-28): refuse a target the project has not, and one of a compared project as `view.mark` routes it.
    let number = locked(&process.links).number(session, Link { name, target });
    let number = number.ok_or(ViewError::Limit { limit: LimitError::TooMany { max: LINKS_MAX } })?;
    Ok(MaxLen::new(format!("{LINK_PREFIX}{}", number.0)).expect("a prefix and at most ten digits"))
}

/// Where link `link` of `session` leads; `None` for a number not given.
pub(crate) fn linked(process: &Process, session: SessionId, link: LinkId) -> Option<LinkInfoOwned> {
    let links = locked(&process.links);
    let known = links.get(session, link)?;
    // TODO(AI-28): `is_gone` once the project no longer holds the target.
    Some(LinkInfoOwned {
        name: known.name.clone(),
        target: known.target.clone(),
        is_gone: false,
    })
}

/// Selects and shows, as `by`, the target of `link`.
pub(crate) fn show(process: &Process, cx: &CallContext, by: Mover, link: LinkId) -> Result<(), CallError<ViewError>> {
    linked(process, process.session(cx).id, link).ok_or(CallError::Api(UNKNOWN))?;
    // TODO(AI-28): select the target, show its time and its tracks, open its device's view for a source.
    Err(Error::unavailable(format!("a link is not shown for {:?} yet", by.kind)).into())
}

impl Commands {
    /// Where link `link` of `session` leads, for its chip; `None` for a number not given.
    pub fn link_of(&self, session: SessionId, link: LinkId) -> Option<LinkInfoOwned> {
        linked(&self.process, session, link)
    }
}
