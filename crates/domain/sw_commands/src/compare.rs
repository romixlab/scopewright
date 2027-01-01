//! `session.compare`, `compared`, `align` and `set_layout` (PLAT-32): several projects on one timeline, lined up,
//! each with lanes of its own.
//!
//! A comparison is a session whose project, `<first>-vs-<second>.compare.wwt` in the projects folder, holds no runs:
//! it attaches the projects of the sessions it compares, a session in RAM spilled to disk first, and lines them up
//! ([sw_session::Tapes::compare]). Opening it opens the projects it compares, or keeps the sessions that have them
//! open, each with a tab. A marker, comment or analysis on the tracks of one compared project goes to that project's
//! session ([route]), an unsaved change there; one on the ruler, or on the tracks of two projects, stays in the
//! comparison. A follower takes what the compared sessions add.
#![cfg_attr(target_arch = "wasm32", expect(dead_code, reason = "the browser keeps no project files (PLAT-6)"))]

#[cfg(not(target_arch = "wasm32"))]
use crate::attaching;
#[cfg(not(target_arch = "wasm32"))]
use crate::making;
use crate::process::Process;
use crate::project;
#[cfg(not(target_arch = "wasm32"))]
use crate::references;
use crate::state::Session;
#[cfg(not(target_arch = "wasm32"))]
use crate::state::UNTITLED;
use std::path::{Path, PathBuf};
use std::sync::Arc;
#[cfg(not(target_arch = "wasm32"))]
use std::sync::Weak;
use std::sync::atomic::Ordering;
#[cfg(not(target_arch = "wasm32"))]
use std::task::Poll;
use sw_api_types::{EntryRef, ProjectId, SessionId, SessionTime, TargetOwned};
#[cfg(not(target_arch = "wasm32"))]
use sw_capture::eventfull_store::store::Look;
use sw_capture::{Captures, Tick};
use sw_compare::Member;
use sw_paths::Folders;
use sw_session::{CompareFault, Doer, Editor};
use sw_session_api::{
    AlignmentOwned, COMPARE_EXTENSION, COMPARED_MAX, ChangeKind, CompareError, ComparedProjectOwned, ComparisonOwned, SESSION_NAME_MAX,
    SessionError, ViewLayoutOwned,
};
use sw_session_host::calls::{connection, invalid, wrong_state};
#[cfg(not(target_arch = "wasm32"))]
use sw_session_host::lock::locked;
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::MaxLen;
use ww_si::Nanos;

/// What a session command answers.
type Reply<T> = Result<T, CallError<SessionError>>;

/// Most files of one comparison's name: `-2` and on is put after a name taken.
const NAMES_MAX: u32 = 99;

/// The name of the follower's task.
const FOLLOWER: &str = "sw-compare-follower";

/// The answer to a comparison refused for `why`.
fn refused(why: CompareError) -> CallError<SessionError> {
    CallError::Api(SessionError::Compare { why })
}

/// The answer to `fault`.
fn fault(fault: &CompareFault) -> CallError<SessionError> {
    match fault {
        CompareFault::Refused(why) => refused(*why),
        other => project::io("compared", other),
    }
}

/// Compares the projects of `ids` in a new session, lined up by `alignment`, and binds the caller to it.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) async fn compare(process: &Process, cx: &CallContext, ids: &[SessionId], alignment: &AlignmentOwned) -> Reply<SessionId> {
    let folders = locked(&process.folders).clone().ok_or_else(|| Error::unavailable(project::NO_FILES))?;
    let members = sessions_of(process, ids)?;
    let files = files_of(&members).await?;
    let file = free_file(&folders, &members)?;
    let paths: Vec<&Path> = files.iter().map(PathBuf::as_path).collect();
    let wall_zero = process.common().clock.wall_zero();
    let name = MaxLen::new(UNTITLED.to_owned()).expect("the name is short");
    let made = making::make((process, cx), name, |record| {
        let (mut tapes, project) = project::created(&folders, (record, wall_zero), file.clone())?;
        tapes.compare(&paths, alignment).map_err(|e| fault(&e))?;
        Ok((tapes, Some(project)))
    });
    let session = made.inspect_err(|_| remove_scratch(&file))?;
    started(process, cx, &session, &members)?;
    attaching::enter(process, cx, session.id)?;
    Ok(session.id)
}

/// Removes the comparison's file `file` and its folder of files after a comparison that was refused.
#[cfg(not(target_arch = "wasm32"))]
fn remove_scratch(file: &Path) {
    if let Err(error) = sw_project_file::remove(file) {
        crate::marks::scratch_kept(&error);
    }
}

/// The files of the projects of `members`, in order, each spilled from RAM first.
#[cfg(not(target_arch = "wasm32"))]
async fn files_of(members: &[Arc<Session>]) -> Reply<Vec<PathBuf>> {
    let mut files = Vec::with_capacity(members.len());
    for member in members {
        files.push(file_of(member).await?);
    }
    Ok(files)
}

/// The open sessions `ids`, two or more, each once, none a comparison.
fn sessions_of(process: &Process, ids: &[SessionId]) -> Reply<Vec<Arc<Session>>> {
    let mut found: Vec<Arc<Session>> = Vec::new();
    for id in ids {
        if found.iter().any(|session| session.id == *id) {
            return Err(refused(CompareError::TooFew));
        }
        let session = process.with_sessions(|sessions| sessions.get(*id).cloned());
        let session = session.ok_or_else(|| invalid(0, "no such session"))?;
        if session.compares() {
            return Err(refused(CompareError::Nested));
        }
        found.push(session);
    }
    if found.len() < 2 {
        return Err(refused(CompareError::TooFew));
    }
    Ok(found)
}

/// The file or folder `session`'s project lies in, spilled from RAM first: waits for the spill to end.
#[cfg(not(target_arch = "wasm32"))]
async fn file_of(session: &Arc<Session>) -> Reply<PathBuf> {
    session.compared.store(true, Ordering::Release);
    crate::memory::spill(session, sw_session_api::SpillWhy::Compared).await?;
    session.note(ChangeKind::Storage);
    let captures = session.tapes().captures().clone();
    let path = captures.spilled_to().or_else(|| captures.store().path().map(Path::to_path_buf));
    path.ok_or_else(|| wrong_state("the session's project is not on disk"))
}

/// The first free file of a comparison of `members` in the projects folder, its folder of files free too.
fn free_file(folders: &Folders, members: &[Arc<Session>]) -> Reply<PathBuf> {
    let names: Vec<String> = members.iter().take(2).map(|member| plain(&member.info().name)).collect();
    let base = names.join("-vs-");
    let folder = folders.projects();
    std::fs::create_dir_all(&folder).map_err(|e| project::io("made", &e))?;
    for n in 1..=NAMES_MAX {
        let name = if n == 1 { base.clone() } else { format!("{base}-{n}") };
        let file = folder.join(format!("{name}.{COMPARE_EXTENSION}"));
        if sw_project_file::is_free(&file).map_err(|e| project::io("read", &e))? {
            return Ok(file);
        }
    }
    Err(wrong_state("every file name of this comparison is taken"))
}

/// `name` with each character that is no letter, digit, `-` or `_` a `-`, to name a file.
fn plain(name: &str) -> String {
    name.chars().map(|c| if c.is_alphanumeric() || c == '_' { c } else { '-' }).collect()
}

/// Marks `comparison` and `members` as such, keeps a tab of the caller on each member and follows them.
fn started(process: &Process, cx: &CallContext, comparison: &Arc<Session>, members: &[Arc<Session>]) -> Reply<()> {
    comparison.compares.store(true, Ordering::Release);
    for member in members {
        member.compared.store(true, Ordering::Release);
        crate::tabs::tab(process, cx, member.id)?;
    }
    #[cfg(not(target_arch = "wasm32"))]
    follow(comparison, members);
    Ok(())
}

/// After `session` opened its project: when it is a comparison, opens the projects it compares or finds the sessions
/// that have them open, and follows them.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn opened(process: &Process, cx: &CallContext, folders: &Folders, session: &Arc<Session>) -> Reply<()> {
    let files: Vec<(ProjectId, Option<PathBuf>)> = {
        let tapes = session.tapes();
        if !tapes.compares() {
            return Ok(());
        }
        let projects = tapes.compared().map_err(|e| project::io("read", &e))?;
        let captures = tapes.captures();
        projects.into_iter().map(|project| (project, attached_path(captures, project))).collect()
    };
    let references_in = references::references_in(process, folders, cx)?;
    let mut members = Vec::new();
    for (project, file) in files {
        let place = (folders, references_in.as_deref());
        if let Some(member) = member_session((process, cx), place, project, file.as_deref())? {
            members.push(member);
        }
    }
    started(process, cx, session, &members)
}

/// Where the file or folder of attached project `project` lies.
fn attached_path(captures: &Captures, project: ProjectId) -> Option<PathBuf> {
    sw_compare::attached(captures, project).and_then(|store| store.path().map(Path::to_path_buf))
}

/// The session that has project `project` open, or one opened from `file` in `folders`, its references inside the
/// places given with them; `None` for a project of no file, as a spilled one whose session closed.
#[cfg(not(target_arch = "wasm32"))]
fn member_session(
    (process, cx): (&Process, &CallContext),
    (folders, references_in): (&Folders, Option<&[PathBuf]>),
    project: ProjectId,
    file: Option<&Path>,
) -> Reply<Option<Arc<Session>>> {
    if let Some(open) = holder(process, project) {
        return Ok(Some(open));
    }
    let Some(file) = file.filter(|file| file.exists()) else {
        return Ok(None);
    };
    let name = MaxLen::new(UNTITLED.to_owned()).expect("the name is short");
    let wall_zero = process.common().clock.wall_zero();
    let made = making::make((process, cx), name, |record| {
        project::opened(folders, (record, wall_zero), (file.to_path_buf(), references_in)).map(|(tapes, project)| (tapes, Some(project)))
    })?;
    Ok(Some(made))
}

/// The open session whose project is `project`.
pub(crate) fn holder(process: &Process, project: ProjectId) -> Option<Arc<Session>> {
    process
        .sessions()
        .into_iter()
        .find(|session| session.tapes().captures().store().project().id() == project)
}

/// What comparison `session` compares, and its layout.
pub(crate) fn compared(process: &Process, session: &Session) -> Reply<ComparisonOwned> {
    let (projects, layout, captures) = {
        let tapes = session.tapes();
        let layout = tapes.view_layout().filter(|_| tapes.compares()).ok_or(refused(CompareError::NotComparison))?;
        let projects = tapes.compared().map_err(|e| project::io("read", &e))?;
        let start = |project| tapes.member_start(project).map(|start| (project, start));
        let projects = projects.into_iter().take(COMPARED_MAX).map(start).collect::<Result<Vec<_>, _>>();
        (projects.map_err(|e| project::io("read", &e))?, layout, tapes.captures().clone())
    };
    let mut listed = Vec::new();
    for (project, start) in projects {
        let open = holder(process, project);
        let named = open.as_ref().map(|open| open.info().name.into_inner());
        let file = attached_path(&captures, project);
        let stem = file.as_deref().and_then(Path::file_stem).map(|stem| stem.to_string_lossy().into_owned());
        let name = named.or(stem).unwrap_or_default();
        let name = MaxLen::new(sw_session_host::calls::cut(&name, SESSION_NAME_MAX).to_owned()).expect("cut to SESSION_NAME_MAX");
        let start = start.map(|at| SessionTime::new(Nanos::new(at.0)));
        listed.push(ComparedProjectOwned { project, name, session: open.map(|open| open.id), start });
    }
    let bytes = MaxLen::new(layout).ok().ok_or(refused(CompareError::NotLayout))?;
    Ok(ComparisonOwned {
        projects: MaxLen::new(listed).expect("at most COMPARED_MAX"),
        layout: ViewLayoutOwned { bytes },
    })
}

/// Lines up the projects of comparison `session` anew, as the caller of `cx`.
pub(crate) fn align(session: &Session, cx: &CallContext, alignment: &AlignmentOwned) -> Reply<()> {
    let me = session.actors.me(connection(cx)).map_err(|e| Error::denied(e.to_string()))?;
    let name = session.kept_name(me.id);
    let by = Editor {
        actor: me.id,
        doer: Doer { name: &name, kind: me.kind },
        now: session.clock.now(),
    };
    let last = session.change_tapes(|tapes| tapes.align(by, alignment).map_err(|e| fault(&e)))?;
    if let Some(entry) = last {
        session.note(ChangeKind::Entry(entry));
    }
    session.note(ChangeKind::Gap);
    Ok(())
}

/// Keeps `layout` as the layout of `session`'s timeline.
pub(crate) fn set_layout(session: &Session, layout: &ViewLayoutOwned) -> Reply<()> {
    session.change_tapes(|tapes| tapes.set_layout(&layout.bytes).map_err(|e| fault(&e)))?;
    session.note(ChangeKind::View);
    Ok(())
}

/// The session an edit on `targets` made in `session` goes to, and the targets in that session's time: see the
/// module. A compared project whose session closed opens again, for the caller of `cx`.
pub(crate) fn route(
    process: &Process,
    cx: &CallContext,
    session: &Arc<Session>,
    targets: &[TargetOwned],
) -> Reply<(Arc<Session>, Vec<TargetOwned>)> {
    let stay = || Ok((Arc::clone(session), targets.to_vec()));
    if !session.compares() {
        return stay();
    }
    let captures = session.tapes().captures().clone();
    let members = sw_compare::members(&captures).map_err(|e| project::io("read", &e))?;
    let owners: Vec<Option<&Member>> = targets.iter().map(|target| owner(&captures, &members, target)).collect();
    let Some(Some(first)) = owners.first().copied() else {
        return stay();
    };
    if owners.iter().any(|owner| owner.is_none_or(|owner| owner.project != first.project)) {
        return stay();
    }
    #[cfg(not(target_arch = "wasm32"))]
    let to = {
        let folders = locked(&process.folders).clone().ok_or_else(|| Error::unavailable(project::NO_FILES))?;
        let references_in = references::references_in(process, &folders, cx)?;
        let place = (&folders, references_in.as_deref());
        member_session((process, cx), place, first.project, attached_path(&captures, first.project).as_deref())?
    };
    #[cfg(target_arch = "wasm32")]
    let to = holder(process, first.project);
    let to = to.ok_or_else(|| wrong_state("the compared project's session closed and it has no file to open"))?;
    let moved = targets.iter().map(|target| in_member(&captures, first, &to, target)).collect::<Reply<_>>()?;
    // The gate noted the call on the comparison alone.
    process.acted(connection(cx), to.id);
    Ok((to, moved))
}

/// `error` of [route] as an answer of another area than `session`'s: a refusal of the session's is internal there.
pub(crate) fn elsewhere<E>(error: CallError<SessionError>) -> CallError<E> {
    match error.into_api() {
        Ok(refused) => Error::internal(refused.to_string()).into(),
        Err(common) => common.into(),
    }
}

/// The compared project `target` names: that of its run, or of its comment or marker; `None` for one of the
/// comparison's own, as a time.
fn owner<'m>(captures: &Captures, members: &'m [Member], target: &TargetOwned) -> Option<&'m Member> {
    let run = match target {
        TargetOwned::Track(track) | TargetOwned::Stretch { track, .. } => track.run,
        TargetOwned::Item(item) | TargetOwned::Items { first: item, .. } => sw_compare::home_of(captures, item.run),
        TargetOwned::Entry(EntryRef::Project(at)) => return members.iter().find(|member| member.project == at.project),
        _ => return None,
    };
    members.iter().find(|member| member.runs.contains(&run))
}

/// `target`, of `member`'s project in the comparison of `captures`, in the time of `to`, the session that has that
/// project open.
fn in_member(captures: &Captures, member: &Member, to: &Session, target: &TargetOwned) -> Reply<TargetOwned> {
    let TargetOwned::Stretch { track, range } = target else {
        return Ok(target.clone());
    };
    let theirs = to.tapes().captures().clone();
    let moved = |at: SessionTime| -> Reply<SessionTime> {
        let on = sw_compare::on_member(captures, member, track.run, Tick(at.raw())).map_err(|e| project::io("read", &e))?;
        let on = on.map(|on| theirs.on_session(on)).transpose().map_err(|e| project::io("read", &e))?.flatten();
        let on = on.ok_or_else(|| wrong_state("the stretch has no place in its project's time"))?;
        Ok(SessionTime::new(Nanos::new(on.0)))
    };
    let range = sw_api_types::TimeRange { start: moved(range.start)?, end: moved(range.end)? };
    Ok(TargetOwned::Stretch { track: *track, range })
}

/// After an edit routed from comparison `from` to another session: the comparison takes it at once.
pub(crate) fn routed(from: &Session, to: &Session) {
    if from.id != to.id {
        took(from);
    }
}

/// Takes what the compared projects of `comparison` added, and tells its callers.
fn took(comparison: &Session) {
    let captures = comparison.tapes().captures().clone();
    match sw_compare::follow_attached(&captures) {
        Ok(true) => comparison.note(ChangeKind::Gap),
        Ok(false) => {}
        Err(error) => crate::marks::project_failed("followed", &error),
    }
}

/// Follows the sessions `members` that `comparison` compares, until it is gone.
#[cfg(not(target_arch = "wasm32"))]
fn follow(comparison: &Arc<Session>, members: &[Arc<Session>]) {
    let wakes = members.iter().map(|member| member.tapes().captures().store().subscribe()).collect();
    let work = follower(Arc::downgrade(comparison), wakes);
    if let Err(error) = comparison.tasks.spawn(FOLLOWER, Box::pin(work)) {
        crate::marks::project_failed("followed", &error);
    }
}

/// Waits for a change of a compared session's store and has the comparison take it, until the comparison or every one of
/// those stores is gone.
#[cfg(not(target_arch = "wasm32"))]
async fn follower(comparison: Weak<Session>, mut wakes: Vec<sw_capture::eventfull_store::Subscription>) {
    loop {
        let changed = std::future::poll_fn(|cx| {
            let mut changed = false;
            // A store that is gone answers at once from then on: only the others are waited for.
            wakes.retain_mut(|wake| match wake.poll_changed(cx) {
                Poll::Ready(Look::Changed(_)) => {
                    changed = true;
                    true
                }
                Poll::Ready(Look::StoreGone) => false,
                Poll::Pending => true,
            });
            if changed || wakes.is_empty() {
                Poll::Ready(changed)
            } else {
                Poll::Pending
            }
        })
        .await;
        if !changed {
            return;
        }
        let Some(held) = comparison.upgrade() else {
            return;
        };
        took(&held);
    }
}
