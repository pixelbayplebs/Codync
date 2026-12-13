//! The task board's methods (docs/features/task-board.md): its switches, and its cards while it is on (refused off).

use super::str_arg;
use crate::chat::board::{self, By, Column, Edit, New};
use crate::hub::Hub;
use anyhow::{Context, Result};
use serde_json::{Value, json};
use std::ops::ControlFlow;
use std::sync::Arc;

fn enabled(b: &Value) -> Result<bool> {
    b["enabled"].as_bool().context("enabled must be a boolean")
}

pub(super) async fn call(hub: &Arc<Hub>, method: &str, b: Value) -> Result<ControlFlow<Value, Value>> {
    let card = |card: board::Card| json!({"card": card});
    Ok(ControlFlow::Break(match method {
        "setTaskBoard" => {
            hub.set_task_board(enabled(&b)?)?;
            json!({"enabled": hub.task_board()})
        }
        "setTaskBoardIdeas" => {
            board::refuse_off(hub)?;
            hub.set_board_ideas(enabled(&b)?)?;
            json!({"enabled": hub.board_ideas()})
        }
        "boardCards" => {
            board::refuse_off(hub)?;
            json!({"cards": board::list(&hub.store)})
        }
        "addCard" => {
            let new: New = serde_json::from_value(b).context("a card is {title, body?, column?, botId?}")?;
            card(board::add(hub, new, By::User)?)
        }
        "updateCard" => {
            let edit: Edit = serde_json::from_value(b.clone()).context("a card's title, body or botId")?;
            card(board::update(hub, str_arg(&b, "id")?, edit)?)
        }
        "moveCard" => {
            let column: Column = serde_json::from_value(b["column"].clone()).context("an unknown column")?;
            card(board::move_to(hub, str_arg(&b, "id")?, column, By::User)?)
        }
        "commentCard" => card(board::comment(hub, str_arg(&b, "id")?, str_arg(&b, "text")?, None)?),
        "deleteCard" => {
            board::delete(hub, str_arg(&b, "id")?)?;
            json!({})
        }
        "startCard" => {
            let (hub, id, bot) = (hub.clone(), str_arg(&b, "id")?.to_owned(), b["botId"].as_str().map(str::to_owned));
            let started =
                tokio::task::spawn_blocking(move || board::moves::start(&hub, &id, bot.as_deref(), By::User)).await??;
            card(started)
        }
        _ => return Ok(ControlFlow::Continue(b)),
    }))
}
