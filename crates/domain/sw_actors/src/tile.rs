//! The tile an agent runs in, and the name a project keeps of its actor.

/// The tile of the app an agent runs in, and whether its program runs on this PC.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tile {
    /// The number of its `TileId`.
    id: u64,
    /// The program runs on another PC (AI-32).
    pub(crate) is_far: bool,
}

impl Tile {
    /// The tile of number `id`, whose program runs on this PC.
    pub const fn here(id: u64) -> Self {
        Self { id, is_far: false }
    }

    /// The tile of number `id`, whose program runs on another PC.
    pub const fn far(id: u64) -> Self {
        Self { id, is_far: true }
    }
}

/// The name under which a project keeps the actor `name` of `tile`: without the other PC of `Claude@build 2`, as a
/// project may go to other people (AI-32).
pub(crate) fn kept_name(name: &str, tile: Option<Tile>) -> String {
    let far = tile.filter(|tile| tile.is_far).and_then(|_| name.split_once('@'));
    let Some((what, rest)) = far else { return name.to_owned() };
    let number = rest.split_once(' ').map(|(_, number)| format!(" {number}"));
    format!("{what}{}", number.unwrap_or_default())
}
