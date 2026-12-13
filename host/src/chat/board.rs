//! The task board (docs/features/task-board.md): cards in five columns, Ideas → To do → In progress → Review → Done,
//! that the user adds from the apps and bots over their `chat` tools. Each card is a `kv` row `board.card.<id>`, saved
//! with a rev and sent as a `card` event (`{type, rev, card}`, in the catch-up too); a deleted one stays as a tombstone
//! for a week so every app drops it. Off by default (`Hub::task_board`): then its methods are refused, its tools are
//! absent and none of it goes out.

pub mod ideas;
pub mod moves;
pub mod tools;

#[cfg(test)]
mod tests;

use crate::LockExt;
use crate::analytics::{self, Event};
use crate::chat::team::track;
use crate::chat::work::Status as TaskStatus;
use crate::hub::Hub;
use crate::store::{Store, now_ms};
use anyhow::{Result, bail};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::sync::Mutex;

const KEY_PREFIX: &str = "board.card.";
/// How long a deleted card's tombstone stays.
const KEPT_MS: i64 = 7 * 24 * 60 * 60 * 1000;
const MAX_TITLE: usize = 200;
const MAX_TEXT: usize = 20_000;

/// One change to the board at a time, so two can't write over each other.
static BOARD: Mutex<()> = Mutex::new(());

/// Why a call is refused while the board is off.
pub const OFF: &str = "The task board is off on this computer: turn it on in Settings > Computers.";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Column {
    Ideas,
    Todo,
    InProgress,
    Review,
    Done,
}

/// Who changed a card, for `board_card_changed`'s `by`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum By {
    User,
    Bot,
    /// Its task's status moved it.
    Task,
    /// Its request's status between bots moved it.
    Delegation,
    /// The Ideas pass started it.
    Ideas,
}

/// What was done to a card, for `board_card_changed`'s `action`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
enum Action {
    Add,
    Update,
    Move,
    Comment,
    Delete,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Comment {
    pub text: String,
    /// The bot that wrote it; none: the user.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bot: Option<String>,
    pub at: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Card {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub body: String,
    pub column: Column,
    /// Its place in its column, lowest first: when it came there.
    pub order: i64,
    /// The bot that works on it (Start, the Ideas pass).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bot_id: Option<String>,
    /// The task of `bot_id`'s box it started, whose status moves it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_id: Option<String>,
    /// That task's status when it last moved the card.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_status: Option<TaskStatus>,
    /// A request between bots (`message_bot`'s `requestId`) whose status moves it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delegation_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delegation_status: Option<track::Status>,
    #[serde(default)]
    pub comments: Vec<Comment>,
    /// When it last changed.
    pub at: i64,
    pub rev: i64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub deleted: bool,
}

/// A new card's fields.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct New {
    pub title: String,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub column: Option<Column>,
    #[serde(default)]
    pub bot_id: Option<String>,
    #[serde(default)]
    pub delegation_id: Option<String>,
}

/// What `update` changes: each field left out stays.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Edit {
    pub title: Option<String>,
    pub body: Option<String>,
    /// An empty one unassigns the card.
    pub bot_id: Option<String>,
}

fn key(id: &str) -> String {
    format!("{KEY_PREFIX}{id}")
}

fn load(store: &Store, id: &str) -> Option<Card> {
    store.kv_get_json::<Card>(&key(id)).filter(|card| !card.deleted)
}

fn event(card: &Card) -> Value {
    json!({"type": "card", "rev": card.rev, "card": card})
}

/// Refuses a call while the board is off.
pub fn refuse_off(hub: &Hub) -> Result<()> {
    if !hub.task_board() {
        bail!(OFF);
    }
    Ok(())
}

fn save(hub: &Hub, card: &mut Card) -> Result<()> {
    card.at = now_ms();
    hub.emit_change(|| {
        hub.store.kv_set_stamped(&key(&card.id), |rev| {
            card.rev = rev;
            Ok(serde_json::to_string(&*card)?)
        })?;
        Ok(event(card))
    })
}

fn report(hub: &Hub, action: Action, by: By, column: Column) {
    let properties = json!({"action": action, "by": by, "column": column});
    analytics::capture(hub, Event::BoardCardChanged, properties.as_object().cloned().unwrap_or_default());
}

fn checked_title(title: &str) -> Result<String> {
    let title = title.trim();
    if title.is_empty() || title.chars().count() > MAX_TITLE {
        bail!("a card's title is 1 to {MAX_TITLE} characters");
    }
    Ok(title.to_owned())
}

fn checked_text(text: &str, what: &str) -> Result<String> {
    if text.len() > MAX_TEXT {
        bail!("a card's {what} is at most {MAX_TEXT} bytes");
    }
    Ok(text.trim().to_owned())
}

/// Adds a card (to Ideas unless `new` names a column).
pub fn add(hub: &Hub, new: New, by: By) -> Result<Card> {
    refuse_off(hub)?;
    let _g = BOARD.locked();
    prune(&hub.store);
    let now = now_ms();
    let mut card = Card {
        id: uuid::Uuid::new_v4().to_string(),
        title: checked_title(&new.title)?,
        body: checked_text(&new.body, "body")?,
        column: new.column.unwrap_or(Column::Ideas),
        order: now,
        bot_id: new.bot_id.filter(|b| !b.is_empty()),
        task_id: None,
        task_status: None,
        delegation_id: new.delegation_id.filter(|d| !d.is_empty()),
        delegation_status: None,
        comments: Vec::new(),
        at: now,
        rev: 0,
        deleted: false,
    };
    save(hub, &mut card)?;
    report(hub, Action::Add, by, card.column);
    Ok(card)
}

/// Changes card `id` under the board's lock and sends it out; `f` says whether anything changed.
pub(super) fn change(hub: &Hub, id: &str, f: impl FnOnce(&mut Card) -> Result<bool>) -> Result<Card> {
    let _g = BOARD.locked();
    let Some(mut card) = load(&hub.store, id) else { bail!("no card {id} on the board") };
    if f(&mut card)? {
        save(hub, &mut card)?;
    }
    Ok(card)
}

pub fn update(hub: &Hub, id: &str, edit: Edit) -> Result<Card> {
    refuse_off(hub)?;
    let card = change(hub, id, |card| {
        if let Some(title) = &edit.title {
            card.title = checked_title(title)?;
        }
        if let Some(body) = &edit.body {
            card.body = checked_text(body, "body")?;
        }
        if let Some(bot) = edit.bot_id {
            card.bot_id = Some(bot).filter(|b| !b.is_empty());
        }
        Ok(true)
    })?;
    report(hub, Action::Update, By::User, card.column);
    Ok(card)
}

/// Puts `card` at the bottom of `column`; whether it moved.
pub(super) fn put(card: &mut Card, column: Column) -> bool {
    if card.column == column {
        return false;
    }
    card.column = column;
    card.order = now_ms();
    true
}

pub fn move_to(hub: &Hub, id: &str, column: Column, by: By) -> Result<Card> {
    refuse_off(hub)?;
    let card = change(hub, id, |card| Ok(put(card, column)))?;
    report(hub, Action::Move, by, column);
    Ok(card)
}

/// A comment on card `id`, by `bot` or the user. The user's on a card in Review or Done asks for a fix ("fix X"): the
/// card goes back to To do.
pub fn comment(hub: &Hub, id: &str, text: &str, bot: Option<&str>) -> Result<Card> {
    refuse_off(hub)?;
    let text = checked_text(text, "comment")?;
    if text.is_empty() {
        bail!("a comment needs text");
    }
    let card = change(hub, id, |card| {
        card.comments.push(Comment { text, bot: bot.map(str::to_owned), at: now_ms() });
        if bot.is_none() && matches!(card.column, Column::Review | Column::Done) {
            put(card, Column::Todo);
        }
        Ok(true)
    })?;
    report(hub, Action::Comment, if bot.is_some() { By::Bot } else { By::User }, card.column);
    Ok(card)
}

pub fn delete(hub: &Hub, id: &str) -> Result<()> {
    refuse_off(hub)?;
    let card = change(hub, id, |card| {
        card.deleted = true;
        Ok(true)
    })?;
    report(hub, Action::Delete, By::User, card.column);
    Ok(())
}

/// Every card on the board, column by column, each column top first.
pub fn list(store: &Store) -> Vec<Card> {
    // shortcut: scans every card's row; an index if a board ever holds thousands of cards.
    let mut cards: Vec<Card> =
        store.kv_prefix(KEY_PREFIX).into_iter().filter_map(|k| store.kv_get_json::<Card>(&k)).collect();
    cards.retain(|card| !card.deleted);
    cards.sort_by_key(|card| (card.column as u8, card.order));
    cards
}

/// Every card that changed after `since`, tombstones too, for a client's catch-up: none while the board is off.
pub fn since(hub: &Hub, since: i64) -> Vec<Value> {
    if !hub.task_board() {
        return Vec::new();
    }
    let store = &hub.store;
    store
        .kv_prefix(KEY_PREFIX)
        .into_iter()
        .filter_map(|k| store.kv_get_json::<Card>(&k))
        .filter(|card| card.rev > since)
        .map(|card| event(&card))
        .collect()
}

/// Drops tombstones over a week old.
fn prune(store: &Store) {
    let old = now_ms() - KEPT_MS;
    for k in store.kv_prefix(KEY_PREFIX) {
        let stale = store.kv_get_json::<Card>(&k).is_none_or(|card| card.deleted && card.at < old);
        if stale && let Err(error) = store.kv_delete(&k) {
            tracing::warn!(key = k, error = format!("{error:#}"), "couldn't drop an old card");
        }
    }
}
