//! The `chat` server's card tools, listed only while the task board is on (`codync-host mcp chat --board`) and
//! refused while it is off: a bot adds, moves, comments on and lists the board's cards, so the user sees how work
//! stands there without asking.

use super::{By, Column, New, add, comment, list, move_to, refuse_off};
use crate::hub::Hub;
use anyhow::{Context, Result, bail};
use serde_json::{Value, json};
use std::sync::Arc;

pub const TOOLS: [&str; 4] = ["add_card", "move_card", "comment_card", "list_cards"];

const COLUMNS: [&str; 5] = ["ideas", "todo", "inProgress", "review", "done"];

pub fn tools() -> Vec<Value> {
    vec![
        json!({
            "name": "add_card",
            "description": "Put a card on the user's task board, where they follow the work without asking for a status: an idea (column ideas, the default), or work to do (todo). Pass requestId (what message_bot answered) for a request you sent another bot: its card then moves by itself as that bot works on it and answers. A task you start with add_task has no card; the user starts cards from the board.",
            "inputSchema": {"type": "object", "properties": {
                "title": {"type": "string", "description": "A few words, e.g. \"Fix the login redirect\"."},
                "body": {"type": "string", "description": "What it is about, standing alone."},
                "column": {"type": "string", "enum": COLUMNS},
                "botId": {"type": "string", "description": "The bot that should work on it; leave out for yourself."},
                "requestId": {"type": "string", "description": "A request to another bot this card follows."},
            }, "required": ["title"]},
            "annotations": {"readOnlyHint": false, "idempotentHint": false},
        }),
        json!({
            "name": "move_card",
            "description": "Move a card of the task board to another column (ideas, todo, inProgress, review, done). A card that a thread works on moves by itself: in progress while it works, review once it reported.",
            "inputSchema": {"type": "object", "properties": {
                "card": {"type": "string", "description": "The card's id, from list_cards or add_card."},
                "column": {"type": "string", "enum": COLUMNS},
            }, "required": ["card", "column"]},
            "annotations": {"readOnlyHint": false, "idempotentHint": true},
        }),
        json!({
            "name": "comment_card",
            "description": "Add a comment to a card of the task board, for the user: what you found, what's left, a link. It moves nothing.",
            "inputSchema": {"type": "object", "properties": {
                "card": {"type": "string", "description": "The card's id."},
                "text": {"type": "string"},
            }, "required": ["card", "text"]},
            "annotations": {"readOnlyHint": false, "idempotentHint": false},
        }),
        json!({
            "name": "list_cards",
            "description": "The task board's cards, column by column, each with its id, title, body, bot, comments and the task or request that moves it.",
            "inputSchema": {"type": "object", "properties": {}},
            "annotations": {"readOnlyHint": true},
        }),
    ]
}

fn text<'a>(args: &'a Value, key: &str) -> Result<&'a str> {
    args[key].as_str().with_context(|| format!("{key} is required"))
}

fn column(args: &Value) -> Result<Option<Column>> {
    match &args["column"] {
        Value::Null => Ok(None),
        column => Ok(Some(
            serde_json::from_value(column.clone()).context("column is one of ideas, todo, inProgress, review, done")?,
        )),
    }
}

/// A card tool's call from `chat` (a bot's chat, a group's or a thread's: each acts as its bot).
pub async fn call(hub: &Arc<Hub>, chat: &str, name: &str, args: &Value) -> Result<Value> {
    let (hub, chat, name, args) = (hub.clone(), chat.to_owned(), name.to_owned(), args.clone());
    tokio::task::spawn_blocking(move || call_now(&hub, &chat, &name, &args)).await?
}

fn call_now(hub: &Hub, chat: &str, name: &str, args: &Value) -> Result<Value> {
    refuse_off(hub)?;
    let bot = crate::chat::work::owner(&hub.store, &crate::chat::work::chat_owner(hub, chat));
    Ok(match name {
        "add_card" => {
            let new = New {
                title: text(args, "title")?.to_owned(),
                body: args["body"].as_str().unwrap_or_default().to_owned(),
                column: column(args)?,
                bot_id: Some(args["botId"].as_str().map_or(bot, str::to_owned)),
                delegation_id: args["requestId"].as_str().map(str::to_owned),
            };
            json!({"card": add(hub, new, By::Bot)?})
        }
        "move_card" => {
            let to = column(args)?.context("column is required")?;
            json!({"card": move_to(hub, text(args, "card")?, to, By::Bot)?})
        }
        "comment_card" => json!({"card": comment(hub, text(args, "card")?, text(args, "text")?, Some(&bot))?}),
        "list_cards" => json!({"cards": list(&hub.store)}),
        _ => bail!("unknown card tool: {name}"),
    })
}
