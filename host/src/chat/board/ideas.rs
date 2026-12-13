//! The Ideas pass (`Hub::board_ideas`, off until the user turns it on): every few minutes, each bot with nothing to
//! do starts its top card in Ideas, a thread that checks the idea and reports; the card then moves with that thread
//! (Review once it reported).

use super::{By, Column, list, moves};
use crate::hub::Hub;
use std::sync::Arc;
use std::time::Duration;

/// How often the pass looks; `CODYNC_BOARD_IDEAS_SECS` sets it (the end-to-end test).
const EVERY: Duration = Duration::from_mins(10);

/// The cards the pass starts now: each bot's top idea, for the bots `idle` says have nothing to do.
pub fn picks(hub: &Hub, idle: impl Fn(&str) -> bool) -> Vec<String> {
    if !hub.board_ideas() {
        return Vec::new();
    }
    let mut seen = std::collections::HashSet::new();
    // `list` is top first, so the first idea of a bot is its top one.
    list(&hub.store)
        .into_iter()
        .filter(|card| card.column == Column::Ideas)
        .filter_map(|card| Some((card.bot_id.clone()?, card.id)))
        .filter(|(bot, _)| seen.insert(bot.clone()) && idle(bot))
        .map(|(_, id)| id)
        .collect()
}

/// Whether `bot` has nothing to do: no turn runs in its chat and nothing works or waits in its box.
fn idle(hub: &Hub, bot: &str) -> bool {
    let live = hub.store.bot(bot).ok().flatten().is_some_and(|row| !row.deleted);
    live && !hub.runtime(bot).turn_runs() && crate::chat::work::box_idle(&hub.store, bot)
}

fn look(hub: &Arc<Hub>) {
    for id in picks(hub, |bot| idle(hub, bot)) {
        if let Err(error) = moves::start(hub, &id, None, By::Ideas) {
            tracing::warn!(card = id, error = format!("{error:#}"), "the Ideas pass couldn't start a card");
        }
    }
}

/// Looks every [`EVERY`], for as long as the host runs.
pub fn start(hub: &Arc<Hub>) {
    let Ok(runtime) = tokio::runtime::Handle::try_current() else { return };
    let every =
        std::env::var("CODYNC_BOARD_IDEAS_SECS").ok().and_then(|s| s.parse().ok()).map_or(EVERY, Duration::from_secs);
    let hub = Arc::downgrade(hub);
    runtime.spawn(async move {
        loop {
            tokio::time::sleep(every).await;
            let Some(hub) = hub.upgrade() else { return };
            if let Err(error) = tokio::task::spawn_blocking(move || look(&hub)).await {
                tracing::warn!(error = format!("{error:#}"), "the Ideas pass failed");
            }
        }
    });
}
