//! Native event wait policy. The kernel's verified page flip, not a timer,
//! authorizes the next buffer. The budget controls polling latency only.
use std::time::Duration;

pub(crate) const FLIP_TIMEOUT: Duration = Duration::from_secs(1);
const IDLE_POLL: Duration = Duration::from_millis(8);
const MIN_PENDING_POLL: Duration = Duration::from_millis(1);

#[derive(Clone, Copy, Debug)]
pub(crate) struct RefreshPacing {
    pending_poll: Duration,
}

impl RefreshPacing {
    /// Refresh is in millihertz (Wayland mode convention). Poll at most
    /// a quarter of a refresh interval, within bounded latency limits.
    /// Invalid rates use a conservative 60 Hz fallback.
    pub(crate) fn new(refresh_mhz: i32) -> Self {
        let rate = if refresh_mhz > 0 {
            refresh_mhz as u64
        } else {
            60_000
        };
        let period_ns = (1_000_000_000_000u64 / rate).max(1);
        let pending_poll = Duration::from_nanos(period_ns / 4).clamp(MIN_PENDING_POLL, IDLE_POLL);
        Self { pending_poll }
    }

    /// Known render work should not wait for an arbitrary poll interval.
    /// Pending work is bounded by the remaining flip timeout; idle polling
    /// remains bounded until Wayland and DRM have readiness-driven sources.
    pub(crate) fn wait_budget(self, ready: bool, pending_age: Option<Duration>) -> Duration {
        if let Some(age) = pending_age {
            return self.pending_poll.min(FLIP_TIMEOUT.saturating_sub(age));
        }
        if ready {
            Duration::ZERO
        } else {
            IDLE_POLL
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mixed_refresh_rates_have_independent_poll_budgets() {
        let slow = RefreshPacing::new(60_000);
        let fast = RefreshPacing::new(144_000);
        assert_eq!(
            slow.wait_budget(false, Some(Duration::ZERO)),
            Duration::from_nanos(4_166_666)
        );
        assert_eq!(
            fast.wait_budget(false, Some(Duration::ZERO)),
            Duration::from_nanos(1_736_111)
        );
        assert_eq!(slow.wait_budget(false, None), fast.wait_budget(false, None));
    }
    #[test]
    fn dirty_unblocked_output_is_immediate_but_pending_work_still_waits() {
        let p = RefreshPacing::new(60_000);
        assert_eq!(p.wait_budget(true, None), Duration::ZERO);
        assert_eq!(p.wait_budget(false, None), IDLE_POLL);
        assert_eq!(p.wait_budget(true, Some(Duration::ZERO)), p.pending_poll);
    }
    #[test]
    fn pending_wait_never_exceeds_remaining_timeout() {
        let p = RefreshPacing::new(60_000);
        assert_eq!(
            p.wait_budget(false, Some(FLIP_TIMEOUT - Duration::from_micros(200))),
            Duration::from_micros(200)
        );
        assert_eq!(p.wait_budget(false, Some(FLIP_TIMEOUT)), Duration::ZERO);
        assert_eq!(
            p.wait_budget(false, Some(FLIP_TIMEOUT + Duration::from_secs(1))),
            Duration::ZERO
        );
    }
    #[test]
    fn invalid_or_extreme_refresh_rates_are_bounded() {
        assert_eq!(
            RefreshPacing::new(0).pending_poll,
            RefreshPacing::new(60_000).pending_poll
        );
        assert_eq!(
            RefreshPacing::new(-1).pending_poll,
            RefreshPacing::new(60_000).pending_poll
        );
        assert_eq!(RefreshPacing::new(1).pending_poll, IDLE_POLL);
        assert_eq!(RefreshPacing::new(i32::MAX).pending_poll, MIN_PENDING_POLL);
    }
}
