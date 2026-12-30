//! Bounded, deterministic matching of independent connector routes.
//! Candidates are compatibility hints, never kernel resource reservations.
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Candidate {
    pub(crate) connector: u32,
    pub(crate) encoder: u32,
    pub(crate) crtc: u32,
    pub(crate) plane: u32,
}
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Plan {
    pub(crate) routes: Vec<Candidate>,
    pub(crate) exhaustive: bool,
}

const MAX_CONNECTORS: usize = 32;
const MAX_CANDIDATES: usize = 4096;
const MAX_STEPS: usize = 100_000;

pub(crate) fn assign(candidates: &[Candidate]) -> Option<Plan> {
    if candidates.len() > MAX_CANDIDATES {
        return None;
    }
    let mut grouped: BTreeMap<u32, BTreeSet<Candidate>> = BTreeMap::new();
    for &c in candidates {
        grouped.entry(c.connector).or_default().insert(c);
    }
    if grouped.len() > MAX_CONNECTORS {
        return None;
    }
    let mut groups: Vec<_> = grouped.into_values().collect();
    // Most constrained connectors first; deterministic tie order.
    groups.sort_by_key(|g| (g.len(), g.first().map(|c| c.connector)));
    let mut search = Search {
        groups: &groups,
        best: vec![],
        chosen: vec![],
        encoders: BTreeSet::new(),
        crtcs: BTreeSet::new(),
        planes: BTreeSet::new(),
        remaining: MAX_STEPS,
        exhausted: false,
    };
    search.visit(0);
    search.best.sort_by_key(|c| c.connector);
    Some(Plan {
        routes: search.best,
        exhaustive: !search.exhausted,
    })
}

struct Search<'a> {
    groups: &'a [BTreeSet<Candidate>],
    best: Vec<Candidate>,
    chosen: Vec<Candidate>,
    encoders: BTreeSet<u32>,
    crtcs: BTreeSet<u32>,
    planes: BTreeSet<u32>,
    remaining: usize,
    exhausted: bool,
}
impl Search<'_> {
    fn visit(&mut self, index: usize) {
        if self.chosen.len() > self.best.len() {
            self.best.clone_from(&self.chosen);
        }
        if self.chosen.len() + self.groups.len() - index <= self.best.len() {
            return;
        }
        if self.remaining == 0 {
            self.exhausted = true;
            return;
        }
        self.remaining -= 1;
        // Copy the external slice reference so recursive visits do not
        // borrow the search's mutable state through its candidate list.
        let groups = self.groups;
        for &c in &groups[index] {
            if self.exhausted || self.best.len() == groups.len() {
                return;
            }
            if self.encoders.contains(&c.encoder)
                || self.crtcs.contains(&c.crtc)
                || self.planes.contains(&c.plane)
            {
                continue;
            }
            self.encoders.insert(c.encoder);
            self.crtcs.insert(c.crtc);
            self.planes.insert(c.plane);
            self.chosen.push(c);
            self.visit(index + 1);
            self.chosen.pop();
            self.encoders.remove(&c.encoder);
            self.crtcs.remove(&c.crtc);
            self.planes.remove(&c.plane);
        }
        if !self.exhausted {
            self.visit(index + 1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn c(connector: u32, encoder: u32, crtc: u32, plane: u32) -> Candidate {
        Candidate {
            connector,
            encoder,
            crtc,
            plane,
        }
    }
    #[test]
    fn finds_assignment_that_first_fit_misses() {
        let candidates = [c(1, 11, 21, 31), c(1, 11, 22, 32), c(2, 12, 21, 31)];
        let p = assign(&candidates).unwrap();
        assert!(p.exhaustive);
        assert_eq!(p.routes, [c(1, 11, 22, 32), c(2, 12, 21, 31)]);
    }
    #[test]
    fn independent_routes_never_share_encoder_crtc_or_plane() {
        for competing in [c(2, 11, 22, 32), c(2, 12, 21, 32), c(2, 12, 22, 31)] {
            let p = assign(&[c(1, 11, 21, 31), competing]).unwrap();
            assert!(p.exhaustive);
            assert_eq!(p.routes.len(), 1);
        }
    }
    #[test]
    fn input_order_and_duplicate_candidates_do_not_change_plan() {
        let a = [c(1, 11, 21, 31), c(1, 11, 22, 32), c(2, 12, 21, 31)];
        let b = [a[2], a[1], a[0], a[0]];
        assert_eq!(assign(&a), assign(&b));
    }
    #[test]
    fn bounded_search_returns_only_conflict_free_partial_plan() {
        let candidates: Vec<_> = (1..=20)
            .flat_map(|connector| {
                (1..=10).map(move |resource| {
                    c(connector, 100 + resource, 200 + resource, 300 + resource)
                })
            })
            .collect();
        let p = assign(&candidates).unwrap();
        assert!(!p.exhaustive);
        assert_eq!(p.routes.len(), 10);
        assert_eq!(
            p.routes
                .iter()
                .map(|c| c.encoder)
                .collect::<BTreeSet<_>>()
                .len(),
            10
        );
        assert_eq!(
            p.routes
                .iter()
                .map(|c| c.crtc)
                .collect::<BTreeSet<_>>()
                .len(),
            10
        );
        assert_eq!(
            p.routes
                .iter()
                .map(|c| c.plane)
                .collect::<BTreeSet<_>>()
                .len(),
            10
        );
    }
    #[test]
    fn empty_and_oversized_inputs_are_explicit() {
        assert_eq!(
            assign(&[]),
            Some(Plan {
                routes: vec![],
                exhaustive: true
            })
        );
        assert!(assign(&vec![c(1, 2, 3, 4); MAX_CANDIDATES + 1]).is_none());
        let many: Vec<_> = (0..33).map(|id| c(id, 100, 200, 300)).collect();
        assert!(assign(&many).is_none());
    }
}
