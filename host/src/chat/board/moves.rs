//! What moves a card by itself: its task's status (waiting or working → In progress, done → Review, failed or stopped →
//! To do) and its request's between bots (requested → To do, working or waiting → In progress, answered → Review,
//! failed → To do), each once per change, so a card the user put elsewhere stays until its work moves again. And Start,
//! which gives a card's bot a thread on it.

use super::{By, Card, Column, KEY_PREFIX, change, put, refuse_off};
use crate::LockExt;
use crate::analytics::{self, Event};
use crate::chat::team::track;
use crate::chat::work::{self, Status as TaskStatus};
use crate::hub::Hub;
use anyhow::{Result, bail};
use serde_json::json;
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

fn task_column(status: TaskStatus) -> Column {
    match status {
        TaskStatus::Waiting | TaskStatus::Working | TaskStatus::NeedsYou => Column::InProgress,
        TaskStatus::Done => Column::Review,
        TaskStatus::Failed | TaskStatus::Stopped => Column::Todo,
    }
}

fn delegation_column(status: track::Status) -> Column {
    match status {
        track::Status::Requested | track::Status::Failed => Column::Todo,
        track::Status::Working | track::Status::Waiting => Column::InProgress,
        track::Status::Answered => Column::Review,
    }
}

/// Runs `f` off the caller's locks (the box's, a team request's): on the blocking pool, or here without a runtime.
fn later(hub: &Hub, f: impl FnOnce(&Hub) + Send + 'static) {
    if !hub.task_board() {
        return;
    }
    match (hub.me(), tokio::runtime::Handle::try_current()) {
        (Some(hub), Ok(runtime)) => drop(runtime.spawn_blocking(move || f(&hub))),
        _ => f(hub),
    }
}

/// `bot`'s box changed: its cards follow their tasks' statuses.
pub fn box_changed(hub: &Hub, bot: &str) {
    let bot = bot.to_owned();
    later(hub, move |hub| apply_tasks(hub, &bot));
}

/// Request `id` between bots moved.
pub fn delegation_moved(hub: &Hub, id: &str) {
    let id = id.to_owned();
    later(hub, move |hub| apply_delegation(hub, &id));
}

fn cards(hub: &Hub, linked: impl Fn(&Card) -> bool) -> Vec<String> {
    let store = &hub.store;
    store
        .kv_prefix(KEY_PREFIX)
        .into_iter()
        .filter_map(|k| store.kv_get_json::<Card>(&k))
        .filter(|card| !card.deleted && linked(card))
        .map(|card| card.id)
        .collect()
}

fn moved(hub: &Hub, id: &str, by: By, f: impl FnOnce(&mut Card) -> bool) {
    let mut changed = false;
    match change(hub, id, |card| {
        changed = f(card);
        Ok(changed)
    }) {
        Ok(card) if changed => super::report(hub, super::Action::Move, by, card.column),
        Ok(_) => {}
        Err(error) => tracing::warn!(card = id, error = format!("{error:#}"), "couldn't move a card with its work"),
    }
}

/// Moves `bot`'s cards whose task's status changed since it last moved them. Each status is read under the board's
/// lock, so a late pass can't put back an older one.
pub fn apply_tasks(hub: &Hub, bot: &str) {
    if !hub.task_board() {
        return;
    }
    let status_of = |card: &Card, tasks: &[(String, TaskStatus)]| {
        let task = card.task_id.as_deref()?;
        tasks.iter().find(|(id, _)| id == task).map(|(_, status)| *status)
    };
    let tasks = work::task_statuses(&hub.store, bot);
    let linked = cards(hub, |card| card.bot_id.as_deref() == Some(bot) && status_of(card, &tasks).is_some());
    for id in linked {
        moved(hub, &id, By::Task, |card| {
            let now = work::task_statuses(&hub.store, bot);
            let Some(status) = status_of(card, &now).filter(|s| card.task_status != Some(*s)) else { return false };
            card.task_status = Some(status);
            put(card, task_column(status));
            true
        });
    }
}

/// Moves the cards of request `id` between bots when its status (read under the board's lock) changed since they
/// last moved.
pub fn apply_delegation(hub: &Hub, id: &str) {
    if !hub.task_board() {
        return;
    }
    for card in cards(hub, |card| card.delegation_id.as_deref() == Some(id)) {
        moved(hub, &card, By::Delegation, |card| {
            let Some(status) = track::status(&hub.store, id).filter(|s| card.delegation_status != Some(*s)) else {
                return false;
            };
            card.delegation_status = Some(status);
            put(card, delegation_column(status));
            true
        });
    }
}

/// What a card's thread is told: its title, body and the user's comments.
fn brief(card: &Card, prefix: &str) -> String {
    let mut text = format!("{prefix}{}", card.title);
    if !card.body.is_empty() {
        text.push_str("\n\n");
        text.push_str(&card.body);
    }
    for comment in card.comments.iter().filter(|c| c.bot.is_none()) {
        text.push_str("\n\n- ");
        text.push_str(&comment.text);
    }
    text
}

/// What an Ideas pass's thread is told before the card.
const IDEA: &str = "From the task board's Ideas, in your free time: check this idea (does it hold up, what would doing \
                    it take, what's the first step) and report back. Change nothing yet.\n\n";

/// Start: card `id`'s bot (`bot`, else the card's) gets a thread on it, which moves it from then on.
pub fn start(hub: &Arc<Hub>, id: &str, bot: Option<&str>, by: By) -> Result<Card> {
    refuse_off(hub)?;
    let started = start_now(hub, id, bot, by);
    let outcome = if started.is_ok() { "started" } else { "failed" };
    let properties = json!({"by": by, "outcome": outcome});
    analytics::capture(hub, Event::BoardCardStarted, properties.as_object().cloned().unwrap_or_default());
    started
}

/// Cards whose Start is making their thread now: another Start meanwhile is refused.
static STARTING: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

/// Card `.0`'s reservation in [`STARTING`], given back however its Start ends.
struct Starting(String);

impl Drop for Starting {
    fn drop(&mut self) {
        STARTING.locked().remove(&self.0);
    }
}

fn start_now(hub: &Arc<Hub>, id: &str, bot: Option<&str>, by: By) -> Result<Card> {
    // Checked and reserved under the board's lock: a task whose status no box save gave the card yet still works.
    let card = change(hub, id, |card| {
        let works = card.task_id.is_some() && !card.task_status.is_some_and(TaskStatus::ended);
        if works || !STARTING.locked().insert(card.id.clone()) {
            bail!("a thread already works on this card");
        }
        Ok(false)
    })?;
    let _starting = Starting(card.id.clone());
    let Some(bot) = bot.filter(|b| !b.is_empty()).map(str::to_owned).or_else(|| card.bot_id.clone()) else {
        bail!("pick the bot that works on this card first");
    };
    let prefix = if by == By::Ideas { IDEA } else { "" };
    // Not under the board's lock: the new task's box change moves cards.
    let task = work::add_thread(hub, &bot, &brief(&card, prefix), &[], work::Setup::default())?;
    let card = change(hub, id, |card| {
        card.bot_id = Some(bot.clone());
        card.task_id = Some(task.clone());
        card.task_status = None;
        Ok(true)
    })?;
    apply_tasks(hub, &bot);
    Ok(super::load(&hub.store, id).unwrap_or(card))
}
