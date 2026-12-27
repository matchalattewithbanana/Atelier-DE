//! Route one read of a shared DRM descriptor by CRTC. A batch is ephemeral:
//! an event received without an outstanding submission is never saved for a
//! later submission. drm 0.14.1 exposes no atomic submission cookie.
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FlipError {
    Unsolicited,
    Duplicate,
}

/// Counts are capped at two: any excess over one is already an error.
/// Kernel reads are bounded by the DRM library's event buffer.
#[derive(Default)]
pub(crate) struct FlipBatch {
    counts: BTreeMap<u32, u8>,
}

impl FlipBatch {
    pub(crate) fn record(&mut self, crtc: u32) {
        let count = self.counts.entry(crtc).or_default();
        *count = (*count + 1).min(2);
    }

    /// Consume only this CRTC's events; other outputs remain available to
    /// their own caller. At most one submission may be pending on a route.
    pub(crate) fn take_completion(&mut self, crtc: u32, pending: bool) -> Result<bool, FlipError> {
        match (self.counts.remove(&crtc).unwrap_or(0), pending) {
            (0, _) => Ok(false),
            (1, true) => Ok(true),
            (1, false) => Err(FlipError::Unsolicited),
            _ => Err(FlipError::Duplicate),
        }
    }

    pub(crate) fn unmatched_routes(&self) -> usize {
        self.counts.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mixed_crtc_events_remain_available_until_routed() {
        let mut batch = FlipBatch::default();
        batch.record(20);
        batch.record(10);
        assert_eq!(batch.take_completion(10, true), Ok(true));
        assert_eq!(batch.unmatched_routes(), 1);
        assert_eq!(batch.take_completion(20, true), Ok(true));
        assert_eq!(batch.unmatched_routes(), 0);
        assert_eq!(batch.take_completion(20, true), Ok(false));
    }
    #[test]
    fn idle_completion_is_not_reused_by_later_submission() {
        let mut batch = FlipBatch::default();
        batch.record(10);
        assert_eq!(
            batch.take_completion(10, false),
            Err(FlipError::Unsolicited)
        );
        assert_eq!(batch.take_completion(10, true), Ok(false));
    }
    #[test]
    fn duplicate_completion_fails_without_affecting_other_route() {
        let mut batch = FlipBatch::default();
        batch.record(10);
        batch.record(10);
        batch.record(20);
        assert_eq!(batch.take_completion(10, true), Err(FlipError::Duplicate));
        assert_eq!(batch.take_completion(20, true), Ok(true));
    }
    #[test]
    fn missing_or_foreign_completion_cannot_release_pending_slot() {
        let mut batch = FlipBatch::default();
        batch.record(20);
        assert_eq!(batch.take_completion(10, true), Ok(false));
        assert_eq!(batch.unmatched_routes(), 1);
        let mut next = FlipBatch::default();
        assert_eq!(next.take_completion(20, true), Ok(false));
    }
    #[test]
    fn duplicate_count_is_bounded() {
        let mut batch = FlipBatch::default();
        for _ in 0..1000 {
            batch.record(10);
        }
        assert_eq!(batch.take_completion(10, false), Err(FlipError::Duplicate));
    }
}
