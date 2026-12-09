//! Red-black collision bins. The bucket's iteration chain is kept separately:
//! balancing changes that chain only by moving the resulting root to its head.
use std::ops::Not;

pub(super) type Id = usize;
pub(super) type Edge = Option<Id>;

#[derive(Clone, Copy)]
pub(super) enum Side {
    Left = 0,
    Right = 1,
}

impl Not for Side {
    type Output = Self;
    fn not(self) -> Self {
        match self {
            Self::Left => Self::Right,
            Self::Right => Self::Left,
        }
    }
}

#[derive(Clone, Copy, Default)]
pub(super) struct Link {
    pub parent: Edge,
    child: [Edge; 2],
    red: bool,
}

impl Link {
    pub fn child(self, side: Side) -> Edge {
        self.child[side as usize]
    }
    pub fn side_of(self, id: Id) -> Side {
        if self.child(Side::Left) == Some(id) {
            Side::Left
        } else {
            Side::Right
        }
    }
}

pub(super) fn attach(links: &mut [Link], parent: Id, side: Side, child: Edge) {
    links[parent].child[side as usize] = child;
    if let Some(child) = child {
        links[child].parent = Some(parent);
    }
}

fn replace(links: &mut [Link], root: &mut Id, old: Id, new: Id) {
    if let Some(parent) = links[old].parent {
        let side = links[parent].side_of(old);
        attach(links, parent, side, Some(new));
    } else {
        *root = new;
        links[new].parent = None;
        links[new].red = false;
    }
}

/// Promote the selected child over the pivot and return that child.
fn rotate(links: &mut [Link], root: &mut Id, pivot: Id, side: Side, promoted: Id) {
    let inside = links[promoted].child(!side);
    replace(links, root, pivot, promoted);
    attach(links, pivot, side, inside);
    attach(links, promoted, !side, Some(pivot));
}

fn is_red(links: &[Link], id: Edge) -> bool {
    id.is_some_and(|i| links[i].red)
}

pub(super) fn insert(links: &mut [Link], root: &mut Id, parent: Id, side: Side, child: Id) {
    links[child] = Link {
        red: true,
        ..Link::default()
    };
    attach(links, parent, side, Some(child));
    let mut node = child;
    while let Some(parent) = links[node].parent {
        if !links[parent].red {
            break;
        }
        let Some(grandparent) = links[parent].parent else {
            break;
        };
        let branch = links[grandparent].side_of(parent);
        if let Some(uncle) = links[grandparent].child(!branch).filter(|&i| links[i].red) {
            links[parent].red = false;
            links[uncle].red = false;
            links[grandparent].red = true;
            node = grandparent;
        } else {
            let lifted = if links[parent].child(!branch) == Some(node) {
                rotate(links, root, parent, !branch, node);
                node
            } else {
                parent
            };
            links[lifted].red = false;
            links[grandparent].red = true;
            rotate(links, root, grandparent, branch, lifted);
            break;
        }
    }
    links[*root].red = false;
}

pub(super) fn small_after_remove(links: &[Link], root: Id) -> bool {
    links[root].child(Side::Right).is_none()
        || links[root]
            .child(Side::Left)
            .and_then(|i| links[i].child(Side::Left))
            .is_none()
}

/// Unlink the supplied node, keeping each key's node identity. In the case
/// with two children, exchange its tree position with its in-order successor
/// before deleting; the linked iteration order is not exchanged.
pub(super) fn remove(links: &mut [Link], root: &mut Id, node: Id) {
    let left = links[node].child(Side::Left);
    let right = links[node].child(Side::Right);
    let replacement = match (left, right) {
        (Some(left), Some(right)) => {
            let mut successor = right;
            while let Some(earlier) = links[successor].child(Side::Left) {
                successor = earlier;
            }
            let color = links[node].red;
            links[node].red = links[successor].red;
            links[successor].red = color;
            let after = links[successor].child(Side::Right);
            let former = links[successor].parent;
            replace(links, root, node, successor);
            if successor == right {
                attach(links, successor, Side::Right, Some(node));
            } else if let Some(former) = former {
                // The successor was the leftmost child of its former parent.
                attach(links, former, Side::Left, Some(node));
                attach(links, successor, Side::Right, Some(right));
            }
            attach(links, successor, Side::Left, Some(left));
            attach(links, node, Side::Left, None);
            attach(links, node, Side::Right, after);
            after.unwrap_or(node)
        }
        _ => left.or(right).unwrap_or(node),
    };
    if replacement != node {
        replace(links, root, node, replacement);
    }
    if !links[node].red {
        rebalance_after_remove(links, root, replacement);
    }
    if replacement == node
        && let Some(parent) = links[node].parent
    {
        let side = links[parent].side_of(node);
        attach(links, parent, side, None);
    }
    links[node] = Link::default();
}

fn rebalance_after_remove(links: &mut [Link], root: &mut Id, mut node: Id) {
    while node != *root && !links[node].red {
        let Some(parent) = links[node].parent else {
            return;
        };
        let near = links[parent].side_of(node);
        let far = !near;
        if let Some(sibling) = links[parent].child(far).filter(|&i| links[i].red) {
            links[sibling].red = false;
            links[parent].red = true;
            rotate(links, root, parent, far, sibling);
        }
        let Some(mut sibling) = links[parent].child(far) else {
            node = parent;
            continue;
        };
        let inner = links[sibling].child(near);
        let outer = links[sibling].child(far);
        if !is_red(links, inner) && !is_red(links, outer) {
            links[sibling].red = true;
            node = parent;
            continue;
        }
        if !is_red(links, outer)
            && let Some(inner) = inner
        {
            links[inner].red = false;
            links[sibling].red = true;
            rotate(links, root, sibling, near, inner);
            sibling = inner;
        }
        links[sibling].red = links[parent].red;
        if let Some(outer) = links[sibling].child(far) {
            links[outer].red = false;
        }
        links[parent].red = false;
        rotate(links, root, parent, far, sibling);
        return;
    }
    links[node].red = false;
}
