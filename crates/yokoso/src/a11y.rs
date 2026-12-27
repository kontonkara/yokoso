//! Accessibility tree for the lock screen.
//!
//! The lock draws itself and does not walk the element tree, so this publishes
//! a small fixed tree: the window, the password field, Unlock, and the status
//! line. The typed secret never enters the tree. Dots stand in for its length.
//! A missing accessibility bus does not stop the lock.

use std::sync::{Arc, Mutex};

use accesskit::{
    ActionHandler, ActionRequest, ActivationHandler, DeactivationHandler, Live, Node, NodeId, Role, TreeId, TreeInfo,
    TreeUpdate,
};

const WINDOW: NodeId = NodeId(1);
const FIELD: NodeId = NodeId(2);
const UNLOCK: NodeId = NodeId(3);
const STATUS: NodeId = NodeId(4);

/// What a screen reader is allowed to know about the lock.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snap {
    pub user: String,
    pub typed: usize,
    pub checking: bool,
    pub status: Option<String>,
}

/// The full tree for `snap`. Safe to call without a bus.
pub fn tree(snap: &Snap) -> TreeUpdate {
    let mut window = Node::new(Role::Window);
    window.set_label(if snap.user.is_empty() {
        "yokoso lock".to_owned()
    } else {
        format!("{} · yokoso lock", snap.user)
    });
    window.set_children(vec![FIELD, UNLOCK, STATUS]);

    let mut field = Node::new(Role::PasswordInput);
    field.set_label("Password");
    field.set_value("•".repeat(snap.typed));
    if snap.checking {
        field.set_busy();
    }

    let mut unlock = Node::new(Role::Button);
    unlock.set_label("Unlock");

    let mut status = Node::new(Role::Label);
    match &snap.status {
        Some(text) => {
            status.set_value(text.clone());
            status.set_live(Live::Polite);
        }
        None => {
            status.set_value("");
            status.set_hidden();
        }
    }

    let mut info = TreeInfo::new(WINDOW);
    info.toolkit_name = Some("yokoso".into());
    info.toolkit_version = Some(env!("CARGO_PKG_VERSION").into());
    TreeUpdate {
        nodes: vec![(WINDOW, window), (FIELD, field), (UNLOCK, unlock), (STATUS, status)],
        tree: Some(info),
        tree_id: TreeId::ROOT,
        focus: FIELD,
    }
}

/// Holds the platform adapter. `None` from [`Bridge::start`] means the lock
/// continues without a screen reader.
pub struct Bridge {
    snap: Arc<Mutex<Snap>>,
    adapter: accesskit_unix::Adapter,
}

impl Bridge {
    /// Starts the Unix adapter. Returns `None` if that panics, so a broken
    /// accessibility stack cannot take the lock down with it.
    pub fn start(initial: Snap) -> Option<Self> {
        let snap = Arc::new(Mutex::new(initial));
        let activate = Activate(Arc::clone(&snap));
        let built = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            accesskit_unix::Adapter::new(activate, Ignore, Ignore)
        }));
        match built {
            Ok(adapter) => Some(Self { snap, adapter }),
            Err(_) => {
                tracing::warn!("accessibility adapter panicked; the lock stays usable");
                None
            }
        }
    }

    /// Publishes `next` when it differs from the tree already offered.
    pub fn publish(&mut self, next: Snap) {
        {
            let mut guard = self.snap.lock().unwrap_or_else(|error| error.into_inner());
            if *guard == next {
                return;
            }
            *guard = next;
        }
        let snap = Arc::clone(&self.snap);
        self.adapter.update_if_active(move || {
            let guard = snap.lock().unwrap_or_else(|error| error.into_inner());
            tree(&guard)
        });
    }
}

struct Activate(Arc<Mutex<Snap>>);

impl ActivationHandler for Activate {
    fn request_initial_tree(&mut self) -> Option<TreeUpdate> {
        let guard = self.0.lock().unwrap_or_else(|error| error.into_inner());
        Some(tree(&guard))
    }
}

struct Ignore;

impl ActionHandler for Ignore {
    fn do_action(&mut self, _request: ActionRequest) {}
}

impl DeactivationHandler for Ignore {
    fn deactivate_accessibility(&mut self) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(update: &TreeUpdate, id: NodeId) -> &Node {
        update
            .nodes
            .iter()
            .find(|(found, _)| *found == id)
            .map(|(_, node)| node)
            .unwrap()
    }

    #[test]
    fn the_password_field_shows_dots_and_not_the_secret() {
        let update = tree(&Snap {
            user: "nikita".into(),
            typed: 8,
            checking: false,
            status: Some("Wrong password".into()),
        });
        assert_eq!(update.focus, FIELD);
        assert_eq!(update.tree_id, TreeId::ROOT);
        let field = node(&update, FIELD);
        assert_eq!(field.role(), Role::PasswordInput);
        assert_eq!(field.label(), Some("Password"));
        assert_eq!(field.value(), Some("••••••••"));
        assert!(!field.value().unwrap().contains("secret"));
        assert_eq!(node(&update, UNLOCK).label(), Some("Unlock"));
        assert_eq!(node(&update, UNLOCK).role(), Role::Button);
        assert_eq!(node(&update, STATUS).value(), Some("Wrong password"));
        assert!(!node(&update, STATUS).is_hidden());
        assert_eq!(node(&update, WINDOW).label(), Some("nikita · yokoso lock"));
    }

    #[test]
    fn an_empty_field_hides_the_status_line() {
        let update = tree(&Snap {
            user: String::new(),
            typed: 0,
            checking: true,
            status: None,
        });
        let field = node(&update, FIELD);
        assert_eq!(field.value(), Some(""));
        assert!(field.is_busy());
        assert!(node(&update, STATUS).is_hidden());
        assert_eq!(node(&update, WINDOW).label(), Some("yokoso lock"));
    }
}
