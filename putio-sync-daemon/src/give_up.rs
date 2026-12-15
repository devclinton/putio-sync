//! The stalled-transfer policy step (feature 074).
//!
//! After every check on a fresh transfer list, [`apply_policy`] asks
//! [`stall::decide`](putio_sync_core::stall::decide) what to do about each stalled
//! transfer and runs the actions that are due: hand an arr grab back, re-add, cancel or
//! only notify. Each action is recorded on the stall's row, so it runs once per stall,
//! and is announced with one `transfer.given_up` event, one WARN line and the counter.
//!
//! Only the provider's transfer is touched. Nothing here reads or writes local files.

use std::collections::BTreeMap;
use std::time::SystemTime;

use chrono::{DateTime, Utc};
use putio_sync_client::{owner, ClientError, Provider, RemoteId, Transfer};
use putio_sync_core::config::{ArrStalled, Config, TransfersConfig};
use putio_sync_core::events::{self, Payload, TransferGivenUp};
use putio_sync_core::stall::{
    decide, Action, Decision, Plan, StallPolicy, StallReason, StallRow, StallTracker, StalledOwner,
};
use tracing::{debug, warn};

/// The settings the policy step follows, taken from the live config on every check
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GiveUpSettings {
    /// `[transfers] give_up_after_days`, `stalled_action` and `max_readds`
    pub policy: StallPolicy,
    /// `[arr.categories.<name>] stalled`, by category
    pub arr: BTreeMap<String, ArrStalled>,
}

impl Default for GiveUpSettings {
    fn default() -> Self {
        Self {
            policy: StallPolicy::from(&TransfersConfig::default()),
            arr: BTreeMap::new(),
        }
    }
}

impl GiveUpSettings {
    /// The policy settings in `config`
    pub fn from_config(config: &Config) -> Self {
        Self {
            policy: StallPolicy::from(&config.transfers),
            arr: config
                .arr
                .categories
                .iter()
                .map(|(name, category)| (name.clone(), category.stalled))
                .collect(),
        }
    }

    /// What a stalled transfer in arr category `category` gets; `hand_back` unless set
    pub fn arr_stalled(&self, category: &str) -> ArrStalled {
        self.arr.get(category).copied().unwrap_or_default()
    }
}

/// How one action ended
enum Outcome {
    /// It ran. `new` is the transfer a re-add made.
    Done { new: Option<Box<Transfer>> },
    /// The provider or the arr said no; trying again would not help
    Refused(String),
    /// The provider could not be reached; the next fresh check tries again
    Retry(String),
}

/// Run the actions due for the transfers `tracker` holds as stalled, as of `now`.
/// `transfers` is the fresh list the check just observed (for names). Returns how many
/// actions ran or were refused; a retry is not counted. Save the tracker afterwards.
pub async fn apply_policy(
    provider: &dyn Provider,
    tracker: &StallTracker,
    stalled_owner: Option<&dyn StalledOwner>,
    settings: &GiveUpSettings,
    transfers: &[Transfer],
    now: SystemTime,
) -> usize {
    if settings.policy.give_up_after.is_none() {
        return 0;
    }
    let mut acted = 0;
    for row in tracker.stalled_rows() {
        if row.action.is_some() || row.keep_waiting {
            continue;
        }
        let id = row.transfer_id.clone();
        let item_owner = match stalled_owner {
            Some(o) => o.owner(&id).await,
            None => None,
        };
        let arr_stalled = item_owner
            .as_ref()
            .map(|o| settings.arr_stalled(&o.category))
            .unwrap_or_default();
        let holder = match owner(provider, &id) {
            Ok(holder) => holder,
            Err(e) => {
                debug!(transfer_id = id.log(), error = %e, "Stalled transfer: no provider holds it");
                continue;
            }
        };
        let decision = decide(
            &row,
            &settings.policy,
            item_owner.as_ref(),
            arr_stalled,
            &holder.capabilities(),
            now,
        );
        let Decision::Act(plan) = decision else {
            continue;
        };
        let given_up = GivenUp::new(&row, transfers, holder.name(), now);
        // Named only when its item is the one failed
        let category = item_owner
            .filter(|_| plan.action == Action::HandBackToArr)
            .map(|o| o.category);
        let outcome = run(provider, stalled_owner, &row, plan, &given_up).await;
        match outcome {
            Outcome::Retry(error) => {
                debug!(
                    transfer_id = id.log(),
                    action = plan.action.as_str(),
                    error = %error,
                    "Stalled transfer: action will be tried again at the next check"
                );
                continue;
            }
            Outcome::Done { new } => {
                let done = plan.action.done();
                if let Some(new) = &new {
                    tracker.adopt_readd(&id, new, now);
                }
                let new_id = new.map(|t| t.id.clone());
                tracker.record_action(&id, done, now);
                warn!(
                    transfer_id = id.log(),
                    provider = given_up.provider,
                    name = %given_up.name,
                    reason = %given_up.reason,
                    stalled_for_secs = given_up.stalled_for_secs,
                    action = done,
                    new_transfer_id = new_id.as_ref().map(|n| n.to_string()),
                    arr_category = category.as_deref(),
                    fallback = plan.fallback.map(|f| f.as_str()),
                    "Stalled transfer given up"
                );
                putio_sync_telemetry::transfers::given_up(done);
                given_up.emit(done, new_id, category, None);
            }
            Outcome::Refused(error) => {
                let attempted = plan.action.done();
                tracker.record_action(&id, &format!("failed:{}", plan.action.as_str()), now);
                warn!(
                    transfer_id = id.log(),
                    provider = given_up.provider,
                    name = %given_up.name,
                    reason = %given_up.reason,
                    stalled_for_secs = given_up.stalled_for_secs,
                    action = attempted,
                    arr_category = category.as_deref(),
                    error = %error,
                    "Stalled transfer: action failed"
                );
                putio_sync_telemetry::transfers::given_up("failed");
                given_up.emit(attempted, None, category, Some(error));
            }
        }
        acted += 1;
    }
    acted
}

/// Run `plan` for `row`
async fn run(
    provider: &dyn Provider,
    stalled_owner: Option<&dyn StalledOwner>,
    row: &StallRow,
    plan: Plan,
    given_up: &GivenUp,
) -> Outcome {
    let id = &row.transfer_id;
    match plan.action {
        Action::Notify => Outcome::Done { new: None },
        Action::HandBackToArr => {
            let Some(o) = stalled_owner else {
                return Outcome::Refused("no arr service to hand the item back to".into());
            };
            let message = format!(
                "stalled ({}) for {}",
                given_up.reason,
                days(given_up.stalled_for_secs)
            );
            match o.give_up(id, &message).await {
                Ok(()) => Outcome::Done { new: None },
                Err(e) => Outcome::Refused(e),
            }
        }
        Action::Cancel => match provider.cancel_transfers(vec![id.clone()]).await {
            Ok(()) => Outcome::Done { new: None },
            Err(e) => client_failure(e, None),
        },
        Action::Readd => match provider.readd(id.clone()).await {
            Ok(readded) => Outcome::Done {
                new: Some(Box::new(readded.transfer)),
            },
            Err(e) => client_failure(e, row.hash.as_deref()),
        },
    }
}

/// A provider error as an [`Outcome`]. A refused re-add carries the magnet, so the user
/// can add it by hand.
fn client_failure(e: ClientError, hash: Option<&str>) -> Outcome {
    if e.is_transient() {
        return Outcome::Retry(e.to_string());
    }
    match hash {
        Some(hash) => Outcome::Refused(format!("{e}; magnet: magnet:?xt=urn:btih:{hash}")),
        None => Outcome::Refused(e.to_string()),
    }
}

/// `7 d`, or `5 h` under a day
fn days(secs: u64) -> String {
    if secs >= 86_400 {
        format!("{} d", secs / 86_400)
    } else {
        format!("{} h", secs / 3600)
    }
}

/// What the event and the log line say about one stalled transfer
struct GivenUp {
    transfer_id: RemoteId,
    provider: &'static str,
    name: String,
    reason: String,
    since: SystemTime,
    stalled_for_secs: u64,
}

impl GivenUp {
    fn new(
        row: &StallRow,
        transfers: &[Transfer],
        provider: &'static str,
        now: SystemTime,
    ) -> Self {
        let since = SystemTime::UNIX_EPOCH
            + std::time::Duration::from_secs(u64::try_from(row.changed_at).unwrap_or(0));
        Self {
            transfer_id: row.transfer_id.clone(),
            provider,
            name: transfers
                .iter()
                .find(|t| t.id == row.transfer_id)
                .map(|t| t.name.clone())
                .unwrap_or_else(|| row.transfer_id.to_string()),
            reason: row
                .reason
                .as_deref()
                .and_then(StallReason::from_code)
                .unwrap_or(StallReason::NoProgress)
                .label(),
            since,
            stalled_for_secs: now.duration_since(since).unwrap_or_default().as_secs(),
        }
    }

    fn emit(
        &self,
        action: &str,
        new_transfer_id: Option<RemoteId>,
        arr_category: Option<String>,
        error: Option<String>,
    ) {
        events::emit(Payload::TransferGivenUp(TransferGivenUp {
            transfer_id: self.transfer_id.clone(),
            provider: self.provider.to_string(),
            name: self.name.clone(),
            reason: self.reason.clone(),
            stalled_since: DateTime::<Utc>::from(self.since),
            stalled_for_secs: self.stalled_for_secs,
            action: action.to_string(),
            new_transfer_id,
            arr_category,
            error,
        }));
    }
}
