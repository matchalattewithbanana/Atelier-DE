//! One scanout's presentation bookkeeping. Kernel route/plane validation and
//! framebuffer ownership remain with the native backend. Only verified flip
//! completions may release a retained slot or acknowledge a protected frame.
use crate::{
    client_damage::{ClientDamage, Snapshot},
    frame_metrics::{FrameMetrics, FrameTiming},
    frame_queue::{FrameQueue, InputDamage},
    refresh_pacing::{RefreshPacing, FLIP_TIMEOUT},
    scene::SceneElement,
    session_lock::ProtectedFrame,
};
use smithay::utils::{Physical, Rectangle};
use std::time::{Duration, Instant};

struct Pending {
    since: Instant,
    protected: Option<ProtectedFrame>,
}

pub(crate) struct PreparedDamage {
    pub(crate) region: Rectangle<i32, Physical>,
    cursor: Rectangle<i32, Physical>,
    snapshot: Option<Snapshot>,
    uncertain: bool,
    slot: usize,
}

pub(crate) struct OutputPresentation {
    queue: FrameQueue,
    history: ClientDamage,
    metrics: FrameMetrics,
    pending: Option<Pending>,
    bounds: Rectangle<i32, Physical>,
    pacing: RefreshPacing,
}

impl OutputPresentation {
    pub(crate) fn new(bounds: Rectangle<i32, Physical>, refresh_mhz: i32) -> Self {
        Self {
            queue: Default::default(),
            history: ClientDamage::new(),
            metrics: FrameMetrics::new("native"),
            pending: None,
            bounds,
            pacing: RefreshPacing::new(refresh_mhz),
        }
    }
    pub(crate) fn next(&self) -> Option<usize> {
        self.queue.next()
    }
    pub(crate) fn displayed(&self) -> Option<usize> {
        self.queue.displayed()
    }
    pub(crate) fn pending(&self) -> Option<usize> {
        self.queue.pending()
    }
    pub(crate) fn wait_budget(&self) -> Duration {
        self.pacing.wait_budget(
            self.next().is_some(),
            self.pending.as_ref().map(|p| p.since.elapsed()),
        )
    }
    pub(crate) fn timed_out(&self) -> bool {
        self.pending
            .as_ref()
            .is_some_and(|p| p.since.elapsed() >= FLIP_TIMEOUT)
    }
    pub(crate) fn invalidate(&mut self, change: InputDamage) {
        match change {
            InputDamage::None => {}
            InputDamage::Cursor => self.queue.invalidate_cursor(),
            InputDamage::Scene => self.queue.invalidate(),
        }
    }
    pub(crate) fn forget_history(&mut self) {
        self.queue.forget_damage_history();
        self.history.reset();
    }
    pub(crate) fn begin_frame(&self) -> FrameTiming {
        self.metrics.begin_frame()
    }
    pub(crate) fn report_due(&mut self) {
        self.metrics.report_due();
    }

    /// Missing bounds (custom cursor or protected scene) cannot establish a
    /// retained damage baseline. Repaint the complete physical target.
    pub(crate) fn prepare_damage(
        &mut self,
        slot: usize,
        elements: &[SceneElement],
        cursor: Option<Rectangle<i32, Physical>>,
    ) -> PreparedDamage {
        assert_eq!(
            self.next(),
            Some(slot),
            "damage prepared for unavailable scanout slot"
        );
        let Some(cursor) = cursor else {
            self.forget_history();
            return PreparedDamage {
                region: self.bounds,
                cursor: self.bounds,
                snapshot: None,
                uncertain: true,
                slot,
            };
        };
        let fallback = self.queue.damage(slot, self.bounds, cursor);
        let snapshot = self.history.capture(elements, cursor);
        let region = self
            .history
            .damage(slot, self.bounds, fallback, snapshot.as_ref(), elements);
        PreparedDamage {
            region,
            cursor,
            snapshot,
            uncertain: false,
            slot,
        }
    }

    /// Called only after the kernel has successfully accepted the flip. Failed
    /// rendering or submission must not call this and cannot advance history.
    pub(crate) fn submitted(
        &mut self,
        damage: PreparedDamage,
        protected: Option<ProtectedFrame>,
        timing: FrameTiming,
    ) {
        assert_eq!(
            self.next(),
            Some(damage.slot),
            "submitted scanout slot was unavailable"
        );
        assert!(self.pending.is_none());
        self.queue.submitted(damage.slot, damage.cursor);
        if damage.uncertain {
            self.queue.forget_damage_history();
        }
        self.history.submitted(damage.slot, damage.snapshot);
        self.pending = Some(Pending {
            since: Instant::now(),
            protected,
        });
        self.metrics.submitted(timing);
    }

    /// Completion must be matched to this output and checked by the caller
    /// against its framebuffer and protection requirements before invocation.
    /// Unexpected or duplicate completion never acknowledges a protected frame.
    pub(crate) fn completed(&mut self) -> Option<Option<ProtectedFrame>> {
        self.queue.completed()?;
        let pending = self
            .pending
            .take()
            .expect("queue and presentation metadata advance together");
        self.metrics.flip_completed(Some(pending.since));
        Some(pending.protected)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session_lock::Lifecycle;
    fn bounds(w: i32, h: i32) -> Rectangle<i32, Physical> {
        Rectangle::from_size((w, h).into())
    }
    fn submit(output: &mut OutputPresentation, protected: Option<ProtectedFrame>) {
        let slot = output.next().unwrap();
        let timing = output.begin_frame();
        let damage = output.prepare_damage(slot, &[], None);
        output.submitted(damage, protected, timing);
    }
    #[test]
    fn two_outputs_keep_independent_pending_slots_and_protection() {
        let mut a = OutputPresentation::new(bounds(1920, 1080), 60_000);
        let mut b = OutputPresentation::new(bounds(1280, 720), 60_000);
        let mut lock = Lifecycle::<u32>::default();
        assert!(lock.begin(1));
        let token = lock.protected_frame().unwrap();
        submit(&mut a, Some(token));
        submit(&mut b, None);
        assert_eq!(a.pending(), Some(0));
        assert_eq!(b.pending(), Some(0));
        a.invalidate(InputDamage::Scene);
        assert_eq!(b.completed(), Some(None));
        assert_eq!(a.pending(), Some(0));
        assert_eq!(a.next(), None);
        assert_eq!(a.completed(), Some(Some(token)));
        assert_eq!(a.completed(), None);
        assert_eq!(a.next(), Some(1));
        assert_eq!(b.next(), None);
    }
    #[test]
    fn history_invalidation_and_abandoned_render_do_not_advance_other_output() {
        let mut a = OutputPresentation::new(bounds(100, 80), 60_000);
        let mut b = OutputPresentation::new(bounds(200, 150), 60_000);
        submit(&mut a, None);
        a.completed();
        submit(&mut b, None);
        b.completed();
        a.invalidate(InputDamage::Cursor);
        let slot = a.next().unwrap();
        let damage = a.prepare_damage(slot, &[], None);
        assert_eq!(damage.region, bounds(100, 80));
        drop(damage);
        assert_eq!(a.next(), Some(slot));
        assert_eq!(a.pending(), None);
        assert_eq!(b.next(), None);
        assert_eq!(b.displayed(), Some(0));
        a.forget_history();
        assert_eq!(b.displayed(), Some(0));
    }
}
