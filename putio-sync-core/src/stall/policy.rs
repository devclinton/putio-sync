//! What to do about a stalled transfer (feature 074).
//!
//! [`decide`] is a pure function: the daemon runs it on every fresh check, and the
//! Settings preview runs it on unsaved settings, so both always agree.

use super::StallRow;
use crate::config::{ArrStalled, StalledAction, TransfersConfig};
/// The future type [`StalledOwner`] returns
pub use futures_util::future::BoxFuture;
use putio_sync_client::{Capabilities, Feature, RemoteId};
use std::time::{Duration, SystemTime};

/// The stalled-transfer policy, built from `[transfers]`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StallPolicy {
    /// Time without new bytes after which the action runs; `None` turns the policy off
    pub give_up_after: Option<Duration>,
    /// The action for transfers no arr item owns
    pub action: StalledAction,
    /// Re-adds per torrent before re-add falls back to notify
    pub max_readds: u32,
}

impl From<&TransfersConfig> for StallPolicy {
    fn from(config: &TransfersConfig) -> Self {
        Self {
            give_up_after: (config.give_up_after_days > 0)
                .then(|| Duration::from_secs(u64::from(config.give_up_after_days) * 86_400)),
            action: config.stalled_action,
            max_readds: config.max_readds,
        }
    }
}

/// The arr category whose item a transfer belongs to
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Owner {
    /// The category Radarr or Sonarr sent
    pub category: String,
}

/// Who owns a transfer, and how to hand it back. Implemented by the arr service; the
/// daemon runs without one when the arr bridge is off.
pub trait StalledOwner: Send + Sync {
    /// The owner of transfer `id`, or `None` when no arr item has it
    fn owner<'a>(&'a self, id: &'a RemoteId) -> BoxFuture<'a, Option<Owner>>;

    /// Fail the item that owns transfer `id` with `message` (so the arr blocklists the
    /// release and searches again) and cancel the transfer
    fn give_up<'a>(
        &'a self,
        id: &'a RemoteId,
        message: &'a str,
    ) -> BoxFuture<'a, Result<(), String>>;
}

/// The action planned for a stalled transfer, once the owner and the provider are known
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// Fail the arr item and cancel the transfer
    HandBackToArr,
    /// Cancel and add again from the magnet
    Readd,
    /// Cancel the transfer
    Cancel,
    /// Only notify
    Notify,
}

impl Action {
    /// The name the API and the Settings preview use
    pub fn as_str(self) -> &'static str {
        match self {
            Action::HandBackToArr => "hand_back",
            Action::Readd => "readd",
            Action::Cancel => "cancel",
            Action::Notify => "notify",
        }
    }

    /// The done-action name stored in `transfer_stalls.action`, sent in
    /// `transfer.given_up` and used as the metric label
    pub fn done(self) -> &'static str {
        match self {
            Action::HandBackToArr => "arr_failed",
            Action::Readd => "readded",
            Action::Cancel => "cancelled",
            Action::Notify => "notified",
        }
    }
}

/// Why the planned action is not the configured one
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fallback {
    /// The provider can't re-add
    ProviderCannot,
    /// The transfer has no magnet to add again from
    NoMagnet,
    /// The torrent was already re-added `max_readds` times
    MaxReadds,
}

impl Fallback {
    /// The name the API uses
    pub fn as_str(self) -> &'static str {
        match self {
            Fallback::ProviderCannot => "provider_cannot",
            Fallback::NoMagnet => "no_magnet",
            Fallback::MaxReadds => "max_readds",
        }
    }
}

/// An action and, when it replaced the configured one, why
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Plan {
    /// What runs
    pub action: Action,
    /// Set when `action` is a fallback
    pub fallback: Option<Fallback>,
}

/// What the policy says about one transfer
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decision {
    /// Not stalled
    NotStalled,
    /// Stalled, but the policy is off (`give_up_after_days = 0`)
    Off,
    /// Stalled, and the user chose to keep waiting
    Exempt,
    /// Stalled; `plan` runs at `at`
    Wait {
        /// What will run
        plan: Plan,
        /// When
        at: SystemTime,
    },
    /// Stalled past the give-up time: run `plan` now
    Act(Plan),
    /// An action already ran for this stall
    Done {
        /// The stored action (`readded`, `failed:readd`, ...)
        action: String,
        /// When it ran
        at: SystemTime,
    },
}

/// Decide what happens to the transfer `row` describes.
///
/// The give-up time counts from when bytes last moved, not from when the stall threshold
/// was crossed: stalled 3 d with a 7-day give-up acts in 4 d. `arr_stalled` is the owner's
/// category setting; it is ignored when `owner` is `None`.
pub fn decide(
    row: &StallRow,
    policy: &StallPolicy,
    owner: Option<&Owner>,
    arr_stalled: ArrStalled,
    caps: &Capabilities,
    now: SystemTime,
) -> Decision {
    if !row.stalled {
        return Decision::NotStalled;
    }
    if let Some(action) = &row.action {
        return Decision::Done {
            action: action.clone(),
            at: super::from_unix_secs(row.acted_at.unwrap_or(row.changed_at)),
        };
    }
    if row.keep_waiting {
        return Decision::Exempt;
    }
    let Some(give_up_after) = policy.give_up_after else {
        return Decision::Off;
    };
    let plan = plan(row, policy, owner, arr_stalled, caps);
    let at = super::from_unix_secs(row.changed_at) + give_up_after;
    if now >= at {
        Decision::Act(plan)
    } else {
        Decision::Wait { plan, at }
    }
}

fn plan(
    row: &StallRow,
    policy: &StallPolicy,
    owner: Option<&Owner>,
    arr_stalled: ArrStalled,
    caps: &Capabilities,
) -> Plan {
    let notify = |fallback| Plan {
        action: Action::Notify,
        fallback: Some(fallback),
    };
    let action = match (owner, arr_stalled, policy.action) {
        (Some(_), ArrStalled::HandBack, _) => Action::HandBackToArr,
        (Some(_), ArrStalled::Notify, _) => Action::Notify,
        (None, _, StalledAction::Notify) => Action::Notify,
        (None, _, StalledAction::Cancel) => Action::Cancel,
        (None, _, StalledAction::Readd) => {
            if !caps.has(Feature::Readd) {
                return notify(Fallback::ProviderCannot);
            }
            if row.hash.is_none() {
                return notify(Fallback::NoMagnet);
            }
            if row.readds >= policy.max_readds {
                return notify(Fallback::MaxReadds);
            }
            Action::Readd
        }
    };
    Plan {
        action,
        fallback: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: u64 = 86_400;
    const NOW: i64 = 1_800_000_000;

    fn now() -> SystemTime {
        super::super::from_unix_secs(NOW)
    }

    /// A transfer stalled since `days` ago, with a magnet
    fn row(days: u64) -> StallRow {
        StallRow {
            transfer_id: RemoteId::from(7),
            hash: Some("ab".repeat(20)),
            downloaded: 10,
            changed_at: NOW - (days * DAY) as i64,
            stalled: true,
            reason: Some("no_peers".into()),
            readds: 0,
            keep_waiting: false,
            action: None,
            acted_at: None,
        }
    }

    fn policy(action: StalledAction) -> StallPolicy {
        StallPolicy {
            give_up_after: Some(Duration::from_secs(7 * DAY)),
            action,
            max_readds: 1,
        }
    }

    fn caps(readd: bool) -> Capabilities {
        Capabilities {
            readd,
            ..Capabilities::default()
        }
    }

    fn decide_plain(row: &StallRow, policy: &StallPolicy) -> Decision {
        decide(row, policy, None, ArrStalled::HandBack, &caps(true), now())
    }

    fn act(action: Action, fallback: Option<Fallback>) -> Decision {
        Decision::Act(Plan { action, fallback })
    }

    #[test]
    fn policy_from_config() {
        let config = TransfersConfig::default();
        let p = StallPolicy::from(&config);
        assert_eq!(p.give_up_after, Some(Duration::from_secs(7 * DAY)));
        assert_eq!(p.action, StalledAction::Notify);
        assert_eq!(p.max_readds, 1);
        let off = TransfersConfig {
            give_up_after_days: 0,
            ..TransfersConfig::default()
        };
        assert_eq!(StallPolicy::from(&off).give_up_after, None);
    }

    #[test]
    fn not_stalled() {
        let r = StallRow {
            stalled: false,
            ..row(9)
        };
        assert_eq!(
            decide_plain(&r, &policy(StalledAction::Cancel)),
            Decision::NotStalled
        );
    }

    #[test]
    fn policy_off_is_detection_only() {
        let p = StallPolicy {
            give_up_after: None,
            ..policy(StalledAction::Cancel)
        };
        assert_eq!(decide_plain(&row(30), &p), Decision::Off);
    }

    #[test]
    fn keep_waiting_is_exempt() {
        let r = StallRow {
            keep_waiting: true,
            ..row(30)
        };
        assert_eq!(
            decide_plain(&r, &policy(StalledAction::Cancel)),
            Decision::Exempt
        );
    }

    #[test]
    fn before_give_up_waits_until_changed_at_plus_give_up() {
        let d = decide_plain(&row(3), &policy(StalledAction::Readd));
        assert_eq!(
            d,
            Decision::Wait {
                plan: Plan {
                    action: Action::Readd,
                    fallback: None
                },
                at: now() + Duration::from_secs(4 * DAY),
            }
        );
    }

    #[test]
    fn at_or_after_give_up_acts() {
        assert_eq!(
            decide_plain(&row(7), &policy(StalledAction::Cancel)),
            act(Action::Cancel, None)
        );
        assert_eq!(
            decide_plain(&row(26), &policy(StalledAction::Notify)),
            act(Action::Notify, None)
        );
    }

    #[test]
    fn already_acted_is_done() {
        let r = StallRow {
            action: Some("readded".into()),
            acted_at: Some(NOW - 60),
            ..row(9)
        };
        assert_eq!(
            decide_plain(&r, &policy(StalledAction::Readd)),
            Decision::Done {
                action: "readded".into(),
                at: now() - Duration::from_secs(60),
            }
        );
    }

    #[test]
    fn arr_owner_follows_its_category() {
        let owner = Owner {
            category: "tv".into(),
        };
        let p = policy(StalledAction::Cancel);
        let d = |s| decide(&row(8), &p, Some(&owner), s, &caps(true), now());
        assert_eq!(d(ArrStalled::HandBack), act(Action::HandBackToArr, None));
        assert_eq!(d(ArrStalled::Notify), act(Action::Notify, None));
    }

    #[test]
    fn readd_without_the_feature_falls_back() {
        let d = decide(
            &row(8),
            &policy(StalledAction::Readd),
            None,
            ArrStalled::HandBack,
            &caps(false),
            now(),
        );
        assert_eq!(d, act(Action::Notify, Some(Fallback::ProviderCannot)));
    }

    #[test]
    fn readd_without_a_magnet_falls_back() {
        let r = StallRow {
            hash: None,
            ..row(8)
        };
        assert_eq!(
            decide_plain(&r, &policy(StalledAction::Readd)),
            act(Action::Notify, Some(Fallback::NoMagnet))
        );
    }

    #[test]
    fn readd_past_max_readds_falls_back() {
        let r = StallRow {
            readds: 1,
            ..row(8)
        };
        assert_eq!(
            decide_plain(&r, &policy(StalledAction::Readd)),
            act(Action::Notify, Some(Fallback::MaxReadds))
        );
        let none = StallPolicy {
            max_readds: 0,
            ..policy(StalledAction::Readd)
        };
        assert_eq!(
            decide_plain(&row(8), &none),
            act(Action::Notify, Some(Fallback::MaxReadds))
        );
    }

    #[test]
    fn names() {
        assert_eq!(Action::HandBackToArr.done(), "arr_failed");
        assert_eq!(Action::Readd.as_str(), "readd");
        assert_eq!(Fallback::NoMagnet.as_str(), "no_magnet");
    }
}
