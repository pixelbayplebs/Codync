//! A request's thread hands parts of it to the bots that report to its bot (`BotConfig::reports_to`) and waits for
//! them: its turn ends, but its task works on, waiting on its team (`phase::Await::Team`), and the replies come to it
//! as one turn once all are back. It reviews them there, may hand a fix down again, and only its last turn's reply
//! goes back to the bot that asked. `maxDelegationRounds` ends that loop. Kept on the task, so the wait outlives a
//! host restart (docs/features/bot-collaboration.md#delegation-down-the-team).

use super::tasks::{self, Status, Task};
use crate::LockExt;
use crate::analytics::{self, Event};
use crate::hub::Hub;
use crate::store::{BotConfig, Store};
use anyhow::{Result, bail};
use serde_json::json;

/// Why a lead's turn may hand nothing more down: its rounds are used up.
pub fn round_refusal(max: u8) -> String {
    format!(
        "this request's thread already handed work down {max} times, its bot's limit (maxDelegationRounds): review what came back and put the result in your reply now"
    )
}

/// Whether thread `thread` of `owner` may hand another part down: always within a round already open, a new round only
/// below `owner`'s `maxDelegationRounds`.
pub fn check(hub: &Hub, owner: &BotConfig, thread: &str) -> Result<()> {
    let tasks = tasks::load(&hub.store, &owner.id);
    let Some(task) = tasks::of_thread(&tasks, thread) else { return Ok(()) };
    if task.delegations.is_empty() && task.rounds >= owner.max_delegation_rounds {
        let properties = json!({"rounds": task.rounds, "agent": owner.backend});
        analytics::capture(hub, Event::DelegationRoundsReached, properties.as_object().cloned().unwrap_or_default());
        bail!(round_refusal(owner.max_delegation_rounds));
    }
    Ok(())
}

/// Thread `thread` of `owner` handed request `request` down: its task waits for it. The first of a turn opens a round.
pub fn handed(hub: &Hub, owner: &str, thread: &str, request: &str) {
    let saved = tasks::change(hub, owner, |tasks| {
        if let Some(task) = tasks::of_thread_mut(tasks, thread) {
            if task.delegations.is_empty() && task.returned.is_empty() {
                task.rounds = task.rounds.saturating_add(1);
            }
            task.delegations.push(request.to_owned());
        }
        Ok(())
    });
    match saved {
        Ok(()) => hub.emit_bot(owner),
        Err(error) => tracing::warn!(thread, error = format!("{error:#}"), "couldn't save a part handed down"),
    }
    let tasks = tasks::load(&hub.store, owner);
    if let Some(answering) = tasks::of_thread(&tasks, thread).and_then(|task| task.request.as_deref()) {
        crate::chat::team::track::moved(hub, answering, crate::chat::team::track::Status::Waiting);
    }
}

/// Request `request` that thread `thread` of `owner` was handing down never went: its task doesn't wait for it.
pub fn withdraw(hub: &Hub, owner: &str, thread: &str, request: &str) {
    let saved = tasks::change(hub, owner, |tasks| {
        if let Some(task) = tasks::of_thread_mut(tasks, thread) {
            task.delegations.retain(|id| id != request);
        }
        Ok(())
    });
    if let Err(error) = saved {
        tracing::warn!(thread, error = format!("{error:#}"), "couldn't drop a part that never went");
    }
    hub.emit_bot(owner);
}

/// Request `request` that thread `thread` of `owner` handed down came back. Whether its task still works and waits
/// for it, so its reply goes to the thread; else to `owner`'s chat, as any reply.
pub fn came_back(hub: &Hub, owner: &str, thread: &str, request: &str) -> bool {
    let waits = tasks::change(hub, owner, |tasks| {
        let Some(task) = tasks::of_thread_mut(tasks, thread) else { return Ok(false) };
        let Some(at) = task.delegations.iter().position(|id| id == request) else { return Ok(false) };
        task.delegations.remove(at);
        let works = task.status == Status::Working;
        if works {
            task.returned.push(request.to_owned());
        }
        Ok(works)
    });
    let waits = waits.unwrap_or_else(|error| {
        tracing::warn!(thread, error = format!("{error:#}"), "couldn't save a part that came back");
        false
    });
    hub.emit_bot(owner);
    waits
}

/// Whether thread `cfg` holds the replies it has (`queued`, their request ids): a part is still out, or one came back
/// whose reply hasn't reached it yet (after a host restart they come one by one).
pub fn holds(store: &Store, cfg: &BotConfig, queued: &[&str]) -> bool {
    of(store, cfg).is_some_and(|task| {
        !task.delegations.is_empty() || task.returned.iter().any(|id| !queued.contains(&id.as_str()))
    })
}

/// Whether thread `cfg`'s task waits on its team: parts out, or back and not yet taken by a turn.
pub fn waits(store: &Store, cfg: &BotConfig) -> bool {
    of(store, cfg).is_some_and(|task| waits_on_team(&task))
}

/// Whether `task` waits on its team.
pub(super) fn waits_on_team(task: &Task) -> bool {
    task.status == Status::Working && !(task.delegations.is_empty() && task.returned.is_empty())
}

/// Thread `cfg`'s turn took the replies that came back: it no longer waits on them.
pub fn taken(hub: &Hub, cfg: &BotConfig) {
    let Some(owner) = cfg.thread_of.as_deref() else { return };
    if super::update(hub, cfg, "replies taken", |task| task.returned.clear()) {
        hub.emit_bot(owner);
    }
    if let Some(answering) = of(&hub.store, cfg).and_then(|task| task.request) {
        crate::chat::team::track::moved(hub, &answering, crate::chat::team::track::Status::Working);
    }
}

/// The name of the bot whose request thread `cfg` answers, when it handed parts of it down: its replies are that
/// bot's to review for it.
pub fn asker(hub: &Hub, cfg: &BotConfig) -> Option<String> {
    let task = of(&hub.store, cfg).filter(|task| task.rounds > 0)?;
    match task.source {
        super::Source::Request { id: Some(sender) } => Some(hub.bot_name(&sender)),
        super::Source::Request { id: None } => Some("the bot that asked".to_owned()),
        _ => None,
    }
}

/// Bot `owner`'s working task that answers request `request` and waits on its team, by id: after a host restart, its
/// request comes back to it (`team::restart`).
pub fn waiting_on(store: &Store, owner: &str, request: &str) -> Option<String> {
    let tasks = tasks::load(store, owner);
    tasks.into_iter().find(|task| task.request.as_deref() == Some(request) && waits_on_team(task)).map(|task| task.id)
}

/// Whether thread `thread` of `owner` waits for the reply to `request`, which came back before a host restart.
pub fn returned_to(store: &Store, owner: &str, thread: &str, request: &str) -> bool {
    let tasks = tasks::load(store, owner);
    tasks::of_thread(&tasks, thread)
        .is_some_and(|task| task.status == Status::Working && task.returned.iter().any(|id| id == request))
}

/// After a host restart, `owner`'s task `task`, which waits on its team, gets back the request it answers.
pub fn give_back(hub: &Hub, owner: &str, task: &str, request: crate::chat::team::BotRequest) {
    tracing::info!(bot = owner, task, "a request waiting on its team goes on after the restart");
    hub.work.requests.locked().insert(task.to_owned(), request);
}

fn of(store: &Store, cfg: &BotConfig) -> Option<Task> {
    super::task_of(store, cfg)
}
