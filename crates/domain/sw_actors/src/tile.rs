//! The tile an agent runs in, and the name a project keeps of its actor.

/// The tile of the app an agent runs in, which program that is and on which PC.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tile {
    /// The number of its `TileId`.
    id: u64,
    /// The agent's program as the app started it, "Claude"; `None` for a command the person typed.
    program: Option<String>,
    /// The other PC the program runs on (AI-32); `None` for this one.
    pc: Option<String>,
}

impl Tile {
    /// The tile of number `id`, whose program runs on this PC.
    pub const fn here(id: u64) -> Self {
        Self { id, program: None, pc: None }
    }

    /// The tile of number `id`, whose program runs on `pc`: the address by which the person started it there.
    pub fn far(id: u64, pc: &str) -> Self {
        Self { id, program: None, pc: Some(pc.to_owned()) }
    }

    /// This tile with the agent `program` in it. The app says so of a program it starts itself, so its grants can be kept.
    #[must_use]
    pub fn running(self, program: &str) -> Self {
        Self { program: Some(program.to_owned()), ..self }
    }

    pub(crate) fn program(&self) -> Option<&str> {
        self.program.as_deref()
    }

    pub(crate) fn pc(&self) -> Option<&str> {
        self.pc.as_deref()
    }

    /// Whether its program runs on another PC.
    pub(crate) const fn is_far(&self) -> bool {
        self.pc.is_some()
    }

    /// Whether both are the same tile of the desk, whatever runs in it.
    pub(crate) const fn is_place_of(&self, other: &Self) -> bool {
        self.id == other.id && self.is_far() == other.is_far()
    }
}

/// The name under which a project keeps the actor `name` of `tile`: without the other PC of `Claude@build 2`, as a
/// project may go to other people (AI-32).
pub(crate) fn kept_name(name: &str, tile: Option<&Tile>) -> String {
    let far = tile.filter(|tile| tile.is_far()).and_then(|_| name.split_once('@'));
    let Some((what, rest)) = far else { return name.to_owned() };
    let number = rest.split_once(' ').map(|(_, number)| format!(" {number}"));
    format!("{what}{}", number.unwrap_or_default())
}
