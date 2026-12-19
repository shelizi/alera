//! Stable workbench group topology. The live two-pane renderer uses a
//! compatibility projection; topology never owns editor buffers or Host PTYs.

use super::{PaneAxis, PaneDirection};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct GroupId(u64);

#[derive(Debug, Clone, PartialEq, Eq)]
enum Node {
    Group(GroupId),
    Split {
        axis: PaneAxis,
        first: Box<Self>,
        second: Box<Self>,
    },
}

impl Node {
    fn group(&self) -> Option<GroupId> {
        match self {
            Self::Group(id) => Some(*id),
            Self::Split { .. } => None,
        }
    }

    fn split_at(&mut self, origin: GroupId, sibling: GroupId, direction: PaneDirection) -> bool {
        match self {
            Self::Group(id) if *id == origin => {
                let (first, second) = if direction.secondary_first() {
                    (sibling, origin)
                } else {
                    (origin, sibling)
                };
                *self = Self::Split {
                    axis: direction.axis(),
                    first: Box::new(Self::Group(first)),
                    second: Box::new(Self::Group(second)),
                };
                true
            }
            Self::Group(_) => false,
            Self::Split { first, second, .. } => {
                first.split_at(origin, sibling, direction)
                    || second.split_at(origin, sibling, direction)
            }
        }
    }

    /// Remove only the addressed group and promote its sibling subtree intact.
    fn collapse(&mut self, target: GroupId) -> bool {
        let Self::Split { first, second, .. } = self else {
            return false;
        };
        let survivor = if first.group() == Some(target) {
            Some(second)
        } else if second.group() == Some(target) {
            Some(first)
        } else {
            return first.collapse(target) || second.collapse(target);
        };
        // Move the surviving subtree without cloning group identity.
        if let Some(survivor) = survivor {
            *self = *std::mem::replace(survivor, Box::new(Self::Group(target)));
        }
        true
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct GroupTopology {
    root: Node,
    primary: GroupId,
    next_id: u64,
}

impl Default for GroupTopology {
    fn default() -> Self {
        let primary = GroupId(0);
        Self {
            root: Node::Group(primary),
            primary,
            next_id: 1,
        }
    }
}

impl GroupTopology {
    pub(super) fn primary(&self) -> GroupId {
        self.primary
    }

    /// Invalidate captured group identities even if the rebuilt layout is
    /// visually identical. Identity is runtime-local and not serialized.
    pub(super) fn reset(&mut self) {
        let primary = self.allocate();
        self.root = Node::Group(primary);
        self.primary = primary;
    }

    fn allocate(&mut self) -> GroupId {
        let id = GroupId(self.next_id);
        self.next_id = self
            .next_id
            .checked_add(1)
            .expect("workbench group IDs exhausted");
        id
    }

    pub(super) fn split_at(
        &mut self,
        origin: GroupId,
        direction: PaneDirection,
    ) -> Option<GroupId> {
        let sibling = self.allocate();
        self.root
            .split_at(origin, sibling, direction)
            .then_some(sibling)
    }

    pub(super) fn collapse(&mut self, target: GroupId) -> bool {
        target != self.primary && self.root.collapse(target)
    }

    pub(super) fn root_axis(&self) -> Option<PaneAxis> {
        match self.root {
            Node::Split { axis, .. } => Some(axis),
            Node::Group(_) => None,
        }
    }

    pub(super) fn set_root_axis(&mut self, new_axis: PaneAxis) {
        if let Node::Split { axis, .. } = &mut self.root {
            *axis = new_axis;
        }
    }

    /// Project only an exact root pair to legacy Primary/Secondary. A nested
    /// layout must acquire real per-group content owners before being rendered.
    pub(super) fn legacy_secondary(&self) -> Option<(GroupId, bool)> {
        let Node::Split { first, second, .. } = &self.root else {
            return None;
        };
        let (first, second) = (first.group()?, second.group()?);
        if first == self.primary {
            Some((second, false))
        } else if second == self.primary {
            Some((first, true))
        } else {
            None
        }
    }

    pub(super) fn set_legacy_secondary_first(&mut self, first: bool) {
        if self
            .legacy_secondary()
            .is_some_and(|(_, current)| current != first)
        {
            if let Node::Split { first, second, .. } = &mut self.root {
                std::mem::swap(first, second);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeated_split_targets_exact_leaf_and_collapse_keeps_surviving_group_ids() {
        let mut tree = GroupTopology::default();
        let original = tree.primary();
        let right = tree.split_at(original, PaneDirection::Right).unwrap();
        let above_right = tree.split_at(right, PaneDirection::Up).unwrap();

        assert_eq!(
            tree.root,
            Node::Split {
                axis: PaneAxis::Horizontal,
                first: Box::new(Node::Group(original)),
                second: Box::new(Node::Split {
                    axis: PaneAxis::Vertical,
                    first: Box::new(Node::Group(above_right)),
                    second: Box::new(Node::Group(right)),
                }),
            }
        );
        assert_eq!(tree.legacy_secondary(), None);
        assert!(tree.collapse(right));
        assert_eq!(tree.legacy_secondary(), Some((above_right, false)));
        assert_eq!(tree.root_axis(), Some(PaneAxis::Horizontal));
        assert!(!tree.collapse(original));
        assert!(tree.split_at(right, PaneDirection::Left).is_none());
        assert!(tree.collapse(above_right));
        assert_eq!(tree.root, Node::Group(original));
        let reopened = tree.split_at(original, PaneDirection::Left).unwrap();
        assert_ne!(reopened, right);
        assert_ne!(reopened, above_right);
        assert_eq!(tree.legacy_secondary(), Some((reopened, true)));
    }
}
