//! The actors of the process and the connections they call on.

use crate::refusals::Asker;
use crate::tile::{Tile, kept_name};
use sw_api_types::{ACTOR_NAME_MAX, ActorId, ActorInfoOwned, ActorKind, CLIENT_MAX, Effects, Face, SessionTime};
use ww_api::prelude::MaxLen;

/// Most actors kept, the departed included, so the acts of a departed actor still name it.
pub const ACTORS_KEPT_MAX: usize = 256;
/// Most connections one actor is on: the person's main window, per session the process may open (16) a tab and an
/// OS window of its own, and 32 views that ask their own questions (DEV-27).
pub const CONNECTIONS_PER_ACTOR_MAX: usize = 65;

/// A connection of a face, by wire_weaver's `ConnectionId` number; the app's own windows use 0.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Connection(pub u32);

impl Connection {
    /// The app's own windows, wire_weaver's `ConnectionId::LOCAL`.
    pub const LOCAL: Self = Self(0);
}

/// One arrival of a caller on a connection. A later caller may get the number of a [Connection] that ended, never its
/// arrival.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Arrival(u64);

/// An actor arriving on a connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Joining<'a> {
    /// A person's name as is; an agent's or a tool's base name, to which the process adds `#N`.
    pub name: &'a str,
    /// Person, agent or tool.
    pub kind: ActorKind,
    /// How it reaches the session.
    pub face: Face,
    /// An MCP client's name and version.
    pub client: Option<&'a str>,
}

/// Why an actor could not join.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JoinError {
    /// As many actors are connected as the process lists.
    TooMany {
        /// The limit.
        max: usize,
    },
    /// The name is empty or longer than [ACTOR_NAME_MAX] bytes with its number.
    BadName,
    /// The client text is longer than [CLIENT_MAX] bytes.
    BadClient,
    /// Another actor has that name, or the id that is made of it.
    NameInUse,
    /// The connection already has an actor.
    ConnectionInUse,
    /// No actor is on the connection another one is to join.
    NoActor,
    /// The actor is on [CONNECTIONS_PER_ACTOR_MAX] connections already.
    TooManyConnections,
    /// Only a person's connection may ask its own questions.
    NotAPerson,
    /// The caller is a script, and no script starts another.
    IsAScript,
}

impl core::fmt::Display for JoinError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::TooMany { max } => write!(f, "{max} actors are connected already"),
            Self::BadName => write!(f, "the name is empty or longer than {ACTOR_NAME_MAX} bytes"),
            Self::BadClient => write!(f, "the client text is longer than {CLIENT_MAX} bytes"),
            Self::NameInUse => f.write_str("another actor has that name"),
            Self::ConnectionInUse => f.write_str("the connection already has an actor"),
            Self::NoActor => f.write_str("no actor is on that connection"),
            Self::TooManyConnections => write!(f, "the actor is on {CONNECTIONS_PER_ACTOR_MAX} connections already"),
            Self::IsAScript => f.write_str("a script starts no other script"),
            Self::NotAPerson => f.write_str("only a person's caller asks its own questions"),
        }
    }
}

impl core::error::Error for JoinError {}

/// The id of the actor named `name`: the 64-bit FNV-1a hash of its bytes, the same in every process.
pub fn actor_id(name: &str) -> ActorId {
    const OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
    const PRIME: u64 = 0x0000_0100_0000_01b3;
    ActorId(name.bytes().fold(OFFSET, |hash, byte| (hash ^ u64::from(byte)).wrapping_mul(PRIME)))
}

struct Entry {
    info: ActorInfoOwned,
    /// The tile an agent of the app's tiles runs in; `None` for every other actor.
    tile: Option<Tile>,
    /// The connections the actor is on; none once it departed.
    connections: Vec<Connection>,
    /// Those of [Entry::connections] an agent or a tool opened beside its own, as its tab is: they keep it no longer
    /// than its own do.
    beside: Vec<Connection>,
    /// Those of [Entry::connections] whose caller shows a held call's question where the call was made: only a
    /// person's (DEV-27). With each, the effects it does not ask about (DEV-34).
    asking: Vec<(Connection, Effects)>,
}

impl Entry {
    /// Whether this is an agent or a tool that came by itself, in no tile. A script is its starter's.
    fn is_loose(&self) -> bool {
        self.tile.is_none() && is_loose(self.info.kind, self.info.face)
    }
}

/// Whether an actor in no tile is one that came by itself: neither a person nor a script.
fn is_loose(kind: ActorKind, face: Face) -> bool {
    kind != ActorKind::Person && face != Face::Script
}

/// The actors known to the process, connected or departed.
#[derive(Default)]
pub(crate) struct Registry {
    entries: Vec<Entry>,
    /// The last number given to a base name (`claude-code` → 2 after `claude-code#2`); never reused.
    numbers: Vec<(String, u32)>,
    /// The arrival of each connection an actor is on.
    arrivals: Vec<(Connection, Arrival)>,
    /// How many connections arrived so far.
    arrived: u64,
    /// The connected actors, or what one may do, changed since [Registry::take_moved].
    moved: bool,
}

impl Registry {
    pub(crate) fn join(
        &mut self,
        connection: Connection,
        joining: &Joining<'_>,
        connected_max: usize,
        now: SessionTime,
    ) -> Result<ActorId, JoinError> {
        self.admits(connection, connected_max)?;
        let name = self.name_for(joining)?;
        self.enter(connection, (name, None, joining), now)
    }

    /// The connections of the agent called `name` in another tile than `tile`. Two running programs never share a name,
    /// so its program ended and they are about to leave.
    pub(crate) fn ended_as(&self, name: &str, tile: &Tile) -> Vec<Connection> {
        let known = self.named(name, tile);
        let ended = known.filter(|e| e.tile.as_ref().is_some_and(|other| other != tile));
        ended.map(|e| e.connections.clone()).unwrap_or_default()
    }

    /// Joins the agent of `tile` under its tile's name as given; the same actor for each of its connections.
    ///
    /// An agent the person stopped or silenced stays so when it comes back from the same tile under its name; the agent of
    /// another tile that got the name since is another one. The stop holds for connections that bring the tile's token:
    /// one without it joins by [Self::join] as a client of no tile, whose calls the policy rules as any client's.
    pub(crate) fn join_named(
        &mut self,
        connection: Connection,
        (joining, tile): (&Joining<'_>, Tile),
        connected_max: usize,
        now: SessionTime,
    ) -> Result<ActorId, JoinError> {
        let known = self.named(joining.name, &tile);
        if let Some((is_same, of)) = known.and_then(|e| Some((e.tile.as_ref() == Some(&tile), *e.connections.first()?))) {
            if !is_same {
                return Err(JoinError::NameInUse);
            }
            return self.bind(of, connection);
        }
        self.admits(connection, connected_max)?;
        if joining.name.is_empty() {
            return Err(JoinError::BadName);
        }
        let same = actor_id(&kept_name(joining.name, Some(&tile)));
        let is_place = |e: &&Entry| e.tile.as_ref().is_some_and(|known| known.is_place_of(&tile));
        let known = self.entries.iter().find(|e| e.info.id == same && is_place(e));
        let (stopped, silenced) = known.map(|e| (e.info.stopped, e.info.silenced)).unwrap_or_default();
        let id = self.enter(connection, (joining.name.to_owned(), Some(tile), joining), now)?;
        if stopped {
            self.set_stopped(id, true).expect("it just joined");
        }
        if silenced {
            self.set_silenced(id, true).expect("it just joined");
        }
        Ok(id)
    }

    /// The connected actor that the agent `name` of `tile` would be: of its name, or of the one a project keeps.
    fn named(&self, name: &str, tile: &Tile) -> Option<&Entry> {
        let id = actor_id(&kept_name(name, Some(tile)));
        self.connected().find(|e| e.info.id == id || e.info.name.as_str() == name)
    }

    /// Whose the questions of the actor `id` are, which is no script.
    pub(crate) fn asker(&self, id: ActorId) -> Asker {
        match self.entries.iter().find(|e| e.info.id == id) {
            Some(Entry { info, .. }) if info.kind == ActorKind::Person => Asker::Person,
            Some(Entry { tile: Some(tile), .. }) => Asker::Tile(id, tile.clone()),
            Some(_) | None => Asker::NoTile,
        }
    }

    /// The name a project keeps of the actor `id`.
    pub(crate) fn kept_name(&self, id: ActorId) -> Option<String> {
        let entry = self.entries.iter().find(|e| e.info.id == id)?;
        Some(kept_name(entry.info.name.as_str(), entry.tile.as_ref()))
    }

    /// Whether one more actor may join on `connection`.
    fn admits(&self, connection: Connection, connected_max: usize) -> Result<(), JoinError> {
        if self.on(connection).is_some() {
            return Err(JoinError::ConnectionInUse);
        }
        if self.connected().count() >= connected_max {
            return Err(JoinError::TooMany { max: connected_max });
        }
        Ok(())
    }

    /// Adds the actor `joining` under `name`, of a tile when it runs in one.
    ///
    /// An agent in no tile that the person stopped or silenced may come back under any name, so the next one in no tile
    /// arrives stopped or silenced too, until the person resumes it.
    fn enter(
        &mut self,
        connection: Connection,
        (name, tile, joining): (String, Option<Tile>, &Joining<'_>),
        now: SessionTime,
    ) -> Result<ActorId, JoinError> {
        let client = joining.client.map(|c| MaxLen::new(c.to_owned())).transpose().map_err(|_| JoinError::BadClient)?;
        let kept = kept_name(&name, tile.as_ref());
        let id = actor_id(&kept);
        // two names may give one id: its acts, grants and work are those of the one that had it first
        if self.kept_name(id).is_some_and(|known| known != kept) {
            return Err(JoinError::NameInUse);
        }
        let name = MaxLen::new(name).map_err(|_| JoinError::BadName)?;
        let is_loose = tile.is_none() && is_loose(joining.kind, joining.face);
        let loose = || self.entries.iter().filter(|e| is_loose && e.is_loose());
        let info = ActorInfoOwned {
            id,
            name,
            kind: joining.kind,
            face: joining.face,
            client,
            since: now,
            stopped: loose().any(|e| e.info.stopped),
            silenced: loose().any(|e| e.info.silenced),
        };
        self.entries.retain(|e| e.info.id != id);
        self.forget_departed();
        self.entries.push(Entry {
            info,
            tile,
            connections: vec![connection],
            beside: Vec::new(),
            asking: Vec::new(),
        });
        self.arrive(connection);
        Ok(id)
    }

    /// Binds `connection` to the actor on `of` too. One of an agent or a tool leaves with the last of its own.
    pub(crate) fn also_on(&mut self, of: Connection, connection: Connection) -> Result<ActorId, JoinError> {
        let id = self.bind(of, connection)?;
        if let Some(entry) = self.entries.iter_mut().find(|e| e.info.id == id && e.info.kind != ActorKind::Person) {
            entry.beside.push(connection);
        }
        Ok(id)
    }

    /// Adds `connection` to those of the actor on `of`.
    fn bind(&mut self, of: Connection, connection: Connection) -> Result<ActorId, JoinError> {
        if self.on(connection).is_some() {
            return Err(JoinError::ConnectionInUse);
        }
        let entry = self.entries.iter_mut().find(|e| e.connections.contains(&of)).ok_or(JoinError::NoActor)?;
        if entry.connections.len() >= CONNECTIONS_PER_ACTOR_MAX {
            return Err(JoinError::TooManyConnections);
        }
        entry.connections.push(connection);
        let id = entry.info.id;
        self.arrive(connection);
        Ok(id)
    }

    /// Notes that a caller arrived on `connection`, which an actor is on from now on.
    fn arrive(&mut self, connection: Connection) {
        let connected: Vec<Connection> = self.connections().collect();
        self.arrivals.retain(|(known, _)| *known != connection && connected.contains(known));
        self.arrived += 1;
        self.arrivals.push((connection, Arrival(self.arrived)));
        self.moved = true;
    }

    /// The arrival of the caller on `connection`; `None` while no actor is on it.
    pub(crate) fn arrival(&self, connection: Connection) -> Option<Arrival> {
        self.on(connection)?;
        self.arrivals.iter().find(|(known, _)| *known == connection).map(|(_, arrival)| *arrival)
    }

    /// Binds `connection` to the person on `of` as a caller that shows a held call's question itself, but asks
    /// nothing about a call of which only `unasked` would ask.
    pub(crate) fn also_asking_on(&mut self, of: Connection, connection: Connection, unasked: Effects) -> Result<ActorId, JoinError> {
        if self.on(of).is_some_and(|actor| actor.kind != ActorKind::Person) {
            return Err(JoinError::NotAPerson);
        }
        let id = self.also_on(of, connection)?;
        if let Some(entry) = self.entries.iter_mut().find(|e| e.info.id == id) {
            entry.asking.push((connection, unasked));
        }
        Ok(id)
    }

    /// Whether the caller on `connection` shows a held call's question itself.
    pub(crate) fn asks_on(&self, connection: Connection) -> bool {
        self.unasked_on(connection).is_some()
    }

    /// The effects the caller on `connection` does not ask about; `None` for one that shows no question.
    pub(crate) fn unasked_on(&self, connection: Connection) -> Option<Effects> {
        self.entries
            .iter()
            .flat_map(|e| &e.asking)
            .find(|(c, _)| *c == connection)
            .map(|(_, unasked)| *unasked)
    }

    /// The name an arriving actor gets: a person's as given, unique among the connected; an agent's or a tool's
    /// with the next number of its base name.
    fn name_for(&mut self, joining: &Joining<'_>) -> Result<String, JoinError> {
        if joining.name.is_empty() || joining.name.len() > ACTOR_NAME_MAX {
            return Err(JoinError::BadName);
        }
        if joining.kind == ActorKind::Person {
            if self.connected().any(|e| e.info.name.as_str() == joining.name) {
                return Err(JoinError::NameInUse);
            }
            return Ok(joining.name.to_owned());
        }
        let number = match self.numbers.iter_mut().find(|(base, _)| base == joining.name) {
            Some((_, last)) => {
                *last += 1;
                *last
            }
            None => {
                self.numbers.push((joining.name.to_owned(), 1));
                1
            }
        };
        let name = format!("{}#{number}", joining.name);
        if name.len() > ACTOR_NAME_MAX {
            return Err(JoinError::BadName);
        }
        Ok(name)
    }

    /// Drops the oldest departed actors past [ACTORS_KEPT_MAX].
    fn forget_departed(&mut self) {
        while self.entries.len() >= ACTORS_KEPT_MAX {
            let Some(oldest) = self.entries.iter().position(|e| e.connections.is_empty()) else {
                return;
            };
            self.entries.remove(oldest);
        }
    }

    /// Unbinds the connection; returns the actor that was on it when that was its last one, those opened beside its own
    /// not counted: they leave with it.
    pub(crate) fn leave(&mut self, connection: Connection) -> Option<ActorId> {
        let entry = self.entries.iter_mut().find(|e| e.connections.contains(&connection))?;
        entry.connections.retain(|c| *c != connection);
        entry.beside.retain(|c| *c != connection);
        entry.asking.retain(|(c, _)| *c != connection);
        if entry.connections.iter().all(|c| entry.beside.contains(c)) {
            entry.connections.clear();
            entry.beside.clear();
        }
        self.moved = true;
        entry.connections.is_empty().then_some(entry.info.id)
    }

    pub(crate) fn on(&self, connection: Connection) -> Option<&ActorInfoOwned> {
        self.entries.iter().find(|e| e.connections.contains(&connection)).map(|e| &e.info)
    }

    /// Whether the actor on `connection` is an agent whose program runs on another PC.
    pub(crate) fn is_far(&self, connection: Connection) -> bool {
        let entry = self.entries.iter().find(|e| e.connections.contains(&connection));
        entry.and_then(|e| e.tile.as_ref()).is_some_and(Tile::is_far)
    }

    /// The tile the agent `id` runs in; `None` for every other actor.
    pub(crate) fn tile_of(&self, id: ActorId) -> Option<&Tile> {
        self.entries.iter().find(|e| e.info.id == id)?.tile.as_ref()
    }

    pub(crate) fn get(&self, id: ActorId) -> Option<&ActorInfoOwned> {
        self.entries.iter().find(|e| e.info.id == id).map(|e| &e.info)
    }

    /// Whether `id` is on a connection now.
    pub(crate) fn is_connected(&self, id: ActorId) -> bool {
        self.connected().any(|e| e.info.id == id)
    }

    /// Stops `id`, or lets it go on; `None` for an actor not known. One in no tile goes on with those that left.
    pub(crate) fn set_stopped(&mut self, id: ActorId, stopped: bool) -> Option<()> {
        if !stopped {
            self.departed_with(id).for_each(|e| e.info.stopped = false);
        }
        let entry = self.entries.iter_mut().find(|e| e.info.id == id)?;
        self.moved |= entry.info.stopped != stopped;
        entry.info.stopped = stopped;
        Some(())
    }

    /// Silences `id`, or lets it ask again; `None` for an actor not known. One in no tile asks again with those that left.
    pub(crate) fn set_silenced(&mut self, id: ActorId, silenced: bool) -> Option<()> {
        if !silenced {
            self.departed_with(id).for_each(|e| e.info.silenced = false);
        }
        let entry = self.entries.iter_mut().find(|e| e.info.id == id)?;
        self.moved |= entry.info.silenced != silenced;
        entry.info.silenced = silenced;
        Some(())
    }

    /// The agents in no tile that left, when `id` is one in no tile: it may be any of them.
    fn departed_with(&mut self, id: ActorId) -> impl Iterator<Item = &mut Entry> {
        let is_one = self.entries.iter().any(|e| e.info.id == id && e.is_loose());
        self.entries.iter_mut().filter(move |e| is_one && e.is_loose() && e.connections.is_empty())
    }

    /// Whether the connected actors, or what one may do, changed since the last call.
    pub(crate) fn take_moved(&mut self) -> bool {
        std::mem::take(&mut self.moved)
    }

    /// The connections that have an actor on them.
    pub(crate) fn connections(&self) -> impl Iterator<Item = Connection> {
        self.connected().flat_map(|e| e.connections.iter().copied())
    }

    pub(crate) fn connected_infos(&self) -> impl Iterator<Item = &ActorInfoOwned> {
        self.connected().map(|e| &e.info)
    }

    pub(crate) fn all(&self) -> impl Iterator<Item = &ActorInfoOwned> {
        self.entries.iter().map(|e| &e.info)
    }

    fn connected(&self) -> impl Iterator<Item = &Entry> {
        self.entries.iter().filter(|e| !e.connections.is_empty())
    }
}

#[cfg(test)]
mod tests {
    use super::{CONNECTIONS_PER_ACTOR_MAX, Connection, JoinError, Joining, Registry, Tile, actor_id};
    use crate::tests::at;
    use sw_api_types::{ActorKind, Face};

    fn agent(name: &str) -> Joining<'_> {
        Joining {
            name,
            kind: ActorKind::Agent,
            face: Face::Mcp,
            client: Some("claude-code 3.1"),
        }
    }

    const TILE: Tile = Tile::here(5);

    #[test]
    fn the_agent_of_a_tile_keeps_its_name_on_every_connection() {
        let mut registry = Registry::default();
        let two = agent("Claude 2");
        let id = registry.join_named(Connection(1), (&two, TILE), 8, at(0)).expect("it joins");
        assert_eq!(
            registry.join_named(Connection(2), (&two, TILE), 8, at(1)),
            Ok(id),
            "a second connection is the same agent"
        );
        let names: Vec<String> = registry.connected().map(|entry| entry.info.name.to_string()).collect();
        assert_eq!(names, ["Claude 2"], "without a number");
        assert_eq!(registry.join_named(Connection(3), (&agent(""), TILE), 8, at(2)), Err(JoinError::BadName));
    }

    #[test]
    fn the_agent_of_a_tile_leaves_with_its_last_connection() {
        let mut registry = Registry::default();
        let two = agent("Claude 2");
        let id = registry.join_named(Connection(1), (&two, TILE), 8, at(0)).expect("it joins");
        registry.join_named(Connection(2), (&two, TILE), 8, at(0)).expect("it joins");
        assert_eq!(registry.leave(Connection(1)), None, "it is still on the other");
        assert_eq!(registry.leave(Connection(2)), Some(id));
        assert_eq!(
            registry.join_named(Connection(3), (&two, TILE), 8, at(1)),
            Ok(id),
            "the same agent when it comes back"
        );
    }

    #[test]
    fn a_tab_keeps_no_agent_whose_own_connections_left() {
        let mut registry = Registry::default();
        let two = agent("Claude 2");
        let id = registry.join_named(Connection(1), (&two, TILE), 8, at(0)).expect("it joins");
        registry.also_on(Connection(1), Connection(40)).expect("a tab");
        registry.join_named(Connection(2), (&two, TILE), 8, at(0)).expect("it joins");
        assert_eq!(registry.leave(Connection(1)), None, "it is still on its other");
        assert_eq!(registry.leave(Connection(2)), Some(id));
        assert_eq!(registry.connections().count(), 0, "the tab left with it");
    }

    #[test]
    fn a_stopped_agent_of_a_tile_comes_back_stopped() {
        let mut registry = Registry::default();
        let two = agent("Claude 2");
        let id = registry.join_named(Connection(1), (&two, TILE), 8, at(0)).expect("it joins");
        registry.set_stopped(id, true).expect("known");
        registry.leave(Connection(1));
        registry.join_named(Connection(2), (&two, TILE), 8, at(1)).expect("it joins");
        assert!(registry.get(id).expect("known").stopped, "a new connection does not let it go on");
        registry.set_stopped(id, false).expect("known");
        registry.leave(Connection(2));
        registry.join_named(Connection(3), (&two, TILE), 8, at(2)).expect("it joins");
        assert!(!registry.get(id).expect("known").stopped, "the person let it go on");
    }

    #[test]
    fn a_stop_does_not_reach_the_agent_of_another_tile_with_the_name() {
        let mut registry = Registry::default();
        let claude = agent("Claude");
        let id = registry.join_named(Connection(1), (&claude, TILE), 8, at(0)).expect("it joins");
        registry.set_stopped(id, true).expect("known");
        registry.leave(Connection(1));
        assert_eq!(registry.join_named(Connection(2), (&claude, Tile::here(6)), 8, at(1)), Ok(id), "the name is the id");
        assert!(!registry.get(id).expect("known").stopped, "another agent, which the person did not stop");
    }

    #[test]
    fn two_agents_of_one_name_never_share_an_actor() {
        let mut registry = Registry::default();
        let claude = agent("Claude");
        registry.join_named(Connection(1), (&claude, TILE), 8, at(0)).expect("it joins");
        assert!(registry.ended_as("Claude", &TILE).is_empty(), "its own tile's");
        assert_eq!(registry.ended_as("Claude", &Tile::here(6)), [Connection(1)]);
        assert_eq!(registry.join_named(Connection(2), (&claude, Tile::here(6)), 8, at(1)), Err(JoinError::NameInUse));

        registry.join(Connection(3), &agent("codex"), 8, at(1)).expect("a client of no tile");
        assert!(registry.ended_as("codex#1", &TILE).is_empty(), "it did not end");
        assert_eq!(registry.join_named(Connection(4), (&agent("codex#1"), TILE), 8, at(1)), Err(JoinError::NameInUse));
    }

    #[test]
    fn a_project_keeps_the_agent_of_another_pc_without_the_pc() {
        let mut registry = Registry::default();
        let there = agent("Claude@build 2");
        let id = registry.join_named(Connection(1), (&there, Tile::far(5, "build")), 8, at(0)).expect("it joins");
        assert_eq!(registry.get(id).expect("known").name.as_str(), "Claude@build 2", "the app shows the PC");
        assert_eq!(registry.kept_name(id).as_deref(), Some("Claude 2"));
        assert_eq!(id, actor_id("Claude 2"), "the id, which the project keeps too, tells no PC");
        let here = (&agent("Claude 2"), Tile::here(6));
        assert_eq!(registry.join_named(Connection(2), here, 8, at(1)), Err(JoinError::NameInUse));

        let odd = registry.join_named(Connection(3), (&agent("a@b"), Tile::here(7)), 8, at(1)).expect("it joins");
        assert_eq!(registry.kept_name(odd).as_deref(), Some("a@b"), "a name of this PC is kept as it is");
    }

    #[test]
    fn a_tiles_agent_never_becomes_the_person_of_that_name() {
        let mut registry = Registry::default();
        let person = Joining {
            name: "Claude",
            kind: ActorKind::Person,
            face: Face::Ui,
            client: None,
        };
        registry.join(Connection::LOCAL, &person, 8, at(0)).expect("joins");
        assert_eq!(registry.join_named(Connection(1), (&agent("Claude"), TILE), 8, at(0)), Err(JoinError::NameInUse));
        assert!(registry.on(Connection(1)).is_none(), "the connection has no actor");
    }

    #[test]
    fn agents_are_numbered_and_never_reuse_a_number() {
        let mut registry = Registry::default();
        let a = registry.join(Connection(17), &agent("claude-code"), 8, at(0)).expect("joins");
        assert_eq!(registry.get(a).expect("known").name.as_str(), "claude-code#1");
        registry.leave(Connection(17));
        let b = registry.join(Connection(18), &agent("claude-code"), 8, at(1)).expect("joins");
        assert_eq!(registry.get(b).expect("known").name.as_str(), "claude-code#2");
        assert_eq!(b, actor_id("claude-code#2"));
        assert!(registry.get(a).is_some(), "a departed actor is still known");
        assert!(registry.on(Connection(17)).is_none(), "its connection is unbound");
        assert_eq!(registry.connections().collect::<Vec<_>>(), [Connection(18)], "only the connected one");
    }

    #[test]
    fn a_connection_holds_one_actor_and_the_count_is_bounded() {
        let mut registry = Registry::default();
        registry.join(Connection(1), &agent("a"), 2, at(0)).expect("joins");
        assert_eq!(registry.join(Connection(1), &agent("b"), 2, at(0)), Err(JoinError::ConnectionInUse));
        registry.join(Connection(2), &agent("b"), 2, at(0)).expect("joins");
        assert_eq!(registry.join(Connection(3), &agent("c"), 2, at(0)), Err(JoinError::TooMany { max: 2 }));
    }

    #[test]
    fn the_person_is_on_a_connection_per_tab_until_the_last_leaves() {
        let mut registry = Registry::default();
        let person = Joining {
            name: "roman",
            kind: ActorKind::Person,
            face: Face::Ui,
            client: None,
        };
        let roman = registry.join(Connection::LOCAL, &person, 8, at(0)).expect("joins");
        assert_eq!(registry.also_on(Connection::LOCAL, Connection(40)), Ok(roman));
        assert_eq!(registry.also_on(Connection(9), Connection(41)), Err(JoinError::NoActor));
        assert_eq!(registry.also_on(Connection::LOCAL, Connection(40)), Err(JoinError::ConnectionInUse));
        assert_eq!(registry.on(Connection(40)).map(|a| a.id), Some(roman));
        assert_eq!(registry.connections().count(), 2);
        assert_eq!(registry.leave(Connection::LOCAL), None, "a tab is still open");
        assert_eq!(registry.connected_infos().count(), 1, "the person is still connected");
        assert_eq!(registry.leave(Connection(40)), Some(roman), "the last connection left");
        assert_eq!(registry.connected_infos().count(), 0);
    }

    #[test]
    fn one_actor_is_on_a_bounded_number_of_connections() {
        let mut registry = Registry::default();
        registry.join(Connection(1), &agent("a"), 2, at(0)).expect("joins");
        for n in 2..=u32::try_from(CONNECTIONS_PER_ACTOR_MAX).expect("small") {
            registry.also_on(Connection(1), Connection(n)).expect("room for it");
        }
        assert_eq!(registry.also_on(Connection(1), Connection(99)), Err(JoinError::TooManyConnections));
    }

    #[test]
    fn a_connected_persons_name_is_taken() {
        let mut registry = Registry::default();
        let roman = Joining {
            name: "roman",
            kind: ActorKind::Person,
            face: Face::Ui,
            client: None,
        };
        registry.join(Connection::LOCAL, &roman, 8, at(0)).expect("joins");
        assert_eq!(registry.join(Connection(5), &roman, 8, at(0)), Err(JoinError::NameInUse));
        assert_eq!(registry.join(Connection(5), &agent(""), 8, at(0)), Err(JoinError::BadName));
    }

    #[test]
    fn another_name_with_the_id_of_an_actor_does_not_join() {
        for is_here in [true, false] {
            let mut registry = Registry::default();
            registry.join(Connection(1), &agent("claude-code"), 8, at(0)).expect("it joins");
            if !is_here {
                registry.leave(Connection(1));
            }
            // as if the next names had been made to have its id
            let known = registry.entries.first_mut().expect("it joined");
            known.info.id = actor_id("codex#1");
            assert_eq!(registry.join(Connection(2), &agent("codex"), 8, at(1)), Err(JoinError::NameInUse));
            let known = registry.entries.first_mut().expect("it is kept");
            known.info.id = actor_id("Claude 2");
            let named = registry.join_named(Connection(2), (&agent("Claude 2"), TILE), 8, at(1));
            assert_eq!(named, Err(JoinError::NameInUse));
            assert_eq!(registry.get(actor_id("Claude 2")).expect("it stays").name.as_str(), "claude-code#1");
        }
    }

    #[test]
    fn the_id_is_a_stable_hash_of_the_name() {
        assert_eq!(actor_id("").0, 0xcbf2_9ce4_8422_2325, "FNV-1a's offset basis");
        assert_ne!(actor_id("roman"), actor_id("roman#1"));
    }
}
