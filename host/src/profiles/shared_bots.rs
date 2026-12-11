//! Bots shared between profiles: each profile's host writes its bots' settings to `<shared>/shared.db` and applies
//! the others' changes through the usual create, update and delete paths, so its clients see ordinary `bot` events
//! under its own `rev`. Threads, groups and the box of threads stay in their profile, as do the fields in
//! [`OWN_FIELDS`] and each fallback step's login.

use crate::LockExt;
use crate::agent::workspace;
use crate::hub::Hub;
use crate::store::{BotConfig, is_side_id};
use anyhow::{Context, Result};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde_json::Value;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

const POLL: Duration = Duration::from_secs(1);
/// Settings each profile keeps for itself: the login it runs on, its place in that profile's roster, and whether it is
/// that profile's lead.
const OWN_FIELDS: &[&str] = &["loginProfile", "position", "section", "lead"];
const STEP_LISTS: &[&str] = &["fallbacks", "threadFallbacks"];
/// Stands for the bot's own folder, which each profile keeps under its own data folder.
const OWN_FOLDER: &str = "@own";

/// A shared row: its id, its change number, whether it was deleted, and its shared settings.
type Row = (String, i64, bool, String);

pub(super) fn db() -> Option<&'static Mutex<Connection>> {
    static DB: OnceLock<Option<Mutex<Connection>>> = OnceLock::new();
    DB.get_or_init(|| {
        let dir = super::shared_dir()?;
        match open(&dir.join("shared.db")) {
            Ok(c) => Some(Mutex::new(c)),
            Err(e) => {
                tracing::error!(dir = %dir.display(), error = format!("{e:#}"), "couldn't open the shared bots");
                None
            }
        }
    })
    .as_ref()
}

fn open(path: &std::path::Path) -> Result<Connection> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let c = Connection::open(path).with_context(|| format!("opening {}", path.display()))?;
    c.busy_timeout(Duration::from_secs(5))?;
    c.execute_batch(
        "PRAGMA journal_mode=WAL;
         CREATE TABLE IF NOT EXISTS shared_bots(
             id TEXT PRIMARY KEY, seq INTEGER NOT NULL, deleted INTEGER NOT NULL DEFAULT 0, config TEXT NOT NULL);
         CREATE TABLE IF NOT EXISTS shared_kv(k TEXT PRIMARY KEY, v TEXT NOT NULL);",
    )?;
    Ok(c)
}

fn shareable(cfg: &BotConfig) -> bool {
    !cfg.is_group() && !cfg.is_thread() && !cfg.plain && !is_side_id(&cfg.id)
}

/// `cfg` as the profiles share it: without what each keeps for itself.
fn shared_form(cfg: &BotConfig) -> Result<Value> {
    let mut v = serde_json::to_value(cfg)?;
    let o = v.as_object_mut().context("a bot's settings serialize to an object")?;
    for field in OWN_FIELDS {
        o.remove(*field);
    }
    for list in STEP_LISTS {
        for step in o.get_mut(*list).and_then(Value::as_array_mut).into_iter().flatten() {
            if let Some(step) = step.as_object_mut() {
                step.remove("loginProfile");
            }
        }
    }
    let own = workspace::path(&cfg.id);
    for folder in folders(o) {
        if folder.as_str().is_some_and(|f| std::path::Path::new(f) == own) {
            *folder = Value::from(OWN_FOLDER);
        }
    }
    Ok(v)
}

/// The settings that name a folder: the bot's working folder and its projects.
fn folders(o: &mut serde_json::Map<String, Value>) -> impl Iterator<Item = &mut Value> {
    let mut all = Vec::new();
    for (key, value) in o.iter_mut() {
        match key.as_str() {
            "cwd" => all.push(value),
            "projects" => all.extend(value.as_array_mut().into_iter().flatten()),
            _ => {}
        }
    }
    all.into_iter()
}

/// Shared settings `sent` for bot `id` as this profile saves them: its own folder is this profile's.
fn localize(id: &str, sent: &mut Value) -> Result<()> {
    let own = workspace::path(id);
    let o = sent.as_object_mut().context("shared settings are an object")?;
    let mut uses_own = false;
    for folder in folders(o).filter(|f| f.as_str() == Some(OWN_FOLDER)) {
        *folder = Value::from(own.to_string_lossy().into_owned());
        uses_own = true;
    }
    if uses_own {
        std::fs::create_dir_all(&own).context("creating the bot's own folder")?;
    }
    Ok(())
}

/// Whether the profiles already share a bot: a profile that joins them doesn't make a lead of its own.
pub fn any() -> bool {
    db().is_some_and(|db| {
        db.locked()
            .query_row("SELECT 1 FROM shared_bots WHERE deleted = 0 LIMIT 1", [], |_| Ok(()))
            .optional()
            .is_ok_and(|r| r.is_some())
    })
}

/// Shares bot `cfg`'s settings, just saved here.
pub fn publish(cfg: &BotConfig) {
    let Some(db) = db() else { return };
    if !shareable(cfg) {
        return;
    }
    if let Err(e) = shared_form(cfg).and_then(|v| write(&db.locked(), &cfg.id, false, &v.to_string())) {
        tracing::warn!(bot = %cfg.id, error = format!("{e:#}"), "couldn't share a bot's settings");
    }
}

/// Shares that bot `id` was deleted here.
pub fn publish_deleted(id: &str) {
    let Some(db) = db() else { return };
    if is_side_id(id) {
        return;
    }
    if let Err(e) = write(&db.locked(), id, true, "{}") {
        tracing::warn!(bot = %id, error = format!("{e:#}"), "couldn't share a bot's delete");
    }
}

/// Writes one row under a new change number, unless it says what the shared row already says: applying another
/// profile's change saves it here, which publishes it again, and that must end there.
fn write(c: &Connection, id: &str, deleted: bool, config: &str) -> Result<()> {
    let tx = rusqlite::Transaction::new_unchecked(c, TransactionBehavior::Immediate)?;
    let now: Option<(bool, String)> = tx
        .query_row("SELECT deleted, config FROM shared_bots WHERE id = ?1", [id], |r| {
            Ok((r.get::<_, i64>(0)? != 0, r.get(1)?))
        })
        .optional()?;
    if now.is_some_and(|(d, cfg)| d == deleted && (deleted || same(&cfg, config))) {
        return Ok(());
    }
    tx.execute(
        "INSERT INTO shared_bots(id, seq, deleted, config)
         VALUES(?1, (SELECT COALESCE(MAX(seq), 0) + 1 FROM shared_bots), ?2, ?3)
         ON CONFLICT(id) DO UPDATE SET seq = excluded.seq, deleted = excluded.deleted, config = excluded.config",
        params![id, deleted, config],
    )?;
    tx.commit()?;
    Ok(())
}

fn same(a: &str, b: &str) -> bool {
    serde_json::from_str::<Value>(a).ok() == serde_json::from_str::<Value>(b).ok()
}

/// Applies the other profiles' changes as they come. The first pass brings this profile level with the shared
/// bots, then shares the bots only this profile has.
pub fn start(hub: &Arc<Hub>) {
    if db().is_none() {
        return;
    }
    let hub = hub.clone();
    tokio::spawn(async move {
        let mut seen = 0;
        while !hub.is_stopping() {
            let pass = tokio::task::spawn_blocking({
                let hub = hub.clone();
                move || catch_up(&hub, seen)
            })
            .await;
            match pass {
                Ok(Ok(last)) => seen = last,
                Ok(Err(e)) => tracing::warn!(error = format!("{e:#}"), "couldn't read the shared bots"),
                Err(e) => tracing::warn!(error = format!("{e:#}"), "the shared bots pass stopped"),
            }
            tokio::time::sleep(POLL).await;
        }
    });
}

fn catch_up(hub: &Arc<Hub>, seen: i64) -> Result<i64> {
    let db = db().context("shared bots are off")?;
    let rows: Vec<Row> = {
        let c = db.locked();
        let mut st = c.prepare("SELECT id, seq, deleted, config FROM shared_bots WHERE seq > ?1 ORDER BY seq")?;
        st.query_map([seen], |r| Ok((r.get(0)?, r.get(1)?, r.get::<_, i64>(2)? != 0, r.get(3)?)))?
            .collect::<rusqlite::Result<_>>()?
    };
    let mut last = seen;
    for (id, seq, deleted, config) in rows {
        if let Err(e) = apply(hub, &id, deleted, &config) {
            tracing::warn!(bot = %id, error = format!("{e:#}"), "couldn't apply a shared bot's change");
        }
        last = seq;
    }
    if seen == 0 {
        for row in hub.store.bots()?.into_iter().filter(|b| !b.deleted && shareable(&b.config)) {
            let known = db.locked().query_row("SELECT 1 FROM shared_bots WHERE id = ?1", [&row.config.id], |_| Ok(()));
            if known.optional()?.is_none() {
                publish(&row.config);
            }
        }
    }
    Ok(last)
}

fn apply(hub: &Arc<Hub>, id: &str, deleted: bool, config: &str) -> Result<()> {
    match hub.store.bot(id)? {
        Some(row) if deleted && !row.deleted => hub.delete_bot(id),
        // Deleted on both sides, or here only: a delete stands.
        Some(row) if deleted || row.deleted => Ok(()),
        None if deleted => Ok(()),
        Some(row) => {
            let mut sent: Value = serde_json::from_str(config)?;
            if shared_form(&row.config)? == sent {
                return Ok(());
            }
            localize(id, &mut sent)?;
            sent["id"] = Value::String(id.to_owned());
            hub.update_bot(&sent).map(drop)
        }
        None => {
            let mut sent: Value = serde_json::from_str(config)?;
            localize(id, &mut sent)?;
            hub.adopt_bot(serde_json::from_value(sent)?).map(drop)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_already_shared_is_not_written_again() {
        let path = std::env::temp_dir().join(format!("codync-shared-{}.db", std::process::id()));
        let c = open(&path).unwrap();
        c.execute("DELETE FROM shared_bots", []).unwrap();
        let seq = |c: &Connection| c.query_row("SELECT MAX(seq) FROM shared_bots", [], |r| r.get::<_, i64>(0)).unwrap();
        write(&c, "a", false, r#"{"name":"A","x":1}"#).unwrap();
        write(&c, "a", false, r#"{"x":1,"name":"A"}"#).unwrap();
        assert_eq!(seq(&c), 1, "the same settings in another order are no change");
        write(&c, "a", false, r#"{"name":"B"}"#).unwrap();
        write(&c, "a", true, "{}").unwrap();
        write(&c, "a", true, "{}").unwrap();
        assert_eq!(seq(&c), 3);
    }

    #[test]
    fn what_each_profile_keeps_is_not_shared() {
        let cfg: BotConfig = serde_json::from_value(serde_json::json!({
            "id": "b", "name": "B", "loginProfile": "work", "position": 3,
            "fallbacks": [{"backend": "claude", "loginProfile": "work"}],
        }))
        .unwrap();
        let v = shared_form(&cfg).unwrap();
        assert!(v.get("loginProfile").is_none() && v.get("position").is_none());
        assert!(v["fallbacks"][0].get("loginProfile").is_none());
        assert_eq!(v["name"], "B");
    }

    #[test]
    fn the_bots_own_folder_is_each_profiles_own() {
        let id = uuid::Uuid::new_v4().to_string();
        let own = workspace::path(&id).to_string_lossy().into_owned();
        let cfg: BotConfig = serde_json::from_value(
            serde_json::json!({"id": id, "name": "B", "cwd": own, "projects": ["C:/code", own]}),
        )
        .unwrap();
        let mut v = shared_form(&cfg).unwrap();
        assert_eq!(v["cwd"], OWN_FOLDER);
        assert_eq!(v["projects"], serde_json::json!(["C:/code", OWN_FOLDER]));
        localize(&id, &mut v).unwrap();
        assert_eq!(v["cwd"], own.as_str());
        assert_eq!(v["projects"][1], own.as_str());
    }
}
