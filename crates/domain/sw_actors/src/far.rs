//! Who on another PC wrote a script (AI-32): a run of such a text asks for each file as that agent does, whoever starts it.

use crate::registry::Connection;
use crate::state::{Actors, State};
use sw_api_types::ActorId;

/// The agents on other PCs that wrote any of a text.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum FarText {
    /// None did.
    #[default]
    Absent,
    /// This one alone, so a yes that is kept for it covers the text too.
    Of {
        /// The agent's program: "Claude".
        program: String,
        /// The other PC it ran on.
        pc: String,
    },
    /// Several did, or one that no yes is kept for.
    Unknown,
}

impl FarText {
    /// Both texts in one.
    #[must_use]
    pub fn with(self, other: Self) -> Self {
        match (self, other) {
            (Self::Absent, far) | (far, Self::Absent) => far,
            (one, other) if one == other => one,
            _ => Self::Unknown,
        }
    }

    /// Whether an agent on another PC wrote any of it.
    #[must_use]
    pub fn is_far(&self) -> bool {
        *self != Self::Absent
    }
}

/// What `actor` writes as: an agent on another PC, or a script that runs for one or holds its text. One that is
/// not known any more counts as such an agent.
pub(crate) fn text_by(state: &State, actor: ActorId) -> FarText {
    if let Some(far) = state.scripts.far_text_of(actor) {
        return far.clone();
    }
    if state.registry.get(actor).is_none() {
        return FarText::Unknown;
    }
    let Some(tile) = state.registry.tile_of(actor).filter(|tile| tile.is_far()) else {
        return FarText::Absent;
    };
    let named = tile.program().zip(tile.pc());
    named.map_or(FarText::Unknown, |(program, pc)| FarText::Of { program: program.to_owned(), pc: pc.to_owned() })
}

impl Actors {
    /// Whose text a script holds that `actor` writes, where that is an agent on another PC.
    pub fn far_text_by(&self, actor: ActorId) -> FarText {
        text_by(&self.lock(), actor)
    }

    /// The app says that the script on `connection` runs a text that holds `far`: it asks for files as that agent does. Said
    /// before the script's first call. A caller that is no script is passed over.
    pub fn holds_far_text(&self, connection: Connection, far: FarText) {
        self.change(|state| {
            if let Some(script) = state.registry.on(connection).map(|actor| actor.id) {
                state.scripts.holds(script, far);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::FarText;

    #[test]
    fn a_text_of_two_agents_is_of_none_alone() {
        let of = |pc: &str| FarText::Of { program: "Claude".to_owned(), pc: pc.to_owned() };
        assert_eq!(FarText::Absent.with(of("build")), of("build"));
        assert_eq!(of("build").with(FarText::Absent), of("build"));
        assert_eq!(of("build").with(of("build")), of("build"));
        assert_eq!(of("build").with(of("lab")), FarText::Unknown);
        assert_eq!(FarText::Unknown.with(FarText::Absent), FarText::Unknown);
        assert!(!FarText::Absent.is_far());
    }
}
