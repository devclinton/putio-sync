//! Transfer metrics: stalled transfers (feature 007) and what the stalled-transfer policy
//! did about them (feature 074). The `action` label is one of [`GIVEN_UP_ACTIONS`].

use crate::{global, Telemetry};

/// The `action` label of `putio_sync_transfers_given_up_total`. `failed` counts an action
/// the provider or the arr refused.
pub const GIVEN_UP_ACTIONS: [&str; 5] =
    ["arr_failed", "readded", "cancelled", "notified", "failed"];

pub(crate) fn zero_init(t: &Telemetry) {
    for action in GIVEN_UP_ACTIONS {
        t.transfers_given_up.with_label_values(&[action]);
    }
}

impl Telemetry {
    /// Count one stalled transfer the policy acted on. An unknown `action` counts as
    /// `failed`, so the label set stays bounded.
    pub fn transfer_given_up(&self, action: &str) {
        let action = GIVEN_UP_ACTIONS
            .iter()
            .find(|a| **a == action)
            .copied()
            .unwrap_or("failed");
        self.transfers_given_up.with_label_values(&[action]).inc();
    }

    /// Set the number of stalled Put.io transfers found by the last check.
    pub fn set_transfers_stalled(&self, n: usize) {
        self.transfers_stalled.set(n as i64);
    }
}

/// Set the stalled-transfer count on the global instance.
pub fn set_stalled(n: usize) {
    global().set_transfers_stalled(n);
}

/// Count one given-up transfer on the global instance.
pub fn given_up(action: &str) {
    global().transfer_given_up(action);
}

#[cfg(test)]
mod tests {
    use crate::Telemetry;

    #[test]
    fn given_up_counts_by_a_bounded_action() {
        let t = Telemetry::new();
        t.transfer_given_up("arr_failed");
        t.transfer_given_up("readded");
        t.transfer_given_up("bogus");
        let text = t.encode();
        assert!(text.contains("putio_sync_transfers_given_up_total{action=\"arr_failed\"} 1"));
        assert!(text.contains("putio_sync_transfers_given_up_total{action=\"readded\"} 1"));
        assert!(text.contains("putio_sync_transfers_given_up_total{action=\"failed\"} 1"));
        assert!(text.contains("putio_sync_transfers_given_up_total{action=\"notified\"} 0"));
        assert!(text.contains("putio_sync_transfers_given_up_total{action=\"cancelled\"} 0"));
        assert!(!text.contains("bogus"));
    }
}
