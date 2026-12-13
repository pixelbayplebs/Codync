//! The public API: version 1 of the loopback `POST /api/<method>` for programs on this computer that the user gives an
//! API token ([public API](../../../docs/reference/public-api.md)). A token has a scope (`read` < `bots:write` <
//! `admin`) and reaches only the methods listed here; it never changes what a bot may do (its mode, model, servers,
//! whom it reports to), never manages tokens, access or devices, and every write it makes is audited.

pub mod tokens;

use crate::store::{Store, now_ms};
use anyhow::{Result, bail};
use serde_json::{Value, json};
pub use tokens::Scope;

/// Version 1: each method and the least scope that calls it. Methods are added, never renamed or removed, in v1.
const V1: &[(&str, Scope)] = &[
    ("hello", Scope::Read),
    ("history", Scope::Read),
    ("botConversation", Scope::Read),
    ("routines", Scope::Read),
    ("routineSchedule", Scope::Read),
    ("olderThreads", Scope::Read),
    ("threadEntries", Scope::Read),
    ("memory", Scope::Read),
    ("workflows", Scope::Read),
    ("usage", Scope::Read),
    ("createBot", Scope::BotsWrite),
    ("updateBot", Scope::BotsWrite),
    ("send", Scope::BotsWrite),
    ("stop", Scope::BotsWrite),
    ("newSession", Scope::BotsWrite),
    ("markRead", Scope::BotsWrite),
    ("startThread", Scope::BotsWrite),
    ("saveRoutine", Scope::BotsWrite),
    ("setRoutineEnabled", Scope::BotsWrite),
    ("deleteRoutine", Scope::BotsWrite),
    ("runRoutine", Scope::BotsWrite),
    ("deleteBot", Scope::Admin),
    ("previewImport", Scope::Admin),
    ("importBots", Scope::Admin),
    ("exportBots", Scope::Admin),
    ("setComputerName", Scope::Admin),
    ("setThreadKeepDays", Scope::Admin),
    ("setAutoOrder", Scope::Admin),
    ("setBotThreadStatus", Scope::Admin),
    ("setAutoResend", Scope::Admin),
];

/// What a token may set on a bot it creates or updates; anything else (its mode, model and options, whom it reports
/// to, its members, servers, computer use, agent command or login) stays the user's.
const BOT_FIELDS: &[&str] =
    &["id", "name", "description", "avatarColor", "avatarShape", "backend", "cwd", "projects", "pinned", "hidden"];

const AUDIT: &str = "publicApi.audit";
const AUDIT_ROWS: usize = 500;

/// The least scope that calls `method`; `None` when it isn't part of the public API.
pub fn scope_for(method: &str) -> Option<Scope> {
    V1.iter().find(|(m, _)| *m == method).map(|(_, s)| *s)
}

/// Whether `method` changes something (every method above `read`).
pub fn writes(method: &str) -> bool {
    scope_for(method).is_some_and(|s| s > Scope::Read)
}

/// Checks a token's call before it runs: its scope, then the fields it may set on a bot.
pub fn check(scope: Scope, method: &str, b: &Value) -> Result<()> {
    let Some(needed) = scope_for(method) else { bail!("{method} is not part of the public API (v1)") };
    if scope < needed {
        bail!("{method} needs an API token with the {} scope", needed.name());
    }
    if matches!(method, "createBot" | "updateBot") {
        let Some(fields) = b.as_object() else { bail!("{method} takes an object") };
        if let Some(field) = fields.keys().find(|k| !BOT_FIELDS.contains(&k.as_str())) {
            bail!("`{field}` can't be set with an API token: change it in Codync");
        }
    }
    // A thread's own setup picks its agent, mode and model: a token's thread runs on its bot's.
    if method == "startThread" && !b["setup"].is_null() {
        bail!("`setup` can't be set with an API token: the thread runs on its bot's own settings");
    }
    Ok(())
}

/// Records a token's write (never a read): which token, method and fields, and whether it went through; never values.
pub fn audit(store: &Store, token: &str, method: &str, b: &Value, ok: bool) {
    if !writes(method) {
        return;
    }
    let fields: Vec<&String> = b.as_object().map(|o| o.keys().collect()).unwrap_or_default();
    let row = json!({"at": now_ms(), "token": token, "method": method, "fields": fields, "ok": ok});
    let mut rows: Vec<Value> = store.kv_get_json(AUDIT).unwrap_or_default();
    rows.insert(0, row);
    rows.truncate(AUDIT_ROWS);
    if let Err(error) = store.kv_set_json(AUDIT, &rows) {
        tracing::warn!(error = format!("{error:#}"), "couldn't audit an API token's call");
    }
}

/// The audit, newest first.
pub fn audited(store: &Store) -> Value {
    store.kv_get_json(AUDIT).unwrap_or_else(|| json!([]))
}

#[cfg(test)]
mod tests;
