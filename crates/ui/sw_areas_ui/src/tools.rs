//! The drawing tools of a window, one set for the whole window (PLAT-79).

use ve_picture::Tool;

/// What a drag draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum WindowTool {
    /// A range of time, over a timeline alone.
    #[default]
    Range,
    /// A rectangle.
    Rectangle,
    /// A closed outline drawn free hand.
    Lasso,
    /// A free line.
    Stroke,
}

impl WindowTool {
    /// Every tool, in the order the bar shows them.
    pub const ALL: [Self; 4] = [Self::Range, Self::Rectangle, Self::Lasso, Self::Stroke];

    /// Its name.
    pub fn title(self) -> &'static str {
        match self {
            Self::Range => "Time range",
            Self::Rectangle => "Rectangle",
            Self::Lasso => "Lasso",
            Self::Stroke => "Free stroke",
        }
    }

    /// The tool that draws it anywhere in the window; `None` for the time range, which a timeline draws.
    pub fn drawn(self) -> Option<Tool> {
        match self {
            Self::Range => None,
            Self::Rectangle => Some(Tool::Rectangle),
            Self::Lasso => Some(Tool::Lasso),
            Self::Stroke => Some(Tool::Stroke),
        }
    }

    /// Why it cannot be taken in a window that shows a timeline or, with `has_timeline` false, none.
    pub fn off(self, has_timeline: bool) -> Option<&'static str> {
        (self == Self::Range && !has_timeline).then_some("The time range needs a timeline, and this window shows none")
    }
}

#[cfg(test)]
mod tests {
    use super::WindowTool;

    #[test]
    fn only_the_time_range_needs_a_timeline() {
        let off: Vec<_> = WindowTool::ALL.into_iter().filter(|tool| tool.off(false).is_some()).collect();
        assert_eq!(off, [WindowTool::Range]);
        assert!(WindowTool::ALL.iter().all(|tool| tool.off(true).is_none()), "with a timeline each can be taken");
        let drawn = WindowTool::ALL.iter().filter(|tool| tool.drawn().is_some()).count();
        assert_eq!(drawn, 3, "the others are drawn anywhere");
    }
}
