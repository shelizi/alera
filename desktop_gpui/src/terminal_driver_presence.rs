//! Mirror of the Host's phone-driven terminals (session id to device name).
//! While a phone drives a terminal the desktop shows a take-back banner and
//! sends no input to it, as Classic does.

use std::collections::{HashMap, HashSet};

#[derive(Debug, Default)]
pub struct TerminalDriverPresence {
    drivers: HashMap<String, String>,
    collapsed: HashSet<String>,
}

impl TerminalDriverPresence {
    /// The Host answers in order with its change events, so a full list
    /// always supersedes what earlier events reported.
    pub fn replace_all(&mut self, drivers: Vec<(String, String)>) {
        self.drivers = drivers.into_iter().collect();
        self.collapsed.retain(|id| self.drivers.contains_key(id));
    }

    pub fn set(&mut self, session_id: &str, mobile_device: Option<String>) {
        match mobile_device {
            Some(name) => {
                self.drivers.insert(session_id.to_owned(), name);
            }
            None => {
                self.drivers.remove(session_id);
                // The next claim deserves the full banner again.
                self.collapsed.remove(session_id);
            }
        }
    }

    /// Without a Host stream nothing can be taken back, so do not leave the
    /// terminal locked behind a banner whose button cannot work.
    pub fn clear(&mut self) {
        self.drivers.clear();
        self.collapsed.clear();
    }

    pub fn device(&self, session_id: &str) -> Option<&str> {
        self.drivers.get(session_id).map(String::as_str)
    }

    pub fn is_mobile_driven(&self, session_id: &str) -> bool {
        self.drivers.contains_key(session_id)
    }

    pub fn driven_count(&self) -> usize {
        self.drivers.len()
    }

    pub fn driven_sessions(&self) -> Vec<String> {
        self.drivers.keys().cloned().collect()
    }

    pub fn is_collapsed(&self, session_id: &str) -> bool {
        self.collapsed.contains(session_id)
    }

    pub fn set_collapsed(&mut self, session_id: &str, collapsed: bool) {
        if collapsed && self.is_mobile_driven(session_id) {
            self.collapsed.insert(session_id.to_owned());
        } else {
            self.collapsed.remove(session_id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn release_unlocks_and_the_next_claim_shows_the_full_banner() {
        let mut presence = TerminalDriverPresence::default();
        presence.set("a", Some("Pixel".into()));
        presence.set_collapsed("a", true);
        assert_eq!(presence.device("a"), Some("Pixel"));
        assert!(presence.is_collapsed("a"));
        presence.set("a", None);
        assert!(!presence.is_mobile_driven("a"));
        presence.set("a", Some("Pixel".into()));
        assert!(!presence.is_collapsed("a"));
    }

    #[test]
    fn a_full_list_drops_stale_claims() {
        let mut presence = TerminalDriverPresence::default();
        presence.set("old", Some("Pixel".into()));
        presence.set_collapsed("old", true);
        presence.replace_all(vec![("new".into(), "iPhone".into())]);
        assert_eq!(presence.driven_sessions(), ["new"]);
        assert!(!presence.is_collapsed("old"));
        presence.clear();
        assert_eq!(presence.driven_count(), 0);
    }
}
