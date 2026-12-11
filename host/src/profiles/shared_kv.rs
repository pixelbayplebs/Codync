//! Settings every profile reads from the shared file instead of its own database: the login profiles, the skills and
//! the custom icons. Each is read when used, so a change in one profile is what the next read in another sees.

use crate::LockExt;
use anyhow::Result;
use rusqlite::OptionalExtension;

/// The settings the profiles share.
const KEYS: &[&str] = &["login-profiles", "login-profile-default-names", "skills", "custom_icons_v1"];

/// Where a setting is read from.
pub enum Read {
    /// This host's own database: `k` isn't shared, or this host isn't a profile.
    Local,
    /// The shared file, and what it holds.
    Shared(Option<String>),
}

/// Where `k` is read from, and what the shared file holds for it.
pub fn get(k: &str) -> Read {
    let Some(db) = KEYS.contains(&k).then(super::shared_bots::db).flatten() else { return Read::Local };
    let read = db.locked().query_row("SELECT v FROM shared_kv WHERE k = ?1", [k], |r| r.get(0)).optional();
    Read::Shared(read.unwrap_or_else(|e| {
        tracing::warn!(key = k, error = format!("{e:#}"), "couldn't read a shared setting");
        None
    }))
}

/// Saves `k` in the shared file: `None` when `k` isn't shared or this host isn't a profile.
pub fn set(k: &str, v: &str) -> Option<Result<()>> {
    let db = KEYS.contains(&k).then(super::shared_bots::db).flatten()?;
    let write = db
        .locked()
        .execute("INSERT INTO shared_kv(k, v) VALUES(?1, ?2) ON CONFLICT(k) DO UPDATE SET v = excluded.v", [k, v]);
    Some(write.map(drop).map_err(Into::into))
}
