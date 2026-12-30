//! Workspace ownership policy, independent of DRM and rendering.
//! The four existing public workspace IDs remain stable. Outputs are supplied
//! in backend preference order; the policy does not own a hardware registry.
use std::collections::BTreeSet;

pub(crate) const WORKSPACE_COUNT: usize = 4;

/// A workspace belongs to one output; each output can show at most one
/// workspace. When no output exists, all workspaces are retained but hidden.
/// This is a planning model: applying it to live window/render ownership is
/// deliberately a separate operation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Affinity<O> {
    owner: [Option<O>; WORKSPACE_COUNT],
    visible: Vec<(O, usize)>,
}

impl<O: Clone + Eq> Affinity<O> {
    pub(crate) fn new() -> Self {
        Self {
            owner: std::array::from_fn(|_| None),
            visible: Vec::new(),
        }
    }

    pub(crate) fn owner(&self, workspace: usize) -> Option<&O> {
        self.owner.get(workspace)?.as_ref()
    }

    pub(crate) fn visible(&self, output: &O) -> Option<usize> {
        self.visible
            .iter()
            .find(|(o, _)| o == output)
            .map(|(_, w)| *w)
    }

    /// Preserve surviving visible workspaces and ownership. Orphaned
    /// workspaces migrate to the first surviving output. Newly connected
    /// outputs take an otherwise hidden workspace (lowest ID first).
    /// With more outputs than workspace IDs, extra outputs show no workspace.
    pub(crate) fn reconcile(&mut self, outputs: &[O]) {
        self.visible.retain(|(o, _)| outputs.contains(o));
        let fallback = outputs.first().cloned();
        for owner in &mut self.owner {
            if !owner.as_ref().is_some_and(|o| outputs.contains(o)) {
                *owner = fallback.clone();
            }
        }
        let mut used: BTreeSet<_> = self.visible.iter().map(|(_, w)| *w).collect();
        for output in outputs {
            if self.visible(output).is_some() {
                continue;
            }
            // Prefer a hidden workspace already owned by this output.
            let workspace = (0..WORKSPACE_COUNT)
                .find(|w| !used.contains(w) && self.owner(*w) == Some(output))
                .or_else(|| (0..WORKSPACE_COUNT).find(|w| !used.contains(w)));
            if let Some(w) = workspace {
                self.owner[w] = Some(output.clone());
                self.visible.push((output.clone(), w));
                used.insert(w);
            }
        }
    }

    /// Show a workspace on its owner without duplicating it across monitors.
    /// The caller chooses the output by ownership, not pointer location.
    pub(crate) fn activate(&mut self, workspace: usize) -> Option<&O> {
        let output = self.owner(workspace)?.clone();
        if let Some((_, active)) = self.visible.iter_mut().find(|(o, _)| *o == output) {
            *active = workspace;
        } else {
            self.visible.push((output, workspace));
        }
        self.owner(workspace)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn single_output_keeps_existing_four_workspace_contract() {
        let mut a = Affinity::new();
        a.reconcile(&["A"]);
        assert_eq!(a.visible(&"A"), Some(0));
        for w in 0..4 {
            assert_eq!(a.owner(w), Some(&"A"));
        }
        assert_eq!(a.activate(3), Some(&"A"));
        assert_eq!(a.visible(&"A"), Some(3));
        assert_eq!(a.activate(4), None);
    }
    #[test]
    fn new_monitor_takes_hidden_workspace_without_disturbing_visible_one() {
        let mut a = Affinity::new();
        a.reconcile(&["A"]);
        a.activate(2);
        a.reconcile(&["A", "B"]);
        assert_eq!(a.visible(&"A"), Some(2));
        assert_eq!(a.visible(&"B"), Some(0));
        assert_eq!(a.owner(0), Some(&"B"));
        assert_eq!(a.activate(1), Some(&"A"));
        assert_eq!(a.visible(&"B"), Some(0));
    }
    #[test]
    fn removal_migrates_ownership_without_stealing_surviving_focus() {
        let mut a = Affinity::new();
        a.reconcile(&["A", "B", "C"]);
        assert_eq!(a.visible(&"B"), Some(1));
        a.reconcile(&["B", "C"]);
        assert_eq!(a.owner(0), Some(&"B"));
        assert_eq!(a.owner(3), Some(&"B"));
        assert_eq!(a.visible(&"B"), Some(1));
        assert_eq!(a.visible(&"C"), Some(2));
        assert_eq!(a.visible(&"A"), None);
        assert_eq!(a.activate(0), Some(&"B"));
    }
    #[test]
    fn disconnect_all_and_reconnect_never_loses_workspace_ids() {
        let mut a = Affinity::new();
        a.reconcile(&[1, 2]);
        a.reconcile(&[]);
        assert!(a.visible.is_empty());
        assert!((0..4).all(|w| a.owner(w).is_none()));
        a.reconcile(&[3]);
        assert_eq!(a.visible(&3), Some(0));
        assert!((0..4).all(|w| a.owner(w) == Some(&3)));
    }
    #[test]
    fn more_outputs_than_workspaces_and_duplicates_do_not_duplicate_visibility() {
        let mut a = Affinity::new();
        a.reconcile(&[1, 1, 2, 3, 4, 5]);
        assert_eq!(a.visible.len(), 4);
        assert_eq!(a.visible(&5), None);
        let unique: BTreeSet<_> = a.visible.iter().map(|(_, w)| *w).collect();
        assert_eq!(unique.len(), 4);
    }
}
