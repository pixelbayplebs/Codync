//! Where each request between this computer's bots stands, for the apps: a `delegation` event (`{id, from, to,
//! thread, status}`, rev-stamped, in the catch-up) whenever it moves, so a lead's thread lists the parts it handed
//! down and how each goes (docs/features/bot-collaboration.md#delegation-down-the-team).

use crate::hub::Hub;
use crate::store::{Store, now_ms};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

const KEY_PREFIX: &str = "delegation.";
/// How long an ended request stays listed.
const KEPT_MS: i64 = 7 * 24 * 60 * 60 * 1000;

/// How a request between bots goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Status {
    /// Sent, waiting for the recipient to start it.
    Requested,
    /// The recipient works on it.
    Working,
    /// The recipient handed parts of it down and waits for its team.
    Waiting,
    Answered,
    Failed,
}

impl Status {
    fn ended(self) -> bool {
        matches!(self, Self::Answered | Self::Failed)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Delegation {
    pub id: String,
    /// The sending bot.
    pub from: String,
    /// The bot asked.
    pub to: String,
    /// The sender's request thread that handed it down, if one did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread: Option<String>,
    pub status: Status,
    /// When it last moved.
    pub at: i64,
    pub rev: i64,
}

fn key(id: &str) -> String {
    format!("{KEY_PREFIX}{id}")
}

fn load(store: &Store, id: &str) -> Option<Delegation> {
    store.kv_get_json(&key(id))
}

/// Request `id`'s status as tracked now; none: no such request between this computer's bots.
pub fn status(store: &Store, id: &str) -> Option<Status> {
    load(store, id).map(|d| d.status)
}

fn event(delegation: &Delegation) -> Value {
    json!({"type": "delegation", "rev": delegation.rev, "delegation": delegation})
}

fn save(hub: &Hub, mut delegation: Delegation) {
    let saved = hub.emit_change(|| {
        hub.store.kv_set_stamped(&key(&delegation.id), |rev| {
            delegation.rev = rev;
            Ok(serde_json::to_string(&delegation)?)
        })?;
        Ok(event(&delegation))
    });
    if let Err(error) = saved {
        tracing::warn!(request = %delegation.id, error = format!("{error:#}"), "couldn't save a delegation's status");
        return;
    }
    crate::chat::board::moves::delegation_moved(hub, &delegation.id);
}

/// Request `id` from `from` to `to` was sent (from `from`'s request thread `thread`, if one handed it down).
pub fn requested(hub: &Hub, id: &str, from: &str, to: &str, thread: Option<&str>) {
    prune(&hub.store);
    let delegation = Delegation {
        id: id.to_owned(),
        from: from.to_owned(),
        to: to.to_owned(),
        thread: thread.map(str::to_owned),
        status: Status::Requested,
        at: now_ms(),
        rev: 0,
    };
    save(hub, delegation);
}

/// Request `id` moved to `status`. An ended one stays as it ended; one not tracked (another computer's) is left.
pub fn moved(hub: &Hub, id: &str, status: Status) {
    let Some(mut delegation) = load(&hub.store, id) else { return };
    if delegation.status == status || delegation.status.ended() {
        return;
    }
    delegation.status = status;
    delegation.at = now_ms();
    save(hub, delegation);
}

/// Every request that moved after `since`, for a client's catch-up.
pub fn since(store: &Store, since: i64) -> Vec<Value> {
    // shortcut: scans every kept request's row; an index by rev if a computer ever keeps thousands a week.
    store
        .kv_prefix(KEY_PREFIX)
        .into_iter()
        .filter_map(|k| store.kv_get_json::<Delegation>(&k))
        .filter(|delegation| delegation.rev > since)
        .map(|delegation| event(&delegation))
        .collect()
}

/// Drops requests that ended over a week ago.
fn prune(store: &Store) {
    let old = now_ms() - KEPT_MS;
    for k in store.kv_prefix(KEY_PREFIX) {
        let stale = store.kv_get_json::<Delegation>(&k).is_none_or(|d| d.status.ended() && d.at < old);
        if stale && let Err(error) = store.kv_delete(&k) {
            tracing::warn!(key = k, error = format!("{error:#}"), "couldn't drop an old delegation");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_request_moves_on_to_its_end_and_goes_out_with_a_rev_for_the_catch_up() {
        let dir = std::env::temp_dir().join(format!("codync-track-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("a folder");
        let store = Store::open(std::path::Path::new(":memory:")).expect("a store");
        let identity = crate::remote::identity::Identity::load_or_create(&dir).expect("an identity");
        let hub = Hub::new(store, "track".into(), identity, "test".into(), 0);
        let mut heard = hub.events.subscribe();
        requested(&hub, "r1", "lead", "dev", Some("thread-1"));
        let first = heard.try_recv().expect("the request goes out");
        assert_eq!(first["type"], "delegation");
        assert_eq!(first["delegation"]["status"], "requested");
        assert_eq!(first["delegation"]["thread"], "thread-1");
        let rev = first["rev"].as_i64().expect("a rev");
        moved(&hub, "r1", Status::Working);
        moved(&hub, "r1", Status::Answered);
        moved(&hub, "r1", Status::Working);
        let caught = since(&hub.store, rev);
        assert_eq!(caught.len(), 1, "{caught:?}");
        assert_eq!(caught[0]["delegation"]["status"], "answered", "an ended request stays as it ended");
        assert!(caught[0]["rev"].as_i64() > Some(rev));
        moved(&hub, "elsewhere", Status::Working);
        assert!(load(&hub.store, "elsewhere").is_none(), "a request not tracked here is left");
    }
}
