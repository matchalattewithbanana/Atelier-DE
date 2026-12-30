//! Read-only topology observations. A guard belongs to one immutable native
//! route generation. A changed or unreadable observation permanently retires
//! that generation; equal resource IDs later are not proof of continuity.
use std::collections::BTreeMap;

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Snapshot<M> {
    pub(crate) connectors: BTreeMap<u32, (u32, u64)>, // connection state, CRTC
    pub(crate) crtcs: BTreeMap<u32, (u64, Option<M>)>, // ACTIVE, mode
    pub(crate) planes: BTreeMap<u32, u64>,            // CRTC binding; not changing FB_ID
}
impl<M> Default for Snapshot<M> {
    fn default() -> Self {
        Self {
            connectors: BTreeMap::new(),
            crtcs: BTreeMap::new(),
            planes: BTreeMap::new(),
        }
    }
}

impl<M> Snapshot<M> {
    pub(crate) fn single_active(&self, crtc: u32) -> bool {
        self.crtcs
            .get(&crtc)
            .is_some_and(|(active, mode)| *active == 1 && mode.is_some())
            && self
                .crtcs
                .iter()
                .all(|(id, (active, _))| *id == crtc || *active == 0)
    }
}

pub(crate) struct TopologyGuard<M> {
    initial: Snapshot<M>,
    valid: bool,
}
impl<M: Eq> TopologyGuard<M> {
    pub(crate) fn new(initial: Snapshot<M>) -> Self {
        Self {
            initial,
            valid: true,
        }
    }
    /// Missing observation is uncertainty, not an empty topology.
    pub(crate) fn observe(&mut self, current: Option<&Snapshot<M>>) -> bool {
        self.valid &= current.is_some_and(|snapshot| snapshot == &self.initial);
        self.valid
    }
    pub(crate) fn valid(&self) -> bool {
        self.valid
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn initial() -> Snapshot<u32> {
        let mut s = Snapshot::default();
        s.connectors.insert(10, (1, 20));
        s.connectors.insert(11, (2, 0));
        s.crtcs.insert(20, (1, Some(60)));
        s.crtcs.insert(21, (0, None));
        s.planes.insert(30, 20);
        s.planes.insert(31, 0);
        s
    }
    #[test]
    fn stable_observation_is_independent_of_query_order() {
        let s = initial();
        let mut reversed = s.clone();
        reversed.connectors.clear();
        reversed.connectors.insert(11, (2, 0));
        reversed.connectors.insert(10, (1, 20));
        let mut guard = TopologyGuard::new(s);
        assert!(guard.observe(Some(&reversed)));
        assert!(guard.valid());
    }
    #[test]
    fn connector_removal_or_reconnection_invalidates_generation() {
        let s = initial();
        let mut changed = s.clone();
        changed.connectors.remove(&10);
        let mut guard = TopologyGuard::new(s.clone());
        assert!(!guard.observe(Some(&changed)));
        assert!(!guard.observe(Some(&s)));
        let mut guard = TopologyGuard::new(s.clone());
        changed = s.clone();
        changed.connectors.insert(11, (1, 0));
        assert!(!guard.observe(Some(&changed)));
    }
    #[test]
    fn mode_plane_or_crtc_changes_invalidate_generation() {
        let s = initial();
        for changed in [
            {
                let mut c = s.clone();
                c.crtcs.insert(20, (1, Some(144)));
                c
            },
            {
                let mut c = s.clone();
                c.planes.insert(30, 21);
                c
            },
            {
                let mut c = s.clone();
                c.crtcs.insert(21, (1, Some(60)));
                c
            },
        ] {
            let mut guard = TopologyGuard::new(s.clone());
            assert!(!guard.observe(Some(&changed)));
        }
    }
    #[test]
    fn failed_query_cannot_be_rehabilitated_by_a_later_equal_snapshot() {
        let s = initial();
        let mut guard = TopologyGuard::new(s.clone());
        assert!(!guard.observe(None));
        assert!(!guard.observe(Some(&s)));
        assert!(!guard.valid());
    }
    #[test]
    fn startup_requires_exactly_one_active_crtc_with_mode() {
        let mut s = initial();
        assert!(s.single_active(20));
        assert!(!s.single_active(21));
        s.crtcs.insert(21, (1, Some(144)));
        assert!(!s.single_active(20));
        s.crtcs.insert(21, (0, None));
        s.crtcs.insert(20, (1, None));
        assert!(!s.single_active(20));
    }
}
