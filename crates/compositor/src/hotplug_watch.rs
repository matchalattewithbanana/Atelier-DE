//! Device notifications are hints to re-read kernel topology, not new DRM
//! ownership. Removal/re-addition of the selected dev_t is irreversible for
//! this descriptor's generation.
use std::cell::Cell;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Notice {
    Changed,
    Added,
    Removed,
}

pub(crate) struct HotplugWatch {
    device: u64,
    changed: Cell<bool>,
    lost: Cell<bool>,
}

impl HotplugWatch {
    pub(crate) fn new(device: u64) -> Self {
        Self {
            device,
            changed: Cell::new(false),
            lost: Cell::new(false),
        }
    }

    pub(crate) fn observe(&self, device: u64, notice: Notice) {
        if device != self.device {
            return;
        }
        match notice {
            Notice::Changed => self.changed.set(true),
            Notice::Added | Notice::Removed => self.lost.set(true),
        }
    }

    pub(crate) fn take_change(&self) -> bool {
        self.changed.replace(false)
    }
    pub(crate) fn lost(&self) -> bool {
        self.lost.get()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn selected_device_changes_coalesce_until_revalidation() {
        let w = HotplugWatch::new(42);
        w.observe(42, Notice::Changed);
        w.observe(42, Notice::Changed);
        assert!(w.take_change());
        assert!(!w.take_change());
        assert!(!w.lost());
        w.observe(42, Notice::Changed);
        assert!(w.take_change());
    }
    #[test]
    fn foreign_device_events_do_not_invalidate_selected_device() {
        let w = HotplugWatch::new(42);
        for notice in [Notice::Added, Notice::Removed, Notice::Changed] {
            w.observe(43, notice);
        }
        assert!(!w.take_change());
        assert!(!w.lost());
    }
    #[test]
    fn removal_and_reappearance_never_rehabilitate_old_descriptor() {
        let w = HotplugWatch::new(42);
        w.observe(42, Notice::Removed);
        w.observe(42, Notice::Added);
        w.observe(42, Notice::Changed);
        assert!(w.take_change());
        assert!(w.lost());
        assert!(w.lost());
    }
    #[test]
    fn unexpected_add_for_selected_device_is_also_terminal() {
        let w = HotplugWatch::new(42);
        w.observe(42, Notice::Added);
        assert!(w.lost());
    }
}
