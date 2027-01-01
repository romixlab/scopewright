//! Which board of a panel is arranged, and where a new part goes.
//!
//! What stands in a part of a board rests while that board is arranged, and is moved with its part. "Arrange inside" turns that
//! round: the board or the section in the part is arranged, and the boards around it rest.

use crate::arrange::is_board;
use crate::view::PanelView;
use sw_panel_files::{KindOwned, NodeIndex, NodeOwned};

/// What the person reads for `node`: its label, or its id where it has none.
pub(crate) const fn name_of(node: &NodeOwned) -> &str {
    if node.label.is_empty() {
        node.id.as_str()
    } else {
        node.label.as_str()
    }
}

/// Whether other parts stand in a part of this kind.
pub(crate) const fn is_group(kind: &KindOwned) -> bool {
    is_board(kind) || matches!(kind, KindOwned::Section | KindOwned::Tabs | KindOwned::Row)
}

impl PanelView {
    /// The node with the id `id`.
    pub(crate) fn find(&self, id: &str) -> Option<NodeIndex> {
        let mut nodes = (0..=u16::MAX).map(NodeIndex::new).zip(&self.panel.nodes);
        nodes.find(|(_, node)| node.id == id).map(|(at, _)| at)
    }

    /// The nodes around `at`, the nearest first.
    fn around(&self, at: NodeIndex) -> impl Iterator<Item = NodeIndex> {
        let parent = |at: &NodeIndex| self.node(*at).and_then(|(node, _)| node.parent);
        core::iter::successors(parent(&at), parent)
    }

    /// Whether the parts of the board `at` are in the hand, and not the part that it stands in.
    pub(crate) fn is_arranged(&self, at: NodeIndex) -> bool {
        let inside = self.arranging.inside().and_then(|id| self.find(id));
        self.arranging.is_on() && !inside.is_some_and(|inside| self.around(inside).any(|outer| outer == at))
    }

    /// Whether the part `at` is the one that is arranged inside, or stands around it.
    pub(crate) fn is_way_inside(&self, at: NodeIndex) -> bool {
        let inside = self.arranging.inside().and_then(|id| self.find(id));
        inside.is_some_and(|inside| inside == at || self.around(inside).any(|outer| outer == at))
    }

    /// What "Arrange inside" opens of the part `at`: its first board, else the part itself where others stand in it.
    pub(crate) fn room_in(&self, at: NodeIndex) -> Option<&NodeOwned> {
        let own = || self.node(at).map(|(node, _)| node).filter(|node| is_group(&node.kind));
        self.board_in(at).or_else(own)
    }

    /// The first board in the part `at`, or `at` itself where it is one.
    fn board_in(&self, at: NodeIndex) -> Option<&NodeOwned> {
        let (node, _) = self.node(at)?;
        if is_board(&node.kind) {
            return Some(node);
        }
        self.children(at).iter().find_map(|child| self.board_in(*child))
    }

    /// Where a new part goes: into the picked part, or beside it where nothing stands in it. Without one it goes into the
    /// board that is arranged, else the first one. `None` for the end of the panel itself.
    pub(crate) fn container(&self) -> Option<&NodeOwned> {
        let group = |at: NodeIndex| self.node(at).map(|(node, _)| node).filter(|node| is_group(&node.kind));
        if let Some(picked) = self.arranging.picked().and_then(|id| self.find(id)) {
            return group(picked).or_else(|| self.around(picked).find_map(group));
        }
        let inside = self.arranging.inside().and_then(|id| self.find(id)).and_then(group);
        inside.or_else(|| self.panel.nodes.iter().find(|node| is_board(&node.kind)))
    }
}
